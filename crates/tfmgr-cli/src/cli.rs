//! `clap` command definitions for `tfmgr`.

use clap::{ArgAction, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

/// Local Testflinger Manager (`tfmgr`).
#[derive(Debug, Parser)]
#[command(name = "tfmgr", version, about = "Local Testflinger control plane")]
pub struct Cli {
    /// Override the Testflinger server URL.
    #[arg(long, global = true)]
    pub server: Option<String>,

    /// Emit machine-readable JSON to stdout.
    #[arg(long, global = true)]
    pub json: bool,

    /// Increase log verbosity (`-v`, `-vv`).
    #[arg(short, long, action = ArgAction::Count, global = true)]
    pub verbose: u8,

    /// Override SQLite database path.
    #[arg(long, global = true)]
    pub db: Option<PathBuf>,

    /// Override config directory containing `testflinger-cli/<host>/auth.conf`.
    #[arg(long, global = true)]
    pub config_dir: Option<PathBuf>,

    /// Override local artifacts root directory.
    #[arg(long, global = true)]
    pub artifacts_dir: Option<PathBuf>,

    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Command,
}

/// Top-level `tfmgr` subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Authentication commands (`login`, `logout`, `status`).
    Auth {
        /// Auth action.
        #[command(subcommand)]
        action: AuthCommand,
    },
    /// Manage Testflinger server profiles.
    Server {
        /// Server action.
        #[command(subcommand)]
        action: ServerCommand,
    },
    /// Queue discovery and status.
    Queue {
        /// Queue action.
        #[command(subcommand)]
        action: QueueCommand,
    },
    /// Agent discovery and administration.
    Agent {
        /// Agent action.
        #[command(subcommand)]
        action: AgentCommand,
    },
    /// Job creation, lifecycle, monitoring, results, and artifacts.
    Job {
        /// Job action.
        #[command(subcommand)]
        action: JobCommand,
    },
    /// Manage Testflinger secrets.
    Secret {
        /// Secret action.
        #[command(subcommand)]
        action: SecretCommand,
    },
    /// Administrative operations (client permissions).
    Admin {
        /// Admin action.
        #[command(subcommand)]
        action: AdminCommand,
    },
    /// System and per-job health inspection.
    Health {
        /// Health action.
        #[command(subcommand)]
        action: HealthCommand,
    },
    /// Show what is currently running (web dashboard, server, auth, AI model, and tracked jobs).
    Status {
        /// Default local web dashboard port to probe if no runtime state file is present.
        #[arg(long, default_value_t = 8181)]
        port: u16,
    },
    /// Launch the interactive terminal UI (runs `auth login` automatically if not signed in).
    Tui {
        /// Skip automatic `auth login` when not yet signed in.
        #[arg(long)]
        no_auto_login: bool,
    },
    /// Start the local web dashboard.
    Web {
        /// Bind address (loopback by default).
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// TCP port to listen on.
        #[arg(long, default_value_t = 8181)]
        port: u16,
        /// Explicitly allow binding to a non-loopback address.
        #[arg(long)]
        allow_remote: bool,
    },
    /// Run the local stdio MCP server for coding agents (agy, Codex, Claude Code, OpenCode).
    Mcp,
}

/// `tfmgr auth` subcommands.
#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    /// Log in using OIDC device flow (default) or client credentials (`--client-id`).
    Login {
        /// Authenticate with client credentials instead of OIDC device flow.
        #[arg(long)]
        client_id: Option<String>,
        /// Read client secret from stdin instead of a hidden prompt.
        #[arg(long)]
        secret_stdin: bool,
    },
    /// Delete local refresh token and clear in-memory session.
    Logout,
    /// Show current authentication status and JWT claims.
    Status,
}

/// `tfmgr server` subcommands.
#[derive(Debug, Subcommand)]
pub enum ServerCommand {
    /// List configured server profiles.
    List,
    /// Add or update a server profile.
    Add {
        /// Profile name.
        name: String,
        /// Server base URL.
        url: String,
        /// Set as active profile.
        #[arg(long)]
        activate: bool,
    },
    /// Switch active server profile.
    Use {
        /// Profile name.
        name: String,
    },
    /// Check server reachability and print version (`GET /v1/`).
    Version,
}

