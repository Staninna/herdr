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
    let (memory_used_bytes, memory_cache_bytes) = cgroup_memory(dir)?;
    Some(HostCounters {
        scope: dir.file_name()?.to_string_lossy().into_owned(),
        cpu_usage_usec: keyed_value(&read(&dir.join("cpu.stat"))?, "usage_usec")?,
        cpu_capacity_millicores: read(&dir.join("cpu.max"))
            .and_then(|max| cpu_max_millicores(&max))
            .unwrap_or(cpus * 1000),
        memory_used_bytes,
        memory_limit_bytes: limit,
        memory_cache_bytes,
    })
}

/// A cgroup's `memory.current` split into `(used, cache)`: the cache is its
/// `inactive_file`, page cache the kernel drops first when memory runs short.
fn cgroup_memory(dir: &Path) -> Option<(u64, u64)> {
    let current: u64 = read(&dir.join("memory.current"))?.trim().parse().ok()?;
    let inactive_file = read(&dir.join("memory.stat"))
        .and_then(|stat| keyed_value(&stat, "inactive_file"))
        .unwrap_or(0);
    let cache = inactive_file.min(current);
    Some((current - cache, cache))
}

fn host_wide_counters(cpus: u64) -> Option<HostCounters> {
    let (memory_limit_bytes, memory_used_bytes, memory_cache_bytes) =
        meminfo_total_used_cache(&read(Path::new("/proc/meminfo"))?)?;
    Some(HostCounters {
        scope: "host".into(),
        cpu_usage_usec: proc_stat_busy_usec(&read(Path::new("/proc/stat"))?)?,
        cpu_capacity_millicores: cpus * 1000,
        memory_used_bytes,
        memory_limit_bytes,
        memory_cache_bytes,
    })
}

/// Memory of the cgroups that each workspace's pane processes and their descendants
/// run in, such as an agent started in a scope of its own (`claude-*.scope`). A process
/// in the server's own cgroup, such as a plain shell and what it runs, counts by its own
/// resident memory instead, since that cgroup holds every workspace's shells.
// Each cgroup counts without its inactive page cache, and each process without its
// file pages, as the host's bar does.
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
            // fork: memory and CPU time of the processes in the server's own cgroup, counted
            // one by one.
            let mut own_bytes = None::<u64>;
            let mut cpu_sources = Vec::new();
            let mut stack = roots.clone();
            while let Some(pid) = stack.pop() {
                if !visited.insert(pid) {
                    continue;
                }
                match proc_cgroup(pid) {
                    Some(group) if Some(&group) != own.as_ref() => {
                        groups.insert(group);
                    }
                    Some(_) => {
                        let bytes = read(Path::new(&format!("/proc/{pid}/status")))
                            .and_then(|status| status_resident_bytes(&status))
                            .unwrap_or(0);
                        own_bytes = Some(own_bytes.unwrap_or(0) + bytes);
                        if let Some((usec, started)) = read(Path::new(&format!("/proc/{pid}/stat")))
                            .and_then(|stat| stat_cpu_usec(&stat))
                        {
                            // The start time tells a reused pid from the process before it.
                            cpu_sources.push((format!("pid {pid} {started}"), usec));
                        }
                    }
                    None => {}
                }
                stack.extend(children.get(&pid).into_iter().flatten());
            }
            if groups.is_empty() && own_bytes.is_none() {
                return None;
            }
            let root = Path::new(CGROUP_ROOT);
            let (memory_bytes, oom_kills) =
                groups.iter().fold((0u64, 0u64), |(memory, kills), group| {
                    let dir = root.join(group.trim_start_matches('/'));
                    let (used, _) = cgroup_memory(&dir).unwrap_or_default();
                    let killed = read(&dir.join("memory.events"))
                        .and_then(|events| keyed_value(&events, "oom_kill"))
                        .unwrap_or(0);
                    if let Some(usage) = read(&dir.join("cpu.stat"))
                        .and_then(|stat| keyed_value(&stat, "usage_usec"))
                    {
                        cpu_sources.push((format!("cgroup {group}"), usage));
                    }
                    (memory + used, kills + killed)
                });
            Some(EndpointWorkspaceLoad {
                workspace_id: workspace_id.clone(),
                memory_bytes: memory_bytes + own_bytes.unwrap_or(0),
                oom_kills,
                cpu_permille: 0,
                cpu_sources,
            })
        })
        .collect()
}

/// fork: a process's own memory without file pages, `RssAnon + RssShmem` from
/// `/proc/<pid>/status`, as a cgroup's `memory.current - inactive_file` leaves cache out.
fn status_resident_bytes(status: &str) -> Option<u64> {
    let kib = |name: &str| -> Option<u64> {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))?
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse()
            .ok()
    };
    Some((kib("RssAnon:")? + kib("RssShmem:").unwrap_or(0)) * 1024)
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

