use chrono::Utc;
use std::collections::BTreeMap;
use std::time::Duration;
use tempfile::TempDir;
use testflinger_api::{
    AgentData, ClientConfig, JobEvent, JobResultsResponse, JobState, JobStatusResponse, LogType,
    SecretString, TestPhase, TestflingerClient,
};
use tfmgr_core::{
    HealthThresholds, JobHealthClass, JobHealthInput, PollPolicy, PollingCoordinator, Storage,
    SystemHealthInput, build_failure_triage, evaluate_job_health, evaluate_system_health,
    export_results_markdown, export_results_text,
};
use tokio::sync::watch;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[test]
fn job_health_precedence_and_warning_rules() {
    let thresholds = HealthThresholds::default();

    // Unknown when no status
    let rep = evaluate_job_health(&JobHealthInput::default(), &thresholds);
    assert_eq!(rep.class, JobHealthClass::Unknown);

    // Cancelled overrides even a non-zero exit code
    let rep = evaluate_job_health(
        &JobHealthInput {
            status: Some(JobStatusResponse {
                job_state: Some(JobState::new("cancelled")),
                provision_status: Some(1),
                ..Default::default()
            }),
            ..Default::default()
        },
        &thresholds,
    );
    assert_eq!(rep.class, JobHealthClass::Cancelled);

    // Failed when any phase exit code != 0
    let rep = evaluate_job_health(
        &JobHealthInput {
            status: Some(JobStatusResponse {
                job_state: Some(JobState::new("completed")),
                setup_status: Some(0),
                test_status: Some(2),
                ..Default::default()
            }),
            ..Default::default()
        },
        &thresholds,
    );
    assert_eq!(rep.class, JobHealthClass::Failed);
    assert_eq!(rep.failing_phase, Some(TestPhase::Test));
    assert_eq!(rep.failing_exit_code, Some(2));

    // Passed for both `complete` and `completed`
    for spelling in ["complete", "completed"] {
        let rep = evaluate_job_health(
            &JobHealthInput {
                status: Some(JobStatusResponse {
                    job_state: Some(JobState::new(spelling)),
                    setup_status: Some(0),
                    provision_status: Some(0),
                    test_status: Some(0),
                    cleanup_status: Some(0),
                    ..Default::default()
                }),
                ..Default::default()
            },
            &thresholds,
        );
        assert_eq!(rep.class, JobHealthClass::Passed);
    }

    // Degraded when provision exceeds 45 minutes
    let rep = evaluate_job_health(
        &JobHealthInput {
            status: Some(JobStatusResponse {
                job_state: Some(JobState::new("provision")),
                ..Default::default()
            }),
            phase_elapsed: Some(Duration::from_secs(46 * 60)),
            ..Default::default()
        },
        &thresholds,
    );
    assert_eq!(rep.class, JobHealthClass::Degraded);
    assert!(!rep.reasons.is_empty());

    // Degraded when test log stalls > 15 minutes
    let rep = evaluate_job_health(
        &JobHealthInput {
            status: Some(JobStatusResponse {
                job_state: Some(JobState::new("test")),
                ..Default::default()
            }),
            since_last_test_log: Some(Duration::from_secs(16 * 60)),
            ..Default::default()
        },
        &thresholds,
    );
    assert_eq!(rep.class, JobHealthClass::Degraded);

    // Healthy when running within thresholds
    let rep = evaluate_job_health(
        &JobHealthInput {
            status: Some(JobStatusResponse {
                job_state: Some(JobState::new("provision")),
                ..Default::default()
            }),
            phase_elapsed: Some(Duration::from_secs(60)),
            ..Default::default()
        },
        &thresholds,
    );
    assert_eq!(rep.class, JobHealthClass::Healthy);
}

#[test]
fn failure_triage_keeps_last_40_lines_and_related_events() {
    let lines: Vec<String> = (1..=60).map(|i| format!("line-{i}")).collect();
    let results = JobResultsResponse {
        job_state: Some(JobState::new("complete")),
        test_status: Some(1),
        test_output: Some(lines.join("\n")),
        ..Default::default()
    };
    let events = vec![
        JobEvent {
            event_name: "test_failed".to_owned(),
            timestamp: "2026-12-07T12:00:00Z".to_owned(),
            message: Some("boom".to_owned()),
            detail: None,
            exit_code: Some(1),
            phase: Some("test".to_owned()),
        },
        JobEvent {
            event_name: "setup_ok".to_owned(),
            timestamp: "2026-12-07T11:50:00Z".to_owned(),
            message: None,
            detail: None,
            exit_code: Some(0),
            phase: Some("setup".to_owned()),
        },
    ];

    let triage = build_failure_triage(&results, &events).unwrap();
    assert_eq!(triage.phase, TestPhase::Test);
    assert_eq!(triage.exit_code, 1);
    assert_eq!(triage.tail_lines.len(), 40);
    assert_eq!(triage.tail_lines[0], "line-21");
    assert_eq!(triage.tail_lines[39], "line-60");
    assert_eq!(triage.related_events.len(), 1);

    let md = export_results_markdown("j1", &results);
    assert!(md.contains("# Testflinger Job `j1`"));
    let txt = export_results_text("j1", &results);
    assert!(txt.contains("Phase: test (exit: 1)"));
}

