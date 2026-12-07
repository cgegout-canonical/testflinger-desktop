//! XDG paths and server URL resolution.

use crate::error::CoreResult;
use crate::storage::Storage;
use std::path::PathBuf;
use testflinger_api::DEFAULT_SERVER_URL;

/// Default XDG data directory for `tfmgr` (`~/.local/share/tfmgr`).
#[must_use]
pub fn default_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from(".local/share"))
        .join("tfmgr")
}

/// Default SQLite database path (`~/.local/share/tfmgr/tfmgr.db`).
#[must_use]
pub fn default_db_path() -> PathBuf {
    default_data_dir().join("tfmgr.db")
}

/// Default artifacts root directory (`~/.local/share/tfmgr/artifacts`).
#[must_use]
pub fn default_artifacts_dir() -> PathBuf {
    default_data_dir().join("artifacts")
}

/// Resolve the active Testflinger server URL in strict priority order:
/// 1. Explicit CLI flag (`explicit`)
/// 2. `TESTFLINGER_SERVER` environment variable (`env_override`)
/// 3. Active server profile in SQLite
/// 4. Built-in default (`https://testflinger.canonical.com`)
pub fn resolve_server_url(
    explicit: Option<&str>,
    env_override: Option<&str>,
    storage: &Storage,
) -> CoreResult<String> {
    if let Some(url) = explicit.filter(|s| !s.trim().is_empty()) {
        return Ok(url.trim().to_owned());
    }
    if let Some(url) = env_override.filter(|s| !s.trim().is_empty()) {
        return Ok(url.trim().to_owned());
    }
    if let Some(profile) = storage.get_active_server_profile()? {
        return Ok(profile.url);
    }
    Ok(DEFAULT_SERVER_URL.to_owned())
}
