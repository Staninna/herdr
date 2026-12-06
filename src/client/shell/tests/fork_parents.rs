//! fork: workspaces drawn under the workspace they were spawned from, and remote host stats.

use super::endpoints::state_with_remote;
use super::*;
use crate::client::shell::sidebar::{
    displayed_workspace_status, group_roles, workspace_close_is_group, workspace_entries,
};

fn workspaces(parents: &[Option<&str>]) -> ClientShellSnapshot {
    let mut projected = snapshot();
    projected.workspaces = parents
        .iter()
        .enumerate()
        .map(|(index, parent)| {
            let mut workspace = projected.workspaces[0].clone();
            workspace.workspace_id = format!("ws_{}", index + 1);
            workspace.number = index + 1;
            workspace.focused = index == 0;
            workspace.worktree = None;
            workspace.parent_workspace_id = parent.map(str::to_owned);
            workspace
        })
        .collect();
    projected
}

fn layout(snapshot: &ClientShellSnapshot, collapsed: &[&str]) -> Vec<(String, bool)> {
    let collapsed = collapsed.iter().map(|key| key.to_string()).collect();
    workspace_entries(snapshot, &collapsed)
        .into_iter()
        .map(|entry| {
            (
                snapshot.workspaces[entry.index].workspace_id.clone(),
                entry.indented,
            )
        })
        .collect()
}

fn ids(rows: &[(&str, bool)]) -> Vec<(String, bool)> {
    rows.iter()
        .map(|(id, indented)| (id.to_string(), *indented))
        .collect()
}

#[test]
fn children_are_drawn_under_their_parent() {
    // ws_3 was spawned from ws_1 but sits after ws_2 in herdr's order.
    let snapshot = workspaces(&[None, None, Some("ws_1"), Some("ws_1")]);
    assert_eq!(
        layout(&snapshot, &[]),
        ids(&[
            ("ws_1", false),
            ("ws_3", true),
            ("ws_4", true),
            ("ws_2", false)
        ])
    );
}

#[test]
fn grandchildren_flatten_under_the_root_and_missing_parents_are_ignored() {
    let snapshot = workspaces(&[None, Some("ws_1"), Some("ws_2"), Some("gone")]);
    assert_eq!(
        layout(&snapshot, &[]),
        ids(&[
            ("ws_1", false),
            ("ws_2", true),
            ("ws_3", true),
            ("ws_4", false)
        ])
    );
}

#[test]
fn a_parent_cycle_does_not_hang_or_hide_workspaces() {
    let snapshot = workspaces(&[Some("ws_2"), Some("ws_1")]);
    assert_eq!(layout(&snapshot, &[]).len(), 2);
}

#[test]
fn collapsing_a_parent_group_keeps_only_the_focused_child() {
    let mut snapshot = workspaces(&[None, Some("ws_1"), Some("ws_1")]);
    assert_eq!(layout(&snapshot, &["parent:ws_1"]), ids(&[("ws_1", false)]));
    snapshot.workspaces[0].focused = false;
    snapshot.workspaces[2].focused = true;
    assert_eq!(
        layout(&snapshot, &["parent:ws_1"]),
        ids(&[("ws_1", false), ("ws_3", true)])
    );
}

#[test]
fn a_collapsed_parent_shows_its_childrens_most_urgent_status() {
    let mut snapshot = workspaces(&[None, Some("ws_1")]);
    snapshot.workspaces[0].agent_status = crate::api::schema::AgentStatus::Idle;
    snapshot.workspaces[1].agent_status = crate::api::schema::AgentStatus::Blocked;
    let collapsed = HashSet::from(["parent:ws_1".to_string()]);
    assert_eq!(
        displayed_workspace_status(&snapshot, &snapshot.workspaces[0], &collapsed),
        crate::api::schema::AgentStatus::Blocked
    );
}

#[test]
fn a_parent_link_wins_over_a_worktree_group() {
    let mut snapshot = workspaces(&[None, None, Some("ws_1")]);
    for (index, linked) in [(1, false), (2, true)] {
        snapshot.workspaces[index].worktree = Some(ClientShellWorktree {
            key: "repo".into(),
            label: "repo".into(),
            is_linked_worktree: linked,
        });
    }
    let roles = group_roles(&snapshot);
    // ws_2's worktree group lost its only linked member, so it is no group at all.
    assert!(roles[1].is_none());
    assert!(roles[2]
        .as_ref()
        .is_some_and(|role| role.child && !role.worktree));
    assert!(!workspace_close_is_group(
        &snapshot,
        &snapshot.workspaces[0]
    ));
}

