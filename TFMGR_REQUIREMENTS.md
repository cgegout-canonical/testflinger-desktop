# Local Testflinger Manager (`tfmgr`) — Requirements & Build Prompt (v2)

## Part 0: How to Read This Document

- **Part 1** is the binding specification. Every "must" in it is a requirement.
- **Part 2** is the prompt to give to the builder. It refers back to Part 1 instead of repeating it.
- **Part 3** lists the milestones and what "done" means for each.
- **Appendix A** is the API reference, checked against the upstream server source.
- **Appendix B** lists open questions that need a human decision.

### Source of truth for the API

The Testflinger server source is the authority, not this document.

- Routes: `server/src/testflinger/api/v1.py` and `server/src/testflinger/oidc/api.py` in `canonical/testflinger`.
- Payload shapes: `server/src/testflinger/api/schemas.py`.
- Reference client behaviour: the `testflinger-cli` package in the same repository.

If this document and the source disagree, the source wins. The builder must never invent an endpoint, field, or status value. Appendix A was checked against the `main` branch on 2026-12-07. The API may have changed since then.

### Non-goals

- No hosted or multi-user deployment. The tool serves one local user.
- No agent-side features. Endpoints reserved for the `agent` role are out of scope.
- No replacement for `testflinger-cli`. The two tools must coexist on one machine.
- No Windows support in the first release. Linux is required, macOS is best effort.

---

## Part 1: Requirements Specification

### 1. Purpose & Scope

Build a local Rust application named `tfmgr`. It is a control plane for one or more Testflinger servers. The default server is `https://testflinger.canonical.com`.

It covers authentication, job authoring and submission, job lifecycle, live monitoring, results and artifacts, health visibility, secrets, and admin operations.

### 2. Functional Requirements

#### 2.1 Connection & Authentication

**Server profiles**

- Support multiple named server profiles, for example production, staging, and a local lab.
- Resolve the active server in this order: explicit flag, `TESTFLINGER_SERVER`, persisted config, then the default.
- Use `GET /v1/` to check reachability and read the server version.

**Authentication methods**

- **OIDC device flow.** Call `POST /oidc/auth-init`, then poll `POST /oidc/auth-poll/{request_id}`.
  - Show the verification URI and user code. Offer to open the browser.
  - Poll errors arrive as HTTP `400` with a JSON `error` field.
  - Handle `authorization_pending`, `slow_down` with its `Retry-After` header, `access_denied`, and `expired_token`.
  - The `/oidc` routes exist only when the server has OIDC configured. Treat `404` as "OIDC not available" and suggest client credentials.
  - Do not retry `auth-init` on `502`. That status means the identity provider failed.
- **Client credentials.** Call `POST /v1/oauth2/token` with HTTP Basic `client_id:secret_key`.
- **Refresh.** Call `POST /v1/oauth2/refresh` with the stored refresh token.

**Credential storage (single decision)**

- Store credentials in `~/.config/testflinger-cli/<safe_hostname>/auth.conf`.
- Format is INI, section `[AUTH]`, keys `client_id` and `refresh_token`, file mode `0600`.
- This gives read and write interoperability with `testflinger-cli`.
- Writes must be atomic: write a temp file in the same directory, set `0600`, then rename.
- Re-read the file before every refresh. Another process may have rotated the token.
- During OIDC polling, watch the file. If another process writes a valid token, adopt it and stop polling.
- OS keyring storage is out of scope. It would break interoperability.
- Access tokens stay in memory only. Never write them to disk or SQLite.

**Session management**

- Attach `Authorization: Bearer <jwt>` to authenticated requests.
- On `401`, refresh once and replay the request once. Never loop.
- Concurrent requests that hit `401` together must share one refresh call.
- Decode JWT claims locally for display only. Show `client_id`, role, and expiry.
- Known roles are `admin`, `manager`, `contributor`, `orchestrator`, and `agent`. Handle unknown roles without crashing.
- Treat a non-JSON `403` as a likely VPN or network gate. Show an actionable message.
- Provide `login`, `logout`, and `status` commands.
- `logout` deletes the local refresh token. Server-side revocation is admin-only, so `logout` does not call it.

#### 2.2 Job Creation

**Discovery**

- List queues with `GET /v1/agents/queues`.
- List images for a queue with `GET /v1/agents/images/{queue}`.
- List agents with `GET /v1/agents/data`. Filter locally by state, provision type, and queue.
- Show restricted queues with `GET /v1/restricted-queues`, so users see why a submission may be refused.

**Authoring and validation**

