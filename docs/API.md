# Harmonia — API contract (v1)

This document describes the wire contract implemented in
`crates/harmonia-protocol`. Rust structs are the source of truth; JSON uses
`snake_case`. All timestamps are Unix epoch **milliseconds** (`i64`).

- Base URL: `https://<host>` (local development: `http://127.0.0.1:8787`).
- REST prefix: `/v1`. JSON bodies unless stated. Max body 128 KiB.
- Authenticated REST calls use `Authorization: Bearer hmn_at_...`.
- Errors use HTTP status + `{ "error": { "code": "...", "message": "..." } }`.
  Codes are listed in `harmonia_protocol::error_codes`.
- The WebSocket is `wss://<host>/v1/ws` (ws for local dev) with the same
  `Authorization` header. Tokens never go in URLs.

## Public endpoints

| Method | Path | Body / query | Response |
| --- | --- | --- | --- |
| GET | `/healthz` | — | `200 {"status":"ok","version":"0.1.0"}` |
| GET | `/v1/meta` | — | `200 {"name":"harmonia-backend","version":"0.1.0","protocol_version":1,"spotify_configured":true}` |
| POST | `/v1/auth/device/start` | `DeviceAuthStartRequest {device_name, platform}` | `200 DeviceAuthStart {device_code,user_code,verification_url,expires_in,interval}` |
| GET | `/device` | `?code=ABCD-EFGH` | HTML sign-in page (no-store, CSP) |
| POST | `/v1/auth/device/poll` | `{device_code}` | `200 DevicePollResponse` |
| POST | `/v1/auth/mobile/start` | `{device_name}` | `200 MobileAuthStart {auth_url,state}` |
| POST | `/v1/auth/mobile/exchange` | `{exchange_code,device_name,platform}` | `200 TokenPair` |
| POST | `/v1/device/refresh` | `{refresh_token}` | `200 TokenPair` |
| POST | `/v1/pairing/claim` | `{token,device_name,platform}` | `200 TokenPair` |
| GET | `/v1/auth/spotify/start` | `?flow=device&code=...` or `?flow=mobile&...` (internal) | `302` to Spotify |
| GET | `/v1/auth/spotify/callback` | `?code&state` | `302` to `/device?...` or `harmonia://auth/callback?...`; HTML errors |

### Device sign-in flow (desktop)

1. `POST /v1/auth/device/start` with `{ "device_name": "Studio PC", "platform": "windows" }`.
2. Open `verification_url` (`${PUBLIC_URL}/device?code=ABCD-EFGH`) in the browser.
3. User presses **Continue with Spotify**; the backend runs OAuth (state + PKCE)
   and marks the device code approved. The page says to return to Harmonia.
4. Desktop polls `POST /v1/auth/device/poll` every `interval` seconds:
   - `200 {"status":"pending","interval":2}`
   - `200 {"status":"slow_down","interval":4}` (polled too fast; back off)
   - `200 {"status":"approved","token":{...TokenPair}}`
   - `410` / error code `device_code_expired` after 10 minutes.
   - Unknown code: `404 not_found`.
5. The desktop stores the token pair in Windows Credential Manager.

`verification_url` is generated as `${PUBLIC_URL}/device?code=<user_code>`.

### Mobile sign-in fallback

1. `POST /v1/auth/mobile/start` `{ "device_name": "iPhone" }` → `{auth_url,state}`.
   `auth_url` starts with `${PUBLIC_URL}/v1/auth/spotify/start?...` and already
   contains the OAuth state/PKCE.
2. iOS opens `auth_url` in `ASWebAuthenticationSession(callbackURLScheme: "harmonia")`.
3. After Spotify OAuth, backend redirects to
   `harmonia://auth/callback?code=<exchange_code>&state=<state>`.
4. iOS verifies `state` equals the value from step 1, then calls
   `POST /v1/auth/mobile/exchange` with `{exchange_code, device_name, platform:"ios"}`.
   The exchange code is single-use and expires after 120 seconds.

### TokenPair

