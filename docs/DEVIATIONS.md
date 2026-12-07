# Deviations & Assumptions

This document records differences between `TFMGR_REQUIREMENTS.md` and the implementation or upstream `canonical/testflinger` server source (`server/src/testflinger/api/v1.py`, `server/src/testflinger/oidc/api.py`, `server/src/testflinger/api/schemas.py`, inspected on 2026-12-07).

## Verified Upstream API Details

1. **`DELETE /v1/client-permissions/{client_id}` role requirement**: Upstream `v1.py` enforces `@require_role(ServerRoles.ADMIN)` (admin only, not manager). The client documents and respects this.
2. **`GET /v1/job/{id}`, `GET /v1/result/{id}/status`, `GET /v1/result/{id}`, `GET /v1/queues/{queue}/agents`, `GET /v1/queues/{queue}/jobs` empty responses**: Upstream returns HTTP `204 No Content` when no resource/rows exist. All corresponding methods in `testflinger-api` handle `204` explicitly as `None` or an empty `Vec`.
3. **`GET /v1/job/{id}/position`**: Upstream returns plain text integer on `200` and HTTP `410 Gone` when the job has already started or is not found. `get_job_position` maps `410` to `Ok(None)`.

## Implementation Notes & Partial Areas

1. **OIDC browser auto-open**: `tfmgr auth login` prints the verification URI and user code to stderr and polls `/oidc/auth-poll/{request_id}` (with cross-process `auth.conf` watching), but does not automatically spawn a desktop browser binary so it works predictably in headless/SSH environments.
2. **Attachment upload progress bar**: `upload_attachments` streams the archive from disk via `tokio_util::io::ReaderStream` without buffering in memory and supports configurable timeouts, but does not render an animated byte-level progress bar on stderr in v1.
3. **TUI interactive job creation / inline secret forms**: All five tabs (`Overview`, `Jobs`, `Live Monitor`, `Results & Artifacts`, `Admin & Secrets`) are implemented and tested; rich YAML job creation and attachment upload forms are provided in the local web dashboard (`tfmgr web`) and CLI (`tfmgr job submit`), while the TUI focuses on live monitoring, job inspection/cancellation, results/artifacts, and read-only admin visibility with role guards.
4. **Web attachment upload buffering**: In `tfmgr-web`, `POST /api/jobs/{id}/attachments` receives the multipart field and writes it to a temporary file before calling the streaming `TestflingerClient::upload_attachments` (which streams from disk to Testflinger) and deletes the temporary file immediately afterward.
5. **macOS testing**: Tested on Linux; Unix `0600` permission handling is gated on `#[cfg(unix)]` so macOS builds cleanly on a best-effort basis.
