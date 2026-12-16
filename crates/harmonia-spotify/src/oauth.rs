//! Spotify Authorization Code + PKCE helpers.
//!
//! The backend is the only OAuth client. It creates a PKCE verifier per login
//! attempt, stores it server-side with a hashed `state`, and exchanges the
//! code with its confidential client credentials.

use crate::error::{spotify_error_message, SpotifyError};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const SPOTIFY_AUTHORIZE_URL: &str = "https://accounts.spotify.com/authorize";
pub const SPOTIFY_TOKEN_ENDPOINT: &str = "https://accounts.spotify.com/api/token";

/// Scopes Harmonia requests. Playback control needs Premium on the account.
pub const SCOPES: &[&str] = &[
    "user-read-private",
    "user-read-email",
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    "user-read-recently-played",
    "user-top-read",
    "playlist-read-private",
    "playlist-read-collaborative",
    "playlist-modify-public",
    "playlist-modify-private",
    "user-library-read",
    "user-library-modify",
    "user-follow-read",
    "user-follow-modify",
];

pub fn scopes_string() -> String {
    SCOPES.join(" ")
}

/// Generate a high-entropy PKCE code verifier (RFC 7636, 64 chars).
pub fn generate_code_verifier() -> String {
    random_base64url(48)
}

/// Generate an opaque OAuth `state` value.
pub fn generate_state() -> String {
    random_base64url(32)
}

/// `BASE64URL(SHA256(ASCII(verifier)))` without padding.
pub fn code_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Build the Spotify authorize URL for Authorization Code + PKCE.
pub fn authorize_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    let mut url = url::Url::parse(SPOTIFY_AUTHORIZE_URL).expect("static Spotify URL");
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("scope", &scopes_string())
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("state", state)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", code_challenge);
    url.into()
}

/// Token endpoint response, normalized.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotifyTokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    pub expires_in: u64,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub token_type: Option<String>,
    /// Unix epoch milliseconds when the access token expires.
    #[serde(default)]
    pub expires_at: i64,
    /// Unix epoch milliseconds when the refresh token was obtained.
    #[serde(default)]
    pub obtained_at: i64,
}

impl SpotifyTokens {
    pub fn is_expired(&self, now_ms: i64, skew_seconds: i64) -> bool {
        self.expires_at <= now_ms + skew_seconds * 1000
    }
}

/// Stored token bundle kept encrypted in the backend database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotifyTokenBundle {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
    pub obtained_at: i64,
    #[serde(default)]
    pub scope: Option<String>,
}

impl SpotifyTokenBundle {
    pub fn from_response(
        tokens: SpotifyTokens,
        previous_refresh: Option<&str>,
        now_ms: i64,
    ) -> Result<Self, SpotifyError> {
        let refresh_token = tokens
            .refresh_token
            .or_else(|| previous_refresh.map(str::to_string))
            .ok_or_else(|| SpotifyError::Decode("token response has no refresh_token".into()))?;
        Ok(Self {
            access_token: tokens.access_token,
            refresh_token,
            expires_at: if tokens.expires_at > 0 {
                tokens.expires_at
            } else {
                now_ms + (tokens.expires_in as i64) * 1000
            },
            obtained_at: now_ms,
            scope: tokens.scope,
        })
    }

    pub fn is_expired(&self, now_ms: i64, skew_seconds: i64) -> bool {
        self.expires_at <= now_ms + skew_seconds * 1000
    }
}

#[derive(Debug, Clone)]
pub struct OAuthClient {
    http: reqwest::Client,
    client_id: String,
    client_secret: String,
    authorize_endpoint: String,
    token_endpoint: String,
}

#[derive(Debug, Deserialize)]
struct RawTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    expires_in: u64,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
}

