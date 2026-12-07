//! Exhaustive end-to-end and edge-case tests for `tfmgr-tui` (50 tests).

use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use std::collections::BTreeMap;
use testflinger_api::{
    ClientPermissions, DeviceInfo, JobResultsResponse, JobState, JobStatusResponse, LogType,
    ServerRole, TestPhase,
};
use tfmgr_core::{
    ArchiveEntryInfo, ArtifactRecord, JobHealthClass, JobHealthReport, LogChunk, OfflineAgentInfo,
    PollEvent, Storage, SystemHealthReport, TrackedJob,
};
use tfmgr_tui::state::{EFFORT_PRESETS, MODEL_PRESETS};
use tfmgr_tui::{AppState, NewJobForm, PendingConfirm, Tab, TuiCommand, render};

fn k(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

fn render_to_string(state: &AppState, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| render(f, state)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect()
}

fn sample_job(id: &str, queue: &str, state: &str, label: Option<&str>) -> TrackedJob {
    TrackedJob {
        job_id: id.to_owned(),
        server_url: "https://testflinger.canonical.com".to_owned(),
        job_queue: queue.to_owned(),
        label: label.map(ToOwned::to_owned),
        tags: vec!["smoke".to_owned()],
        created_at: "2026-12-07T12:00:00Z".to_owned(),
        last_state: Some(state.to_owned()),
        last_state_changed_at: None,
        agent_name: Some("dawson-002".to_owned()),
        artifact_dir: None,
        definition_json: None,
        updated_at: "2026-12-07T12:00:00Z".to_owned(),
    }
}

// --- 1. Tab Navigation & Rendering Across Terminal Sizes (12 tests) ---

#[test]
fn tui_e2e_01_initial_tab_is_overview() {
    let s = AppState::new("https://tf.local".to_owned());
    assert_eq!(s.active_tab, Tab::Overview);
}

#[test]
fn tui_e2e_02_tab_cycles_forward_through_all_five_tabs_and_wraps() {
    let mut s = AppState::new("https://tf.local".to_owned());
    for expected in [
        Tab::Jobs,
        Tab::LiveMonitor,
        Tab::ResultsArtifacts,
        Tab::AdminSecrets,
        Tab::Overview,
    ] {
        s.handle_key(k(KeyCode::Tab));
        assert_eq!(s.active_tab, expected);
    }
}

#[test]
fn tui_e2e_03_backtab_cycles_backward_and_wraps() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::BackTab));
    assert_eq!(s.active_tab, Tab::AdminSecrets);
    s.handle_key(k(KeyCode::BackTab));
    assert_eq!(s.active_tab, Tab::ResultsArtifacts);
}

#[test]
fn tui_e2e_04_number_keys_jump_directly_to_each_tab() {
    let mut s = AppState::new("https://tf.local".to_owned());
    for (ch, tab) in [
        ('1', Tab::Overview),
        ('2', Tab::Jobs),
        ('3', Tab::LiveMonitor),
        ('4', Tab::ResultsArtifacts),
        ('5', Tab::AdminSecrets),
    ] {
        s.handle_key(k(KeyCode::Char(ch)));
        assert_eq!(s.active_tab, tab);
    }
}

#[test]
fn tui_e2e_05_switching_tabs_resets_scroll_offset() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.scroll_offset = 15;
    s.handle_key(k(KeyCode::Tab));
    assert_eq!(s.scroll_offset, 0);
}

#[test]
fn tui_e2e_06_render_all_tabs_at_tiny_terminal_size_no_panic() {
    let mut s = AppState::new("https://tf.local".to_owned());
    for tab in Tab::ALL {
        s.active_tab = tab;
        let out = render_to_string(&s, 40, 12);
        assert!(!out.is_empty());
    }
}

#[test]
fn tui_e2e_07_render_all_tabs_at_wide_terminal_size_with_assistant_open() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.assistant_open = true;
    for tab in Tab::ALL {
        s.active_tab = tab;
        let out = render_to_string(&s, 180, 50);
        assert!(out.contains("Assistant"));
    }
}

