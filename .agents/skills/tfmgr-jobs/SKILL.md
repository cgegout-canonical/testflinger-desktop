---
name: tfmgr-jobs
description: Use when authoring, validating, submitting, tracking, searching, monitoring, cancelling, or resubmitting Testflinger jobs and managing job templates or attachments via `tfmgr`.
---

# tfmgr Job Lifecycle

Use `tfmgr job` subcommands with `--json` when scripting or inspecting state. Always validate locally before submitting.

## Author, Validate & Submit
```bash
# Local validation (checks YAML/JSON syntax, required job_queue, attachment readability; warns on unknown keys)
tfmgr job validate <FILE.yaml> --json

# Submit job (never auto-retried on timeout/5xx to prevent duplicates)
tfmgr job submit <FILE.yaml> --label <LABEL> --json

# Submit with streamed gzip attachment archive
tfmgr job submit <FILE.yaml> --attachment <ARCHIVE.tar.gz> --attachment-timeout 300 --json
```

## Manage & Search Jobs
```bash
# List locally tracked jobs in SQLite
tfmgr job list --json
tfmgr job list --queue <QUEUE> --state <STATE> --agent <AGENT> --json

# Track a job submitted outside tfmgr
tfmgr job track <JOB_ID> --label <LABEL> --json

# Search remote jobs by tag/state
tfmgr job search --tag <TAG> --match all --state active --json

# Inspect definition and queue position (returns null if already started / HTTP 410)
tfmgr job show <JOB_ID>
tfmgr job position <JOB_ID> --json

# Cancel a job (requires --yes in non-interactive agent shells)
tfmgr job cancel <JOB_ID> --yes --json

# Clone (strips server-assigned fields) and resubmit
tfmgr job resubmit <JOB_ID> --queue <OPTIONAL_QUEUE> --label <LABEL> --json
```

## Live Monitoring
```bash
# Stream incremental logs until terminal state (complete/completed/cancelled)
tfmgr job monitor <JOB_ID> --json
tfmgr job monitor <JOB_ID> --serial --json
```
Exit codes for `tfmgr job monitor`:
- `0`: job passed (`complete`/`completed` with all phase exit codes `0`)
- `10`: job failed (non-zero phase exit code)
- `11`: job cancelled

## Templates
```bash
tfmgr job template save <NAME> <FILE.yaml> --description "<DESC>"
tfmgr job template list --json
tfmgr job template show <NAME>
tfmgr job template delete <NAME>
```
