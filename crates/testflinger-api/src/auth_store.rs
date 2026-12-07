//! Interoperable credential storage matching `testflinger-cli`'s `auth.conf`.

use crate::error::ApiResult;
use crate::secret::SecretString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use url::Url;

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

/// Credentials stored in `auth.conf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCredentials {
    /// Client ID associated with the refresh token.
    pub client_id: String,
    /// Persistent refresh token.
    pub refresh_token: SecretString,
}

/// Manages `~/.config/testflinger-cli/<safe_hostname>/auth.conf`.
#[derive(Debug, Clone)]
pub struct AuthStore {
    auth_file: PathBuf,
}

impl AuthStore {
    /// Construct an [`AuthStore`] for the given server URL using the XDG config directory.
    #[must_use]
    pub fn for_server(server_url: &Url) -> Self {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config"));
        Self::with_config_dir(&base, server_url)
    }

    /// Construct an [`AuthStore`] under a specific config root (useful for tests).
    #[must_use]
    pub fn with_config_dir(config_dir: &Path, server_url: &Url) -> Self {
        let host = server_url.host_str().unwrap_or("localhost");
        let safe = safe_hostname(host);
        let auth_file = config_dir
            .join("testflinger-cli")
            .join(safe)
            .join("auth.conf");
        Self { auth_file }
    }

    /// Return the path to `auth.conf`.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.auth_file
    }

    /// Read stored credentials from `auth.conf`, if present and valid.
    pub fn read(&self) -> ApiResult<Option<StoredCredentials>> {
        let contents = match fs::read_to_string(&self.auth_file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
        };

        let mut in_auth = false;
        let mut client_id: Option<String> = None;
        let mut refresh_token: Option<String> = None;

        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                in_auth = line[1..line.len() - 1].trim() == "AUTH";
                continue;
            }
            if !in_auth {
                continue;
            }
            if let Some((key, val)) = line.split_once('=') {
                let key = key.trim();
                let val = val.trim();
                match key {
                    "client_id" if !val.is_empty() => client_id = Some(val.to_owned()),
                    "refresh_token" if !val.is_empty() => refresh_token = Some(val.to_owned()),
                    _ => {}
                }
            }
        }

        match (client_id, refresh_token) {
            (Some(cid), Some(rt)) => Ok(Some(StoredCredentials {
                client_id: cid,
                refresh_token: SecretString::new(rt),
            })),
            _ => Ok(None),
        }
    }

    /// Atomically write credentials to `auth.conf` with mode `0600`.
    pub fn write(&self, creds: &StoredCredentials) -> ApiResult<()> {
        if let Some(parent) = self.auth_file.parent() {
            fs::create_dir_all(parent)?;
        }

        let parent = self.auth_file.parent().unwrap_or_else(|| Path::new("."));
        let pid = std::process::id();
        let rand_suffix: u64 = rand::random();
        let tmp_path = parent.join(format!(".auth.conf.tmp.{pid}.{rand_suffix}"));

        let body = format!(
            "[AUTH]\nclient_id = {}\nrefresh_token = {}\n",
            creds.client_id,
            creds.refresh_token.expose()
        );

        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);

        let write_result = (|| -> std::io::Result<()> {
            let mut file = options.open(&tmp_path)?;
            #[cfg(unix)]
            {
                let perms = fs::Permissions::from_mode(0o600);
                file.set_permissions(perms)?;
            }
            file.write_all(body.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }

        if let Err(err) = fs::rename(&tmp_path, &self.auth_file) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }

        Ok(())
    }

    /// Remove `auth.conf` if it exists.
    pub fn clear(&self) -> ApiResult<()> {
        match fs::remove_file(&self.auth_file) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

/// Convert a hostname into the filesystem-safe directory name used by `testflinger-cli`.
///
/// Mirrors `re.sub(r"([^a-zA-Z0-9_]+)", "_", hostname)`.
#[must_use]
pub fn safe_hostname(hostname: &str) -> String {
    let mut out = String::with_capacity(hostname.len());
    let mut prev_underscore = false;
    for ch in hostname.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore {
            out.push('_');
            prev_underscore = true;
        }
    }
    out
}
