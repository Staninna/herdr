//! fork: reads CPU and memory counters for `crate::host_stats`.
//!
//! The server reports the nearest cgroup above itself that has a memory limit, such
//! as a user slice capped by systemd, because that limit is what the OOM killer
//! enforces. Without one it reports the whole host.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::host_stats::HostCounters;
use crate::protocol::endpoint::EndpointWorkspaceLoad;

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

/// Memory of the cgroups that each workspace's pane processes and their descendants
/// run in, leaving out the server's own cgroup: a plain shell shares it, an agent
/// started in a scope of its own (such as `claude-*.scope`) doesn't.
// ponytail: a cgroup nested in another one found here is counted twice; walk the
// cgroup tree instead if workspaces ever nest scopes.
pub(crate) fn workspace_loads(workspaces: &[(String, Vec<u32>)]) -> Vec<EndpointWorkspaceLoad> {
    let own = proc_cgroup(std::process::id());
    let children = children_by_parent();
    workspaces
        .iter()
        .filter_map(|(workspace_id, roots)| {
            let mut groups = HashSet::new();
            let mut visited = HashSet::new();
            let mut stack = roots.clone();
            while let Some(pid) = stack.pop() {
                if !visited.insert(pid) {
                    continue;
                }
                if let Some(group) = proc_cgroup(pid).filter(|group| Some(group) != own.as_ref()) {
                    groups.insert(group);
                }
                stack.extend(children.get(&pid).into_iter().flatten());
            }
            if groups.is_empty() {
                return None;
            }
            let root = Path::new(CGROUP_ROOT);
            let (memory_bytes, oom_kills) =
                groups.iter().fold((0u64, 0u64), |(memory, kills), group| {
                    let dir = root.join(group.trim_start_matches('/'));
                    let current = read(&dir.join("memory.current"))
                        .and_then(|value| value.trim().parse().ok())
                        .unwrap_or(0);
                    let killed = read(&dir.join("memory.events"))
                        .and_then(|events| oom_kill_count(&events))
                        .unwrap_or(0);
                    (memory + current, kills + killed)
                });
            Some(EndpointWorkspaceLoad {
                workspace_id: workspace_id.clone(),
                memory_bytes,
                oom_kills,
            })
        })
        .collect()
}

/// The cgroup v2 path of a process, such as `/user.slice/.../claude-1-2.scope`.
fn proc_cgroup(pid: u32) -> Option<String> {
    read(Path::new(&format!("/proc/{pid}/cgroup")))?
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .map(|path| path.trim().to_owned())
}

fn children_by_parent() -> HashMap<u32, Vec<u32>> {
    let mut children = HashMap::<u32, Vec<u32>>::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return children;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        if let Some(parent) = read(&entry.path().join("stat")).and_then(|stat| stat_parent(&stat)) {
            children.entry(parent).or_default().push(pid);
        }
    }
    children
}

/// The parent pid in `/proc/<pid>/stat`: the second field after the `(comm)`.
fn stat_parent(stat: &str) -> Option<u32> {
    stat[stat.rfind(')')? + 1..]
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn oom_kill_count(memory_events: &str) -> Option<u64> {
    memory_events
        .lines()
        .find_map(|line| line.strip_prefix("oom_kill "))?
        .trim()
        .parse()
        .ok()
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
    fn parses_process_and_event_files() {
        assert_eq!(stat_parent("42 (a (b) c) S 7 42 42 0"), Some(7));
        assert_eq!(
            oom_kill_count("low 0\nhigh 0\nmax 3\noom 2\noom_kill 2\n"),
            Some(2)
        );
    }

    #[test]
    fn workspaces_without_cgroups_of_their_own_report_nothing() {
        // This process runs in the test's own cgroup, which is skipped.
        let loads = workspace_loads(&[("w1".into(), vec![std::process::id()])]);
        assert!(loads.is_empty(), "{loads:?}");
    }

    #[test]
    fn root_cgroup_has_no_limit() {
        assert_eq!(limited_cgroup("0::/\n"), None);
        assert_eq!(limited_cgroup("1:name=systemd:/x\n"), None);
    }
}
