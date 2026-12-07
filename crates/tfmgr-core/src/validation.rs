//! Local job definition parsing, validation, and clone/resubmit sanitization.

use crate::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Known top-level keys from `server/src/testflinger/api/schemas.py` (`Job`).
pub const KNOWN_JOB_KEYS: &[&str] = &[
    "job_id",
    "parent_job_id",
    "name",
    "tags",
    "job_queue",
    "global_timeout",
    "output_timeout",
    "allocation_timeout",
    "provision_data",
    "firmware_update_data",
    "test_data",
    "allocate_data",
    "reserve_data",
    "job_status_webhook",
    "job_priority",
    "exclude_agents",
    "debug",
];

/// Server-assigned fields stripped before cloning/resubmitting a job.
pub const SERVER_ASSIGNED_FIELDS: &[&str] = &[
    "job_id",
    "parent_job_id",
    "submitted_by",
    "created_at",
    "job_state",
];

/// Outcome of validating a job definition locally.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    /// Parsed JSON value ready for `POST /v1/job`.
    pub job_json: serde_json::Value,
    /// Target queue extracted from `job_queue`.
    pub job_queue: String,
    /// Tags extracted from `tags`, if present.
    pub tags: Vec<String>,
    /// Non-fatal warnings (e.g., unknown top-level keys).
    pub warnings: Vec<String>,
}

/// Parse a job definition from YAML or JSON text and validate it locally.
///
/// If `attachment_paths` are provided (or referenced locally), verifies they exist and are readable.
pub fn parse_and_validate_job(
    raw_text: &str,
    attachment_paths: &[&Path],
) -> CoreResult<ValidationReport> {
    // YAML 1.2 is a superset of JSON; serde_yaml parses both cleanly.
    let job_json: serde_json::Value = serde_yaml::from_str(raw_text)?;
    validate_job_value(job_json, attachment_paths)
}

/// Parse and validate a job definition from a file on disk.
pub fn load_and_validate_job_file(
    path: &Path,
    attachment_paths: &[&Path],
) -> CoreResult<ValidationReport> {
    let raw = std::fs::read_to_string(path)?;
    parse_and_validate_job(&raw, attachment_paths)
}

/// Validate an already-parsed [`serde_json::Value`] representing a Testflinger job.
pub fn validate_job_value(
    job_json: serde_json::Value,
    attachment_paths: &[&Path],
) -> CoreResult<ValidationReport> {
    let Some(obj) = job_json.as_object() else {
        return Err(CoreError::Validation(
            "job definition must be a YAML/JSON object".to_owned(),
        ));
    };

    let job_queue = obj
        .get("job_queue")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CoreError::Validation("missing or empty required field `job_queue`".to_owned())
        })?
        .to_owned();

    let mut warnings = Vec::new();
    for key in obj.keys() {
        if !KNOWN_JOB_KEYS.contains(&key.as_str()) {
            warnings.push(format!("unknown top-level key `{key}`"));
        }
    }

    let tags = obj
        .get("tags")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    // Verify explicitly supplied attachment files exist and are readable.
    for att in attachment_paths {
        if !att.exists() {
            return Err(CoreError::Validation(format!(
                "attachment file does not exist: {}",
                att.display()
            )));
        }
        std::fs::File::open(att).map_err(|err| {
            CoreError::Validation(format!(
                "attachment file is not readable ({}): {err}",
                att.display()
            ))
        })?;
    }

    Ok(ValidationReport {
        job_json,
        job_queue,
        tags,
        warnings,
    })
}

/// Strip server-assigned fields from a job definition before cloning/resubmitting.
pub fn strip_server_assigned_fields(job: &mut serde_json::Value) {
    if let Some(obj) = job.as_object_mut() {
        for field in SERVER_ASSIGNED_FIELDS {
            obj.remove(*field);
        }
    }
}
