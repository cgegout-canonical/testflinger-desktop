//! Async Testflinger HTTP client with single-flight 401 refresh and retry support.

use crate::auth::{AuthManager, map_reqwest_err};
use crate::auth_store::AuthStore;
use crate::error::{ApiError, ApiResult};
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use url::Url;

/// Configuration for [`TestflingerClient`].
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// Base URL of the Testflinger server.
    pub server_url: Url,
    /// Connect timeout.
    pub connect_timeout: Duration,
    /// Per-request timeout.
    pub request_timeout: Duration,
    /// Maximum retries for idempotent requests on transient errors.
    pub max_retries: u32,
    /// Base backoff delay for retries.
    pub backoff_base: Duration,
    /// Maximum backoff delay for retries.
    pub backoff_max: Duration,
}

impl ClientConfig {
    /// Build a [`ClientConfig`] with sensible defaults for the given server URL.
    pub fn new(server_url: &str) -> ApiResult<Self> {
        let parsed = Url::parse(server_url)?;
        Ok(Self {
            server_url: parsed,
            connect_timeout: Duration::from_secs(10),
            request_timeout: Duration::from_secs(15),
            max_retries: 5,
            backoff_base: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
        })
    }
}

/// Async Testflinger REST API client.
#[derive(Debug, Clone)]
pub struct TestflingerClient {
    config: ClientConfig,
    http: reqwest::Client,
    auth: Arc<AuthManager>,
}

impl TestflingerClient {
    /// Create a new client using the default XDG `auth.conf` path.
    pub fn new(config: ClientConfig) -> ApiResult<Self> {
        let store = AuthStore::for_server(&config.server_url);
        Self::with_auth_store(config, store)
    }

    /// Create a new client with an explicit config directory (useful for tests).
    pub fn with_config_dir(config: ClientConfig, config_dir: &Path) -> ApiResult<Self> {
        let store = AuthStore::with_config_dir(config_dir, &config.server_url);
        Self::with_auth_store(config, store)
    }

    /// Create a new client with an explicit [`AuthStore`].
    pub fn with_auth_store(config: ClientConfig, store: AuthStore) -> ApiResult<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .build()
            .map_err(map_reqwest_err)?;

        let auth = Arc::new(AuthManager::new(
            config.server_url.clone(),
            http.clone(),
            store,
        ));

