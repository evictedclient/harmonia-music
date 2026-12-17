//! Local (non-synced) configuration, URL validation and Windows Credential
//! Manager access.
//!
//! Secrets (device session tokens and the Soloist API key) are written only to
//! the OS credential store. `settings.json` contains preferences, the backend
//! address and the Soloist executable path — never keys or tokens.

use crate::error::BridgeError;
use harmonia_protocol::{HarmoniaSettings, TokenPair};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use url::Url;

pub const DEFAULT_BACKEND_URL: &str = "http://127.0.0.1:8787";
const KEYRING_SERVICE: &str = "harmonia-desktop";
const KEY_DEVICE_SESSION: &str = "device_session";
const KEY_SOLOIST_API_KEY: &str = "soloist_api_key";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalConfig {
    /// `None` until the user saves a backend address (local development default
    /// is still used for requests). Kept as Option so the UI can tell whether
    /// an address was saved before.
    pub backend_url: Option<String>,
    pub settings: HarmoniaSettings,
    pub settings_updated_at: i64,
    pub soloist_binary_path: Option<String>,
    pub soloist_device_name: String,
    pub soloist_auto_launch: bool,
}

impl Default for LocalConfig {
    fn default() -> Self {
        Self {
            backend_url: None,
            settings: HarmoniaSettings::default(),
            settings_updated_at: 0,
            soloist_binary_path: None,
            soloist_device_name: default_device_name(),
            soloist_auto_launch: true,
        }
    }
}

impl LocalConfig {
    pub fn effective_backend_url(&self) -> String {
        self.backend_url
            .clone()
            .unwrap_or_else(|| DEFAULT_BACKEND_URL.to_string())
    }

    pub fn sanitize(mut self) -> Self {
        self.settings = self.settings.sanitized();
        if let Some(url) = self.backend_url.take() {
            self.backend_url = normalize_backend_url(&url).ok();
        }
        self.soloist_device_name = clean_device_name(&self.soloist_device_name)
            .unwrap_or_else(|_| default_device_name());
        if let Some(path) = self.soloist_binary_path.take() {
            let trimmed = path.trim().to_string();
            self.soloist_binary_path = if trimmed.is_empty() { None } else { Some(trimmed) };
        }
        self
    }
}

pub fn default_device_name() -> String {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();
    let host = host.trim();
    let name = if host.is_empty() {
        "Harmonia Desktop".to_string()
    } else {
        format!("Harmonia on {host}")
    };
    clean_device_name(&name).unwrap_or_else(|_| "Harmonia Desktop".to_string())
}

pub fn clean_device_name(input: &str) -> Result<String, BridgeError> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return Err(BridgeError::validation(
            "Device name must be between 1 and 64 characters.",
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(BridgeError::validation(
            "Device name contains invalid characters.",
        ));
    }
    Ok(trimmed.to_string())
}

/// Validate and normalize the backend base URL. HTTPS is required everywhere
/// except loopback, where HTTP is allowed for local development.
pub fn normalize_backend_url(input: &str) -> Result<String, BridgeError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(BridgeError::validation("Enter the address of your Harmonia backend."));
    }
    if trimmed.len() > 300 {
        return Err(BridgeError::validation("That backend address is too long."));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|_| BridgeError::validation("That backend address is not a valid URL."))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(BridgeError::validation(
            "Do not put a username or password in the backend address.",
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(BridgeError::validation(
            "Use the backend's base address, without a query or fragment.",
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| BridgeError::validation("That backend address has no host."))?
        .to_string();
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host == "127.0.0.1"
        || host == "::1"
        || host == "[::1]";
    match parsed.scheme() {
        "https" => {}
        "http" if loopback => {}
        "http" => {
            return Err(BridgeError::validation(
                "Use https for a remote backend, or http only for localhost and 127.0.0.1.",
            ));
        }
        _ => {
            return Err(BridgeError::validation(
                "The backend address must start with https://.",
            ));
        }
    }
    let path = parsed.path().trim_end_matches('/');
    if !path.is_empty() {
        return Err(BridgeError::validation(
            "Use the backend's base address without a path, for example https://music.example.com.",
        ));
    }
    let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    Ok(format!("{}://{}{}", parsed.scheme(), host, port))
}

pub fn normalize_open_url(input: &str) -> Result<String, BridgeError> {
    let parsed = Url::parse(input.trim())
        .map_err(|_| BridgeError::validation("That link is not valid."))?;
    match parsed.scheme() {
        "https" => Ok(parsed.into()),
        "http" => {
            let host = parsed.host_str().unwrap_or("");
            if host.eq_ignore_ascii_case("localhost")
                || host == "127.0.0.1"
                || host == "::1"
                || host == "[::1]"
            {
                Ok(parsed.into())
            } else {
                Err(BridgeError::validation("Only https links can be opened."))
            }
        }
        _ => Err(BridgeError::validation("Only web links can be opened.")),
    }
}

pub fn load_local_config(path: &Path) -> LocalConfig {
    match fs::read_to_string(path) {
        Ok(raw) => match serde_json::from_str::<LocalConfig>(&raw) {
            Ok(config) => config.sanitize(),
            Err(err) => {
                tracing::warn!(error = %err, "ignoring unreadable settings file");
                LocalConfig::default()
            }
        },
        Err(_) => LocalConfig::default(),
    }
}

pub fn save_local_config(path: &Path, config: &LocalConfig) -> Result<(), BridgeError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, json)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&temp, path).or_else(|_| fs::write(path, fs::read(&temp)?))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Credential Manager
// ---------------------------------------------------------------------------

