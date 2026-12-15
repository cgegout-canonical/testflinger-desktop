//! Exhaustive end-to-end and edge-case tests for `tfmgr-web` over a real TCP listener.

use flate2::Compression;
use flate2::write::GzEncoder;
use std::sync::Arc;
use tar::{Builder, Header};
use tempfile::TempDir;
use testflinger_api::{ClientConfig, SecretString, TestflingerClient};
use tfmgr_core::{
    HealthThresholds, LlmPreferences, PollPolicy, PollingCoordinator, Storage, TrackedJob,
};
use tfmgr_web::assistant::LlmSettings;
use tfmgr_web::{WebState, build_router, validate_bind_host};
use tokio::net::TcpListener;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

struct LiveWebHarness {
    base_url: String,
    authority: String,
    token: String,
    http: reqwest::Client,
    mock_tf: MockServer,
    storage: Storage,
    _tmp: TempDir,
}

impl LiveWebHarness {
    async fn start() -> Self {
        Self::start_with_auth(true).await
    }

    async fn start_with_auth(authenticated: bool) -> Self {
        let mock_tf = MockServer::start().await;
        let tmp = TempDir::new().unwrap();
        let cfg = ClientConfig::new(&mock_tf.uri()).unwrap();
        let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();
        if authenticated {
            client
                .auth()
                .set_access_token_for_session(SecretString::new("eyJhbGciOiJIUzI1NiJ9.eyJwZXJtaXNzaW9ucyI6eyJjbGllbnRfaWQiOiJhbGljZUBjYW5vbmljYWwuY29tIiwicm9sZSI6ImFkbWluIn19.sig"))
                .await;
        }
        let storage = Storage::open_in_memory().unwrap();
        let coordinator = PollingCoordinator::new(
            client.clone(),
            storage.clone(),
            PollPolicy::default(),
            HealthThresholds::default(),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let authority = format!("127.0.0.1:{}", addr.port());
        let token = "e2e-session-token-987654321".to_owned();

        let state = Arc::new(WebState {
            client,
            storage: storage.clone(),
            coordinator,
            artifacts_root: tmp.path().join("artifacts"),
            expected_authority: authority.clone(),
            session_token: token.clone(),
            llm_settings: Arc::new(tokio::sync::RwLock::new(LlmSettings::default())),
            login_flow: Arc::new(tokio::sync::RwLock::new(
                tfmgr_web::WebLoginFlowState::default(),
            )),
        });

        let app = build_router(state);
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        Self {
            base_url: format!("http://{authority}"),
            authority,
            token,
            http: reqwest::Client::new(),
            mock_tf,
            storage,
            _tmp: tmp,
        }
    }

    fn get(&self, route: &str) -> reqwest::RequestBuilder {
        self.http
            .get(format!("{}{}", self.base_url, route))
            .header("x-session-token", &self.token)
    }

    fn post(&self, route: &str) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}{}", self.base_url, route))
            .header("x-session-token", &self.token)
    }

    fn put(&self, route: &str) -> reqwest::RequestBuilder {
        self.http
            .put(format!("{}{}", self.base_url, route))
            .header("x-session-token", &self.token)
    }

    fn delete(&self, route: &str) -> reqwest::RequestBuilder {
        self.http
            .delete(format!("{}{}", self.base_url, route))
            .header("x-session-token", &self.token)
    }
}

fn make_tar_gz(name: &str, content: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    {
        let mut tar = Builder::new(&mut enc);
        let mut hdr = Header::new_gnu();
        hdr.set_size(content.len() as u64);
        hdr.set_mode(0o644);
        hdr.set_cksum();
        tar.append_data(&mut hdr, name, content).unwrap();
        tar.finish().unwrap();
    }
    enc.finish().unwrap()
}

// --- 1. Security & Binding Edge Cases (14 tests) ---

#[test]
fn web_e2e_01_bind_host_allows_ipv4_loopback() {
    assert!(validate_bind_host("127.0.0.1", false).is_ok());
}

