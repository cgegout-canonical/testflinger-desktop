use std::time::Duration;
use tempfile::TempDir;
use testflinger_api::{
    ApiError, ClientConfig, ClientPermissionsUpdate, JobSearchQuery, LogQuery, LogType,
    SecretString, SecretWriteRequest, TestPhase, TestflingerClient,
};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn make_authed_client(server: &MockServer, tmp: &TempDir) -> TestflingerClient {
    let mut cfg = ClientConfig::new(&server.uri()).unwrap();
    cfg.backoff_base = Duration::from_millis(5);
    cfg.backoff_max = Duration::from_millis(20);
    cfg.max_retries = 2;
    let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();
    client
        .auth()
        .set_access_token_for_session(SecretString::new("test-jwt"))
        .await;
    client
}

#[tokio::test]
async fn get_version_and_idempotent_retry_on_503() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();

    Mock::given(method("GET"))
        .and(path("/v1/"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/"))
        .respond_with(ResponseTemplate::new(200).set_body_string("Testflinger Server v1.2.3"))
        .expect(1)
        .mount(&server)
        .await;

    let client = make_authed_client(&server, &tmp).await;
    let ver = client.get_version().await.unwrap();
    assert_eq!(ver, "Testflinger Server v1.2.3");
}

#[tokio::test]
async fn submit_job_never_retries_on_503_and_parses_422_details() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();

    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(ResponseTemplate::new(503).set_body_json(serde_json::json!({
            "message": "Service unavailable"
        })))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;

    let client = make_authed_client(&server, &tmp).await;
    let job = serde_json::json!({"job_queue": "q1"});
    let err = client.submit_job(&job).await.unwrap_err();
    assert!(matches!(err, ApiError::Http { status: 503, .. }));

    // 422 with per-field validation details
    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(ResponseTemplate::new(422).set_body_json(serde_json::json!({
            "message": "Validation error",
            "detail": {
                "json": {
                    "job_queue": ["Missing data for required field."]
                }
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let err = client.submit_job(&serde_json::json!({})).await.unwrap_err();
    match err {
        ApiError::Http {
            status,
            validation_details,
            ..
        } => {
            assert_eq!(status, 422);
            assert_eq!(validation_details.len(), 1);
            assert_eq!(validation_details[0].0, "job_queue");
        }
        other => panic!("expected 422 Http error, got {other:?}"),
    }
}

#[tokio::test]
async fn job_lifecycle_endpoints() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let job_id = "11111111-2222-3333-4444-555555555555";

    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_id": job_id
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/job/{job_id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_queue": "q1",
            "submitted_by": "alice"
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path(format!("/v1/job/{job_id}/attachments")))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/job/{job_id}/position")))
        .respond_with(ResponseTemplate::new(200).set_body_string("3"))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/job/{job_id}/position")))
        .respond_with(ResponseTemplate::new(410).set_body_string("already started"))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path(format!("/v1/job/{job_id}/action")))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/job/search"))
        .and(query_param("tags", "smoke"))
        .and(query_param("match", "all"))
        .and(query_param("state", "active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"job_id": job_id, "job_state": "provision", "created_at": "2026-12-07T10:00:00Z"}
        ])))
        .mount(&server)
        .await;

    let client = make_authed_client(&server, &tmp).await;
    let id = client
        .submit_job(&serde_json::json!({"job_queue": "q1"}))
        .await
        .unwrap();
    assert_eq!(id, job_id);

    let def = client.get_job(job_id).await.unwrap().unwrap();
    assert_eq!(def["job_queue"], "q1");

    let att_file = tmp.path().join("att.tar.gz");
    std::fs::write(&att_file, b"fake-gzip-bytes").unwrap();
    client
        .upload_attachments(job_id, &att_file, Duration::from_secs(5))
        .await
        .unwrap();

    assert_eq!(client.get_job_position(job_id).await.unwrap(), Some(3));
    assert_eq!(client.get_job_position(job_id).await.unwrap(), None);

    client.cancel_job(job_id).await.unwrap();

    let found = client
        .search_jobs(&JobSearchQuery {
            tags: vec!["smoke".to_owned()],
            match_mode: Some("all".to_owned()),
            states: vec!["active".to_owned()],
        })
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].job_id, job_id);
}