```json
{
  "access_token": "hmn_at_…",
  "refresh_token": "hmn_rt_…",
  "access_expires_at": 1790000000000,
  "refresh_expires_at": 1792500000000,
  "device": {"id":"uuid","name":"Studio PC","platform":"windows","online":true,"is_current":true,"created_at":0,"last_seen_at":0},
  "account": {"id":"uuid","display_name":"Listener","avatar_url":null,"created_at":0},
  "spotify": {"id":"spotify-user","display_name":"Listener","image_url":null,"product":null},
  "server_time": 1789996400000
}
```

`POST /v1/device/refresh` rotates the refresh token: the old refresh token is
revoked immediately. Reuse of an already rotated refresh token revokes every
token for that device and returns `401 unauthorized`. Clients must serialize
refreshes (single-flight) and save the new pair atomically.

## Authenticated endpoints

All require `Authorization: Bearer <access_token>` unless noted. Devices sign
in independently and cannot revoke each other: `DELETE /v1/devices/{id}` only
accepts the caller's own device id (sign out on the other device instead).
Signing out pauses shared playback: the backend sends a `pause` command to
another online playback owner, persists and broadcasts a paused snapshot (or
an idle snapshot when the leaving device owned playback), and makes a
best-effort Spotify pause request.

| Method | Path | Body / query | Response |
| --- | --- | --- | --- |
| GET | `/v1/me` | — | `MeResponse {account,spotify,devices,current_device_id,server_time}` |
| POST | `/v1/logout` | — | `204` (revokes the calling device, closes its WS, pauses playback and broadcasts the paused/idle snapshot; requests an online playback owner to pause) |
| DELETE | `/v1/devices/{id}` | — | `204` only when `{id}` is the calling device (same effect as logout and broadcasts `devices_changed`); any other device returns `403 forbidden` |
| POST | `/v1/pairing/sessions` | optional `{device_name}` | `201 PairingSession {id,payload,qr_svg,expires_at,expires_in_secs}` |
| POST | `/v1/pairing/sessions/{id}/cancel` | — | `204` (idempotent while unclaimed) |
| GET | `/v1/catalog/home` | — | `HomeFeed` |
| GET | `/v1/catalog/search` | `?q=&type=track,album,artist,playlist&limit=5&offset=0` | `SearchResults` |
| GET | `/v1/catalog/library` | — | `LibrarySnapshot` |
| GET | `/v1/catalog/playlists/{id}` | `?offset=0&limit=50` | `PlaylistDetail` |
| POST | `/v1/catalog/playlists` | `{name,description?,public?}` | `201 PlaylistSummary` |
| POST | `/v1/catalog/playlists/{id}/items` | `{uris:[...],position?}` | `201 SnapshotIdResponse` |
| DELETE | `/v1/catalog/playlists/{id}/items` | `{uris:[...],snapshot_id?}` | `200 SnapshotIdResponse` |
| PUT | `/v1/catalog/playlists/{id}/items` | `{range_start,insert_before,range_length?,snapshot_id?}` | `200 SnapshotIdResponse` |
| GET | `/v1/catalog/albums/{id}` | — | `AlbumDetail` |
| GET | `/v1/catalog/artists/{id}` | — | `ArtistDetail` |
| GET | `/v1/catalog/tracks/{id}` | — | `Track` |
| GET | `/v1/catalog/library/contains` | `?uris=uri1,uri2` (max 40) | `{saved:[bool]}` |
| PUT | `/v1/catalog/library` | `{uris:[...]}` (max 40) | `204` |
| DELETE | `/v1/catalog/library` | `{uris:[...]}` (max 40) | `204` |
| GET | `/v1/playback/connect-devices` | — | `{devices:[ConnectDevice]}` |
| POST | `/v1/playback/handoff` | `{device_id,play?}` | `204` |
| GET | `/v1/player/state` | — | `SpotifyPlayerState` |
| POST | `/v1/player/play` | `{device_id?,uris?,context_uri?,offset_uri?,position_ms?}` | `204` |
| POST | `/v1/player/pause` | `{device_id?}` | `204` |
| POST | `/v1/player/next` | `{device_id?}` | `204` |
| POST | `/v1/player/previous` | `{device_id?}` | `204` |
| POST | `/v1/player/seek` | `{device_id?,position_ms}` | `204` |
| POST | `/v1/player/volume` | `{device_id?,volume:0..100}` | `204` |
| POST | `/v1/player/shuffle` | `{device_id?,enabled}` | `204` |
| POST | `/v1/player/repeat` | `{device_id?,mode:"off"|"context"|"track"}` | `204` |
| POST | `/v1/player/queue` | `{device_id?,uri}` | `204` |
| GET | `/v1/history` | `?limit=50&offset=0` | `HistoryPage {entries,total}` |
| DELETE | `/v1/history` | — | `204` |
| PUT | `/v1/sync/mode` | `{enabled}` | `SyncSettings {sync_enabled,playback_device_id}` |
| PUT | `/v1/sync/device` | `{device_id}` | `SyncSettings` |
| GET | `/v1/library/tracks` | — | `LibraryTracksResponse {tracks,total}` |
| POST | `/v1/library/tracks` | `?title=&artist=&album=&filename=` with raw audio body (max 40 MiB) | `201 LibraryTrack` |
| DELETE | `/v1/library/tracks/{id}` | — | `204` |
| GET | `/v1/library/tracks/{id}/audio` | optional `Range: bytes=start-end` | audio bytes (`200`/`206`/`416`) |
| GET | `/v1/library/tracks/{id}/visualizer` | — | baked visualizer binary (`HMLV` v1) |
| GET | `/v1/ws` (WebSocket upgrade) | — | WebSocket |