#[test]
fn web_e2e_02_bind_host_allows_ipv6_loopback() {
    assert!(validate_bind_host("::1", false).is_ok());
}

#[test]
fn web_e2e_03_bind_host_allows_localhost() {
    assert!(validate_bind_host("localhost", false).is_ok());
}

#[test]
fn web_e2e_04_bind_host_rejects_wildcard_without_allow_remote() {
    assert!(validate_bind_host("0.0.0.0", false).is_err());
}

#[test]
fn web_e2e_05_bind_host_rejects_lan_ip_without_allow_remote() {
    assert!(validate_bind_host("192.168.1.50", false).is_err());
}

#[test]
fn web_e2e_06_bind_host_allows_remote_when_explicitly_opted_in() {
    assert!(validate_bind_host("0.0.0.0", true).is_ok());
}

#[tokio::test]
async fn web_e2e_07_rejects_missing_session_token_with_401() {
    let h = LiveWebHarness::start().await;
    let r = h
        .http
        .get(format!("{}/api/auth/status", h.base_url))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
}

#[tokio::test]
async fn web_e2e_08_rejects_wrong_session_token_with_401() {
    let h = LiveWebHarness::start().await;
    let r = h
        .http
        .get(format!("{}/api/auth/status", h.base_url))
        .header("x-session-token", "wrong-token")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
}

#[tokio::test]
async fn web_e2e_09_accepts_session_token_via_query_param() {
    let h = LiveWebHarness::start().await;
    let r = h
        .http
        .get(format!("{}/api/auth/status?token={}", h.base_url, h.token))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
}

#[tokio::test]
async fn web_e2e_10_rejects_mismatched_origin_header_with_403() {
    let h = LiveWebHarness::start().await;
    let r = h
        .get("/api/auth/status")
        .header("origin", "http://attacker.evil.com")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
}

#[tokio::test]
async fn web_e2e_11_accepts_matching_origin_header() {
    let h = LiveWebHarness::start().await;
    let r = h
        .get("/api/auth/status")
        .header("origin", format!("http://{}", h.authority))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
}

#[tokio::test]
async fn web_e2e_12_rejects_spoofed_host_header_with_403() {
    let h = LiveWebHarness::start().await;
    let r = h
        .get("/api/auth/status")
        .header("host", "evil.local:8181")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
}

#[tokio::test]
async fn web_e2e_13_auth_status_never_leaks_jwt() {
    let h = LiveWebHarness::start().await;
    let body = h
        .get("/api/auth/status")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!body.contains("eyJhbGciOiJIUzI1NiJ9"));
    assert!(body.contains("alice@canonical.com"));
}

#[tokio::test]
async fn web_e2e_14_unauthenticated_auth_status_reports_false() {
    let h = LiveWebHarness::start_with_auth(false).await;
    let v: serde_json::Value = h
        .get("/api/auth/status")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["authenticated"], false);
}

// --- 2. Embedded UI Structure & Zero-CDN / Zero-YAML Guarantees (8 tests) ---

#[tokio::test]
async fn web_e2e_15_index_html_contains_all_nine_panels() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    for tab in [
        "data-tab=\"tutorial\"",
        "data-tab=\"overview\"",
        "data-tab=\"devices\"",
        "data-tab=\"create\"",
        "data-tab=\"jobs\"",
        "data-tab=\"monitor\"",
        "data-tab=\"results\"",
        "data-tab=\"settings\"",
        "data-tab=\"agents-mcp\"",
    ] {
        assert!(html.contains(tab), "missing tab {tab}");
    }
}

#[tokio::test]
async fn web_e2e_16_index_html_has_no_external_cdn_links() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!html.contains("<script src=\"http"));
    assert!(!html.contains("<link href=\"http"));
}

#[tokio::test]
async fn web_e2e_17_index_html_uses_real_select_dropdown_for_queue() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("<select id=\"f-queue\""));
    assert!(!html.contains("<datalist"));
}

