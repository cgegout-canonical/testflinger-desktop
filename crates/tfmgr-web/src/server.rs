//! `axum` router, middleware, REST + SSE handlers, and server runner for `tfmgr-web`.

use crate::assets::{FAVICON_SVG, INDEX_HTML};
use crate::security::{
    check_host_and_origin, check_session_token, generate_session_token, validate_bind_host,
};
use async_stream::stream;
use axum::extract::{Multipart, Path, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use chrono::Utc;
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use testflinger_api::{SecretString, SecretWriteRequest, TestflingerClient};
use tfmgr_core::{
    HealthThresholds, JobFilter, PollPolicy, PollingCoordinator, Storage, TrackedJob,
    download_job_artifacts, list_archive_contents, parse_and_validate_job,
};

/// Configuration for running the local web dashboard.
#[derive(Debug, Clone)]
pub struct WebConfig {
    /// Bind host (default `127.0.0.1`).
    pub host: String,
    /// Bind port (default `8181`).
    pub port: u16,
    /// Must be `true` to bind to a non-loopback address.
    pub allow_remote: bool,
    /// Local artifacts root directory.
    pub artifacts_root: PathBuf,
    /// Optional explicit session token (generated randomly if `None`).
    pub session_token: Option<String>,
}

/// In-memory status of an active or most-recent browser OIDC device sign-in flow.
#[derive(Debug, Clone, Serialize)]
pub struct WebLoginFlowState {
    /// `"idle"`, `"pending"`, `"succeeded"`, or `"failed"`.
    pub status: String,
    /// Monotonic flow counter so superseded pollers never overwrite newer attempts.
    #[serde(skip_serializing)]
    pub flow_id: u64,
    /// Verification URL opened for the user (with code pre-filled when available).
    pub verification_url: Option<String>,
    /// One-time user code displayed in the banner.
    pub user_code: Option<String>,
    /// Human-readable error message if the last sign-in attempt failed.
    pub error: Option<String>,
}

impl Default for WebLoginFlowState {
    fn default() -> Self {
        Self {
            status: "idle".to_owned(),
            flow_id: 0,
            verification_url: None,
            user_code: None,
            error: None,
        }
    }
}

/// Shared application state for `axum` handlers.
#[derive(Clone)]
pub struct WebState {
    /// Testflinger API client.
    pub client: TestflingerClient,
    /// SQLite storage.
    pub storage: Storage,
    /// Polling coordinator for SSE broadcasts and health snapshots.
    pub coordinator: PollingCoordinator,
    /// Artifacts root directory.
    pub artifacts_root: PathBuf,
    /// Expected `Host` authority (`<host>:<port>`).
    pub expected_authority: String,
    /// Random launch session token required on `/api/*`.
    pub session_token: String,
    /// In-memory AI model settings (endpoint, model, effort, API key).
    pub llm_settings: Arc<tokio::sync::RwLock<crate::assistant::LlmSettings>>,
    /// In-memory browser OIDC sign-in flow tracker (zero secrets).
    pub login_flow: Arc<tokio::sync::RwLock<WebLoginFlowState>>,
}

/// Build the `axum::Router` with security middleware and all REST/SSE endpoints.
pub fn build_router(state: Arc<WebState>) -> Router {
    let api_routes = Router::new()
        .route("/auth/status", get(api_auth_status))
        .route("/auth/login/start", post(api_auth_login_start))
        .route("/auth/oidc/init", post(api_oidc_init))
        .route("/health/system", get(api_health_system))
        .route("/queues", get(api_queues))
        .route("/queues/{queue}/images", get(api_queue_images))
        .route("/agents", get(api_agents))
        .route("/agents/{name}/state", post(api_set_agent_state))
        .route("/jobs", get(api_list_jobs).post(api_submit_job))
        .route("/jobs/{id}/attachments", post(api_upload_attachment))
        .route("/jobs/{id}/cancel", post(api_cancel_job))
        .route("/jobs/{id}/results", get(api_job_results))
        .route("/jobs/{id}/artifacts", get(api_job_artifacts))
        .route("/admin/permissions", get(api_admin_permissions))
        .route("/secrets/{*path}", put(api_put_secret))
        .route("/secrets/{*path}", delete(api_delete_secret))
        .route(
            "/settings/llm",
            get(api_get_llm_settings).post(api_update_llm_settings),
        )
        .route("/settings/llm/test", post(api_test_llm_settings))
        .route("/assistant/chat", post(api_assistant_chat))
        .route("/events", get(api_sse_events))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            require_session_middleware,
        ));

    Router::new()
        .route("/", get(index_handler))
        .route("/favicon.svg", get(favicon_handler))
        .route("/favicon.ico", get(favicon_handler))
        .nest("/api", api_routes)
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            host_origin_middleware,
        ))
        .with_state(state)
}

