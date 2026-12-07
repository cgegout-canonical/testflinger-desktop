//! Concurrent job and system health poller with incremental log cursors and graceful shutdown.

use crate::error::CoreResult;
use crate::health::{
    HealthThresholds, JobHealthInput, JobHealthReport, SystemHealthInput, SystemHealthReport,
    evaluate_job_health, evaluate_system_health,
};
use crate::storage::Storage;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use testflinger_api::{
    JobResultsResponse, JobStatusResponse, LogQuery, LogType, TestPhase, TestflingerClient,
};
use tokio::sync::{Semaphore, broadcast, watch};

/// Configurable polling intervals and concurrency limits.
#[derive(Debug, Clone)]
pub struct PollPolicy {
    /// Poll interval for active (running) jobs (default: 5s).
    pub active_interval: Duration,
    /// Poll interval for waiting jobs (default: 30s).
    pub waiting_interval: Duration,
    /// System health polling interval (default: 60s).
    pub health_interval: Duration,
    /// Maximum concurrent HTTP requests per server (default: 8).
    pub max_concurrent_requests: usize,
    /// Health snapshot retention period in days (default: 30).
    pub health_retention_days: i64,
}

impl Default for PollPolicy {
    fn default() -> Self {
        Self {
            active_interval: Duration::from_secs(5),
            waiting_interval: Duration::from_secs(30),
            health_interval: Duration::from_secs(60),
            max_concurrent_requests: 8,
            health_retention_days: 30,
        }
    }
}

/// Newly fetched incremental log chunk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogChunk {
    /// Job UUID.
    pub job_id: String,
    /// Log stream type (`output` or `serial`).
    pub log_type: LogType,
    /// Execution phase.
    pub phase: TestPhase,
    /// Appended text.
    pub text: String,
    /// Highest fragment number included.
    pub last_fragment: i64,
}

/// Events broadcast by [`PollingCoordinator`] to TUI, Web SSE, and CLI consumers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PollEvent {
    /// Job status was updated.
    JobStatus {
        /// Job UUID.
        job_id: String,
        /// Latest status payload.
        status: JobStatusResponse,
        /// Evaluated per-job health.
        health: JobHealthReport,
    },
    /// New incremental log text arrived.
    LogChunk(LogChunk),
    /// Job reached a terminal state and final results were cached.
    JobFinished {
        /// Job UUID.
        job_id: String,
        /// Final evaluated health.
        health: JobHealthReport,
        /// Final cached results if available.
        results: Option<Box<JobResultsResponse>>,
    },
    /// System health snapshot was refreshed.
    SystemHealth(SystemHealthReport),
    /// Non-fatal polling error for a job or system health check.
    PollError {
        /// Optional job UUID.
        job_id: Option<String>,
        /// Error message.
        message: String,
    },
}

/// Coordinates bounded-concurrency polling for jobs, incremental logs, and system health.
#[derive(Clone)]
pub struct PollingCoordinator {
    client: TestflingerClient,
    storage: Storage,
    policy: PollPolicy,
    thresholds: HealthThresholds,
    semaphore: Arc<Semaphore>,
    tx: broadcast::Sender<PollEvent>,
}

impl PollingCoordinator {
    /// Create a new [`PollingCoordinator`].
    #[must_use]
    pub fn new(
        client: TestflingerClient,
        storage: Storage,
        policy: PollPolicy,
        thresholds: HealthThresholds,
    ) -> Self {
        let permits = policy.max_concurrent_requests.max(1);
        let (tx, _) = broadcast::channel(256);
        Self {
            client,
            storage,
            policy,
            thresholds,
            semaphore: Arc::new(Semaphore::new(permits)),
            tx,
        }
    }