/// `tfmgr queue` subcommands.
#[derive(Debug, Subcommand)]
pub enum QueueCommand {
    /// List advertised queues.
    List,
    /// Show agents and jobs for a queue.
    Status {
        /// Queue name.
        queue: String,
    },
    /// List advertised images for a queue.
    Images {
        /// Queue name.
        queue: String,
    },
    /// List restricted queues and their owners.
    Restricted,
    /// Show queue wait-time percentiles.
    WaitTimes {
        /// Optional list of queue names.
        queues: Vec<String>,
    },
}

/// `tfmgr agent` subcommands.
#[derive(Debug, Subcommand)]
pub enum AgentCommand {
    /// List agents with optional local filtering.
    List {
        /// Filter by state (e.g. `waiting`, `offline`).
        #[arg(long)]
        state: Option<String>,
        /// Filter by provision type (e.g. `maas`).
        #[arg(long)]
        provision_type: Option<String>,
        /// Filter by queue substring.
        #[arg(long)]
        queue: Option<String>,
    },
    /// Show full metadata for one agent.
    Show {
        /// Agent name.
        name: String,
    },
    /// Set agent state and comment (requires `admin` or `manager`).
    SetStatus {
        /// Agent name.
        name: String,
        /// Target state (e.g. `offline`, `waiting`).
        state: String,
        /// Operator comment explaining the change.
        #[arg(long)]
        comment: String,
        /// Skip interactive confirmation.
        #[arg(long)]
        yes: bool,
    },
}

/// Output format for `tfmgr job results`.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ResultsFormat {
    /// Pretty JSON.
    Json,
    /// Human-readable plain text.
    Text,
    /// Markdown summary.
    Markdown,
}

