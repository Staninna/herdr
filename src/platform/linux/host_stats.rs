//! fork: reads CPU and memory counters for `crate::host_stats`.
//!
//! The server reports the nearest cgroup above itself that has a memory limit, such
//! as a user slice capped by systemd, because that limit is what the OOM killer
//! enforces. Without one it reports the whole host.

use std::path::{Path, PathBuf};

use crate::host_stats::HostCounters;

const CGROUP_ROOT: &str = "/sys/fs/cgroup";
// ponytail: USER_HZ is 100 on every Linux target herdr ships; read sysconf if one differs.
const USER_HZ: u64 = 100;

pub(crate) fn host_counters() -> Option<HostCounters> {
    let cpus = std::thread::available_parallelism().map_or(1, usize::from) as u64;
    std::fs::read_to_string("/proc/self/cgroup")
        .ok()
        .and_then(|cgroup| limited_cgroup(&cgroup))
        .and_then(|(dir, limit)| cgroup_counters(&dir, limit, cpus))
        .or_else(|| host_wide_counters(cpus))
}

/// The process's cgroup or its nearest ancestor with a numeric `memory.max`.
fn limited_cgroup(proc_self_cgroup: &str) -> Option<(PathBuf, u64)> {
    let relative = proc_self_cgroup
        .lines()
        .find_map(|line| line.strip_prefix("0::"))?;
    let root = Path::new(CGROUP_ROOT);
    let mut dir = root.join(relative.trim().trim_start_matches('/'));
    while dir.starts_with(root) && dir != root {
        if let Some(limit) = read(&dir.join("memory.max")).and_then(|max| max.trim().parse().ok()) {
            return Some((dir, limit));
        }
        dir.pop();
    }
    None
}

fn cgroup_counters(dir: &Path, limit: u64, cpus: u64) -> Option<HostCounters> {
    Some(HostCounters {
        scope: dir.file_name()?.to_string_lossy().into_owned(),
        cpu_usage_usec: cpu_stat_usage_usec(&read(&dir.join("cpu.stat"))?)?,
        cpu_capacity_millicores: read(&dir.join("cpu.max"))
            .and_then(|max| cpu_max_millicores(&max))
            .unwrap_or(cpus * 1000),
        memory_used_bytes: read(&dir.join("memory.current"))?.trim().parse().ok()?,
        memory_limit_bytes: limit,
    })
}

fn host_wide_counters(cpus: u64) -> Option<HostCounters> {
    let (memory_limit_bytes, memory_used_bytes) =
        meminfo_total_used(&read(Path::new("/proc/meminfo"))?)?;
    Some(HostCounters {
        scope: "host".into(),
        cpu_usage_usec: proc_stat_busy_usec(&read(Path::new("/proc/stat"))?)?,
        cpu_capacity_millicores: cpus * 1000,
        memory_used_bytes,
        memory_limit_bytes,
    })
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn cpu_stat_usage_usec(cpu_stat: &str) -> Option<u64> {
    cpu_stat
        .lines()
        .find_map(|line| line.strip_prefix("usage_usec "))?
        .trim()
        .parse()
        .ok()
}

/// `cpu.max` is `<quota> <period>` or `max <period>`.
fn cpu_max_millicores(cpu_max: &str) -> Option<u64> {
    let mut fields = cpu_max.split_whitespace();
    let quota: u64 = fields.next()?.parse().ok()?;
    let period: u64 = fields.next()?.parse().ok()?;
    (period > 0).then(|| quota * 1000 / period)
}

/// Returns `(MemTotal, MemTotal - MemAvailable)` in bytes.
fn meminfo_total_used(meminfo: &str) -> Option<(u64, u64)> {
    let field = |name: &str| -> Option<u64> {
        let kib: u64 = meminfo
            .lines()
            .find_map(|line| line.strip_prefix(name))?
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse()
            .ok()?;
        Some(kib * 1024)
    };
    let total = field("MemTotal:")?;
    Some((total, total.saturating_sub(field("MemAvailable:")?)))
}

/// Busy CPU time from the aggregate `cpu` line: everything but idle and iowait.
fn proc_stat_busy_usec(proc_stat: &str) -> Option<u64> {
    let fields = proc_stat
        .lines()
        .find_map(|line| line.strip_prefix("cpu "))?
        .split_whitespace()
        .map(|field| field.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    let total: u64 = fields.iter().take(8).sum();
    let idle = fields.get(3)? + fields.get(4).copied().unwrap_or(0);
    Some(total.saturating_sub(idle) * 1_000_000 / USER_HZ)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cgroup_files() {
        assert_eq!(
            cpu_stat_usage_usec("usage_usec 123456\nuser_usec 1\n"),
            Some(123456)
        );
        assert_eq!(cpu_max_millicores("max 100000\n"), None);
        assert_eq!(cpu_max_millicores("200000 100000\n"), Some(2000));
    }

    #[test]
    fn parses_host_files() {
        let meminfo = "MemTotal:       16000 kB\nMemFree: 1 kB\nMemAvailable:    6000 kB\n";
        assert_eq!(
            meminfo_total_used(meminfo),
            Some((16000 * 1024, 10000 * 1024))
        );
        let stat = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3 4\n";
        assert_eq!(proc_stat_busy_usec(stat), Some(1_500_000));
    }

    #[test]
    fn root_cgroup_has_no_limit() {
        assert_eq!(limited_cgroup("0::/\n"), None);
        assert_eq!(limited_cgroup("1:name=systemd:/x\n"), None);
    }
}
