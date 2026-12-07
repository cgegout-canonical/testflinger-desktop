//! SQLite persistence with WAL mode, `0600` permissions, and versioned migrations.

use crate::error::{CoreError, CoreResult};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use testflinger_api::{JobResultsResponse, LogType, TestPhase};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

/// Current schema version.
pub const LATEST_SCHEMA_VERSION: i64 = 3;

/// Non-secret AI model preferences synchronized between Web UI and TUI via SQLite.
///
/// API keys are intentionally excluded and stay in process memory only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmPreferences {
    /// OpenAI-compatible chat completions endpoint URL.
    pub endpoint_url: Option<String>,
    /// Selected model name (e.g., `gpt-4o-mini`, `o3-mini`, `smollm3-3b`).
    pub model: Option<String>,
    /// Selected reasoning effort (`low`, `medium`, `high`, or `None` for default/off).
    pub reasoning_effort: Option<String>,
}

/// Server profile stored in SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerProfile {
    /// Short profile name (e.g., `prod`, `staging`).
    pub name: String,
    /// Server base URL.
    pub url: String,
    /// Whether this profile is currently active.
    pub is_active: bool,
    /// ISO 8601 creation timestamp.
    pub created_at: String,
}

/// Tracked job record stored in SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedJob {
    /// Job UUID.
    pub job_id: String,
    /// Server base URL.
    pub server_url: String,
    /// Target queue name.
    pub job_queue: String,
    /// Optional user-assigned local label.
    pub label: Option<String>,
    /// Job tags.
    pub tags: Vec<String>,
    /// ISO 8601 creation timestamp.
    pub created_at: String,
    /// Last observed job state.
    pub last_state: Option<String>,
    /// Timestamp when `last_state` changed.
    pub last_state_changed_at: Option<String>,
    /// Assigned agent name, if known.
    pub agent_name: Option<String>,
    /// Local artifact directory, if downloaded.
    pub artifact_dir: Option<String>,
    /// Raw submitted job definition JSON, if known.
    pub definition_json: Option<String>,
    /// ISO 8601 last update timestamp.
    pub updated_at: String,
}

/// Filter criteria for querying tracked jobs.
#[derive(Debug, Clone, Default)]
pub struct JobFilter {
    /// Filter by server URL.
    pub server_url: Option<String>,
    /// Filter by last known state.
    pub state: Option<String>,
    /// Filter by queue name.
    pub queue: Option<String>,
    /// Filter by agent name.
    pub agent: Option<String>,
    /// Filter by minimum creation timestamp (ISO 8601).
    pub since: Option<String>,
    /// Filter by maximum creation timestamp (ISO 8601).
    pub until: Option<String>,
}

/// Saved reusable job template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobTemplate {
    /// Template name.
    pub name: String,
    /// Optional description.
    pub description: String,
    /// YAML body of the template.
    pub body_yaml: String,
    /// Creation timestamp.
    pub created_at: String,
    /// Last update timestamp.
    pub updated_at: String,
}

/// Recorded phase timing and exit code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseTiming {
    /// Job UUID.
    pub job_id: String,
    /// Phase name.
    pub phase: String,
    /// ISO 8601 start timestamp.
    pub started_at: String,
    /// ISO 8601 end timestamp, if completed.
    pub ended_at: Option<String>,
    /// Exit code if completed.
    pub exit_code: Option<i32>,
}

/// Recorded artifact archive metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactRecord {
    /// Job UUID.
    pub job_id: String,
    /// Path to the downloaded `.tar.gz` archive.
    pub archive_path: String,
    /// Hex-encoded SHA-256 checksum.
    pub sha256: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Download timestamp (ISO 8601).
    pub downloaded_at: String,
}

/// Persisted system health snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthSnapshotRecord {
    /// Auto-increment ID.
    pub id: i64,
    /// Server base URL.
    pub server_url: String,
    /// Capture timestamp (ISO 8601).
    pub captured_at: String,
    /// Whether the server was reachable.
    pub reachable: bool,
    /// Round-trip latency in milliseconds.
    pub latency_ms: Option<i64>,
    /// Full serialized health JSON.
    pub snapshot_json: String,
}