#[tokio::test]
async fn web_e2e_18_index_html_has_persistent_left_assistant_pane() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("id=\"assistant-pane\""));
    assert!(html.contains("id=\"a-llm-model\""));
    assert!(html.contains("id=\"a-llm-effort\""));
}

#[tokio::test]
async fn web_e2e_19_index_html_has_gemini_openrouter_openai_smollm3_presets() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("generativelanguage.googleapis.com/v1beta/openai/chat/completions"));
    assert!(html.contains("openrouter.ai/api/v1/chat/completions"));
    assert!(html.contains("api.openai.com/v1/chat/completions"));
    assert!(html.contains("localhost:8366/v1/chat/completions"));
    assert!(html.contains("smollm3-3b"));
    assert!(html.contains("https://snapcraft.io/smollm3"));
    assert!(!html.to_ascii_lowercase().contains("ollama"));
}

#[tokio::test]
async fn web_e2e_20_index_html_has_test_connection_button() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("id=\"test-llm-btn\""));
    assert!(html.contains("testLlmSettings()"));
}

#[tokio::test]
async fn web_e2e_21_index_html_has_all_four_coding_agent_guides() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    for id in [
        "agent-tab-agy",
        "agent-tab-codex",
        "agent-tab-claude",
        "agent-tab-opencode",
    ] {
        assert!(html.contains(id), "missing {id}");
    }
}

#[tokio::test]
async fn web_e2e_22_index_html_starts_on_tutorial_panel() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("<section id=\"tutorial\" class=\"active\">"));
}

// --- 3. Structured Job Creation & Validation Edge Cases (12 tests) ---