/// fork: a process's CPU time in `/proc/<pid>/stat`, its `utime + stime` (the 12th and
/// 13th fields after the `(comm)`), in microseconds, and its start time (the 20th).
fn stat_cpu_usec(stat: &str) -> Option<(u64, u64)> {
    let fields: Vec<&str> = stat[stat.rfind(')')? + 1..].split_whitespace().collect();
    let ticks = |i: usize| fields.get(i)?.parse::<u64>().ok();
    Some((
        (ticks(11)? + ticks(12)?) * (1_000_000 / USER_HZ),
        ticks(19)?,
    ))
}

/// The parent pid in `/proc/<pid>/stat`: the second field after the `(comm)`.
fn stat_parent(stat: &str) -> Option<u32> {
    stat[stat.rfind(')')? + 1..]
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// The value of `key` in a cgroup file of `key value` lines, such as `memory.stat`.
fn keyed_value(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(' '))?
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

/// Returns `(MemTotal, MemTotal - MemAvailable, MemAvailable - MemFree)` in bytes: the
/// total, what is in use, and the cache the kernel can reclaim on top of it.
fn meminfo_total_used_cache(meminfo: &str) -> Option<(u64, u64, u64)> {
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
    let available = field("MemAvailable:")?;
    let cache = available.saturating_sub(field("MemFree:").unwrap_or(available));
    Some((total, total.saturating_sub(available), cache))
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
            keyed_value("usage_usec 123456\nuser_usec 1\n", "usage_usec"),
            Some(123456)
        );
        let stat = "active_file 5\ninactive_file_x 9\ninactive_file 7\n";
        assert_eq!(keyed_value(stat, "inactive_file"), Some(7));
        assert_eq!(keyed_value(stat, "shmem"), None);
        assert_eq!(cpu_max_millicores("max 100000\n"), None);
        assert_eq!(cpu_max_millicores("200000 100000\n"), Some(2000));
    }

    #[test]
    fn parses_host_files() {
        let meminfo = "MemTotal:       16000 kB\nMemFree: 1000 kB\nMemAvailable:    6000 kB\n";
        assert_eq!(
            meminfo_total_used_cache(meminfo),
            Some((16000 * 1024, 10000 * 1024, 5000 * 1024))
        );
        // MemFree above MemAvailable (possible under watermarks) is no cache, not an underflow.
        let meminfo = "MemTotal: 16000 kB\nMemFree: 7000 kB\nMemAvailable: 6000 kB\n";
        assert_eq!(meminfo_total_used_cache(meminfo).map(|m| m.2), Some(0));
        let stat = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3 4\n";
        assert_eq!(proc_stat_busy_usec(stat), Some(1_500_000));
    }

    #[test]
    fn parses_process_and_event_files() {
        assert_eq!(stat_parent("42 (a (b) c) S 7 42 42 0"), Some(7));
        // utime 250 and stime 50 ticks of 10 ms are 3 seconds.
        assert_eq!(
            stat_cpu_usec("42 (a) b) S 7 42 42 0 -1 4194560 1 0 0 0 250 50 0 0 20 0 1 0 977"),
            Some((3_000_000, 977))
        );
        assert_eq!(
            keyed_value("low 0\nhigh 0\nmax 3\noom 2\noom_kill 2\n", "oom_kill"),
            Some(2)
        );
    }

    #[test]
    fn cgroup_memory_leaves_out_inactive_page_cache() {
        let dir = std::env::temp_dir().join(format!("herdr-cgroup-memory-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("memory.current"), "1000\n").unwrap();
        assert_eq!(
            cgroup_memory(&dir),
            Some((1000, 0)),
            "no memory.stat, no cache"
        );
        std::fs::write(dir.join("memory.stat"), "anon 600\ninactive_file 300\n").unwrap();
        assert_eq!(cgroup_memory(&dir), Some((700, 300)));
        std::fs::write(dir.join("memory.stat"), "inactive_file 5000\n").unwrap();
        assert_eq!(cgroup_memory(&dir), Some((0, 1000)), "saturates");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn processes_in_the_servers_cgroup_count_by_their_own_memory() {
        // This process runs in the server's (the test's) own cgroup, so it counts by itself.
        let loads = workspace_loads(&[("w1".into(), vec![std::process::id()])]);
        assert_eq!(loads.len(), 1, "{loads:?}");
        assert!(loads[0].memory_bytes > 0, "{loads:?}");
        assert!(workspace_loads(&[("w2".into(), vec![u32::MAX])]).is_empty());
    }

    #[test]
    fn parses_resident_memory_without_file_pages() {
        let status = "Name:\tphp\nVmRSS:\t   900 kB\nRssAnon:\t   600 kB\nRssFile:\t   250 kB\nRssShmem:\t    50 kB\n";
        assert_eq!(status_resident_bytes(status), Some(650 * 1024));
        assert_eq!(status_resident_bytes("RssAnon:\t 3 kB\n"), Some(3 * 1024));
        assert_eq!(status_resident_bytes("Name:\tkthreadd\n"), None);
    }

    #[test]
    fn root_cgroup_has_no_limit() {
        assert_eq!(limited_cgroup("0::/\n"), None);
        assert_eq!(limited_cgroup("1:name=systemd:/x\n"), None);
    }
}
