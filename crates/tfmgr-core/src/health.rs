//! Pure per-job and system health evaluators (zero I/O).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;
use testflinger_api::{AgentData, JobEvent, JobResultsResponse, JobStatusResponse, TestPhase};

/// Per-job health classification ordered by precedence:
/// `Cancelled` > `Failed` > `Passed` > `Degraded` > `Healthy` > `Unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobHealthClass {
    /// Job was cancelled.
    Cancelled,
    /// One or more phases exited with a non-zero exit code.
    Failed,
    /// Terminal complete state and every executed phase exited with 0.
    Passed,
    /// Running or waiting, and at least one warning threshold was exceeded.
    Degraded,
    /// Running or waiting, and no warning threshold was exceeded.
    Healthy,
    /// No status fetched yet or job not found.
    Unknown,
}

impl JobHealthClass {
    /// Short lowercase display label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Passed => "passed",
            Self::Degraded => "degraded",
            Self::Healthy => "healthy",
            Self::Unknown => "unknown",
        }
    }
}

/// Configurable thresholds for degraded per-job health warnings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthThresholds {
    /// Maximum time waiting in queue before warning (default: 30 min).
    pub waiting_max: Duration,
    /// Maximum time in `provision` before warning (default: 45 min).
    pub provision_max: Duration,
    /// Maximum time in `firmware_update` before warning (default: 30 min).
    pub firmware_update_max: Duration,
    /// Maximum time in `setup` or `cleanup` before warning (default: 10 min).
    pub setup_or_cleanup_max: Duration,
    /// Maximum silence without a new log fragment during `test` (default: 15 min).
    pub test_log_stall_max: Duration,
    /// Maximum consecutive API errors for a job before warning (default: 5).
    pub consecutive_api_errors_max: u32,
}

impl Default for HealthThresholds {
    fn default() -> Self {
        Self {
            waiting_max: Duration::from_secs(30 * 60),
            provision_max: Duration::from_secs(45 * 60),
            firmware_update_max: Duration::from_secs(30 * 60),
            setup_or_cleanup_max: Duration::from_secs(10 * 60),
            test_log_stall_max: Duration::from_secs(15 * 60),
            consecutive_api_errors_max: 5,
        }
    }
}

/// Pure input to [`evaluate_job_health`].
#[derive(Debug, Clone, Default)]
pub struct JobHealthInput {
    /// Latest status fetched from the server (`None` if not yet fetched / not found).
    pub status: Option<JobStatusResponse>,
    /// Elapsed time in the current phase.
    pub phase_elapsed: Option<Duration>,
    /// Elapsed time since the last new log fragment during `test`.
    pub since_last_test_log: Option<Duration>,
    /// Number of consecutive API errors observed while polling this job.
    pub consecutive_api_errors: u32,
}

/// Evaluated per-job health report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobHealthReport {
    /// Final health classification.
    pub class: JobHealthClass,
    /// Human-readable reasons for the classification (especially warnings or failures).
    pub reasons: Vec<String>,
    /// First failing phase, if any.
    pub failing_phase: Option<TestPhase>,
    /// Exit code of `failing_phase`, if any.
    pub failing_exit_code: Option<i32>,
}

