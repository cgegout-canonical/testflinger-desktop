//! Plain-English, intuitive `ratatui` rendering for `tfmgr-tui` (zero raw JSON/YAML).

use crate::state::{AppState, NewJobForm, PendingConfirm, Tab};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, Tabs, Wrap};
use testflinger_api::TestPhase;

/// Render the full TUI frame from [`AppState`].
pub fn render(frame: &mut Frame<'_>, state: &AppState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(6),
            Constraint::Length(4),
        ])
        .split(frame.area());

    render_tabs(frame, chunks[0], state);

    let main_area = if state.assistant_open {
        let split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
            .split(chunks[1]);
        render_assistant_pane(frame, split[0], state);
        split[1]
    } else {
        chunks[1]
    };

    match state.active_tab {
        Tab::Overview => render_overview(frame, main_area, state),
        Tab::Jobs => render_jobs(frame, main_area, state),
        Tab::LiveMonitor => render_live_monitor(frame, main_area, state),
        Tab::ResultsArtifacts => render_results_artifacts(frame, main_area, state),
        Tab::AdminSecrets => render_admin_secrets(frame, main_area, state),
    }

    render_footer(frame, chunks[2], state);

    if let Some(form) = &state.new_job_form {
        render_new_job_modal(frame, form);
    } else if state.show_help {
        render_help_modal(frame);
    }
}

fn friendly_state(raw: Option<&str>) -> &'static str {
    match raw.unwrap_or("") {
        "waiting" => "Waiting in Queue",
        "setup" => "Preparing Machine",
        "provision" => "Installing OS",
        "firmware_update" => "Updating Firmware",
        "test" => "Running Tests",
        "allocate" => "Allocating",
        "reserve" => "Reserved (SSH)",
        "cleanup" => "Cleaning Up",
        "complete" | "completed" => "Completed",
        "cancelled" => "Cancelled",
        _ => "Pending",
    }
}

fn render_tabs(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let titles: Vec<Line<'_>> = Tab::ALL.iter().map(|t| Line::from(t.title())).collect();
    let tabs = Tabs::new(titles)
        .block(Block::default().borders(Borders::ALL).title(format!(
            " Testflinger Desktop (tfmgr) — {} ",
            state.server_url
        )))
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
    lines.push(Line::from(Span::styled(
        "Quick Start: Press `n` anytime to start a new test job, or `2` to view your jobs.",
        Style::default().fg(Color::Cyan),
    )));
    lines.push(Line::from(""));

    let account = state
        .client_id
        .as_deref()
        .unwrap_or("Not signed in (run `tfmgr auth login`)");
    let role = state
        .user_role
        .as_ref()
        .map_or_else(|| "Standard".to_owned(), ToString::to_string);
    lines.push(Line::from(format!(
        "Your Account:   {account} (Role: {role})"
    )));

    if let Some(health) = &state.system_health {
        let status_span = if health.reachable {
            Span::styled(
                "Online",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(
                "Unreachable",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )
        };
        lines.push(Line::from(vec![
            Span::raw("Server Status:  "),
            status_span,
            Span::raw(format!(
                " — {} ({} ms response)",
                health.server_version.as_deref().unwrap_or("Testflinger"),
                health.latency_ms.unwrap_or(0)
            )),
        ]));

        if !health.reachable {
            lines.push(Line::from(Span::styled(
                "VPN Hint:       Cannot read lab devices — your Canonical VPN is probably not active (https://library.canonical.com/it/use-our-vpn)",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )));
        }

        let ready = health
            .agent_state_counts
            .get("waiting")
            .copied()
            .unwrap_or(0);
        let offline = health.offline_agents.len();
        let total: usize = health.agent_state_counts.values().sum();
        let busy = total.saturating_sub(ready).saturating_sub(offline);
        lines.push(Line::from(format!(
            "Lab Devices:    {ready} ready now  |  {busy} busy  |  {offline} offline  ({total} total)"
        )));
        lines.push(Line::from(""));

        if health.warnings.is_empty() {
            lines.push(Line::from(Span::styled(
                "System Health:  All systems look healthy and ready for tests.",
                Style::default().fg(Color::Green),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                format!("Health Notices ({}):", health.warnings.len()),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )));
            for w in health.warnings.iter().take(6) {
                lines.push(Line::from(Span::styled(
                    format!("  • {w}"),
                    Style::default().fg(Color::Yellow),
                )));
            }
        }
    } else {
        lines.push(Line::from(
            "Checking server health... Press `r` to refresh.",
        ));
    }

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Home & System Health "),
        )
        .wrap(Wrap { trim: false })
        .scroll((state.scroll_offset, 0));
    frame.render_widget(para, area);
}

