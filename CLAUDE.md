# herdr fork (Staninna/herdr)

This is a personal fork of `herdrdev/herdr`, for remote dev boxes reached over SSH. Read
`AGENTS.md` for the project's own rules; this file adds the fork's. Never open
issues or pull requests on `herdrdev/herdr`: its maintainers don't take them.

## Branches and releases

- `master` mirrors upstream. Only fast-forward it from `upstream`; never commit to it.
- `my-main` holds the fork's work and is the default branch. Bring upstream in by
  merging a stable tag (`git merge v0.9.6`), never by rebasing `my-main`.
- Every push to `my-main` runs `.github/workflows/fork-release.yml`, which builds
  the Linux and macOS binaries and publishes a release tagged
  `fork-v<version>.<n>`, with a `SHA256SUMS` list to pin a release by version and
  checksum.
- Commits: lowercase conventional commits, as `AGENTS.md` says. Mark fork-only code
  with a `fork:` comment so the next upstream merge can find it
  (`git grep -n 'fork:'`).

## Cargo: only in Docker

Never install Rust, Zig, cargo tools or system packages on the host. All cargo
work runs in the build image from `fork/Dockerfile` (Rust 1.96.1, Zig 0.16.0):

    fork/cargo check
    fork/cargo test --bin herdr host_stats
    fork/cargo nextest run --bin herdr      # the whole suite: it needs a process per test
    fork/cargo clippy --all-targets
    fork/cargo fmt --check

`fork/cargo` builds the image on first use and keeps the registry and `target/`
in the docker volumes `herdr-cargo` and `herdr-target`, so the checkout stays
clean. Pass resource limits through `HERDR_DOCKER_FLAGS` (for example
`HERDR_DOCKER_FLAGS='--memory 3g --cpus 1 -e CARGO_BUILD_JOBS=1'`) when the box is
short on memory. Release binaries come from CI, not from local builds.

## What the fork adds

- **Parent workspaces.** A workspace can name the workspace it was spawned from
  (`parent_workspace_id`). The sidebar draws it indented under that workspace and
  the group collapses like a worktree group. `herdr workspace create` run inside a
  pane links the new workspace to the caller's (`--parent ID`, `--no-parent`), and
  `herdr workspace set-parent <id> [<parent>]` changes it later. The link is saved
  with the session. `workspace.create` keeps upstream's frozen parameter shape; the
  link is set through the fork's own `workspace.set_parent` method. The link rides in
  the bincode client snapshot, so a fork server needs a fork client and the reverse.
- **Host stats.** Every 5 seconds the server sends `endpoint.host-stats.v1` with the
  CPU and memory of the nearest memory-limited cgroup above it (or the whole host).
  Memory in use leaves out page cache the kernel drops first (the cgroup's
  `inactive_file`, or `MemAvailable - MemFree` host-wide), sent apart as
  `memory_cache_bytes` and drawn shaded in the ram bar with a `+N.NG cache` row.
  The client shows it under each remote machine in the sidebar, never for Local.
  Stock clients ignore the message.
- **Workspace memory.** The same message lists, per workspace, the memory and OOM kills
  of the cgroups its pane processes run in (without their `inactive_file` cache), such as
  an agent started in a `claude-*.scope` of its own; a process in the server's own cgroup,
  such as a plain shell, counts by its own `RssAnon + RssShmem`. Its CPU is the same cgroups'
  `usage_usec`, or such a process's `utime + stime`, between two samples, in percent of one CPU.
  The sidebar shows them as the `$mem`, `$oom` and `$cpu` (from 1%) tokens of a remote workspace.
- **Default space rows.** `state_icon workspace`, then `$need $ask $blocked $busy $wait $done $ci $oom $cpu $mem` on a row of their
  own (left out when all are empty), then upstream's `branch git_status`. A space row too wide
  for the sidebar wraps onto more lines under the workspace's text instead of being cut with
  `…`. `$ci` is the workspace's own `ci` token, else one of its agents' (a CI watcher
  can set `ci <eta>` on its pane while a pipeline runs); `✓` and `✗` colour it.
  `$need` is the workspace's own `need` token, such as `ask×2` for questions that wait
  on the user, set over the API.
  `$ask`, `$blocked`, `$busy`, `$wait` and `$done` are a coordinator's counts, such as `2 a` and
  `5 b`, each in its own colour, set as workspace tokens over the API.
- **Workers fold-out.** A workspace with two or more agents has a `▸` left of its group
  toggle; open, it lists them under it in tab order, one line each, cut with `…`: a dot,
  its tab's name, then the state of its pane's `worker` token (`busy · <task>`, set with
  `herdr pane report-metadata`), else its agent's state. The dot takes the board state's
  colour, as the counts (`blocked`, `busy`, `wait`, `done`), else the agent's. A click on a
  line focuses that pane. Open fold-outs are saved with the folded groups, as
  `workers:<workspace_id>`. A workspace taller than the room left in the list is drawn cut
  off; scrolling shows the rest.
- **Workspace links.** `link_<label>` workspace tokens (`herdr workspace report-metadata
  --token link_site=https://...`) may be 512 characters, are saved with the session and
  show as `Open <label>` in the workspace's right-click menu, which opens them on the
  client's machine: `http(s)://` and `vscode://` only.
- **Client update.** Fork releases report `<version>-fork.<n>` (CI sets
  `HERDR_BUILD_CHANNEL=fork`, `HERDR_BUILD_ID=<n>`). A fork client that connects to a
  newer fork server installs that release for its own platform, checked against the
  release's `SHA256SUMS` (`src/fork_update.rs`), and the sidebar says `restart herdr`.
  Local builds report plain `<version>` and never update.

## Upstream rules

Everything else follows upstream's agent guide:

@AGENTS.md
