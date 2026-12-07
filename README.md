# Testflinger Desktop (`tfmgr`)

`tfmgr` is a local Rust control plane for [Testflinger](https://ubuntu.com/docs/testflinger/latest/) servers (defaulting to `https://testflinger.canonical.com`). It combines a scriptable **CLI**, an interactive 5-tab **TUI** (`ratatui`), and a secure **Local Web Dashboard** (`axum` + Server-Sent Events) backed by **SQLite** persistence and full credential interoperability with `testflinger-cli`.

Licensed under the [MIT License](LICENSE).

---

## Zero-to-One Quick Tutorial

Follow these steps to go from a fresh clone to running, monitoring, and inspecting Testflinger jobs via CLI, TUI, and the local Web UI.

### Prerequisites

- Linux (macOS best-effort)
- Stable Rust toolchain (`rustc >= 1.85`, `cargo`)
- Network/VPN access to your Testflinger server (e.g., `https://testflinger.canonical.com`)

### Step 0: Clone & Build

```bash
git clone https://github.com/cgegout-canonical/testflinger-desktop.git
cd testflinger-desktop
cargo build --release --bin tfmgr
```

Optionally install `tfmgr` onto your `PATH`:

```bash
cargo install --path crates/tfmgr-cli
tfmgr --help
```

> All examples below use `tfmgr`. If you haven't installed it globally, substitute `./target/release/tfmgr` or `./target/debug/tfmgr`.

### Step 1: Connect & Authenticate

`tfmgr` resolves the active server in strict priority order:
1. `--server <URL>` flag
2. `TESTFLINGER_SERVER` environment variable
3. Active server profile saved in SQLite (`~/.local/share/tfmgr/tfmgr.db`)
4. Default: `https://testflinger.canonical.com`

Check server reachability (`GET /v1/`):

```bash
export TESTFLINGER_SERVER="https://testflinger.canonical.com"
tfmgr server version
```

If you already logged in with `testflinger-cli`, `tfmgr` automatically reuses `~/.config/testflinger-cli/<safe_hostname>/auth.conf`:

```bash
tfmgr auth status
```

Otherwise, log in with OIDC device flow (or `--client-id` for service credentials):

```bash
# OIDC device login (prints verification URI and code)
tfmgr auth login

# Or client credentials (reads secret from hidden prompt or --secret-stdin)
tfmgr auth login --client-id my-ci-client
```

To manage multiple servers (e.g., production and staging):

```bash
tfmgr server add prod https://testflinger.canonical.com --activate
tfmgr server add staging https://testflinger.staging.example.com
tfmgr server list
tfmgr server use prod
```

### Step 2: Check System, Queue & Agent Health

Before submitting a job, inspect server health, available queues, and waiting agents:

```bash
# Full system health (latency, auth, agent states, queue availability & backlog alerts)
tfmgr health system

# List waiting MAAS-provisioned Intel agents
tfmgr agent list --state waiting --provision-type maas --queue intel

# Inspect a specific queue and its images
tfmgr queue status mir-intel-noble
tfmgr queue images mir-intel-noble
tfmgr queue restricted
tfmgr queue wait-times mir-intel-noble
```

> Add `--json` to any read command for stable, machine-readable JSON output.

### Step 3: Create, Validate & Submit Your First Job

Create `my-first-job.yaml`:

```yaml
job_queue: mir-intel-noble
tags:
  - tutorial
provision_data:
  distro: noble
test_data:
  test_cmds: |
    ssh -t ubuntu@$DEVICE_IP lsb_release -a
```

Validate it locally (checks YAML/JSON syntax, required `job_queue`, unknown keys as warnings, and optional attachment readability), then submit:

```bash
tfmgr job validate my-first-job.yaml
tfmgr job submit my-first-job.yaml --label "first-run"
```

You can also save reusable templates and upload attachment tarballs:

```bash
tfmgr job template save noble-smoke my-first-job.yaml --description "Ubuntu Noble smoke check"
tfmgr job submit my-first-job.yaml --attachment ./payload.tar.gz --attachment-timeout 300
```

### Step 4: Monitor Live Logs & Manage Jobs

Track and monitor the job until it reaches a terminal state (`complete`, `completed`, or `cancelled`):

```bash
# Stream incremental stdout (add --serial for serial console logs)
tfmgr job monitor <JOB_ID> --serial

# Check queue position while waiting
tfmgr job position <JOB_ID>

# Inspect tracked jobs or search remote jobs by tag/state
tfmgr job list
tfmgr job search --tag tutorial --match all --state active

# Cancel or clone & resubmit a job
tfmgr job cancel <JOB_ID> --yes
tfmgr job resubmit <JOB_ID> --label "retry"
```

`tfmgr job monitor` returns script-friendly exit codes: `0` (passed), `10` (failed), `11` (cancelled).

### Step 5: Inspect Results, Failure Triage & Artifacts

```bash
# Evaluate per-job health (and 40-line failure triage if failed)
tfmgr health job <JOB_ID>

# Export results as text, JSON, or Markdown
tfmgr job results <JOB_ID> --format markdown --save report.md

# Download, inspect, and safely extract artifacts
tfmgr job artifacts <JOB_ID> --download --list --extract ./job-artifacts

# View structured job events
tfmgr job events <JOB_ID>
```

### Step 6: Launch the Interactive TUI

```bash
tfmgr tui
```

| Key | Action |
|---|---|
| `1`–`5`, `Tab`, `Shift+Tab` | Switch tabs: `Home & Health`, `My Jobs`, `Live Monitor`, `Results & Files`, `Secrets & Access` |
| `n` | Open the guided New Test Job form (no YAML/JSON needed) |
| `j` / `k` or `↓` / `↑` | Select job (My Jobs tab) or scroll logs/panels |
| `Enter` | Open Results & Files for the selected job |
| `r` | Refresh health, tracked jobs, and permissions |
| `c` | Cancel selected job (prompts `y`/`N` confirmation) |
| `s` | Toggle serial logs in Live Monitor |
| `d` | Download artifacts in Results & Files |
| `?` | Open built-in Quick Guide |
| `q` or `Ctrl+C` | Quit and cleanly restore terminal |

### Step 7: Launch the Local Web Dashboard

```bash
tfmgr web --host 127.0.0.1 --port 8181
```

At startup, `tfmgr web` prints a tokenized local URL to stderr:

```text
tfmgr web dashboard listening at http://127.0.0.1:8181/?token=<64-hex-session-token>
```

Open that URL in your browser to use:
- **Overview & Health** — plain-English status cards, searchable available device queues with one-click **Use This Device**, and offline notices
- **+ New Test Job** — guided parameter form with clear explanations for every option, starter presets, optional SSH reservation, and file upload (no YAML/JSON!)
- **My Jobs** — tracked jobs with plain-English stage pills and one-click Results/Cancel
- **Live Monitor** — real-time Server-Sent Events stream
- **Results & Files** — visual step-by-step Pass/Fail cards, SSH hint, and downloadable file list
- **Settings** — AI Model Settings (OpenAI-compatible endpoint, model, reasoning effort, session-memory API key) + Secrets & Permissions
- **Agents & MCP** — interactive setup guide for connecting **Antigravity (`agy`)**, **Codex**, **Claude Code**, and **OpenCode** via skills and `tfmgr mcp`

> **Customizing the Web UI design:** The self-contained HTML, CSS, and JS live in [`crates/tfmgr-web/src/assets.rs`](crates/tfmgr-web/src/assets.rs), and the REST/SSE routes live in [`crates/tfmgr-web/src/server.rs`](crates/tfmgr-web/src/server.rs). Edit `assets.rs`, rebuild (`cargo build --bin tfmgr`), and restart `tfmgr web`.

### Step 8: Secrets & Admin Operations

```bash
# Write a secret (value read from hidden prompt or --stdin; never a CLI argument)
printf '%s\n' "my-secret" | tfmgr secret write my-app/api-key --stdin --expire-after 3600
tfmgr secret delete my-app/api-key --yes

# Admin / Manager operations (role-gated)
tfmgr agent set-status dawson-002 offline --comment "PSU replacement" --yes
tfmgr admin permissions list
tfmgr admin permissions get ci-bot
tfmgr admin permissions set ci-bot --role manager
tfmgr admin permissions delete ci-bot --yes
```

---

## Using `tfmgr` with Local Code Agents (agy, Codex, Claude Code)

This repository ships ready-to-use agent skills under [`.agents/skills/`](.agents/skills/) using the standard `SKILL.md` format supported by **Antigravity (`agy`)**, **OpenAI Codex**, and **Claude Code**:

| Skill | Purpose |
|---|---|
| [`tfmgr-auth-and-health`](.agents/skills/tfmgr-auth-and-health/SKILL.md) | Server profiles, OIDC/credential auth, reachability, system/queue/agent health checks |
| [`tfmgr-jobs`](.agents/skills/tfmgr-jobs/SKILL.md) | Job discovery, YAML validation, submission, attachments, tracking, monitoring, cancel/resubmit |
| [`tfmgr-results-artifacts`](.agents/skills/tfmgr-results-artifacts/SKILL.md) | Results export (JSON/text/Markdown), failure triage, streaming artifact download & safe extraction |
| [`tfmgr-admin-secrets`](.agents/skills/tfmgr-admin-secrets/SKILL.md) | Stdin-only secrets management, agent state updates, and client permissions |
| [`tfmgr-ui`](.agents/skills/tfmgr-ui/SKILL.md) | Running and customizing the `tfmgr tui` terminal UI and `tfmgr web` local dashboard |

### Connecting the Local MCP Server (`tfmgr mcp`)

`tfmgr mcp` runs a local stdio Model Context Protocol (MCP) server exposing read-safe Testflinger tools (`testflinger_server_version`, `testflinger_system_health`, `testflinger_list_queues`, `testflinger_list_tracked_jobs`, `testflinger_job_health`, `testflinger_job_results`):

- **Codex**: `codex mcp add tfmgr -- tfmgr mcp`
- **Claude Code**: `claude mcp add tfmgr -- tfmgr mcp`
- **Antigravity (`agy`)**: add `"tfmgr": { "command": "tfmgr", "args": ["mcp"] }` to `~/.gemini/antigravity-cli/mcp_config.json`
- **OpenCode**: add `"tfmgr": { "type": "local", "command": ["tfmgr", "mcp"], "enabled": true }` under `"mcp"` in `opencode.json`

### Installing Skills Globally for Your Agent

- **Antigravity (`agy`) & Codex** (reads `~/.agents/skills/` and project `.agents/skills/`):
  ```bash
  mkdir -p ~/.agents/skills
  ln -s "$(pwd)/.agents/skills/"tfmgr-* ~/.agents/skills/
  ```
- **Claude Code** (reads `~/.claude/skills/` and project `.claude/skills/`):
  ```bash
  mkdir -p ~/.claude/skills
  ln -s "$(pwd)/.agents/skills/"tfmgr-* ~/.claude/skills/
  ```

---

## Workspace Architecture

```text
crates/
  testflinger-api   Async HTTP client (tokio + reqwest/rustls), auth, 401 single-flight refresh, retries
  tfmgr-core        SQLite storage (WAL + migrations), job validation, pure health evaluator, poller, artifacts
  tfmgr-tui         Interactive 5-tab ratatui TUI (separated pure state + renderer)
  tfmgr-web         Local axum web dashboard (SSE, embedded assets, Host/Origin/token security)
  tfmgr-cli         Main `tfmgr` binary (clap)
```

Dependencies point strictly one way: `tfmgr-cli` → `tfmgr-tui` & `tfmgr-web` → `tfmgr-core` → `testflinger-api`.

## Exit Codes

| Code | Meaning |
|---|---|
| `0` | Success (or `job monitor`: job passed) |
| `1` | General error |
| `2` | Usage error |
| `3` | Authentication or permission error |
| `4` | Network or server error |
| `10` | `job monitor`: job failed |
| `11` | `job monitor`: job was cancelled |

## Security Guarantees

- **Zero disk persistence for access tokens & secrets**: Access tokens stay in memory only; secret values are never written to SQLite, logs, or templates.
- **Strict file permissions**: `auth.conf` (atomic write) and `tfmgr.db` (SQLite WAL mode) are created with mode `0600`.
- **Web dashboard hardening**: Binds to `127.0.0.1` by default (refuses non-loopback without `--allow-remote`), requires a random 256-bit launch session token on all `/api/*` routes, validates `Host` and `Origin` headers, and never returns tokens or secrets.
- **Safe artifact extraction**: Rejects absolute paths, `..` traversal, symlinks, hardlinks, device nodes, and enforces total size and file-count limits.

## Development & Verification

Run all four quality gates locally:

```bash
./scripts/check.sh
```

This runs `cargo fmt --all -- --check`, `cargo build --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`. See [`docs/DEVIATIONS.md`](docs/DEVIATIONS.md) for upstream API verification notes.
