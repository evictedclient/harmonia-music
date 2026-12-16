//! API error type. Internal details are logged, never returned to clients.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use harmonia_protocol::error_codes;
use harmonia_protocol::ErrorResponse;
use harmonia_spotify::SpotifyError;

#[derive(Debug)]
pub struct AppError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
    pub retry_after: Option<u64>,
}

impl AppError {
    pub fn new(status: StatusCode, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            retry_after: None,
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, error_codes::BAD_REQUEST, message)
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            error_codes::VALIDATION,
            message,
        )
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, error_codes::UNAUTHORIZED, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, error_codes::FORBIDDEN, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, error_codes::NOT_FOUND, message)
    }

    pub fn conflict(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }

    pub fn rate_limited(retry_after_secs: u64) -> Self {
        let mut err = Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            error_codes::RATE_LIMITED,
            format!("Too many requests. Try again in {retry_after_secs} seconds."),
        );
        err.retry_after = Some(retry_after_secs);
        err
    }

    pub fn spotify_not_configured() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "spotify_not_configured",
            "Spotify is not configured on this server.",
        )
    }

    pub fn spotify_not_linked() -> Self {
        Self::new(
            StatusCode::CONFLICT,
            error_codes::SPOTIFY_NOT_LINKED,
            "No Spotify account is linked. Sign in with Spotify first.",
        )
    }

    /// Log an internal detail and return a generic 500.
    pub fn internal(detail: impl std::fmt::Display) -> Self {
        tracing::error!(detail = %detail, "internal backend error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            error_codes::INTERNAL,
            "An internal error occurred.",
        )
    }

    pub fn from_spotify(err: SpotifyError) -> Self {
        match err {
            SpotifyError::Config(_) => Self::spotify_not_configured(),
            SpotifyError::Unauthorized => Self::new(
                StatusCode::CONFLICT,
                error_codes::SPOTIFY_NOT_LINKED,
                "Spotify access expired. Sign in with Spotify again.",
            ),
            SpotifyError::Forbidden { message } => {
                let lower = message.to_ascii_lowercase();
                if lower.contains("premium")
                    || lower.contains("restriction")
                    || lower.contains("allowlist")
                {
                    Self::new(
                        StatusCode::FORBIDDEN,
                        error_codes::SPOTIFY_PREMIUM_REQUIRED,
                        "Spotify Premium is required, or this account is not allowed to use the app.",
                    )
                } else {
                    Self::forbidden(if message.is_empty() {
                        "Spotify refused this request.".into()
                    } else {
                        message
                    })
                }
            }
            SpotifyError::NotFound => Self::not_found("Spotify item was not found."),
            SpotifyError::BadRequest(message) => Self::new(
                StatusCode::BAD_REQUEST,
                error_codes::BAD_REQUEST,
                if message.is_empty() {
                    "Spotify rejected the request.".into()
                } else {
                    message
                },
            ),
            SpotifyError::RateLimited { retry_after } => {
                let wait = retry_after.unwrap_or(2).clamp(1, 60);
                Self::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    error_codes::SPOTIFY_RATE_LIMITED,
                    format!("Spotify rate limit reached. Try again in {wait} seconds."),
                )
            }
            SpotifyError::Invalid(detail) => Self::bad_request(detail),
            SpotifyError::Transport(_)
            | SpotifyError::Decode(_)
            | SpotifyError::Upstream { .. } => {
                tracing::warn!(error = %err, "Spotify upstream error");
                Self::new(
                    StatusCode::BAD_GATEWAY,
                    error_codes::UPSTREAM_ERROR,
                    "Spotify did not answer correctly. Try again shortly.",
                )
            }
        }
    }

    pub fn is_spotify_unavailable(err: &SpotifyError) -> bool {
        matches!(
            err,
            SpotifyError::Forbidden { .. }
                | SpotifyError::NotFound
                | SpotifyError::BadRequest(_)
                | SpotifyError::RateLimited { .. }
        )
    }

    pub fn into_body(self) -> ErrorResponse {
        ErrorResponse::new(self.code, self.message)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for AppError {}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status;
        let retry_after = self.retry_after;
        let body = self.into_body();
        let mut response = (status, Json(body)).into_response();
        if let Some(secs) = retry_after {
            if let Ok(value) = secs.to_string().parse() {
                response.headers_mut().insert("retry-after", value);
            }
        }
        response
    }
}

impl From<sqlx::Error> for AppError {
    fn from(value: sqlx::Error) -> Self {
        Self::internal(format!("database: {value}"))
    }
}

impl From<SpotifyError> for AppError {
    fn from(value: SpotifyError) -> Self {
        Self::from_spotify(value)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(value: serde_json::Error) -> Self {
        Self::internal(format!("json: {value}"))
    }
}

impl From<reqwest::Error> for AppError {
    fn from(value: reqwest::Error) -> Self {
        Self::internal(format!("http client: {value}"))
    }
}
