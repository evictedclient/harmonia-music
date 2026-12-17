# harmonia-spotify

Typed Spotify integration for Harmonia:

- **Web API (2026 Development Mode surface)** — `SpotifyApi`
- **OAuth** — Authorization Code + PKCE helpers, token exchange and refresh
- **Spotify Soloist** — local WebSocket protocol, commands, discovery and
  state folding into canonical `PlaybackSnapshot`

## Web API (`SpotifyApi`)

```rust
use harmonia_spotify::SpotifyApi;

let api = SpotifyApi::new()?;                 // or SpotifyApi::with_client(http, base_url) for tests
let me = api.current_user(access_token).await?;
let results = api
    .search(access_token, "tide", &["track", "album"], 10, 0, Some(&me.id))
    .await?;
```

Methods implemented (all take a Spotify bearer access token):

| Area | Methods |
| --- | --- |
| Account | `current_user` |
| Catalogue | `search` (limit clamped to 10), `album`, `artist`, `artist_albums`, `track` |
| User library | `user_playlists`, `saved_tracks`, `saved_albums`, `followed_artists`, `top_tracks`, `top_artists`, `recently_played` |
| Playlists | `playlist_detail`, `playlist_items`, `create_playlist`, `add_playlist_items`, `remove_playlist_items`, `reorder_playlist_items` |
| Generic library | `library_contains`, `library_save`, `library_remove` (PUT/DELETE `/me/library`; falls back to `uris` query if a deployment rejects the JSON body) |
| Connect / player | `devices`, `player_state`, `transfer_playback`, `player_play`, `player_pause`, `player_next`, `player_previous`, `player_seek`, `player_volume`, `player_shuffle`, `player_repeat`, `player_add_to_queue` |

All catalogue methods return canonical `harmonia-protocol` models. Spotify
errors map to `SpotifyError`:

```rust
pub enum SpotifyError {
    Config(String), Unauthorized,
    Forbidden { message: String }, NotFound, BadRequest(String),
    RateLimited { retry_after: Option<u64> },
    Upstream { status: u16, message: String },
    Transport(String), Decode(String), Invalid(String),
}
```

Development Mode notes handled by the client: search limit ≤ 10, `/me/library`
uses Spotify URIs, playlist contents use `/items` and are optional for
non-owned playlists, missing fields (`popularity`, `followers`, `product`, …)
are optional, and partial endpoints degrade instead of failing a whole page.

## OAuth (`harmonia_spotify::oauth`)

```rust
use harmonia_spotify::{OAuthClient, code_challenge_s256, generate_code_verifier, generate_state};

let verifier = generate_code_verifier();
let challenge = code_challenge_s256(&verifier);
let oauth = OAuthClient::new(client_id, client_secret, http_client);
let url = oauth.authorize_url(redirect_uri, &state, &challenge);
let tokens = oauth.exchange_code(code, redirect_uri, &verifier).await?;
let refreshed = oauth.refresh_token(&bundle.refresh_token).await?;
```

`SpotifyTokenBundle` is the serializable bundle the backend encrypts at rest.
`OAuthClient::with_endpoints` points the authorize/token URLs at a mock server
in tests.

## Soloist (`harmonia_spotify::soloist`)

```rust
use harmonia_spotify::soloist::{
    connect, discover_ws_endpoint, wait_for_ws_endpoint, SoloistCommand, SoloistEvent,
    SoloistStateMapper,
};

// data_dir is the --data-dir passed to soloist (contains ws.addr / ws.port)
let url = wait_for_ws_endpoint(data_dir, Duration::from_secs(10)).await?;
let (handle, mut events) = connect(&url).await?;

let mut mapper = SoloistStateMapper::new("Studio PC");
handle.send(&SoloistCommand::GetState)?;
while let Some(event) = events.recv().await {
    if let Some(snapshot) = mapper.apply_event(&event) {
        // snapshot: harmonia_protocol::PlaybackSnapshot (source = Soloist)
    }
}

// Canonical PlayerCommand -> Soloist frames (repeat expands to two switches):
handle.send_player_command(&harmonia_protocol::PlayerCommand::Pause)?;
```

Public API:

- `connect(ws_url) -> Result<(SoloistHandle, UnboundedReceiver<SoloistEvent>), SoloistError>`
  opens the local socket. A background task owns it; dropping every
  `SoloistHandle` closes it. `SoloistHandle::send(&SoloistCommand)`,
  `send_player_command(&PlayerCommand)`, `is_closed()`.
- `discover_ws_endpoint(data_dir)` reads `ws.addr` + `ws.port` and returns
  `ws://addr:port`; `wait_for_ws_endpoint(data_dir, timeout)` polls until the
  files appear.
- `SoloistCommand` enum mirrors every Soloist command; `to_wire()` adds the
  `"type":"command"` envelope; `repeat_commands(mode)` and
  `from_player_command(&PlayerCommand)` translate Harmonia commands.
- `SoloistEvent` parses `auth_state`, `playback_state`, `track_changed`,
  `playback_changed`, `volume_changed`, `device_changed`, `context_changed`,
  `options_changed`, `position_sync`, `queue_changed`, `command_result`,
  `error`; unknown event types become `SoloistEvent::Unknown`.
- `SoloistStateMapper::new(device_name)` + `apply_event(&event) -> Option<PlaybackSnapshot>`
  folds granular events into one snapshot (queue, position anchors, options,
  track/context). `snapshot()` returns the last value. `owner_device_id` is
  left empty for the host to stamp with its Harmonia device id.
- Helpers: `entity_to_track(&Entity)`, `entity_to_context(&Entity)`,
  `status_from_str`, `repeat_from_str`.

Tests: `cargo test -p harmonia-spotify` (unit tests + local mock HTTP tests).