- Load job definitions from YAML files, JSON files, saved templates, or an interactive form.
- Validate locally before submission:
  - `job_queue` is present and non-empty.
  - The file parses as YAML or JSON.
  - Attachment paths exist and are readable.
  - Unknown top-level keys produce a warning, not an error.
- Support the fields in the server `Job` schema: `name`, `tags`, `job_queue`, `global_timeout`, `output_timeout`, `allocation_timeout`, `provision_data`, `firmware_update_data`, `test_data`, `allocate_data`, `reserve_data`, `job_status_webhook`, `job_priority`, `exclude_agents`, and `debug`.
- Show server `422` validation details per field.

**Submission and attachments**

- Submit with `POST /v1/job` and record the returned `job_id`.
- Upload attachments with `POST /v1/job/{job_id}/attachments`.
  - Stream the gzip tarball from disk. Do not buffer it in memory.
  - Show progress. Make the timeout configurable.
- Never retry `POST /v1/job` automatically after a timeout. It could create a duplicate job.

#### 2.3 Job Management

**Local job registry**

- Persist tracked jobs in SQLite. Store job ID, server, queue, local label, tags, creation time, last known state, agent name, and artifact directory.
- Allow tracking a job ID submitted by another tool or teammate.
- Allow discovering jobs by tag or state with `GET /v1/job/search`.

**Lifecycle actions**

- Show the submitted definition with `GET /v1/job/{job_id}`.
- Show queue position with `GET /v1/job/{job_id}/position`.
- Cancel with `POST /v1/job/{job_id}/action` and body `{"action": "cancel"}`.
- Clone, edit, and resubmit a previous job. Strip server-assigned fields first.
- List jobs on a queue with `GET /v1/queues/{queue}/jobs`.
- Filter tracked jobs by state, queue, agent, date range, and health.

#### 2.4 Job Monitoring

**Status**

- Poll `GET /v1/result/{job_id}/status`. It returns `job_state`, `job_state_changed_at`, and per-phase exit codes.
- Phases are `setup`, `provision`, `firmware_update`, `test`, `allocate`, `reserve`, and `cleanup`.
- Parse `job_state` as an open set. Keep unknown values as raw strings.
- Treat `cancelled`, `complete`, and `completed` as terminal. The server uses both spellings.
- Track elapsed time per phase and in total. Use `job_state_changed_at` when present, otherwise local observation time.

**Logs**

- Stream output and serial logs with `GET /v1/result/{job_id}/log/{output|serial}`.
- The response is organised by phase. Each phase has `last_fragment_number` and `log_data`.
- Keep a cursor per job, per log type, and per phase. Request `start_fragment = last + 1`.
- Never re-fetch a log from the start during normal operation.
- Support monitoring several jobs at once.

**Events and reservations**

- Show structured events from `GET /v1/events/job/{job_id}`.
- When a job enters `reserve`, show `device_info`, an SSH command hint, and a countdown to expiry.

**Polling policy**

- Default status interval is 5 seconds for active jobs and 30 seconds for waiting jobs.
- Default health interval is 60 seconds.
- Cap concurrent requests per server at 8.
- Stop polling a job once it reaches a terminal state and its final results are cached.
- Add jitter to every interval. All intervals are configurable.

#### 2.5 Results & Artifacts

**Results**

- Fetch full results with `GET /v1/result/{job_id}`.
- Cache completed results locally for offline viewing and for comparing two runs.
- Export results and logs as JSON, plain text, or a Markdown summary.

**Artifacts**

- Download with streaming `GET /v1/result/{job_id}/artifact` into `~/.local/share/tfmgr/artifacts/<job_id>/`.
- Write to a `.part` file, then rename when the stream completes.
- Integrity means: byte count matches `Content-Length` when sent, and the gzip stream decodes to the end.
- Record a SHA-256 of the archive in SQLite.
- Treat `404` as "no artifacts", not as an error.
- List archive contents without extracting.
- Extract safely:
  - Reject absolute paths and any `..` component.
  - Reject symlinks, hardlinks, and device nodes.
  - Enforce a configurable cap on total extracted size and on file count.
- Open text, log, and JSON artifacts in a viewer.

#### 2.6 Health Monitoring

**System health**

- **Server:** reachability, round-trip latency, token validity, and consecutive error count.
- **Agents:** counts by state, a list of offline agents, and their comments.
- **Queues:** available, busy, and offline agents per queue, plus jobs waiting and running.
- **Wait times:** percentiles from `GET /v1/queues/wait_times`.
- Warn when a queue has no available agent, or when its backlog grew over the last three snapshots.

