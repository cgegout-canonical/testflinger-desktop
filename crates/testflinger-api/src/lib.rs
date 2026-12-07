//! Async Rust HTTP client for the Testflinger REST API.

pub mod auth;
pub mod auth_store;
pub mod client;
pub mod endpoints;
pub mod error;
pub mod jwt;
pub mod secret;
pub mod types;

pub use auth::{AuthManager, AuthStatus, OidcDeviceInit};
pub use auth_store::{AuthStore, StoredCredentials, safe_hostname};
pub use client::{ClientConfig, TestflingerClient};
pub use error::{ApiError, ApiResult};
pub use jwt::{JwtClaims, ServerRole, decode_jwt_unverified};
pub use secret::SecretString;
pub use types::{
    AgentData, AgentJobSummary, AgentLink, ArtifactStream, ClientPermissions,
    ClientPermissionsUpdate, DeviceInfo, JobEvent, JobEventsResponse, JobIdResponse,
    JobResultsResponse, JobSearchQuery, JobSearchResult, JobState, JobStatusResponse,
    LogGetResponse, LogPhaseData, LogQuery, LogType, ProvisionStreak, QueueJobSummary,
    RestrictedQueue, SecretWriteRequest, SecretWriteResponse, TestPhase,
};

/// Default Testflinger server URL.
pub const DEFAULT_SERVER_URL: &str = "https://testflinger.canonical.com";