fn keyring_entry(account: &str) -> Result<keyring::Entry, BridgeError> {
    keyring::Entry::new(KEYRING_SERVICE, account)
        .map_err(|e| BridgeError::new("keyring_error", format!("Credential Manager is not available: {e}")))
}

fn secret_get(account: &str) -> Option<String> {
    keyring_entry(account)
        .ok()
        .and_then(|entry| entry.get_password().ok())
        .filter(|value| !value.is_empty())
}

fn secret_set(account: &str, value: &str) -> Result<(), BridgeError> {
    keyring_entry(account)?
        .set_password(value)
        .map_err(|e| BridgeError::new("keyring_error", format!("Could not save to Windows Credential Manager: {e}")))
}

fn secret_delete(account: &str) {
    if let Ok(entry) = keyring_entry(account) {
        let _ = entry.delete_credential();
    }
}

pub fn load_session() -> Option<TokenPair> {
    secret_get(KEY_DEVICE_SESSION).and_then(|raw| serde_json::from_str::<TokenPair>(&raw).ok())
}

pub fn save_session(pair: &TokenPair) -> Result<(), BridgeError> {
    let raw = serde_json::to_string(pair)?;
    secret_set(KEY_DEVICE_SESSION, &raw)
}

pub fn clear_session() {
    secret_delete(KEY_DEVICE_SESSION);
}

pub fn load_soloist_key() -> Option<String> {
    secret_get(KEY_SOLOIST_API_KEY)
}

pub fn save_soloist_key(key: &str) -> Result<(), BridgeError> {
    secret_set(KEY_SOLOIST_API_KEY, key)
}

pub fn clear_soloist_key() {
    secret_delete(KEY_SOLOIST_API_KEY);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_https_and_loopback_http() {
        assert_eq!(
            normalize_backend_url("https://music.example.com/").unwrap(),
            "https://music.example.com"
        );
        assert_eq!(
            normalize_backend_url("http://127.0.0.1:8787").unwrap(),
            "http://127.0.0.1:8787"
        );
        assert_eq!(
            normalize_backend_url("http://localhost:8787/").unwrap(),
            "http://localhost:8787"
        );
    }

    #[test]
    fn rejects_remote_http_paths_and_credentials() {
        assert!(normalize_backend_url("http://music.example.com").is_err());
        assert!(normalize_backend_url("https://music.example.com/sub").is_err());
        assert!(normalize_backend_url("https://user:pass@music.example.com").is_err());
        assert!(normalize_backend_url("javascript:alert(1)").is_err());
        assert!(normalize_backend_url("").is_err());
    }

    #[test]
    fn open_url_only_allows_web() {
        assert!(normalize_open_url("https://developer.spotify.com/documentation/soloist").is_ok());
        assert!(normalize_open_url("http://127.0.0.1:8787/device").is_ok());
        assert!(normalize_open_url("http://example.com").is_err());
        assert!(normalize_open_url("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(normalize_open_url("harmonia://pair").is_err());
    }
}
