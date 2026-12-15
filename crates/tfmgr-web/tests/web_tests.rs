use axum::body::Body;
use axum::http::{Request, StatusCode};
use std::sync::Arc;
use tempfile::TempDir;
use testflinger_api::{ClientConfig, SecretString, TestflingerClient};
use tfmgr_core::{HealthThresholds, PollPolicy, PollingCoordinator, Storage};
use tfmgr_web::{WebState, build_router, validate_bind_host};
use tower::ServiceExt;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn make_test_app(server: &MockServer, tmp: &TempDir) -> axum::Router {
    let cfg = ClientConfig::new(&server.uri()).unwrap();
    let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();
    client
        .auth()
        .set_access_token_for_session(SecretString::new("secret-jwt-must-never-leak"))
        .await;
    let storage = Storage::open_in_memory().unwrap();
    let coordinator = PollingCoordinator::new(
        client.clone(),
        storage.clone(),
        PollPolicy::default(),
        HealthThresholds::default(),
    );
    let state = Arc::new(WebState {
        client,
        storage,
        coordinator,
        artifacts_root: tmp.path().join("artifacts"),
        expected_authority: "127.0.0.1:8080".to_owned(),
        session_token: "tok-secret-123".to_owned(),
        llm_settings: Arc::new(tokio::sync::RwLock::new(
            tfmgr_web::assistant::LlmSettings::default(),
        )),
        login_flow: Arc::new(tokio::sync::RwLock::new(
            tfmgr_web::WebLoginFlowState::default(),
        )),
    });
    build_router(state)
}

#[test]
fn loopback_guard_refuses_non_loopback_unless_allow_remote() {
    assert!(validate_bind_host("127.0.0.1", false).is_ok());
    assert!(validate_bind_host("::1", false).is_ok());
    assert!(validate_bind_host("localhost", false).is_ok());
    assert!(validate_bind_host("0.0.0.0", false).is_err());
    assert!(validate_bind_host("0.0.0.0", true).is_ok());
}

#[tokio::test]
async fn security_checks_enforce_host_origin_and_session_token() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let app = make_test_app(&server, &tmp).await;

    // 1. Bad Host header -> 403
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/status")
                .header("host", "evil.example.com:8080")
                .header("x-session-token", "tok-secret-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 2. Bad Origin header -> 403
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/status")
                .header("host", "127.0.0.1:8080")
                .header("origin", "http://evil.example.com")
                .header("x-session-token", "tok-secret-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 3. Missing session token -> 401
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/status")
                .header("host", "127.0.0.1:8080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 4. Valid Host + Origin + session token -> 200 and NEVER leaks JWT
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/status")
                .header("host", "127.0.0.1:8080")
                .header("origin", "http://127.0.0.1:8080")
                .header("x-session-token", "tok-secret-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 64)
        .await
        .unwrap();
    let body_str = String::from_utf8(body.to_vec()).unwrap();
    assert!(!body_str.contains("secret-jwt-must-never-leak"));
}

#[tokio::test]
async fn web_routes_index_jobs_health_and_sse() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();

    Mock::given(method("GET"))
        .and(path("/v1/"))
        .respond_with(ResponseTemplate::new(200).set_body_string("Testflinger Server v1.0"))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/agents/data"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/queues/wait_times"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v1/job"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"job_id": "web-job-1"})),
        )
        .mount(&server)
        .await;

    let app = make_test_app(&server, &tmp).await;

    // Index HTML served
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("host", "127.0.0.1:8080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Submit job via structured parameters (no YAML required)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/jobs")
                .header("host", "127.0.0.1:8080")
                .header("x-session-token", "tok-secret-123")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "job_queue": "q1",
                        "label": "Friendly smoke test",
                        "distro": "noble",
                        "test_cmds": "ssh -t ubuntu@$DEVICE_IP lsb_release -a",
                        "tags": ["smoke"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // System health route
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health/system")
                .header("host", "127.0.0.1:8080")
                .header("x-session-token", "tok-secret-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Assistant chat endpoint handles plain-English job preparation
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/assistant/chat")
                .header("host", "127.0.0.1:8080")
                .header("x-session-token", "tok-secret-123")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"message": "prepare a noble job on mir-intel-noble"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 64)
        .await
        .unwrap();
    let chat: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(chat["action"]["type"], "prefill_job");
    assert_eq!(chat["action"]["job_queue"], "mir-intel-noble");

    // Regression: asking which AI models are available must NOT be hijacked as a device queue query
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/assistant/chat")
                .header("host", "127.0.0.1:8080")
                .header("x-session-token", "tok-secret-123")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "message": "tell me which AI models are available to power this chat"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 64)
        .await
        .unwrap();
    let ai_chat: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let reply = ai_chat["reply"].as_str().unwrap();
    assert!(reply.contains("Google Gemini") && reply.contains("OpenRouter"));
    assert!(!reply.contains("Ready device queues"));

    // Settings -> AI Model Settings saves endpoint/model/effort/key and NEVER leaks API key
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/settings/llm")
                .header("host", "127.0.0.1:8080")
                .header("x-session-token", "tok-secret-123")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "endpoint_url": "https://api.openai.com/v1/chat/completions",
                        "model": "o3-mini",
                        "reasoning_effort": "medium",
                        "api_key": "sk-never-leak-me"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 64)
        .await
        .unwrap();
    let body_str = String::from_utf8(body.to_vec()).unwrap();
    assert!(!body_str.contains("sk-never-leak-me"));
    let llm_view: serde_json::Value = serde_json::from_str(&body_str).unwrap();
    assert_eq!(llm_view["model"], "o3-mini");
    assert_eq!(llm_view["reasoning_effort"], "medium");
    assert_eq!(llm_view["has_api_key"], true);

    // Test Connection button endpoint succeeds against mocked OpenAI-compatible server
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "choices": [{ "message": { "content": "OK" } }]
        })))
        .mount(&server)
        .await;

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/settings/llm/test")
                .header("host", "127.0.0.1:8080")
                .header("x-session-token", "tok-secret-123")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "endpoint_url": format!("{}/v1/chat/completions", server.uri()),
                        "model": "o3-mini"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 64)
        .await
        .unwrap();
    let test_res: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(test_res["ok"], true);
    assert_eq!(test_res["reply_preview"], "OK");

    // SSE stream returns text/event-stream
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/events?token=tok-secret-123")
                .header("host", "127.0.0.1:8080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(ct.starts_with("text/event-stream"));
}