fn rendered_text(state: &mut ClientShellState) -> String {
    let frame = state.compose(100, 40).expect("frame");
    frame
        .cells
        .chunks(frame.width as usize)
        .map(|row| {
            row.iter()
                .map(|cell| cell.symbol.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn stats() -> crate::protocol::endpoint::EndpointHostStats {
    crate::protocol::endpoint::EndpointHostStats {
        scope: "user-1001.slice".into(),
        cpu_permille: 234,
        memory_used_bytes: 11 << 30,
        memory_limit_bytes: 12 << 30,
        memory_cache_bytes: 0,
        workspaces: Vec::new(),
    }
}

#[test]
fn remote_host_stats_show_under_the_machines() {
    let (mut state, remote) = state_with_remote();
    assert!(!rendered_text(&mut state).contains("cpu"));
    assert!(state.set_endpoint_host_stats(&remote, stats()));
    let text = rendered_text(&mut state);
    assert!(text.contains("user-1001.slice"), "{text}");
    assert!(text.contains(" 23%"), "{text}");
    assert!(text.contains("11.0/12.0G"), "{text}");
    assert!(!text.contains("cache"), "no cache, no cache row: {text}");
    assert!(
        !state.set_endpoint_host_stats(&remote, stats()),
        "same stats need no repaint"
    );
}

#[test]
fn local_host_stats_are_never_shown() {
    let (mut state, _) = state_with_remote();
    assert!(!state.set_endpoint_host_stats(&ClientEndpointId::Local, stats()));
    assert!(!rendered_text(&mut state).contains("cpu"));
}

#[test]
fn remote_ram_shows_cache_apart_and_long_workspaces_wrap() {
    let (mut state, remote) = state_with_remote();
    let mut projected = snapshot();
    projected.boot_id = "remote-boot".into();
    projected.workspaces[0].label = "a rather long remote workspace name".into();
    projected.workspaces[0].tokens = vec![("ci".into(), "ci 3/7 4m".into())];
    state.set_endpoint_snapshot(&remote, Box::new(projected));
    let mut stats = stats();
    stats.memory_used_bytes = 3 << 30;
    stats.memory_cache_bytes = 5 << 30;
    stats.workspaces = vec![crate::protocol::endpoint::EndpointWorkspaceLoad {
        workspace_id: "ws_1".into(),
        memory_bytes: 3 << 30,
        oom_kills: 0,
        cpu_permille: 375,
        cpu_sources: Vec::new(),
    }];
    assert!(state.set_endpoint_host_stats(&remote, stats));
    let text = rendered_text(&mut state);
    assert!(text.contains("3.0/12.0G"), "{text}");
    assert!(text.contains("+5.0G cache"), "{text}");
    assert!(
        text.contains('▒'),
        "cache is drawn shaded in the bar: {text}"
    );
    assert!(!text.contains('…'), "nothing is cut: {text}");
    let sidebar = text
        .lines()
        .map(|line| line.split('│').next().unwrap_or("").trim_end().to_owned())
        .collect::<Vec<_>>();
    let start = sidebar
        .iter()
        .position(|line| line.ends_with("○ a rather long"))
        .unwrap_or_else(|| panic!("{}", sidebar.join("\n")));
    // Wrapped lines sit under the name, the stats get their own line, the branch its own.
    assert_eq!(
        sidebar[start + 1..start + 6]
            .iter()
            .map(|line| line.trim_start())
            .collect::<Vec<_>>(),
        [
            "remote workspace",
            "name",
            "ci 3/7 4m · 37%",
            "3.0G",
            "main"
        ],
        "{}",
        sidebar.join("\n")
    );
    let indent = |line: &str| line.len() - line.trim_start().len();
    assert_eq!(indent(&sidebar[start + 1]), indent(&sidebar[start]) + 2);
    // A click on a wrapped line still lands on the workspace.
    let hit = state
        .hits
        .workspaces
        .iter()
        .find(|hit| hit.endpoint_id == remote)
        .expect("remote workspace hit");
    assert_eq!((usize::from(hit.rect.y), hit.rect.height), (start, 6));
}

#[test]
fn memory_is_short_for_a_sidebar_row() {
    use crate::client::shell::sidebar::format_memory;
    assert_eq!(format_memory(0), "0M");
    assert_eq!(format_memory(840 << 20), "840M");
    assert_eq!(format_memory(999 << 20), "999M");
    assert_eq!(format_memory(1000 << 20), "1.0G");
    assert_eq!(format_memory((37 << 30) / 10), "3.7G");
}

#[test]
fn a_workspace_folds_its_workers_out_and_a_worker_line_goes_to_its_pane() {
    let (mut state, remote) = state_with_remote();
    let mut projected = snapshot();
    projected.boot_id = "remote-boot".into();
    let tab = projected.tabs[0].clone();
    projected.tabs = ["master", "fixer"]
        .iter()
        .enumerate()
        .map(|(index, label)| ClientShellTab {
            tab_id: format!("tab_{}", index + 1),
            number: index + 1,
            label: (*label).into(),
            ..tab.clone()
        })
        .collect();
    let agent = |pane: &str, tab: &str, status, tokens: Vec<(String, String)>| ClientShellAgent {
        pane_id: pane.into(),
        workspace_id: "ws_1".into(),
        tab_id: tab.into(),
        name: None,
        display_agent: Some("claude".into()),
        agent: Some("claude".into()),
        title: None,
        terminal_title: None,
        terminal_title_stripped: None,
        agent_status: status,
        state_change_seq: 0,
        state_labels: Vec::new(),
        tokens,
        focused: false,
    };
    // In tab order, whatever order the server lists them in.
    projected.agents = vec![
        agent(
            "pane_2",
            "tab_2",
            AgentStatus::Working,
            vec![("worker".into(), "busy · fix the tests".into())],
        ),
        agent("pane_1", "tab_1", AgentStatus::Idle, Vec::new()),
    ];
    state.set_endpoint_snapshot(&remote, Box::new(projected));
    let text = rendered_text(&mut state);
    assert!(!text.contains("fixer · busy"), "folded by default: {text}");
    let toggle = state
        .hits
        .worker_toggles
        .iter()
        .find(|(_, endpoint, _)| *endpoint == remote)
        .map(|(rect, _, _)| *rect)
        .expect("a toggle on a workspace with two agents");
    state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: toggle.x,
        row: toggle.y,
        modifiers: KeyModifiers::empty(),
    })]);
    let text = rendered_text(&mut state);
    let sidebar = text
        .lines()
        .map(|line| line.split('│').next().unwrap_or("").trim().to_owned())
        .collect::<Vec<_>>();
    let master = sidebar
        .iter()
        .position(|line| line == "○ master · idle")
        .unwrap_or_else(|| panic!("{}", sidebar.join("\n")));
    // One line a worker: its tab, then the board's state, without the task its tab holds.
    assert_eq!(
        sidebar[master + 1],
        "● fixer · busy",
        "{}",
        sidebar.join("\n")
    );
    let (line, _, pane) = state
        .hits
        .workers
        .iter()
        .find(|(_, endpoint, _)| *endpoint == remote)
        .cloned()
        .expect("worker hits");
    assert_eq!((usize::from(line.y), pane.as_str()), (master, "pane_1"));
    let fixer = state.hits.workers[1].0;
    let outcome = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: fixer.x + 4,
        row: fixer.y,
        modifiers: KeyModifiers::empty(),
    })]);
    assert!(
        matches!(
            outcome.actions.as_slice(),
            [ClientShellAction::ActivateEndpoint {
                endpoint_id,
                target: Some(ClientEndpointFocusTarget::Pane(pane)),
            }] if endpoint_id == &remote && pane == "pane_2"
        ),
        "{:?}",
        outcome.actions
    );
}

