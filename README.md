# tfmgr — Local Testflinger Manager

`tfmgr` is a local Rust control plane for interacting with one or more [Testflinger](https://ubuntu.com/docs/testflinger/latest/) servers (defaulting to `https://testflinger.canonical.com`). It provides a scriptable CLI, an interactive 5-tab terminal UI (`ratatui`), and a local web dashboard (`axum` + Server-Sent Events), backed by SQLite persistence and full credential interoperability with `testflinger-cli`.

Licensed under the [MIT License](LICENSE).

## Workspace Layout

```text
crates/
  testflinger-api   Async Rust HTTP client (tokio + reqwest/rustls), auth, retries
  tfmgr-core        SQLite storage & migrations, job validation, health evaluator, poller, artifacts
  tfmgr-tui         Interactive 5-tab terminal UI (ratatui + crossterm)
  tfmgr-web         Local web dashboard (axum + SSE + embedded HTML/CSS/JS)
  tfmgr-cli         Main `tfmgr` binary (clap)
```

Dependencies point one way: `tfmgr-cli` → `tfmgr-tui` & `tfmgr-web` → `tfmgr-core` → `testflinger-api`.

## Installation & Build

Requires stable Rust (`>= 1.85`, pinned via `rust-version` in `Cargo.toml`). TLS uses `rustls` with no OpenSSL dependency.

```bash
cargo build --release --bin tfmgr
./target/release/tfmgr --help
```

To run the full verification suite:

```bash
./scripts/check.sh
```

## Configuration & Server Resolution

Active server resolution follows strict priority order:
1. `--server <URL>` CLI flag
2. `TESTFLINGER_SERVER` environment variable
3. Active server profile stored in SQLite (`~/.local/share/tfmgr/tfmgr.db`)
4. Default: `https://testflinger.canonical.com`

Credentials are read from and atomically written (`0600`) to `~/.config/testflinger-cli/<safe_hostname>/auth.conf` in INI format (`[AUTH]` with `client_id` and `refresh_token`), allowing seamless coexistence with `testflinger-cli`.

## CLI Examples

Every read command supports `--json` for machine-readable output. Human output goes to stdout; logs and progress go to stderr.

```bash
# Authentication (OIDC device flow by default, or client credentials)
tfmgr auth login
tfmgr auth login --client-id my-ci-client
tfmgr auth status --json
tfmgr auth logout

# Server profiles & reachability
tfmgr server add staging https://testflinger.staging.example.com --activate
tfmgr server list
tfmgr server use staging
tfmgr server version

# Queues & agents
tfmgr queue list
tfmgr queue status mir-intel-noble
tfmgr queue images mir-intel-noble
tfmgr queue restricted
tfmgr queue wait-times mir-intel-noble
tfmgr agent list --state waiting --provision-type maas --queue intel
tfmgr agent show dawson-002
tfmgr agent set-status dawson-002 offline --comment "maintenance" --yes

# Jobs: validate, submit, manage, monitor, results, artifacts, templates
tfmgr job validate test-job.yaml
tfmgr job submit test-job.yaml --label smoke
tfmgr job list --queue mir-intel-noble
tfmgr job track <JOB_ID>
tfmgr job search --tag smoke --match all --state active
tfmgr job show <JOB_ID>
tfmgr job position <JOB_ID>
tfmgr job monitor <JOB_ID> --serial
tfmgr job results <JOB_ID> --format markdown --save report.md
tfmgr job artifacts <JOB_ID> --download --list --extract ./out
tfmgr job events <JOB_ID>
tfmgr job cancel <JOB_ID> --yes
tfmgr job resubmit <JOB_ID>
tfmgr job template save noble-check test-job.yaml --description "Ubuntu Noble check"

# Health
tfmgr health system --json
tfmgr health job <JOB_ID>
tfmgr health overview

# Secrets (reads value from stdin or hidden prompt; never CLI args)
tfmgr secret write my-app/token --expire-after 3600
tfmgr secret delete my-app/token --yes

# Admin (client permissions)
tfmgr admin permissions list
tfmgr admin permissions get my-ci-client
tfmgr admin permissions set my-ci-client --role manager
tfmgr admin permissions delete my-ci-client --yes
```

## Interactive TUI

Launch with:

```bash
tfmgr tui
```

### Keybindings

| Key | Action |
|---|---|
| `1`–`5`, `Tab`, `Shift+Tab` | Switch tabs (`Overview`, `Jobs`, `Live Monitor`, `Results & Artifacts`, `Admin & Secrets`) |
| `j` / `k` or `↓` / `↑` | Select job (in Jobs tab) or scroll content |
| `r` | Refresh system health, jobs, and permissions |
| `c` | Cancel selected job (prompts `y`/`N` confirmation) |
| `s` | Toggle serial log stream in Live Monitor |
| `d` | Download artifacts for selected job in Results & Artifacts |
| `q` or `Ctrl+C` | Quit and restore terminal |

## Local Web Dashboard

Launch with:

```bash
tfmgr web --host 127.0.0.1 --port 8080
```

At startup, `tfmgr web` prints a URL containing a randomly generated 256-bit session token:

```text
tfmgr web dashboard listening at http://127.0.0.1:8080/?token=<session-token>
```

Binding to a non-loopback `--host` is refused unless `--allow-remote` is explicitly passed (with a warning).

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

## Security Notes

- Access tokens remain in memory only and are never written to disk or SQLite.
- `auth.conf` is written atomically with mode `0600`; the SQLite database is also set to mode `0600` (WAL mode + busy timeout).
- Tokens and secrets are wrapped in `SecretString` (redacted in `Debug` and `Display`) and never logged.
- Secret values are read from stdin or a hidden prompt, never CLI arguments, and are never persisted locally.
- The local web dashboard enforces `Host` and `Origin` header validation, requires the launch session token on all `/api/*` requests, and never returns access tokens, refresh tokens, or secret values.
- Artifact extraction rejects absolute paths, `..` traversal, symlinks, hardlinks, device nodes, and enforces total extracted byte and file count limits.
