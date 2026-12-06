use super::*;
use ratatui::{
    text::Line,
    widgets::{Paragraph, Widget},
};

fn workspace_selection_background(palette: &Palette) -> ratatui::style::Color {
    if palette.selection_bg == ratatui::style::Color::Reset {
        palette.active_row_bg
    } else {
        palette.selection_bg
    }
}

pub(in crate::client::shell) fn workspace_active_background(
    palette: &Palette,
    navigating: bool,
) -> ratatui::style::Color {
    // The fallback cursor shares the active-row color; only fill the cursor while navigating.
    if navigating && palette.selection_bg == ratatui::style::Color::Reset {
        palette.sidebar_bg
    } else {
        palette.active_row_bg
    }
}

pub(in crate::client::shell) fn collapsed_sidebar_sections(
    area: Rect,
) -> (Rect, Option<u16>, Rect) {
    let content = Rect::new(area.x, area.y, area.width.saturating_sub(1), area.height);
    if content.is_empty() {
        return (Rect::default(), None, Rect::default());
    }
    if content.height < 7 {
        return (content, None, Rect::default());
    }
    let workspace_height = content.height.div_ceil(2);
    let divider_y = content.y + workspace_height;
    let detail_height = content.height.saturating_sub(workspace_height + 1);
    (
        Rect::new(content.x, content.y, content.width, workspace_height),
        Some(divider_y),
        Rect::new(content.x, divider_y + 1, content.width, detail_height),
    )
}

pub(crate) fn render_collapsed_sidebar(
    buffer: &mut Buffer,
    area: Rect,
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    selected_workspace_id: Option<&str>,
    hits: &mut ShellHitMap,
) {
    let palette = &config.palette;
    let selection_background = workspace_selection_background(palette);
    let active_background = workspace_active_background(palette, selected_workspace_id.is_some());
    render_sidebar_background(buffer, area, palette);
    let (workspace_area, divider_y, detail_area) = collapsed_sidebar_sections(area);
    for (index, workspace) in snapshot
        .workspaces
        .iter()
        .take(workspace_area.height as usize)
        .enumerate()
    {
        let rect = Rect::new(
            workspace_area.x,
            workspace_area.y + index as u16,
            workspace_area.width,
            1,
        );
        let selected = selected_workspace_id == Some(workspace.workspace_id.as_str());
        if selected {
            buffer.set_style(rect, Style::default().bg(selection_background));
        } else if workspace.focused {
            buffer.set_style(rect, Style::default().bg(active_background));
        }
        let number_style = if selected {
            Style::default()
                .fg(palette.overlay1)
                .bg(selection_background)
        } else if workspace.focused {
            Style::default().fg(palette.text).bg(active_background)
        } else {
            Style::default().fg(palette.overlay0)
        };
        put_text(
            buffer,
            rect.x,
            rect.y,
            rect.width.min(2),
            &format!("{:<2}", index + 1),
            number_style,
        );
        let status = workspace.agent_status;
        put_text(
            buffer,
            rect.x.saturating_add(2),
            rect.y,
            rect.width.saturating_sub(2),
            status_icon(status, config.status_indicators),
            Style::default().fg(status_color(status, palette)),
        );
        hits.workspaces.push(WorkspaceHit {
            rect,
            endpoint_id: ClientEndpointId::Local,
            workspace_id: workspace.workspace_id.clone(),
            indented: false,
            group_toggle: None,
        });
    }

    if let Some(divider_y) = divider_y {
        put_text(
            buffer,
            workspace_area.x,
            divider_y,
            workspace_area.width,
            &"─".repeat(workspace_area.width as usize),
            Style::default().fg(palette.surface_dim),
        );
    }

    let detail_content = Rect::new(
        detail_area.x,
        detail_area.y,
        detail_area.width,
        detail_area.height.saturating_sub(1),
    );
    for (index, pane_id) in super::ordered_agent_pane_ids(snapshot, config.agent_panel_sort)
        .into_iter()
        .take(detail_content.height as usize)
        .enumerate()
    {
        let Some(agent) = snapshot
            .agents
            .iter()
            .find(|agent| agent.pane_id == pane_id)
        else {
            continue;
        };
        let rect = Rect::new(
            detail_content.x,
            detail_content.y + index as u16,
            detail_content.width,
            1,
        );
        if agent.focused {
            buffer.set_style(rect, Style::default().bg(palette.active_row_bg));
        }
        put_text(
            buffer,
            rect.x,
            rect.y,
            rect.width.min(2),
            &format!("{:<2}", index + 1),
            Style::default().fg(if agent.focused {
                palette.text
            } else {
                palette.overlay0
            }),
        );
        put_text(
            buffer,
            rect.x.saturating_add(2),
            rect.y,
            rect.width.saturating_sub(2),
            status_icon(agent.agent_status, config.status_indicators),
            Style::default().fg(status_color(agent.agent_status, palette)),
        );
        hits.agents.push((rect, pane_id));
    }
    hits.sidebar_toggle = if area.is_empty() || workspace_area.width == 0 {
        Rect::default()
    } else {
        Rect::new(
            workspace_area.x + workspace_area.width / 2,
            area.bottom().saturating_sub(1),
            1,
            1,
        )
    };
    put_text(
        buffer,
        hits.sidebar_toggle.x,
        hits.sidebar_toggle.y,
        hits.sidebar_toggle.width,
        "»",
        if super::super::global_menu::global_menu_attention(snapshot) {
            Style::default()
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(palette.overlay0)
        },
    );
}

