//! QR pairing URI contract.
//!
//! ```text
//! harmonia://pair?v=1&url=https%3A%2F%2Fmusic.example.com&token=<base64url>
//! ```
//!
//! The URI carries a short-lived, single-use pairing secret. It never carries
//! a Spotify token, password or long-lived Harmonia session token.

use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;
use url::Url;

/// Custom scheme shared by the iOS app (`CFBundleURLTypes`).
pub const PAIRING_SCHEME: &str = "harmonia";
/// Host component of a pairing link.
pub const PAIRING_HOST: &str = "pair";
/// Current pairing payload version.
pub const PAIRING_VERSION: u32 = 1;
/// Minimum and maximum accepted pairing token lengths.
const TOKEN_MIN: usize = 32;
const TOKEN_MAX: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PairingError {
    #[error("pairing link is empty")]
    Empty,
    #[error("pairing link must start with harmonia://pair")]
    WrongScheme,
    #[error("pairing link uses an unsupported version")]
    UnsupportedVersion,
    #[error("pairing link needs a server URL")]
    MissingUrl,
    #[error("pairing server URL is not valid: {0}")]
    InvalidUrl(String),
    #[error("pairing server URL must use https, or http on a loopback address")]
    InsecureUrl,
    #[error("pairing link needs a pairing token")]
    MissingToken,
    #[error("pairing token is not valid")]
    InvalidToken,
}

/// Parsed pairing link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingPayload {
    pub v: u32,
    /// Backend base URL without a trailing slash.
    pub url: String,
    /// One-time 256-bit pairing secret, base64url without padding.
    pub token: String,
}

impl PairingPayload {
    pub fn new(server_url: &str, token: &str) -> Result<Self, PairingError> {
        let payload = Self {
            v: PAIRING_VERSION,
            url: server_url.trim().trim_end_matches('/').to_string(),
            token: token.trim().to_string(),
        };
        payload.validate()?;
        Ok(payload)
    }

    pub fn validate(&self) -> Result<(), PairingError> {
        if self.v != PAIRING_VERSION {
            return Err(PairingError::UnsupportedVersion);
        }
        validate_server_url(&self.url)?;
        if self.token.is_empty() {
            return Err(PairingError::MissingToken);
        }
        if !(TOKEN_MIN..=TOKEN_MAX).contains(&self.token.len())
            || !self
                .token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(PairingError::InvalidToken);
        }
        Ok(())
    }

    /// Encode the link that goes into the QR code.
    pub fn to_uri(&self) -> String {
        let mut url = Url::parse("harmonia://pair").expect("static URL is valid");
        url.query_pairs_mut()
            .append_pair("v", &self.v.to_string())
            .append_pair("url", self.url.trim_end_matches('/'))
            .append_pair("token", &self.token);
        url.into()
    }

    /// Parse and validate a scanned `harmonia://pair?...` link.
    pub fn parse_uri(input: &str) -> Result<Self, PairingError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(PairingError::Empty);
        }
        let parsed = Url::parse(trimmed).map_err(|_| PairingError::WrongScheme)?;
        if parsed.scheme() != PAIRING_SCHEME || parsed.host_str() != Some(PAIRING_HOST) {
            return Err(PairingError::WrongScheme);
        }
        if parsed.username() != "" || parsed.password().is_some() {
            return Err(PairingError::WrongScheme);
        }
        let mut version: Option<String> = None;
        let mut server_url: Option<String> = None;
        let mut token: Option<String> = None;
        let mut duplicates = false;
        for (key, value) in parsed.query_pairs() {
            match key.as_ref() {
                "v" => duplicates |= version.replace(value.into_owned()).is_some(),
                "url" => duplicates |= server_url.replace(value.into_owned()).is_some(),
                "token" => duplicates |= token.replace(value.into_owned()).is_some(),
                _ => {}
            }
        }
        if duplicates {
            return Err(PairingError::WrongScheme);
        }
        let v = version
            .as_deref()
            .and_then(|v| v.parse::<u32>().ok())
            .ok_or(PairingError::UnsupportedVersion)?;
        let server_url = server_url.ok_or(PairingError::MissingUrl)?;
        let token = token.ok_or(PairingError::MissingToken)?;
        let payload = Self {
            v,
            url: server_url.trim_end_matches('/').to_string(),
            token,
        };
        payload.validate()?;
        Ok(payload)
    }

    /// WebSocket URL for the backend that owns this pairing link.
    pub fn ws_url(&self) -> Result<String, PairingError> {
        let mut url = Url::parse(&self.url).map_err(|e| PairingError::InvalidUrl(e.to_string()))?;
        let secure = url.scheme() == "https";
        url.set_scheme(if secure { "wss" } else { "ws" })
            .map_err(|_| PairingError::InsecureUrl)?;
        url.set_path("/v1/ws");
        url.set_query(None);
        url.set_fragment(None);
        Ok(url.into())
    }
}

