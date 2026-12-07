//! Error types for the Testflinger REST API client.

use thiserror::Error;

/// Result alias using [`ApiError`].
pub type ApiResult<T> = Result<T, ApiError>;

/// Errors returned by [`crate::TestflingerClient`] and [`crate::AuthManager`].
#[derive(Debug, Error)]
pub enum ApiError {
    /// Failed to parse or join a server URL.
    #[error("invalid server URL: {0}")]
    InvalidUrl(#[from] url::ParseError),

    /// HTTP error returned by the Testflinger server.
    #[error("HTTP {status}: {message}")]
    Http {
        /// HTTP status code.
        status: u16,
        /// Human-readable error message from the server.
        message: String,
        /// Optional OAuth2/API error code.
        error_code: Option<String>,
        /// Optional per-field schema validation errors (from HTTP 422).
        validation_details: Vec<(String, String)>,
    },

    /// Non-JSON 403 Forbidden, typically indicating a VPN or network gate.
    #[error(
        "access blocked by network or VPN (HTTP 403 without JSON body); verify VPN connectivity"
    )]
    VpnBlocked,

    /// Authentication failed (HTTP 401).
    #[error("authentication failed: {0}")]
    Unauthorized(String),

    /// Caller lacks permission for the requested action (HTTP 403).
    #[error("permission denied: {0}")]
    Forbidden(String),

    /// Requested resource was not found (HTTP 404).
    #[error("resource not found: {0}")]
    NotFound(String),

    /// Server does not have OIDC enabled (HTTP 404 on `/oidc/auth-init`).
    #[error("OIDC authentication is not enabled on this server; use client credentials instead")]
    OidcUnavailable,

    /// Identity provider failed during OIDC flow (HTTP 502).
    #[error("OIDC identity provider error: {0}")]
    OidcProviderError(String),

    /// User denied OIDC authorization.
    #[error("OIDC authentication denied by user")]
    OidcDenied,

    /// OIDC device code expired before login completed.
    #[error("OIDC authentication timed out before completion")]
    OidcExpired,

    /// Server rejected the OIDC `request_id`.
    #[error("OIDC login request is no longer valid: {0}")]
    OidcInvalidRequest(String),

    /// Stored refresh token is invalid or expired.
    #[error("refresh token is invalid or expired; please log in again")]
    InvalidRefreshToken,

    /// Authentication is required before calling this endpoint.
    #[error("authentication required; run `tfmgr auth login` first")]
    AuthRequired,

    /// Request timed out.
    #[error("request timed out: {0}")]
    Timeout(String),

    /// Network/transport failure.
    #[error("network error: {0}")]
    Network(String),

    /// Local filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON serialization or deserialization failure.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}
