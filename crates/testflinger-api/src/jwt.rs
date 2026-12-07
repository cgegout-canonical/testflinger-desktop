//! Non-verifying JWT claim decoder for local display and UI role hints.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Server roles recognized by Testflinger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerRole {
    /// Full administrative privileges.
    Admin,
    /// Queue/agent/client management privileges.
    Manager,
    /// Standard job submission and secrets privileges.
    Contributor,
    /// Orchestration role.
    Orchestrator,
    /// Agent role (out of scope for local client actions).
    Agent,
    /// Any unrecognized role returned by a newer server.
    Unknown(String),
}

impl ServerRole {
    /// Parse a role string without failing on unknown roles.
    #[must_use]
    pub fn from_str_lossy(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "admin" => Self::Admin,
            "manager" => Self::Manager,
            "contributor" => Self::Contributor,
            "orchestrator" => Self::Orchestrator,
            "agent" => Self::Agent,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// Returns `true` if the role can perform manager-level admin operations.
    #[must_use]
    pub fn can_manage(&self) -> bool {
        matches!(self, Self::Admin | Self::Manager)
    }

    /// Returns `true` if the role is `admin`.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        matches!(self, Self::Admin)
    }
}

impl fmt::Display for ServerRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Admin => f.write_str("admin"),
            Self::Manager => f.write_str("manager"),
            Self::Contributor => f.write_str("contributor"),
            Self::Orchestrator => f.write_str("orchestrator"),
            Self::Agent => f.write_str("agent"),
            Self::Unknown(raw) => f.write_str(raw),
        }
    }
}

/// Decoded JWT claims used strictly for local display (server remains authoritative).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwtClaims {
    /// Client identifier (`permissions.client_id` or `sub`).
    pub client_id: Option<String>,
    /// Role from `permissions.role` (defaults to `contributor` for legacy tokens).
    pub role: ServerRole,
    /// Expiration UNIX timestamp in seconds, if present.
    pub exp: Option<i64>,
}

/// Decode a JWT payload without verifying its signature.
///
/// This is strictly for local UI display and role hints; the server enforces
/// signature verification and authorization on every request.
#[must_use]
pub fn decode_jwt_unverified(token: &str) -> Option<JwtClaims> {
    let mut parts = token.split('.');
    let _header = parts.next()?;
    let payload_b64 = parts.next()?;
    let _sig = parts.next()?;

    let payload_bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&payload_bytes).ok()?;

    let permissions = value.get("permissions");
    let client_id = permissions
        .and_then(|p| p.get("client_id"))
        .and_then(serde_json::Value::as_str)
        .or_else(|| value.get("sub").and_then(serde_json::Value::as_str))
        .map(ToOwned::to_owned);

    let role = permissions
        .and_then(|p| p.get("role"))
        .and_then(serde_json::Value::as_str)
        .map(ServerRole::from_str_lossy)
        .unwrap_or(ServerRole::Contributor);

    let exp = value.get("exp").and_then(serde_json::Value::as_i64);

    Some(JwtClaims {
        client_id,
        role,
        exp,
    })
}
