//! Pure TUI state and keyboard transition logic (testable without a terminal).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use testflinger_api::{ClientPermissions, JobEvent, JobResultsResponse, ServerRole};
use tfmgr_core::{
    ArchiveEntryInfo, ArtifactRecord, JobHealthClass, LlmPreferences, PollEvent,
    SystemHealthReport, TrackedJob,
};

/// Preset models selectable in the TUI (synchronized with Web UI Settings).
pub const MODEL_PRESETS: &[&str] = &[
    "",
    "gpt-4o-mini",
    "gemini-2.5-flash",
    "gemini-2.5-pro",
    "google/gemini-2.5-flash",
    "o3-mini",
    "llama3.2",
    "qwen2.5-coder",
];

/// Preset reasoning efforts selectable in the TUI (synchronized with Web UI Settings).
pub const EFFORT_PRESETS: &[&str] = &["", "low", "medium", "high"];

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
            Self::Overview => "1: Home & Health",
            Self::Jobs => "2: My Jobs",
            Self::LiveMonitor => "3: Live Monitor",
            Self::ResultsArtifacts => "4: Results & Files",
            Self::AdminSecrets => "5: Settings",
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

/// Guided New Job form state (zero YAML/JSON).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewJobForm {
    /// Friendly label for this run.
    pub label: String,
    /// Target device queue name.
    pub queue: String,
    /// Ubuntu version (`noble`, `jammy`, `focal`).
    pub distro: String,
    /// Command to run on the test machine.
    pub command: String,
    /// Active input field index (`0..=3`).
    pub active_field: usize,
}

impl Default for NewJobForm {
    fn default() -> Self {
        Self {
            label: "Quick Ubuntu check".to_owned(),
            queue: "mir-intel-noble".to_owned(),
            distro: "noble".to_owned(),
            command: "ssh -t ubuntu@$DEVICE_IP lsb_release -a".to_owned(),
            active_field: 0,
        }
    }
}

impl NewJobForm {
    /// Convert the guided form parameters into a Testflinger JSON job payload.
    #[must_use]
    pub fn to_job_json(&self) -> serde_json::Value {
        let mut root = serde_json::Map::new();
        root.insert(
            "job_queue".to_owned(),
            serde_json::Value::String(self.queue.trim().to_owned()),
        );
        if !self.label.trim().is_empty() {
            root.insert(
                "name".to_owned(),
                serde_json::Value::String(self.label.trim().to_owned()),
            );
        }
        if !self.distro.trim().is_empty() {
            root.insert(
                "provision_data".to_owned(),
                serde_json::json!({ "distro": self.distro.trim() }),
            );
        }
        if !self.command.trim().is_empty() {
            root.insert(
                "test_data".to_owned(),
                serde_json::json!({ "test_cmds": self.command.trim() }),
            );
        }
        serde_json::Value::Object(root)
    }

