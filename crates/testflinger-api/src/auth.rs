//! Authentication manager supporting OIDC device flow, client credentials, and refresh tokens.

use crate::auth_store::{AuthStore, StoredCredentials};
use crate::error::{ApiError, ApiResult};
use crate::jwt::{JwtClaims, decode_jwt_unverified};
use crate::secret::SecretString;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};
use url::Url;

/// Information returned by `POST /oidc/auth-init` for the user to complete login.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcDeviceInit {
    /// URI where the user enters the device code.
    pub verification_uri: String,
    /// Optional verification URI with code pre-filled.
    pub verification_uri_complete: Option<String>,
    /// Short code displayed to the user.
    pub user_code: String,
    /// Server-generated request identifier used for polling.
    pub request_id: String,
    /// Polling interval in seconds (default 5).
    #[serde(default = "default_poll_interval")]
    pub interval: u64,
    /// Code lifetime in seconds (default 300).
    #[serde(default = "default_expires_in")]
    pub expires_in: u64,
}

fn default_poll_interval() -> u64 {
    5
}

fn default_expires_in() -> u64 {
    300
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OidcErrorResponse {
    error: Option<String>,
    message: Option<String>,
}

/// Snapshot of the current authentication status.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStatus {
    /// Whether the user has an active session or stored refresh token.
    pub authenticated: bool,
    /// Client ID from active JWT or `auth.conf`.
    pub client_id: Option<String>,
    /// Decoded JWT claims when an access token is loaded in memory.
    pub claims: Option<JwtClaims>,
    /// Whether a refresh token is persisted in `auth.conf`.
    pub has_stored_refresh_token: bool,
    /// Path to the `auth.conf` file.
    pub auth_file: String,
}

#[derive(Debug, Default)]
struct TokenState {
    access_token: Option<SecretString>,
    epoch: u64,
}

/// Coordinates authentication, single-flight token refresh, and `auth.conf` persistence.
#[derive(Debug)]
pub struct AuthManager {
    server_url: Url,
    http: reqwest::Client,
    store: AuthStore,
    state: RwLock<TokenState>,
    refresh_lock: Mutex<()>,
    watch_step: Duration,
}

impl AuthManager {
    /// Create a new [`AuthManager`].
    #[must_use]
    pub fn new(server_url: Url, http: reqwest::Client, store: AuthStore) -> Self {
        Self {
            server_url,
            http,
            store,
            state: RwLock::new(TokenState::default()),
            refresh_lock: Mutex::new(()),
            watch_step: Duration::from_millis(100),
        }
    }

    /// Override the `auth.conf` watch interval during OIDC polling (useful for fast tests).
    #[must_use]
    pub fn with_watch_step(mut self, step: Duration) -> Self {
        self.watch_step = step;
        self
    }

    /// Return the underlying [`AuthStore`].
    #[must_use]
    pub fn store(&self) -> &AuthStore {
        &self.store
    }

    /// Return the current in-memory access token and its epoch, refreshing from
    /// `auth.conf` if no access token is loaded yet.
    pub async fn get_access_token(&self) -> ApiResult<(Option<SecretString>, u64)> {
        {
            let guard = self.state.read().await;
            if let Some(token) = &guard.access_token {
                return Ok((Some(token.clone()), guard.epoch));
            }
        }

        // Try refreshing from disk if a refresh token exists.
        if self.store.read()?.is_some() {
            let (token, epoch) = self.refresh_if_stale(0).await?;
            return Ok((Some(token), epoch));
        }

        Ok((None, 0))
    }

    /// Single-flight token refresh.
    ///
    /// Concurrent callers that observed the same `seen_epoch` share a single
    /// `POST /v1/oauth2/refresh` call. Always re-reads `auth.conf` before refreshing
    /// so tokens rotated by another process are honored.
    pub async fn refresh_if_stale(&self, seen_epoch: u64) -> ApiResult<(SecretString, u64)> {
        let _guard = self.refresh_lock.lock().await;

        {
            let state = self.state.read().await;
            if state.epoch > seen_epoch
                && let Some(token) = &state.access_token
            {
                return Ok((token.clone(), state.epoch));
            }
        }

        let creds = self.store.read()?.ok_or(ApiError::AuthRequired)?;
        let token = self.exchange_refresh_token(&creds.refresh_token).await?;

        let mut state = self.state.write().await;
        state.epoch = state.epoch.saturating_add(1);
        state.access_token = Some(token.clone());
        Ok((token, state.epoch))
    }