**Per-job health**

Health is a pure function of observed state. It takes no I/O and is fully unit tested.

| Class | Rule |
|---|---|
| Passed | Terminal complete state and every executed phase exit code is `0`. |
| Failed | Any phase exit code is non-zero. |
| Cancelled | `job_state` is `cancelled`. |
| Degraded | Running or waiting, and at least one warning rule below is true. |
| Healthy | Running or waiting, and no warning rule is true. |
| Unknown | No status has been fetched yet, or the job is not found. |

Precedence when several match: Cancelled, Failed, Passed, Degraded, Healthy, Unknown.

Warning rules and default thresholds, all configurable:

| Rule | Default |
|---|---|
| Waiting in queue too long | 30 minutes |
| `provision` phase too long | 45 minutes |
| `firmware_update` phase too long | 30 minutes |
| `setup` or `cleanup` phase too long | 10 minutes |
| No new log fragment while in `test` | 15 minutes |
| Consecutive API errors for this job | 5 |

These defaults are starting guesses. They are not measured values. See Appendix B.

For a failed job, show the failing phase, its exit code, the last 40 log lines of that phase, and related events.

#### 2.7 Secrets & Admin

- **Secrets:** `PUT` and `DELETE /v1/secrets/{client_id}/{path}`.
  - Read the secret value from stdin or a hidden prompt. Never from a command-line argument.
  - Never store secret values in SQLite, logs, shell history hints, or templates.
- **Agent status:** `POST /v1/agents/data/{agent}` to set state and comment. Requires `admin` or `manager`.
- **Client permissions:** `GET`, `PUT`, and `DELETE /v1/client-permissions[/{client_id}]`. Requires `admin` or `manager`.
- **Role guards:** hide or disable actions the current role cannot perform. The server stays authoritative, so handle `403` anyway.
- **Confirmation:** destructive actions need a confirmation step, or `--yes` on the command line.

### 3. User Interfaces

#### 3.1 Command line

- Subcommands: `auth`, `server`, `queue`, `agent`, `job`, `secret`, `admin`, `health`, `tui`, and `web`.
- Every read command supports `--json` with a stable, documented shape.
- Human output goes to stdout. Logs and progress go to stderr.
- Exit codes:

| Code | Meaning |
|---|---|
| 0 | Success. For `job monitor`, the job passed. |
| 1 | General error. |
| 2 | Usage error. |
| 3 | Authentication or permission error. |
| 4 | Network or server error. |
| 10 | `job monitor`: the job failed. |
| 11 | `job monitor`: the job was cancelled. |

#### 3.2 Terminal UI

- Built with `ratatui` and `crossterm`.
- Tabs: Overview, Jobs, Live Monitor, Results & Artifacts, Admin & Secrets.
- State and rendering are separate. State updates are testable without a terminal.
- Restore the terminal on exit and on panic.

#### 3.3 Local web dashboard

- Built with `axum`. Static assets are embedded in the binary. No CDN.
- Live updates use Server-Sent Events.
- The same feature set as the terminal UI, plus forms for job creation and attachment upload.
- Security rules, all required:
  - Bind to `127.0.0.1` by default.
  - Generate a random session token at launch. Print a URL that contains it. Require it on every API call.
  - Reject requests whose `Host` or `Origin` header does not match the bound address.
  - Refuse a non-loopback `--host` unless `--allow-remote` is also passed. Print a clear warning.
  - Never return access tokens, refresh tokens, or secret values from any endpoint.

### 4. Non-Functional Requirements

**Toolchain**

- Stable Rust, Cargo workspace, `rust-version` pinned in the workspace manifest.
- MIT licensed, with a `LICENSE` file and `license = "MIT"` in every manifest.
- `Cargo.lock` is committed.
- TLS uses `rustls`. No OpenSSL dependency.

**Code quality**

- Zero compiler warnings and zero Clippy warnings.
- No `#[allow(...)]` or `#[expect(...)]`. See Appendix B if this proves too strict.
- No `unwrap()` or `expect()` outside tests.
- Libraries use `thiserror`. The binary uses `anyhow`.

**Resilience**

- Configurable connect and request timeouts.
- Retry with exponential backoff and jitter on `502`, `503`, `504`, and connection errors.
- Retry only idempotent requests: `GET`, `PUT`, and `DELETE`. Never auto-retry `POST`, except the token refresh.
- Bounded retry count and bounded maximum delay.
- Ctrl-C stops pollers, flushes pending writes, and exits cleanly.

**Persistence**