Notes:
- `GET /v1/playback/connect-devices` returns Spotify Connect devices, including
  the desktop Soloist device and any phone running the official Spotify app.
- `POST /v1/playback/handoff` calls Spotify `PUT /me/player` with
  `{device_ids:[device_id], play: play.unwrap_or(true)}`.
- `POST /v1/player/*` calls the matching Spotify Web API endpoint with
  `?device_id=` when `device_id` is present. Validate `uris` max 100,
  `context_uri` and `uris` mutually exclusive, volume ≤ 100, seek position ≥ 0.
- Spotify errors map to Harmonia errors: 401 → refresh Spotify token once and
  retry, 403 → `spotify_premium_required` or `forbidden` with Spotify's
  message, 404 on player endpoints → `spotify_device_not_found`, 429 →
  `spotify_rate_limited`, 5xx → `upstream_error`.
- `GET /v1/ws` without a valid bearer token returns `401` before upgrade.
  Optional `?since_revision=` is not needed; `sync_state` always arrives.
- Unknown `/v1/*` routes return JSON `404 not_found`. Request bodies over the
  limit return `413`. Malformed JSON returns `400 bad_request`.
- CORS is not enabled. Native clients call the API directly; no browser
  cross-origin access is permitted.

### Pairing in detail

`POST /v1/pairing/sessions` (auth, desktop):
```json
201 {
  "id": "uuid",
  "payload": "harmonia://pair?v=1&url=https%3A%2F%2Fmusic.example.com&token=<43 chars base64url>",
  "qr_svg": "<svg …>…</svg>",
  "expires_at": 1790000120000,
  "expires_in_secs": 120
}
```
The backend stores only `SHA-256(token)`. `qr_svg` is generated from `payload`
with the `qrcode` crate (SVG renderer, no external image fetch). Never log
`payload`, `qr_svg` or `token`.

`POST /v1/pairing/claim` (no auth):
```json
{ "token": "<43 chars base64url>", "device_name": "iPhone", "platform": "ios" }
```
- Checks hash lookup, `expires_at > now`, `claimed_at IS NULL`,
  `cancelled_at IS NULL` atomically (`UPDATE … WHERE claimed_at IS NULL …`).
- Creates a new device + token pair on the session's account and returns
  `TokenPair`.
- Errors: `410 pairing_expired`, `409 pairing_used`, `404 not_found`,
  `429 rate_limited`. Rate limit: 30 requests / 5 minutes per IP.
- Broadcasts `device_paired {device}` and `devices_changed` to the account.
- A QR link for a signed-in desktop always has a linked account (or at least
  a Harmonia account created at first sign-in). If the account has no Spotify
  link yet, the returned `TokenPair.spotify` is `null`; the app directs the
  user to connect Spotify.