pub(crate) fn render_sidebar(
    buffer: &mut Buffer,
    area: Rect,
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    state: &mut ShellRenderState<'_>,
    hits: &mut ShellHitMap,
) {
    let palette = &config.palette;
    render_sidebar_background(buffer, area, palette);
    hits.sidebar_divider = if area.is_empty() {
        Rect::default()
    } else {
        Rect::new(area.right().saturating_sub(1), area.y, 1, area.height)
    };
    let (workspace_area, detail_area) =
        crate::ui::expanded_sidebar_sections(area, state.sidebar_section_split);
    hits.sidebar_section_divider =
        crate::ui::sidebar_section_divider_rect(area, state.sidebar_section_split);
    put_text(
        buffer,
        workspace_area.x,
        workspace_area.y,
        workspace_area.width,
        " spaces",
        Style::default()
            .fg(palette.overlay0)
            .add_modifier(Modifier::BOLD),
    );

    let entries = workspace_entries(snapshot, state.collapsed_groups);
    let body = Rect::new(
        workspace_area.x,
        workspace_area.y.saturating_add(WORKSPACE_HEADER_ROWS),
        workspace_area.width,
        workspace_area
            .height
            .saturating_sub(WORKSPACE_HEADER_ROWS + 1),
    );
    hits.workspace_body = body;
    // fork: a workspace's height depends on the width its rows wrap in.
    let row_heights_at = |width: u16| {
        entries
            .iter()
            .map(|entry| {
                snapshot
                    .workspaces
                    .get(entry.index)
                    .map(|workspace| {
                        let status =
                            displayed_workspace_status(snapshot, workspace, state.collapsed_groups);
                        let rows = workspace_rows(
                            snapshot,
                            workspace,
                            status,
                            entry.indented,
                            &config.spaces,
                            None,
                            state.collapsed_groups,
                            palette,
                        );
                        workspace_height(
                            &rows,
                            entry,
                            width,
                            status,
                            config.status_indicators,
                            palette,
                        )
                    })
                    .unwrap_or(1)
            })
            .collect::<Vec<_>>()
    };
    let gaps = entries
        .iter()
        .enumerate()
        .map(|(index, _)| {
            entries
                .get(index + 1)
                .map_or(0, |next| u16::from(!next.indented) * config.spaces.row_gap)
        })
        .collect::<Vec<_>>();
    let mut row_heights = row_heights_at(body.width);
    // fork: a scrollbar narrows the list, so rows may wrap onto more lines; they only get
    // taller, so the scrollbar stays.
    if body.width > 1
        && super::scroll::list_scroll_metrics(&row_heights, &gaps, body.height, 0)
            .max_offset_from_bottom
            > 0
    {
        row_heights = row_heights_at(body.width - 1);
    }
    let mut metrics = super::scroll::list_scroll_metrics(
        &row_heights,
        &gaps,
        body.height,
        *state.workspace_scroll,
    );
    if !body.is_empty() && std::mem::take(state.reveal_focused_workspace) {
        if let Some(target) = entries
            .iter()
            .position(|entry| snapshot.workspaces[entry.index].focused)
        {
            *state.workspace_scroll = super::scroll::list_scroll_start_to_reveal(
                &row_heights,
                &gaps,
                body.height,
                *state.workspace_scroll,
                target,
            );
            metrics = super::scroll::list_scroll_metrics(
                &row_heights,
                &gaps,
                body.height,
                *state.workspace_scroll,
            );
        }
    }
    hits.workspace_max_scroll = metrics.max_offset_from_bottom;
    hits.workspace_scroll_metrics = Some(metrics);
    *state.workspace_scroll = metrics
        .max_offset_from_bottom
        .saturating_sub(metrics.offset_from_bottom);
    let show_scrollbar = metrics.max_offset_from_bottom > 0 && body.width > 1;
    let content_width = body.width.saturating_sub(u16::from(show_scrollbar));
    let mut y = body.y;
    for (entry_position, entry) in entries.iter().enumerate().skip(*state.workspace_scroll) {
        let Some(workspace) = snapshot.workspaces.get(entry.index) else {
            continue;
        };
        let status = displayed_workspace_status(snapshot, workspace, state.collapsed_groups);
        let rows = workspace_rows(
            snapshot,
            workspace,
            status,
            entry.indented,
            &config.spaces,
            None,
            state.collapsed_groups,
            palette,
        );
        // fork: a workspace taller than the room left is drawn cut off, not dropped with all
        // after it; scrolling shows the rest.
        let row_height = row_heights[entry_position].min(body.bottom().saturating_sub(y));
        if row_height == 0 {
            break;
        }
        let rect = Rect::new(body.x, y, content_width, row_height);
        let selected = state.selected_workspace_id.is_some_and(|target| {
            target.matches(state.active_endpoint_id, &workspace.workspace_id)
        });
        let dragged = state.dragged_workspace_id == Some(workspace.workspace_id.as_str());
        if selected {
            buffer.set_style(rect, Style::default().bg(palette.selection_bg));
        } else if dragged {
            buffer.set_style(rect, Style::default().bg(palette.surface1));
        } else if workspace.focused {
            buffer.set_style(rect, Style::default().bg(palette.active_row_bg));
        }
        for (worker, pane_id) in worker_hits(
            snapshot,
            &workspace.workspace_id,
            state.collapsed_groups,
            &rows,
            entry,
            rect,
            status,
            config.status_indicators,
            palette,
        ) {
            hits.workers
                .push((worker, ClientEndpointId::Local, pane_id));
        }
        render_workspace_rows(
            buffer,
            rect,
            status,
            config.status_indicators,
            entry,
            rows,
            workspace.focused,
            selected,
            state.selected_workspace_id.is_some(),
            dragged,
            palette,
        );
        let group_toggle = render_parent_group_toggle(
            buffer,
            rect,
            snapshot,
            entry.index,
            state.collapsed_groups,
            palette,
        );
        if let Some((toggle, key)) = render_workers_toggle(
            buffer,
            rect,
            snapshot,
            &workspace.workspace_id,
            state.collapsed_groups,
            palette,
        ) {
            hits.worker_toggles
                .push((toggle, ClientEndpointId::Local, key));
        }
        hits.workspaces.push(WorkspaceHit {
            rect,
            endpoint_id: ClientEndpointId::Local,
            workspace_id: workspace.workspace_id.clone(),
            indented: entry.indented,
            group_toggle,
        });
        let gap = entries
            .get(entry_position + 1)
            .map_or(0, |next| u16::from(!next.indented) * config.spaces.row_gap);
        y = y.saturating_add(row_height + gap);
    }

    if show_scrollbar {
        let track = Rect::new(body.right().saturating_sub(1), body.y, 1, body.height);
        hits.workspace_scrollbar = track;
        super::scroll::render_list_scrollbar(buffer, track, metrics, palette);
    }

    if let Some(row) = state.workspace_drop_indicator_row.filter(|row| {
        *row >= workspace_area.y.saturating_add(1)
            && *row < workspace_area.bottom().saturating_sub(1)
    }) {
        put_text(
            buffer,
            body.x,
            row,
            body.width,
            &"─".repeat(body.width as usize),
            Style::default().fg(palette.accent),
        );
    }

    let footer_y = workspace_area.bottom().saturating_sub(1);
    if config.mouse_capture {
        hits.new_workspace = Rect::new(
            workspace_area.x,
            footer_y,
            5.min(workspace_area.width),
            u16::from(workspace_area.height > 0),
        );
        put_text(
            buffer,
            workspace_area.x,
            footer_y,
            workspace_area.width,
            " new",
            Style::default().fg(palette.overlay0),
        );
        let attention = super::super::global_menu::global_menu_attention(snapshot);
        let launcher_width = if attention { 8 } else { 6 }.min(workspace_area.width);
        hits.global_launcher = Rect::new(
            workspace_area.right().saturating_sub(launcher_width),
            footer_y,
            launcher_width,
            1,
        );
        if attention {
            let start_x = workspace_area.right().saturating_sub(6);
            put_text(
                buffer,
                start_x,
                footer_y,
                2,
                "● ",
                Style::default()
                    .fg(palette.accent)
                    .add_modifier(Modifier::BOLD),
            );
            put_text(
                buffer,
                start_x.saturating_add(2),
                footer_y,
                4,
                "menu",
                Style::default().fg(palette.overlay0),
            );
        } else {
            put_right_text(
                buffer,
                workspace_area,
                footer_y,
                "menu",
                Style::default().fg(palette.overlay0),
            );
        }
    }

    super::render_agent_panel(
        buffer,
        detail_area,
        snapshot,
        config,
        state.agent_scroll,
        hits,
    );

    hits.sidebar_toggle = Rect::new(
        area.right().saturating_sub(2),
        area.bottom().saturating_sub(1),
        u16::from(area.width > 1),
        u16::from(area.height > 0),
    );
    put_text(
        buffer,
        hits.sidebar_toggle.x,
        hits.sidebar_toggle.y,
        hits.sidebar_toggle.width,
        "«",
        Style::default().fg(palette.overlay0),
    );
}

