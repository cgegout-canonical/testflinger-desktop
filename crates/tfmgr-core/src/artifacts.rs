//! Streaming artifact download, integrity verification, listing, and safe extraction.

use crate::error::{CoreError, CoreResult};
use crate::storage::{ArtifactRecord, Storage};
use chrono::Utc;
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use tar::{Archive, EntryType};
use testflinger_api::TestflingerClient;

/// Configurable safety limits when extracting an artifact archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractLimits {
    /// Maximum total uncompressed bytes across all extracted files (default: 512 MiB).
    pub max_total_bytes: u64,
    /// Maximum number of files allowed in the archive (default: 10,000).
    pub max_file_count: usize,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_total_bytes: 512 * 1024 * 1024,
            max_file_count: 10_000,
        }
    }
}

/// Metadata for a single entry inside an artifact archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveEntryInfo {
    /// Entry path inside the archive.
    pub path: String,
    /// Entry size in bytes.
    pub size_bytes: u64,
    /// Whether the entry is a directory.
    pub is_dir: bool,
}

/// Stream job artifacts to `<artifacts_root>/<job_id>/artifacts.tar.gz`, verify
/// `Content-Length` (when sent) and gzip integrity, compute SHA-256, and record in SQLite.
///
/// Returns `Ok(None)` when the server responds `404` (no artifacts for this job).
pub async fn download_job_artifacts(
    client: &TestflingerClient,
    storage: &Storage,
    job_id: &str,
    artifacts_root: &Path,
) -> CoreResult<Option<ArtifactRecord>> {
    let Some(stream) = client.download_artifact_stream(job_id).await? else {
        return Ok(None);
    };

    let job_dir = artifacts_root.join(job_id);
    fs::create_dir_all(&job_dir)?;

    let final_path = job_dir.join("artifacts.tar.gz");
    let part_path = job_dir.join("artifacts.tar.gz.part");

    let expected_len = stream.content_length;
    let mut byte_stream = stream.response.bytes_stream();

    let mut hasher = Sha256::new();
    let mut written: u64 = 0;

    let download_result = (async {
        let mut out = File::create(&part_path)?;
        while let Some(chunk_res) = byte_stream.next().await {
            let chunk = chunk_res.map_err(|err| {
                CoreError::Artifact(format!(
                    "stream read error while downloading artifact: {err}"
                ))
            })?;
            out.write_all(&chunk)?;
            hasher.update(&chunk);
            written = written.saturating_add(chunk.len() as u64);
        }
        out.sync_all()?;
        Ok::<(), CoreError>(())
    })
    .await;

    if let Err(err) = download_result {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    if let Some(expected) = expected_len
        && written != expected
    {
        let _ = fs::remove_file(&part_path);
        return Err(CoreError::Artifact(format!(
            "artifact byte count mismatch: expected {expected} bytes, got {written}"
        )));
    }

    if let Err(err) = verify_gzip_stream(&part_path) {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    fs::rename(&part_path, &final_path)?;

    let digest = hasher.finalize();
    let sha256 = hex_lower(&digest);

    let record = ArtifactRecord {
        job_id: job_id.to_owned(),
        archive_path: final_path.display().to_string(),
        sha256,
        size_bytes: written,
        downloaded_at: Utc::now().to_rfc3339(),
    };
    storage.record_artifact(&record)?;

    Ok(Some(record))
}

/// Verify that a `.tar.gz` file's gzip stream decodes cleanly to EOF.
pub fn verify_gzip_stream(path: &Path) -> CoreResult<()> {
    let file = File::open(path)?;
    let mut decoder = GzDecoder::new(file);
    let mut buf = [0u8; 8192];
    loop {
        let n = decoder
            .read(&mut buf)
            .map_err(|err| CoreError::Artifact(format!("corrupt gzip artifact archive: {err}")))?;
        if n == 0 {
            break;
        }
    }
    Ok(())
}

/// List entries inside a `.tar.gz` archive without extracting anything to disk.
pub fn list_archive_contents(archive_path: &Path) -> CoreResult<Vec<ArchiveEntryInfo>> {
    let file = File::open(archive_path)?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);

    let mut entries = Vec::new();
    for entry_res in archive.entries()? {
        let entry = entry_res?;
        let path = entry.path()?.display().to_string();
        let size_bytes = entry.size();
        let is_dir = entry.header().entry_type().is_dir();
        entries.push(ArchiveEntryInfo {
            path,
            size_bytes,
            is_dir,
        });
    }
    Ok(entries)
}

/// Safely extract a `.tar.gz` archive into `dest_dir`.
///
/// Enforces:
/// - No absolute paths, prefix paths, or `..` components.
/// - No symlinks, hardlinks, FIFOs, or block/char device nodes.
/// - Total extracted bytes and file count stay within `limits`.
pub fn extract_archive_safely(
    archive_path: &Path,
    dest_dir: &Path,
    limits: &ExtractLimits,
) -> CoreResult<Vec<PathBuf>> {
    fs::create_dir_all(dest_dir)?;
    let file = File::open(archive_path)?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);

    let mut extracted = Vec::new();
    let mut total_bytes: u64 = 0;
    let mut file_count: usize = 0;

    for entry_res in archive.entries()? {
        let mut entry = entry_res?;
        let entry_type = entry.header().entry_type();

        match entry_type {
            EntryType::Regular | EntryType::Directory => {}
            EntryType::Symlink | EntryType::Link => {
                return Err(CoreError::Artifact(
                    "archive contains forbidden symlink or hardlink entry".to_owned(),
                ));
            }
            EntryType::Char | EntryType::Block | EntryType::Fifo => {
                return Err(CoreError::Artifact(
                    "archive contains forbidden device or FIFO entry".to_owned(),
                ));
            }
            other => {
                return Err(CoreError::Artifact(format!(
                    "archive contains unsupported entry type: {other:?}"
                )));
            }
        }

        let rel_path = sanitize_archive_path(&entry.path()?)?;
        let target_path = dest_dir.join(&rel_path);

        if entry_type.is_dir() {
            fs::create_dir_all(&target_path)?;
            continue;
        }

        file_count = file_count.saturating_add(1);
        if file_count > limits.max_file_count {
            return Err(CoreError::Artifact(format!(
                "archive exceeds maximum file count limit ({})",
                limits.max_file_count
            )));
        }

        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut out = File::create(&target_path)?;
        let mut buf = [0u8; 8192];
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total_bytes = total_bytes.saturating_add(n as u64);
            if total_bytes > limits.max_total_bytes {
                let _ = fs::remove_file(&target_path);
                return Err(CoreError::Artifact(format!(
                    "archive exceeds maximum extracted size limit ({} bytes)",
                    limits.max_total_bytes
                )));
            }
            out.write_all(&buf[..n])?;
        }
        out.sync_all()?;
        extracted.push(target_path);
    }

    Ok(extracted)
}

/// Read a text, log, or JSON artifact file safely up to `max_bytes`.
pub fn read_artifact_text(file_path: &Path, max_bytes: usize) -> CoreResult<String> {
    let file = File::open(file_path)?;
    let mut limited = io::Read::take(file, max_bytes as u64);
    let mut buf = Vec::new();
    limited.read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn sanitize_archive_path(path: &Path) -> CoreResult<PathBuf> {
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(CoreError::Artifact(format!(
                    "archive entry contains path traversal `..`: {}",
                    path.display()
                )));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::Artifact(format!(
                    "archive entry has forbidden absolute path: {}",
                    path.display()
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(CoreError::Artifact(
            "archive entry has empty path".to_owned(),
        ));
    }
    Ok(clean)
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