impl OAuthClient {
    pub fn new(
        client_id: impl Into<String>,
        client_secret: impl Into<String>,
        http: reqwest::Client,
    ) -> Self {
        Self {
            http,
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            authorize_endpoint: SPOTIFY_AUTHORIZE_URL.to_string(),
            token_endpoint: SPOTIFY_TOKEN_ENDPOINT.to_string(),
        }
    }

    /// Override endpoints (used by tests with a local mock server).
    pub fn with_endpoints(mut self, authorize_endpoint: String, token_endpoint: String) -> Self {
        self.authorize_endpoint = authorize_endpoint;
        self.token_endpoint = token_endpoint;
        self
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    pub fn authorize_url(&self, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
        let mut url = url::Url::parse(&self.authorize_endpoint).expect("valid authorize URL");
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.client_id)
            .append_pair("scope", &scopes_string())
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("state", state)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", code_challenge);
        url.into()
    }

    pub async fn exchange_code(
        &self,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<SpotifyTokens, SpotifyError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", code_verifier),
        ];
        self.token_request(&form).await
    }

    pub async fn refresh_token(&self, refresh_token: &str) -> Result<SpotifyTokens, SpotifyError> {
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ];
        self.token_request(&form).await
    }

    async fn token_request(&self, form: &[(&str, &str)]) -> Result<SpotifyTokens, SpotifyError> {
        let response = self
            .http
            .post(&self.token_endpoint)
            .basic_auth(&self.client_id, Some(&self.client_secret))
            .form(form)
            .send()
            .await
            .map_err(|e| SpotifyError::Transport(e.to_string()))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| SpotifyError::Transport(e.to_string()))?;
        if !status.is_success() {
            return Err(match status.as_u16() {
                400 | 401 => {
                    let msg = spotify_error_message(&body);
                    if msg.contains("invalid_grant") || status.as_u16() == 401 {
                        SpotifyError::Unauthorized
                    } else {
                        SpotifyError::BadRequest(msg)
                    }
                }
                403 => SpotifyError::Forbidden {
                    message: spotify_error_message(&body),
                },
                429 => SpotifyError::RateLimited { retry_after: None },
                code => SpotifyError::Upstream {
                    status: code,
                    message: spotify_error_message(&body),
                },
            });
        }
        let raw: RawTokenResponse = serde_json::from_str(&body)
            .map_err(|e| SpotifyError::Decode(format!("token response: {e}")))?;
        let now = now_ms();
        Ok(SpotifyTokens {
            access_token: raw.access_token,
            refresh_token: raw.refresh_token,
            expires_in: raw.expires_in,
            scope: raw.scope,
            token_type: raw.token_type,
            expires_at: now + (raw.expires_in as i64) * 1000,
            obtained_at: now,
        })
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Generate `bytes` random bytes encoded as base64url without padding.
pub fn random_base64url(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// Convert an HTTP timeout helper for callers building clients.
pub fn default_http_client() -> Result<reqwest::Client, SpotifyError> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(5))
        .user_agent(concat!("Harmonia/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| SpotifyError::Config(format!("HTTP client: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc7636_example() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            code_challenge_s256(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn authorize_url_has_required_parameters() {
        let url = authorize_url(
            "client123",
            "https://music.example.com/v1/auth/spotify/callback",
            "state-abc",
            "challenge-xyz",
        );
        let parsed = url::Url::parse(&url).unwrap();
        let pairs: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(pairs.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(
            pairs.get("client_id").map(String::as_str),
            Some("client123")
        );
        assert_eq!(pairs.get("state").map(String::as_str), Some("state-abc"));
        assert_eq!(
            pairs.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert!(pairs.get("scope").unwrap().contains("user-read-private"));
        assert!(pairs.get("scope").unwrap().contains("user-library-modify"));
    }

    #[test]
    fn random_values_are_url_safe_and_distinct() {
        let a = generate_code_verifier();
        let b = generate_code_verifier();
        assert_ne!(a, b);
        assert_eq!(a.len(), 64);
        assert!(a
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'));
    }
}
