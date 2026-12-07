//! Typed request and response models matching `server/src/testflinger/api/schemas.py`.

use crate::secret::SecretString;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::fmt;

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    let opt = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

/// Testflinger execution phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestPhase {
    /// Agent setup phase.
    Setup,
    /// Device provisioning phase.
    Provision,
    /// Firmware update phase.
    FirmwareUpdate,
    /// Test execution phase.
    Test,
    /// Multi-device allocation phase.
    Allocate,
    /// Interactive reservation phase.
    Reserve,
    /// Post-job cleanup phase.
    Cleanup,
}

impl TestPhase {
    /// All phases in execution order.
    pub const ALL: [Self; 7] = [
        Self::Setup,
        Self::Provision,
        Self::FirmwareUpdate,
        Self::Test,
        Self::Allocate,
        Self::Reserve,
        Self::Cleanup,
    ];

    /// Canonical lowercase wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Provision => "provision",
            Self::FirmwareUpdate => "firmware_update",
            Self::Test => "test",
            Self::Allocate => "allocate",
            Self::Reserve => "reserve",
            Self::Cleanup => "cleanup",
        }
    }

    /// Parse a phase string.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "setup" => Some(Self::Setup),
            "provision" => Some(Self::Provision),
            "firmware_update" => Some(Self::FirmwareUpdate),
            "test" => Some(Self::Test),
            "allocate" => Some(Self::Allocate),
            "reserve" => Some(Self::Reserve),
            "cleanup" => Some(Self::Cleanup),
            _ => None,
        }
    }
}

impl fmt::Display for TestPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Log stream type (`output` or `serial`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogType {
    /// Standard agent/test output.
    Output,
    /// Device serial console output.
    Serial,
}

impl LogType {
    /// Wire path segment.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::Serial => "serial",
        }
    }
}

impl fmt::Display for LogType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Open-set job state preserving unknown values as raw strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobState(pub String);

impl JobState {
    /// Construct a new [`JobState`].
    #[must_use]
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    /// Raw string representation.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns `true` if this state is `complete` or `completed`.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        matches!(self.0.as_str(), "complete" | "completed")
    }

    /// Returns `true` if this state is `cancelled`.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0 == "cancelled"
    }

    /// Returns `true` if this state is terminal (`cancelled`, `complete`, or `completed`).
    #[must_use]
    pub fn is_terminal(&self) -> bool {
        self.is_complete() || self.is_cancelled()
    }

    /// Returns `true` if this state is `waiting`.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        self.0 == "waiting"
    }
}

impl fmt::Display for JobState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Response from `POST /v1/job`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JobIdResponse {
    /// Assigned UUID for the submitted job.
    pub job_id: String,
}

/// Query parameters for `GET /v1/job/search`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct JobSearchQuery {
    /// Tags to search for.
    pub tags: Vec<String>,
    /// Match mode: `"any"` or `"all"`.
    pub match_mode: Option<String>,
    /// States to filter by.
    pub states: Vec<String>,
}

/// Item returned by `GET /v1/job/search`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JobSearchResult {
    /// Job UUID.
    pub job_id: String,
    /// Creation timestamp (ISO 8601).
    pub created_at: Option<String>,
    /// Current job state.
    pub job_state: Option<JobState>,
}

/// Response from `GET /v1/result/{job_id}/status`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct JobStatusResponse {
    /// Current job state.
    pub job_state: Option<JobState>,
    /// Timestamp when `job_state` last changed (ISO 8601).
    pub job_state_changed_at: Option<String>,
    /// Exit code of `setup` phase.
    pub setup_status: Option<i32>,
    /// Exit code of `provision` phase.
    pub provision_status: Option<i32>,
    /// Exit code of `firmware_update` phase.
    pub firmware_update_status: Option<i32>,
    /// Exit code of `test` phase.
    pub test_status: Option<i32>,
    /// Exit code of `allocate` phase.
    pub allocate_status: Option<i32>,
    /// Exit code of `reserve` phase.
    pub reserve_status: Option<i32>,
    /// Exit code of `cleanup` phase.
    pub cleanup_status: Option<i32>,
}

impl JobStatusResponse {
    /// Return a map of all executed phases and their exit codes.
    #[must_use]
    pub fn phase_exit_codes(&self) -> BTreeMap<TestPhase, i32> {
        let mut map = BTreeMap::new();
        if let Some(c) = self.setup_status {
            map.insert(TestPhase::Setup, c);
        }
        if let Some(c) = self.provision_status {
            map.insert(TestPhase::Provision, c);
        }
        if let Some(c) = self.firmware_update_status {
            map.insert(TestPhase::FirmwareUpdate, c);
        }
        if let Some(c) = self.test_status {
            map.insert(TestPhase::Test, c);
        }
        if let Some(c) = self.allocate_status {
            map.insert(TestPhase::Allocate, c);
        }
        if let Some(c) = self.reserve_status {
            map.insert(TestPhase::Reserve, c);
        }
        if let Some(c) = self.cleanup_status {
            map.insert(TestPhase::Cleanup, c);
        }
        map
    }
}