#[test]
fn tui_e2e_08_overview_shows_online_status_and_device_counts() {
    let mut s = AppState::new("https://tf.local".to_owned());
    let mut counts = BTreeMap::new();
    counts.insert("waiting".to_owned(), 12);
    counts.insert("provision".to_owned(), 3);
    counts.insert("offline".to_owned(), 2);
    s.system_health = Some(SystemHealthReport {
        server_url: "https://tf.local".to_owned(),
        captured_at: Utc::now(),
        reachable: true,
        server_version: Some("v1.5.0".to_owned()),
        latency_ms: Some(42),
        auth_valid: true,
        consecutive_errors: 0,
        agent_state_counts: counts,
        offline_agents: vec![
            OfflineAgentInfo {
                name: "off-1".to_owned(),
                comment: Some("psu".to_owned()),
            },
            OfflineAgentInfo {
                name: "off-2".to_owned(),
                comment: None,
            },
        ],
        queues: vec![],
        warnings: vec![],
    });
    let out = render_to_string(&s, 110, 30);
    assert!(out.contains("Online"));
    assert!(out.contains("12 ready now"));
    assert!(out.contains("All systems look healthy"));
}

#[test]
fn tui_e2e_09_overview_shows_unreachable_and_warnings() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.system_health = Some(SystemHealthReport {
        server_url: "https://tf.local".to_owned(),
        captured_at: Utc::now(),
        reachable: false,
        server_version: None,
        latency_ms: None,
        auth_valid: false,
        consecutive_errors: 3,
        agent_state_counts: BTreeMap::new(),
        offline_agents: vec![],
        queues: vec![],
        warnings: vec!["queue `q1` has no available agents".to_owned()],
    });
    let out = render_to_string(&s, 110, 30);
    assert!(out.contains("Unreachable"));
    assert!(out.contains("Health Notices (1)"));
}

#[test]
fn tui_e2e_10_empty_jobs_tab_shows_friendly_empty_state() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Jobs;
    let out = render_to_string(&s, 100, 25);
    assert!(out.contains("You have not started any test jobs yet"));
}

#[test]
fn tui_e2e_11_populated_jobs_tab_displays_plain_english_stage() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Jobs;
    s.jobs.push(sample_job(
        "j1",
        "mir-intel-noble",
        "provision",
        Some("My Noble Run"),
    ));
    let out = render_to_string(&s, 110, 25);
    assert!(out.contains("My Noble Run"));
    assert!(out.contains("Installing OS"));
}

#[test]
fn tui_e2e_12_settings_tab_hides_admin_list_for_contributor_and_shows_for_admin() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::AdminSecrets;
    s.user_role = Some(ServerRole::Contributor);
    let out_contrib = render_to_string(&s, 110, 30);
    assert!(out_contrib.contains("requires the Manager or Admin role"));

    s.user_role = Some(ServerRole::Admin);
    s.client_permissions.push(ClientPermissions {
        client_id: "bot-1".to_owned(),
        max_priority: None,
        allowed_queues: None,
        max_reservation_time: None,
        role: "manager".to_owned(),
        email: None,
    });
    let out_admin = render_to_string(&s, 110, 30);
    assert!(out_admin.contains("bot-1"));
}

// --- 2. Selection, Scrolling, Cancel Confirmation & Results/Artifacts (12 tests) ---

#[test]
fn tui_e2e_13_job_selection_clamps_at_bounds() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Jobs;
    s.jobs.push(sample_job("j1", "q1", "waiting", None));
    s.jobs.push(sample_job("j2", "q2", "test", None));

    s.handle_key(k(KeyCode::Up));
    assert_eq!(s.selected_job, 0);
    s.handle_key(k(KeyCode::Down));
    assert_eq!(s.selected_job, 1);
    s.handle_key(k(KeyCode::Down));
    assert_eq!(s.selected_job, 1);
    s.handle_key(k(KeyCode::Char('k')));
    assert_eq!(s.selected_job, 0);
}

#[test]
fn tui_e2e_14_scroll_up_on_zero_saturates() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::LiveMonitor;
    s.handle_key(k(KeyCode::Up));
    assert_eq!(s.scroll_offset, 0);
    s.handle_key(k(KeyCode::Down));
    assert_eq!(s.scroll_offset, 1);
}

#[test]
fn tui_e2e_15_cancel_on_empty_jobs_does_not_open_confirmation() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Jobs;
    assert_eq!(s.handle_key(k(KeyCode::Char('c'))), TuiCommand::None);
    assert!(s.pending_confirm.is_none());
}