/// How one workspace sits in a sidebar group.
///
/// A parent link (`parent_workspace_id`, set by `workspace create --parent`) wins over
/// git worktree membership, so a workspace spawned from another one is drawn under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::client::shell) struct GroupRole {
    pub(in crate::client::shell) key: String,
    pub(in crate::client::shell) child: bool,
    pub(in crate::client::shell) worktree: bool,
}

/// Longest parent chain followed; deeper chains and cycles stop here.
const MAX_PARENT_DEPTH: usize = 8;

fn parent_root(
    snapshot: &ClientShellSnapshot,
    ids: &HashMap<&str, usize>,
    index: usize,
) -> Option<usize> {
    let mut current = index;
    for _ in 0..MAX_PARENT_DEPTH {
        let parent = snapshot.workspaces[current]
            .parent_workspace_id
            .as_deref()
            .and_then(|id| ids.get(id).copied())
            .filter(|parent| *parent != index);
        match parent {
            Some(parent) => current = parent,
            None => break,
        }
    }
    (current != index).then_some(current)
}

pub(in crate::client::shell) fn group_roles(
    snapshot: &ClientShellSnapshot,
) -> Vec<Option<GroupRole>> {
    let ids = snapshot
        .workspaces
        .iter()
        .enumerate()
        .map(|(index, workspace)| (workspace.workspace_id.as_str(), index))
        .collect::<HashMap<_, _>>();
    let mut roles = vec![None; snapshot.workspaces.len()];
    for index in 0..snapshot.workspaces.len() {
        let Some(root) = parent_root(snapshot, &ids, index) else {
            continue;
        };
        let key = format!("parent:{}", snapshot.workspaces[root].workspace_id);
        roles[root] = Some(GroupRole {
            key: key.clone(),
            child: false,
            worktree: false,
        });
        roles[index] = Some(GroupRole {
            key,
            child: true,
            worktree: false,
        });
    }
    let mut worktree_kinds = HashMap::<&str, (bool, bool)>::new();
    for (index, workspace) in snapshot.workspaces.iter().enumerate() {
        if roles[index].is_some() {
            continue;
        }
        if let Some(worktree) = &workspace.worktree {
            let kinds = worktree_kinds.entry(&worktree.key).or_default();
            if worktree.is_linked_worktree {
                kinds.1 = true;
            } else {
                kinds.0 = true;
            }
        }
    }
    for (index, workspace) in snapshot.workspaces.iter().enumerate() {
        if roles[index].is_some() {
            continue;
        }
        let Some(worktree) = &workspace.worktree else {
            continue;
        };
        if worktree_kinds.get(worktree.key.as_str()) == Some(&(true, true)) {
            roles[index] = Some(GroupRole {
                key: worktree.key.clone(),
                child: worktree.is_linked_worktree,
                worktree: true,
            });
        }
    }
    roles
}

