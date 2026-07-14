//! Configuration and credential resolution.
//!
//! The API key is resolved with this precedence:
//!   1. `HIVER_API_KEY` environment variable
//!   2. `api_key` in `~/.config/hiver-cli/config.json` (written by
//!      `hiver auth set`, mode 0600)
//!
//! The default inbox is resolved: `--inbox` flag > `HIVER_INBOX_ID` env >
//! `default_inbox` in the config file. The key is NEVER accepted on the
//! command line (argv leaks via `ps` and shell history) and is never
//! printed unredacted.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::CliError;

pub const DEFAULT_BASE_URL: &str = "https://api2.hiverhq.com/v1";
/// Local `hiver bridge` daemon used by internal (extension-backed) commands.
pub const DEFAULT_BRIDGE_URL: &str = "ws://127.0.0.1:8765";

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FileConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_inbox: Option<String>,
    /// Account email (source user) for internal bridge calls — non-secret;
    /// the extension needs it to fetch the session CSRF via accountRefresh.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_email: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeySource {
    Env,
    File,
    None,
}

#[derive(Debug)]
pub struct ResolvedConfig {
    pub api_key: Option<String>,
    pub key_source: KeySource,
    pub default_inbox: Option<String>,
    pub inbox_source: Option<&'static str>,
    pub timeout: Duration,
    pub base_url: String,
    /// WebSocket URL of the local `hiver bridge` daemon (HIVER_BRIDGE_URL).
    pub bridge_url: String,
    /// Account email hint for internal bridge calls (HIVER_USER_EMAIL >
    /// config). Optional: the content-script relay derives it from grexit;
    /// this only overrides when set.
    pub user_email: Option<String>,
}

impl ResolvedConfig {
    /// The API key, or an actionable AuthError when none is configured.
    pub fn require_key(&self) -> Result<&str, CliError> {
        self.api_key.as_deref().ok_or_else(|| {
            CliError::auth(
                "no API key configured. Set HIVER_API_KEY or run `hiver auth set` \
                 (keys are created in the Hiver admin panel under Developer settings).",
            )
        })
    }

    /// The inbox id for inbox-scoped commands, or an actionable UserError.
    pub fn require_inbox(&self) -> Result<&str, CliError> {
        self.default_inbox.as_deref().ok_or_else(|| {
            CliError::user(
                "no inbox: pass --inbox <id>, set HIVER_INBOX_ID, or run \
                 `hiver config set default_inbox <id>` (find ids with `hiver inboxes list`).",
            )
        })
    }
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("hiver-cli")
        .join("config.json")
}

pub fn load() -> Result<FileConfig, CliError> {
    let path = config_path();
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw)
            .map_err(|e| CliError::internal(format!("corrupt config at {}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(FileConfig::default()),
        Err(e) => Err(CliError::internal(format!(
            "cannot read {}: {e}",
            path.display()
        ))),
    }
}

pub fn save(cfg: &FileConfig) -> Result<PathBuf, CliError> {
    let path = config_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|e| CliError::internal(format!("cannot create {}: {e}", dir.display())))?;
    }
    let raw = serde_json::to_string_pretty(cfg).expect("FileConfig is always serializable");
    fs::write(&path, raw)
        .map_err(|e| CliError::internal(format!("cannot write {}: {e}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|e| CliError::internal(format!("cannot chmod {}: {e}", path.display())))?;
    }
    Ok(path)
}

/// Resolve effective configuration from env > config file, plus the global
/// CLI flags that feed the HTTP client.
pub fn resolve(cli_inbox: Option<&str>, timeout_secs: f64) -> Result<ResolvedConfig, CliError> {
    let file = load()?;
    let (api_key, key_source) = match std::env::var("HIVER_API_KEY") {
        Ok(k) if !k.is_empty() => (Some(k), KeySource::Env),
        _ => match file.api_key {
            Some(k) if !k.is_empty() => (Some(k), KeySource::File),
            _ => (None, KeySource::None),
        },
    };
    let (default_inbox, inbox_source) = if let Some(i) = cli_inbox {
        (Some(i.to_string()), Some("flag"))
    } else if let Ok(i) = std::env::var("HIVER_INBOX_ID")
        && !i.is_empty()
    {
        (Some(i), Some("env"))
    } else if let Some(i) = file.default_inbox {
        (Some(i), Some("config"))
    } else {
        (None, None)
    };
    let base_url = std::env::var("HIVER_BASE_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let bridge_url = std::env::var("HIVER_BRIDGE_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_BRIDGE_URL.to_string());
    let user_email = std::env::var("HIVER_USER_EMAIL")
        .ok()
        .filter(|e| !e.is_empty())
        .or(file.user_email);
    Ok(ResolvedConfig {
        api_key,
        key_source,
        default_inbox,
        inbox_source,
        timeout: Duration::from_secs_f64(timeout_secs),
        base_url,
        bridge_url,
        user_email,
    })
}

/// Redact an API key for display: keep the last 4 characters.
pub fn redact(key: &str) -> String {
    if key.len() <= 4 {
        "****".to_string()
    } else {
        format!("****{}", &key[key.len() - 4..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_keeps_last_four() {
        assert_eq!(redact("abcdefgh1234"), "****1234");
    }

    #[test]
    fn redact_short_keys_fully() {
        assert_eq!(redact("abc"), "****");
        assert_eq!(redact("abcd"), "****");
    }

    #[test]
    fn file_config_roundtrip() {
        let cfg = FileConfig {
            api_key: Some("k".into()),
            default_inbox: Some("42".into()),
            ..Default::default()
        };
        let raw = serde_json::to_string(&cfg).unwrap();
        let back: FileConfig = serde_json::from_str(&raw).unwrap();
        assert_eq!(back.api_key.as_deref(), Some("k"));
        assert_eq!(back.default_inbox.as_deref(), Some("42"));
    }

    #[test]
    fn empty_fields_are_omitted() {
        let raw = serde_json::to_string(&FileConfig::default()).unwrap();
        assert_eq!(raw, "{}");
    }
}