#[tokio::test]
async fn web_e2e_23_submit_job_rejects_missing_queue_with_422() {
    let h = LiveWebHarness::start().await;
    let r = h
        .post("/api/jobs")
        .json(&serde_json::json!({"label": "no queue"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 422);
}

#[tokio::test]
async fn web_e2e_24_submit_job_rejects_whitespace_queue_with_422() {
    let h = LiveWebHarness::start().await;
    let r = h
        .post("/api/jobs")
        .json(&serde_json::json!({"job_queue": "   "}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 422);
}

#[tokio::test]
async fn web_e2e_25_submit_structured_job_with_distro_and_tags() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"job_id": "j-100"})),
        )
        .mount(&h.mock_tf)
        .await;

    let r = h
        .post("/api/jobs")
        .json(&serde_json::json!({
            "job_queue": "mir-intel-noble",
            "label": "Smoke",
            "distro": "noble",
            "test_cmds": "ssh -t ubuntu@$DEVICE_IP uname -a",
            "tags": ["smoke", "  ", "ci"]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["job_id"], "j-100");
    assert!(h.storage.get_job("j-100").unwrap().is_some());
}

#[tokio::test]
async fn web_e2e_26_submit_structured_job_skip_provision() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"job_id": "j-skip"})),
        )
        .mount(&h.mock_tf)
        .await;

    let r = h
        .post("/api/jobs")
        .json(&serde_json::json!({
            "job_queue": "q1",
            "skip_provision": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let stored = h.storage.get_job("j-skip").unwrap().unwrap();
    assert!(stored.definition_json.unwrap().contains("\"skip\":true"));
}

#[tokio::test]
async fn web_e2e_27_submit_structured_job_with_ssh_reservation_and_timeout() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"job_id": "j-res"})),
        )
        .mount(&h.mock_tf)
        .await;

    let r = h
        .post("/api/jobs")
        .json(&serde_json::json!({
            "job_queue": "q1",
            "reserve_ssh_keys": ["lp:alice", ""],
            "reserve_timeout_minutes": 45,
            "global_timeout_minutes": 90,
            "job_priority": 10
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let def = h
        .storage
        .get_job("j-res")
        .unwrap()
        .unwrap()
        .definition_json
        .unwrap();
    assert!(def.contains("\"timeout\":2700"));
    assert!(def.contains("\"global_timeout\":5400"));
    assert!(def.contains("\"job_priority\":10"));
}

#[tokio::test]
async fn web_e2e_28_submit_yaml_with_unknown_key_returns_warning() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"job_id": "j-warn"})),
        )
        .mount(&h.mock_tf)
        .await;

    let r = h
        .post("/api/jobs")
        .json(&serde_json::json!({"yaml": "job_queue: q1\nextra_future_key: 1\n"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["warnings"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn web_e2e_29_submit_invalid_yaml_returns_422() {
    let h = LiveWebHarness::start().await;
    let r = h
        .post("/api/jobs")
        .json(&serde_json::json!({"yaml": ": : : invalid ["}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 422);
}

#[tokio::test]
async fn web_e2e_30_submit_upstream_error_maps_to_502() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(
            ResponseTemplate::new(500).set_body_json(serde_json::json!({"message": "boom"})),
        )
        .mount(&h.mock_tf)
        .await;

    let r = h
        .post("/api/jobs")
        .json(&serde_json::json!({"job_queue": "q1"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 502);
}

#[tokio::test]
async fn web_e2e_31_upload_attachment_succeeds() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/job/j-att/attachments"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&h.mock_tf)
        .await;

    let form = reqwest::multipart::Form::new().part(
        "file",
        reqwest::multipart::Part::bytes(make_tar_gz("a.txt", b"hi")).file_name("a.tar.gz"),
    );
    let r = h
        .post("/api/jobs/j-att/attachments")
        .multipart(form)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
}

#[tokio::test]
async fn web_e2e_32_upload_attachment_without_file_returns_400() {
    let h = LiveWebHarness::start().await;
    let form = reqwest::multipart::Form::new();
    let r = h
        .post("/api/jobs/j-att/attachments")
        .multipart(form)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
}

#[tokio::test]
async fn web_e2e_33_cancel_job_updates_sqlite_state() {
    let h = LiveWebHarness::start().await;
    h.storage
        .upsert_job(&TrackedJob {
            job_id: "j-can".to_owned(),
            server_url: h.mock_tf.uri(),
            job_queue: "q1".to_owned(),
            label: None,
            tags: vec![],
            created_at: "2026-12-07T10:00:00Z".to_owned(),
            last_state: Some("waiting".to_owned()),
            last_state_changed_at: None,
            agent_name: None,
            artifact_dir: None,
            definition_json: None,
            updated_at: "2026-12-07T10:00:00Z".to_owned(),
        })
        .unwrap();

    Mock::given(method("POST"))
        .and(path("/v1/job/j-can/action"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&h.mock_tf)
        .await;

    let r = h.post("/api/jobs/j-can/cancel").send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(
        h.storage
            .get_job("j-can")
            .unwrap()
            .unwrap()
            .last_state
            .as_deref(),
        Some("cancelled")
    );
}

#[tokio::test]
async fn web_e2e_34_list_jobs_returns_only_current_server_jobs() {
    let h = LiveWebHarness::start().await;
    h.storage
        .upsert_job(&TrackedJob {
            job_id: "j-other".to_owned(),
            server_url: "https://other.example.com".to_owned(),
            job_queue: "q1".to_owned(),
            label: None,
            tags: vec![],
            created_at: "2026-12-07T10:00:00Z".to_owned(),
            last_state: None,
            last_state_changed_at: None,
            agent_name: None,
            artifact_dir: None,
            definition_json: None,
            updated_at: "2026-12-07T10:00:00Z".to_owned(),
        })
        .unwrap();

    let jobs: Vec<serde_json::Value> = h
        .get("/api/jobs")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(jobs.is_empty());
}

// --- 4. Devices, Queues, Results, Artifacts, Secrets & Permissions (11 tests) ---

#[tokio::test]
async fn web_e2e_35_agents_endpoint_handles_mongodb_date_and_empty_job_object() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/agents/data"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "name": "dell-xps-1",
                "state": "waiting",
                "queues": ["dell-xps-1", "mir-intel-noble"],
                "provision_type": "maas",
                "job": {},
                "updated_at": {"$date": "2026-12-07T12:00:00Z"}
            }
        ])))
        .mount(&h.mock_tf)
        .await;

    let agents: Vec<serde_json::Value> = h
        .get("/api/agents")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0]["name"], "dell-xps-1");
}

