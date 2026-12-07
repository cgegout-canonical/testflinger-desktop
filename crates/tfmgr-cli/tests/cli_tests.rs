use clap::Parser;
use tempfile::TempDir;
use testflinger_api::{ApiError, AuthStore, SecretString, StoredCredentials};
use tfmgr_cli::{
    Cli, EXIT_AUTH, EXIT_JOB_CANCELLED, EXIT_JOB_FAILED, EXIT_NETWORK, EXIT_OK, dispatch,
    exit_code_for_error,
};
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn seed_auth(server_uri: &str, config_dir: &std::path::Path) {
    let url = Url::parse(server_uri).unwrap();
    let store = AuthStore::with_config_dir(config_dir, &url);
    store
        .write(&StoredCredentials {
            client_id: "alice@canonical.com".to_owned(),
            refresh_token: SecretString::new("rt-seed"),
        })
        .unwrap();
}

async fn run_cmd(args: &[&str]) -> (anyhow::Result<i32>, String) {
    let mut full = vec!["tfmgr"];
    full.extend_from_slice(args);
    let cli = Cli::parse_from(full);
    let mut buf = Vec::new();
    let res = dispatch(cli, &mut buf).await;
    let out = String::from_utf8(buf).unwrap();
    (res, out)
}

#[test]
fn exit_code_mapping_matches_specification() {
    assert_eq!(
        exit_code_for_error(&anyhow::Error::new(ApiError::Unauthorized(
            "bad".to_owned()
        ))),
        EXIT_AUTH
    );
    assert_eq!(
        exit_code_for_error(&anyhow::Error::new(ApiError::Forbidden("nope".to_owned()))),
        EXIT_AUTH
    );
    assert_eq!(
        exit_code_for_error(&anyhow::Error::new(ApiError::VpnBlocked)),
        EXIT_NETWORK
    );
    assert_eq!(
        exit_code_for_error(&anyhow::Error::new(ApiError::Timeout("slow".to_owned()))),
        EXIT_NETWORK
    );
}

#[tokio::test]
async fn cli_server_auth_queue_agent_job_health_and_json_shapes() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let db = tmp.path().join("tfmgr.db");
    let cfg_dir = tmp.path().join("config");
    let art_dir = tmp.path().join("artifacts");
    seed_auth(&server.uri(), &cfg_dir);

    Mock::given(method("POST"))
        .and(path("/v1/oauth2/refresh"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "eyJhbGciOiJIUzI1NiJ9.eyJwZXJtaXNzaW9ucyI6eyJjbGllbnRfaWQiOiJhbGljZUBjYW5vbmljYWwuY29tIiwicm9sZSI6ImFkbWluIn19.sig"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/"))
        .respond_with(ResponseTemplate::new(200).set_body_string("Testflinger Server v9.9.9"))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/agents/queues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "mir-intel-noble": "Intel Noble queue"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/agents/data"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"name": "dawson-002", "state": "waiting", "queues": ["mir-intel-noble"], "provision_type": "maas"}
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/queues/wait_times"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_id": "job-cli-1"
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v1/job/job-cli-1/action"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let server_s = server.uri();
    let db_s = db.to_str().unwrap();
    let cfg_s = cfg_dir.to_str().unwrap();
    let art_s = art_dir.to_str().unwrap();

    // 1. server version --json
    let (res, out) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "--json",
        "server",
        "version",
    ])
    .await;
    assert_eq!(res.unwrap(), EXIT_OK);
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["version"], "Testflinger Server v9.9.9");

    // 2. queue list --json
    let (res, out) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "--json",
        "queue",
        "list",
    ])
    .await;
    assert_eq!(res.unwrap(), EXIT_OK);
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["mir-intel-noble"], "Intel Noble queue");

    // 3. agent list --json
    let (res, out) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "--json",
        "agent",
        "list",
        "--state",
        "waiting",
    ])
    .await;
    assert_eq!(res.unwrap(), EXIT_OK);
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 1);

    // 4. job submit + job list + job cancel --yes
    let job_file = tmp.path().join("job.yaml");
    std::fs::write(&job_file, "job_queue: mir-intel-noble\n").unwrap();
    let (res, out) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "--artifacts-dir",
        art_s,
        "--json",
        "job",
        "submit",
        job_file.to_str().unwrap(),
    ])
    .await;
    assert_eq!(res.unwrap(), EXIT_OK);
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["job_id"], "job-cli-1");

    let (res, out) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "--json",
        "job",
        "list",
    ])
    .await;
    assert_eq!(res.unwrap(), EXIT_OK);
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 1);

    let (res, _) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "job",
        "cancel",
        "job-cli-1",
        "--yes",
    ])
    .await;
    assert_eq!(res.unwrap(), EXIT_OK);

    // 5. health system --json
    let (res, out) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "--json",
        "health",
        "system",
    ])
    .await;
    assert_eq!(res.unwrap(), EXIT_OK);
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["reachable"], true);
}

