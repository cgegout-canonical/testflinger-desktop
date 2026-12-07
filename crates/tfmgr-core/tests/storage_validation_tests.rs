use chrono::{Duration, Utc};
use rusqlite::Connection;
use tempfile::TempDir;
use testflinger_api::{DEFAULT_SERVER_URL, JobResultsResponse, JobState, LogType, TestPhase};
use tfmgr_core::{
    ArtifactRecord, CoreError, JobFilter, LATEST_SCHEMA_VERSION, PhaseTiming, Storage, TrackedJob,
    parse_and_validate_job, resolve_server_url, strip_server_assigned_fields,
};

#[test]
fn migrations_from_empty_and_v1_and_permissions() {
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("tfmgr.db");

    // Open fresh database
    let storage = Storage::open(&db_path).unwrap();
    assert_eq!(storage.schema_version().unwrap(), LATEST_SCHEMA_VERSION);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&db_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Re-opening is idempotent
    let storage2 = Storage::open(&db_path).unwrap();
    assert_eq!(storage2.schema_version().unwrap(), LATEST_SCHEMA_VERSION);

    // Simulate upgrading from schema version 1 to 2
    let v1_path = tmp.path().join("v1.db");
    {
        let conn = Connection::open(&v1_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);
             CREATE TABLE server_profiles (name TEXT PRIMARY KEY, url TEXT NOT NULL, is_active INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
             CREATE TABLE tracked_jobs (job_id TEXT PRIMARY KEY, server_url TEXT NOT NULL, job_queue TEXT NOT NULL, label TEXT, tags_json TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL, last_state TEXT, last_state_changed_at TEXT, agent_name TEXT, artifact_dir TEXT, definition_json TEXT, updated_at TEXT NOT NULL);
             CREATE TABLE cached_results (job_id TEXT PRIMARY KEY, results_json TEXT NOT NULL, cached_at TEXT NOT NULL);
             CREATE TABLE phase_timings (job_id TEXT NOT NULL, phase TEXT NOT NULL, started_at TEXT NOT NULL, ended_at TEXT, exit_code INTEGER, PRIMARY KEY (job_id, phase));
             CREATE TABLE log_cursors (job_id TEXT NOT NULL, log_type TEXT NOT NULL, phase TEXT NOT NULL, last_fragment INTEGER NOT NULL, PRIMARY KEY (job_id, log_type, phase));
             CREATE TABLE artifacts (job_id TEXT PRIMARY KEY, archive_path TEXT NOT NULL, sha256 TEXT NOT NULL, size_bytes INTEGER NOT NULL, downloaded_at TEXT NOT NULL);
             CREATE TABLE job_templates (name TEXT PRIMARY KEY, description TEXT NOT NULL DEFAULT '', body_yaml TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE health_snapshots (id INTEGER PRIMARY KEY AUTOINCREMENT, server_url TEXT NOT NULL, captured_at TEXT NOT NULL, reachable INTEGER NOT NULL, latency_ms INTEGER, snapshot_json TEXT NOT NULL);
             INSERT INTO schema_migrations (version, applied_at) VALUES (1, datetime('now'));",
        )
        .unwrap();
    }
    let upgraded = Storage::open(&v1_path).unwrap();
    assert_eq!(upgraded.schema_version().unwrap(), LATEST_SCHEMA_VERSION);
}

#[test]
fn server_profiles_and_resolution_priority() {
    let storage = Storage::open_in_memory().unwrap();
    assert_eq!(
        resolve_server_url(None, None, &storage).unwrap(),
        DEFAULT_SERVER_URL
    );

    storage
        .upsert_server_profile("staging", "https://staging.example.com", true)
        .unwrap();
    storage
        .upsert_server_profile("lab", "https://lab.example.com", false)
        .unwrap();

    assert_eq!(
        resolve_server_url(None, None, &storage).unwrap(),
        "https://staging.example.com"
    );
    assert_eq!(
        resolve_server_url(None, Some("https://env.example.com"), &storage).unwrap(),
        "https://env.example.com"
    );
    assert_eq!(
        resolve_server_url(
            Some("https://flag.example.com"),
            Some("https://env.example.com"),
            &storage
        )
        .unwrap(),
        "https://flag.example.com"
    );

    storage.set_active_server_profile("lab").unwrap();
    assert_eq!(
        resolve_server_url(None, None, &storage).unwrap(),
        "https://lab.example.com"
    );
    assert_eq!(storage.list_server_profiles().unwrap().len(), 2);
}

#[test]
fn job_registry_results_cursors_templates_and_pruning() {
    let storage = Storage::open_in_memory().unwrap();
    let now = Utc::now().to_rfc3339();

    let job = TrackedJob {
        job_id: "job-1".to_owned(),
        server_url: DEFAULT_SERVER_URL.to_owned(),
        job_queue: "mir-intel-noble".to_owned(),
        label: Some("smoke".to_owned()),
        tags: vec!["ci".to_owned(), "noble".to_owned()],
        created_at: now.clone(),
        last_state: Some("provision".to_owned()),
        last_state_changed_at: Some(now.clone()),
        agent_name: Some("dawson-002".to_owned()),
        artifact_dir: None,
        definition_json: Some(r#"{"job_queue":"mir-intel-noble"}"#.to_owned()),
        updated_at: now.clone(),
    };
    storage.upsert_job(&job).unwrap();

    let fetched = storage.get_job("job-1").unwrap().unwrap();
    assert_eq!(fetched.job_queue, "mir-intel-noble");
    assert_eq!(fetched.tags, vec!["ci", "noble"]);

    let filtered = storage
        .list_jobs(&JobFilter {
            queue: Some("mir-intel-noble".to_owned()),
            agent: Some("dawson-002".to_owned()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(filtered.len(), 1);

    storage
        .update_job_state("job-1", "complete", Some(&now), Some("dawson-002"))
        .unwrap();
    assert_eq!(
        storage
            .get_job("job-1")
            .unwrap()
            .unwrap()
            .last_state
            .as_deref(),
        Some("complete")
    );

    // Results cache
    let results = JobResultsResponse {
        job_state: Some(JobState::new("complete")),
        test_status: Some(0),
        test_output: Some("ok".to_owned()),
        ..Default::default()
    };
    storage.cache_results("job-1", &results).unwrap();
    let cached = storage.get_cached_results("job-1").unwrap().unwrap();
    assert_eq!(cached.test_output.as_deref(), Some("ok"));

    // Phase timing
    storage
        .upsert_phase_timing(&PhaseTiming {
            job_id: "job-1".to_owned(),
            phase: "provision".to_owned(),
            started_at: now.clone(),
            ended_at: Some(now.clone()),
            exit_code: Some(0),
        })
        .unwrap();
    assert_eq!(storage.get_phase_timings("job-1").unwrap().len(), 1);

    // Log cursor monotonicity
    assert_eq!(
        storage
            .get_log_cursor("job-1", LogType::Output, TestPhase::Test)
            .unwrap(),
        None
    );
    storage
        .set_log_cursor("job-1", LogType::Output, TestPhase::Test, 5)
        .unwrap();
    storage
        .set_log_cursor("job-1", LogType::Output, TestPhase::Test, 3)
        .unwrap();
    assert_eq!(
        storage
            .get_log_cursor("job-1", LogType::Output, TestPhase::Test)
            .unwrap(),
        Some(5)
    );

    // Artifact record
    storage
        .record_artifact(&ArtifactRecord {
            job_id: "job-1".to_owned(),
            archive_path: "/tmp/a.tar.gz".to_owned(),
            sha256: "deadbeef".to_owned(),
            size_bytes: 42,
            downloaded_at: now.clone(),
        })
        .unwrap();
    assert_eq!(
        storage.get_artifact("job-1").unwrap().unwrap().size_bytes,
        42
    );

    // Templates
    storage
        .upsert_template("noble-basic", "Basic noble check", "job_queue: q1\n")
        .unwrap();
    assert_eq!(storage.list_templates().unwrap().len(), 1);
    assert!(storage.get_template("noble-basic").unwrap().is_some());
    assert!(storage.delete_template("noble-basic").unwrap());

    // Health snapshots & pruning
    storage
        .insert_health_snapshot(
            DEFAULT_SERVER_URL,
            Utc::now() - Duration::days(40),
            true,
            Some(25),
            "{}",
        )
        .unwrap();
    storage
        .insert_health_snapshot(DEFAULT_SERVER_URL, Utc::now(), true, Some(15), "{}")
        .unwrap();
    let pruned = storage.prune_health_snapshots(30).unwrap();
    assert_eq!(pruned, 1);
    assert_eq!(
        storage
            .recent_health_snapshots(DEFAULT_SERVER_URL, 10)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn job_validation_rules_and_strip_server_fields() {
    let tmp = TempDir::new().unwrap();
    let att = tmp.path().join("payload.tar.gz");
    std::fs::write(&att, b"ok").unwrap();

    // Valid YAML with unknown key produces warning, not error
    let yaml = "job_queue: mir-intel-noble\ntags: [smoke]\nfuture_field: 123\n";
    let report = parse_and_validate_job(yaml, &[att.as_path()]).unwrap();
    assert_eq!(report.job_queue, "mir-intel-noble");
    assert_eq!(report.tags, vec!["smoke"]);
    assert_eq!(report.warnings.len(), 1);
    assert!(report.warnings[0].contains("future_field"));

    // Missing job_queue fails
    let err = parse_and_validate_job("name: test\n", &[]).unwrap_err();
    assert!(matches!(err, CoreError::Validation(_)));

    // Missing attachment file fails
    let missing = tmp.path().join("nope.tar.gz");
    let err = parse_and_validate_job("job_queue: q1\n", &[missing.as_path()]).unwrap_err();
    assert!(matches!(err, CoreError::Validation(_)));

    // Strip server-assigned fields
    let mut cloned = serde_json::json!({
        "job_id": "abc",
        "parent_job_id": "def",
        "submitted_by": "alice",
        "job_queue": "q1",
        "test_data": {"test_cmds": "echo hi"}
    });
    strip_server_assigned_fields(&mut cloned);
    assert!(cloned.get("job_id").is_none());
    assert!(cloned.get("parent_job_id").is_none());
    assert!(cloned.get("submitted_by").is_none());
    assert_eq!(cloned["job_queue"], "q1");
}
