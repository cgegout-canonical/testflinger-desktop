//! Pure TUI state and keyboard transition logic (testable without a terminal).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use testflinger_api::{ClientPermissions, JobEvent, JobResultsResponse, ServerRole};
use tfmgr_core::{
    ArchiveEntryInfo, ArtifactRecord, JobHealthClass, PollEvent, SystemHealthReport, TrackedJob,
};

/// Five top-level tabs of the TUI matching Part 1 §3.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Server reachability, auth, agent fleet, and queue health.
    Overview,
    /// Tracked jobs list with health badges and lifecycle controls.
    Jobs,
    /// Incremental stdout/serial log streaming and structured events.
    LiveMonitor,
    /// Per-phase exit codes, results, and artifacts inspection.
    ResultsArtifacts,
    /// Role-gated agent status, client permissions, and secrets controls.
    AdminSecrets,
}

impl Tab {
    /// Ordered list of all tabs.
    pub const ALL: [Self; 5] = [
        Self::Overview,
        Self::Jobs,
        Self::LiveMonitor,
        Self::ResultsArtifacts,
        Self::AdminSecrets,
    ];

    /// Display title for the tab bar.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Overview => "1:Overview",
            Self::Jobs => "2:Jobs",
            Self::LiveMonitor => "3:Live Monitor",
            Self::ResultsArtifacts => "4:Results & Artifacts",
            Self::AdminSecrets => "5:Admin & Secrets",
        }
    }

    /// Zero-based tab index.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Overview => 0,
            Self::Jobs => 1,
            Self::LiveMonitor => 2,
            Self::ResultsArtifacts => 3,
            Self::AdminSecrets => 4,
        }
    }

    /// Advance to the next tab (wraps around).
    #[must_use]
    pub const fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    /// Move to the previous tab (wraps around).
    #[must_use]
    pub const fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Side-effect command returned by [`AppState::handle_key`] for the async runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TuiCommand {
    /// No external action needed.
    None,
    /// Quit the TUI cleanly.
    Quit,
    /// Refresh system health and tracked jobs.
    RefreshAll,
    /// Cancel the given job ID (only emitted after user confirms).
    CancelJob(String),
    /// Load results and artifact metadata for the given job ID.
    LoadResults(String),
    /// Download artifacts for the given job ID.
    DownloadArtifacts(String),
}

/// Complete, pure UI state for `tfmgr-tui`.
#[derive(Debug, Clone)]
pub struct AppState {
    /// Active server URL.
    pub server_url: String,
    /// Authenticated client ID, if any.
    pub client_id: Option<String>,
    /// Current user role (used to gate Admin tab actions).
    pub user_role: Option<ServerRole>,
    /// Active tab.
    pub active_tab: Tab,
    /// Latest system health snapshot.
    pub system_health: Option<SystemHealthReport>,
    /// Tracked jobs from SQLite.
    pub jobs: Vec<TrackedJob>,
    /// Selected index in `jobs`.
    pub selected_job: usize,
    /// Cached per-job health badge mapped by index/id.
    pub job_health: std::collections::BTreeMap<String, JobHealthClass>,
    /// Live monitor log lines.
    pub live_logs: Vec<String>,
    /// Whether serial output is shown in Live Monitor.
    pub show_serial: bool,
    /// Structured events for the selected job.
    pub selected_events: Vec<JobEvent>,
    /// Loaded results for the selected job.
    pub selected_results: Option<JobResultsResponse>,
    /// Loaded artifact metadata for the selected job.
    pub selected_artifact: Option<ArtifactRecord>,
    /// Listed entries inside the selected artifact archive.
    pub selected_artifact_entries: Vec<ArchiveEntryInfo>,
    /// Client permissions list for Admin tab.
    pub client_permissions: Vec<ClientPermissions>,
    /// Pending confirmation prompt (e.g., before cancelling a job).
    pub pending_confirm: Option<PendingConfirm>,
    /// Status footer message.
    pub status_message: String,
    /// Vertical scroll offset for log/results views.
    pub scroll_offset: u16,
}

/// Destructive action awaiting user `y`/`n` confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingConfirm {
    /// Cancel a job.
    CancelJob(String),
}

impl AppState {
    /// Construct initial [`AppState`].
    #[must_use]
    pub fn new(server_url: String) -> Self {
        Self {
            server_url,
            client_id: None,
            user_role: None,
            active_tab: Tab::Overview,
            system_health: None,
            jobs: Vec::new(),
            selected_job: 0,
            job_health: std::collections::BTreeMap::new(),
            live_logs: Vec::new(),
            show_serial: false,
            selected_events: Vec::new(),
            selected_results: None,
            selected_artifact: None,
            selected_artifact_entries: Vec::new(),
            client_permissions: Vec::new(),
            pending_confirm: None,
            status_message: "Press 1-5/Tab to switch tabs, r to refresh, q to quit.".to_owned(),
            scroll_offset: 0,
        }
    }

    /// Return the currently selected tracked job, if any.
    #[must_use]
    pub fn current_job(&self) -> Option<&TrackedJob> {
        self.jobs.get(self.selected_job)
    }

    /// Returns `true` if the current role has manager/admin privileges.
    #[must_use]
    pub fn can_manage_admin(&self) -> bool {
        self.user_role.as_ref().is_some_and(ServerRole::can_manage)
    }

