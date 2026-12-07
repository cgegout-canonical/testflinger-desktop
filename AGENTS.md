# Agent Instructions for `testflinger-desktop` (`tfmgr`)

This repository contains `tfmgr`, a local Rust control plane for Testflinger servers (CLI, `ratatui` TUI, and `axum` local Web Dashboard).

## Available Skills (agy, Codex, Claude Code)
Read the relevant skill in `.agents/skills/` before running `tfmgr` workflows or modifying UI/API code:
- `.agents/skills/tfmgr-auth-and-health/SKILL.md`
- `.agents/skills/tfmgr-jobs/SKILL.md`
- `.agents/skills/tfmgr-results-artifacts/SKILL.md`
- `.agents/skills/tfmgr-admin-secrets/SKILL.md`
- `.agents/skills/tfmgr-ui/SKILL.md`

## Engineering Rules
- Workspace dependency direction: `tfmgr-cli` → `tfmgr-tui` & `tfmgr-web` → `tfmgr-core` → `testflinger-api`.
- Zero compiler warnings, zero Clippy warnings, no `#[allow(...)]` or `#[expect(...)]`, and no `unwrap()`/`expect()` outside tests.
- Never log or persist access tokens, refresh tokens, or secret values.
- Always run `./scripts/check.sh` (`cargo fmt --all -- --check`, `cargo build --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) after code changes.