        Ok(Self { config, http, auth })
    }

    /// Access the client's [`AuthManager`].
    #[must_use]
    pub fn auth(&self) -> &AuthManager {
        &self.auth
    }

    /// Return the configured server URL.
    #[must_use]
    pub fn server_url(&self) -> &Url {
        &self.config.server_url
    }

    /// Return the underlying [`ClientConfig`].
    #[must_use]
    pub fn config(&self) -> &ClientConfig {
        &self.config
    }

    pub(crate) fn http_client(&self) -> &reqwest::Client {
        &self.http
    }

    /// Check server reachability and return its version string (`GET /v1/`).
    pub async fn get_version(&self) -> ApiResult<String> {
        let resp = self.send_public(Method::GET, "/v1/").await?;
        let text = resp.text().await.map_err(map_reqwest_err)?;
        Ok(text.trim().to_owned())
    }

    /// Send an unauthenticated request with idempotent retry handling.
    pub(crate) async fn send_public(&self, method: Method, path: &str) -> ApiResult<Response> {
        let url = self.config.server_url.join(path)?;
        let retryable = is_idempotent(&method);
        self.execute_with_retry(retryable, || {
            Ok(self.http.request(method.clone(), url.clone()))
        })
        .await
    }

    /// Send an authenticated request with single-flight `401` refresh & replay
    /// and idempotent retry handling.
    pub async fn send_authenticated<F>(&self, method: Method, build: F) -> ApiResult<Response>
    where
        F: Fn(&reqwest::Client, &Url) -> ApiResult<RequestBuilder>,
    {
        let retryable = is_idempotent(&method);
        let (token, epoch) = self.auth.get_access_token().await?;

        let resp = self
            .execute_with_retry(retryable, || {
                let mut req = build(&self.http, &self.config.server_url)?;
                if let Some(tok) = &token {
                    req = req.bearer_auth(tok.expose());
                }
                Ok(req)
            })
            .await?;

        if resp.status() == StatusCode::UNAUTHORIZED {
            // Drain body so connection can be reused.
            let _ = resp.bytes().await;
            let (fresh_token, _new_epoch) = self.auth.refresh_if_stale(epoch).await?;
            let replay_req =
                build(&self.http, &self.config.server_url)?.bearer_auth(fresh_token.expose());
            let replay_resp = replay_req.send().await.map_err(map_reqwest_err)?;
            return check_response(replay_resp).await;
        }

        check_response(resp).await
    }

    async fn execute_with_retry<F>(&self, retryable: bool, make_req: F) -> ApiResult<Response>
    where
        F: Fn() -> ApiResult<RequestBuilder>,
    {
        let mut attempt: u32 = 0;
        loop {
            let req = make_req()?;
            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if retryable && is_retryable_status(status) && attempt < self.config.max_retries
                    {
                        let _ = resp.bytes().await;
                        attempt += 1;
                        tokio::time::sleep(self.backoff_delay(attempt)).await;
                        continue;
                    }
                    return Ok(resp);
                }
                Err(err) => {
                    if retryable && is_retryable_error(&err) && attempt < self.config.max_retries {
                        attempt += 1;
                        tokio::time::sleep(self.backoff_delay(attempt)).await;
                        continue;
                    }
                    return Err(map_reqwest_err(err));
                }
            }
        }
    }

    fn backoff_delay(&self, attempt: u32) -> Duration {
        let mult = 1u64
            .checked_shl(attempt.saturating_sub(1))
            .unwrap_or(u64::MAX);
        let base_ms = u64::try_from(self.config.backoff_base.as_millis()).unwrap_or(1000);
        let max_ms = u64::try_from(self.config.backoff_max.as_millis()).unwrap_or(60_000);
        let raw_ms = base_ms.saturating_mul(mult).min(max_ms);
        // Add up to 25% jitter.
        let jitter_range = (raw_ms / 4).max(1);
        let jitter = rand::random::<u64>() % jitter_range;
        Duration::from_millis(raw_ms.saturating_add(jitter).min(max_ms))
    }
}

fn is_idempotent(method: &Method) -> bool {
    matches!(
        *method,
        Method::GET | Method::PUT | Method::DELETE | Method::HEAD
    )
}

fn is_retryable_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
    )
}

fn is_retryable_error(err: &reqwest::Error) -> bool {
    err.is_connect() || err.is_timeout()
}

pub(crate) async fn check_response(resp: Response) -> ApiResult<Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }

    let text = resp.text().await.unwrap_or_default();
    let parsed: Option<serde_json::Value> = serde_json::from_str(&text).ok();

    if status == StatusCode::FORBIDDEN && parsed.is_none() {
        return Err(ApiError::VpnBlocked);
    }

    let message = parsed
        .as_ref()
        .and_then(|v| v.get("message").and_then(serde_json::Value::as_str))
        .unwrap_or(&text)
        .to_owned();

    let error_code = parsed
        .as_ref()
        .and_then(|v| v.get("error").and_then(serde_json::Value::as_str))
        .map(ToOwned::to_owned);

    let mut validation_details = Vec::new();
    if status == StatusCode::UNPROCESSABLE_ENTITY
        && let Some(json_errs) = parsed
            .as_ref()
            .and_then(|v| v.get("detail"))
            .and_then(|d| d.get("json"))
            .and_then(serde_json::Value::as_object)
    {
        for (field, val) in json_errs {
            validation_details.push((field.clone(), val.to_string()));
        }
    }

    match status {
        StatusCode::UNAUTHORIZED => Err(ApiError::Unauthorized(message)),
        StatusCode::FORBIDDEN => Err(ApiError::Forbidden(message)),
        StatusCode::NOT_FOUND => Err(ApiError::NotFound(message)),
        _ => Err(ApiError::Http {
            status: status.as_u16(),
            message,
            error_code,
            validation_details,
        }),
    }
}
