//! Local web dashboard for `tfmgr`.

pub mod assets;
pub mod assistant;
pub mod security;
pub mod server;

pub use security::{
    check_host_and_origin, check_session_token, generate_session_token, validate_bind_host,
};
pub use server::{WebConfig, WebState, build_router, run_web_server};
