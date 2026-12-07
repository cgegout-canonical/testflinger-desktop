# Local Testflinger Manager (Rust) — Requirements & Prompt Proposal

## Part 1: Requirements Specification

### 1. Purpose & Scope

Build a local Rust application that acts as a complete control plane for interacting with one or more Testflinger servers (defaulting to `https://testflinger.canonical.com`). It manages authentication, job authoring and submission, job lifecycle management, live job monitoring, results and artifact retrieval, and both system-wide and per-job health visibility.

---

### 2. Core Functional Requirements

#### 2.1 Connection & Authentication
- **Server profiles & configuration**
  - Support multiple named server profiles (e.g., production `https://testflinger.canonical.com`, staging, local lab).
  - Resolve the active server in priority order: explicit flag/selection → `TESTFLINGER_SERVER` environment variable → persisted user config → default `https://testflinger.canonical.com`.
- **Authentication methods** (matching Testflinger's auth protocol)
  - **OIDC Device Authorization Flow** (`POST /oidc/auth-init`, `POST /oidc/auth-poll/{request_id}`): display verification URI and user code, optionally open the browser, handle `authorization_pending`, `slow_down` (respecting `Retry-After`), `access_denied`, and `expired_token`.
  - **Client Credentials** (`POST /v1/oauth2/token` with HTTP Basic `client_id:secret_key`) for non-interactive/CI or service-account workflows.
  - **Refresh Token Persistence & Rotation** (`POST /v1/oauth2/refresh`): persist refresh tokens per server under XDG config directories (`~/.config/<app>/<server>/`) with restrictive file permissions (`0600`), or optionally OS keyring.
- **Session management**
  - Attach `Authorization: Bearer <jwt>` automatically to authenticated requests.
  - Transparently intercept `401 Unauthorized`, refresh the access token once, and replay the request without looping.
  - Decode JWT claims locally (for UI/display only—server remains authoritative) to display `client_id`, role (`admin`, `manager`, `contributor`, `orchestrator`, `agent`), and token expiration.
  - Detect non-JSON `403 Forbidden` responses as likely VPN/network-gate errors and surface an actionable message.
  - Support explicit `login`, `logout` (clearing stored refresh tokens), and `whoami` / auth status checks.

#### 2.2 Job Creation
- **Discovery before authoring**
  - Query available queues (`GET /v1/agents/queues`), available images per queue (`GET /v1/agents/images/{queue}`), and agents (`GET /v1/agents/data`) with filtering by status, provision type (e.g., `maas`, `noprovision`, etc.), and queue name.
- **Job authoring & validation**
  - Load job definitions from YAML or JSON files, reusable local templates, or interactive/form-based creation.
  - Validate job definitions locally before submission (required `job_queue`, valid YAML/JSON syntax, attachment paths exist) and surface server `422 Unprocessable Entity` schema validation details clearly per field.
  - Support optional job fields: `provision_data`, `firmware_update_data`, `test_data`, `reserve_data`, `allocate_data`, `global_timeout`, `output_timeout`, `job_priority`, and `tags`.
- **Submission & attachments**
  - Submit jobs via `POST /v1/job` and capture the returned `job_id` (UUID).
  - Support uploading job attachments via `POST /v1/job/{job_id}/attachments` (multipart gzip/tarball streaming with progress and configurable timeouts).

#### 2.3 Job Management
- **Local job registry / history**
  - Persist submitted and tracked jobs locally (job ID, server, queue, local label/tags, creation timestamp, last known state, agent name, local artifact directory) so users can manage jobs across restarts.
  - Allow importing/tracking external job IDs submitted by other tools or teammates.
- **Lifecycle actions**
  - Inspect full submitted job definition (`GET /v1/job/{job_id}`).
  - Check queue position (`GET /v1/job/{job_id}/position`) while waiting.
  - Cancel running or queued jobs (`POST /v1/job/{job_id}/action` with `{"action": "cancel"}`).
  - Clone, edit, and resubmit a previous job.
  - List active/queued jobs on a given queue (`GET /v1/queues/{queue}/jobs`).
  - Filter and search tracked jobs by state, queue, agent, date range, or health status.

#### 2.4 Job Monitoring
- **Live phase & status tracking**
  - Poll job status via `GET /v1/result/{job_id}/status` covering all Testflinger phases: `setup`, `provision`, `firmware_update`, `test`, `allocate`, `reserve`, and `cleanup`, plus overall `job_state` (`waiting`, `setup`, `provision`, `test`, `reserve`, `cleanup`, `complete`, `cancelled`, etc.).
  - Track elapsed time per phase and total runtime.
- **Incremental log streaming**
  - Stream both standard output and serial logs incrementally using `GET /v1/result/{job_id}/log/{output|serial}` with `start_fragment`, optional `phase`, and `start_timestamp` so logs are never re-fetched from scratch.
  - Support monitoring multiple jobs concurrently.
- **Structured events & reservations**
  - Fetch and display structured job events (`GET /v1/events/job/{job_id}`: `event_name`, `timestamp`, `phase`, `exit_code`, `message`, `detail`).
  - When a job enters `reserve`, surface `device_info` (`agent_name`, `device_ip`), SSH connection command hint, and reservation expiration countdown.

#### 2.5 Job Results & Artifacts
- **Results retrieval & inspection**
  - Fetch full job results via `GET /v1/result/{job_id}` including per-phase exit codes (`setup_status`, `provision_status`, `test_status`, `cleanup_status`, etc.), per-phase outputs, serial logs, and `device_info`.
  - Cache completed job results locally for offline inspection and comparison between runs.
  - Export results/logs as raw JSON, plain text, or Markdown summary.
- **Artifacts management**
  - Download job artifact tarballs via streaming `GET /v1/result/{job_id}/artifact` to a configurable local directory (e.g., `~/.local/share/<app>/artifacts/<job_id>/`).
  - Verify download integrity, handle `404` gracefully when a job produced no artifacts, and avoid loading large archives into memory.
  - List archive contents, optionally extract safely (preventing path traversal / zip-slip), and open/view text/log/JSON artifacts directly.

#### 2.6 Health Monitoring (System & Per-Job)
- **System / Fleet Health**
  - **Server connectivity & API health**: reachability, round-trip latency, auth token validity, and consecutive error tracking.
  - **Agent fleet health** (`GET /v1/agents/data`, `GET /v1/agents/data/{agent_name}`): aggregate counts of agents by state (`waiting`, `provision`, `test`, `reserve`, `offline`, etc.), identify offline/unhealthy agents, and show agent comments/reasons.
  - **Queue health** (`GET /v1/queues/{queue}/agents`, `GET /v1/queues/{queue}/jobs`): available vs. busy vs. offline agents per queue, queue depth (jobs waiting vs. running), and warning indicators when a queue has 0 available agents or a growing backlog.
- **Per-Job Health**
  - Compute a clear health classification for every tracked job:
    - **Healthy / Running**: progressing normally within expected phase durations.
    - **Passed**: `job_state == "complete"` and all executed phase exit codes are `0`.
    - **Degraded / Warning**: stuck in `waiting` beyond a threshold, phase duration exceeding expected threshold (e.g., slow provisioning), repeated transient API errors, or non-fatal warnings in events.
    - **Failed**: any phase returned a non-zero exit code, provisioning failed, or job timed out.
    - **Cancelled**: explicitly cancelled before completion.
  - Highlight the failing phase, exit code, last relevant log lines, and structured error events to speed up triage.

---

### 3. Non-Functional Requirements

- **Language & Toolchain**: Rust (stable) and Cargo workspace; MIT licensed (`LICENSE` + `license = "MIT"` in `Cargo.toml`).
- **Code Quality**:
  - Zero compiler warnings and zero Clippy warnings (`cargo clippy --workspace --all-targets -- -D warnings`) without `#[allow(...)]` suppressions.
  - Formatted with `cargo fmt --all -- --check`.
  - Modular architecture separating the Testflinger API client, domain models, local state/storage, health evaluator, and user interface.
- **Resilience & Networking**:
  - Async HTTP client (`reqwest` + `tokio`) with configurable request timeouts.
  - Retry with exponential backoff on transient failures (`502`, `503`, `504`, connection resets) with bounded max backoff.
  - Graceful shutdown (Ctrl-C) that cleans up background pollers without corrupting local state.
- **Security**:
  - Never log access tokens, refresh tokens, or secret keys (redact in `Debug` implementations and logs).
  - Restrictive permissions (`0600`) on stored credential files.
  - Safe archive extraction for downloaded artifacts (reject `..` and absolute paths).
- **Testing & Verification**:
  - Unit tests for auth state machine, job validation, health classification, log fragment merging, and safe artifact extraction.
  - HTTP integration tests using a local mock server (e.g., `wiremock`) covering OIDC flow, 401 refresh-and-replay, job submission, log streaming, artifact download, and error handling.
  - All checks passing: `cargo fmt --all -- --check`, `cargo build --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

---

### 4. Architecture & Design Decisions

#### Locked-in Decisions
1. **User Interfaces**:
   - **Interactive TUI** (`ratatui` + `crossterm`) for keyboard-driven live monitoring, log streaming, job creation/management, secrets/admin controls, and health views directly in the terminal.
   - **Local Web Dashboard** (`axum` bound to `127.0.0.1` by default, with live updates via SSE and embedded static assets so it ships as a single binary) for visual system/queue/agent health, job creation forms, live log viewers, artifact browsing/downloading, secrets, and admin controls.
   - **CLI Entrypoint** (`clap`) providing subcommands for launching `tui` and `web` as well as scriptable operations (`auth`, `server`, `queue`, `agent`, `job`, `secret`, `admin`, `health`).
2. **Local Persistence**:
   - **SQLite** (stored under XDG data dir, e.g., `~/.local/share/tfmgr/tfmgr.db`) with schema migrations for tracked jobs, cached results, phase timings, artifact metadata, job templates, server profiles, and periodic system health snapshots.
3. **Credential Interoperability**:
   - **Reuse** `~/.config/testflinger-cli/<server_safe_hostname>/auth.conf` (INI format `[AUTH]` with `client_id` and `refresh_token`, `0600` permissions) for full read/write interoperability with `testflinger-cli`, including cross-process refresh-token monitoring during OIDC device login.
4. **Full Operational Scope**:
   - Include **all** user and admin capabilities: job lifecycle, attachments, reservations, incremental logs, events, results & artifacts, system & per-job health, **secrets management** (`PUT/DELETE /v1/secrets/{client_id}/{path}`), **agent status management** (`POST /v1/agents/data/{agent}`), and **client permissions management** (`GET/PUT/DELETE /v1/client-permissions[/{client_id}]`), with role-aware UI/CLI guards based on JWT claims (`admin`, `manager`, `contributor`, `orchestrator`, `agent`).

---

## Part 2: Proposed Prompt to Create the Rust Application

> All four design decisions are locked in: interactive TUI + local Web Dashboard, SQLite persistence, `testflinger-cli` auth reuse, and full user + secrets + admin scope.

```markdown
Create a local Rust application named `tfmgr` (MIT licensed) that manages connections and workflows with a Testflinger server (defaulting to `https://testflinger.canonical.com`, overridable via `TESTFLINGER_SERVER`, config file, or CLI flag).

### Architecture
Organize the project as a Cargo workspace with clear separation of concerns:
1. `crates/testflinger-api`: Async Rust HTTP client (`tokio` + `reqwest`) implementing the Testflinger REST API:
   - Authentication: OIDC device flow (`/oidc/auth-init`, `/oidc/auth-poll/{request_id}`), client credentials (`/v1/oauth2/token`), refresh token (`/v1/oauth2/refresh`), automatic single retry on `401 Unauthorized`, full read/write reuse of `~/.config/testflinger-cli/<safe_hostname>/auth.conf` (`0600`, INI `[AUTH]` `client_id` + `refresh_token`) including cross-process refresh-token detection during OIDC polling, JWT claim decoding (non-verifying) for role/client display, and VPN/non-JSON `403` detection.
   - Discovery & health: `/v1/agents/data`, `/v1/agents/data/{agent}`, `/v1/agents/queues`, `/v1/agents/images/{queue}`, `/v1/queues/{queue}/agents`, `/v1/queues/{queue}/jobs`.
   - Jobs: `POST /v1/job`, `POST /v1/job/{id}/attachments`, `GET /v1/job/{id}`, `GET /v1/job/{id}/position`, `POST /v1/job/{id}/action` (cancel).
   - Monitoring & results: `GET /v1/result/{id}/status`, `GET /v1/result/{id}`, `GET /v1/result/{id}/log/{output|serial}` (incremental `start_fragment` + `phase` + `start_timestamp`), `GET /v1/events/job/{id}`, and streaming `GET /v1/result/{id}/artifact`.
   - Secrets & admin: `PUT/DELETE /v1/secrets/{client_id}/{path}`, `POST /v1/agents/data/{agent}` (set agent state & comment), and `GET/PUT/DELETE /v1/client-permissions[/{client_id}]`, with client-side role checks (`admin`/`manager`) matching server enforcement.
   - Exponential backoff retries on `502`/`503`/`504` and transient network errors; redact all tokens/secrets in `Debug` and logs.
2. `crates/tfmgr-core`: Domain logic, SQLite persistence (`rusqlite` with bundled SQLite and versioned migrations under XDG data dir) for server profiles, job history, templates, cached results, artifact metadata, and system health snapshots; YAML/JSON job validation; safe artifact extraction (preventing path traversal); background job/health polling coordinator; and health evaluation:
   - System health: server reachability & latency, auth status & role, agent fleet breakdown (waiting/busy/offline), and per-queue availability & backlog alerts.
   - Per-job health: Healthy, Passed, Degraded/Warning (long queue wait or slow phase), Failed (non-zero phase exit code + failing phase/log excerpt), and Cancelled.
3. `crates/tfmgr-tui`: Interactive terminal UI (`ratatui` + `crossterm`) with keyboard navigation and live updates:
   - Overview/Health tab (server status, auth/role info, agent fleet summary, queue availability & backlog).
   - Jobs tab (tracked jobs list with health badges, status/phase, elapsed time, cancel/resubmit actions, and job creation modal/editor).
   - Live Monitor tab (incremental stdout & serial log streaming, phase timeline, events, reservation `device_ip` + countdown).
   - Results & Artifacts tab (per-phase exit codes, outputs, artifact download/list/extract).
   - Admin & Secrets tab (agent state management, client permissions viewer/editor, secret write/delete when authorized).
4. `crates/tfmgr-web`: Local web dashboard (`axum`, bound to `127.0.0.1` on a configurable port, serving embedded self-contained HTML/CSS/JS with no external CDN dependency):
   - REST + Server-Sent Events (SSE) API backed by `tfmgr-core` for real-time job status, log streaming, and health updates.
   - Views for Auth/Server connection (including OIDC device code display), System/Queue/Agent Health, Job Creation (YAML editor + queue/image picker + attachment upload), Job List & Management (filter, inspect, cancel, resubmit), Live Job Monitor (stdout/serial logs & events), Results & Artifact browser/downloader, and Secrets & Admin management.
5. `crates/tfmgr-cli`: Main binary (`clap`) uniting the workspace:
   - `tfmgr tui` — launch the interactive TUI
   - `tfmgr web [--host 127.0.0.1] [--port 8080]` — start the local web dashboard
   - Scriptable subcommands: `auth (login|logout|status)`, `server (list|add|use)`, `queue (list|status|images)`, `agent (list|show|set-status)`, `job (create|submit|list|show|cancel|resubmit|monitor|results|artifacts)`, `secret (write|delete)`, `admin permissions (list|get|set|delete)`, and `health (system|job|overview)`.

### Engineering & Verification Standards
- Include a full MIT `LICENSE` file and `license = "MIT"` in all `Cargo.toml` manifests.
- Write idiomatic, readable Rust with explicit error handling (`thiserror` for libraries, `anyhow` for the binary) and zero `#[allow(...)]` or `#[expect(...)]` warning suppressions.
- Add thorough unit tests and `wiremock`-based HTTP integration tests covering auth flows (including `testflinger-cli` `auth.conf` read/write compatibility), 401 refresh-and-replay, SQLite persistence & migrations, job submission, incremental log polling, artifact download & safe extraction, secrets & admin endpoints, system/job health classification, and `axum` web API routes.
- Verify everything passes cleanly before finishing:
  1. `cargo fmt --all -- --check`
  2. `cargo build --workspace --all-targets`
  3. `cargo clippy --workspace --all-targets -- -D warnings`
  4. `cargo test --workspace`
- Include a `README.md` with setup, configuration, TUI keybindings, local web dashboard usage, and example workflows.
```