pub(crate) fn workspace_entries(
    snapshot: &ClientShellSnapshot,
    collapsed_groups: &HashSet<String>,
) -> Vec<WorkspaceEntry> {
    let roles = group_roles(snapshot);
    let mut members = HashMap::<&str, Vec<usize>>::new();
    for (index, role) in roles.iter().enumerate() {
        if let Some(role) = role {
            members.entry(&role.key).or_default().push(index);
        }
    }
    let mut emitted = HashSet::<&str>::new();
    let mut entries = Vec::new();
    for (index, role) in roles.iter().enumerate() {
        let Some(role) = role else {
            entries.push(WorkspaceEntry {
                index,
                indented: false,
                last_child: false,
            });
            continue;
        };
        if !emitted.insert(&role.key) {
            continue;
        }
        let Some(group_members) = members.get(role.key.as_str()) else {
            continue;
        };
        let is_child = |member: &usize| roles[*member].as_ref().is_some_and(|role| role.child);
        for parent in group_members
            .iter()
            .copied()
            .filter(|member| !is_child(member))
        {
            entries.push(WorkspaceEntry {
                index: parent,
                indented: false,
                last_child: false,
            });
        }
        if collapsed_groups.contains(&role.key) {
            if let Some(active) = group_members
                .iter()
                .copied()
                .find(|member| is_child(member) && snapshot.workspaces[*member].focused)
            {
                entries.push(WorkspaceEntry {
                    index: active,
                    indented: true,
                    last_child: true,
                });
            }
            continue;
        }
        let children = group_members
            .iter()
            .copied()
            .filter(is_child)
            .collect::<Vec<_>>();
        for (child_index, child) in children.iter().enumerate() {
            entries.push(WorkspaceEntry {
                index: *child,
                indented: true,
                last_child: child_index + 1 == children.len(),
            });
        }
    }
    entries
}