    /// Authenticate with client credentials (`POST /v1/oauth2/token`).
    pub async fn login_with_credentials(
        &self,
        client_id: &str,
        secret_key: &SecretString,
    ) -> ApiResult<JwtClaims> {
        let url = self.server_url.join("/v1/oauth2/token")?;
        let raw_pair = format!("{client_id}:{}", secret_key.expose());
        let encoded = STANDARD.encode(raw_pair.as_bytes());

        let resp = self
            .http
            .post(url)
            .header(reqwest::header::AUTHORIZATION, format!("Basic {encoded}"))
            .json(&serde_json::json!({}))
            .send()
            .await
            .map_err(map_reqwest_err)?;

        let status = resp.status();
        if !status.is_success() {
            return Err(map_auth_http_error(resp).await);
        }

        let body: TokenResponse = resp.json().await.map_err(map_reqwest_err)?;
        let access_token = SecretString::new(body.access_token);

        if let Some(rt) = body.refresh_token {
            self.store.write(&StoredCredentials {
                client_id: client_id.to_owned(),
                refresh_token: SecretString::new(rt),
            })?;
        }

        let claims = decode_jwt_unverified(access_token.expose()).unwrap_or(JwtClaims {
            client_id: Some(client_id.to_owned()),
            role: crate::jwt::ServerRole::Contributor,
            exp: None,
        });

        let mut state = self.state.write().await;
        state.epoch = state.epoch.saturating_add(1);
        state.access_token = Some(access_token);

        Ok(claims)
    }

    /// Initiate OIDC device authorization (`POST /oidc/auth-init`).
    ///
    /// Never retries on HTTP 502 (identity provider failure).
    pub async fn start_oidc_login(&self) -> ApiResult<OidcDeviceInit> {
        let url = self.server_url.join("/oidc/auth-init")?;
        let resp = self.http.post(url).send().await.map_err(map_reqwest_err)?;

        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(ApiError::OidcUnavailable);
        }
        if status == reqwest::StatusCode::BAD_GATEWAY {
            let msg = extract_error_message(resp).await;
            return Err(ApiError::OidcProviderError(msg));
        }
        if !status.is_success() {
            return Err(map_auth_http_error(resp).await);
        }

