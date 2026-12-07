//! Core domain logic, persistence, polling, artifacts, and health evaluation for `tfmgr`.

pub mod artifacts;
pub mod config;
pub mod error;
pub mod export;
pub mod health;
pub mod poller;
pub mod storage;
pub mod validation;

pub use artifacts::{
    ArchiveEntryInfo, ExtractLimits, download_job_artifacts, extract_archive_safely,
    list_archive_contents, read_artifact_text, verify_gzip_stream,
};

pub use config::{default_artifacts_dir, default_data_dir, default_db_path, resolve_server_url};
pub use error::{CoreError, CoreResult};
pub use export::{export_results_json, export_results_markdown, export_results_text};
pub use health::{
    FailureTriage, HealthThresholds, JobHealthClass, JobHealthInput, JobHealthReport,
    OfflineAgentInfo, QueueHealthSummary, SystemHealthInput, SystemHealthReport,
    build_failure_triage, evaluate_job_health, evaluate_system_health,
};
pub use poller::{LogChunk, PollEvent, PollPolicy, PollingCoordinator};
pub use storage::{
    ArtifactRecord, HealthSnapshotRecord, JobFilter, JobTemplate, LATEST_SCHEMA_VERSION,
    LlmPreferences, PhaseTiming, ServerProfile, Storage, TrackedJob,
};
pub use testflinger_api::DEFAULT_SERVER_URL;
pub use validation::{
    KNOWN_JOB_KEYS, SERVER_ASSIGNED_FIELDS, ValidationReport, load_and_validate_job_file,
    parse_and_validate_job, strip_server_assigned_fields, validate_job_value,
};