fn parent_group_key(snapshot: &ClientShellSnapshot, index: usize) -> Option<String> {
    group_roles(snapshot)
        .get(index)?
        .as_ref()
        .filter(|role| !role.child)
        .map(|role| role.key.clone())
}

pub(in crate::client::shell) fn workspace_close_is_group(
    snapshot: &ClientShellSnapshot,
    workspace: &ClientShellWorkspace,
) -> bool {
    // Closing a parent-linked group's head closes only that workspace; its
    // children move back to the top level. Only worktree groups close together.
    let Some(index) = snapshot
        .workspaces
        .iter()
        .position(|candidate| candidate.workspace_id == workspace.workspace_id)
    else {
        return false;
    };
    if group_roles(snapshot)
        .get(index)
        .and_then(Option::as_ref)
        .is_some_and(|role| !role.worktree)
    {
        return false;
    }
    let Some(worktree) = workspace
        .worktree
        .as_ref()
        .filter(|worktree| !worktree.is_linked_worktree)
    else {
        return false;
    };
    let mut has_child = false;
    for member in &snapshot.workspaces {
        if member.workspace_id == workspace.workspace_id {
            continue;
        }
        if let Some(candidate) = member
            .worktree
            .as_ref()
            .filter(|candidate| candidate.key == worktree.key)
        {
            if !candidate.is_linked_worktree {
                return false;
            }
            has_child = true;
        }
    }
    has_child
}

pub(in crate::client::shell) fn render_parent_group_toggle(
    buffer: &mut Buffer,
    workspace_rect: Rect,
    snapshot: &ClientShellSnapshot,
    workspace_index: usize,
    collapsed_groups: &HashSet<String>,
    palette: &Palette,
) -> Option<(Rect, String)> {
    let key = parent_group_key(snapshot, workspace_index)?;
    let toggle = Rect::new(
        workspace_rect.right().saturating_sub(1),
        workspace_rect.y,
        1,
        1,
    );
    put_text(
        buffer,
        toggle.x,
        toggle.y,
        toggle.width,
        if collapsed_groups.contains(&key) {
            "▸"
        } else {
            "▾"
        },
        Style::default().fg(palette.accent),
    );
    Some((toggle, key))
}

pub(in crate::client::shell) fn displayed_workspace_status(
    snapshot: &ClientShellSnapshot,
    workspace: &ClientShellWorkspace,
    collapsed_groups: &HashSet<String>,
) -> crate::api::schema::AgentStatus {
    let roles = group_roles(snapshot);
    let Some(key) = snapshot
        .workspaces
        .iter()
        .position(|candidate| candidate.workspace_id == workspace.workspace_id)
        .and_then(|index| roles.get(index)?.as_ref())
        .filter(|role| !role.child)
        .map(|role| role.key.as_str())
    else {
        return workspace.agent_status;
    };
    if !collapsed_groups.contains(key) {
        return workspace.agent_status;
    }
    snapshot
        .workspaces
        .iter()
        .zip(&roles)
        .filter(|(candidate, role)| {
            role.as_ref().is_some_and(|role| {
                role.key == key && (role.child || candidate.workspace_id == workspace.workspace_id)
            })
        })
        .map(|(candidate, _)| candidate.agent_status)
        .max_by_key(|status| status_priority(*status))
        .unwrap_or(workspace.agent_status)
}

