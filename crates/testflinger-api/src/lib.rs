//! Async Rust HTTP client for the Testflinger REST API.

pub mod auth;
pub mod auth_store;
pub mod client;
pub mod error;
pub mod jwt;
pub mod secret;

pub use auth::{AuthManager, AuthStatus, OidcDeviceInit};
pub use auth_store::{AuthStore, StoredCredentials, safe_hostname};
pub use client::{ClientConfig, TestflingerClient};
pub use error::{ApiError, ApiResult};
pub use jwt::{JwtClaims, ServerRole, decode_jwt_unverified};
pub use secret::SecretString;

/// Default Testflinger server URL.
pub const DEFAULT_SERVER_URL: &str = "https://testflinger.canonical.com";
