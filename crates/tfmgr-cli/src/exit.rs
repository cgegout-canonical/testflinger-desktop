//! CLI exit code mapping matching Part 1 §3.1.

use testflinger_api::ApiError;
use tfmgr_core::CoreError;

/// Exit code: success (or `job monitor` passed).
pub const EXIT_OK: i32 = 0;
/// Exit code: general error.
pub const EXIT_GENERAL: i32 = 1;
/// Exit code: usage error (matches clap).
pub const EXIT_USAGE: i32 = 2;
/// Exit code: authentication or permission error.
pub const EXIT_AUTH: i32 = 3;
/// Exit code: network or server error.
pub const EXIT_NETWORK: i32 = 4;
/// Exit code: `job monitor` observed job failure.
pub const EXIT_JOB_FAILED: i32 = 10;
/// Exit code: `job monitor` observed job cancellation.
pub const EXIT_JOB_CANCELLED: i32 = 11;

/// Map an [`anyhow::Error`] to the documented CLI exit code.
#[must_use]
pub fn exit_code_for_error(err: &anyhow::Error) -> i32 {
    if let Some(api_err) = err.downcast_ref::<ApiError>() {
        return exit_code_for_api_error(api_err);
    }
    if let Some(core_err) = err.downcast_ref::<CoreError>() {
        return match core_err {
            CoreError::Api(api_err) => exit_code_for_api_error(api_err),
            _ => EXIT_GENERAL,
        };
    }
    EXIT_GENERAL
}

fn exit_code_for_api_error(err: &ApiError) -> i32 {
    match err {
        ApiError::Unauthorized(_)
        | ApiError::Forbidden(_)
        | ApiError::AuthRequired
        | ApiError::InvalidRefreshToken
        | ApiError::OidcDenied
        | ApiError::OidcExpired
        | ApiError::OidcInvalidRequest(_) => EXIT_AUTH,
        ApiError::Network(_)
        | ApiError::Timeout(_)
        | ApiError::VpnBlocked
        | ApiError::OidcProviderError(_) => EXIT_NETWORK,
        ApiError::Http { status, .. } if *status >= 500 => EXIT_NETWORK,
        _ => EXIT_GENERAL,
    }
}