pub(in crate::client::shell) fn workspace_rows(
    snapshot: &ClientShellSnapshot,
    workspace: &ClientShellWorkspace,
    status: crate::api::schema::AgentStatus,
    indented: bool,
    config: &SpacesSidebarConfig,
    load: Option<&crate::protocol::endpoint::EndpointWorkspaceLoad>,
    open: &HashSet<String>,
    palette: &Palette,
) -> Vec<Vec<crate::ui::ResolvedToken>> {
    let label = if indented && !workspace.custom_label {
        workspace
            .branch
            .as_deref()
            .and_then(|branch| branch.strip_prefix("worktree/").or(Some(branch)))
            .unwrap_or(&workspace.label)
    } else {
        &workspace.label
    };
    let mut token_values = workspace.tokens.iter().cloned().collect::<HashMap<_, _>>();
    // fork: without a `ci` of its own, the workspace shows one its agents report, such
    // as a CI watcher's `ci <eta>` while a pipeline runs.
    if !token_values.contains_key("ci") {
        if let Some(ci) = snapshot
            .agents
            .iter()
            .filter(|agent| agent.workspace_id == workspace.workspace_id)
            .find_map(|agent| agent.tokens.iter().find(|(key, _)| key == "ci"))
        {
            token_values.insert("ci".into(), ci.1.clone());
        }
    }
    // fork: a remote workspace's own memory, OOM kills and CPU, as `$mem`, `$oom` and
    // `$cpu` (from 1% of one CPU, so an idle workspace shows none).
    if let Some(load) = load {
        token_values.insert("mem".into(), format_memory(load.memory_bytes));
        if load.cpu_permille >= 10 {
            token_values.insert("cpu".into(), format!("{}%", load.cpu_permille / 10));
        }
        if load.oom_kills > 0 {
            token_values.insert("oom".into(), format!("oom×{}", load.oom_kills));
        }
    }
    let mut rows = crate::ui::sidebar_space_rows(
        config,
        crate::ui::SpaceTokenContext {
            workspace: label,
            branch: workspace.branch.as_deref(),
            state_text: status_text(status),
            ahead_behind: workspace.git_ahead_behind,
            tokens: &token_values,
            suppress_git_details: indented,
        },
    );
    if open.contains(&workers_key(&workspace.workspace_id)) {
        rows.extend(
            workspace_workers(snapshot, &workspace.workspace_id)
                .into_iter()
                .map(|agent| worker_row(snapshot, agent, palette)),
        );
    }
    rows
}

/// fork: the key of a workspace's workers fold-out in the sidebar's fold set, where it
/// means open, as a group's key there means folded.
fn workers_key(workspace_id: &str) -> String {
    format!("workers:{workspace_id}")
}

/// fork: a workspace's agents in tab order, for its workers fold-out; none with fewer
/// than two, which the workspace's own row already shows.
fn workspace_workers<'a>(
    snapshot: &'a ClientShellSnapshot,
    workspace_id: &str,
) -> Vec<&'a crate::protocol::ClientShellAgent> {
    let tab_number = |tab_id: &str| {
        snapshot
            .tabs
            .iter()
            .find(|tab| tab.tab_id == tab_id)
            .map_or(usize::MAX, |tab| tab.number)
    };
    let mut agents = snapshot
        .agents
        .iter()
        .filter(|agent| agent.workspace_id == workspace_id)
        .collect::<Vec<_>>();
    if agents.len() < 2 {
        return Vec::new();
    }
    agents.sort_by_key(|agent| tab_number(&agent.tab_id));
    agents
}