    fn current_field_mut(&mut self) -> &mut String {
        match self.active_field {
            0 => &mut self.label,
            1 => &mut self.queue,
            2 => &mut self.distro,
            _ => &mut self.command,
        }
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
    /// Submit a guided new job form.
    SubmitJob(NewJobForm),
    /// Cancel the given job ID (only emitted after user confirms).
    CancelJob(String),
    /// Load results and artifact metadata for the given job ID.
    LoadResults(String),
    /// Download artifacts for the given job ID.
    DownloadArtifacts(String),
    /// Handle a plain-text prompt from the left-side Assistant pane.
    AssistantPrompt(String),
    /// Persist updated AI model/effort preferences to SQLite (synced with Web UI Settings).
    SaveLlmPreferences(LlmPreferences),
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
    /// Cached per-job health badge mapped by job ID.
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
    /// Optional open guided New Job modal form.
    pub new_job_form: Option<NewJobForm>,
    /// Whether the plain-English Help overlay is visible.
    pub show_help: bool,
    /// Whether the left-side Plain-Text / LLM Assistant pane is open (available on all tabs).
    pub assistant_open: bool,
    /// Whether keyboard input is currently focused in the Assistant input box.
    pub assistant_focused: bool,
    /// Current draft message in the Assistant input box.
    pub assistant_input: String,
    /// Plain-text conversation history in the Assistant pane.
    pub assistant_messages: Vec<(String, String)>,
    /// Synchronized AI model preferences (model, reasoning effort, endpoint URL).
    pub llm_prefs: LlmPreferences,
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
            new_job_form: None,
            show_help: false,
            assistant_open: false,
            assistant_focused: false,
            assistant_input: String::new(),
            assistant_messages: vec![(
                "Assistant".to_owned(),
                "Hi! Type a plain-English request (e.g. 'check health', 'new job') and press Enter."
                    .to_owned(),
            )],
            llm_prefs: LlmPreferences::default(),
            status_message:
                "Welcome! Press a for Assistant pane, ? for Quick Guide, n for New Job.".to_owned(),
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
                self.status_message = format!("Connection notice: {message}");
            }
        }
    }

    /// Process a key event and return any side-effect [`TuiCommand`].
    pub fn handle_key(&mut self, key: KeyEvent) -> TuiCommand {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return TuiCommand::Quit;
        }

        // 1. Help overlay dismisses on Esc, ?, or q.
        if self.show_help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?' | 'q')) {
                self.show_help = false;
            }
            return TuiCommand::None;
        }

        // 2. Guided New Job modal form.
        if let Some(mut form) = self.new_job_form.take() {
            match key.code {
                KeyCode::Esc => {
                    self.status_message = "Closed New Job form.".to_owned();
                    return TuiCommand::None;
                }
                KeyCode::Tab | KeyCode::Down => {
                    form.active_field = (form.active_field + 1) % 4;
                    self.new_job_form = Some(form);
                    return TuiCommand::None;
                }
                KeyCode::BackTab | KeyCode::Up => {
                    form.active_field = (form.active_field + 3) % 4;
                    self.new_job_form = Some(form);
                    return TuiCommand::None;
                }
                KeyCode::Enter => {
                    if form.queue.trim().is_empty() {
                        self.status_message =
                            "Please enter a Device Queue name before submitting.".to_owned();
                        self.new_job_form = Some(form);
                        return TuiCommand::None;
                    }
                    self.status_message = format!("Starting job on {}...", form.queue.trim());
                    return TuiCommand::SubmitJob(form);
                }
                KeyCode::Backspace => {
                    form.current_field_mut().pop();
                    self.new_job_form = Some(form);
                    return TuiCommand::None;
                }
                KeyCode::Char(ch) => {
                    form.current_field_mut().push(ch);
                    self.new_job_form = Some(form);
                    return TuiCommand::None;
                }
                _ => {
                    self.new_job_form = Some(form);
                    return TuiCommand::None;
                }
            }
        }

        // 3. Pending confirmation prompt.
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

        // 3b. Left-side Plain-Text Assistant input mode.
        if self.assistant_open && self.assistant_focused {
            match key.code {
                KeyCode::Esc => {
                    self.assistant_focused = false;
                    self.status_message =
                        "Returned focus to main panel (press a to close Assistant).".to_owned();
                    return TuiCommand::None;
                }
                KeyCode::Enter => {
                    let prompt = self.assistant_input.trim().to_owned();
                    self.assistant_input.clear();
                    if prompt.is_empty() {
                        return TuiCommand::None;
                    }
                    self.assistant_messages
                        .push(("You".to_owned(), prompt.clone()));
                    return TuiCommand::AssistantPrompt(prompt);
                }
                KeyCode::Backspace => {
                    self.assistant_input.pop();
                    return TuiCommand::None;
                }
                KeyCode::Char(ch) => {
                    self.assistant_input.push(ch);
                    return TuiCommand::None;
                }
                _ => return TuiCommand::None,
            }
        }

        // 4. Normal navigation & actions.
        match key.code {
            KeyCode::Char('a') => {
                self.assistant_open = !self.assistant_open;
                self.assistant_focused = self.assistant_open;
                self.status_message = if self.assistant_open {
                    "Assistant open on left — type plain English & press Enter (Esc leaves input)."
                        .to_owned()
                } else {
                    "Assistant pane hidden.".to_owned()
                };
                TuiCommand::None
            }
            KeyCode::Char('?') => {
                self.show_help = true;
                TuiCommand::None
            }
            KeyCode::Char('q') => TuiCommand::Quit,
            KeyCode::Char('n') => {
                self.new_job_form = Some(NewJobForm::default());
                self.status_message =
                    "New Job Form: Tab/Arrows move fields, Enter submits, Esc cancels.".to_owned();
                TuiCommand::None
            }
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
            KeyCode::Enter if self.active_tab == Tab::Jobs => {
                if let Some(job) = self.current_job() {
                    let id = job.job_id.clone();
                    self.active_tab = Tab::ResultsArtifacts;
                    self.scroll_offset = 0;
                    return TuiCommand::LoadResults(id);
                }
                TuiCommand::None
            }
            KeyCode::Char('r') => {
                self.status_message = "Refreshing data from Testflinger...".to_owned();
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
                    "Serial console output: {}",
                    if self.show_serial { "Shown" } else { "Hidden" }
                );
                TuiCommand::None
            }
            KeyCode::Char('m') if self.active_tab == Tab::AdminSecrets || self.assistant_open => {
                let current = self.llm_prefs.model.as_deref().unwrap_or("");
                let idx = MODEL_PRESETS
                    .iter()
                    .position(|&m| m == current)
                    .map_or(0, |i| (i + 1) % MODEL_PRESETS.len());
                let next = MODEL_PRESETS[idx];
                self.llm_prefs.model = (!next.is_empty()).then(|| next.to_owned());
                self.status_message = format!(
                    "AI Model set to: {} (synced with Web Settings)",
                    if next.is_empty() {
                        "Built-in / Default"
                    } else {
                        next
                    }
                );
                TuiCommand::SaveLlmPreferences(self.llm_prefs.clone())
            }
            KeyCode::Char('e') if self.active_tab == Tab::AdminSecrets || self.assistant_open => {
                let current = self.llm_prefs.reasoning_effort.as_deref().unwrap_or("");
                let idx = EFFORT_PRESETS
                    .iter()
                    .position(|&e| e == current)
                    .map_or(0, |i| (i + 1) % EFFORT_PRESETS.len());
                let next = EFFORT_PRESETS[idx];
                self.llm_prefs.reasoning_effort = (!next.is_empty()).then(|| next.to_owned());
                self.status_message = format!(
                    "Reasoning Effort set to: {} (synced with Web Settings)",
                    if next.is_empty() {
                        "Default / Off"
                    } else {
                        next
                    }
                );
                TuiCommand::SaveLlmPreferences(self.llm_prefs.clone())
            }
            KeyCode::Char('d') if self.active_tab == Tab::ResultsArtifacts => {
                if let Some(job) = self.current_job() {
                    let id = job.job_id.clone();
                    self.status_message = format!("Downloading saved files for {id}...");
                    return TuiCommand::DownloadArtifacts(id);
                }
                TuiCommand::None
            }
            _ => TuiCommand::None,
        }
    }
}
