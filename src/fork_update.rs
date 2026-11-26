//! fork: a fork client that connects to a newer fork server installs that server's release.
//!
//! Fork builds carry `<version>-fork.<n>` (CI sets `HERDR_BUILD_CHANNEL=fork` and
//! `HERDR_BUILD_ID=<n>`) and are published as `fork-v<version>.<n>`. When a laptop's
//! client meets a box whose server is a newer fork release, it downloads the same
//! release for its own platform, checks it against the release's `SHA256SUMS` and
//! replaces its own binary. The running client keeps the old one until restarted, so
//! the sidebar asks for a restart. Builds that aren't fork releases never update.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use tracing::{info, warn};

const RELEASES: &str = "https://github.com/Staninna/herdr/releases/download";

static STARTED: AtomicBool = AtomicBool::new(false);
static INSTALLED: OnceLock<String> = OnceLock::new();

/// `([major, minor, patch], n)` of a fork release version such as `0.9.5-fork.3`.
type ForkRelease = ([u64; 3], u64);

fn fork_release(version: &str) -> Option<ForkRelease> {
    let (base, n) = version.split_once("-fork.")?;
    let mut parts = base.split('.').map(|part| part.parse::<u64>().ok());
    let base = [parts.next()??, parts.next()??, parts.next()??];
    if parts.next().is_some() {
        return None;
    }
    Some((base, n.parse().ok()?))
}

/// The release this client should move to when it meets `server`, if any.
fn newer_release(server: &str, own: &str) -> Option<ForkRelease> {
    let target = fork_release(server)?;
    (target > fork_release(own)?).then_some(target)
}

fn asset() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "herdr-linux-x86_64",
        ("linux", "aarch64") => "herdr-linux-aarch64",
        ("macos", "x86_64") => "herdr-macos-x86_64",
        ("macos", "aarch64") => "herdr-macos-aarch64",
        _ => return None,
    })
}

fn sha256_for(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == asset).then(|| sum.to_owned())
    })
}

/// The version installed over this binary while it ran; it takes a restart.
pub(crate) fn installed_version() -> Option<&'static str> {
    INSTALLED.get().map(String::as_str)
}

/// Called with each server's version after a handshake; updates at most once per run.
pub(crate) fn on_server_version(server_version: &str) {
    let Some(target) = newer_release(server_version, &crate::build_info::version()) else {
        return;
    };
    let Some(asset) = asset() else {
        return;
    };
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let version = server_version.to_owned();
    std::thread::spawn(move || match install(target, asset) {
        Ok(()) => {
            info!(%version, "installed the server's herdr release; restart herdr to use it");
            let _ = INSTALLED.set(version);
        }
        Err(err) => warn!(%version, err = %err, "could not install the server's herdr release"),
    });
}

#[cfg(not(windows))]
fn install(([major, minor, patch], n): ForkRelease, asset: &str) -> Result<(), String> {
    let base = format!("{RELEASES}/fork-v{major}.{minor}.{patch}.{n}");
    let sums = crate::noninteractive_process::curl_command()
        .args(["-sfL", "--max-time", "30"])
        .arg(format!("{base}/SHA256SUMS"))
        .output()
        .map_err(|err| format!("download failed: {err}"))?;
    if !sums.status.success() {
        return Err(format!("no SHA256SUMS at {base}"));
    }
    let sha256 = sha256_for(&String::from_utf8_lossy(&sums.stdout), asset)
        .ok_or_else(|| format!("{asset} is not in {base}/SHA256SUMS"))?;
    crate::update::install_verified_binary(&format!("{base}/{asset}"), &sha256)
}

#[cfg(windows)]
fn install(_: ForkRelease, _: &str) -> Result<(), String> {
    Err("the fork has no Windows build".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_fork_release_is_installed() {
        assert_eq!(
            newer_release("0.9.5-fork.3", "0.9.5-fork.2"),
            Some(([0, 9, 5], 3))
        );
        assert_eq!(
            newer_release("0.9.6-fork.1", "0.9.5-fork.9"),
            Some(([0, 9, 6], 1))
        );
        assert_eq!(newer_release("0.9.5-fork.2", "0.9.5-fork.2"), None);
        assert_eq!(newer_release("0.9.5-fork.1", "0.9.5-fork.2"), None);
        // Upstream servers and local (non-release) builds never trigger an update.
        assert_eq!(newer_release("0.9.6", "0.9.5-fork.2"), None);
        assert_eq!(newer_release("0.9.5-fork.3", "0.9.5"), None);
        assert_eq!(newer_release("0.9.5-preview.7", "0.9.5-fork.1"), None);
    }

    #[test]
    fn finds_the_asset_in_sha256sums() {
        let sums = "aaa  herdr-linux-x86_64\nbbb  herdr-macos-aarch64\n";
        assert_eq!(
            sha256_for(sums, "herdr-macos-aarch64"),
            Some("bbb".to_owned())
        );
        assert_eq!(sha256_for(sums, "herdr-linux-aarch64"), None);
    }
}
