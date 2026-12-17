//! Error type returned by every Tauri command and serialized to the UI.

use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Serialize)]
pub struct BridgeError {
    pub code: String,
    pub message: String,
}

impl BridgeError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new("validation_error", message)
    }

    pub fn not_signed_in() -> Self {
        Self::new("not_signed_in", "Sign in with Spotify first.")
    }

    pub fn network(detail: impl fmt::Display) -> Self {
        tracing::warn!(error = %detail, "backend request failed");
        Self::new(
            "network_error",
            "Cannot reach the Harmonia backend. Check your connection and backend address.",
        )
    }

    pub fn internal(detail: impl fmt::Display) -> Self {
        tracing::error!(error = %detail, "desktop host error");
        Self::new("internal_error", "Something went wrong. Try again.")
    }
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for BridgeError {}

impl From<reqwest::Error> for BridgeError {
    fn from(value: reqwest::Error) -> Self {
        Self::network(value.without_url())
    }
}

impl From<serde_json::Error> for BridgeError {
    fn from(value: serde_json::Error) -> Self {
        Self::internal(value)
    }
}

impl From<std::io::Error> for BridgeError {
    fn from(value: std::io::Error) -> Self {
        Self::internal(value)
    }
}
