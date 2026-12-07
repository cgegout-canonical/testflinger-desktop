//! Stateless `ratatui` rendering for all five tabs of `tfmgr-tui`.

use crate::state::{AppState, PendingConfirm, Tab};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, Tabs, Wrap};
use testflinger_api::TestPhase;

/// Render the full TUI frame from [`AppState`].
pub fn render(frame: &mut Frame<'_>, state: &AppState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(3),
        ])
        .split(frame.area());

    render_tabs(frame, chunks[0], state);

    match state.active_tab {
        Tab::Overview => render_overview(frame, chunks[1], state),
        Tab::Jobs => render_jobs(frame, chunks[1], state),
        Tab::LiveMonitor => render_live_monitor(frame, chunks[1], state),
        Tab::ResultsArtifacts => render_results_artifacts(frame, chunks[1], state),
        Tab::AdminSecrets => render_admin_secrets(frame, chunks[1], state),
    }

    render_footer(frame, chunks[2], state);
}

fn render_tabs(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let titles: Vec<Line<'_>> = Tab::ALL.iter().map(|t| Line::from(t.title())).collect();
    let tabs = Tabs::new(titles)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" tfmgr — {} ", state.server_url)),
        )
        .select(state.active_tab.index())
        .highlight_style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        );
    frame.render_widget(tabs, area);
}

fn render_overview(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let mut lines = Vec::new();
    lines.push(Line::from(format!(
        "Client: {} | Role: {}",
        state.client_id.as_deref().unwrap_or("unauthenticated"),
        state
            .user_role
            .as_ref()
            .map_or_else(|| "none".to_owned(), ToString::to_string)
    )));

    if let Some(health) = &state.system_health {
        lines.push(Line::from(format!(
            "Server reachable: {} | Version: {} | Latency: {}ms",
            health.reachable,
            health.server_version.as_deref().unwrap_or("unknown"),
            health.latency_ms.unwrap_or(-1)
        )));
        lines.push(Line::from(format!(
            "Agent states: {:?}",
            health.agent_state_counts
        )));
        lines.push(Line::from(format!(
            "Offline agents: {} | Queues: {}",
            health.offline_agents.len(),
            health.queues.len()
        )));
        for w in &health.warnings {
            lines.push(Line::from(Span::styled(
                format!("WARNING: {w}"),
                Style::default().fg(Color::Red),
            )));
        }
    } else {
        lines.push(Line::from(
            "No health snapshot loaded yet. Press `r` to refresh.",
        ));
    }

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" System Health Overview "),
        )
        .wrap(Wrap { trim: false })
        .scroll((state.scroll_offset, 0));
    frame.render_widget(para, area);
}

fn render_jobs(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let header = Row::new(["Job ID", "Queue", "State", "Health", "Label"])
        .style(Style::default().add_modifier(Modifier::BOLD));

    let rows: Vec<Row<'_>> = state
        .jobs
        .iter()
        .enumerate()
        .map(|(idx, job)| {
            let health = state
                .job_health
                .get(&job.job_id)
                .map_or("unknown", |h| h.as_str());
            let style = if idx == state.selected_job {
                Style::default()
                    .bg(Color::DarkGray)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            Row::new([
                Cell::from(job.job_id.clone()),
                Cell::from(job.job_queue.clone()),
                Cell::from(
                    job.last_state
                        .clone()
                        .unwrap_or_else(|| "unknown".to_owned()),
                ),
                Cell::from(health.to_owned()),
                Cell::from(job.label.clone().unwrap_or_default()),
            ])
            .style(style)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(38),
            Constraint::Length(22),
            Constraint::Length(14),
            Constraint::Length(12),
            Constraint::Min(10),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Tracked Jobs (j/k: select, c: cancel, 4: results) "),
    );
    frame.render_widget(table, area);
}

fn render_live_monitor(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let mut lines: Vec<Line<'_>> = Vec::new();
    if let Some(job) = state.current_job() {
        lines.push(Line::from(format!(
            "Monitoring: {} (queue: {}, state: {}, serial: {})",
            job.job_id,
            job.job_queue,
            job.last_state.as_deref().unwrap_or("unknown"),
            if state.show_serial { "on" } else { "off" }
        )));
    } else {
        lines.push(Line::from("No job selected."));
    }

    if let Some(res) = &state.selected_results
        && let Some(info) = &res.device_info
        && let Some(ip) = &info.device_ip
    {
        lines.push(Line::from(Span::styled(
            format!("Reservation SSH hint: ssh ubuntu@{ip}"),
            Style::default().fg(Color::Green),
        )));
    }

    for line in &state.live_logs {
        lines.push(Line::from(line.clone()));
    }

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Live Monitor (s: toggle serial, j/k: scroll) "),
        )
        .wrap(Wrap { trim: false })
        .scroll((state.scroll_offset, 0));
    frame.render_widget(para, area);
}

fn render_results_artifacts(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let mut lines = Vec::new();
    if let Some(res) = &state.selected_results {
        let codes = res.as_status().phase_exit_codes();
        lines.push(Line::from(format!(
            "State: {}",
            res.job_state.as_ref().map_or("unknown", |s| s.as_str())
        )));
        for phase in TestPhase::ALL {
            if let Some(code) = codes.get(&phase) {
                lines.push(Line::from(format!(
                    "  phase {:<16} exit={code}",
                    phase.as_str()
                )));
            }
        }
    } else {
        lines.push(Line::from("No results loaded for the selected job."));
    }

    if let Some(art) = &state.selected_artifact {
        lines.push(Line::from(format!(
            "Artifact: {} ({} bytes, sha256: {})",
            art.archive_path, art.size_bytes, art.sha256
        )));
        for entry in &state.selected_artifact_entries {
            lines.push(Line::from(format!(
                "  {} ({} B)",
                entry.path, entry.size_bytes
            )));
        }
    } else {
        lines.push(Line::from(
            "No artifacts downloaded. Press `d` to download.",
        ));
    }

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Results & Artifacts (d: download) "),
        )
        .wrap(Wrap { trim: false })
        .scroll((state.scroll_offset, 0));
    frame.render_widget(para, area);
}

fn render_admin_secrets(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let mut lines = Vec::new();
    if state.can_manage_admin() {
        lines.push(Line::from(Span::styled(
            "Admin/Manager privileges active.",
            Style::default().fg(Color::Green),
        )));
        lines.push(Line::from(format!(
            "Client permission records loaded: {}",
            state.client_permissions.len()
        )));
        for perm in &state.client_permissions {
            lines.push(Line::from(format!(
                "  {:<30} role={}",
                perm.client_id, perm.role
            )));
        }
    } else {
        lines.push(Line::from(Span::styled(
            "Admin actions hidden: requires `admin` or `manager` role.",
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(
        "Secrets are never displayed or stored locally; use `tfmgr secret write|delete`.",
    ));

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Admin & Secrets "),
        )
        .wrap(Wrap { trim: false })
        .scroll((state.scroll_offset, 0));
    frame.render_widget(para, area);
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let text = if let Some(PendingConfirm::CancelJob(id)) = &state.pending_confirm {
        format!("CONFIRM: Cancel job {id}? [y/N]")
    } else {
        state.status_message.clone()
    };
    let footer =
        Paragraph::new(text).block(Block::default().borders(Borders::ALL).title(" Status "));
    frame.render_widget(footer, area);
}