        let init: OidcDeviceInit = resp.json().await.map_err(map_reqwest_err)?;
        Ok(init)
    }

    /// Poll `POST /oidc/auth-poll/{request_id}` until authentication completes,
    /// another process writes a new refresh token to `auth.conf`, or the code expires.
    pub async fn poll_oidc_login(&self, init: &OidcDeviceInit) -> ApiResult<JwtClaims> {
        let poll_url = self
            .server_url
            .join(&format!("/oidc/auth-poll/{}", init.request_id))?;

        let baseline_token = self
            .store
            .read()?
            .map(|c| c.refresh_token.expose().to_owned());

        let deadline = Instant::now() + Duration::from_secs(init.expires_in);
        let mut interval = Duration::from_secs(init.interval.max(1));
        let mut consecutive_transient_errors: u32 = 0;
        const MAX_TRANSIENT_ERRORS: u32 = 12;

        while Instant::now() < deadline {
            if let Some(adopted) = self
                .watch_for_external_token(baseline_token.as_deref(), interval, deadline)
                .await?
            {
                return Ok(adopted);
            }

            if Instant::now() >= deadline {
                break;
            }

            let resp = match self.http.post(poll_url.clone()).send().await {
                Ok(r) => r,
                Err(err) => {
                    consecutive_transient_errors += 1;
                    if consecutive_transient_errors >= MAX_TRANSIENT_ERRORS {
                        return Err(map_reqwest_err(err));
                    }
                    continue;
                }
            };

            let status = resp.status();
            if status.is_success() {
                let body: TokenResponse = resp.json().await.map_err(map_reqwest_err)?;
                let access_token = SecretString::new(body.access_token);
                let claims = decode_jwt_unverified(access_token.expose()).unwrap_or(JwtClaims {
                    client_id: None,
                    role: crate::jwt::ServerRole::Contributor,
                    exp: None,
                });

                if let Some(rt) = body.refresh_token {
                    let cid = claims
                        .client_id
                        .clone()
                        .unwrap_or_else(|| "authenticated".to_owned());
                    self.store.write(&StoredCredentials {
                        client_id: cid,
                        refresh_token: SecretString::new(rt),
                    })?;
                }

                let mut state = self.state.write().await;
                state.epoch = state.epoch.saturating_add(1);
                state.access_token = Some(access_token);
                return Ok(claims);
            }

            if status == reqwest::StatusCode::BAD_REQUEST {
                consecutive_transient_errors = 0;
                let retry_after = resp
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(5);

                let err_body: OidcErrorResponse = resp.json().await.unwrap_or(OidcErrorResponse {
                    error: None,
                    message: None,
                });

                match err_body.error.as_deref() {
                    Some("authorization_pending") => continue,
                    Some("slow_down") => {
                        interval = (interval + Duration::from_secs(retry_after))
                            .min(Duration::from_secs(15));
                        continue;
                    }
                    Some("access_denied") => return Err(ApiError::OidcDenied),
                    Some("expired_token") => return Err(ApiError::OidcExpired),
                    None => {
                        let reason = err_body
                            .message
                            .unwrap_or_else(|| "invalid or expired request_id".to_owned());
                        return Err(ApiError::OidcInvalidRequest(reason));
                    }
                    Some(other) => {
                        return Err(ApiError::OidcProviderError(format!(
                            "unexpected OIDC error: {other}"
                        )));
                    }
                }
            }

            // Retry transient gateway / rate-limit / server blips while waiting for user approval.
            if matches!(
                status,
                reqwest::StatusCode::TOO_MANY_REQUESTS
                    | reqwest::StatusCode::INTERNAL_SERVER_ERROR
                    | reqwest::StatusCode::BAD_GATEWAY
                    | reqwest::StatusCode::SERVICE_UNAVAILABLE
                    | reqwest::StatusCode::GATEWAY_TIMEOUT
            ) {
                consecutive_transient_errors += 1;
                if consecutive_transient_errors < MAX_TRANSIENT_ERRORS {
                    continue;
                }
            }

            if status == reqwest::StatusCode::BAD_GATEWAY {
                let msg = extract_error_message(resp).await;
                return Err(ApiError::OidcProviderError(msg));
            }

            return Err(map_auth_http_error(resp).await);
        }

        Err(ApiError::OidcExpired)
    }

    async fn watch_for_external_token(
        &self,
        baseline: Option<&str>,
        interval: Duration,
        deadline: Instant,
    ) -> ApiResult<Option<JwtClaims>> {
        let end = (Instant::now() + interval).min(deadline);
        while Instant::now() < end {
            if let Some(creds) = self.store.read()?
                && Some(creds.refresh_token.expose()) != baseline
            {
                let token = self.exchange_refresh_token(&creds.refresh_token).await?;
                let claims = decode_jwt_unverified(token.expose()).unwrap_or(JwtClaims {
                    client_id: Some(creds.client_id),
                    role: crate::jwt::ServerRole::Contributor,
                    exp: None,
                });
                let mut state = self.state.write().await;
                state.epoch = state.epoch.saturating_add(1);
                state.access_token = Some(token);
                return Ok(Some(claims));
            }
            let remaining = end.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            tokio::time::sleep(self.watch_step.min(remaining)).await;
        }
        Ok(None)
    }

    async fn exchange_refresh_token(
        &self,
        refresh_token: &SecretString,
    ) -> ApiResult<SecretString> {
        let url = self.server_url.join("/v1/oauth2/refresh")?;
        let resp = self
            .http
            .post(url)
            .json(&serde_json::json!({ "refresh_token": refresh_token.expose() }))
            .send()
            .await
            .map_err(map_reqwest_err)?;

        let status = resp.status();
        if status == reqwest::StatusCode::BAD_REQUEST {
            self.store.clear()?;
            return Err(ApiError::InvalidRefreshToken);
        }
        if !status.is_success() {
            return Err(map_auth_http_error(resp).await);
        }

        let body: TokenResponse = resp.json().await.map_err(map_reqwest_err)?;
        Ok(SecretString::new(body.access_token))
    }

    /// Clear in-memory access token and remove local `auth.conf`.
    pub async fn logout(&self) -> ApiResult<()> {
        let mut state = self.state.write().await;
        state.access_token = None;
        state.epoch = state.epoch.saturating_add(1);
        drop(state);
        self.store.clear()
    }

    /// Return current authentication status without triggering interactive login.
    pub async fn status(&self) -> ApiResult<AuthStatus> {
        let stored = self.store.read()?;
        let guard = self.state.read().await;
        let claims = guard
            .access_token
            .as_ref()
            .and_then(|t| decode_jwt_unverified(t.expose()));

        let client_id = claims
            .as_ref()
            .and_then(|c| c.client_id.clone())
            .or_else(|| stored.as_ref().map(|s| s.client_id.clone()));

        let authenticated = guard.access_token.is_some() || stored.is_some();

        Ok(AuthStatus {
            authenticated,
            client_id,
            claims,
            has_stored_refresh_token: stored.is_some(),
            auth_file: self.store.path().display().to_string(),
        })
    }

    /// Set an in-memory access token directly (useful for testing).
    pub async fn set_access_token_for_session(&self, token: SecretString) {
        let mut state = self.state.write().await;
        state.epoch = state.epoch.saturating_add(1);
        state.access_token = Some(token);
    }
}

pub(crate) fn map_reqwest_err(err: reqwest::Error) -> ApiError {
    if err.is_timeout() {
        ApiError::Timeout(err.to_string())
    } else {
        ApiError::Network(err.to_string())
    }
}

async fn extract_error_message(resp: reqwest::Response) -> String {
    let text = resp.text().await.unwrap_or_default();
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| {
            v.get("message")
                .and_then(serde_json::Value::as_str)
                .map(ToOwned::to_owned)
        })
        .unwrap_or(text)
}

async fn map_auth_http_error(resp: reqwest::Response) -> ApiError {
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let parsed: Option<serde_json::Value> = serde_json::from_str(&text).ok();

    if status == reqwest::StatusCode::FORBIDDEN && parsed.is_none() {
        return ApiError::VpnBlocked;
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

    match status {
        reqwest::StatusCode::UNAUTHORIZED => ApiError::Unauthorized(message),
        reqwest::StatusCode::FORBIDDEN => ApiError::Forbidden(message),
        reqwest::StatusCode::NOT_FOUND => ApiError::NotFound(message),
        _ => ApiError::Http {
            status: status.as_u16(),
            message,
            error_code,
            validation_details: Vec::new(),
        },
    }
}
