use super::render::{display_width, put_right_text, put_text, ShellRenderState};
use super::*;

fn collapsed_groups_for_endpoint<'a>(
    state: &'a ShellRenderState<'_>,
    endpoint_id: &ClientEndpointId,
) -> Option<&'a HashSet<String>> {
    if endpoint_id.is_local() {
        Some(state.collapsed_groups)
    } else {
        state.remote_collapsed_groups.get(endpoint_id)
    }
}

pub(super) fn render_collapsed(
    buffer: &mut Buffer,
    area: Rect,
    config: &ClientShellConfig,
    state: &mut ShellRenderState<'_>,
    hits: &mut ShellHitMap,
) {
    let palette = &config.palette;
    super::render::render_sidebar_background(buffer, area, palette);
    let (workspace_area, divider_y, detail_area) = super::sidebar::collapsed_sidebar_sections(area);
    let mut total_rows = 0usize;
    let mut selected_row = None;
    let reveal = std::mem::take(state.reveal_navigation_workspace);
    for endpoint in state.endpoints {
        total_rows += 1;
        if state.collapsed_endpoints.contains(&endpoint.endpoint_id) {
            continue;
        }
        if let Some(snapshot) = endpoint.snapshot.as_deref() {
            if reveal {
                if let Some(target) = state
                    .selected_workspace_id
                    .filter(|target| target.endpoint_id == endpoint.endpoint_id)
                {
                    selected_row = snapshot
                        .workspaces
                        .iter()
                        .position(|workspace| workspace.workspace_id == target.workspace_id)
                        .map(|index| total_rows + index);
                }
            }
            total_rows += snapshot.workspaces.len();
        }
    }
    let height = usize::from(workspace_area.height);
    let max_scroll = total_rows.saturating_sub(height);
    *state.workspace_scroll = (*state.workspace_scroll).min(max_scroll);
    if let Some(row) = selected_row {
        if row < *state.workspace_scroll {
            *state.workspace_scroll = row;
        } else if row >= state.workspace_scroll.saturating_add(height) {
            *state.workspace_scroll = row.saturating_add(1).saturating_sub(height).min(max_scroll);
        }
    }
    hits.workspace_max_scroll = max_scroll;
    let mut skip = *state.workspace_scroll;
    let mut y = workspace_area.y;
    for (index, endpoint) in state.endpoints.iter().enumerate() {
        if y >= workspace_area.bottom() {
            break;
        }
        let rect = Rect::new(workspace_area.x, y, workspace_area.width, 1);
        let active = &endpoint.endpoint_id == state.active_endpoint_id;
        let collapsed = state.collapsed_endpoints.contains(&endpoint.endpoint_id);
        if skip > 0 {
            skip -= 1;
        } else {
            if active && collapsed {
                buffer.set_style(rect, Style::default().bg(palette.active_row_bg));
            }
            let label = if endpoint.endpoint_id.is_local() {
                "L".to_owned()
            } else {
                (index + 1).to_string()
            };
            let marker = if collapsed { "▸" } else { "▾" };
            put_text(
                buffer,
                rect.x,
                rect.y,
                rect.width.saturating_sub(1),
                &format!("{marker}{label}"),
                Style::default().fg(if endpoint.status == ClientEndpointStatus::Online {
                    palette.text
                } else {
                    palette.overlay0
                }),
            );
            let mut status_badge = Rect::default();
            if !endpoint.endpoint_id.is_local() {
                let (glyph, _, color) = endpoint_status_presentation(endpoint.status, palette);
                let width = display_width(glyph).min(rect.width);
                status_badge = Rect::new(rect.right().saturating_sub(width), rect.y, width, 1);
                put_right_text(
                    buffer,
                    rect,
                    rect.y,
                    glyph,
                    state.machine_diagnostics.badge_style(
                        endpoint,
                        palette,
                        Style::default().fg(color),
                    ),
                );
            }
            hits.machines.push(MachineHit {
                rect,
                status_badge,
                collapse_toggle: Rect::new(rect.x, rect.y, u16::from(rect.width > 1), 1),
                endpoint_id: endpoint.endpoint_id.clone(),
            });
            y = y.saturating_add(1);
        }
        if collapsed {
            continue;
        }
        let Some(snapshot) = endpoint.snapshot.as_deref() else {
            continue;
        };
        for workspace in &snapshot.workspaces {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if y >= workspace_area.bottom() {
                break;
            }
            let rect = Rect::new(workspace_area.x, y, workspace_area.width, 1);
            let focused = active && workspace.focused;
            let selected = state.selected_workspace_id.is_some_and(|target| {
                target.matches(&endpoint.endpoint_id, &workspace.workspace_id)
            });
            let selection_background = if palette.selection_bg == ratatui::style::Color::Reset {
                palette.active_row_bg
            } else {
                palette.selection_bg
            };
            if selected {
                buffer.set_style(rect, Style::default().bg(selection_background));
            } else if focused {
                buffer.set_style(
                    rect,
                    Style::default().bg(super::sidebar::workspace_active_background(
                        palette,
                        state.selected_workspace_id.is_some(),
                    )),
                );
            }
            let stale = endpoint.status != ClientEndpointStatus::Online;
            let number = format!(" {}", workspace.number);
            let number_width = super::render::display_width(&number).min(rect.width);
            let dim = if stale {
                Modifier::DIM
            } else {
                Modifier::empty()
            };
            put_text(
                buffer,
                rect.x,
                rect.y,
                number_width,
                &number,
                Style::default()
                    .fg(if focused && !stale {
                        palette.text
                    } else {
                        palette.overlay0
                    })
                    .add_modifier(dim),
            );
            put_text(
                buffer,
                rect.x.saturating_add(number_width),
                rect.y,
                rect.width.saturating_sub(number_width),
                status_icon(workspace.agent_status, config.status_indicators),
                Style::default()
                    .fg(if stale {
                        palette.overlay0
                    } else {
                        status_color(workspace.agent_status, palette)
                    })
                    .add_modifier(dim),
            );
            hits.workspaces.push(WorkspaceHit {
                rect,
                endpoint_id: endpoint.endpoint_id.clone(),
                workspace_id: workspace.workspace_id.clone(),
                indented: false,
                group_toggle: None,
            });
            y = y.saturating_add(1);
        }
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
    super::endpoint_agents::render_collapsed(
        buffer,
        detail_area,
        state.endpoints,
        state.active_endpoint_id,
        config,
        hits,
    );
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
        Style::default().fg(palette.overlay0),
    );
}