fn render_jobs(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.jobs.is_empty() {
        let empty = Paragraph::new(vec![
            Line::from(""),
            Line::from("You have not started any test jobs yet."),
            Line::from(""),
            Line::from(Span::styled(
                "Press `n` to open the guided New Job form (no YAML or JSON required).",
                Style::default().fg(Color::Cyan),
            )),
        ])
        .block(Block::default().borders(Borders::ALL).title(" My Jobs "));
        frame.render_widget(empty, area);
        return;
    }

    let header = Row::new([
        "Job Name",
        "Device Queue",
        "Current Stage",
        "Outcome",
        "Machine",
    ])
    .style(Style::default().add_modifier(Modifier::BOLD));

    let rows: Vec<Row<'_>> = state
        .jobs
        .iter()
        .enumerate()
        .map(|(idx, job)| {
            let health = state
                .job_health
                .get(&job.job_id)
                .map_or("Pending", |h| h.as_str());
            let style = if idx == state.selected_job {
                Style::default()
                    .bg(Color::DarkGray)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let display_name = job
                .label
                .clone()
                .unwrap_or_else(|| job.job_id.chars().take(12).collect());
            Row::new([
                Cell::from(display_name),
                Cell::from(job.job_queue.clone()),
                Cell::from(friendly_state(job.last_state.as_deref())),
                Cell::from(health.to_owned()),
                Cell::from(
                    job.agent_name
                        .clone()
                        .unwrap_or_else(|| "Pending".to_owned()),
                ),
            ])
            .style(style)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(24),
            Constraint::Length(24),
            Constraint::Length(18),
            Constraint::Length(12),
            Constraint::Min(14),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" My Jobs (↑/↓: select | Enter: view results | n: new job | c: cancel) "),
    );
    frame.render_widget(table, area);
}

fn render_live_monitor(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let mut lines: Vec<Line<'_>> = Vec::new();
    if let Some(job) = state.current_job() {
        lines.push(Line::from(format!(
            "Job: {}  |  Queue: {}  |  Stage: {}  |  Serial Log: {}",
            job.label.as_deref().unwrap_or(&job.job_id),
            job.job_queue,
            friendly_state(job.last_state.as_deref()),
            if state.show_serial { "Shown" } else { "Hidden" }
        )));
    } else {
        lines.push(Line::from(
            "No job selected yet. Go to tab 2 (My Jobs) and pick a job, or press `n` to start one.",
        ));
    }

    if let Some(res) = &state.selected_results
        && let Some(info) = &res.device_info
        && let Some(ip) = &info.device_ip
    {
        lines.push(Line::from(Span::styled(
            format!("SSH into reserved machine: ssh ubuntu@{ip}"),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(Line::from(""));

    if state.live_logs.is_empty() {
        lines.push(Line::from(
            "Waiting for live log output from the test machine...",
        ));
    } else {
        for line in &state.live_logs {
            lines.push(Line::from(line.clone()));
        }
    }

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Live Activity Monitor (s: toggle serial console | ↑/↓: scroll) "),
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
            "Overall Outcome: {}",
            friendly_state(res.job_state.as_ref().map(|s| s.as_str()))
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Step-by-Step Results:",
            Style::default().add_modifier(Modifier::BOLD),
        )));
        for phase in TestPhase::ALL {
            if let Some(code) = codes.get(&phase) {
                let (tag, color) = if *code == 0 {
                    ("[PASS]", Color::Green)
                } else {
                    ("[FAIL]", Color::Red)
                };
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(tag, Style::default().fg(color).add_modifier(Modifier::BOLD)),
                    Span::raw(format!("  {} (exit code {code})", phase_label(phase))),
                ]));
            }
        }
    } else {
        lines.push(Line::from(
            "No results loaded yet. Select a job in tab 2 and press Enter.",
        ));
    }

    lines.push(Line::from(""));
    if let Some(art) = &state.selected_artifact {
        lines.push(Line::from(Span::styled(
            format!(
                "Saved Files Bundle: {} bytes (stored at {})",
                art.size_bytes, art.archive_path
            ),
            Style::default().fg(Color::Cyan),
        )));
        for entry in &state.selected_artifact_entries {
            lines.push(Line::from(format!(
                "  • {} ({} bytes)",
                entry.path, entry.size_bytes
            )));
        }
    } else {
        lines.push(Line::from(
            "Press `d` to check for and download any files saved by this job.",
        ));
    }

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Results & Saved Files (d: download files | ↑/↓: scroll) "),
        )
        .wrap(Wrap { trim: false })
        .scroll((state.scroll_offset, 0));
    frame.render_widget(para, area);
}