impl fmt::Display for PairingPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_uri())
    }
}

fn validate_server_url(value: &str) -> Result<(), PairingError> {
    let trimmed = value.trim();
    let url = Url::parse(trimmed).map_err(|e| PairingError::InvalidUrl(e.to_string()))?;
    if url.username() != "" || url.password().is_some() {
        return Err(PairingError::InsecureUrl);
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(PairingError::InvalidUrl(
            "server URL must not contain a query or fragment".into(),
        ));
    }
    match url.scheme() {
        "https" => {
            if url.host_str().is_none() {
                return Err(PairingError::InvalidUrl("missing host".into()));
            }
            Ok(())
        }
        "http" => {
            let host = url.host_str().ok_or_else(|| PairingError::InvalidUrl("missing host".into()))?;
            if host.eq_ignore_ascii_case("localhost")
                || host == "127.0.0.1"
                || host == "::1"
                || host == "[::1]"
            {
                Ok(())
            } else {
                Err(PairingError::InsecureUrl)
            }
        }
        _ => Err(PairingError::InsecureUrl),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token() -> String {
        "A".repeat(43)
    }

    #[test]
    fn round_trip_https() {
        let payload = PairingPayload::new("https://music.example.com/", &token()).unwrap();
        let uri = payload.to_uri();
        assert!(uri.starts_with("harmonia://pair?v=1&"));
        let parsed = PairingPayload::parse_uri(&uri).unwrap();
        assert_eq!(parsed, payload);
        assert_eq!(parsed.ws_url().unwrap(), "wss://music.example.com/v1/ws");
    }

    #[test]
    fn permits_loopback_http() {
        let payload = PairingPayload::new("http://127.0.0.1:8787", &token()).unwrap();
        assert_eq!(payload.ws_url().unwrap(), "ws://127.0.0.1:8787/v1/ws");
        let local = PairingPayload::new("http://localhost:8787", &token()).unwrap();
        assert_eq!(local.ws_url().unwrap(), "ws://localhost:8787/v1/ws");
    }

    #[test]
    fn rejects_insecure_remote_http() {
        assert_eq!(
            PairingPayload::new("http://music.example.com", &token()),
            Err(PairingError::InsecureUrl)
        );
    }

    #[test]
    fn rejects_wrong_scheme_and_versions() {
        assert_eq!(
            PairingPayload::parse_uri("https://example.com/pair?token=x"),
            Err(PairingError::WrongScheme)
        );
        let uri = format!(
            "harmonia://pair?v=2&url=https%3A%2F%2Fmusic.example.com&token={}",
            token()
        );
        assert_eq!(
            PairingPayload::parse_uri(&uri),
            Err(PairingError::UnsupportedVersion)
        );
    }

    #[test]
    fn rejects_short_or_non_base64url_tokens() {
        assert_eq!(
            PairingPayload::new("https://music.example.com", "short"),
            Err(PairingError::InvalidToken)
        );
        assert_eq!(
            PairingPayload::new("https://music.example.com", &"!".repeat(43)),
            Err(PairingError::InvalidToken)
        );
    }

    #[test]
    fn rejects_userinfo_and_duplicate_parameters() {
        let uri = format!(
            "harmonia://pair?v=1&v=1&url=https%3A%2F%2Fmusic.example.com&token={}",
            token()
        );
        assert_eq!(PairingPayload::parse_uri(&uri), Err(PairingError::WrongScheme));
        assert_eq!(
            PairingPayload::new("https://user:pass@music.example.com", &token()),
            Err(PairingError::InsecureUrl)
        );
    }
}