    /// Subscribe to live [`PollEvent`] notifications.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<PollEvent> {
        self.tx.subscribe()
    }

    /// Fetch only new log fragments for `(job_id, log_type)` across all phases,
    /// updating persisted per-phase cursors so logs are never re-fetched from 0.
    pub async fn fetch_incremental_logs(
        &self,
        job_id: &str,
        log_type: LogType,
        phase_filter: Option<TestPhase>,
    ) -> CoreResult<Vec<LogChunk>> {
        let phases: Vec<TestPhase> = match phase_filter {
            Some(p) => vec![p],
            None => TestPhase::ALL.to_vec(),
        };

        let mut chunks = Vec::new();
        for phase in phases {
            let cursor = self.storage.get_log_cursor(job_id, log_type, phase)?;
            let start_fragment = cursor.map_or(0, |last| u64::try_from(last + 1).unwrap_or(0));

            let _permit = self.semaphore.acquire().await.map_err(|_| {
                crate::error::CoreError::Validation("poller semaphore closed".to_owned())
            })?;

            let resp = self
                .client
                .get_job_logs(
                    job_id,
                    log_type,
                    &LogQuery {
                        start_fragment: Some(start_fragment),
                        start_timestamp: None,
                        phase: Some(phase),
                    },
                )
                .await?;

            if let Some(phase_data) = resp.phases(log_type).get(phase.as_str())
                && phase_data.last_fragment_number >= 0
                && cursor.is_none_or(|prev| phase_data.last_fragment_number > prev)
            {
                self.storage.set_log_cursor(
                    job_id,
                    log_type,
                    phase,
                    phase_data.last_fragment_number,
                )?;
                if !phase_data.log_data.is_empty() {
                    let chunk = LogChunk {
                        job_id: job_id.to_owned(),
                        log_type,
                        phase,
                        text: phase_data.log_data.clone(),
                        last_fragment: phase_data.last_fragment_number,
                    };
                    let _ = self.tx.send(PollEvent::LogChunk(chunk.clone()));
                    chunks.push(chunk);
                }
            }
        }

        Ok(chunks)
    }

    /// Poll a single job until it reaches a terminal state (`complete`, `completed`, `cancelled`)
    /// or `shutdown` signals true. Caches final results upon completion.
    pub async fn monitor_job_until_terminal(
        &self,
        job_id: &str,
        include_serial: bool,
        mut shutdown: watch::Receiver<bool>,
    ) -> CoreResult<JobHealthReport> {
        let mut consecutive_errors: u32 = 0;
        let mut last_state_observed: Option<String> = None;
        let mut local_phase_started = Instant::now();
        let mut last_test_log_at = Instant::now();

        loop {
            if *shutdown.borrow() {
                return Ok(evaluate_job_health(
                    &JobHealthInput::default(),
                    &self.thresholds,
                ));
            }

            let status_res = {
                let _permit = self.semaphore.acquire().await.map_err(|_| {
                    crate::error::CoreError::Validation("poller semaphore closed".to_owned())
                })?;
                self.client.get_job_status(job_id).await
            };

            match status_res {
                Ok(Some(status)) => {
                    consecutive_errors = 0;
                    let state_str = status.job_state.as_ref().map(|s| s.as_str().to_owned());

                    if state_str != last_state_observed {
                        last_state_observed.clone_from(&state_str);
                        local_phase_started = Instant::now();
                    }

                    if let Some(st) = &state_str {
                        let _ = self.storage.update_job_state(
                            job_id,
                            st,
                            status.job_state_changed_at.as_deref(),
                            None,
                        );
                    }

                    // Stream incremental logs for the active phase if applicable.
                    let active_phase = state_str.as_deref().and_then(TestPhase::parse);
                    if let Ok(new_chunks) = self
                        .fetch_incremental_logs(job_id, LogType::Output, active_phase)
                        .await
                        && !new_chunks.is_empty()
                        && active_phase == Some(TestPhase::Test)
                    {
                        last_test_log_at = Instant::now();
                    }
                    if include_serial {
                        let _ = self
                            .fetch_incremental_logs(job_id, LogType::Serial, active_phase)
                            .await;
                    }

                    let phase_elapsed = status
                        .job_state_changed_at
                        .as_deref()
                        .and_then(|ts| DateTime::parse_from_rfc3339(ts).ok())
                        .and_then(|dt| {
                            let secs = (Utc::now() - dt.with_timezone(&Utc)).num_seconds();
                            u64::try_from(secs).ok().map(Duration::from_secs)
                        })
                        .or_else(|| Some(local_phase_started.elapsed()));

                    let health = evaluate_job_health(
                        &JobHealthInput {
                            status: Some(status.clone()),
                            phase_elapsed,
                            since_last_test_log: Some(last_test_log_at.elapsed()),
                            consecutive_api_errors: consecutive_errors,
                        },
                        &self.thresholds,
                    );

                    let _ = self.tx.send(PollEvent::JobStatus {
                        job_id: job_id.to_owned(),
                        status: status.clone(),
                        health: health.clone(),
                    });

                    if status.job_state.as_ref().is_some_and(|s| s.is_terminal()) {
                        // Cache final results before stopping.
                        let final_results = {
                            let _permit = self.semaphore.acquire().await.map_err(|_| {
                                crate::error::CoreError::Validation(
                                    "poller semaphore closed".to_owned(),
                                )
                            })?;
                            self.client.get_job_results(job_id).await.ok().flatten()
                        };
                        if let Some(ref res) = final_results {
                            let _ = self.storage.cache_results(job_id, res);
                            if let Some(agent) = res
                                .device_info
                                .as_ref()
                                .and_then(|d| d.agent_name.as_deref())
                                && let Some(st) = &state_str
                            {
                                let _ = self.storage.update_job_state(
                                    job_id,
                                    st,
                                    res.job_state_changed_at.as_deref(),
                                    Some(agent),
                                );
                            }
                        }

                        let _ = self.tx.send(PollEvent::JobFinished {
                            job_id: job_id.to_owned(),
                            health: health.clone(),
                            results: final_results.map(Box::new),
                        });
                        return Ok(health);
                    }

                    let base_delay = if status.job_state.as_ref().is_some_and(|s| s.is_waiting()) {
                        self.policy.waiting_interval
                    } else {
                        self.policy.active_interval
                    };
                    let delay = add_jitter(base_delay);

                    tokio::select! {
                        () = tokio::time::sleep(delay) => {}
                        _ = shutdown.changed() => {
                            if *shutdown.borrow() {
                                return Ok(health);
                            }
                        }
                    }
                }
                Ok(None) => {
                    let delay = add_jitter(self.policy.waiting_interval);
                    tokio::select! {
                        () = tokio::time::sleep(delay) => {}
                        _ = shutdown.changed() => {
                            if *shutdown.borrow() {
                                return Ok(evaluate_job_health(
                                    &JobHealthInput::default(),
                                    &self.thresholds,
                                ));
                            }
                        }
                    }
                }
                Err(err) => {
                    consecutive_errors = consecutive_errors.saturating_add(1);
                    let _ = self.tx.send(PollEvent::PollError {
                        job_id: Some(job_id.to_owned()),
                        message: err.to_string(),
                    });
                    let delay = add_jitter(self.policy.active_interval);
                    tokio::select! {
                        () = tokio::time::sleep(delay) => {}
                        _ = shutdown.changed() => {
                            if *shutdown.borrow() {
                                return Ok(evaluate_job_health(
                                    &JobHealthInput {
                                        consecutive_api_errors: consecutive_errors,
                                        ..Default::default()
                                    },
                                    &self.thresholds,
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    /// Capture one system health snapshot, store it in SQLite, prune old snapshots,
    /// and broadcast [`PollEvent::SystemHealth`].
    pub async fn poll_system_health_once(&self) -> CoreResult<SystemHealthReport> {
        let server_url = self.client.server_url().to_string();
        let started = Instant::now();
        let version_res = {
            let _permit = self.semaphore.acquire().await.map_err(|_| {
                crate::error::CoreError::Validation("poller semaphore closed".to_owned())
            })?;
            self.client.get_version().await
        };
        let latency_ms = i64::try_from(started.elapsed().as_millis()).ok();
        let (reachable, server_version) = match version_res {
            Ok(v) => (true, Some(v)),
            Err(_) => (false, None),
        };

        let auth_valid = self
            .client
            .auth()
            .status()
            .await
            .map(|s| s.authenticated)
            .unwrap_or(false);

        let agents = if reachable && auth_valid {
            let _permit = self.semaphore.acquire().await.map_err(|_| {
                crate::error::CoreError::Validation("poller semaphore closed".to_owned())
            })?;
            self.client.get_all_agents().await.unwrap_or_default()
        } else {
            Vec::new()
        };

        let wait_times = if reachable && auth_valid {
            let _permit = self.semaphore.acquire().await.map_err(|_| {
                crate::error::CoreError::Validation("poller semaphore closed".to_owned())
            })?;
            self.client
                .get_queue_wait_times(&[])
                .await
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };

        let mut queue_waiting_counts = BTreeMap::new();
        let mut queue_running_counts = BTreeMap::new();
        for agent in &agents {
            if let Some(job) = &agent.job
                && let Some(q) = &job.job_queue
            {
                *queue_running_counts.entry(q.clone()).or_insert(0) += 1;
            }
            for q in &agent.queues {
                queue_waiting_counts.entry(q.clone()).or_insert(0);
            }
        }

        // Load previous 2 snapshots for backlog trend analysis.
        let prev_records = self.storage.recent_health_snapshots(&server_url, 2)?;
        let mut previous_waiting_snapshots: Vec<BTreeMap<String, usize>> = prev_records
            .into_iter()
            .rev()
            .filter_map(|r| serde_json::from_str::<SystemHealthReport>(&r.snapshot_json).ok())
            .map(|rep| {
                rep.queues
                    .into_iter()
                    .map(|q| (q.queue, q.jobs_waiting))
                    .collect()
            })
            .collect();
        // Keep chronological order (oldest first).
        if previous_waiting_snapshots.len() > 2 {
            let drain_count = previous_waiting_snapshots.len() - 2;
            previous_waiting_snapshots.drain(..drain_count);
        }

        let report = evaluate_system_health(&SystemHealthInput {
            server_url: server_url.clone(),
            captured_at: Utc::now(),
            reachable,
            server_version,
            latency_ms,
            auth_valid,
            consecutive_errors: u32::from(!reachable),
            agents,
            queue_waiting_counts,
            queue_running_counts,
            wait_times,
            previous_waiting_snapshots,
        });

        let snapshot_json = serde_json::to_string(&report)?;
        self.storage.insert_health_snapshot(
            &server_url,
            report.captured_at,
            report.reachable,
            report.latency_ms,
            &snapshot_json,
        )?;
        let _ = self
            .storage
            .prune_health_snapshots(self.policy.health_retention_days);

        let _ = self.tx.send(PollEvent::SystemHealth(report.clone()));
        Ok(report)
    }
}

fn add_jitter(base: Duration) -> Duration {
    let base_ms = u64::try_from(base.as_millis()).unwrap_or(1000);
    let jitter_range = (base_ms / 5).max(1);
    let jitter = rand::random::<u64>() % jitter_range;
    Duration::from_millis(base_ms.saturating_add(jitter))
}