/// Thread-safe handle to the `tfmgr` SQLite database.
#[derive(Clone)]
pub struct Storage {
    conn: Arc<Mutex<Connection>>,
    db_path: Option<PathBuf>,
}

impl std::fmt::Debug for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Storage")
            .field("db_path", &self.db_path)
            .finish()
    }
}

impl Storage {
    /// Open (or create) the SQLite database at `path`, configure WAL + busy timeout + `0600`,
    /// and apply all pending forward-only migrations.
    pub fn open(path: &Path) -> CoreResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        #[cfg(unix)]
        {
            if path.exists() {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            }
        }
        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: Some(path.to_path_buf()),
        };
        storage.configure_and_migrate()?;
        Ok(storage)
    }

    /// Open an in-memory SQLite database (useful for unit tests).
    pub fn open_in_memory() -> CoreResult<Self> {
        let conn = Connection::open_in_memory()?;
        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: None,
        };
        storage.configure_and_migrate()?;
        Ok(storage)
    }

    fn lock_conn(&self) -> CoreResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| CoreError::Validation("database mutex poisoned".to_owned()))
    }

    fn configure_and_migrate(&self) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        run_migrations(&conn)?;
        Ok(())
    }

    /// Return the current applied schema version.
    pub fn schema_version(&self) -> CoreResult<i64> {
        let conn = self.lock_conn()?;
        let v: i64 = conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        Ok(v)
    }

    // --- Server Profiles ---

    /// Insert or update a named server profile.
    pub fn upsert_server_profile(&self, name: &str, url: &str, activate: bool) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        if activate {
            conn.execute("UPDATE server_profiles SET is_active = 0", [])?;
        }
        conn.execute(
            "INSERT INTO server_profiles (name, url, is_active, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(name) DO UPDATE SET url = excluded.url, is_active = excluded.is_active",
            params![name, url, i32::from(activate), now],
        )?;
        Ok(())
    }

    /// Mark an existing profile as active.
    pub fn set_active_server_profile(&self, name: &str) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM server_profiles WHERE name = ?1",
                params![name],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        if !exists {
            return Err(CoreError::NotFound(format!(
                "server profile '{name}' not found"
            )));
        }
        conn.execute("UPDATE server_profiles SET is_active = 0", [])?;
        conn.execute(
            "UPDATE server_profiles SET is_active = 1 WHERE name = ?1",
            params![name],
        )?;
        Ok(())
    }

    /// Return the currently active server profile, if any.
    pub fn get_active_server_profile(&self) -> CoreResult<Option<ServerProfile>> {
        let conn = self.lock_conn()?;
        let row = conn
            .query_row(
                "SELECT name, url, is_active, created_at FROM server_profiles WHERE is_active = 1 LIMIT 1",
                [],
                |r| {
                    Ok(ServerProfile {
                        name: r.get(0)?,
                        url: r.get(1)?,
                        is_active: r.get::<_, i32>(2)? != 0,
                        created_at: r.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// List all server profiles.
    pub fn list_server_profiles(&self) -> CoreResult<Vec<ServerProfile>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT name, url, is_active, created_at FROM server_profiles ORDER BY name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ServerProfile {
                    name: r.get(0)?,
                    url: r.get(1)?,
                    is_active: r.get::<_, i32>(2)? != 0,
                    created_at: r.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // --- Tracked Jobs ---

    /// Insert or update a tracked job in SQLite.
    pub fn upsert_job(&self, job: &TrackedJob) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        let tags_json = serde_json::to_string(&job.tags)?;
        conn.execute(
            "INSERT INTO tracked_jobs (
                job_id, server_url, job_queue, label, tags_json, created_at,
                last_state, last_state_changed_at, agent_name, artifact_dir,
                definition_json, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(job_id) DO UPDATE SET
                server_url = excluded.server_url,
                job_queue = COALESCE(NULLIF(excluded.job_queue, ''), tracked_jobs.job_queue),
                label = COALESCE(excluded.label, tracked_jobs.label),
                tags_json = excluded.tags_json,
                last_state = COALESCE(excluded.last_state, tracked_jobs.last_state),
                last_state_changed_at = COALESCE(excluded.last_state_changed_at, tracked_jobs.last_state_changed_at),
                agent_name = COALESCE(excluded.agent_name, tracked_jobs.agent_name),
                artifact_dir = COALESCE(excluded.artifact_dir, tracked_jobs.artifact_dir),
                definition_json = COALESCE(excluded.definition_json, tracked_jobs.definition_json),
                updated_at = excluded.updated_at",
            params![
                job.job_id,
                job.server_url,
                job.job_queue,
                job.label,
                tags_json,
                job.created_at,
                job.last_state,
                job.last_state_changed_at,
                job.agent_name,
                job.artifact_dir,
                job.definition_json,
                job.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Fetch a tracked job by ID.
    pub fn get_job(&self, job_id: &str) -> CoreResult<Option<TrackedJob>> {
        let conn = self.lock_conn()?;
        let row = conn
            .query_row(
                "SELECT job_id, server_url, job_queue, label, tags_json, created_at,
                        last_state, last_state_changed_at, agent_name, artifact_dir,
                        definition_json, updated_at
                 FROM tracked_jobs WHERE job_id = ?1",
                params![job_id],
                row_to_tracked_job,
            )
            .optional()?;
        Ok(row)
    }

    /// List tracked jobs matching `filter`, newest first.
    pub fn list_jobs(&self, filter: &JobFilter) -> CoreResult<Vec<TrackedJob>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT job_id, server_url, job_queue, label, tags_json, created_at,
                    last_state, last_state_changed_at, agent_name, artifact_dir,
                    definition_json, updated_at
             FROM tracked_jobs ORDER BY created_at DESC",
        )?;
        let all = stmt
            .query_map([], row_to_tracked_job)?
            .collect::<Result<Vec<_>, _>>()?;

        let filtered = all
            .into_iter()
            .filter(|j| {
                if let Some(s) = &filter.server_url
                    && &j.server_url != s
                {
                    return false;
                }
                if let Some(st) = &filter.state
                    && j.last_state.as_deref() != Some(st.as_str())
                {
                    return false;
                }
                if let Some(q) = &filter.queue
                    && &j.job_queue != q
                {
                    return false;
                }
                if let Some(a) = &filter.agent
                    && j.agent_name.as_deref() != Some(a.as_str())
                {
                    return false;
                }
                if let Some(since) = &filter.since
                    && j.created_at.as_str() < since.as_str()
                {
                    return false;
                }
                if let Some(until) = &filter.until
                    && j.created_at.as_str() > until.as_str()
                {
                    return false;
                }
                true
            })
            .collect();
        Ok(filtered)
    }

    /// Update the cached state, state-change time, and optional agent name of a tracked job.
    pub fn update_job_state(
        &self,
        job_id: &str,
        state: &str,
        changed_at: Option<&str>,
        agent_name: Option<&str>,
    ) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE tracked_jobs
             SET last_state = ?2,
                 last_state_changed_at = COALESCE(?3, last_state_changed_at),
                 agent_name = COALESCE(?4, agent_name),
                 updated_at = ?5
             WHERE job_id = ?1",
            params![job_id, state, changed_at, agent_name, now],
        )?;
        Ok(())
    }

    // --- Cached Results ---

    /// Cache completed (or partial) job results JSON in SQLite.
    pub fn cache_results(&self, job_id: &str, results: &JobResultsResponse) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        let json = serde_json::to_string(results)?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO cached_results (job_id, results_json, cached_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(job_id) DO UPDATE SET results_json = excluded.results_json, cached_at = excluded.cached_at",
            params![job_id, json, now],
        )?;
        Ok(())
    }

    /// Retrieve cached job results if present.
    pub fn get_cached_results(&self, job_id: &str) -> CoreResult<Option<JobResultsResponse>> {
        let conn = self.lock_conn()?;
        let json: Option<String> = conn
            .query_row(
                "SELECT results_json FROM cached_results WHERE job_id = ?1",
                params![job_id],
                |r| r.get(0),
            )
            .optional()?;
        match json {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    // --- Phase Timings ---

    /// Upsert a phase timing row.
    pub fn upsert_phase_timing(&self, timing: &PhaseTiming) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO phase_timings (job_id, phase, started_at, ended_at, exit_code)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(job_id, phase) DO UPDATE SET
                ended_at = COALESCE(excluded.ended_at, phase_timings.ended_at),
                exit_code = COALESCE(excluded.exit_code, phase_timings.exit_code)",
            params![
                timing.job_id,
                timing.phase,
                timing.started_at,
                timing.ended_at,
                timing.exit_code,
            ],
        )?;
        Ok(())
    }

    /// List phase timings for a job.
    pub fn get_phase_timings(&self, job_id: &str) -> CoreResult<Vec<PhaseTiming>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT job_id, phase, started_at, ended_at, exit_code
             FROM phase_timings WHERE job_id = ?1 ORDER BY started_at ASC",
        )?;
        let rows = stmt
            .query_map(params![job_id], |r| {
                Ok(PhaseTiming {
                    job_id: r.get(0)?,
                    phase: r.get(1)?,
                    started_at: r.get(2)?,
                    ended_at: r.get(3)?,
                    exit_code: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // --- Log Cursors ---

    /// Get the last fetched fragment number for `(job_id, log_type, phase)`.
    pub fn get_log_cursor(
        &self,
        job_id: &str,
        log_type: LogType,
        phase: TestPhase,
    ) -> CoreResult<Option<i64>> {
        let conn = self.lock_conn()?;
        let val = conn
            .query_row(
                "SELECT last_fragment FROM log_cursors
                 WHERE job_id = ?1 AND log_type = ?2 AND phase = ?3",
                params![job_id, log_type.as_str(), phase.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val)
    }

    /// Update the log cursor for `(job_id, log_type, phase)`.
    pub fn set_log_cursor(
        &self,
        job_id: &str,
        log_type: LogType,
        phase: TestPhase,
        last_fragment: i64,
    ) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO log_cursors (job_id, log_type, phase, last_fragment)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(job_id, log_type, phase) DO UPDATE SET last_fragment = MAX(log_cursors.last_fragment, excluded.last_fragment)",
            params![job_id, log_type.as_str(), phase.as_str(), last_fragment],
        )?;
        Ok(())
    }

    // --- Artifacts ---

    /// Record downloaded artifact metadata.
    pub fn record_artifact(&self, record: &ArtifactRecord) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        let size_i64 = i64::try_from(record.size_bytes).unwrap_or(i64::MAX);
        conn.execute(
            "INSERT INTO artifacts (job_id, archive_path, sha256, size_bytes, downloaded_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(job_id) DO UPDATE SET
                archive_path = excluded.archive_path,
                sha256 = excluded.sha256,
                size_bytes = excluded.size_bytes,
                downloaded_at = excluded.downloaded_at",
            params![
                record.job_id,
                record.archive_path,
                record.sha256,
                size_i64,
                record.downloaded_at,
            ],
        )?;
        Ok(())
    }

    /// Fetch artifact metadata for a job.
    pub fn get_artifact(&self, job_id: &str) -> CoreResult<Option<ArtifactRecord>> {
        let conn = self.lock_conn()?;
        let row = conn
            .query_row(
                "SELECT job_id, archive_path, sha256, size_bytes, downloaded_at
                 FROM artifacts WHERE job_id = ?1",
                params![job_id],
                |r| {
                    let size_i64: i64 = r.get(3)?;
                    Ok(ArtifactRecord {
                        job_id: r.get(0)?,
                        archive_path: r.get(1)?,
                        sha256: r.get(2)?,
                        size_bytes: u64::try_from(size_i64).unwrap_or(0),
                        downloaded_at: r.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    // --- Templates ---

    /// Save or update a reusable job template.
    pub fn upsert_template(
        &self,
        name: &str,
        description: &str,
        body_yaml: &str,
    ) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO job_templates (name, description, body_yaml, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(name) DO UPDATE SET
                description = excluded.description,
                body_yaml = excluded.body_yaml,
                updated_at = excluded.updated_at",
            params![name, description, body_yaml, now],
        )?;
        Ok(())
    }

    /// Fetch a job template by name.
    pub fn get_template(&self, name: &str) -> CoreResult<Option<JobTemplate>> {
        let conn = self.lock_conn()?;
        let row = conn
            .query_row(
                "SELECT name, description, body_yaml, created_at, updated_at
                 FROM job_templates WHERE name = ?1",
                params![name],
                |r| {
                    Ok(JobTemplate {
                        name: r.get(0)?,
                        description: r.get(1)?,
                        body_yaml: r.get(2)?,
                        created_at: r.get(3)?,
                        updated_at: r.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// List all saved templates.
    pub fn list_templates(&self) -> CoreResult<Vec<JobTemplate>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT name, description, body_yaml, created_at, updated_at
             FROM job_templates ORDER BY name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(JobTemplate {
                    name: r.get(0)?,
                    description: r.get(1)?,
                    body_yaml: r.get(2)?,
                    created_at: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Delete a job template by name.
    pub fn delete_template(&self, name: &str) -> CoreResult<bool> {
        let conn = self.lock_conn()?;
        let changed = conn.execute("DELETE FROM job_templates WHERE name = ?1", params![name])?;
        Ok(changed > 0)
    }

    // --- Health Snapshots ---

    /// Persist a system health snapshot.
    pub fn insert_health_snapshot(
        &self,
        server_url: &str,
        captured_at: DateTime<Utc>,
        reachable: bool,
        latency_ms: Option<i64>,
        snapshot_json: &str,
    ) -> CoreResult<i64> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO health_snapshots (server_url, captured_at, reachable, latency_ms, snapshot_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                server_url,
                captured_at.to_rfc3339(),
                i32::from(reachable),
                latency_ms,
                snapshot_json,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Retrieve the most recent `limit` health snapshots for `server_url` (newest first).
    pub fn recent_health_snapshots(
        &self,
        server_url: &str,
        limit: usize,
    ) -> CoreResult<Vec<HealthSnapshotRecord>> {
        let conn = self.lock_conn()?;
        let limit_i64 = i64::try_from(limit).unwrap_or(100);
        let mut stmt = conn.prepare(
            "SELECT id, server_url, captured_at, reachable, latency_ms, snapshot_json
             FROM health_snapshots
             WHERE server_url = ?1
             ORDER BY captured_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![server_url, limit_i64], |r| {
                Ok(HealthSnapshotRecord {
                    id: r.get(0)?,
                    server_url: r.get(1)?,
                    captured_at: r.get(2)?,
                    reachable: r.get::<_, i32>(3)? != 0,
                    latency_ms: r.get(4)?,
                    snapshot_json: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Delete health snapshots older than `retention_days` (default 30 days).
    pub fn prune_health_snapshots(&self, retention_days: i64) -> CoreResult<usize> {
        let conn = self.lock_conn()?;
        let cutoff = (Utc::now() - Duration::days(retention_days.max(0))).to_rfc3339();
        let deleted = conn.execute(
            "DELETE FROM health_snapshots WHERE captured_at < ?1",
            params![cutoff],
        )?;
        Ok(deleted)
    }

    // --- Synchronized Non-Secret App Settings ---

    /// Read non-secret AI model preferences shared between TUI and Web UI.
    pub fn get_llm_preferences(&self) -> CoreResult<LlmPreferences> {
        let conn = self.lock_conn()?;
        let mut prefs = LlmPreferences::default();
        let mut stmt = conn.prepare(
            "SELECT key, value FROM app_settings WHERE key IN ('llm_endpoint_url', 'llm_model', 'llm_reasoning_effort')",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (k, v) = row?;
            let val = (!v.trim().is_empty()).then_some(v);
            match k.as_str() {
                "llm_endpoint_url" => prefs.endpoint_url = val,
                "llm_model" => prefs.model = val,
                "llm_reasoning_effort" => prefs.reasoning_effort = val,
                _ => {}
            }
        }
        Ok(prefs)
    }

    /// Persist non-secret AI model preferences shared between TUI and Web UI.
    pub fn set_llm_preferences(&self, prefs: &LlmPreferences) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        for (key, val) in [
            (
                "llm_endpoint_url",
                prefs.endpoint_url.as_deref().unwrap_or(""),
            ),
            ("llm_model", prefs.model.as_deref().unwrap_or("")),
            (
                "llm_reasoning_effort",
                prefs.reasoning_effort.as_deref().unwrap_or(""),
            ),
        ] {
            conn.execute(
                "INSERT INTO app_settings (key, value, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![key, val, now],
            )?;
        }
        Ok(())
    }
}

fn row_to_tracked_job(r: &rusqlite::Row<'_>) -> rusqlite::Result<TrackedJob> {
    let tags_json: String = r.get(4)?;
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
    Ok(TrackedJob {
        job_id: r.get(0)?,
        server_url: r.get(1)?,
        job_queue: r.get(2)?,
        label: r.get(3)?,
        tags,
        created_at: r.get(5)?,
        last_state: r.get(6)?,
        last_state_changed_at: r.get(7)?,
        agent_name: r.get(8)?,
        artifact_dir: r.get(9)?,
        definition_json: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

/// Forward-only schema migrations.
fn run_migrations(conn: &Connection) -> CoreResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL
        );",
    )?;

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?;

    if current < 1 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE server_profiles (
                 name TEXT PRIMARY KEY,
                 url TEXT NOT NULL,
                 is_active INTEGER NOT NULL DEFAULT 0,
                 created_at TEXT NOT NULL
             );
             CREATE TABLE tracked_jobs (
                 job_id TEXT PRIMARY KEY,
                 server_url TEXT NOT NULL,
                 job_queue TEXT NOT NULL,
                 label TEXT,
                 tags_json TEXT NOT NULL DEFAULT '[]',
                 created_at TEXT NOT NULL,
                 last_state TEXT,
                 last_state_changed_at TEXT,
                 agent_name TEXT,
                 artifact_dir TEXT,
                 definition_json TEXT,
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE cached_results (
                 job_id TEXT PRIMARY KEY,
                 results_json TEXT NOT NULL,
                 cached_at TEXT NOT NULL
             );
             CREATE TABLE phase_timings (
                 job_id TEXT NOT NULL,
                 phase TEXT NOT NULL,
                 started_at TEXT NOT NULL,
                 ended_at TEXT,
                 exit_code INTEGER,
                 PRIMARY KEY (job_id, phase)
             );
             CREATE TABLE log_cursors (
                 job_id TEXT NOT NULL,
                 log_type TEXT NOT NULL,
                 phase TEXT NOT NULL,
                 last_fragment INTEGER NOT NULL,
                 PRIMARY KEY (job_id, log_type, phase)
             );
             CREATE TABLE artifacts (
                 job_id TEXT PRIMARY KEY,
                 archive_path TEXT NOT NULL,
                 sha256 TEXT NOT NULL,
                 size_bytes INTEGER NOT NULL,
                 downloaded_at TEXT NOT NULL
             );
             CREATE TABLE job_templates (
                 name TEXT PRIMARY KEY,
                 description TEXT NOT NULL DEFAULT '',
                 body_yaml TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE health_snapshots (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 server_url TEXT NOT NULL,
                 captured_at TEXT NOT NULL,
                 reachable INTEGER NOT NULL,
                 latency_ms INTEGER,
                 snapshot_json TEXT NOT NULL
             );
             INSERT INTO schema_migrations (version, applied_at)
             VALUES (1, datetime('now'));
             COMMIT;",
        )?;
    }

    if current < 2 {
        conn.execute_batch(
            "BEGIN;
             CREATE INDEX IF NOT EXISTS idx_tracked_jobs_server_created
                 ON tracked_jobs (server_url, created_at DESC);
             CREATE INDEX IF NOT EXISTS idx_health_snapshots_server_captured
                 ON health_snapshots (server_url, captured_at DESC);
             INSERT INTO schema_migrations (version, applied_at)
             VALUES (2, datetime('now'));
             COMMIT;",
        )?;
    }

    if current < 3 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS app_settings (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             INSERT INTO schema_migrations (version, applied_at)
             VALUES (3, datetime('now'));
             COMMIT;",
        )?;
    }

    Ok(())
}
