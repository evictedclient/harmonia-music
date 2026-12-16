//! Harmonia's Spotify integration crate.
//!
//! - [`api::SpotifyApi`]: typed 2026 Web API client returning canonical
//!   `harmonia-protocol` models.
//! - [`oauth`]: Authorization Code + PKCE helpers and token endpoint client.
//! - [`soloist`]: local Spotify Soloist WebSocket protocol, command mapping,
//!   endpoint discovery and state folding into `PlaybackSnapshot`.
//!
//! The backend uses `api` + `oauth`; the Windows desktop host uses `soloist`
//! plus the backend REST API for catalogue data.

pub mod api;
pub mod error;
pub mod oauth;
pub mod raw;
pub mod soloist;

pub use api::{clamp_search_limit, SpotifyApi, DEFAULT_API_BASE};
pub use error::SpotifyError;
pub use oauth::{
    authorize_url, code_challenge_s256, default_http_client, generate_code_verifier,
    generate_state, OAuthClient, SpotifyTokenBundle, SpotifyTokens, SPOTIFY_TOKEN_ENDPOINT,
};