### Sync mode and playback device

- `PUT /v1/sync/mode {"enabled": false}` turns the shared session off for the
  whole account: each device plays its own music independently. Turning it
  back on publishes a clean idle shared snapshot first (if any existed), so
  stale playback never reappears. Both devices learn the change from a
  broadcast `sync_state`.
- `PUT /v1/sync/device {"device_id": "..."}` chooses which signed-in device
  plays the shared session while synced (`404 not_found` for a device outside
  the account). Changing to a different device clears the shared snapshot
  (idle snapshot broadcast, revision increments) and updates `playback_device_id`;
  the chosen device then publishes its own playback.
- `SyncSettings` is `{"sync_enabled": true, "playback_device_id": "uuid" | null}`.

### Server music library

- Uploads are account-scoped and need `Authorization: Bearer hmn_at_...`.
  `POST /v1/library/tracks` takes a raw audio body with `title`, optional
  `artist`/`album` and `filename` query parameters. Supported extensions:
  `mp3`, `m4a`, `mp4`, `wav`, `flac`; files are limited to 40 MiB and 60
  minutes. The server decodes the audio, computes baked visualiser frames,
  then returns `201 LibraryTrack`:
  `{id, uri:"library:<id>", title, artist, album, duration_ms, size_bytes,
  format, mime_type, sample_rate, visualizer_fps:30, visualizer_frames,
  created_at, uploaded_by_device_name}`. Invalid or unsupported audio returns
  `422 validation_error`; an oversized body returns `413 too_large`.
- `GET /v1/library/tracks/{id}/audio` returns the audio with
  `Accept-Ranges: bytes`. A single `Range: bytes=start-end`, `bytes=start-` or
  `bytes=-suffix` returns `206 partial_content` with `Content-Range` and
  `Content-Length`; an unsatisfiable range returns `416` with
  `Content-Range: bytes */<total>`.
- `GET /v1/library/tracks/{id}/visualizer` returns the baked frame file
  (`application/octet-stream`, `Cache-Control: private, max-age=3600`,
  `X-Harmonia-Visualizer: baked-v1`). Format (`HMLV` v1, little-endian):
  20-byte header `HMLV`, version u8 (1), fps u8 (30), bands u8 (64),
  waveform u8 (128), frame_count u32, duration_ms u32, sample_rate u32; then
  each frame is 196 bytes: 64 band bytes (`u8 / 255`), 128 waveform bytes
  (`i8 / 127`), rms u8, peak u8, energy u8, flags u8 (bit 0 = beat). Frames
  are produced with the same analyser settings as live desktop frames.
- Songs and files are isolated per account; other accounts get `404`.

### Settings document

`HarmoniaSettings` (all fields optional on decode, defaults shown):
```json
{
  "visualizer": {"mode":"spectrum","palette":"lantern","sensitivity":1.0,"smoothing":0.72,"mirror":false},
  "playback": {"default_connect_device_id":null,"launch_soloist_on_start":true,"seek_step_ms":15000,"volume_step":5},
  "appearance": {"reduce_motion":false,"rail_collapsed":false}
}
```
Modes: `spectrum`, `bloom`, `ribbon`, `drift`, `horizon`.
Palettes: `lantern`, `tidal`, `orchid`, `coral`, `mono`.
Server clamps with `HarmoniaSettings::sanitized()` before storing.

## WebSocket messages

Every frame is a JSON text frame shaped by `ClientMessage` / `ServerMessage`
in `harmonia-protocol/src/ws.rs`. Maximum frame 128 KiB. Unknown message types
receive `error {code:"bad_request"}`; the connection stays open. Message flood
limit: 120 messages / 10 s per connection (then close `1008`). Visualizer
frames have a separate drop-only cap of 45 frames / s and do not count toward
the general flood limit.

### Sequence