/// Pure per-job health evaluator.
///
/// Precedence: `Cancelled` > `Failed` > `Passed` > `Degraded` > `Healthy` > `Unknown`.
#[must_use]
pub fn evaluate_job_health(
    input: &JobHealthInput,
    thresholds: &HealthThresholds,
) -> JobHealthReport {
    let Some(status) = &input.status else {
        return JobHealthReport {
            class: JobHealthClass::Unknown,
            reasons: vec!["no status fetched yet".to_owned()],
            failing_phase: None,
            failing_exit_code: None,
        };
    };

    let Some(state) = &status.job_state else {
        return JobHealthReport {
            class: JobHealthClass::Unknown,
            reasons: vec!["missing job_state".to_owned()],
            failing_phase: None,
            failing_exit_code: None,
        };
    };

    // 1. Cancelled takes highest precedence.
    if state.is_cancelled() {
        return JobHealthReport {
            class: JobHealthClass::Cancelled,
            reasons: vec!["job was cancelled".to_owned()],
            failing_phase: None,
            failing_exit_code: None,
        };
    }

    // 2. Failed if any phase exit code is non-zero.
    let exit_codes = status.phase_exit_codes();
    if let Some((&phase, &code)) = exit_codes.iter().find(|&(_, &c)| c != 0) {
        return JobHealthReport {
            class: JobHealthClass::Failed,
            reasons: vec![format!(
                "phase `{}` exited with code {code}",
                phase.as_str()
            )],
            failing_phase: Some(phase),
            failing_exit_code: Some(code),
        };
    }

    // 3. Passed if terminal complete state and all executed phases exited with 0.
    if state.is_complete() {
        return JobHealthReport {
            class: JobHealthClass::Passed,
            reasons: Vec::new(),
            failing_phase: None,
            failing_exit_code: None,
        };
    }

    // 4. Degraded if any warning rule matches while running or waiting.
    let mut warnings = Vec::new();
    let state_str = state.as_str();

    if let Some(elapsed) = input.phase_elapsed {
        match state_str {
            "waiting" if elapsed > thresholds.waiting_max => {
                warnings.push(format!(
                    "waiting in queue for {}s (threshold {}s)",
                    elapsed.as_secs(),
                    thresholds.waiting_max.as_secs()
                ));
            }
            "provision" if elapsed > thresholds.provision_max => {
                warnings.push(format!(
                    "provision phase exceeded {}s ({}s elapsed)",
                    thresholds.provision_max.as_secs(),
                    elapsed.as_secs()
                ));
            }
            "firmware_update" if elapsed > thresholds.firmware_update_max => {
                warnings.push(format!(
                    "firmware_update phase exceeded {}s ({}s elapsed)",
                    thresholds.firmware_update_max.as_secs(),
                    elapsed.as_secs()
                ));
            }
            "setup" | "cleanup" if elapsed > thresholds.setup_or_cleanup_max => {
                warnings.push(format!(
                    "{state_str} phase exceeded {}s ({}s elapsed)",
                    thresholds.setup_or_cleanup_max.as_secs(),
                    elapsed.as_secs()
                ));
            }
            _ => {}
        }
    }

    if state_str == "test"
        && let Some(since_log) = input.since_last_test_log
        && since_log > thresholds.test_log_stall_max
    {
        warnings.push(format!(
            "no new test log fragment for {}s (threshold {}s)",
            since_log.as_secs(),
            thresholds.test_log_stall_max.as_secs()
        ));
    }

    if input.consecutive_api_errors >= thresholds.consecutive_api_errors_max {
        warnings.push(format!(
            "{} consecutive API errors while polling job",
            input.consecutive_api_errors
        ));
    }

    if !warnings.is_empty() {
        return JobHealthReport {
            class: JobHealthClass::Degraded,
            reasons: warnings,
            failing_phase: None,
            failing_exit_code: None,
        };
    }

    // 5. Healthy
    JobHealthReport {
        class: JobHealthClass::Healthy,
        reasons: Vec::new(),
        failing_phase: None,
        failing_exit_code: None,
    }
}

/// Failure diagnostic summary for a failed job (failing phase, exit code, last 40 lines, events).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailureTriage {
    /// Failing phase.
    pub phase: TestPhase,
    /// Non-zero exit code.
    pub exit_code: i32,
    /// Last up to 40 log lines of the failing phase.
    pub tail_lines: Vec<String>,
    /// Events matching the failing phase or carrying a non-zero exit code.
    pub related_events: Vec<JobEvent>,
}

/// Extract failure triage details from job results and events.
#[must_use]
pub fn build_failure_triage(
    results: &JobResultsResponse,
    events: &[JobEvent],
) -> Option<FailureTriage> {
    let status = results.as_status();
    let (phase, exit_code) = status
        .phase_exit_codes()
        .into_iter()
        .find(|&(_, code)| code != 0)?;

    let tail_lines = results
        .output_for_phase(phase)
        .map(|out| {
            let all: Vec<&str> = out.lines().collect();
            let start = all.len().saturating_sub(40);
            all[start..].iter().map(|s| (*s).to_owned()).collect()
        })
        .unwrap_or_default();

    let phase_name = phase.as_str();
    let related_events = events
        .iter()
        .filter(|ev| {
            ev.phase.as_deref() == Some(phase_name) || ev.exit_code.is_some_and(|c| c != 0)
        })
        .cloned()
        .collect();

    Some(FailureTriage {
        phase,
        exit_code,
        tail_lines,
        related_events,
    })
}

/// Offline agent summary for system health.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineAgentInfo {
    /// Agent name.
    pub name: String,
    /// Operator comment, if any.
    pub comment: Option<String>,
}

/// Per-queue health summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueHealthSummary {
    /// Queue name.
    pub queue: String,
    /// Number of agents currently in `waiting` state.
    pub available_agents: usize,
    /// Number of agents currently busy (`provision`, `test`, `reserve`, etc.).
    pub busy_agents: usize,
    /// Number of agents currently `offline`.
    pub offline_agents: usize,
    /// Number of jobs waiting in this queue.
    pub jobs_waiting: usize,
    /// Number of jobs currently running in this queue.
    pub jobs_running: usize,
    /// Optional wait-time percentiles from `/v1/queues/wait_times`.
    pub wait_times: Option<serde_json::Value>,
    /// Warnings for this queue.
    pub warnings: Vec<String>,
}

/// Complete system health snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemHealthReport {
    /// Server base URL.
    pub server_url: String,
    /// Capture timestamp (UTC).
    pub captured_at: DateTime<Utc>,
    /// Whether `GET /v1/` succeeded.
    pub reachable: bool,
    /// Server version string if reachable.
    pub server_version: Option<String>,
    /// Round-trip latency in milliseconds.
    pub latency_ms: Option<i64>,
    /// Whether authentication is currently valid.
    pub auth_valid: bool,
    /// Consecutive server error count.
    pub consecutive_errors: u32,
    /// Agent counts keyed by state name.
    pub agent_state_counts: BTreeMap<String, usize>,
    /// Agents currently offline with their comments.
    pub offline_agents: Vec<OfflineAgentInfo>,
    /// Per-queue health summaries.
    pub queues: Vec<QueueHealthSummary>,
    /// System-wide warnings.
    pub warnings: Vec<String>,
}

