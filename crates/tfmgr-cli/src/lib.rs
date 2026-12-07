//! Library entrypoints for `tfmgr-cli` to enable end-to-end testing.

pub mod cli;
pub mod commands;
pub mod exit;
pub mod mcp;

pub use cli::Cli;
pub use commands::dispatch;
pub use exit::{
    EXIT_AUTH, EXIT_GENERAL, EXIT_JOB_CANCELLED, EXIT_JOB_FAILED, EXIT_NETWORK, EXIT_OK,
    EXIT_USAGE, exit_code_for_error,
};