    /// Apply a live [`PollEvent`] to the state.
    pub fn apply_poll_event(&mut self, event: PollEvent) {
        match event {
            PollEvent::SystemHealth(report) => {
                self.system_health = Some(report);
            }
            PollEvent::JobStatus {
                job_id,
                status,
                health,
            } => {
                self.job_health.insert(job_id.clone(), health.class);
                if let Some(job) = self.jobs.iter_mut().find(|j| j.job_id == job_id) {
                    job.last_state = status.job_state.map(|s| s.0);
                }
            }
            PollEvent::LogChunk(chunk) => {
                for line in chunk.text.lines() {
                    self.live_logs.push(format!(
                        "[{}:{}] {line}",
                        chunk.phase.as_str(),
                        chunk.log_type
                    ));
                }
                if self.live_logs.len() > 2000 {
                    let excess = self.live_logs.len() - 2000;
                    self.live_logs.drain(..excess);
                }
            }
            PollEvent::JobFinished {
                job_id,
                health,
                results,
            } => {
                self.job_health.insert(job_id.clone(), health.class);
                if self.current_job().is_some_and(|j| j.job_id == job_id)
                    && let Some(res) = results
                {
                    self.selected_results = Some(*res);
                }
                self.status_message = format!("Job {job_id} finished ({})", health.class.as_str());
            }
            PollEvent::PollError { message, .. } => {
                self.status_message = format!("Poll error: {message}");
            }
        }
    }

    /// Process a key event and return any side-effect [`TuiCommand`].
    pub fn handle_key(&mut self, key: KeyEvent) -> TuiCommand {
        // Handle pending confirmation first.
        if let Some(confirm) = self.pending_confirm.clone() {
            return match key.code {
                KeyCode::Char('y' | 'Y') => {
                    self.pending_confirm = None;
                    match confirm {
                        PendingConfirm::CancelJob(id) => {
                            self.status_message = format!("Cancelling job {id}...");
                            TuiCommand::CancelJob(id)
                        }
                    }
                }
                KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                    self.pending_confirm = None;
                    self.status_message = "Action cancelled.".to_owned();
                    TuiCommand::None
                }
                _ => TuiCommand::None,
            };
        }

        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return TuiCommand::Quit;
        }

        match key.code {
            KeyCode::Char('q') => TuiCommand::Quit,
            KeyCode::Tab => {
                self.active_tab = self.active_tab.next();
                self.scroll_offset = 0;
                TuiCommand::None
            }
            KeyCode::BackTab => {
                self.active_tab = self.active_tab.prev();
                self.scroll_offset = 0;
                TuiCommand::None
            }
            KeyCode::Char('1') => {
                self.active_tab = Tab::Overview;
                self.scroll_offset = 0;
                TuiCommand::None
            }
            KeyCode::Char('2') => {
                self.active_tab = Tab::Jobs;
                self.scroll_offset = 0;
                TuiCommand::None
            }
            KeyCode::Char('3') => {
                self.active_tab = Tab::LiveMonitor;
                self.scroll_offset = 0;
                TuiCommand::None
            }
            KeyCode::Char('4') => {
                self.active_tab = Tab::ResultsArtifacts;
                self.scroll_offset = 0;
                if let Some(job) = self.current_job() {
                    return TuiCommand::LoadResults(job.job_id.clone());
                }
                TuiCommand::None
            }
            KeyCode::Char('5') => {
                self.active_tab = Tab::AdminSecrets;
                self.scroll_offset = 0;
                TuiCommand::None
            }
            KeyCode::Char('r') => {
                self.status_message = "Refreshing...".to_owned();
                TuiCommand::RefreshAll
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.active_tab == Tab::Jobs {
                    if !self.jobs.is_empty() && self.selected_job + 1 < self.jobs.len() {
                        self.selected_job += 1;
                    }
                } else {
                    self.scroll_offset = self.scroll_offset.saturating_add(1);
                }
                TuiCommand::None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.active_tab == Tab::Jobs {
                    self.selected_job = self.selected_job.saturating_sub(1);
                } else {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                }
                TuiCommand::None
            }
            KeyCode::Char('c') if self.active_tab == Tab::Jobs => {
                if let Some(job) = self.current_job() {
                    let id = job.job_id.clone();
                    self.status_message =
                        format!("Cancel job {id}? Press y to confirm, n to abort.");
                    self.pending_confirm = Some(PendingConfirm::CancelJob(id));
                }
                TuiCommand::None
            }
            KeyCode::Char('s') if self.active_tab == Tab::LiveMonitor => {
                self.show_serial = !self.show_serial;
                self.status_message = format!(
                    "Serial log stream: {}",
                    if self.show_serial { "ON" } else { "OFF" }
                );
                TuiCommand::None
            }
            KeyCode::Char('d') if self.active_tab == Tab::ResultsArtifacts => {
                if let Some(job) = self.current_job() {
                    let id = job.job_id.clone();
                    self.status_message = format!("Downloading artifacts for {id}...");
                    return TuiCommand::DownloadArtifacts(id);
                }
                TuiCommand::None
            }
            _ => TuiCommand::None,
        }
    }
}
