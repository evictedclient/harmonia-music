//! Harmonia shared contracts.
//!
//! This crate is the single source of truth for everything that crosses a
//! process or device boundary: the REST API, the synchronisation WebSocket,
//! the QR pairing URI and the synced settings document. It has no runtime,
//! framework or platform dependencies so that the backend, Windows desktop,
//! iOS FFI bridge and tests can all depend on it.

pub mod models;
pub mod pairing;
pub mod settings;
pub mod ws;

pub use models::*;
pub use pairing::{PairingError, PairingPayload, PAIRING_SCHEME};
pub use settings::*;
pub use ws::*;

/// Version of the wire contract. Bumped on breaking changes.
pub const PROTOCOL_VERSION: u32 = 1;

/// All REST endpoints live below this prefix.
pub const API_PREFIX: &str = "/v1";

/// Authenticated synchronisation WebSocket path.
pub const WS_PATH: &str = "/v1/ws";

/// Lifetime of access tokens (one hour).
pub const ACCESS_TOKEN_TTL_SECS: i64 = 60 * 60;
/// Lifetime of refresh tokens (30 days, rotated on every use).
pub const REFRESH_TOKEN_TTL_SECS: i64 = 30 * 24 * 60 * 60;
/// Lifetime of a QR pairing secret (two minutes, single use).
pub const PAIRING_TTL_SECS: i64 = 120;
/// Lifetime of a browser sign-in device code (ten minutes).
pub const DEVICE_CODE_TTL_SECS: i64 = 10 * 60;
/// Lifetime of a one-time mobile OAuth exchange code (two minutes).
pub const OAUTH_EXCHANGE_TTL_SECS: i64 = 120;
/// Spotify Development Mode allows at most 10 results per search request.
pub const MAX_SEARCH_LIMIT: u8 = 10;
/// Maximum number of items in a single library or playlist mutation.
pub const MAX_BATCH_URIS: usize = 40;
/// Maximum synced settings document size.
pub const MAX_SETTINGS_BYTES: usize = 64 * 1024;
/// Maximum WebSocket text message size.
pub const MAX_WS_MESSAGE_BYTES: usize = 128 * 1024;
/// Prefix of bearer access tokens issued by Harmonia.
pub const ACCESS_TOKEN_PREFIX: &str = "hmn_at_";
/// Prefix of refresh tokens issued by Harmonia.
pub const REFRESH_TOKEN_PREFIX: &str = "hmn_rt_";
/// Current user-facing version of the ecosystem.
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Stable error codes returned by the REST API and WebSocket.
pub mod error_codes {
    pub const BAD_REQUEST: &str = "bad_request";
    pub const VALIDATION: &str = "validation_error";
    pub const UNAUTHORIZED: &str = "unauthorized";
    pub const FORBIDDEN: &str = "forbidden";
    pub const NOT_FOUND: &str = "not_found";
    pub const CONFLICT: &str = "conflict";
    pub const RATE_LIMITED: &str = "rate_limited";
    pub const PAIRING_EXPIRED: &str = "pairing_expired";
    pub const PAIRING_USED: &str = "pairing_used";
    pub const DEVICE_CODE_EXPIRED: &str = "device_code_expired";
    pub const AUTHORIZATION_PENDING: &str = "authorization_pending";
    pub const SLOW_DOWN: &str = "slow_down";
    pub const SPOTIFY_NOT_LINKED: &str = "spotify_not_linked";
    pub const SPOTIFY_PREMIUM_REQUIRED: &str = "spotify_premium_required";
    pub const SPOTIFY_DEVICE_NOT_FOUND: &str = "spotify_device_not_found";
    pub const SPOTIFY_UNAVAILABLE: &str = "spotify_endpoint_unavailable";
    pub const SPOTIFY_RATE_LIMITED: &str = "spotify_rate_limited";
    pub const UPSTREAM_ERROR: &str = "upstream_error";
    pub const TARGET_OFFLINE: &str = "target_offline";
    pub const SYNC_DISABLED: &str = "sync_disabled";
    pub const INTERNAL: &str = "internal_error";
}
