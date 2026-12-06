//! fork: CPU and memory of the server's host, for the `endpoint.host-stats.v1` control.
//!
//! The server samples every few seconds and sends the result to its client shells,
//! which show it under a remote machine's workspaces in the sidebar.

use std::collections::HashMap;
use std::time::Instant;

use crate::protocol::endpoint::{EndpointHostStats, EndpointWorkspaceLoad};

/// Cumulative counters read from the platform; see `platform::host_counters`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HostCounters {
    /// cgroup name such as `user-1001.slice`, or `host`.
    pub(crate) scope: String,
    /// CPU time the scope has used since boot, in microseconds.
    pub(crate) cpu_usage_usec: u64,
    /// CPUs the scope may use, in thousandths of a CPU.
    pub(crate) cpu_capacity_millicores: u64,
    /// Memory in use, without page cache the kernel can drop.
    pub(crate) memory_used_bytes: u64,
    pub(crate) memory_limit_bytes: u64,
    /// That page cache, on top of `memory_used_bytes`.
    pub(crate) memory_cache_bytes: u64,
}

#[derive(Debug, Default)]
pub(crate) struct HostStatsSampler {
    previous: Option<(Instant, u64)>,
    /// fork: microseconds between the last two samples, and each workspace's CPU time per
    /// source then.
    elapsed_usec: u64,
    workspaces: HashMap<String, HashMap<String, u64>>,
}

impl HostStatsSampler {
    /// CPU use is a rate, so the first sample only primes the sampler.
    pub(crate) fn sample(
        &mut self,
        now: Instant,
        counters: HostCounters,
    ) -> Option<EndpointHostStats> {
        let (then, usage) = self.previous.replace((now, counters.cpu_usage_usec))?;
        let elapsed_usec =
            u64::try_from(now.saturating_duration_since(then).as_micros()).unwrap_or(u64::MAX);
        self.elapsed_usec = elapsed_usec;
        let capacity_usec = elapsed_usec.saturating_mul(counters.cpu_capacity_millicores) / 1000;
        if capacity_usec == 0 {
            return None;
        }
        let used_usec = counters.cpu_usage_usec.saturating_sub(usage);
        let cpu_permille = (used_usec.saturating_mul(1000) / capacity_usec).min(1000);
        Some(EndpointHostStats {
            scope: counters.scope,
            cpu_permille: u32::try_from(cpu_permille).unwrap_or(1000),
            memory_used_bytes: counters.memory_used_bytes,
            memory_limit_bytes: counters.memory_limit_bytes,
            memory_cache_bytes: counters.memory_cache_bytes,
            workspaces: Vec::new(),
        })
    }

    /// fork: each workspace's CPU over the interval `sample` just measured: what each of
    /// its sources used since the sample before, added up. A source seen for the first time
    /// counts from now, not with its whole past.
    // ponytail: a process that exited between samples takes its last interval with it;
    // read its exit through a pidfd if that ever matters.
    pub(crate) fn workspace_cpu(
        &mut self,
        mut loads: Vec<EndpointWorkspaceLoad>,
    ) -> Vec<EndpointWorkspaceLoad> {
        let previous = std::mem::take(&mut self.workspaces);
        for load in &mut loads {
            let now: HashMap<String, u64> =
                std::mem::take(&mut load.cpu_sources).into_iter().collect();
            if let (Some(then), true) = (previous.get(&load.workspace_id), self.elapsed_usec > 0) {
                let used: u64 = now
                    .iter()
                    .filter_map(|(source, usec)| Some(usec.saturating_sub(*then.get(source)?)))
                    .sum();
                load.cpu_permille = u32::try_from(used.saturating_mul(1000) / self.elapsed_usec)
                    .unwrap_or(u32::MAX);
            }
            self.workspaces.insert(load.workspace_id.clone(), now);
        }
        loads
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn counters(cpu_usage_usec: u64) -> HostCounters {
        HostCounters {
            scope: "user-1001.slice".into(),
            cpu_usage_usec,
            cpu_capacity_millicores: 2000,
            memory_used_bytes: 3,
            memory_limit_bytes: 4,
            memory_cache_bytes: 1,
        }
    }

    #[test]
    fn cpu_is_the_share_of_capacity_used_between_samples() {
        let mut sampler = HostStatsSampler::default();
        let start = Instant::now();
        assert_eq!(sampler.sample(start, counters(1_000_000)), None);
        let stats = sampler
            .sample(start + Duration::from_secs(1), counters(1_500_000))
            .expect("second sample has a rate");
        // 0.5 CPU-seconds in 1 second on 2 CPUs is 25%.
        assert_eq!(stats.cpu_permille, 250);
        assert_eq!(stats.scope, "user-1001.slice");
        assert_eq!(
            (
                stats.memory_used_bytes,
                stats.memory_limit_bytes,
                stats.memory_cache_bytes
            ),
            (3, 4, 1)
        );
    }

    #[test]
    fn workspace_cpu_is_its_time_used_between_samples_in_one_cpu() {
        let load = |id: &str, sources: &[(&str, u64)]| EndpointWorkspaceLoad {
            workspace_id: id.into(),
            memory_bytes: 0,
            oom_kills: 0,
            cpu_permille: 0,
            cpu_sources: sources.iter().map(|(s, u)| (s.to_string(), *u)).collect(),
        };
        let mut sampler = HostStatsSampler::default();
        let start = Instant::now();
        sampler.sample(start, counters(0));
        let first = sampler.workspace_cpu(vec![load(
            "w1",
            &[("worker", 1_000_000), ("helper", 20_000_000)],
        )]);
        assert_eq!(first[0].cpu_permille, 0);
        sampler.sample(start + Duration::from_secs(2), counters(0));
        // The worker used 3 CPU-seconds in 2 seconds, one and a half CPUs, while the helper
        // exited and a new process with a long past joined: neither moves the rate.
        let loads = sampler.workspace_cpu(vec![
            load("w1", &[("worker", 4_000_000), ("new", 50_000_000)]),
            load("w2", &[("other", 9)]),
        ]);
        assert_eq!((loads[0].cpu_permille, loads[1].cpu_permille), (1500, 0));
    }

    #[test]
    fn cpu_is_capped_and_survives_counter_resets() {
        let mut sampler = HostStatsSampler::default();
        let start = Instant::now();
        sampler.sample(start, counters(0));
        let busy = sampler
            .sample(start + Duration::from_secs(1), counters(9_000_000))
            .expect("rate");
        assert_eq!(busy.cpu_permille, 1000);
        let reset = sampler
            .sample(start + Duration::from_secs(2), counters(10))
            .expect("rate");
        assert_eq!(reset.cpu_permille, 0);
    }
}