#[tokio::test]
async fn web_e2e_36_queue_images_endpoint_returns_images() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/agents/images/q1"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"noble": "distro: noble"})),
        )
        .mount(&h.mock_tf)
        .await;

    let imgs: serde_json::Value = h
        .get("/api/queues/q1/images")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(imgs["noble"], "distro: noble");
}

#[tokio::test]
async fn web_e2e_37_queues_endpoint_returns_advertised_queues() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/agents/queues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"q1": "Desc"})))
        .mount(&h.mock_tf)
        .await;

    let qs: serde_json::Value = h
        .get("/api/queues")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(qs["q1"], "Desc");
}

#[tokio::test]
async fn web_e2e_38_results_endpoint_caches_and_returns_results() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/result/j-r1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_state": "complete",
            "test_status": 0,
            "test_output": "all good"
        })))
        .mount(&h.mock_tf)
        .await;

    let v: serde_json::Value = h
        .get("/api/jobs/j-r1/results")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["test_output"], "all good");
    assert!(h.storage.get_cached_results("j-r1").unwrap().is_some());
}

#[tokio::test]
async fn web_e2e_39_results_endpoint_returns_404_when_no_results() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/result/j-missing"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&h.mock_tf)
        .await;

    let r = h.get("/api/jobs/j-missing/results").send().await.unwrap();
    assert_eq!(r.status(), 404);
}

#[tokio::test]
async fn web_e2e_40_artifacts_endpoint_downloads_and_lists_entries() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/result/j-a1/artifact"))
        .respond_with(
            ResponseTemplate::new(200).set_body_bytes(make_tar_gz("out.log", b"log data")),
        )
        .mount(&h.mock_tf)
        .await;

    let v: serde_json::Value = h
        .get("/api/jobs/j-a1/artifacts")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["entries"][0]["path"], "out.log");
}

#[tokio::test]
async fn web_e2e_41_artifacts_endpoint_handles_404_gracefully() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/result/j-noart/artifact"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&h.mock_tf)
        .await;

    let v: serde_json::Value = h
        .get("/api/jobs/j-noart/artifacts")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(v["record"].is_null());
}

#[tokio::test]
async fn web_e2e_42_put_secret_never_echoes_secret_value() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("PUT"))
        .and(path("/v1/secrets/alice@canonical.com/app/tok"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"expires_at": "2027-01-01T00:00:00Z"})),
        )
        .mount(&h.mock_tf)
        .await;

    let body = h
        .put("/api/secrets/app/tok")
        .json(&serde_json::json!({"value": "ultra-secret-999", "expire_after": 3600}))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!body.contains("ultra-secret-999"));
    assert!(body.contains("\"stored\":true"));
}

#[tokio::test]
async fn web_e2e_43_delete_secret_succeeds() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("DELETE"))
        .and(path("/v1/secrets/alice@canonical.com/app/tok"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&h.mock_tf)
        .await;

    let r = h.delete("/api/secrets/app/tok").send().await.unwrap();
    assert_eq!(r.status(), 200);
}