#[tokio::test]
async fn cli_job_monitor_exit_codes_for_passed_failed_and_cancelled() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let db = tmp.path().join("tfmgr.db");
    let cfg_dir = tmp.path().join("config");
    seed_auth(&server.uri(), &cfg_dir);

    Mock::given(method("POST"))
        .and(path("/v1/oauth2/refresh"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "tok"
        })))
        .mount(&server)
        .await;

    for (jid, state, test_status) in [
        ("j-pass", "complete", Some(0)),
        ("j-fail", "completed", Some(1)),
        ("j-cancel", "cancelled", None),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/v1/result/{jid}/status")))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "job_state": state,
                "test_status": test_status
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path(format!("/v1/result/{jid}/log/output")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"output": {}})),
            )
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path(format!("/v1/result/{jid}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "job_state": state,
                "test_status": test_status
            })))
            .mount(&server)
            .await;
    }

    let server_s = server.uri();
    let db_s = db.to_str().unwrap();
    let cfg_s = cfg_dir.to_str().unwrap();

    let (r1, _) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "job",
        "monitor",
        "j-pass",
        "--interval-ms",
        "10",
    ])
    .await;
    assert_eq!(r1.unwrap(), EXIT_OK);

    let (r2, _) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "job",
        "monitor",
        "j-fail",
        "--interval-ms",
        "10",
    ])
    .await;
    assert_eq!(r2.unwrap(), EXIT_JOB_FAILED);

    let (r3, _) = run_cmd(&[
        "--server",
        &server_s,
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "job",
        "monitor",
        "j-cancel",
        "--interval-ms",
        "10",
    ])
    .await;
    assert_eq!(r3.unwrap(), EXIT_JOB_CANCELLED);
}

#[tokio::test]
async fn mcp_stdio_initialize_list_and_call_tool() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();

    Mock::given(method("GET"))
        .and(path("/v1/"))
        .respond_with(ResponseTemplate::new(200).set_body_string("Testflinger Server v1.5.0"))
        .mount(&server)
        .await;

    let cfg = testflinger_api::ClientConfig::new(&server.uri()).unwrap();
    let client = testflinger_api::TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();
    let storage = tfmgr_core::Storage::open_in_memory().unwrap();

    let init = tfmgr_cli::mcp::handle_mcp_line(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        &client,
        &storage,
    )
    .await
    .unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "tfmgr-mcp");

    let tools = tfmgr_cli::mcp::handle_mcp_line(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        &client,
        &storage,
    )
    .await
    .unwrap();
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 6);

    let call = tfmgr_cli::mcp::handle_mcp_line(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"testflinger_server_version","arguments":{}}}"#,
        &client,
        &storage,
    )
    .await
    .unwrap();
    assert_eq!(
        call["result"]["content"][0]["text"],
        "Testflinger Server v1.5.0"
    );
}

#[tokio::test]
async fn cli_status_reports_running_and_stopped_states() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("tfmgr.db");
    let cfg_dir = dir.path().join("cfg");
    let art_dir = dir.path().join("artifacts");
    let db_s = db.to_str().unwrap();
    let cfg_s = cfg_dir.to_str().unwrap();
    let art_s = art_dir.to_str().unwrap();

    // Bind an ephemeral port and drop it to find a free port for the stopped check.
    let probe = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let free_port = probe.local_addr().unwrap().port();
    drop(probe);
    let free_port_s = free_port.to_string();

    let (code, text_out) = run_cmd(&[
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "--artifacts-dir",
        art_s,
        "status",
        "--port",
        &free_port_s,
    ])
    .await;
    assert_eq!(code.unwrap(), EXIT_OK);
    assert!(text_out.contains("Testflinger Desktop Status"));
    assert!(text_out.contains("stopped"));

    // Now hold a live TCP listener on a port and verify `--json status` reports running: true.
    let live = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let live_port = live.local_addr().unwrap().port();
    let live_port_s = live_port.to_string();

    let (code2, json_out) = run_cmd(&[
        "--json",
        "--db",
        db_s,
        "--config-dir",
        cfg_s,
        "--artifacts-dir",
        art_s,
        "status",
        "--port",
        &live_port_s,
    ])
    .await;
    assert_eq!(code2.unwrap(), EXIT_OK);
    let v: serde_json::Value = serde_json::from_str(&json_out).unwrap();
    assert_eq!(v["web_dashboard"]["running"], true);
    assert_eq!(v["web_dashboard"]["port"], live_port);
    drop(live);
}

#[tokio::test]
async fn cli_tui_auto_login_runs_oidc_when_unauthenticated_and_skips_when_signed_in() {
    let server = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let cfg_dir = dir.path().join("cfg");

    // Minimal valid unsigned JWT with sub=alice@canonical.com, role=contributor, exp far in future.
    let jwt = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJhbGljZUBjYW5vbmljYWwuY29tIiwicm9sZSI6ImNvbnRyaWJ1dG9yIiwiZXhwIjo0MTAyNDQ0ODAwfQ.";

    Mock::given(method("POST"))
        .and(path("/oidc/auth-init"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "verification_uri": "https://login.ubuntu.com/device",
            "verification_uri_complete": "https://login.ubuntu.com/device?user_code=TUI-1234",
            "user_code": "TUI-1234",
            "request_id": "req-tui-auto-1",
            "interval": 1,
            "expires_in": 30
        })))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/oidc/auth-poll/req-tui-auto-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": jwt,
            "refresh_token": "refresh-tui-auto-1"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = testflinger_api::TestflingerClient::with_config_dir(
        testflinger_api::ClientConfig::new(&server.uri()).unwrap(),
        &cfg_dir,
    )
    .unwrap();

    // First call: not signed in -> triggers OIDC login automatically.
    let mut out = Vec::new();
    let ran_login = tfmgr_cli::commands::ensure_tui_authenticated(&client, false, &mut out)
        .await
        .unwrap();
    assert!(ran_login);
    let out_str = String::from_utf8(out).unwrap();
    assert!(out_str.contains("alice@canonical.com"));

    // Second call: already signed in -> skips OIDC login (Mock expect(1) enforces no second call).
    let mut out2 = Vec::new();
    let ran_login_again = tfmgr_cli::commands::ensure_tui_authenticated(&client, false, &mut out2)
        .await
        .unwrap();
    assert!(!ran_login_again);
}