/// Input parameters for [`evaluate_system_health`].
#[derive(Debug, Clone)]
pub struct SystemHealthInput {
    /// Server URL.
    pub server_url: String,
    /// Capture timestamp.
    pub captured_at: DateTime<Utc>,
    /// Reachability flag.
    pub reachable: bool,
    /// Server version string.
    pub server_version: Option<String>,
    /// Latency in ms.
    pub latency_ms: Option<i64>,
    /// Whether auth token is valid.
    pub auth_valid: bool,
    /// Consecutive error count.
    pub consecutive_errors: u32,
    /// All observed agents.
    pub agents: Vec<AgentData>,
    /// Waiting job counts per queue.
    pub queue_waiting_counts: BTreeMap<String, usize>,
    /// Running job counts per queue.
    pub queue_running_counts: BTreeMap<String, usize>,
    /// Wait-time percentiles per queue.
    pub wait_times: BTreeMap<String, serde_json::Value>,
    /// Historical queue waiting counts from previous snapshots (oldest first).
    pub previous_waiting_snapshots: Vec<BTreeMap<String, usize>>,
}

/// Pure system health evaluator.
///
/// Warns when a queue has 0 available agents or when its waiting backlog grew
/// strictly over the last three snapshots.
#[must_use]
pub fn evaluate_system_health(input: &SystemHealthInput) -> SystemHealthReport {
    let mut agent_state_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut offline_agents = Vec::new();
    let mut queue_agents: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();

    for agent in &input.agents {
        let state = agent.state.as_deref().unwrap_or("unknown").to_owned();
        *agent_state_counts.entry(state.clone()).or_insert(0) += 1;

        let is_offline = state == "offline";
        let is_waiting = state == "waiting";

        if is_offline {
            offline_agents.push(OfflineAgentInfo {
                name: agent.name.clone(),
                comment: agent.comment.clone(),
            });
        }

        for q in &agent.queues {
            let entry = queue_agents.entry(q.clone()).or_insert((0, 0, 0));
            if is_waiting {
                entry.0 += 1;
            } else if is_offline {
                entry.2 += 1;
            } else {
                entry.1 += 1;
            }
        }
    }

    // Ensure queues that only appeared in waiting/running counts are included.
    for q in input.queue_waiting_counts.keys() {
        queue_agents.entry(q.clone()).or_insert((0, 0, 0));
    }
    for q in input.queue_running_counts.keys() {
        queue_agents.entry(q.clone()).or_insert((0, 0, 0));
    }

    let mut warnings = Vec::new();
    if !input.reachable {
        warnings.push("Testflinger server is unreachable".to_owned());
    }
    if !input.auth_valid {
        warnings.push("authentication token is missing or invalid".to_owned());
    }

    let mut queues = Vec::new();
    for (queue, (avail, busy, offline)) in queue_agents {
        let waiting = input.queue_waiting_counts.get(&queue).copied().unwrap_or(0);
        let running = input.queue_running_counts.get(&queue).copied().unwrap_or(0);
        let mut q_warnings = Vec::new();

        if avail == 0 {
            let msg = format!("queue `{queue}` has no available agents");
            q_warnings.push(msg.clone());
            warnings.push(msg);
        }

        // Check if backlog grew across the last 3 snapshots (prev_2 < prev_1 < current).
        if input.previous_waiting_snapshots.len() >= 2 {
            let n = input.previous_waiting_snapshots.len();
            let s0 = input.previous_waiting_snapshots[n - 2]
                .get(&queue)
                .copied()
                .unwrap_or(0);
            let s1 = input.previous_waiting_snapshots[n - 1]
                .get(&queue)
                .copied()
                .unwrap_or(0);
            if s0 < s1 && s1 < waiting {
                let msg = format!(
                    "queue `{queue}` backlog grew over the last 3 snapshots ({s0} -> {s1} -> {waiting})"
                );
                q_warnings.push(msg.clone());
                warnings.push(msg);
            }
        }

        queues.push(QueueHealthSummary {
            queue: queue.clone(),
            available_agents: avail,
            busy_agents: busy,
            offline_agents: offline,
            jobs_waiting: waiting,
            jobs_running: running,
            wait_times: input.wait_times.get(&queue).cloned(),
            warnings: q_warnings,
        });
    }

    SystemHealthReport {
        server_url: input.server_url.clone(),
        captured_at: input.captured_at,
        reachable: input.reachable,
        server_version: input.server_version.clone(),
        latency_ms: input.latency_ms,
        auth_valid: input.auth_valid,
        consecutive_errors: input.consecutive_errors,
        agent_state_counts,
        offline_agents,
        queues,
        warnings,
    }
}