#[test]
fn tui_e2e_16_cancel_confirmation_abort_with_n_and_esc() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Jobs;
    s.jobs.push(sample_job("j1", "q1", "waiting", None));

    s.handle_key(k(KeyCode::Char('c')));
    assert_eq!(
        s.pending_confirm,
        Some(PendingConfirm::CancelJob("j1".to_owned()))
    );
    s.handle_key(k(KeyCode::Char('n')));
    assert!(s.pending_confirm.is_none());

    s.handle_key(k(KeyCode::Char('c')));
    s.handle_key(k(KeyCode::Esc));
    assert!(s.pending_confirm.is_none());
}

#[test]
fn tui_e2e_17_cancel_confirmation_ignores_unrelated_keys() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Jobs;
    s.jobs.push(sample_job("j1", "q1", "waiting", None));
    s.handle_key(k(KeyCode::Char('c')));
    assert_eq!(s.handle_key(k(KeyCode::Char('x'))), TuiCommand::None);
    assert!(s.pending_confirm.is_some());
}

#[test]
fn tui_e2e_18_cancel_confirmation_accepts_uppercase_y() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Jobs;
    s.jobs.push(sample_job("j1", "q1", "waiting", None));
    s.handle_key(k(KeyCode::Char('c')));
    assert_eq!(
        s.handle_key(k(KeyCode::Char('Y'))),
        TuiCommand::CancelJob("j1".to_owned())
    );
}

#[test]
fn tui_e2e_19_enter_on_jobs_opens_results_and_emits_load_results() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Jobs;
    s.jobs.push(sample_job("j-res", "q1", "complete", None));
    assert_eq!(
        s.handle_key(k(KeyCode::Enter)),
        TuiCommand::LoadResults("j-res".to_owned())
    );
    assert_eq!(s.active_tab, Tab::ResultsArtifacts);
}

#[test]
fn tui_e2e_20_key_4_with_selected_job_emits_load_results() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.jobs.push(sample_job("j4", "q1", "complete", None));
    assert_eq!(
        s.handle_key(k(KeyCode::Char('4'))),
        TuiCommand::LoadResults("j4".to_owned())
    );
}

#[test]
fn tui_e2e_21_key_d_on_results_tab_emits_download_artifacts() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.jobs.push(sample_job("j-art", "q1", "complete", None));
    s.active_tab = Tab::ResultsArtifacts;
    assert_eq!(
        s.handle_key(k(KeyCode::Char('d'))),
        TuiCommand::DownloadArtifacts("j-art".to_owned())
    );
}

#[test]
fn tui_e2e_22_results_tab_renders_pass_fail_badges_and_artifact_entries() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::ResultsArtifacts;
    s.selected_results = Some(JobResultsResponse {
        job_state: Some(JobState::new("complete")),
        setup_status: Some(0),
        test_status: Some(2),
        ..Default::default()
    });
    s.selected_artifact = Some(ArtifactRecord {
        job_id: "j1".to_owned(),
        archive_path: "/tmp/a.tar.gz".to_owned(),
        sha256: "abc".to_owned(),
        size_bytes: 512,
        downloaded_at: "2026-12-07T12:00:00Z".to_owned(),
    });
    s.selected_artifact_entries.push(ArchiveEntryInfo {
        path: "results/summary.txt".to_owned(),
        size_bytes: 128,
        is_dir: false,
    });
    let out = render_to_string(&s, 110, 30);
    assert!(out.contains("[PASS]"));
    assert!(out.contains("[FAIL]"));
    assert!(out.contains("results/summary.txt"));
}

#[test]
fn tui_e2e_23_live_monitor_toggles_serial_and_shows_ssh_hint() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::LiveMonitor;
    s.jobs.push(sample_job("j-resv", "q1", "reserve", None));
    s.selected_results = Some(JobResultsResponse {
        device_info: Some(DeviceInfo {
            agent_name: Some("dawson-002".to_owned()),
            device_ip: Some("10.10.10.42".to_owned()),
            extra: BTreeMap::new(),
        }),
        ..Default::default()
    });
    assert!(!s.show_serial);
    s.handle_key(k(KeyCode::Char('s')));
    assert!(s.show_serial);
    let out = render_to_string(&s, 110, 30);
    assert!(out.contains("ssh ubuntu@10.10.10.42"));
}