/// Device metadata attached to results (notably during `reserve`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct DeviceInfo {
    /// Agent name handling the job.
    pub agent_name: Option<String>,
    /// IP address of the device under test.
    pub device_ip: Option<String>,
    /// Any additional server-provided fields.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// Response from `GET /v1/result/{job_id}`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct JobResultsResponse {
    /// Current job state.
    pub job_state: Option<JobState>,
    /// Timestamp when `job_state` last changed.
    pub job_state_changed_at: Option<String>,
    /// Client ID that cancelled the job, if applicable.
    pub cancelled_by: Option<String>,
    /// Device info (agent name, IP).
    pub device_info: Option<DeviceInfo>,

    /// Phase exit codes.
    pub setup_status: Option<i32>,
    /// Phase exit code.
    pub provision_status: Option<i32>,
    /// Phase exit code.
    pub firmware_update_status: Option<i32>,
    /// Phase exit code.
    pub test_status: Option<i32>,
    /// Phase exit code.
    pub allocate_status: Option<i32>,
    /// Phase exit code.
    pub reserve_status: Option<i32>,
    /// Phase exit code.
    pub cleanup_status: Option<i32>,

    /// Phase standard outputs.
    pub setup_output: Option<String>,
    /// Phase standard output.
    pub provision_output: Option<String>,
    /// Phase standard output.
    pub firmware_update_output: Option<String>,
    /// Phase standard output.
    pub test_output: Option<String>,
    /// Phase standard output.
    pub allocate_output: Option<String>,
    /// Phase standard output.
    pub reserve_output: Option<String>,
    /// Phase standard output.
    pub cleanup_output: Option<String>,

    /// Phase serial outputs.
    pub setup_serial: Option<String>,
    /// Phase serial output.
    pub provision_serial: Option<String>,
    /// Phase serial output.
    pub firmware_update_serial: Option<String>,
    /// Phase serial output.
    pub test_serial: Option<String>,
    /// Phase serial output.
    pub allocate_serial: Option<String>,
    /// Phase serial output.
    pub reserve_serial: Option<String>,
    /// Phase serial output.
    pub cleanup_serial: Option<String>,
}

impl JobResultsResponse {
    /// Convert status fields into a [`JobStatusResponse`].
    #[must_use]
    pub fn as_status(&self) -> JobStatusResponse {
        JobStatusResponse {
            job_state: self.job_state.clone(),
            job_state_changed_at: self.job_state_changed_at.clone(),
            setup_status: self.setup_status,
            provision_status: self.provision_status,
            firmware_update_status: self.firmware_update_status,
            test_status: self.test_status,
            allocate_status: self.allocate_status,
            reserve_status: self.reserve_status,
            cleanup_status: self.cleanup_status,
        }
    }

    /// Return the standard output for a given phase, if present.
    #[must_use]
    pub fn output_for_phase(&self, phase: TestPhase) -> Option<&str> {
        match phase {
            TestPhase::Setup => self.setup_output.as_deref(),
            TestPhase::Provision => self.provision_output.as_deref(),
            TestPhase::FirmwareUpdate => self.firmware_update_output.as_deref(),
            TestPhase::Test => self.test_output.as_deref(),
            TestPhase::Allocate => self.allocate_output.as_deref(),
            TestPhase::Reserve => self.reserve_output.as_deref(),
            TestPhase::Cleanup => self.cleanup_output.as_deref(),
        }
    }
}

/// Query parameters for `GET /v1/result/{job_id}/log/{output|serial}`.
#[derive(Debug, Clone, Default)]
pub struct LogQuery {
    /// First fragment number to retrieve (0-based).
    pub start_fragment: Option<u64>,
    /// Optional ISO 8601 timestamp lower bound.
    pub start_timestamp: Option<String>,
    /// Optional phase filter.
    pub phase: Option<TestPhase>,
}

/// Single phase log payload returned inside [`LogGetResponse`].
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LogPhaseData {
    /// Highest fragment number returned for this phase (`-1` if none).
    pub last_fragment_number: i64,
    /// Concatenated log text for matching fragments.
    pub log_data: String,
}

/// Response from `GET /v1/result/{job_id}/log/{output|serial}`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct LogGetResponse {
    /// Standard output logs keyed by phase name.
    #[serde(default)]
    pub output: BTreeMap<String, LogPhaseData>,
    /// Serial logs keyed by phase name.
    #[serde(default)]
    pub serial: BTreeMap<String, LogPhaseData>,
}

impl LogGetResponse {
    /// Select the phase map corresponding to `log_type`.
    #[must_use]
    pub fn phases(&self, log_type: LogType) -> &BTreeMap<String, LogPhaseData> {
        match log_type {
            LogType::Output => &self.output,
            LogType::Serial => &self.serial,
        }
    }
}

/// Single structured event in [`JobEventsResponse`].
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JobEvent {
    /// Event name.
    pub event_name: String,
    /// Event timestamp (ISO 8601 UTC).
    pub timestamp: String,
    /// Optional short message.
    pub message: Option<String>,
    /// Optional detailed context.
    pub detail: Option<String>,
    /// Optional exit code.
    pub exit_code: Option<i32>,
    /// Optional phase name.
    pub phase: Option<String>,
}