/// fork: one worker's line, `● <tab> · <state>`, cut to one line: its tab's name, then the
/// state of its pane's `worker` token (`busy · <task>`, set by a coordinator, whose task the
/// tab's name already holds), else its agent's. Only the dot takes the state's colour: the
/// board's (`blocked`, `busy`, `wait`, `done`, as the counts above), else the agent's.
fn worker_row(
    snapshot: &ClientShellSnapshot,
    agent: &crate::protocol::ClientShellAgent,
    palette: &Palette,
) -> Vec<crate::ui::ResolvedToken> {
    use crate::ui::{ResolvedToken, ResolvedTokenKind};
    let name = snapshot
        .tabs
        .iter()
        .find(|tab| tab.tab_id == agent.tab_id)
        .map(|tab| tab.label.as_str())
        .or(agent.name.as_deref())
        .or(agent.display_agent.as_deref())
        .unwrap_or("agent");
    let board = agent
        .tokens
        .iter()
        .find(|(key, _)| key == "worker")
        .map(|(_, value)| value.split(" · ").next().unwrap_or(value));
    let colour = match board {
        Some("blocked") => palette.red,
        Some("busy") => palette.blue,
        Some("wait") => palette.yellow,
        Some("done") => palette.green,
        _ => status_color(agent.agent_status, palette),
    };
    let style = |fg, dim| crate::config::SidebarTokenStyle {
        fg,
        bold: None,
        dim: Some(dim),
    };
    vec![
        ResolvedToken {
            kind: ResolvedTokenKind::Icon(status_dot(agent.agent_status).into()),
            style: style(
                crate::config::SidebarTokenColor::from_ratatui(colour),
                false,
            ),
        },
        ResolvedToken {
            kind: ResolvedTokenKind::Custom(name.to_owned()),
            style: style(None, false),
        },
        ResolvedToken {
            kind: ResolvedTokenKind::Custom(
                board.unwrap_or(status_text(agent.agent_status)).to_owned(),
            ),
            style: style(None, true),
        },
    ]
}

/// fork: the workers fold-out's toggle, left of a group's, on a workspace with two or
/// more agents.
pub(in crate::client::shell) fn render_workers_toggle(
    buffer: &mut Buffer,
    workspace_rect: Rect,
    snapshot: &ClientShellSnapshot,
    workspace_id: &str,
    open: &HashSet<String>,
    palette: &Palette,
) -> Option<(Rect, String)> {
    if workspace_workers(snapshot, workspace_id).is_empty() || workspace_rect.width < 3 {
        return None;
    }
    let key = workers_key(workspace_id);
    let toggle = Rect::new(workspace_rect.right() - 2, workspace_rect.y, 1, 1);
    put_text(
        buffer,
        toggle.x,
        toggle.y,
        1,
        if open.contains(&key) { "▾" } else { "▸" },
        Style::default().fg(palette.overlay1),
    );
    Some((toggle, key))
}

/// fork: where each open worker line of a workspace drawn in `area` is, with its pane,
/// for a click to focus it. The worker rows are the workspace's last rows.
pub(in crate::client::shell) fn worker_hits(
    snapshot: &ClientShellSnapshot,
    workspace_id: &str,
    open: &HashSet<String>,
    rows: &[Vec<crate::ui::ResolvedToken>],
    entry: &WorkspaceEntry,
    area: Rect,
    status: crate::api::schema::AgentStatus,
    indicators: crate::config::StatusIndicatorStyle,
    palette: &Palette,
) -> Vec<(Rect, String)> {
    if !open.contains(&workers_key(workspace_id)) {
        return Vec::new();
    }
    let workers = workspace_workers(snapshot, workspace_id);
    let lines = workspace_row_lines(
        rows, entry, area.width, status, indicators, false, false, palette,
    );
    let first = rows.len().saturating_sub(workers.len());
    let mut y = area.y + lines[..first].iter().map(Vec::len).sum::<usize>() as u16;
    let mut hits = Vec::new();
    for (agent, row_lines) in workers.iter().zip(&lines[first..]) {
        let height = (row_lines.len() as u16).min(area.bottom().saturating_sub(y));
        if height == 0 {
            break;
        }
        hits.push((
            Rect::new(area.x, y, area.width, height),
            agent.pane_id.clone(),
        ));
        y += height;
    }
    hits
}

/// `840M`, `1.2G`: short enough for a sidebar row.
pub(in crate::client::shell) fn format_memory(bytes: u64) -> String {
    const MIB: u64 = 1 << 20;
    if bytes < 1000 * MIB {
        format!("{}M", bytes / MIB)
    } else {
        format!("{:.1}G", bytes as f64 / (1u64 << 30) as f64)
    }
}

/// Columns before a workspace's text: its first line after the tree branch or a space for
/// the state icon, the lines after it under that text.
fn workspace_line_prefix(entry: &WorkspaceEntry, line: usize) -> (&'static str, u16) {
    match (entry.indented, line, entry.last_child) {
        (true, 0, true) => ("   └─ ", 6),
        (true, 0, false) => ("   ├─ ", 6),
        (true, _, true) => ("        ", 8),
        (true, _, false) => ("   │    ", 8),
        (false, 0, _) => ("", 1),
        (false, _, _) => ("", 3),
    }
}

