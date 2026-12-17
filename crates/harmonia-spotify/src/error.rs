//! Error types shared by the Spotify Web API, OAuth and Soloist clients.

use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Clone, Error)]
pub enum SpotifyError {
    #[error("Spotify client is not configured: {0}")]
    Config(String),
    #[error("Spotify authorization failed")]
    Unauthorized,
    #[error("Spotify refused this request: {message}")]
    Forbidden { message: String },
    #[error("Spotify resource was not found")]
    NotFound,
    #[error("Spotify rejected the request: {0}")]
    BadRequest(String),
    #[error("Spotify rate limit reached (retry after {retry_after:?} seconds)")]
    RateLimited { retry_after: Option<u64> },
    #[error("Spotify returned HTTP {status}: {message}")]
    Upstream { status: u16, message: String },
    #[error("network error: {0}")]
    Transport(String),
    #[error("could not decode Spotify response: {0}")]
    Decode(String),
    #[error("invalid Spotify URI or parameter: {0}")]
    Invalid(String),
}

impl SpotifyError {
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, SpotifyError::Unauthorized)
    }

    pub fn is_forbidden(&self) -> bool {
        matches!(self, SpotifyError::Forbidden { .. })
    }

    /// True when the endpoint or section is unavailable to this app in
    /// Spotify Development Mode.
    pub fn is_unavailable(&self) -> bool {
        matches!(
            self,
            SpotifyError::Forbidden { .. } | SpotifyError::NotFound | SpotifyError::BadRequest(_)
        )
    }
}

/// Best-effort extraction of Spotify's `{"error":{"message":"…"}}` body.
pub(crate) fn spotify_error_message(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(message) = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| value.get("error_description").and_then(Value::as_str))
            .or_else(|| value.get("error").and_then(Value::as_str))
        {
            return message.to_string();
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        "no error message".to_string()
    } else {
        trimmed.chars().take(240).collect()
    }
}
