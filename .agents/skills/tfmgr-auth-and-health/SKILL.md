---
name: tfmgr-auth-and-health
description: Use when authenticating with a Testflinger server, switching server profiles, checking server reachability/version, or inspecting Testflinger system, queue, and agent fleet health using `tfmgr`.
---

# tfmgr Authentication & Health

Use `tfmgr` (prefer `--json` for structured parsing) to manage Testflinger connections, credentials, and fleet health.

## Server Resolution Priority
1. `--server <URL>`
2. `TESTFLINGER_SERVER` environment variable
3. Active SQLite profile (`tfmgr server use <name>`)
4. Default: `https://testflinger.canonical.com`

## Authentication
`tfmgr` reuses `~/.config/testflinger-cli/<safe_hostname>/auth.conf` (`0600`) for full interoperability with `testflinger-cli`.

```bash
# Check current auth state without prompting
tfmgr auth status --json

# Check server reachability and version (GET /v1/)
tfmgr server version --json

# OIDC device login (interactive: prints verification URI + user code to stderr; ask user to complete in browser)
tfmgr auth login

# Client credentials login (never pass secret as CLI arg; pipe via stdin or prompt)
tfmgr auth login --client-id <CLIENT_ID> --secret-stdin

# Log out (deletes local refresh token)
tfmgr auth logout
```

## Server Profiles
```bash
tfmgr server add prod https://testflinger.canonical.com --activate
tfmgr server add staging https://testflinger.staging.example.com
tfmgr server list --json
tfmgr server use prod
```

## System, Queue & Agent Health
```bash
# Full system health snapshot (reachability, latency, agent breakdown, queue warnings)
tfmgr health system --json

# Combined system health + locally tracked jobs
tfmgr health overview --json

# Discover queues, restricted queues, wait-time percentiles, and available agents
tfmgr queue list --json
tfmgr queue status <QUEUE> --json
tfmgr queue images <QUEUE> --json
tfmgr queue restricted --json
tfmgr queue wait-times <QUEUE> --json
tfmgr agent list --state waiting --provision-type maas --queue <SUBSTR> --json
tfmgr agent show <AGENT_NAME> --json
```

## Error Handling & Exit Codes
- Exit `3`: auth/permission error (run `tfmgr auth status`, then guide user through `tfmgr auth login`).
- Exit `4`: network/server/VPN error (non-JSON `403` means VPN is likely disconnected).
- Never print or log access tokens, refresh tokens, or secret keys.