/// fork: a workspace's rows as the lines they wrap into in an area `width` wide.
fn workspace_lines(
    rows: &[Vec<crate::ui::ResolvedToken>],
    entry: &WorkspaceEntry,
    width: u16,
    status: crate::api::schema::AgentStatus,
    indicators: crate::config::StatusIndicatorStyle,
    focused: bool,
    dragged: bool,
    palette: &Palette,
) -> Vec<Vec<ratatui::text::Span<'static>>> {
    workspace_row_lines(
        rows, entry, width, status, indicators, focused, dragged, palette,
    )
    .concat()
}

/// fork: each of a workspace's rows as the lines it wraps into.
fn workspace_row_lines(
    rows: &[Vec<crate::ui::ResolvedToken>],
    entry: &WorkspaceEntry,
    width: u16,
    status: crate::api::schema::AgentStatus,
    indicators: crate::config::StatusIndicatorStyle,
    focused: bool,
    dragged: bool,
    palette: &Palette,
) -> Vec<Vec<Vec<ratatui::text::Span<'static>>>> {
    let highlighted = focused || dragged;
    let workspace_style = Style::default()
        .fg(if highlighted {
            palette.text
        } else {
            palette.subtext0
        })
        .add_modifier(if highlighted {
            Modifier::BOLD
        } else {
            Modifier::empty()
        });
    let secondary_style = Style::default().fg(if focused {
        palette.mauve
    } else {
        palette.overlay0
    });
    // Two columns stay free on the right, as upstream leaves them.
    let text_width =
        |line| usize::from(width.saturating_sub(2 + workspace_line_prefix(entry, line).1));
    rows.iter()
        .enumerate()
        .map(|(row_index, row)| {
            // fork: a worker's line is cut with `…`, not wrapped, so a long fold-out stays short.
            let worker = matches!(
                row.first(),
                Some(crate::ui::ResolvedToken {
                    kind: crate::ui::ResolvedTokenKind::Icon(_),
                    ..
                })
            );
            crate::ui::wrapped_token_lines(
                row,
                (
                    status_icon(status, indicators),
                    Style::default().fg(status_color(status, palette)),
                ),
                Style::default().fg(status_color(status, palette)),
                workspace_style,
                secondary_style,
                Style::default().fg(palette.overlay1),
                palette,
                text_width(row_index),
                if worker { 0 } else { text_width(1) },
            )
        })
        .collect()
}

/// fork: lines a workspace takes in an area `width` wide, its wrapped rows included.
pub(in crate::client::shell) fn workspace_height(
    rows: &[Vec<crate::ui::ResolvedToken>],
    entry: &WorkspaceEntry,
    width: u16,
    status: crate::api::schema::AgentStatus,
    indicators: crate::config::StatusIndicatorStyle,
    palette: &Palette,
) -> u16 {
    let lines = workspace_lines(
        rows, entry, width, status, indicators, false, false, palette,
    );
    lines.len().clamp(1, usize::from(u16::MAX)) as u16
}

pub(in crate::client::shell) fn render_workspace_rows(
    buffer: &mut Buffer,
    area: Rect,
    status: crate::api::schema::AgentStatus,
    indicators: crate::config::StatusIndicatorStyle,
    entry: &WorkspaceEntry,
    rows: Vec<Vec<crate::ui::ResolvedToken>>,
    focused: bool,
    selected: bool,
    navigating: bool,
    dragged: bool,
    palette: &Palette,
) {
    let lines = workspace_lines(
        &rows, entry, area.width, status, indicators, focused, dragged, palette,
    );
    for (line_index, spans) in lines.into_iter().enumerate() {
        let y = area.y + line_index as u16;
        if y >= area.bottom() {
            break;
        }
        let (prefix, prefix_width) = workspace_line_prefix(entry, line_index);
        put_segment(
            buffer,
            area.x,
            y,
            area.right(),
            prefix,
            Style::default().fg(palette.overlay0),
        );
        let x = area.x.saturating_add(prefix_width);
        Paragraph::new(Line::from(spans)).render(
            Rect::new(x, y, area.right().saturating_sub(2).saturating_sub(x), 1),
            buffer,
        );
    }

    let background = if selected {
        Some(workspace_selection_background(palette))
    } else if dragged {
        Some(palette.surface1)
    } else if focused {
        Some(workspace_active_background(palette, navigating))
    } else {
        None
    };
    if let Some(background) = background {
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                buffer[(x, y)].set_bg(background);
            }
        }
    }
}
