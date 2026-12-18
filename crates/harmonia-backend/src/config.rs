//! Backend configuration loaded from environment variables.
//!
//! Secrets are never logged: `Config`'s `Debug` implementation redacts them.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use std::fmt;
use std::path::PathBuf;

pub const DEFAULT_BIND_ADDR: &str = "0.0.0.0:8787";
pub const DEFAULT_DATABASE_URL: &str = "sqlite://./data/harmonia.db";
pub const DEFAULT_PUBLIC_URL: &str = "http://127.0.0.1:8787";
pub const DEFAULT_MOBILE_REDIRECT_URI: &str = "harmonia://auth/callback";
pub const DEFAULT_AUTHORIZE_ENDPOINT: &str = "https://accounts.spotify.com/authorize";
pub const DEFAULT_TOKEN_ENDPOINT: &str = "https://accounts.spotify.com/api/token";
pub const DEFAULT_API_BASE: &str = "https://api.spotify.com/v1";

#[derive(Clone)]
pub struct Config {
    pub bind_addr: String,
    pub database_url: String,
    pub public_url: String,
    pub spotify_client_id: Option<String>,
    pub spotify_client_secret: Option<String>,
    pub master_key: Option<[u8; 32]>,
    pub mobile_redirect_uri: String,
    pub trust_proxy: bool,
    pub authorize_endpoint: String,
    pub token_endpoint: String,
    pub api_base: String,
    /// Directory for uploaded audio and baked visualiser files.
    pub library_dir: PathBuf,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("bind_addr", &self.bind_addr)
            .field("database_url", &self.database_url)
            .field("public_url", &self.public_url)
            .field("spotify_configured", &self.spotify_configured())
            .field(
                "spotify_client_id",
                &self.spotify_client_id.as_deref().map(|_| "<redacted>"),
            )
            .field(
                "spotify_client_secret",
                &self.spotify_client_secret.as_deref().map(|_| "<redacted>"),
            )
            .field(
                "master_key",
                &self.master_key.as_ref().map(|_| "<redacted>"),
            )
            .field("mobile_redirect_uri", &self.mobile_redirect_uri)
            .field("trust_proxy", &self.trust_proxy)
            .field("authorize_endpoint", &self.authorize_endpoint)
            .field("token_endpoint", &self.token_endpoint)
            .field("api_base", &self.api_base)
            .finish()
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let env = |key: &str| {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let bind_addr = env("BIND_ADDR").unwrap_or_else(|| DEFAULT_BIND_ADDR.to_string());
        let database_url = env("DATABASE_URL").unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());
        let public_url = normalize_public_url(
            &env("PUBLIC_URL").unwrap_or_else(|| DEFAULT_PUBLIC_URL.to_string()),
        )?;

        let client_id = env("SPOTIFY_CLIENT_ID");
        let client_secret = env("SPOTIFY_CLIENT_SECRET");
        if client_id.is_some() != client_secret.is_some() {
            return Err("set both SPOTIFY_CLIENT_ID and SPOTIFY_CLIENT_SECRET, or neither".into());
        }
        let spotify_configured = client_id.is_some() && client_secret.is_some();

        let master_key = match env("HARMONIA_MASTER_KEY") {
            Some(raw) => {
                Some(decode_master_key(&raw).map_err(|e| format!("HARMONIA_MASTER_KEY: {e}"))?)
            }
            None => None,
        };
        if spotify_configured && master_key.is_none() {
            return Err(
                "HARMONIA_MASTER_KEY is required when Spotify is configured. Generate one with: openssl rand -base64 32".into(),
            );
        }

        let mobile_redirect_uri =
            env("MOBILE_REDIRECT_URI").unwrap_or_else(|| DEFAULT_MOBILE_REDIRECT_URI.to_string());
        validate_mobile_redirect(&mobile_redirect_uri)?;

        let trust_proxy = matches!(
            env("TRUST_PROXY")
                .as_deref()
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("1") | Some("true") | Some("yes") | Some("on")
        );

        let library_dir = env("HARMONIA_LIBRARY_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| default_library_dir(&database_url));

        Ok(Self {
            bind_addr,
            database_url,
            public_url,
            spotify_client_id: client_id,
            spotify_client_secret: client_secret,
            master_key,
            mobile_redirect_uri,
            trust_proxy,
            authorize_endpoint: env("SPOTIFY_AUTHORIZE_ENDPOINT")
                .unwrap_or_else(|| DEFAULT_AUTHORIZE_ENDPOINT.to_string()),
            token_endpoint: env("SPOTIFY_TOKEN_ENDPOINT")
                .unwrap_or_else(|| DEFAULT_TOKEN_ENDPOINT.to_string()),
            api_base: env("SPOTIFY_API_BASE").unwrap_or_else(|| DEFAULT_API_BASE.to_string()),
            library_dir,
        })
    }

    pub fn spotify_configured(&self) -> bool {
        self.spotify_client_id.is_some()
            && self.spotify_client_secret.is_some()
            && self.master_key.is_some()
    }