- SQLite under the XDG data directory, for example `~/.local/share/tfmgr/tfmgr.db`.
- Versioned, forward-only migrations.
- WAL mode and a busy timeout, because the TUI and the web server may run together.
- Tables cover server profiles, tracked jobs, cached results, phase timings, log cursors, artifact metadata, templates, and health snapshots.
- Health snapshots are pruned after a configurable retention period. Default is 30 days.

**Security**

- Redact tokens and secrets in `Debug` output and in logs.
- Credential files are `0600`. The database file is `0600`.
- Never log request bodies for the auth and secrets endpoints.

**Observability**

- Structured logging with `tracing`. Level set by `-v` flags or `TFMGR_LOG`.
- Logs go to stderr, or to a file when the TUI is running.

**Testing**

- Unit tests: auth state machine, `auth.conf` round trip, job validation, health classification, log cursor merging, and safe extraction.
- HTTP tests with `wiremock`: OIDC flow, `401` refresh and replay, concurrent refresh, job submission, log streaming, artifact download, retries, and error mapping.
- Storage tests: migrations from empty and from each earlier version.
- Web tests: routes, session token enforcement, and `Host` and `Origin` checks.
- TUI tests: state transitions and rendering to a test backend.
- No test may contact a real server.

---

## Part 2: Prompt to Create the Rust Application

```markdown
Create a local Rust application named `tfmgr` (MIT licensed). It manages
connections and workflows with Testflinger servers. The default server is
`https://testflinger.canonical.com`.

## Binding inputs
- The attached requirements document is binding. Part 1 lists every
  requirement. Part 3 lists the milestones. Appendix A lists the API.
- The upstream server source in `canonical/testflinger` is the authority for
  the API. Read `server/src/testflinger/api/v1.py`, `oidc/api.py`, and
  `api/schemas.py` before writing the client. If the document and the source
  disagree, follow the source and record the difference in `docs/DEVIATIONS.md`.
- Never invent an endpoint, field, or status value. If something is unclear,
  stop and ask, or record the assumption in `docs/DEVIATIONS.md`.

## Workspace layout
1. `crates/testflinger-api` — async HTTP client (`tokio`, `reqwest` with
   `rustls`). Typed requests and responses, auth, retries, redaction.
   No storage and no UI code.
2. `crates/tfmgr-core` — domain models, SQLite storage (`rusqlite`, bundled),
   job validation, safe artifact extraction, polling coordinator, and the pure
   health evaluator.
3. `crates/tfmgr-tui` — terminal UI (`ratatui`, `crossterm`).
4. `crates/tfmgr-web` — local dashboard (`axum`, SSE, embedded assets).
5. `crates/tfmgr-cli` — the `tfmgr` binary (`clap`).

Dependencies point one way: cli → tui and web → core → api.

## Working method
- Build in the milestone order from Part 3. Do not start a milestone before
  the previous one is green.
- After each milestone, run all four checks and fix every failure:
  1. `cargo fmt --all -- --check`
  2. `cargo build --workspace --all-targets`
  3. `cargo clippy --workspace --all-targets -- -D warnings`
  4. `cargo test --workspace`
- Commit after each green milestone with a clear message.
- Write tests in the same milestone as the code they cover.
- Tests must never contact a real server. Use `wiremock` and temp directories.

## Rules that are easy to get wrong
- Refresh on `401` once, replay once, and share one refresh across
  concurrent requests.
- Write `auth.conf` atomically with mode `0600`. Re-read it before a refresh.
- Never auto-retry `POST /v1/job` or attachment uploads.
- Treat `complete` and `completed` as the same terminal state. Keep unknown
  states as raw strings.
- Keep a log cursor per job, log type, and phase.
- The web dashboard requires the launch session token and validates `Host`
  and `Origin` on every request.
- Secret values come from stdin or a hidden prompt, and are never persisted.
- No `#[allow]`, no `#[expect]`, and no `unwrap()` outside tests.

## Final deliverables
- All four checks pass on a clean checkout.
- `README.md` with install, configuration, CLI examples, TUI keybindings,
  dashboard usage, exit codes, and security notes.
- `docs/DEVIATIONS.md` listing every place the build differs from the
  requirements, with the reason.
- A final report that lists each Part 1 section as done, partial, or not
  done. Do not claim a feature that has no test.