#[test]
fn tui_e2e_24_refresh_key_emits_refresh_all() {
    let mut s = AppState::new("https://tf.local".to_owned());
    assert_eq!(s.handle_key(k(KeyCode::Char('r'))), TuiCommand::RefreshAll);
}

// --- 3. Guided New Job Modal Edge Cases (10 tests) ---

#[test]
fn tui_e2e_25_new_job_modal_opens_from_any_tab() {
    for tab in Tab::ALL {
        let mut s = AppState::new("https://tf.local".to_owned());
        s.active_tab = tab;
        s.handle_key(k(KeyCode::Char('n')));
        assert!(s.new_job_form.is_some());
    }
}

#[test]
fn tui_e2e_26_new_job_modal_renders_cleanly_with_no_yaml() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('n')));
    let out = render_to_string(&s, 110, 34);
    assert!(out.contains("Start a New Test Job"));
    assert!(out.contains("no YAML or JSON needed"));
}

#[test]
fn tui_e2e_27_new_job_modal_field_navigation_wraps_forward_and_backward() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('n')));
    for expected in [1, 2, 3, 0] {
        s.handle_key(k(KeyCode::Tab));
        assert_eq!(s.new_job_form.as_ref().unwrap().active_field, expected);
    }
    s.handle_key(k(KeyCode::BackTab));
    assert_eq!(s.new_job_form.as_ref().unwrap().active_field, 3);
}

#[test]
fn tui_e2e_28_new_job_modal_typing_and_backspace_updates_active_field() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('n')));
    let orig_len = s.new_job_form.as_ref().unwrap().label.len();
    s.handle_key(k(KeyCode::Char('!')));
    assert_eq!(s.new_job_form.as_ref().unwrap().label.len(), orig_len + 1);
    s.handle_key(k(KeyCode::Backspace));
    assert_eq!(s.new_job_form.as_ref().unwrap().label.len(), orig_len);
}

#[test]
fn tui_e2e_29_new_job_modal_rejects_empty_queue_on_enter() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.new_job_form = Some(NewJobForm {
        label: "L".to_owned(),
        queue: "   ".to_owned(),
        distro: "noble".to_owned(),
        command: "echo hi".to_owned(),
        active_field: 1,
    });
    assert_eq!(s.handle_key(k(KeyCode::Enter)), TuiCommand::None);
    assert!(s.new_job_form.is_some());
    assert!(s.status_message.contains("Device Queue"));
}

#[test]
fn tui_e2e_30_new_job_modal_esc_closes_without_submitting() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('n')));
    assert_eq!(s.handle_key(k(KeyCode::Esc)), TuiCommand::None);
    assert!(s.new_job_form.is_none());
}

#[test]
fn tui_e2e_31_new_job_form_to_job_json_structure() {
    let form = NewJobForm {
        label: "My Check".to_owned(),
        queue: "mir-intel-noble".to_owned(),
        distro: "jammy".to_owned(),
        command: "ssh -t ubuntu@$DEVICE_IP uname -a".to_owned(),
        active_field: 0,
    };
    let json = form.to_job_json();
    assert_eq!(json["job_queue"], "mir-intel-noble");
    assert_eq!(json["name"], "My Check");
    assert_eq!(json["provision_data"]["distro"], "jammy");
    assert_eq!(
        json["test_data"]["test_cmds"],
        "ssh -t ubuntu@$DEVICE_IP uname -a"
    );
}

#[test]
fn tui_e2e_32_new_job_form_omits_empty_optional_fields() {
    let form = NewJobForm {
        label: "".to_owned(),
        queue: "q1".to_owned(),
        distro: "".to_owned(),
        command: "".to_owned(),
        active_field: 0,
    };
    let json = form.to_job_json();
    assert_eq!(json["job_queue"], "q1");
    assert!(json.get("name").is_none());
    assert!(json.get("provision_data").is_none());
    assert!(json.get("test_data").is_none());
}

#[test]
fn tui_e2e_33_ctrl_c_quits_even_inside_new_job_modal() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('n')));
    assert_eq!(s.handle_key(ctrl('c')), TuiCommand::Quit);
}