    /// OAuth redirect URI registered with Spotify.
    pub fn spotify_redirect_uri(&self) -> String {
        format!("{}/v1/auth/spotify/callback", self.public_url)
    }

    /// Test-friendly config with dummy 32-byte key and no Spotify credentials.
    pub fn for_tests(database_url: impl Into<String>) -> Self {
        let unique = format!(
            "harmonia-test-library-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        );
        Self {
            bind_addr: "127.0.0.1:0".into(),
            database_url: database_url.into(),
            public_url: "http://127.0.0.1:8787".into(),
            spotify_client_id: None,
            spotify_client_secret: None,
            master_key: Some([7u8; 32]),
            mobile_redirect_uri: DEFAULT_MOBILE_REDIRECT_URI.into(),
            trust_proxy: false,
            authorize_endpoint: DEFAULT_AUTHORIZE_ENDPOINT.into(),
            token_endpoint: DEFAULT_TOKEN_ENDPOINT.into(),
            api_base: DEFAULT_API_BASE.into(),
            library_dir: std::env::temp_dir().join(unique),
        }
    }
}

/// Default library directory: `library` next to a file-backed SQLite DB
/// (`sqlite:///data/harmonia.db` -> `/data/library`), else `./data/library`.
pub fn default_library_dir(database_url: &str) -> PathBuf {
    if let Some(rest) = database_url.strip_prefix("sqlite://") {
        if !database_url.contains(":memory:") && !database_url.contains("mode=memory") {
            let path_part = rest.split('?').next().unwrap_or("");
            if !path_part.is_empty() {
                let path = std::path::Path::new(path_part);
                if let Some(parent) = path.parent() {
                    if !parent.as_os_str().is_empty() {
                        return parent.join("library");
                    }
                    return PathBuf::from("library");
                }
            }
        }
    }
    PathBuf::from("data").join("library")
}

pub fn normalize_public_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed =
        url::Url::parse(trimmed).map_err(|e| format!("PUBLIC_URL is not a valid URL: {e}"))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "PUBLIC_URL needs a host".to_string())?;
    match parsed.scheme() {
        "https" => {}
        "http" => {
            let loopback = host.eq_ignore_ascii_case("localhost")
                || host == "127.0.0.1"
                || host == "::1"
                || host == "[::1]";
            if !loopback {
                return Err(
                    "PUBLIC_URL must use https unless it points at a loopback address".into(),
                );
            }
        }
        _ => return Err("PUBLIC_URL must use https".into()),
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("PUBLIC_URL must not contain a query or fragment".into());
    }
    Ok(trimmed.to_string())
}

pub fn validate_mobile_redirect(value: &str) -> Result<(), String> {
    let parsed =
        url::Url::parse(value).map_err(|e| format!("MOBILE_REDIRECT_URI is invalid: {e}"))?;
    match parsed.scheme() {
        "harmonia" | "https" => Ok(()),
        "http" => {
            let host = parsed.host_str().unwrap_or_default();
            if host == "127.0.0.1" || host == "localhost" || host == "::1" {
                Ok(())
            } else {
                Err("MOBILE_REDIRECT_URI may only use http on loopback".into())
            }
        }
        _ => Err("MOBILE_REDIRECT_URI must use the harmonia:// scheme or https".into()),
    }
}

pub fn decode_master_key(raw: &str) -> Result<[u8; 32], String> {
    let trimmed = raw.trim();
    let bytes = STANDARD
        .decode(trimmed)
        .or_else(|_| STANDARD_NO_PAD.decode(trimmed))
        .or_else(|_| URL_SAFE.decode(trimmed))
        .or_else(|_| URL_SAFE_NO_PAD.decode(trimmed))
        .map_err(|_| "must be base64 (standard or url-safe)".to_string())?;
    if bytes.len() != 32 {
        return Err(format!(
            "must decode to exactly 32 bytes (got {})",
            bytes.len()
        ));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_key_decoding_accepts_base64_variants() {
        let raw = [9u8; 32];
        let std = STANDARD.encode(raw);
        assert_eq!(decode_master_key(&std).unwrap(), raw);
        assert_eq!(
            decode_master_key(&URL_SAFE_NO_PAD.encode(raw)).unwrap(),
            raw
        );
        assert!(decode_master_key("short").is_err());
    }

    #[test]
    fn public_url_is_normalized() {
        assert_eq!(
            normalize_public_url("https://music.example.com/").unwrap(),
            "https://music.example.com"
        );
        assert!(normalize_public_url("http://127.0.0.1:8787").is_ok());
        assert!(normalize_public_url("http://music.example.com").is_err());
        assert!(normalize_public_url("ftp://example.com").is_err());
    }

    #[test]
    fn debug_redacts_secrets() {
        let mut cfg = Config::for_tests("sqlite::memory:");
        cfg.spotify_client_secret = Some("very-secret".into());
        let text = format!("{cfg:?}");
        assert!(!text.contains("very-secret"));
        assert!(text.contains("redacted"));
    }
}