```

---

## Part 3: Milestones & Definition of Done

Each milestone ends with the four checks green and a commit.

| # | Milestone | Done when |
|---|---|---|
| 1 | Workspace skeleton | Five crates build. `LICENSE`, manifests, and CI-ready check script exist. |
| 2 | API client: auth | OIDC, client credentials, refresh, `401` replay, and `auth.conf` round trip pass against `wiremock`. |
| 3 | API client: everything else | Every endpoint in Appendix A has a typed method and a test. Retry rules are tested. |
| 4 | Core: storage and validation | Migrations, job registry, templates, and job validation are tested. |
| 5 | Core: polling and health | Poller, log cursors, health evaluator, and graceful shutdown are tested. |
| 6 | Core: artifacts | Streaming download, integrity check, listing, and safe extraction are tested. |
| 7 | CLI | Every subcommand works against `wiremock`. `--json` shapes and exit codes are tested. |
| 8 | TUI | All five tabs render to a test backend. Key actions are tested at the state level. |
| 9 | Web dashboard | All routes, SSE streams, and the three security checks are tested. |
| 10 | Docs and final audit | README is complete. The final report maps every Part 1 section to its tests. |

Milestones 8 and 9 are independent. They can be built in either order.

---

## Appendix A: API Reference (checked against upstream `main`, 2026-12-07)

Roles are abbreviated: A = admin, M = manager, C = contributor. "Any" means every authenticated role.

| Method & path | Purpose | Roles |
|---|---|---|
| `GET /v1/` | Server version | none |
| `POST /oidc/auth-init` | Start device flow | none |
| `POST /oidc/auth-poll/{request_id}` | Poll device flow | none |
| `POST /v1/oauth2/token` | Client credentials | Basic auth |
| `POST /v1/oauth2/refresh` | Refresh access token | refresh token |
| `POST /v1/job` | Submit job | see source |
| `GET /v1/job/{id}` | Job definition | see source |
| `POST /v1/job/{id}/attachments` | Upload attachments | see source |
| `GET /v1/job/{id}/position` | Queue position | A, M, C |
| `POST /v1/job/{id}/action` | Cancel | see source |
| `GET /v1/job/search` | Search by `tags`, `match`, `state` | A, M, C |
| `GET /v1/result/{id}/status` | State and phase exit codes | Any |
| `GET /v1/result/{id}` | Full results | see source |
| `GET /v1/result/{id}/log/{output\|serial}` | Incremental logs | A, M, C |
| `GET /v1/result/{id}/artifact` | Artifact tarball | A, M, C |
| `GET /v1/events/job/{id}` | Job events | Any |
| `GET /v1/agents/queues` | Queue list | see source |
| `GET /v1/agents/images/{queue}` | Images for a queue | see source |
| `GET /v1/agents/data` | All agents | A, M, C |
| `GET /v1/agents/data/{agent}` | One agent | see source |
| `POST /v1/agents/data/{agent}` | Set agent state | A, M |
| `GET /v1/queues/wait_times` | Wait time percentiles | A, M, C |
| `GET /v1/queues/{queue}/agents` | Agents on a queue | A, M, C |
| `GET /v1/queues/{queue}/jobs` | Jobs on a queue | A, M, C |
| `GET /v1/restricted-queues` | Restricted queues | A, M, C |
| `GET /v1/client-permissions[/{client_id}]` | Read permissions | A, M |
| `PUT /v1/client-permissions/{client_id}` | Write permissions | A, M |
| `DELETE /v1/client-permissions/{client_id}` | Delete permissions | see source |
| `PUT /v1/secrets/{client_id}/{path}` | Write secret | A, M, C |
| `DELETE /v1/secrets/{client_id}/{path}` | Delete secret | see source |

Rows marked "see source" were confirmed to exist. Their role list was not read during this review.

Also present upstream, and optional for a later release:

- `GET /v1/statistics/jobs/totals` and `GET /v1/statistics/jobs/daily`.
- `POST` and `DELETE /v1/restricted-queues/{queue}` for restricted-queue management.
- `POST /v1/oauth2/revoke`, admin only.
- A `/v2` route group is registered. Its content was not reviewed.

---

## Appendix B: Open Questions for the Owner

1. **Health thresholds.** The defaults in section 2.6 are guesses. Do you have real phase durations to base them on?
2. **Lint strictness.** A total ban on `#[allow]` can force awkward code. Keep the ban, or permit it with a written reason?
3. **Restricted-queue management.** Should admin scope include creating and deleting restricted queues?
4. **Statistics.** Should the Overview tab use the job statistics endpoints?
5. **macOS.** Is best effort enough, or is it a required platform?
6. **Access to upstream source.** Will the builder have network access to `canonical/testflinger`? If not, vendor the three source files into the prompt.