#[tokio::test]
async fn results_logs_events_and_artifacts_endpoints() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let job_id = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/status")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_state": "completed",
            "job_state_changed_at": "2026-12-07T12:00:00Z",
            "setup_status": 0,
            "provision_status": 0,
            "test_status": 0,
            "cleanup_status": 0
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_state": "complete",
            "test_status": 0,
            "test_output": "Ubuntu 24.04",
            "device_info": {"agent_name": "dawson-002", "device_ip": "10.0.0.2"}
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/log/output")))
        .and(query_param("start_fragment", "2"))
        .and(query_param("phase", "test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "output": {
                "test": {
                    "last_fragment_number": 4,
                    "log_data": "line 1\nline 2\n"
                }
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/events/job/{job_id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_id": job_id,
            "events": [
                {
                    "event_name": "provision_end",
                    "timestamp": "2026-12-07T11:55:00Z",
                    "phase": "provision",
                    "exit_code": 0
                }
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/artifact")))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"tarball-bytes".to_vec()))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(format!("/v1/result/{job_id}/artifact")))
        .respond_with(ResponseTemplate::new(404).set_body_json(serde_json::json!({
            "message": "No artifacts"
        })))
        .mount(&server)
        .await;

    let client = make_authed_client(&server, &tmp).await;

    let st = client.get_job_status(job_id).await.unwrap().unwrap();
    assert!(st.job_state.as_ref().unwrap().is_complete());
    assert_eq!(st.phase_exit_codes().get(&TestPhase::Test), Some(&0));

    let res = client.get_job_results(job_id).await.unwrap().unwrap();
    assert_eq!(res.output_for_phase(TestPhase::Test), Some("Ubuntu 24.04"));
    assert_eq!(
        res.device_info.as_ref().unwrap().agent_name.as_deref(),
        Some("dawson-002")
    );

    let logs = client
        .get_job_logs(
            job_id,
            LogType::Output,
            &LogQuery {
                start_fragment: Some(2),
                start_timestamp: None,
                phase: Some(TestPhase::Test),
            },
        )
        .await
        .unwrap();
    let test_log = logs.phases(LogType::Output).get("test").unwrap();
    assert_eq!(test_log.last_fragment_number, 4);
    assert_eq!(test_log.log_data, "line 1\nline 2\n");

    let ev = client.get_job_events(job_id).await.unwrap();
    assert_eq!(ev.events.len(), 1);
    assert_eq!(ev.events[0].event_name, "provision_end");

    let art = client
        .download_artifact_stream(job_id)
        .await
        .unwrap()
        .unwrap();
    let bytes = art.response.bytes().await.unwrap();
    assert_eq!(bytes.as_ref(), b"tarball-bytes");

    assert!(
        client
            .download_artifact_stream(job_id)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn discovery_admin_and_secrets_endpoints() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();

    Mock::given(method("GET"))
        .and(path("/v1/agents/queues"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"q1": "Test queue"})),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/agents/images/q1"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"noble": "distro: noble"})),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/agents/data"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"name": "agent-1", "state": "waiting", "queues": ["q1"], "provision_type": "maas"}
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/agents/data/agent-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!(
            {"name": "agent-1", "state": "waiting", "queues": ["q1"]}
        )))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v1/agents/data/agent-1"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/queues/wait_times"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"q1": {"p50": 12.0}})),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/queues/q1/agents"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"name": "agent-1", "state": "waiting", "queues": ["q1"]}
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/queues/q1/jobs"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/restricted-queues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"queue": "secret-q", "owners": ["admin"]}
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/client-permissions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"client_id": "ci", "role": "contributor", "max_priority": null, "allowed_queues": null, "max_reservation_time": null}
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/client-permissions/ci"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!(
            {"client_id": "ci", "role": "contributor", "max_priority": null, "allowed_queues": null, "max_reservation_time": null}
        )))
        .mount(&server)
        .await;

    Mock::given(method("PUT"))
        .and(path("/v1/client-permissions/ci"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    Mock::given(method("DELETE"))
        .and(path("/v1/client-permissions/ci"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    Mock::given(method("PUT"))
        .and(path("/v1/secrets/alice/my/secret"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"expires_at": "2027-01-01T00:00:00Z"})),
        )
        .mount(&server)
        .await;

    Mock::given(method("DELETE"))
        .and(path("/v1/secrets/alice/my/secret"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = make_authed_client(&server, &tmp).await;
    assert_eq!(
        client.get_queues().await.unwrap().get("q1").unwrap(),
        "Test queue"
    );
    assert_eq!(
        client.get_images("q1").await.unwrap().get("noble").unwrap(),
        "distro: noble"
    );
    assert_eq!(client.get_all_agents().await.unwrap().len(), 1);
    assert_eq!(client.get_agent("agent-1").await.unwrap().name, "agent-1");
    client
        .set_agent_state("agent-1", "offline", "maintenance")
        .await
        .unwrap();
    assert!(
        client
            .get_queue_wait_times(&["q1".to_owned()])
            .await
            .unwrap()
            .contains_key("q1")
    );
    assert_eq!(client.get_agents_on_queue("q1").await.unwrap().len(), 1);
    assert!(client.get_jobs_on_queue("q1").await.unwrap().is_empty());
    assert_eq!(
        client.get_restricted_queues().await.unwrap()[0].queue,
        "secret-q"
    );
    assert_eq!(client.get_all_client_permissions().await.unwrap().len(), 1);
    assert_eq!(
        client.get_client_permissions("ci").await.unwrap().role,
        "contributor"
    );
    client
        .set_client_permissions(
            "ci",
            &ClientPermissionsUpdate {
                role: Some("manager".to_owned()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    client.delete_client_permissions("ci").await.unwrap();

    let sec_resp = client
        .put_secret(
            "alice",
            "my/secret",
            &SecretWriteRequest {
                value: SecretString::new("top-secret"),
                expire_after: Some(3600),
                ephemeral: false,
            },
        )
        .await
        .unwrap();
    assert_eq!(sec_resp.expires_at.as_deref(), Some("2027-01-01T00:00:00Z"));
    client.delete_secret("alice", "my/secret").await.unwrap();
}
