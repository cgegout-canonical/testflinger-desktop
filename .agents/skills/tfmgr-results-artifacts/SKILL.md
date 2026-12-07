---
name: tfmgr-results-artifacts
description: Use when retrieving Testflinger job results, triaging failed jobs, exporting reports (JSON/text/Markdown), inspecting structured job events, or downloading, listing, and safely extracting job artifacts via `tfmgr`.
---

# tfmgr Results, Triage & Artifacts

## Per-Job Health & Failure Triage
```bash
# Evaluates health (Cancelled > Failed > Passed > Degraded > Healthy > Unknown)
# For Failed jobs, includes failing phase, exit code, last 40 log lines, and related events
tfmgr health job <JOB_ID> --json

# Inspect structured job events
tfmgr job events <JOB_ID> --json
```

## Retrieving & Exporting Results
```bash
# Print full JSON results (also caches locally in SQLite for offline viewing)
tfmgr job results <JOB_ID> --json

# Export human-readable text or Markdown report
tfmgr job results <JOB_ID> --format text
tfmgr job results <JOB_ID> --format markdown --save report.md
```

## Artifacts (Streaming, Integrity-Verified, Safe Extraction)
```bash
# Download artifact tarball (streams to .part -> verifies Content-Length & gzip -> SHA-256 -> atomic rename)
# HTTP 404 is treated cleanly as "no artifacts", not an error
tfmgr job artifacts <JOB_ID> --download --json

# List entries without extracting
tfmgr job artifacts <JOB_ID> --list --json

# Extract safely (rejects .., absolute paths, symlinks, hardlinks, device nodes, and enforces size/file limits)
tfmgr job artifacts <JOB_ID> --download --list --extract ./out-artifacts --json
```
