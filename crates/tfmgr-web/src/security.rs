//! Local web dashboard security enforcement: loopback guard, random session token,
//! and strict `Host` / `Origin` validation.

use axum::http::{HeaderMap, StatusCode, Uri};
use rand::RngCore;
use std::net::IpAddr;

/// Validate that `host` is a loopback address unless `allow_remote` is explicitly true.
pub fn validate_bind_host(host: &str, allow_remote: bool) -> Result<(), String> {
    let is_loopback = host == "localhost"
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);

    if !is_loopback && !allow_remote {
        return Err(format!(
            "refusing to bind to non-loopback host '{host}' without `--allow-remote`"
        ));
    }
    Ok(())
}

/// Generate a 256-bit cryptographically random hex session token.
#[must_use]
pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Verify `Host` and optional `Origin` headers match `expected_authority` (`host:port`).
pub fn check_host_and_origin(
    headers: &HeaderMap,
    expected_authority: &str,
) -> Result<(), StatusCode> {
    let Some(host_hdr) = headers.get(axum::http::header::HOST) else {
        return Err(StatusCode::FORBIDDEN);
    };
    let host_str = host_hdr.to_str().map_err(|_| StatusCode::FORBIDDEN)?;
    if !authority_matches(host_str, expected_authority) {
        return Err(StatusCode::FORBIDDEN);
    }

    if let Some(origin_hdr) = headers.get(axum::http::header::ORIGIN) {
        let origin_str = origin_hdr.to_str().map_err(|_| StatusCode::FORBIDDEN)?;
        let expected_http = format!("http://{expected_authority}");
        let expected_https = format!("https://{expected_authority}");
        if origin_str != expected_http && origin_str != expected_https {
            return Err(StatusCode::FORBIDDEN);
        }
    }

    Ok(())
}

/// Verify the session token from either `X-Session-Token` header or `?token=` query parameter.
pub fn check_session_token(
    headers: &HeaderMap,
    uri: &Uri,
    expected_token: &str,
) -> Result<(), StatusCode> {
    if let Some(hdr) = headers.get("x-session-token")
        && let Ok(val) = hdr.to_str()
        && constant_time_eq(val.as_bytes(), expected_token.as_bytes())
    {
        return Ok(());
    }

    if let Some(query) = uri.query() {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == "token"
                && constant_time_eq(v.as_bytes(), expected_token.as_bytes())
            {
                return Ok(());
            }
        }
    }

    Err(StatusCode::UNAUTHORIZED)
}

fn authority_matches(actual: &str, expected: &str) -> bool {
    if actual.eq_ignore_ascii_case(expected) {
        return true;
    }
    if let Some(host_only) = expected.strip_suffix(":80")
        && actual.eq_ignore_ascii_case(host_only)
    {
        return true;
    }
    false
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