/// Non-secret metadata recorded while `tfmgr web` is running so `tfmgr status`
/// can report which local dashboard instance is active.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRuntimeRecord {
    /// Process ID of the running `tfmgr web` instance.
    pub pid: u32,
    /// Bound host address.
    pub host: String,
    /// Bound TCP port.
    pub port: u16,
    /// RFC 3339 UTC timestamp when the server started.
    pub started_at: String,
}

/// Default path for the non-secret web runtime state file (`web-runtime.json`).
#[must_use]
pub fn default_runtime_state_path(artifacts_root: &std::path::Path) -> PathBuf {
    artifacts_root
        .parent()
        .map(|p| p.join("web-runtime.json"))
        .unwrap_or_else(|| artifacts_root.join("web-runtime.json"))
}

/// Read the last recorded web runtime state, if present and valid JSON.
#[must_use]
pub fn read_web_runtime_record(path: &std::path::Path) -> Option<WebRuntimeRecord> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

struct RuntimeFileGuard(PathBuf);

impl Drop for RuntimeFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Bind `host:preferred_port`, automatically falling back to the next free port
/// (`preferred_port + 1 ..= preferred_port + 20`, then OS-assigned `:0`) when
/// `preferred_port` is already in use.
pub async fn bind_with_fallback(
    host: &str,
    preferred_port: u16,
) -> Result<(tokio::net::TcpListener, u16, bool), std::io::Error> {
    let primary = format!("{host}:{preferred_port}");
    match tokio::net::TcpListener::bind(&primary).await {
        Ok(listener) => {
            let port = listener.local_addr()?.port();
            return Ok((listener, port, false));
        }
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse && preferred_port > 0 => {}
        Err(err) => return Err(err),
    }

    for offset in 1..=20u16 {
        if let Some(candidate) = preferred_port.checked_add(offset) {
            let addr = format!("{host}:{candidate}");
            if let Ok(listener) = tokio::net::TcpListener::bind(&addr).await {
                let port = listener.local_addr()?.port();
                return Ok((listener, port, true));
            }
        }
    }

    let listener = tokio::net::TcpListener::bind(format!("{host}:0")).await?;
    let port = listener.local_addr()?.port();
    Ok((listener, port, true))
}

