---
name: tfmgr-admin-secrets
description: Use when managing Testflinger secrets (`PUT`/`DELETE /v1/secrets`), updating agent states (`POST /v1/agents/data/{agent}`), or viewing/modifying client permissions (`GET`/`PUT`/`DELETE /v1/client-permissions`) via `tfmgr`.
---

# tfmgr Secrets & Admin Operations

## Role & Safety Rules
- **Secrets** (`contributor`, `manager`, `admin`):
  - NEVER pass a secret value as a command-line argument.
  - Pipe via stdin (`--stdin`) or let the user enter it via hidden prompt.
  - Secret values are never stored in SQLite, logs, or templates.
- **Agent state & client permissions**:
  - `agent set-status` and `admin permissions list|get|set` require `admin` or `manager`.
  - `admin permissions delete` requires `admin`.
  - Destructive commands require `--yes` in non-interactive shells; confirm with the user before running them.

## Secrets Commands
```bash
# Write secret from stdin (either --expire-after <SECS> or --ephemeral, never both)
printf '%s\n' "$SECRET_VALUE" | tfmgr secret write <PATH> --stdin --expire-after 3600 --json
printf '%s\n' "$SECRET_VALUE" | tfmgr secret write <PATH> --stdin --ephemeral --json

# Delete secret
tfmgr secret delete <PATH> --yes --json
```

## Agent State Management
```bash
tfmgr agent set-status <AGENT_NAME> offline --comment "maintenance reason" --yes --json
tfmgr agent set-status <AGENT_NAME> waiting --comment "back online" --yes --json
```

## Client Permissions Management
```bash
tfmgr admin permissions list --json
tfmgr admin permissions get <CLIENT_ID> --json
tfmgr admin permissions set <CLIENT_ID> --role manager --email user@example.com --json
tfmgr admin permissions delete <CLIENT_ID> --yes --json
```
