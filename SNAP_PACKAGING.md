# Snap Packaging Guide for `testflinger-desktop` (`tfmgr`)

This guide covers building, installing, and testing the `testflinger-desktop` snap (`core24`, strict confinement).

## 1. Prerequisites

Install Snapcraft and ensure LXD (or Multipass) is initialized for isolated builds:

```bash
sudo snap install snapcraft --classic
sudo snap install lxd
sudo lxd init --auto
```

Ensure your user is in the `lxd` group (log out and back in if newly added):

```bash
sudo usermod -aG lxd "$USER"
```

## 2. Building the Snap

Run from the project root with `SNAPCRAFT_BUILD_INFO=1` so build provenance metadata is embedded:

```bash
export SNAPCRAFT_BUILD_INFO=1
snapcraft pack
```

This produces `testflinger-desktop_0.1.0_<arch>.snap` in the project root.

## 3. First Test Install (devmode)

For an initial smoke test without confinement enforcement:

```bash
sudo snap install --devmode ./testflinger-desktop_0.1.0_*.snap
testflinger-desktop.tfmgr --version
testflinger-desktop --version
```

## 4. Interfaces and Connections

All declared interfaces are auto-connected on install:

| Interface | Auto-connected | Purpose |
|---|---|---|
| `network` | Yes | Outbound HTTPS/HTTP requests to Testflinger servers and optional OpenAI-compatible AI assistant endpoints |
| `network-bind` | Yes | Local TCP listener for `tfmgr web` (defaults to `127.0.0.1:8181`, configurable via `--host` and `--port`) |
| `home` | Yes | Reading user-chosen YAML/JSON job files and attachment archives, and writing exported reports and extracted job artifacts under `$HOME` |

No manual `snap connect` commands are required.

## 5. Strict Confinement Install

Once devmode smoke testing passes, install with strict confinement:

```bash
sudo snap install --dangerous ./testflinger-desktop_0.1.0_*.snap
```

### Usage & Optional Alias

The snap exposes two commands pointing to `bin/tfmgr`:
- `testflinger-desktop` (matches the snap name)
- `testflinger-desktop.tfmgr`

To invoke `tfmgr` directly without the snap prefix locally:

```bash
sudo snap alias testflinger-desktop.tfmgr tfmgr
```

Common invocations:

```bash
tfmgr --help
tfmgr <subcommand> [args]
tfmgr tui
tfmgr web --host 127.0.0.1 --port 8181
tfmgr mcp
```

## 6. Submitting to the Snap Store (Optional)

When ready to publish to the Snap Store:

```bash
snapcraft login
snapcraft register testflinger-desktop
snapcraft upload --release=edge ./testflinger-desktop_0.1.0_*.snap
```

You can also request a store-level alias (`tfmgr` → `testflinger-desktop.tfmgr`) on the Snapcraft forum once published.

## 7. Troubleshooting

Inspect the confined runtime environment or check for AppArmor/SecComp denials:

```bash
# Open a shell inside the snap's confinement
snap run --shell testflinger-desktop.tfmgr

# Inspect system logs for AppArmor denials
journalctl -xe | grep -i apparmor

# Monitor denials live with snappy-debug (if installed)
sudo snap install snappy-debug
sudo snappy-debug
```

## 8. Packaging Notes

- **Interactive CLI / foreground only:** `tfmgr` runs interactively in the foreground with user-chosen subcommands and arguments and ships no daemon/systemd unit. Note that `tfmgr web` prints a per-launch random 64-hex session token URL to `stderr`.
- **Rust toolchain:** The workspace uses Rust edition 2024, resolver 3, and `rust-version = "1.85"`, which is newer than Ubuntu 24.04's apt `rustc`. The snap uses the `rust` plugin with `rust-channel: stable` and `rust-path: [crates/tfmgr-cli]`.
- **Minimal runtime dependencies:** `rusqlite` compiles bundled SQLite statically (requiring `gcc` and `libc6-dev` at build time) and `reqwest` uses `rustls-tls` with `webpki-roots`, so only `libc.so.6` and `libm.so.6` (both in `core24`) are linked at runtime; no `stage-packages` are needed.
- **Data & config paths under strict confinement:** `dirs::data_local_dir()` and `dirs::config_dir()` resolve inside `$SNAP_USER_DATA` (`.local/share/tfmgr/tfmgr.db` and `.config/testflinger-cli/<host>/auth.conf`) with no layouts required. Users can override paths via `--db`, `--config-dir`, and `--artifacts-dir`.
- **Icon:** Wired via `icon: assets/logo.svg`.