#[test]
fn tui_e2e_34_help_overlay_renders_and_swallows_non_dismiss_keys() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('?')));
    assert!(s.show_help);
    let out = render_to_string(&s, 110, 30);
    assert!(out.contains("How to Use Testflinger Desktop"));
    assert_eq!(s.handle_key(k(KeyCode::Char('n'))), TuiCommand::None);
    assert!(s.show_help);
    assert!(s.new_job_form.is_none());
    s.handle_key(k(KeyCode::Char('?')));
    assert!(!s.show_help);
}

// --- 4. Left-Side Assistant Pane, Model/Effort Sync & PollEvents (16 tests) ---

#[test]
fn tui_e2e_35_assistant_pane_toggles_open_and_closed_with_a() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('a')));
    assert!(s.assistant_open && s.assistant_focused);
    s.handle_key(k(KeyCode::Esc));
    assert!(s.assistant_open && !s.assistant_focused);
    s.handle_key(k(KeyCode::Char('a')));
    assert!(!s.assistant_open && !s.assistant_focused);
}

#[test]
fn tui_e2e_36_assistant_pane_stays_visible_when_switching_all_tabs() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.assistant_open = true;
    s.assistant_focused = false;
    for tab in Tab::ALL {
        s.active_tab = tab;
        let out = render_to_string(&s, 120, 30);
        assert!(out.contains("AI Model (synced)"));
        assert!(out.contains("Assistant (all tabs)"));
    }
}

#[test]
fn tui_e2e_37_assistant_empty_enter_is_ignored() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('a')));
    assert_eq!(s.handle_key(k(KeyCode::Enter)), TuiCommand::None);
}

#[test]
fn tui_e2e_38_assistant_typing_backspace_and_submit() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('a')));
    for ch in "hellox".chars() {
        s.handle_key(k(KeyCode::Char(ch)));
    }
    s.handle_key(k(KeyCode::Backspace));
    assert_eq!(
        s.handle_key(k(KeyCode::Enter)),
        TuiCommand::AssistantPrompt("hello".to_owned())
    );
    assert!(s.assistant_input.is_empty());
    assert_eq!(s.assistant_messages.last().unwrap().1, "hello");
}

#[test]
fn tui_e2e_39_model_preset_cycling_wraps_completely_on_settings_tab() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::AdminSecrets;
    for expected in MODEL_PRESETS.iter().skip(1) {
        let cmd = s.handle_key(k(KeyCode::Char('m')));
        assert!(matches!(cmd, TuiCommand::SaveLlmPreferences(_)));
        assert_eq!(s.llm_prefs.model.as_deref(), Some(*expected));
    }
    // Wrap back to empty/default
    let cmd = s.handle_key(k(KeyCode::Char('m')));
    assert!(matches!(cmd, TuiCommand::SaveLlmPreferences(_)));
    assert_eq!(s.llm_prefs.model, None);
}

#[test]
fn tui_e2e_40_effort_preset_cycling_wraps_completely_on_settings_tab() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::AdminSecrets;
    for expected in EFFORT_PRESETS.iter().skip(1) {
        let cmd = s.handle_key(k(KeyCode::Char('e')));
        assert!(matches!(cmd, TuiCommand::SaveLlmPreferences(_)));
        assert_eq!(s.llm_prefs.reasoning_effort.as_deref(), Some(*expected));
    }
    let cmd = s.handle_key(k(KeyCode::Char('e')));
    assert!(matches!(cmd, TuiCommand::SaveLlmPreferences(_)));
    assert_eq!(s.llm_prefs.reasoning_effort, None);
}

#[test]
fn tui_e2e_41_model_and_effort_shortcuts_work_when_assistant_open_on_any_tab() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Overview;
    s.assistant_open = true;
    s.assistant_focused = false;
    assert!(matches!(
        s.handle_key(k(KeyCode::Char('m'))),
        TuiCommand::SaveLlmPreferences(_)
    ));
    assert!(matches!(
        s.handle_key(k(KeyCode::Char('e'))),
        TuiCommand::SaveLlmPreferences(_)
    ));
}

#[test]
fn tui_e2e_42_model_and_effort_shortcuts_noop_on_other_tabs_when_assistant_closed() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::Overview;
    assert_eq!(s.handle_key(k(KeyCode::Char('m'))), TuiCommand::None);
    assert_eq!(s.handle_key(k(KeyCode::Char('e'))), TuiCommand::None);
}

