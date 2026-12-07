use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use testflinger_api::{JobState, JobStatusResponse, ServerRole};
use tfmgr_core::{JobHealthClass, JobHealthReport, PollEvent, TrackedJob};
use tfmgr_tui::{AppState, PendingConfirm, Tab, TuiCommand, render};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn all_five_tabs_render_cleanly_to_test_backend() {
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut state = AppState::new("https://testflinger.canonical.com".to_owned());
    state.client_id = Some("alice@canonical.com".to_owned());
    state.user_role = Some(ServerRole::Admin);
    state.jobs.push(TrackedJob {
        job_id: "11111111-2222-3333-4444-555555555555".to_owned(),
        server_url: "https://testflinger.canonical.com".to_owned(),
        job_queue: "mir-intel-noble".to_owned(),
        label: Some("smoke".to_owned()),
        tags: vec![],
        created_at: "2026-12-07T12:00:00Z".to_owned(),
        last_state: Some("provision".to_owned()),
        last_state_changed_at: None,
        agent_name: Some("dawson-002".to_owned()),
        artifact_dir: None,
        definition_json: None,
        updated_at: "2026-12-07T12:00:00Z".to_owned(),
    });

    for tab in Tab::ALL {
        state.active_tab = tab;
        terminal.draw(|f| render(f, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let rendered: String = buffer
            .content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect();
        assert!(rendered.contains("tfmgr"));
    }
}

#[test]
fn key_navigation_confirmation_and_poll_events() {
    let mut state = AppState::new("https://testflinger.canonical.com".to_owned());
    state.jobs.push(TrackedJob {
        job_id: "job-a".to_owned(),
        server_url: "https://testflinger.canonical.com".to_owned(),
        job_queue: "q1".to_owned(),
        label: None,
        tags: vec![],
        created_at: "2026-12-07T12:00:00Z".to_owned(),
        last_state: Some("waiting".to_owned()),
        last_state_changed_at: None,
        agent_name: None,
        artifact_dir: None,
        definition_json: None,
        updated_at: "2026-12-07T12:00:00Z".to_owned(),
    });

    // Tab cycling
    assert_eq!(state.active_tab, Tab::Overview);
    state.handle_key(key(KeyCode::Tab));
    assert_eq!(state.active_tab, Tab::Jobs);

    // Cancel requires confirmation
    assert_eq!(state.handle_key(key(KeyCode::Char('c'))), TuiCommand::None);
    assert_eq!(
        state.pending_confirm,
        Some(PendingConfirm::CancelJob("job-a".to_owned()))
    );
    assert_eq!(
        state.handle_key(key(KeyCode::Char('y'))),
        TuiCommand::CancelJob("job-a".to_owned())
    );
    assert!(state.pending_confirm.is_none());

    // PollEvent updates job health
    state.apply_poll_event(PollEvent::JobStatus {
        job_id: "job-a".to_owned(),
        status: JobStatusResponse {
            job_state: Some(JobState::new("complete")),
            test_status: Some(0),
            ..Default::default()
        },
        health: JobHealthReport {
            class: JobHealthClass::Passed,
            reasons: vec![],
            failing_phase: None,
            failing_exit_code: None,
        },
    });
    assert_eq!(state.job_health.get("job-a"), Some(&JobHealthClass::Passed));

    // Help overlay opens with `?` and closes with Esc
    state.handle_key(key(KeyCode::Char('?')));
    assert!(state.show_help);
    state.handle_key(key(KeyCode::Esc));
    assert!(!state.show_help);

    // Guided New Job modal opens with `n` and submits on Enter without YAML
    state.handle_key(key(KeyCode::Char('n')));
    assert!(state.new_job_form.is_some());
    assert!(matches!(
        state.handle_key(key(KeyCode::Enter)),
        TuiCommand::SubmitJob(_)
    ));

    // Left-side Assistant pane toggles with `a` across all tabs and submits prompts
    state.handle_key(key(KeyCode::Char('a')));
    assert!(state.assistant_open && state.assistant_focused);
    for ch in "check health".chars() {
        state.handle_key(key(KeyCode::Char(ch)));
    }
    assert_eq!(
        state.handle_key(key(KeyCode::Enter)),
        TuiCommand::AssistantPrompt("check health".to_owned())
    );
    state.handle_key(key(KeyCode::Esc));
    assert!(state.assistant_open && !state.assistant_focused);

    // Model (`m`) and Effort (`e`) cycle and emit SaveLlmPreferences for SQLite sync
    assert!(matches!(
        state.handle_key(key(KeyCode::Char('m'))),
        TuiCommand::SaveLlmPreferences(_)
    ));
    assert_eq!(state.llm_prefs.model.as_deref(), Some("gpt-4o-mini"));
    assert!(matches!(
        state.handle_key(key(KeyCode::Char('e'))),
        TuiCommand::SaveLlmPreferences(_)
    ));
    assert_eq!(state.llm_prefs.reasoning_effort.as_deref(), Some("low"));

    // Quit
    assert_eq!(state.handle_key(key(KeyCode::Char('q'))), TuiCommand::Quit);
}