```
client                                  server
  ── WS upgrade + Authorization ─────────▶
  ◀──────────── hello ───────────────────
  ◀──────────── sync_state ──────────────
  ── request_sync (optional) ────────────▶
  ◀──────────── sync_state ──────────────
  ── playback_state {snapshot} ──────────▶  (owner publishes)
  ◀──────────── playback_snapshot ───────  (broadcast to all)
  ── remote_command {command_id,...} ────▶  (controller)
  ◀──────────── playback_command ────────  (routed to target)
  ◀──────────── playback_snapshot ───────  (target publishes new state)
  ── command_result {command_id,ok} ─────▶  (target; optional)
  ◀──────────── command_ack ─────────────  (controller)
```

### Server messages

```json
{"type":"hello","protocol_version":1,"server_time":1789996400000,"account":{...},"spotify":{...},"current_device":{...},"devices":[...],"latest_revision":12}
{"type":"pong","nonce":7}
{"type":"sync_state","playback":{...PlaybackSnapshot|null...},"playback_revision":12,"settings":{...HarmoniaSettings...},"settings_updated_at":1789996300000,"sync_enabled":true,"playback_device_id":"pc-uuid"}
{"type":"playback_snapshot","snapshot":{...}}
{"type":"playback_command","command_id":"c-1","from_device_id":"phone-uuid","from_device_name":"iPhone","command":{"action":"set_volume","volume":42}}
{"type":"command_ack","command_id":"c-1","ok":true,"error":null}
{"type":"settings_snapshot","settings":{...},"updated_at":1789996300000}
{"type":"devices_changed","devices":[...]}
{"type":"device_paired","device":{...}}
{"type":"device_online","device_id":"...","online":true}
{"type":"history_stored","id":"uuid","played_at":1789996300000}
{"type":"visualizer_watch_state","active":true}
{"type":"visualizer_frame","from_device_id":"pc-uuid","from_device_name":"Studio PC","sent_at_ms":1789996400000,"frame":{"bands":[0.12,...64],"waveform":[...128],"rms":0.2,"peak":0.6,"beat":false,"energy":0.31,"sample_rate":48000}}
{"type":"error","code":"bad_request","message":"…"}
```

`hello.devices[].online` and `device_online` reflect live WS connections.
`sync_state.playback` is the last snapshot stored for the account.

### Client messages

```json
{"type":"ping","nonce":7}
{"type":"request_sync"}
{"type":"playback_state","snapshot":{...}}
{"type":"remote_command","target_device_id":null,"command_id":"c-1","command":{"action":"set_volume","volume":42}}
{"type":"command_result","command_id":"c-1","ok":true,"error":null}
{"type":"settings_update","settings":{...}}
{"type":"history_append","entry":{"track":{...Track...},"played_at":1789996300000}}
{"type":"visualizer_watch","active":true}
{"type":"visualizer_frame","frame":{"bands":[...64 0..1 values...],"waveform":[...128 -1..1 values...],"rms":0.2,"peak":0.6,"beat":false,"energy":0.31,"sample_rate":48000}}
```

Server rules:
- On `playback_state`, ignore client-supplied `owner_device_id`,
  `owner_device_name`, `updated_at`, `revision`. Stamp owner from the
  connection, `updated_at = now`, `revision += 1`, store, broadcast
  `playback_snapshot` to every other connection, remember the sender as
  playback owner. Send `playback_snapshot` to the sender too only if needed
  for reconciliation; clients must tolerate receiving their own snapshot.
  Recommended: broadcast to all except sender. While `sync_enabled` is false
  the message is ignored (devices play independently). While synced, only
  the chosen `playback_device_id` may publish; if no device is chosen yet the
  publisher becomes the chosen device (sync_state is rebroadcast).
- On `remote_command` with sync disabled: reply `command_ack {ok:false,
  error:"sync_disabled"}`. While synced, a missing target resolves to
  `playback_device_id` (or the stored snapshot owner).
- On `settings_update`: sanitize, store, increment settings timestamp, send
  `settings_snapshot` to all *other* connections. (Sender already has it.)
- On `history_append`: validate track fields (uri starts with `spotify:track:`,
  `local:` or `library:`; title ≤ 300 chars), stamp owner from connection, store, reply
  `history_stored`. Do not broadcast the full entry (clients refetch REST).