#[test]
fn tui_e2e_43_model_and_effort_round_trip_through_sqlite_storage() {
    let storage = Storage::open_in_memory().unwrap();
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::AdminSecrets;
    if let TuiCommand::SaveLlmPreferences(prefs) = s.handle_key(k(KeyCode::Char('m'))) {
        storage.set_llm_preferences(&prefs).unwrap();
    }
    if let TuiCommand::SaveLlmPreferences(prefs) = s.handle_key(k(KeyCode::Char('e'))) {
        storage.set_llm_preferences(&prefs).unwrap();
    }
    let loaded = storage.get_llm_preferences().unwrap();
    assert_eq!(loaded.model.as_deref(), Some("gpt-4o-mini"));
    assert_eq!(loaded.reasoning_effort.as_deref(), Some("low"));
}

#[test]
fn tui_e2e_44_poll_event_log_chunk_caps_buffer_at_2000_lines() {
    let mut s = AppState::new("https://tf.local".to_owned());
    let big_text: String = (0..2500).map(|i| format!("line-{i}\n")).collect();
    s.apply_poll_event(PollEvent::LogChunk(LogChunk {
        job_id: "j1".to_owned(),
        log_type: LogType::Output,
        phase: TestPhase::Test,
        text: big_text,
        last_fragment: 1,
    }));
    assert_eq!(s.live_logs.len(), 2000);
    assert!(s.live_logs.last().unwrap().contains("line-2499"));
}

#[test]
fn tui_e2e_45_poll_event_job_finished_updates_selected_results() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.jobs.push(sample_job("j1", "q1", "test", None));
    s.apply_poll_event(PollEvent::JobFinished {
        job_id: "j1".to_owned(),
        health: JobHealthReport {
            class: JobHealthClass::Passed,
            reasons: vec![],
            failing_phase: None,
            failing_exit_code: None,
        },
        results: Some(Box::new(JobResultsResponse {
            job_state: Some(JobState::new("complete")),
            test_status: Some(0),
            ..Default::default()
        })),
    });
    assert!(s.selected_results.is_some());
    assert_eq!(s.job_health.get("j1"), Some(&JobHealthClass::Passed));
}

#[test]
fn tui_e2e_46_poll_event_error_updates_status_message() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.apply_poll_event(PollEvent::PollError {
        job_id: None,
        message: "timeout".to_owned(),
    });
    assert!(s.status_message.contains("timeout"));
}

#[test]
fn tui_e2e_47_poll_event_job_status_updates_matching_job_state() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.jobs.push(sample_job("j1", "q1", "waiting", None));
    s.apply_poll_event(PollEvent::JobStatus {
        job_id: "j1".to_owned(),
        status: JobStatusResponse {
            job_state: Some(JobState::new("provision")),
            ..Default::default()
        },
        health: JobHealthReport {
            class: JobHealthClass::Healthy,
            reasons: vec![],
            failing_phase: None,
            failing_exit_code: None,
        },
    });
    assert_eq!(s.jobs[0].last_state.as_deref(), Some("provision"));
}

#[test]
fn tui_e2e_48_settings_tab_renders_active_model_and_effort() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.active_tab = Tab::AdminSecrets;
    s.llm_prefs.model = Some("gemini-2.5-flash".to_owned());
    s.llm_prefs.reasoning_effort = Some("medium".to_owned());
    let out = render_to_string(&s, 110, 30);
    assert!(out.contains("gemini-2.5-flash"));
    assert!(out.contains("medium"));
}

#[test]
fn tui_e2e_49_assistant_pane_renders_active_model_and_effort_header() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.assistant_open = true;
    s.llm_prefs.model = Some("google/gemini-2.5-flash".to_owned());
    s.llm_prefs.reasoning_effort = Some("high".to_owned());
    let out = render_to_string(&s, 140, 30);
    assert!(out.contains("google/gemini-2.5-flash"));
    assert!(out.contains("high"));
}

#[test]
fn tui_e2e_50_ctrl_c_quits_from_assistant_input_mode() {
    let mut s = AppState::new("https://tf.local".to_owned());
    s.handle_key(k(KeyCode::Char('a')));
    assert!(s.assistant_focused);
    assert_eq!(s.handle_key(ctrl('c')), TuiCommand::Quit);
}