fn phase_label(phase: TestPhase) -> &'static str {
    match phase {
        TestPhase::Setup => "Prepare Machine (Setup)",
        TestPhase::Provision => "Install Operating System",
        TestPhase::FirmwareUpdate => "Firmware Update",
        TestPhase::Test => "Run Test Commands",
        TestPhase::Allocate => "Allocate Devices",
        TestPhase::Reserve => "Interactive Reservation",
        TestPhase::Cleanup => "Clean Up & Release Machine",
    }
}

fn render_admin_secrets(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let llm_url = state
        .llm_prefs
        .endpoint_url
        .clone()
        .or_else(|| std::env::var("TFMGR_LLM_URL").ok())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Built-in Testflinger Assistant (no external LLM)".to_owned());
    let llm_model = state
        .llm_prefs
        .model
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Built-in / Default");
    let llm_effort = state
        .llm_prefs
        .reasoning_effort
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Default / Off");

    let mut lines = vec![
        Line::from(Span::styled(
            "AI Model Settings (synced with Web UI Settings)",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(format!("  Endpoint: {llm_url}")),
        Line::from(Span::styled(
            format!("  Model:    {llm_model}   [press `m` to cycle]"),
            Style::default().fg(Color::Cyan),
        )),
        Line::from(Span::styled(
            format!("  Effort:   {llm_effort}   [press `e` to cycle]"),
            Style::default().fg(Color::Cyan),
        )),
        Line::from(
            "  Configure custom endpoint URLs and session API keys in `tfmgr web` -> Settings.",
        ),
        Line::from(""),
        Line::from(Span::styled(
            "Secrets & Permissions",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(
            "  Secrets keep passwords/tokens out of test jobs. They are never saved locally or shown here.",
        ),
        Line::from(
            "  Use `tfmgr web` -> Settings or `tfmgr secret write <name>` to store a secret safely.",
        ),
        Line::from(""),
        Line::from(Span::styled(
            "Team Access & Permissions",
            Style::default().add_modifier(Modifier::BOLD),
        )),
    ];

    if state.can_manage_admin() {
        lines.push(Line::from(Span::styled(
            format!(
                "  Manager/Admin view active ({} accounts loaded):",
                state.client_permissions.len()
            ),
            Style::default().fg(Color::Green),
        )));
        for perm in &state.client_permissions {
            lines.push(Line::from(format!(
                "  • {:<30} Role: {}",
                perm.client_id, perm.role
            )));
        }
    } else {
        lines.push(Line::from(Span::styled(
            "  Viewing team permissions requires the Manager or Admin role.",
            Style::default().fg(Color::Yellow),
        )));
    }

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Settings (AI Model + Secrets & Permissions) "),
        )
        .wrap(Wrap { trim: false })
        .scroll((state.scroll_offset, 0));
    frame.render_widget(para, area);
}

fn render_new_job_modal(frame: &mut Frame<'_>, form: &NewJobForm) {
    let area = centered_rect(76, 70, frame.area());
    frame.render_widget(Clear, area);

    let fields = [
        (
            "1. Job Name",
            "A friendly label so you recognize this run later.",
            &form.label,
        ),
        (
            "2. Target Device Queue *",
            "Which group of lab machines should run this test (e.g. mir-intel-noble).",
            &form.queue,
        ),
        (
            "3. Ubuntu Version to Install",
            "OS installed before testing (noble = 24.04 LTS, jammy = 22.04 LTS).",
            &form.distro,
        ),
        (
            "4. Command to Run",
            "What the machine executes once it boots.",
            &form.command,
        ),
    ];

    let mut lines = vec![
        Line::from(Span::styled(
            "Fill in the parameters below — no YAML or JSON needed.",
            Style::default().fg(Color::Cyan),
        )),
        Line::from(""),
    ];

    for (idx, (label, help, val)) in fields.iter().enumerate() {
        let active = idx == form.active_field;
        let prefix = if active { "▶ " } else { "  " };
        let style = if active {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        };
        lines.push(Line::from(Span::styled(format!("{prefix}{label}"), style)));
        lines.push(Line::from(Span::styled(
            format!("    {help}"),
            Style::default().fg(Color::DarkGray),
        )));
        let cursor = if active { "█" } else { "" };
        lines.push(Line::from(format!("    [ {val}{cursor} ]")));
        lines.push(Line::from(""));
    }

    lines.push(Line::from(Span::styled(
        "Tab / ↑↓: Next field   |   Enter: Start Test Job   |   Esc: Cancel",
        Style::default().fg(Color::Green),
    )));

    let modal = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Start a New Test Job ")
                .border_style(Style::default().fg(Color::Yellow)),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(modal, area);
}

fn render_help_modal(frame: &mut Frame<'_>) {
    let area = centered_rect(72, 65, frame.area());
    frame.render_widget(Clear, area);

    let lines = vec![
        Line::from(Span::styled(
            "How to Use Testflinger Desktop",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(
            "  1–5 or Tab      Switch between Home, My Jobs, Live Monitor, Results, and Access",
        ),
        Line::from("  n               Open the guided New Test Job form (no YAML/JSON required)"),
        Line::from("  ↑ / ↓ (or j/k)  Move selection in My Jobs or scroll logs"),
        Line::from("  Enter           Open detailed Results & Files for the selected job"),
        Line::from("  c               Cancel the selected job (asks for confirmation first)"),
        Line::from("  d               Download saved artifact files on the Results tab"),
        Line::from("  r               Refresh server health and job status"),
        Line::from("  ? / Esc         Open or close this quick guide"),
        Line::from("  q or Ctrl+C     Quit cleanly"),
    ];

    let modal = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Quick Guide (Press Esc or ? to close) ")
                .border_style(Style::default().fg(Color::Cyan)),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(modal, area);
}

fn render_assistant_pane(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(4),
            Constraint::Length(3),
        ])
        .split(area);

    let model_lbl = state
        .llm_prefs
        .model
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Built-in");
    let effort_lbl = state
        .llm_prefs
        .reasoning_effort
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Auto");
    let header = Paragraph::new(vec![
        Line::from(format!("Model:  {model_lbl} (m)")),
        Line::from(format!("Effort: {effort_lbl} (e)")),
    ])
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" AI Model (synced) ")
            .border_style(Style::default().fg(Color::Cyan)),
    );
    frame.render_widget(header, chunks[0]);

    let mut lines: Vec<Line<'_>> = Vec::new();
    for (who, text) in &state.assistant_messages {
        let color = if who == "You" {
            Color::Yellow
        } else {
            Color::Cyan
        };
        lines.push(Line::from(Span::styled(
            format!("{who}:"),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )));
        for l in text.lines() {
            lines.push(Line::from(format!("  {l}")));
        }
        lines.push(Line::from(""));
    }

    let history = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Assistant (all tabs) ")
                .border_style(Style::default().fg(Color::Cyan)),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(history, chunks[1]);

    let cursor = if state.assistant_focused { "█" } else { "" };
    let input = Paragraph::new(format!("> {}{cursor}", state.assistant_input)).block(
        Block::default()
            .borders(Borders::ALL)
            .title(if state.assistant_focused {
                " Type plain English (Enter=Send, Esc=Done) "
            } else {
                " Esc done | m: model | e: effort | a: hide "
            })
            .border_style(Style::default().fg(if state.assistant_focused {
                Color::Yellow
            } else {
                Color::DarkGray
            })),
    );
    frame.render_widget(input, chunks[2]);
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let top_line = if let Some(PendingConfirm::CancelJob(id)) = &state.pending_confirm {
        format!("CONFIRM: Cancel job {id}? Press y to confirm or n to keep it running.")
    } else {
        state.status_message.clone()
    };
    let shortcuts =
        "a: Assistant | Tab/1-5: Switch view | n: New Job | r: Refresh | ?: Guide | q: Quit";
    let footer = Paragraph::new(vec![
        Line::from(top_line),
        Line::from(Span::styled(
            shortcuts,
            Style::default().fg(Color::DarkGray),
        )),
    ])
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Status & Shortcuts "),
    );
    frame.render_widget(footer, area);
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(v[1])[1]
}