- On `visualizer_watch {active}`: register or remove this connection in the
  account's watcher set. When the aggregate `any watcher active` value changes,
  broadcast `visualizer_watch_state` to the account's other connections. A
  new connection receives `visualizer_watch_state {active:true}` only if a
  watcher is already active. While sync is disabled, `active:true` is answered
  with `visualizer_watch_state {active:false}` and no watcher is registered.
- On `visualizer_frame {frame}`: validate exactly 64 finite `bands` in `0..=1`,
  128 finite `waveform` values in `-1..=1`, finite `rms`/`peak`/`energy` in
  `0..=1`, `sample_rate <= 192000`, and (if present) boolean `beat`. Relay as
  `visualizer_frame` (with sender device id/name and `sent_at_ms` stamped by
  the server) only to active watcher connections of the same account, never
  back to the sender. Frames are drop-only above 45/s, are not stored, and
  never include audio samples. Invalid frames get `bad_request`. Frames are
  silently dropped while sync is disabled or when a different device is the
  chosen playback device. Uploaded library songs do not use the live relay:
  their visualizer data is baked on upload and served over REST.
- On `remote_command`: validate `command_id` 1..=64 chars. If no target, use
  the account's last playback owner; if none or target offline → send
  `command_ack {ok:false,error:"target_offline"}`. If target is the sender →
  ack with `bad_request`. Otherwise forward `playback_command` to target and
  track `(command_id → requester connection)` for relay when target sends
  `command_result`. Expire pending acks after 15 s and answer
  `command_ack {ok:false,error:"command_timeout"}`.
- On disconnect: broadcast `device_online {online:false}`. Pending commands
  targeting the disconnected device get `command_ack {ok:false,error:"target_offline"}`.
  Remove the connection from the watcher set and broadcast updated
  `visualizer_watch_state` if the aggregate changed. The same cleanup happens
  when a socket closes because its device or access token was revoked, so a
  disconnected client can never keep a laptop capturing audio.
- `request_sync` → send `sync_state` to requester only.

### PlayerCommand wire shapes

```json
{"action":"play","uri":null}
{"action":"play","uri":"spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"}
{"action":"pause"}
{"action":"next"}
{"action":"previous"}
{"action":"seek","position_ms":30000}
{"action":"set_volume","volume":50}
{"action":"set_shuffle","enabled":true}
{"action":"set_repeat","mode":"context"}
{"action":"add_to_queue","uri":"spotify:track:6rqhFgbbKwnb9MLmUQDhG6"}
{"action":"activate"}
{"action":"deactivate"}
```

### PlaybackSnapshot wire shape

```json
{
  "owner_device_id": "uuid",
  "owner_device_name": "Studio PC",
  "source": "soloist",
  "status": "playing",
  "track": {
    "id":"2JRo0gjbX4GrCqBYdRohoo","uri":"spotify:track:2JRo0gjbX4GrCqBYdRohoo",
    "title":"My Song","artists":[{"id":"…","name":"Artist"}],
    "album":{"id":"…","name":"Album","cover_url":"https://…"},
    "cover_url":"https://…","duration_ms":210000,"explicit":false,"preview_url":null,"is_playable":true
  },
  "context": {"uri":"spotify:playlist:…","kind":"playlist","title":"Today's Top Hits","cover_url":null},
  "position": {"position_ms":45000,"timestamp_ms":1789996400000,"speed":1.0},
  "volume": 65,
  "shuffle": false,
  "repeat": "off",
  "queue": {"previous":[],"upcoming":[{"uid":"…","source":"context","track":{...Track...}}]},
  "updated_at": 1789996400000,
  "revision": 13
}
```
`position.timestamp_ms` uses the backend server clock for snapshots after
they pass through the backend. Desktop Soloist events use the local clock
until synced; the backend rewrites `timestamp_ms`/`position_ms` consistently
only by storing the snapshot as received. Clients compute a server-clock
offset from `hello.server_time` and `token.server_time`.

## Local desktop bridge

See `docs/DESKTOP_BRIDGE.md`. The Tauri host is the only component that talks
to Soloist, the backend WS, Windows Credential Manager and WASAPI process loopback.