pub(super) fn render_expanded(
    buffer: &mut Buffer,
    area: Rect,
    active_snapshot: Option<&ClientShellSnapshot>,
    config: &ClientShellConfig,
    state: &mut ShellRenderState<'_>,
    hits: &mut ShellHitMap,
) {
    let palette = &config.palette;
    super::render::render_sidebar_background(buffer, area, palette);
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
        " machines",
        Style::default()
            .fg(palette.overlay0)
            .add_modifier(Modifier::BOLD),
    );
    // fork: this client installed a newer release while it ran.
    if crate::fork_update::installed_version().is_some() {
        put_text(
            buffer,
            workspace_area.x.saturating_add(10),
            workspace_area.y,
            workspace_area.width.saturating_sub(10),
            "· restart herdr",
            Style::default().fg(palette.yellow),
        );
    }

    let empty_collapsed_groups = HashSet::new();

    enum Row {
        Endpoint(usize),
        Workspace {
            endpoint: usize,
            entry: WorkspaceEntry,
        },
    }
    let mut rows = Vec::new();
    for (endpoint_index, endpoint) in state.endpoints.iter().enumerate() {
        rows.push(Row::Endpoint(endpoint_index));
        if state.collapsed_endpoints.contains(&endpoint.endpoint_id) {
            continue;
        }
        if let Some(snapshot) = endpoint.snapshot.as_deref() {
            let collapsed_groups = collapsed_groups_for_endpoint(state, &endpoint.endpoint_id)
                .unwrap_or(&empty_collapsed_groups);
            rows.extend(
                super::sidebar::workspace_entries(snapshot, collapsed_groups)
                    .into_iter()
                    .map(|entry| Row::Workspace {
                        endpoint: endpoint_index,
                        entry,
                    }),
            );
        }
    }
    let body_height = workspace_area
        .height
        .saturating_sub(WORKSPACE_HEADER_ROWS + 1);
    // fork: remote machines' CPU and memory sit under the list, above the footer.
    let stats_height = host_stats_height(state.endpoints);
    let stats_height = if body_height >= stats_height.saturating_add(MIN_LIST_ROWS_WITH_STATS) {
        stats_height
    } else {
        0
    };
    let body = Rect::new(
        workspace_area.x,
        workspace_area.y.saturating_add(WORKSPACE_HEADER_ROWS),
        workspace_area.width,
        body_height.saturating_sub(stats_height),
    );
    hits.workspace_body = body;
    // fork: a workspace's height depends on the width its rows wrap in.
    let row_heights_at = |width: u16| {
        rows.iter()
            .map(|row| match row {
                Row::Endpoint(_) => 1,
                Row::Workspace { endpoint, entry } => {
                    let endpoint = &state.endpoints[*endpoint];
                    let collapsed_groups =
                        collapsed_groups_for_endpoint(state, &endpoint.endpoint_id)
                            .unwrap_or(&empty_collapsed_groups);
                    endpoint
                        .snapshot
                        .as_deref()
                        .and_then(|snapshot| {
                            let workspace = snapshot.workspaces.get(entry.index)?;
                            let status = super::sidebar::displayed_workspace_status(
                                snapshot,
                                workspace,
                                collapsed_groups,
                            );
                            let rows = super::sidebar::workspace_rows(
                                snapshot,
                                workspace,
                                status,
                                entry.indented,
                                &config.spaces,
                                workspace_load(endpoint, &workspace.workspace_id),
                                collapsed_groups,
                                palette,
                            );
                            // The rows draw two columns in, as `nested` below.
                            Some(super::sidebar::workspace_height(
                                &rows,
                                entry,
                                width.saturating_sub(2),
                                status,
                                config.status_indicators,
                                palette,
                            ))
                        })
                        .unwrap_or(1)
                }
            })
            .collect::<Vec<_>>()
    };
    let gaps = rows
        .iter()
        .enumerate()
        .map(|(index, row)| match (row, rows.get(index + 1)) {
            (
                Row::Workspace { endpoint, .. },
                Some(Row::Workspace {
                    endpoint: next_endpoint,
                    entry,
                }),
            ) if endpoint == next_endpoint => u16::from(!entry.indented) * config.spaces.row_gap,
            _ => 0,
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
    let reveal_navigation = !body.is_empty() && std::mem::take(state.reveal_navigation_workspace);
    let reveal_focus = !body.is_empty() && std::mem::take(state.reveal_focused_workspace);
    if reveal_navigation || reveal_focus {
        let selected_row = rows.iter().position(|row| match row {
            Row::Workspace { endpoint, entry } => {
                let endpoint = &state.endpoints[*endpoint];
                endpoint
                    .snapshot
                    .as_deref()
                    .and_then(|snapshot| snapshot.workspaces.get(entry.index))
                    .is_some_and(|workspace| {
                        if reveal_navigation {
                            state.selected_workspace_id.is_some_and(|target| {
                                target.matches(&endpoint.endpoint_id, &workspace.workspace_id)
                            })
                        } else {
                            &endpoint.endpoint_id == state.active_endpoint_id
                                && active_snapshot.is_some_and(|snapshot| {
                                    snapshot.focused_workspace_id.as_deref()
                                        == Some(workspace.workspace_id.as_str())
                                })
                        }
                    })
            }
            Row::Endpoint(_) => false,
        });
        if let Some(selected_row) = selected_row {
            *state.workspace_scroll = super::scroll::list_scroll_start_to_reveal(
                &row_heights,
                &gaps,
                body.height,
                *state.workspace_scroll,
                selected_row,
            );
        }
    }
    let metrics = super::scroll::list_scroll_metrics(
        &row_heights,
        &gaps,
        body.height,
        *state.workspace_scroll,
    );
    hits.workspace_max_scroll = metrics.max_offset_from_bottom;
    hits.workspace_scroll_metrics = Some(metrics);
    *state.workspace_scroll = metrics
        .max_offset_from_bottom
        .saturating_sub(metrics.offset_from_bottom);
    let show_scrollbar = metrics.max_offset_from_bottom > 0 && body.width > 1;
    let content_width = body.width.saturating_sub(u16::from(show_scrollbar));
    let mut y = body.y;
    for (row_index, row) in rows.iter().enumerate().skip(*state.workspace_scroll) {
        match row {
            Row::Endpoint(index) => {
                if y >= body.bottom() {
                    break;
                }
                let endpoint = &state.endpoints[*index];
                let rect = Rect::new(body.x, y, content_width, 1);
                let collapsed = state.collapsed_endpoints.contains(&endpoint.endpoint_id);
                let marker = if collapsed { "▸" } else { "▾" };
                let status_badge = render_endpoint_row(
                    buffer,
                    rect,
                    marker,
                    endpoint,
                    collapsed && &endpoint.endpoint_id == state.active_endpoint_id,
                    state.machine_diagnostics,
                    palette,
                );
                hits.machines.push(MachineHit {
                    rect,
                    status_badge,
                    collapse_toggle: Rect::new(
                        rect.x.saturating_add(1),
                        rect.y,
                        u16::from(rect.width > 1),
                        1,
                    ),
                    endpoint_id: endpoint.endpoint_id.clone(),
                });
                y = y
                    .saturating_add(1)
                    .saturating_add(gaps.get(row_index).copied().unwrap_or(0));
            }
            Row::Workspace { endpoint, entry } => {
                let endpoint = &state.endpoints[*endpoint];
                let Some(snapshot) = endpoint.snapshot.as_deref() else {
                    continue;
                };
                let Some(workspace) = snapshot.workspaces.get(entry.index) else {
                    continue;
                };
                let collapsed_groups = collapsed_groups_for_endpoint(state, &endpoint.endpoint_id)
                    .unwrap_or(&empty_collapsed_groups);
                let status = super::sidebar::displayed_workspace_status(
                    snapshot,
                    workspace,
                    collapsed_groups,
                );
                let tokens = super::sidebar::workspace_rows(
                    snapshot,
                    workspace,
                    status,
                    entry.indented,
                    &config.spaces,
                    workspace_load(endpoint, &workspace.workspace_id),
                    collapsed_groups,
                    palette,
                );
                // fork: a workspace taller than the room left is drawn cut off, not dropped
                // with all after it; scrolling shows the rest.
                let height = row_heights[row_index].min(body.bottom().saturating_sub(y));
                if height == 0 {
                    break;
                }
                let rect = Rect::new(body.x, y, content_width, height);
                let nested = Rect::new(
                    rect.x.saturating_add(2),
                    rect.y,
                    rect.width.saturating_sub(2),
                    rect.height,
                );
                let endpoint_active = &endpoint.endpoint_id == state.active_endpoint_id;
                let selected = state.selected_workspace_id.is_some_and(|target| {
                    target.matches(&endpoint.endpoint_id, &workspace.workspace_id)
                });
                for (worker, pane_id) in super::sidebar::worker_hits(
                    snapshot,
                    &workspace.workspace_id,
                    collapsed_groups,
                    &tokens,
                    entry,
                    nested,
                    status,
                    config.status_indicators,
                    palette,
                ) {
                    hits.workers
                        .push((worker, endpoint.endpoint_id.clone(), pane_id));
                }
                super::sidebar::render_workspace_rows(
                    buffer,
                    nested,
                    status,
                    config.status_indicators,
                    entry,
                    tokens,
                    endpoint_active && workspace.focused,
                    selected,
                    state.selected_workspace_id.is_some(),
                    false,
                    palette,
                );
                if endpoint.status != ClientEndpointStatus::Online {
                    buffer.set_style(
                        rect,
                        Style::default()
                            .fg(palette.overlay0)
                            .add_modifier(Modifier::DIM),
                    );
                }
                let group_toggle = super::sidebar::render_parent_group_toggle(
                    buffer,
                    rect,
                    snapshot,
                    entry.index,
                    collapsed_groups,
                    palette,
                );
                if let Some((toggle, key)) = super::sidebar::render_workers_toggle(
                    buffer,
                    rect,
                    snapshot,
                    &workspace.workspace_id,
                    collapsed_groups,
                    palette,
                ) {
                    hits.worker_toggles
                        .push((toggle, endpoint.endpoint_id.clone(), key));
                }
                hits.workspaces.push(WorkspaceHit {
                    rect,
                    endpoint_id: endpoint.endpoint_id.clone(),
                    workspace_id: workspace.workspace_id.clone(),
                    indented: entry.indented,
                    group_toggle,
                });
                y = y
                    .saturating_add(height)
                    .saturating_add(gaps.get(row_index).copied().unwrap_or(0));
            }
        }
    }
    if show_scrollbar {
        let track = Rect::new(body.right().saturating_sub(1), body.y, 1, body.height);
        hits.workspace_scrollbar = track;
        super::scroll::render_list_scrollbar(buffer, track, metrics, palette);
    }

    let footer_y = workspace_area.bottom().saturating_sub(1);
    if stats_height > 0 {
        render_host_stats(
            buffer,
            Rect::new(
                workspace_area.x,
                footer_y.saturating_sub(stats_height),
                workspace_area.width,
                stats_height,
            ),
            state.endpoints,
            palette,
        );
    }
    if config.mouse_capture {
        let label = format!(" new · {}", active_endpoint_label(state));
        hits.new_workspace = Rect::new(
            workspace_area.x,
            footer_y,
            display_width(&label).min(workspace_area.width),
            u16::from(workspace_area.height > 0),
        );
        put_text(
            buffer,
            workspace_area.x,
            footer_y,
            workspace_area.width,
            &label,
            Style::default().fg(palette.overlay0),
        );
        let attention = active_snapshot.is_some_and(super::global_menu::global_menu_attention);
        let width = if attention { 8 } else { 6 }.min(workspace_area.width);
        hits.global_launcher = Rect::new(
            workspace_area.right().saturating_sub(width),
            footer_y,
            width,
            1,
        );
        put_right_text(
            buffer,
            workspace_area,
            footer_y,
            if attention { "● menu" } else { "menu" },
            Style::default().fg(if attention {
                palette.accent
            } else {
                palette.overlay0
            }),
        );
    }
    super::endpoint_agents::render_expanded(
        buffer,
        detail_area,
        active_snapshot.and_then(|snapshot| snapshot.agent_view_label.as_deref()),
        state.endpoints,
        state.active_endpoint_id,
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

/// fork: what a remote workspace's own cgroups use; Local reports nothing here.
fn workspace_load<'a>(
    endpoint: &'a ClientShellEndpoint,
    workspace_id: &str,
) -> Option<&'a crate::protocol::endpoint::EndpointWorkspaceLoad> {
    if endpoint.endpoint_id.is_local() {
        return None;
    }
    endpoint
        .host_stats
        .as_ref()?
        .workspaces
        .iter()
        .find(|load| load.workspace_id == workspace_id)
}

/// Workspace rows kept visible before the host stats give way.
const MIN_LIST_ROWS_WITH_STATS: u16 = 4;
/// A blank row, the machine name, then cpu and ram, and a cache row when there is cache.
fn host_stats_rows(stats: &crate::protocol::endpoint::EndpointHostStats) -> u16 {
    4 + u16::from(stats.memory_cache_bytes > 0)
}

fn shown_host_stats(
    endpoints: &[ClientShellEndpoint],
) -> impl Iterator<Item = (&str, &crate::protocol::endpoint::EndpointHostStats)> {
    endpoints
        .iter()
        .filter(|endpoint| {
            !endpoint.endpoint_id.is_local() && endpoint.status == ClientEndpointStatus::Online
        })
        .filter_map(|endpoint| Some((endpoint.label.as_str(), endpoint.host_stats.as_ref()?)))
}

fn host_stats_height(endpoints: &[ClientShellEndpoint]) -> u16 {
    shown_host_stats(endpoints).fold(0u16, |height, (_, stats)| {
        height.saturating_add(host_stats_rows(stats))
    })
}

fn render_host_stats(
    buffer: &mut Buffer,
    area: Rect,
    endpoints: &[ClientShellEndpoint],
    palette: &Palette,
) {
    let mut y = area.y;
    for (label, stats) in shown_host_stats(endpoints) {
        let height = host_stats_rows(stats);
        if y.saturating_add(height) > area.bottom() {
            break;
        }
        put_text(
            buffer,
            area.x,
            y + 1,
            area.width,
            &format!(" {label} · {}", stats.scope),
            Style::default().fg(palette.overlay0),
        );
        let cpu = stats.cpu_permille.min(1000);
        let memory = memory_permille(stats);
        let gib = |bytes: u64| bytes as f64 / f64::from(1u32 << 30);
        let rows = [
            ("cpu", cpu, 0, format!("{:>3}%", cpu / 10)),
            (
                "ram",
                memory,
                memory_cache_permille(stats),
                format!(
                    "{:.1}/{:.1}G",
                    gib(stats.memory_used_bytes),
                    gib(stats.memory_limit_bytes)
                ),
            ),
        ];
        for (offset, (name, permille, cache_permille, value)) in rows.into_iter().enumerate() {
            render_usage_bar(
                buffer,
                Rect::new(area.x, y + 2 + offset as u16, area.width, 1),
                name,
                permille,
                cache_permille,
                &value,
                palette,
            );
        }
        // fork: the page cache the kernel drops first, drawn shaded after ram's used part.
        if stats.memory_cache_bytes > 0 {
            put_text(
                buffer,
                area.x.saturating_add(7),
                y + 4,
                area.width.saturating_sub(7),
                &format!("+{:.1}G cache", gib(stats.memory_cache_bytes)),
                Style::default()
                    .fg(palette.overlay0)
                    .add_modifier(Modifier::DIM),
            );
        }
        y = y.saturating_add(height);
    }
}

fn memory_permille(stats: &crate::protocol::endpoint::EndpointHostStats) -> u32 {
    permille_of(stats.memory_used_bytes, stats.memory_limit_bytes)
}

fn memory_cache_permille(stats: &crate::protocol::endpoint::EndpointHostStats) -> u32 {
    permille_of(stats.memory_cache_bytes, stats.memory_limit_bytes)
}

fn permille_of(bytes: u64, limit: u64) -> u32 {
    if limit == 0 {
        return 0;
    }
    let permille = u128::from(bytes) * 1000 / u128::from(limit);
    u32::try_from(permille.min(1000)).unwrap_or(1000)
}

/// `   cpu ███░░░░░░░  23%`, coloured by how close the value is to its limit; a
/// `cache_permille` share follows the used part shaded (`▒`).
fn render_usage_bar(
    buffer: &mut Buffer,
    rect: Rect,
    name: &str,
    permille: u32,
    cache_permille: u32,
    value: &str,
    palette: &Palette,
) {
    const PREFIX: u16 = 7;
    let value_width = display_width(value);
    let bar_width = rect.width.saturating_sub(PREFIX + value_width + 3).min(20);
    let color = match permille {
        0..=699 => palette.green,
        700..=899 => palette.yellow,
        _ => palette.red,
    };
    put_text(
        buffer,
        rect.x,
        rect.y,
        rect.width,
        &format!("   {name} "),
        Style::default().fg(palette.overlay1),
    );
    let filled = (u32::from(bar_width) * permille)
        .div_ceil(1000)
        .min(u32::from(bar_width)) as u16;
    let cached = (u32::from(bar_width) * permille.saturating_add(cache_permille))
        .div_ceil(1000)
        .min(u32::from(bar_width)) as u16
        - filled;
    let bar_x = rect.x.saturating_add(PREFIX);
    if bar_width > 0 {
        put_text(
            buffer,
            bar_x,
            rect.y,
            filled,
            &"█".repeat(usize::from(filled)),
            Style::default().fg(color),
        );
        put_text(
            buffer,
            bar_x.saturating_add(filled),
            rect.y,
            cached,
            &"▒".repeat(usize::from(cached)),
            Style::default().fg(palette.overlay0),
        );
        let empty = bar_width - filled - cached;
        put_text(
            buffer,
            bar_x.saturating_add(filled + cached),
            rect.y,
            empty,
            &"░".repeat(usize::from(empty)),
            Style::default().fg(palette.surface1),
        );
    }
    let value_x = bar_x.saturating_add(bar_width).saturating_add(2);
    put_text(
        buffer,
        value_x,
        rect.y,
        rect.right().saturating_sub(value_x),
        value,
        Style::default().fg(if permille >= 900 {
            color
        } else {
            palette.subtext0
        }),
    );
}

fn active_endpoint_label<'a>(state: &'a ShellRenderState<'_>) -> &'a str {
    state
        .endpoints
        .iter()
        .find(|endpoint| &endpoint.endpoint_id == state.active_endpoint_id)
        .map_or("Local", |endpoint| endpoint.label.as_str())
}

fn render_endpoint_row(
    buffer: &mut Buffer,
    rect: Rect,
    marker: &str,
    endpoint: &ClientShellEndpoint,
    highlighted: bool,
    auth: &super::machine_diagnostics::MachineDiagnostics,
    palette: &Palette,
) -> Rect {
    if highlighted {
        buffer.set_style(rect, Style::default().bg(palette.active_row_bg));
    }
    let (glyph, state, color) = endpoint_status_presentation(endpoint.status, palette);
    let state = if endpoint.status == ClientEndpointStatus::Online {
        ""
    } else {
        state
    };
    let signal = if auth.required_for(endpoint) {
        "! auth".to_owned()
    } else if endpoint.status == ClientEndpointStatus::Attention {
        "! error".to_owned()
    } else if endpoint.endpoint_id.is_local() {
        String::new()
    } else if state.is_empty() {
        glyph.to_owned()
    } else {
        format!("{glyph} {state}")
    };
    let signal_width = display_width(&signal).min(rect.width);
    put_text(
        buffer,
        rect.x,
        rect.y,
        rect.width.saturating_sub(signal_width.saturating_add(1)),
        &format!(" {marker} {}", endpoint.label),
        Style::default()
            .fg(
                if matches!(endpoint.status, ClientEndpointStatus::Disabled) {
                    palette.overlay0
                } else {
                    palette.text
                },
            )
            .add_modifier(Modifier::BOLD),
    );
    put_right_text(
        buffer,
        rect,
        rect.y,
        &signal,
        auth.badge_style(endpoint, palette, Style::default().fg(color)),
    );
    Rect::new(
        rect.right().saturating_sub(signal_width),
        rect.y,
        signal_width,
        1,
    )
}
