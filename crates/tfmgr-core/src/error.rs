//! Error types for `tfmgr-core`.

use thiserror::Error;

/// Result alias using [`CoreError`].
pub type CoreResult<T> = Result<T, CoreError>;

/// Errors produced by `tfmgr-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Underlying API client error.
    #[error(transparent)]
    Api(#[from] testflinger_api::ApiError),

    /// SQLite database error.
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    /// Filesystem I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON serialization/deserialization error.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// YAML serialization/deserialization error.
    #[error("YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),

    /// Job definition validation failure.
    #[error("job validation failed: {0}")]
    Validation(String),

    /// Artifact integrity or safe extraction violation.
    #[error("artifact error: {0}")]
    Artifact(String),

    /// Requested record was not found in local storage.
    #[error("not found: {0}")]
    NotFound(String),
}