#[test]
fn a_fold_out_taller_than_the_list_is_cut_off_not_dropped() {
    let (mut state, remote) = state_with_remote();
    let mut projected = snapshot();
    projected.boot_id = "remote-boot".into();
    projected.workspaces[0].label = "big-space".into();
    let tab = projected.tabs[0].clone();
    projected.tabs = (1..=30)
        .map(|number| ClientShellTab {
            tab_id: format!("tab_{number}"),
            number,
            label: format!("T{number} a long task title that wraps"),
            ..tab.clone()
        })
        .collect();
    projected.agents = (1..=30)
        .map(|number| ClientShellAgent {
            pane_id: format!("pane_{number}"),
            workspace_id: "ws_1".into(),
            tab_id: format!("tab_{number}"),
            name: None,
            display_agent: Some("claude".into()),
            agent: Some("claude".into()),
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: AgentStatus::Working,
            state_change_seq: 0,
            state_labels: Vec::new(),
            tokens: vec![(
                "worker".into(),
                "busy · a long task title that wraps".into(),
            )],
            focused: false,
        })
        .collect();
    state.set_endpoint_snapshot(&remote, Box::new(projected));
    rendered_text(&mut state);
    let toggle = state.hits.worker_toggles.last().expect("toggle").0;
    state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: toggle.x,
        row: toggle.y,
        modifiers: KeyModifiers::empty(),
    })]);
    let text = rendered_text(&mut state);
    assert!(text.contains("big-space"), "{text}");
    let workers = text.lines().filter(|line| line.contains("● T")).count();
    assert!(workers > 3, "{text}");
    // Cut with `…`, the state kept, one line each.
    let first = text
        .lines()
        .find(|line| line.contains("● T1 "))
        .expect("T1");
    let first = first.split('│').next().unwrap_or("");
    assert!(first.contains("…") && first.contains("busy"), "{first}");
}
