//! Local web dashboard for `tfmgr`.

pub mod assets;
pub mod assistant;
pub mod security;
pub mod server;

pub use security::{
    check_host_and_origin, check_session_token, generate_session_token, validate_bind_host,
};
pub use server::{
    WebConfig, WebLoginFlowState, WebRuntimeRecord, WebState, bind_with_fallback, build_router,
    default_runtime_state_path, read_web_runtime_record, run_web_server,
};
