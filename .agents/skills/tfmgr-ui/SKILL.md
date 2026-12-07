---
name: tfmgr-ui
description: Use when launching, troubleshooting, or customizing the `tfmgr` interactive terminal UI (`tfmgr tui`) or local web dashboard (`tfmgr web`).
---

# tfmgr TUI & Local Web Dashboard

## Interactive TUI (`tfmgr tui`)
Launch in an interactive terminal:
```bash
tfmgr tui
```
- Tabs (`1`–`5`, `Tab`, `Shift+Tab`): `Overview`, `Jobs`, `Live Monitor`, `Results & Artifacts`, `Admin & Secrets`.
- `j`/`k` or `↓`/`↑` navigate/scroll; `r` refreshes; `c` cancels (with `y`/`N` confirmation); `s` toggles serial logs; `d` downloads artifacts; `q`/`Ctrl+C` exits and restores terminal state.
- Code location: `crates/tfmgr-tui/src/{state.rs,ui.rs,runner.rs}`.

## Local Web Dashboard (`tfmgr web`)
Launch on loopback (default `127.0.0.1:8181`):
```bash
tfmgr web --host 127.0.0.1 --port 8181
```
- Prints `http://127.0.0.1:8181/?token=<64-hex-token>` to stderr.
- Security rules enforced on every request:
  - Non-loopback `--host` is refused unless `--allow-remote` is also passed.
  - Every `/api/*` call requires `X-Session-Token` header or `?token=` query param.
  - `Host` and `Origin` headers must match the bound address (`403 Forbidden` otherwise).
  - Tokens and secrets are never returned by any route.
- Live updates stream via SSE at `GET /api/events?token=<token>`.

## Customizing the Web UI Design
- Embedded HTML/CSS/JS (zero external CDN): `crates/tfmgr-web/src/assets.rs` (`INDEX_HTML`).
- REST & SSE handlers: `crates/tfmgr-web/src/server.rs`.
- Security middleware: `crates/tfmgr-web/src/security.rs`.
- After edits, verify with `./scripts/check.sh` before restarting `tfmgr web`.