#[test]
fn system_health_detects_zero_available_and_growing_backlog() {
    let mut prev1 = BTreeMap::new();
    prev1.insert("q1".to_owned(), 1);
    let mut prev2 = BTreeMap::new();
    prev2.insert("q1".to_owned(), 3);
    let mut cur_wait = BTreeMap::new();
    cur_wait.insert("q1".to_owned(), 5);

    let report = evaluate_system_health(&SystemHealthInput {
        server_url: "https://tf.example.com".to_owned(),
        captured_at: Utc::now(),
        reachable: true,
        server_version: Some("v1.0".to_owned()),
        latency_ms: Some(12),
        auth_valid: true,
        consecutive_errors: 0,
        agents: vec![AgentData {
            name: "a1".to_owned(),
            identifier: None,
            job_id: None,
            state: Some("offline".to_owned()),
            queues: vec!["q1".to_owned()],
            location: None,
            provision_type: Some("maas".to_owned()),
            comment: Some("bad PSU".to_owned()),
            restricted_to: None,
            job: None,
            provision_streak: None,
            links: Vec::new(),
            updated_at: None,
        }],
        queue_waiting_counts: cur_wait,
        queue_running_counts: BTreeMap::new(),
        wait_times: BTreeMap::new(),
        previous_waiting_snapshots: vec![prev1, prev2],
    });

    assert_eq!(report.offline_agents.len(), 1);
    assert_eq!(report.offline_agents[0].comment.as_deref(), Some("bad PSU"));
    assert_eq!(report.queues.len(), 1);
    assert_eq!(report.queues[0].warnings.len(), 2);
}

#[tokio::test]
async fn poller_streams_incremental_logs_caches_final_results_and_shuts_down() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let job_id = "job-poll-1";

    // First status: test; second status: complete
    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/status")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_state": "test"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/status")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_state": "complete",
            "test_status": 0
        })))
        .mount(&server)
        .await;

    // First log call starts at fragment 0 -> returns last_fragment_number 2
    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/log/output")))
        .and(query_param("start_fragment", "0"))
        .and(query_param("phase", "test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "output": {
                "test": {
                    "last_fragment_number": 2,
                    "log_data": "first chunk\n"
                }
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    // Subsequent log calls for test phase must request start_fragment=3
    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/log/output")))
        .and(query_param("start_fragment", "3"))
        .and(query_param("phase", "test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "output": {
                "test": {
                    "last_fragment_number": 3,
                    "log_data": "second chunk\n"
                }
            }
        })))
        .mount(&server)
        .await;

    // Catch-all for other phases when state is complete
    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/log/output")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "output": {}
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_state": "complete",
            "test_status": 0,
            "test_output": "first chunk\nsecond chunk\n"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let cfg = ClientConfig::new(&server.uri()).unwrap();
    let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();
    client
        .auth()
        .set_access_token_for_session(SecretString::new("jwt"))
        .await;

    let storage = Storage::open_in_memory().unwrap();
    let policy = PollPolicy {
        active_interval: Duration::from_millis(10),
        waiting_interval: Duration::from_millis(10),
        health_interval: Duration::from_millis(50),
        max_concurrent_requests: 8,
        health_retention_days: 30,
    };

    let coordinator =
        PollingCoordinator::new(client, storage.clone(), policy, HealthThresholds::default());

    let mut events_rx = coordinator.subscribe();
    let (_tx, rx) = watch::channel(false);
    let final_health = coordinator
        .monitor_job_until_terminal(job_id, false, rx)
        .await
        .unwrap();
    assert_eq!(final_health.class, JobHealthClass::Passed);

    // Collect broadcast log chunks and confirm both incremental fragments arrived.
    let mut streamed_texts = Vec::new();
    while let Ok(ev) = events_rx.try_recv() {
        if let tfmgr_core::PollEvent::LogChunk(chunk) = ev {
            streamed_texts.push(chunk.text);
        }
    }
    assert_eq!(streamed_texts, vec!["first chunk\n", "second chunk\n"]);
    assert_eq!(
        storage
            .get_log_cursor(job_id, LogType::Output, TestPhase::Test)
            .unwrap(),
        Some(3)
    );

    // Final results were cached in SQLite
    let cached = storage.get_cached_results(job_id).unwrap().unwrap();
    assert_eq!(cached.test_status, Some(0));
}
