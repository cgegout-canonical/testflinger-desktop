//! Terminal lifecycle, panic restoration hook, and async event loop for `tfmgr-tui`.

use crate::state::{AppState, Tab, TuiCommand};
use crate::ui::render;
use chrono::Utc;
use crossterm::event::{self, Event};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io;
use std::path::Path;
use std::time::Duration;
use testflinger_api::TestflingerClient;
use tfmgr_core::{
    HealthThresholds, JobFilter, PollPolicy, PollingCoordinator, Storage, TrackedJob,
    download_job_artifacts, list_archive_contents, validate_job_value,
};

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

/// Launch the interactive TUI and restore the terminal cleanly on exit or panic.
pub async fn run_tui(
    client: TestflingerClient,
    storage: Storage,
    artifacts_root: &Path,
) -> Result<(), tfmgr_core::CoreError> {
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        original_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let _guard = TerminalGuard;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut state = AppState::new(client.server_url().to_string());
    let coordinator = PollingCoordinator::new(
        client.clone(),
        storage.clone(),
        PollPolicy::default(),
        HealthThresholds::default(),
    );

    refresh_state(&client, &storage, &coordinator, &mut state).await;

    loop {
        terminal.draw(|f| render(f, &state))?;

        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
        {
            match state.handle_key(key) {
                TuiCommand::None => {}
                TuiCommand::Quit => break,
                TuiCommand::RefreshAll => {
                    refresh_state(&client, &storage, &coordinator, &mut state).await;
                }
                TuiCommand::SubmitJob(form) => {
                    let payload = form.to_job_json();
                    match validate_job_value(payload, &[]) {
                        Ok(report) => match client.submit_job(&report.job_json).await {
                            Ok(job_id) => {
                                let now = Utc::now().to_rfc3339();
                                let _ = storage.upsert_job(&TrackedJob {
                                    job_id: job_id.clone(),
                                    server_url: client.server_url().to_string(),
                                    job_queue: report.job_queue,
                                    label: (!form.label.trim().is_empty())
                                        .then(|| form.label.trim().to_owned()),
                                    tags: report.tags,
                                    created_at: now.clone(),
                                    last_state: Some("waiting".to_owned()),
                                    last_state_changed_at: Some(now.clone()),
                                    agent_name: None,
                                    artifact_dir: None,
                                    definition_json: serde_json::to_string(&report.job_json).ok(),
                                    updated_at: now,
                                });
                                state.active_tab = Tab::Jobs;
                                refresh_state(&client, &storage, &coordinator, &mut state).await;
                                state.status_message = format!("Started job {job_id}!");
                            }
                            Err(err) => {
                                state.status_message = format!("Could not start job: {err}");
                            }
                        },
                        Err(err) => {
                            state.status_message = format!("Please check job parameters: {err}");
                        }
                    }
                }
                TuiCommand::CancelJob(job_id) => match client.cancel_job(&job_id).await {
                    Ok(()) => {
                        let _ = storage.update_job_state(&job_id, "cancelled", None, None);
                        state.status_message = format!("Cancelled job {job_id}.");
                        refresh_state(&client, &storage, &coordinator, &mut state).await;
                    }
                    Err(err) => {
                        state.status_message = format!("Cancel failed: {err}");
                    }
                },
                TuiCommand::LoadResults(job_id) => {
                    if let Ok(Some(res)) = client.get_job_results(&job_id).await {
                        let _ = storage.cache_results(&job_id, &res);
                        state.selected_results = Some(res);
                    } else if let Ok(Some(cached)) = storage.get_cached_results(&job_id) {
                        state.selected_results = Some(cached);
                    }
                    if let Ok(Some(art)) = storage.get_artifact(&job_id) {
                        let p = std::path::PathBuf::from(&art.archive_path);
                        state.selected_artifact_entries =
                            list_archive_contents(&p).unwrap_or_default();
                        state.selected_artifact = Some(art);
                    }
                }
                TuiCommand::DownloadArtifacts(job_id) => {
                    match download_job_artifacts(&client, &storage, &job_id, artifacts_root).await {
                        Ok(Some(rec)) => {
                            let p = std::path::PathBuf::from(&rec.archive_path);
                            state.selected_artifact_entries =
                                list_archive_contents(&p).unwrap_or_default();
                            state.selected_artifact = Some(rec);
                            state.status_message = format!("Downloaded artifacts for {job_id}.");
                        }
                        Ok(None) => {
                            state.status_message = format!("No artifacts for {job_id}.");
                        }
                        Err(err) => {
                            state.status_message = format!("Artifact download failed: {err}");
                        }
                    }
                }
                TuiCommand::AssistantPrompt(prompt) => {
                    let lower = prompt.to_ascii_lowercase();
                    let reply = if lower.contains("health") {
                        refresh_state(&client, &storage, &coordinator, &mut state).await;
                        state.active_tab = Tab::Overview;
                        if let Some(h) = &state.system_health {
                            let ready = h.agent_state_counts.get("waiting").copied().unwrap_or(0);
                            format!(
                                "Server is {} ({} ms). {} devices ready across {} queues.",
                                if h.reachable { "Online" } else { "Unreachable" },
                                h.latency_ms.unwrap_or(0),
                                ready,
                                h.queues.len()
                            )
                        } else {
                            "Could not load system health right now.".to_owned()
                        }
                    } else if lower.contains("new job")
                        || lower.contains("create")
                        || lower.contains("prepare")
                    {
                        state.assistant_focused = false;
                        state.new_job_form = Some(crate::state::NewJobForm::default());
                        "Opened the guided New Test Job form for you!".to_owned()
                    } else if lower.contains("job") {
                        state.active_tab = Tab::Jobs;
                        format!("Switched to My Jobs ({} tracked).", state.jobs.len())
                    } else {
                        "Try asking: 'check health', 'show jobs', or 'new job'.".to_owned()
                    };
                    state
                        .assistant_messages
                        .push(("Assistant".to_owned(), reply));
                }
                TuiCommand::SaveLlmPreferences(prefs) => {
                    if let Err(err) = storage.set_llm_preferences(&prefs) {
                        state.status_message =
                            format!("Could not save AI model preferences: {err}");
                    }
                }
            }
        }
    }

    Ok(())
}

async fn refresh_state(
    client: &TestflingerClient,
    storage: &Storage,
    coordinator: &PollingCoordinator,
    state: &mut AppState,
) {
    if let Ok(auth) = client.auth().status().await {
        state.client_id = auth.client_id;
        state.user_role = auth.claims.map(|c| c.role);
    }
    if let Ok(health) = coordinator.poll_system_health_once().await {
        state.system_health = Some(health);
    }
    if let Ok(jobs) = storage.list_jobs(&JobFilter {
        server_url: Some(client.server_url().to_string()),
        ..Default::default()
    }) {
        state.jobs = jobs;
        if state.selected_job >= state.jobs.len() {
            state.selected_job = state.jobs.len().saturating_sub(1);
        }
    }
    if state.can_manage_admin()
        && let Ok(perms) = client.get_all_client_permissions().await
    {
        state.client_permissions = perms;
    }
    if let Ok(prefs) = storage.get_llm_preferences() {
        state.llm_prefs = prefs;
    }
    state.status_message = "Refreshed.".to_owned();
}