/// Start the local web dashboard server, printing the tokenized launch URL.
pub async fn run_web_server(
    client: TestflingerClient,
    storage: Storage,
    config: WebConfig,
) -> Result<(), tfmgr_core::CoreError> {
    validate_bind_host(&config.host, config.allow_remote)
        .map_err(tfmgr_core::CoreError::Validation)?;

    let (listener, bound_port, fell_back) = bind_with_fallback(&config.host, config.port).await?;
    if fell_back {
        eprintln!(
            "Note: port {} is already in use; bound web dashboard to port {} instead.",
            config.port, bound_port
        );
    }

    if config.allow_remote {
        eprintln!(
            "WARNING: --allow-remote enabled; binding dashboard on {}:{}. Ensure network access is trusted.",
            config.host, bound_port
        );
    }

    let token = config.session_token.unwrap_or_else(generate_session_token);
    let authority = format!("{}:{}", config.host, bound_port);
    let runtime_path = default_runtime_state_path(&config.artifacts_root);
    let coordinator = PollingCoordinator::new(
        client.clone(),
        storage.clone(),
        PollPolicy::default(),
        HealthThresholds::default(),
    );

    let mut initial_llm = crate::assistant::LlmSettings::from_env();
    if let Ok(db_prefs) = storage.get_llm_preferences() {
        if db_prefs.endpoint_url.is_some() {
            initial_llm.endpoint_url = db_prefs.endpoint_url;
        }
        if db_prefs.model.is_some() {
            initial_llm.model = db_prefs.model;
        }
        if db_prefs.reasoning_effort.is_some() {
            initial_llm.reasoning_effort = db_prefs.reasoning_effort;
        }
    }

    let state = Arc::new(WebState {
        client,
        storage,
        coordinator,
        artifacts_root: config.artifacts_root,
        expected_authority: authority.clone(),
        session_token: token.clone(),
        llm_settings: Arc::new(tokio::sync::RwLock::new(initial_llm)),
        login_flow: Arc::new(tokio::sync::RwLock::new(WebLoginFlowState::default())),
    });

    if let Some(parent) = runtime_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let rec = WebRuntimeRecord {
        pid: std::process::id(),
        host: config.host.clone(),
        port: bound_port,
        started_at: chrono::Utc::now().to_rfc3339(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&rec) {
        let _ = std::fs::write(&runtime_path, json);
    }
    let _runtime_guard = RuntimeFileGuard(runtime_path);

    let app = build_router(state);
    eprintln!("tfmgr web dashboard listening at http://{authority}/?token={token}");

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;

    Ok(())
}

async fn host_origin_middleware(
    State(state): State<Arc<WebState>>,
    req: Request,
    next: Next,
) -> Response {
    if let Err(status) = check_host_and_origin(req.headers(), &state.expected_authority) {
        return (status, "forbidden host or origin").into_response();
    }
    next.run(req).await
}

async fn require_session_middleware(
    State(state): State<Arc<WebState>>,
    req: Request,
    next: Next,
) -> Response {
    if let Err(status) = check_session_token(req.headers(), req.uri(), &state.session_token) {
        return (status, "missing or invalid session token").into_response();
    }
    next.run(req).await
}

async fn index_handler() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn favicon_handler() -> Response {
    (
        [
            (axum::http::header::CONTENT_TYPE, "image/svg+xml"),
            (axum::http::header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        FAVICON_SVG,
    )
        .into_response()
}

#[derive(Serialize)]
struct SafeAuthResponse {
    server_url: String,
    authenticated: bool,
    client_id: Option<String>,
    role: Option<String>,
    has_stored_refresh_token: bool,
    login_flow: WebLoginFlowState,
}

#[derive(Serialize)]
struct AuthLoginStartResponse {
    verification_url: String,
    verification_uri: String,
    user_code: String,
    expires_in: u64,
}

async fn api_auth_login_start(State(state): State<Arc<WebState>>) -> Response {
    match state.client.auth().start_oidc_login().await {
        Ok(init) => {
            let verification_url = init
                .verification_uri_complete
                .clone()
                .unwrap_or_else(|| init.verification_uri.clone());
            let resp = AuthLoginStartResponse {
                verification_url: verification_url.clone(),
                verification_uri: init.verification_uri.clone(),
                user_code: init.user_code.clone(),
                expires_in: init.expires_in,
            };

            let my_flow_id = {
                let mut flow = state.login_flow.write().await;
                flow.flow_id = flow.flow_id.saturating_add(1);
                flow.status = "pending".to_owned();
                flow.verification_url = Some(verification_url);
                flow.user_code = Some(init.user_code.clone());
                flow.error = None;
                flow.flow_id
            };

            let client = state.client.clone();
            let flow_lock = Arc::clone(&state.login_flow);
            tokio::spawn(async move {
                let result = client.auth().poll_oidc_login(&init).await;
                let mut flow = flow_lock.write().await;
                if flow.flow_id != my_flow_id {
                    return;
                }
                match result {
                    Ok(_) => {
                        flow.status = "succeeded".to_owned();
                        flow.error = None;
                    }
                    Err(err) => {
                        flow.status = "failed".to_owned();
                        flow.error = Some(err.to_string());
                    }
                }
            });
            Json(resp).into_response()
        }
        Err(err) => {
            let mut flow = state.login_flow.write().await;
            flow.status = "failed".to_owned();
            flow.error = Some(err.to_string());
            api_error_response(StatusCode::BAD_GATEWAY, err.to_string())
        }
    }
}

async fn api_auth_status(State(state): State<Arc<WebState>>) -> Response {
    let login_flow = state.login_flow.read().await.clone();
    match state.client.auth().status().await {
        Ok(st) => Json(SafeAuthResponse {
            server_url: state.client.server_url().to_string(),
            authenticated: st.authenticated,
            client_id: st.client_id,
            role: st.claims.map(|c| c.role.to_string()),
            has_stored_refresh_token: st.has_stored_refresh_token,
            login_flow,
        })
        .into_response(),
        Err(err) => api_error_response(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    }
}

async fn api_oidc_init(State(state): State<Arc<WebState>>) -> Response {
    match state.client.auth().start_oidc_login().await {
        Ok(init) => Json(init).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_health_system(State(state): State<Arc<WebState>>) -> Response {
    match state.coordinator.poll_system_health_once().await {
        Ok(report) => Json(report).into_response(),
        Err(err) => api_error_response(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    }
}

async fn api_queues(State(state): State<Arc<WebState>>) -> Response {
    match state.client.get_queues().await {
        Ok(queues) => Json(queues).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_queue_images(
    State(state): State<Arc<WebState>>,
    Path(queue): Path<String>,
) -> Response {
    match state.client.get_images(&queue).await {
        Ok(images) => Json(images).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_agents(State(state): State<Arc<WebState>>) -> Response {
    match state.client.get_all_agents().await {
        Ok(agents) => Json(agents).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

#[derive(Deserialize)]
struct SetAgentStateBody {
    state: String,
    comment: String,
}

async fn api_set_agent_state(
    State(state): State<Arc<WebState>>,
    Path(name): Path<String>,
    Json(body): Json<SetAgentStateBody>,
) -> Response {
    match state
        .client
        .set_agent_state(&name, &body.state, &body.comment)
        .await
    {
        Ok(()) => Json(serde_json::json!({"agent": name, "state": body.state})).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

fn is_terminal_job_state(state: Option<&str>) -> bool {
    matches!(
        state.map(str::to_ascii_lowercase).as_deref(),
        Some("complete" | "completed" | "cancelled" | "canceled" | "failed")
    )
}

fn extract_agent_name(res: &testflinger_api::JobResultsResponse) -> Option<String> {
    if let Some(name) = res
        .device_info
        .as_ref()
        .and_then(|d| d.agent_name.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(name.to_owned());
    }

    let outputs = [
        res.setup_output.as_deref(),
        res.provision_output.as_deref(),
        res.test_output.as_deref(),
        res.reserve_output.as_deref(),
        res.cleanup_output.as_deref(),
    ];
    for output in outputs.into_iter().flatten() {
        for line in output.lines().take(25) {
            if let Some((_, rest)) = line.split_once("phase on ") {
                let candidate = rest.trim().trim_end_matches('*').trim();
                if let Some(token) = candidate.split_whitespace().next()
                    && !token.is_empty()
                {
                    return Some(token.to_owned());
                }
            }
        }
    }
    None
}

fn sync_tracked_job_from_results(
    storage: &Storage,
    job_id: &str,
    res: &testflinger_api::JobResultsResponse,
) -> (Option<String>, Option<String>, Option<String>) {
    let state_str = res.job_state.as_ref().map(ToString::to_string);
    let changed_at = res.job_state_changed_at.clone();
    let agent_name = extract_agent_name(res);
    if let Some(st) = state_str.as_deref() {
        let _ = storage.update_job_state(job_id, st, changed_at.as_deref(), agent_name.as_deref());
    }
    let _ = storage.cache_results(job_id, res);
    (state_str, changed_at, agent_name)
}

async fn api_list_jobs(State(state): State<Arc<WebState>>) -> Response {
    let filter = JobFilter {
        server_url: Some(state.client.server_url().to_string()),
        ..Default::default()
    };
    let mut jobs = match state.storage.list_jobs(&filter) {
        Ok(jobs) => jobs,
        Err(err) => return api_error_response(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    };

    // Refresh up to 20 active (non-terminal) jobs concurrently so My Tracked Jobs
    // stays consistent with Results & Files (both current stage and assigned machine).
    let mut join_set = tokio::task::JoinSet::new();
    for (idx, job) in jobs.iter().enumerate() {
        if is_terminal_job_state(job.last_state.as_deref()) {
            continue;
        }
        if join_set.len() >= 20 {
            break;
        }
        let client = state.client.clone();
        let job_id = job.job_id.clone();
        join_set.spawn(async move {
            let res = client.get_job_results(&job_id).await.ok().flatten();
            (idx, job_id, res)
        });
    }

    while let Some(joined) = join_set.join_next().await {
        if let Ok((idx, job_id, Some(res))) = joined {
            let (new_state, changed_at, agent_name) =
                sync_tracked_job_from_results(&state.storage, &job_id, &res);
            if let Some(job) = jobs.get_mut(idx) {
                if let Some(st) = new_state {
                    job.last_state = Some(st);
                }
                if let Some(ts) = changed_at {
                    job.last_state_changed_at = Some(ts);
                }
                if let Some(agent) = agent_name {
                    job.agent_name = Some(agent);
                }
            }
        }
    }

    Json(jobs).into_response()
}

#[derive(Deserialize)]
struct SubmitJobBody {
    /// Optional raw YAML/JSON (retained for programmatic API callers).
    yaml: Option<String>,
    /// Friendly structured parameters used by the guided Web UI form.
    job_queue: Option<String>,
    distro: Option<String>,
    skip_provision: Option<bool>,
    test_cmds: Option<String>,
    label: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    reserve_ssh_keys: Option<Vec<String>>,
    reserve_timeout_minutes: Option<u64>,
    global_timeout_minutes: Option<u64>,
    job_priority: Option<i32>,
}

fn build_structured_job_json(body: &SubmitJobBody) -> Result<serde_json::Value, String> {
    let queue = body
        .job_queue
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Please choose a target device queue.".to_owned())?;

    let mut root = serde_json::Map::new();
    root.insert(
        "job_queue".to_owned(),
        serde_json::Value::String(queue.to_owned()),
    );

    if let Some(label) = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        root.insert(
            "name".to_owned(),
            serde_json::Value::String(label.to_owned()),
        );
    }

    let clean_tags: Vec<serde_json::Value> = body
        .tags
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .map(|t| serde_json::Value::String(t.to_owned()))
        .collect();
    if !clean_tags.is_empty() {
        root.insert("tags".to_owned(), serde_json::Value::Array(clean_tags));
    }

    if body.skip_provision.unwrap_or(false) {
        root.insert(
            "provision_data".to_owned(),
            serde_json::json!({ "skip": true }),
        );
    } else if let Some(distro) = body
        .distro
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        root.insert(
            "provision_data".to_owned(),
            serde_json::json!({ "distro": distro }),
        );
    }

    if let Some(cmds) = body
        .test_cmds
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        root.insert(
            "test_data".to_owned(),
            serde_json::json!({ "test_cmds": cmds }),
        );
    }

    if let Some(keys) = &body.reserve_ssh_keys {
        let valid_keys: Vec<String> = keys
            .iter()
            .map(|k| k.trim().to_owned())
            .filter(|k| !k.is_empty())
            .collect();
        if !valid_keys.is_empty() {
            let mut reserve = serde_json::Map::new();
            reserve.insert(
                "ssh_keys".to_owned(),
                serde_json::Value::Array(
                    valid_keys
                        .into_iter()
                        .map(serde_json::Value::String)
                        .collect(),
                ),
            );
            if let Some(mins) = body.reserve_timeout_minutes.filter(|&m| m > 0) {
                reserve.insert(
                    "timeout".to_owned(),
                    serde_json::Value::Number((mins.saturating_mul(60)).into()),
                );
            }
            root.insert(
                "reserve_data".to_owned(),
                serde_json::Value::Object(reserve),
            );
        }
    }

    if let Some(mins) = body.global_timeout_minutes.filter(|&m| m > 0) {
        root.insert(
            "global_timeout".to_owned(),
            serde_json::Value::Number((mins.saturating_mul(60)).into()),
        );
    }

    if let Some(prio) = body.job_priority {
        root.insert(
            "job_priority".to_owned(),
            serde_json::Value::Number(prio.into()),
        );
    }

    Ok(serde_json::Value::Object(root))
}

async fn api_submit_job(
    State(state): State<Arc<WebState>>,
    Json(body): Json<SubmitJobBody>,
) -> Response {
    let report = if let Some(yaml) = &body.yaml {
        match parse_and_validate_job(yaml, &[]) {
            Ok(r) => r,
            Err(err) => {
                return api_error_response(StatusCode::UNPROCESSABLE_ENTITY, err.to_string());
            }
        }
    } else {
        let json_val = match build_structured_job_json(&body) {
            Ok(v) => v,
            Err(msg) => return api_error_response(StatusCode::UNPROCESSABLE_ENTITY, msg),
        };
        match tfmgr_core::validate_job_value(json_val, &[]) {
            Ok(r) => r,
            Err(err) => {
                return api_error_response(StatusCode::UNPROCESSABLE_ENTITY, err.to_string());
            }
        }
    };

    let job_id = match state.client.submit_job(&report.job_json).await {
        Ok(id) => id,
        Err(err) => return api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    };

    let now = Utc::now().to_rfc3339();
    let _ = state.storage.upsert_job(&TrackedJob {
        job_id: job_id.clone(),
        server_url: state.client.server_url().to_string(),
        job_queue: report.job_queue.clone(),
        label: body.label,
        tags: report.tags,
        created_at: now.clone(),
        last_state: Some("waiting".to_owned()),
        last_state_changed_at: Some(now.clone()),
        agent_name: None,
        artifact_dir: None,
        definition_json: serde_json::to_string(&report.job_json).ok(),
        updated_at: now,
    });

    Json(serde_json::json!({
        "job_id": job_id,
        "job_queue": report.job_queue,
        "warnings": report.warnings,
    }))
    .into_response()
}

async fn api_upload_attachment(
    State(state): State<Arc<WebState>>,
    Path(job_id): Path<String>,
    mut multipart: Multipart,
) -> Response {
    let Ok(Some(field)) = multipart.next_field().await else {
        return api_error_response(StatusCode::BAD_REQUEST, "missing multipart file field");
    };
    let Ok(bytes) = field.bytes().await else {
        return api_error_response(StatusCode::BAD_REQUEST, "failed reading attachment bytes");
    };

    let tmp_path = std::env::temp_dir().join(format!(
        "tfmgr-att-{}-{}.tar.gz",
        job_id,
        rand::random::<u64>()
    ));
    if let Err(err) = tokio::fs::write(&tmp_path, &bytes).await {
        return api_error_response(StatusCode::INTERNAL_SERVER_ERROR, err.to_string());
    }

    let upload_res = state
        .client
        .upload_attachments(&job_id, &tmp_path, Duration::from_secs(300))
        .await;
    let _ = tokio::fs::remove_file(&tmp_path).await;

    match upload_res {
        Ok(()) => Json(serde_json::json!({"uploaded": true, "job_id": job_id})).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_cancel_job(
    State(state): State<Arc<WebState>>,
    Path(job_id): Path<String>,
) -> Response {
    match state.client.cancel_job(&job_id).await {
        Ok(()) => {
            let _ = state
                .storage
                .update_job_state(&job_id, "cancelled", None, None);
            Json(serde_json::json!({"cancelled": true, "job_id": job_id})).into_response()
        }
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_job_results(
    State(state): State<Arc<WebState>>,
    Path(job_id): Path<String>,
) -> Response {
    match state.client.get_job_results(&job_id).await {
        Ok(Some(res)) => {
            let _ = sync_tracked_job_from_results(&state.storage, &job_id, &res);
            Json(res).into_response()
        }
        Ok(None) => match state.storage.get_cached_results(&job_id) {
            Ok(Some(cached)) => Json(cached).into_response(),
            _ => api_error_response(StatusCode::NOT_FOUND, "no results available"),
        },
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_job_artifacts(
    State(state): State<Arc<WebState>>,
    Path(job_id): Path<String>,
) -> Response {
    let rec_res = download_job_artifacts(
        &state.client,
        &state.storage,
        &job_id,
        &state.artifacts_root,
    )
    .await;
    match rec_res {
        Ok(Some(rec)) => {
            let entries =
                list_archive_contents(std::path::Path::new(&rec.archive_path)).unwrap_or_default();
            Json(serde_json::json!({"record": rec, "entries": entries})).into_response()
        }
        Ok(None) => Json(serde_json::json!({"record": null, "entries": []})).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_admin_permissions(State(state): State<Arc<WebState>>) -> Response {
    match state.client.get_all_client_permissions().await {
        Ok(perms) => Json(perms).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

#[derive(Deserialize)]
struct PutSecretBody {
    value: String,
    expire_after: Option<u64>,
    #[serde(default)]
    ephemeral: bool,
}

async fn api_put_secret(
    State(state): State<Arc<WebState>>,
    Path(secret_path): Path<String>,
    Json(body): Json<PutSecretBody>,
) -> Response {
    let Ok(status) = state.client.auth().status().await else {
        return api_error_response(StatusCode::UNAUTHORIZED, "not authenticated");
    };
    let Some(cid) = status.client_id else {
        return api_error_response(StatusCode::UNAUTHORIZED, "missing client_id");
    };

    match state
        .client
        .put_secret(
            &cid,
            &secret_path,
            &SecretWriteRequest {
                value: SecretString::new(body.value),
                expire_after: body.expire_after,
                ephemeral: body.ephemeral,
            },
        )
        .await
    {
        Ok(resp) => Json(serde_json::json!({
            "stored": true,
            "path": secret_path,
            "expires_at": resp.expires_at,
        }))
        .into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_delete_secret(
    State(state): State<Arc<WebState>>,
    Path(secret_path): Path<String>,
) -> Response {
    let Ok(status) = state.client.auth().status().await else {
        return api_error_response(StatusCode::UNAUTHORIZED, "not authenticated");
    };
    let Some(cid) = status.client_id else {
        return api_error_response(StatusCode::UNAUTHORIZED, "missing client_id");
    };
    match state.client.delete_secret(&cid, &secret_path).await {
        Ok(()) => Json(serde_json::json!({"deleted": true, "path": secret_path})).into_response(),
        Err(err) => api_error_response(StatusCode::BAD_GATEWAY, err.to_string()),
    }
}

async fn api_get_llm_settings(State(state): State<Arc<WebState>>) -> Response {
    let mut guard = state.llm_settings.write().await;
    // Sync non-secret preferences from SQLite so changes made in `tfmgr tui` appear immediately.
    if let Ok(db_prefs) = state.storage.get_llm_preferences() {
        if db_prefs.endpoint_url.is_some() {
            guard.endpoint_url = db_prefs.endpoint_url;
        }
        if db_prefs.model.is_some() {
            guard.model = db_prefs.model;
        }
        guard.reasoning_effort = db_prefs.reasoning_effort;
    }
    Json(guard.to_safe_view()).into_response()
}

async fn api_update_llm_settings(
    State(state): State<Arc<WebState>>,
    Json(body): Json<crate::assistant::UpdateLlmSettingsRequest>,
) -> Response {
    let mut guard = state.llm_settings.write().await;
    guard.endpoint_url = body
        .endpoint_url
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    guard.model = body
        .model
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    guard.reasoning_effort = body
        .reasoning_effort
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    if body.clear_api_key {
        guard.api_key = None;
    } else if let Some(key) = body.api_key.filter(|s| !s.trim().is_empty()) {
        guard.api_key = Some(SecretString::new(key.trim()));
    }

    // Persist non-secret preferences to SQLite for synchronization with `tfmgr tui`.
    let _ = state
        .storage
        .set_llm_preferences(&tfmgr_core::LlmPreferences {
            endpoint_url: guard.endpoint_url.clone(),
            model: guard.model.clone(),
            reasoning_effort: guard.reasoning_effort.clone(),
        });

    Json(guard.to_safe_view()).into_response()
}

async fn api_test_llm_settings(
    State(state): State<Arc<WebState>>,
    Json(body): Json<crate::assistant::TestLlmSettingsRequest>,
) -> Response {
    let saved = state.llm_settings.read().await.clone();
    let result = crate::assistant::test_llm_connection(&saved, body).await;
    Json(result).into_response()
}

async fn api_assistant_chat(
    State(state): State<Arc<WebState>>,
    Json(body): Json<crate::assistant::AssistantChatRequest>,
) -> Response {
    let resp = crate::assistant::handle_chat(&state, body).await;
    Json(resp).into_response()
}

async fn api_sse_events(
    State(state): State<Arc<WebState>>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let mut rx = state.coordinator.subscribe();
    let event_stream = stream! {
        // Send initial connected event immediately.
        yield Ok(Event::default().data("{\"type\":\"connected\"}"));
        while let Ok(ev) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&ev) {
                yield Ok(Event::default().data(json));
            }
        }
    };
    Sse::new(event_stream).keep_alive(KeepAlive::default())
}

fn api_error_response(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({"error": message.into()}))).into_response()
}