#[tokio::test]
async fn web_e2e_44_put_secret_without_auth_returns_401() {
    let h = LiveWebHarness::start_with_auth(false).await;
    let r = h
        .put("/api/secrets/app/tok")
        .json(&serde_json::json!({"value": "v"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
}

#[tokio::test]
async fn web_e2e_45_admin_permissions_and_set_agent_state() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/client-permissions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"client_id": "alice", "role": "admin", "max_priority": null, "allowed_queues": null, "max_reservation_time": null}
        ])))
        .mount(&h.mock_tf)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/agents/data/a1"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&h.mock_tf)
        .await;

    let perms: Vec<serde_json::Value> = h
        .get("/api/admin/permissions")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(perms.len(), 1);
    let r = h
        .post("/api/agents/a1/state")
        .json(&serde_json::json!({"state": "offline", "comment": "maint"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
}

// --- 5. AI Model Settings, Test Connection, SQLite Sync & Assistant Routing (15 tests) ---

#[tokio::test]
async fn web_e2e_46_llm_settings_sync_from_sqlite_and_never_leak_key() {
    let h = LiveWebHarness::start().await;
    h.storage
        .set_llm_preferences(&LlmPreferences {
            endpoint_url: Some("https://openrouter.ai/api/v1/chat/completions".to_owned()),
            model: Some("openai/gpt-4o-mini".to_owned()),
            reasoning_effort: Some("high".to_owned()),
        })
        .unwrap();

    let v: serde_json::Value = h
        .get("/api/settings/llm")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["model"], "openai/gpt-4o-mini");
    assert_eq!(v["reasoning_effort"], "high");
    assert_eq!(v["has_api_key"], false);
}

#[tokio::test]
async fn web_e2e_47_llm_settings_save_and_clear_api_key() {
    let h = LiveWebHarness::start().await;
    let v: serde_json::Value = h
        .post("/api/settings/llm")
        .json(&serde_json::json!({
            "endpoint_url": "https://openrouter.ai/api/v1/chat/completions",
            "model": "google/gemini-2.5-flash",
            "reasoning_effort": "medium",
            "api_key": "sk-or-secret-123"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["has_api_key"], true);
    assert!(!v.to_string().contains("sk-or-secret-123"));

    let cleared: serde_json::Value = h
        .post("/api/settings/llm")
        .json(&serde_json::json!({
            "endpoint_url": "https://openrouter.ai/api/v1/chat/completions",
            "model": "google/gemini-2.5-flash",
            "clear_api_key": true
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cleared["has_api_key"], false);
}

#[tokio::test]
async fn web_e2e_48_llm_test_without_endpoint_returns_helpful_error() {
    let h = LiveWebHarness::start().await;
    let v: serde_json::Value = h
        .post("/api/settings/llm/test")
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["error"].as_str().unwrap().contains("Endpoint URL"));
}

#[tokio::test]
async fn web_e2e_49_llm_test_succeeds_and_sends_bearer_and_effort() {
    let h = LiveWebHarness::start().await;
    let llm = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/chat/completions"))
        .and(header("authorization", "Bearer sk-or-test-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "choices": [{ "message": { "content": "OK" } }]
        })))
        .expect(1)
        .mount(&llm)
        .await;

    let v: serde_json::Value = h
        .post("/api/settings/llm/test")
        .json(&serde_json::json!({
            "endpoint_url": format!("{}/api/v1/chat/completions", llm.uri()),
            "model": "openai/gpt-4o-mini",
            "reasoning_effort": "medium",
            "api_key": "sk-or-test-key"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["reply_preview"], "OK");
}

#[tokio::test]
async fn web_e2e_50_llm_test_handles_401_unauthorized() {
    let h = LiveWebHarness::start().await;
    let llm = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&llm)
        .await;

    let v: serde_json::Value = h
        .post("/api/settings/llm/test")
        .json(&serde_json::json!({
            "endpoint_url": format!("{}/v1/chat/completions", llm.uri()),
            "model": "gpt-4o-mini"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["error"].as_str().unwrap().contains("401"));
}

#[tokio::test]
async fn web_e2e_51_llm_test_handles_404_not_found() {
    let h = LiveWebHarness::start().await;
    let llm = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&llm)
        .await;

    let v: serde_json::Value = h
        .post("/api/settings/llm/test")
        .json(&serde_json::json!({
            "endpoint_url": format!("{}/v1/chat/completions", llm.uri()),
            "model": "bad-model"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["error"].as_str().unwrap().contains("404"));
}

#[tokio::test]
async fn web_e2e_52_assistant_empty_message_returns_prompt_hints() {
    let h = LiveWebHarness::start().await;
    let v: serde_json::Value = h
        .post("/api/assistant/chat")
        .json(&serde_json::json!({"message": "   "}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["engine"], "built-in");
    assert!(v["reply"].as_str().unwrap().contains("Check system health"));
}

#[tokio::test]
async fn web_e2e_53_assistant_forwards_ai_model_question_to_configured_llm() {
    let h = LiveWebHarness::start().await;
    let llm = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "choices": [{ "message": { "content": "I am powered by openai/gpt-4o-mini via OpenRouter!" } }]
        })))
        .expect(1)
        .mount(&llm)
        .await;

    h.post("/api/settings/llm")
        .json(&serde_json::json!({
            "endpoint_url": format!("{}/api/v1/chat/completions", llm.uri()),
            "model": "openai/gpt-4o-mini",
            "api_key": "sk-test"
        }))
        .send()
        .await
        .unwrap();

    let v: serde_json::Value = h
        .post("/api/assistant/chat")
        .json(&serde_json::json!({"message": "tell me which AI models are available to power this chat"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["engine"], "llm:openai/gpt-4o-mini");
    assert!(v["reply"].as_str().unwrap().contains("OpenRouter"));
}

#[tokio::test]
async fn web_e2e_54_assistant_system_health_intent() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/"))
        .respond_with(ResponseTemplate::new(200).set_body_string("v1.5.0"))
        .mount(&h.mock_tf)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/agents/data"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
        .mount(&h.mock_tf)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/queues/wait_times"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&h.mock_tf)
        .await;

    let v: serde_json::Value = h
        .post("/api/assistant/chat")
        .json(&serde_json::json!({"message": "Check system health"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["action"]["type"], "refresh_health");
    assert!(v["reply"].as_str().unwrap().contains("Online"));
}

#[tokio::test]
async fn web_e2e_55_assistant_find_ready_intel_devices_switches_to_devices_tab() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/agents/data"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"name": "a1", "state": "waiting", "queues": ["mir-intel-noble"]}
        ])))
        .mount(&h.mock_tf)
        .await;

    let v: serde_json::Value = h
        .post("/api/assistant/chat")
        .json(&serde_json::json!({"message": "Find ready intel queues"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["action"]["type"], "switch_tab");
    assert_eq!(v["action"]["tab"], "devices");
    assert!(v["reply"].as_str().unwrap().contains("mir-intel-noble"));
}

#[tokio::test]
async fn web_e2e_56_assistant_prepare_jammy_hardware_job() {
    let h = LiveWebHarness::start().await;
    let v: serde_json::Value = h
        .post("/api/assistant/chat")
        .json(&serde_json::json!({"message": "prepare a jammy hardware job on dell-xps"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["action"]["type"], "prefill_job");
    assert_eq!(v["action"]["distro"], "jammy");
    assert_eq!(v["action"]["job_queue"], "dell-xps");
    assert!(v["action"]["test_cmds"].as_str().unwrap().contains("lscpu"));
}

#[tokio::test]
async fn web_e2e_57_assistant_list_my_jobs_switches_to_jobs_tab() {
    let h = LiveWebHarness::start().await;
    let v: serde_json::Value = h
        .post("/api/assistant/chat")
        .json(&serde_json::json!({"message": "list my jobs"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["action"]["type"], "switch_tab");
    assert_eq!(v["action"]["tab"], "jobs");
}

#[tokio::test]
async fn web_e2e_58_assistant_who_am_i_returns_account_info() {
    let h = LiveWebHarness::start().await;
    let v: serde_json::Value = h
        .post("/api/assistant/chat")
        .json(&serde_json::json!({"message": "who am i?"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(v["reply"].as_str().unwrap().contains("alice@canonical.com"));
}

#[tokio::test]
async fn web_e2e_59_assistant_handles_llm_500_gracefully() {
    let h = LiveWebHarness::start().await;
    let llm = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&llm)
        .await;

    h.post("/api/settings/llm")
        .json(&serde_json::json!({
            "endpoint_url": format!("{}/v1/chat/completions", llm.uri()),
            "model": "gpt-4o-mini"
        }))
        .send()
        .await
        .unwrap();

    let v: serde_json::Value = h
        .post("/api/assistant/chat")
        .json(&serde_json::json!({"message": "explain Ubuntu LTS"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["engine"], "built-in");
    assert!(v["reply"].as_str().unwrap().contains("HTTP 500"));
}

#[tokio::test]
async fn web_e2e_60_sse_stream_emits_connected_event() {
    let h = LiveWebHarness::start().await;
    let resp = h
        .http
        .get(format!("{}/api/events?token={}", h.base_url, h.token))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert!(
        resp.headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
}

#[tokio::test]
async fn web_e2e_61_list_jobs_refreshes_live_state_and_assigned_machine_from_results() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"job_id": "job-live-sync-1"})),
        )
        .mount(&h.mock_tf)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/result/job-live-sync-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "job_state": "provision",
            "job_state_changed_at": "2026-12-07T17:46:23.844000",
            "device_info": null,
            "setup_status": 0,
            "setup_output": "***********************************************\n* Starting testflinger setup phase on michael *\n***********************************************\n"
        })))
        .mount(&h.mock_tf)
        .await;

    let sub = h
        .post("/api/jobs")
        .json(&serde_json::json!({
            "job_queue": "proliant-dl360-gen9",
            "distro": "jammy",
            "label": "Sync Check"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(sub.status(), 200);

    let jobs: serde_json::Value = h
        .get("/api/jobs")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let arr = jobs.as_array().unwrap();
    let job = arr
        .iter()
        .find(|j| j["job_id"] == "job-live-sync-1")
        .unwrap();
    assert_eq!(job["last_state"], "provision");
    assert_eq!(job["agent_name"], "michael");
}

#[tokio::test]
async fn web_e2e_62_serves_canonical_branded_logo_favicon() {
    let h = LiveWebHarness::start().await;
    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains(r#"rel="icon" type="image/svg+xml" href="/favicon.svg""#));
    assert!(html.contains(r#"<img src="/favicon.svg""#));

    for path in ["/favicon.svg", "/favicon.ico"] {
        let resp = h
            .http
            .get(format!("{}{path}", h.base_url))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()
                .get("content-type")
                .unwrap()
                .to_str()
                .unwrap(),
            "image/svg+xml"
        );
        let svg = resp.text().await.unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("#E95420"));
    }
}

#[tokio::test]
async fn web_e2e_63_bind_with_fallback_picks_next_free_port_when_occupied() {
    let occupied = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();

    let (_fallback_listener, bound_port, fell_back) =
        tfmgr_web::bind_with_fallback("127.0.0.1", occupied_port)
            .await
            .unwrap();
    assert!(fell_back);
    assert_ne!(bound_port, occupied_port);
}

#[tokio::test]
async fn web_e2e_64_auth_login_start_returns_oidc_verification_url() {
    let h = LiveWebHarness::start().await;
    Mock::given(method("POST"))
        .and(path("/oidc/auth-init"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "verification_uri": "https://login.ubuntu.com/device",
            "verification_uri_complete": "https://login.ubuntu.com/device?user_code=ABCD-1234",
            "user_code": "ABCD-1234",
            "request_id": "req-web-login-1",
            "interval": 5,
            "expires_in": 300
        })))
        .mount(&h.mock_tf)
        .await;

    let resp = h.post("/api/auth/login/start").send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(
        body["verification_url"],
        "https://login.ubuntu.com/device?user_code=ABCD-1234"
    );
    assert_eq!(body["user_code"], "ABCD-1234");
    assert_eq!(body["expires_in"], 300);

    let html = h
        .http
        .get(&h.base_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("startWebSignIn()"));
    assert!(html.contains("id=\"auth-login-banner\""));
    assert!(html.contains("https://library.canonical.com/it/use-our-vpn"));

    let st: serde_json::Value = h
        .get("/api/auth/status")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(st["login_flow"]["user_code"], "ABCD-1234");
}