/// Response from `GET /v1/events/job/{job_id}`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct JobEventsResponse {
    /// Job UUID.
    pub job_id: String,
    /// Ordered list of job events.
    #[serde(default)]
    pub events: Vec<JobEvent>,
}

/// Link attached to an agent record.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AgentLink {
    /// Human-readable label.
    pub label: String,
    /// Target URL.
    pub url: String,
}

/// Lightweight summary of the job currently assigned to an agent.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct AgentJobSummary {
    /// Job UUID (absent when the server sends `{}` for an idle agent).
    pub job_id: Option<String>,
    /// Submitter client ID.
    pub submitted_by: Option<String>,
    /// Creation time.
    pub created_at: Option<serde_json::Value>,
    /// Start time.
    pub started_at: Option<serde_json::Value>,
    /// Queue name.
    pub job_queue: Option<String>,
    /// Job state.
    pub job_state: Option<String>,
    /// Job priority.
    pub job_priority: Option<i32>,
    /// Job tags.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub tags: Vec<String>,
}

/// Consecutive provisioning streak for an agent.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProvisionStreak {
    /// `"pass"` or `"fail"`.
    pub status: String,
    /// Positive streak count.
    pub value: i64,
    /// Signed streak count (`+value` for pass, `-value` for fail).
    pub signed_value: i64,
}

/// Agent metadata returned by `/v1/agents/data` and `/v1/queues/{queue}/agents`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AgentData {
    /// Agent name.
    pub name: String,
    /// Optional hardware/system identifier.
    pub identifier: Option<String>,
    /// Active job ID, if any.
    pub job_id: Option<String>,
    /// Current state (e.g., `waiting`, `provision`, `test`, `offline`).
    pub state: Option<String>,
    /// Queues serviced by this agent.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub queues: Vec<String>,
    /// Lab location.
    pub location: Option<String>,
    /// Provisioning connector type (e.g., `maas`).
    pub provision_type: Option<String>,
    /// Admin/operator comment.
    pub comment: Option<String>,
    /// Restricted queue mapping.
    pub restricted_to: Option<BTreeMap<String, serde_json::Value>>,
    /// Currently assigned job summary.
    pub job: Option<AgentJobSummary>,
    /// Provisioning streak.
    pub provision_streak: Option<ProvisionStreak>,
    /// External links.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub links: Vec<AgentLink>,
    /// Last update timestamp (string or MongoDB `$date` object depending on server version).
    pub updated_at: Option<serde_json::Value>,
}

/// Job summary returned by `GET /v1/queues/{queue}/jobs`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct QueueJobSummary {
    /// Job UUID.
    pub job_id: String,
    /// Creation timestamp.
    pub created_at: Option<String>,
    /// Current job state.
    pub job_state: Option<JobState>,
    /// Queue name.
    pub job_queue: Option<String>,
}

/// Restricted queue entry returned by `GET /v1/restricted-queues`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RestrictedQueue {
    /// Queue name.
    pub queue: String,
    /// Allowed owner client IDs.
    #[serde(default)]
    pub owners: Vec<String>,
}

/// Client permissions record returned by `GET /v1/client-permissions`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ClientPermissions {
    /// Client identifier.
    pub client_id: String,
    /// Max priority per queue.
    pub max_priority: Option<BTreeMap<String, i32>>,
    /// Explicitly allowed queues.
    pub allowed_queues: Option<Vec<String>>,
    /// Max reservation time per queue (seconds).
    pub max_reservation_time: Option<BTreeMap<String, serde_json::Value>>,
    /// Assigned role.
    pub role: String,
    /// Optional email.
    pub email: Option<String>,
}

/// Update payload for `PUT /v1/client-permissions/{client_id}`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ClientPermissionsUpdate {
    /// Optional client secret (min length 15, redacted in Debug via custom impl below if needed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// Max priority per queue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_priority: Option<BTreeMap<String, i32>>,
    /// Max reservation time per queue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_reservation_time: Option<BTreeMap<String, i64>>,
    /// Role name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Contact email.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

/// Request payload for `PUT /v1/secrets/{client_id}/{path}`.
///
/// The secret value is wrapped in [`SecretString`] so it is never printed in `Debug`.
#[derive(Debug, Clone)]
pub struct SecretWriteRequest {
    /// Secret value (never logged).
    pub value: SecretString,
    /// Optional TTL in seconds (mutually exclusive with `ephemeral`).
    pub expire_after: Option<u64>,
    /// Whether the secret is ephemeral (single-use / session-bound).
    pub ephemeral: bool,
}

/// Response from `PUT /v1/secrets/{client_id}/{path}`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SecretWriteResponse {
    /// Optional UTC expiration timestamp.
    pub expires_at: Option<String>,
}

/// Streaming artifact download handle returned by `download_artifact_stream`.
pub struct ArtifactStream {
    /// Declared `Content-Length` header if sent by the server.
    pub content_length: Option<u64>,
    /// Underlying HTTP response ready to stream chunks.
    pub response: reqwest::Response,
}