/// `tfmgr job` subcommands.
#[derive(Debug, Subcommand)]
pub enum JobCommand {
    /// Validate a YAML/JSON job file locally without submitting.
    Validate {
        /// Path to job YAML/JSON file.
        file: PathBuf,
        /// Optional attachment archive to verify.
        #[arg(long)]
        attachment: Option<PathBuf>,
    },
    /// Submit a job definition file and track it locally.
    Submit {
        /// Path to job YAML/JSON file.
        file: PathBuf,
        /// Optional attachment archive to stream after submission.
        #[arg(long)]
        attachment: Option<PathBuf>,
        /// Optional local label for this job.
        #[arg(long)]
        label: Option<String>,
        /// Timeout in seconds for attachment upload.
        #[arg(long, default_value_t = 300)]
        attachment_timeout: u64,
    },
    /// List locally tracked jobs.
    List {
        /// Filter by last known state.
        #[arg(long)]
        state: Option<String>,
        /// Filter by queue name.
        #[arg(long)]
        queue: Option<String>,
        /// Filter by agent name.
        #[arg(long)]
        agent: Option<String>,
    },
    /// Track an existing remote job ID in local SQLite storage.
    Track {
        /// Job UUID.
        job_id: String,
        /// Optional local label.
        #[arg(long)]
        label: Option<String>,
    },
    /// Search remote jobs by tag or state (`GET /v1/job/search`).
    Search {
        /// Tag(s) to search for.
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Match mode (`any` or `all`).
        #[arg(long = "match")]
        match_mode: Option<String>,
        /// State(s) to filter by.
        #[arg(long = "state")]
        states: Vec<String>,
    },
    /// Show submitted job definition (`GET /v1/job/{id}`).
    Show {
        /// Job UUID.
        job_id: String,
    },
    /// Show queue position (`GET /v1/job/{id}/position`).
    Position {
        /// Job UUID.
        job_id: String,
    },
    /// Cancel a running or waiting job.
    Cancel {
        /// Job UUID.
        job_id: String,
        /// Skip interactive confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Clone a previous job (stripping server-assigned fields) and resubmit it.
    Resubmit {
        /// Source job UUID.
        job_id: String,
        /// Optional override queue.
        #[arg(long)]
        queue: Option<String>,
        /// Optional local label for the new job.
        #[arg(long)]
        label: Option<String>,
    },
    /// Monitor a job until terminal state (exit 0=passed, 10=failed, 11=cancelled).
    Monitor {
        /// Job UUID.
        job_id: String,
        /// Also stream serial logs.
        #[arg(long)]
        serial: bool,
        /// Poll interval in milliseconds (override default for active jobs).
        #[arg(long)]
        interval_ms: Option<u64>,
    },
    /// Retrieve and display/export job results.
    Results {
        /// Job UUID.
        job_id: String,
        /// Output format (`json`, `text`, `markdown`).
        #[arg(long, value_enum, default_value_t = ResultsFormat::Text)]
        format: ResultsFormat,
        /// Optional output file path.
        #[arg(long)]
        save: Option<PathBuf>,
    },
    /// Download, list, or safely extract job artifacts.
    Artifacts {
        /// Job UUID.
        job_id: String,
        /// Download the artifact tarball from the server.
        #[arg(long)]
        download: bool,
        /// List archive entries without extracting.
        #[arg(long)]
        list: bool,
        /// Safely extract archive contents into this directory.
        #[arg(long)]
        extract: Option<PathBuf>,
    },
    /// Show structured events for a job.
    Events {
        /// Job UUID.
        job_id: String,
    },
    /// Manage local job templates.
    Template {
        /// Template action.
        #[command(subcommand)]
        action: TemplateCommand,
    },
}

/// `tfmgr job template` subcommands.
#[derive(Debug, Subcommand)]
pub enum TemplateCommand {
    /// List saved templates.
    List,
    /// Save a YAML file as a named template.
    Save {
        /// Template name.
        name: String,
        /// YAML file path.
        file: PathBuf,
        /// Optional description.
        #[arg(long, default_value = "")]
        description: String,
    },
    /// Show a saved template body.
    Show {
        /// Template name.
        name: String,
    },
    /// Delete a saved template.
    Delete {
        /// Template name.
        name: String,
    },
}

/// `tfmgr secret` subcommands.
#[derive(Debug, Subcommand)]
pub enum SecretCommand {
    /// Write a secret (reads value from stdin or hidden prompt, never CLI args).
    Write {
        /// Secret path (e.g. `my-app/token`).
        path: String,
        /// Client ID namespace (defaults to authenticated client_id).
        #[arg(long)]
        client_id: Option<String>,
        /// Optional TTL in seconds.
        #[arg(long)]
        expire_after: Option<u64>,
        /// Mark secret as ephemeral.
        #[arg(long)]
        ephemeral: bool,
        /// Read secret value from stdin instead of interactive prompt.
        #[arg(long)]
        stdin: bool,
    },
    /// Delete a secret.
    Delete {
        /// Secret path.
        path: String,
        /// Client ID namespace (defaults to authenticated client_id).
        #[arg(long)]
        client_id: Option<String>,
        /// Skip interactive confirmation.
        #[arg(long)]
        yes: bool,
    },
}

/// `tfmgr admin` subcommands.
#[derive(Debug, Subcommand)]
pub enum AdminCommand {
    /// Manage client permissions.
    Permissions {
        /// Permissions action.
        #[command(subcommand)]
        action: PermissionsCommand,
    },
}

/// `tfmgr admin permissions` subcommands.
#[derive(Debug, Subcommand)]
pub enum PermissionsCommand {
    /// List all client permissions.
    List,
    /// Show permissions for one client.
    Get {
        /// Client ID.
        client_id: String,
    },
    /// Update permissions for one client.
    Set {
        /// Client ID.
        client_id: String,
        /// Role (`admin`, `manager`, `contributor`, `orchestrator`, `agent`).
        #[arg(long)]
        role: Option<String>,
        /// Contact email.
        #[arg(long)]
        email: Option<String>,
    },
    /// Delete a client permissions record (requires `admin`).
    Delete {
        /// Client ID.
        client_id: String,
        /// Skip interactive confirmation.
        #[arg(long)]
        yes: bool,
    },
}

/// `tfmgr health` subcommands.
#[derive(Debug, Subcommand)]
pub enum HealthCommand {
    /// Inspect server, agent fleet, and queue health.
    System,
    /// Inspect health and failure triage for one job.
    Job {
        /// Job UUID.
        job_id: String,
    },
    /// Combined system health and recent tracked jobs summary.
    Overview,
}
