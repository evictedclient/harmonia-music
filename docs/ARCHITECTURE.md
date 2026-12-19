# Harmonia — architecture

## Goals

- Fast native listening on Windows with Spotify Soloist as the playback engine.
- A phone companion that logs in by scanning a QR code, controls the desktop in
  real time, plays independently (the official Spotify app without Spotify
  Connect, local files, or server songs), and can hand a Spotify track to the
  phone without losing the song.
- Real-time audio-reactive visuals with a small CPU and memory cost.
- One lightweight backend that runs on a free Oracle Cloud VM.
- Everything buildable from Windows: macOS GitHub runners produce the unsigned
  sideloadable iOS IPA; no Mac, TestFlight or paid Apple account is required.

## System map

```
                          ┌─────────────────────────────────────────┐
                          │        Oracle Cloud VM / Docker          │
                          │  harmonia-backend (Axum + SQLite + WS)   │
                          │  Caddy: HTTPS + reverse proxy            │
                          │  Spotify OAuth, encrypted token vault    │
                          └───────┬──────────────────────────┬──────┘
                    HTTPS + WSS   │                          │  HTTPS + WSS
                ┌─────────────────┴────────┐      ┌──────────┴─────────────┐
                │  Windows desktop         │      │  iPhone (Harmonia iOS) │
                │  Tauri 2 + Rust          │      │  SwiftUI + Rust FFI    │
                │  ┌────────────────────┐  │      │  QR scan → device token│
                │  │ Web UI (TS/CSS)    │  │      │  Sync WS client        │
                │  │ Canvas visualiser  │  │      │  Local AVAudioEngine   │
                │  └───────┬────────────┘  │      │  No Spotify Connect    │
                │  Rust host: Soloist WS,  │      │  Sync WS + REST        │
                │  backend WS, Spotify API,│      └──────────┬─────────────┘
                │  WASAPI process loopback, FFT │                 │
                │  ┌────────────────────┐  │                 │
                │  │ Spotify Soloist.exe│  │                 │
                │  │  (user supplied)   │  │                 │
                │  └─────────┬──────────┘  │                 │
                └────────────┼─────────────┘                 │ optional:
                             │ WASAPI process loopback         ▼ deep link spotify:
                             ▼                          official Spotify app
                        Speakers                       (plays on the iPhone)
```

### Components

| Path | Language | Role |
| --- | --- | --- |
| `crates/harmonia-protocol` | Rust | REST/WS/settings/QR contracts only. No runtime dependencies. |
| `crates/harmonia-core` | Rust | Pure playback logic: position interpolation, local queue with shuffle/repeat. Linked by desktop and iOS FFI. |
| `crates/harmonia-spotify` | Rust | Typed Spotify Web API client (2026 surface), OAuth PKCE helpers, Soloist WebSocket client and event/command types. |
| `crates/harmonia-audio` | Rust | FFT spectrum/waveform/beat analyser (`rustfft`) and Windows WASAPI process loopback capture. Pure DSP builds on every platform. |
| `crates/harmonia-backend` | Rust | Axum API, SQLite storage, pairing, OAuth broker, encrypted Spotify token vault, WebSocket hub. |
| `crates/harmonia-ffi` | Rust | C ABI static library for iOS: pairing URI parsing, position maths, queue, FFT analyser. |
| `apps/desktop/src-tauri` | Rust | Tauri 2 host: Soloist process manager, backend sync client, catalog proxy, visualiser emitter, keyring storage, audio capture control, LRCLIB lyrics lookup, custom window chrome (undecorated window, DWM rounded corners), SMTC media session with cover thumbnail. |
| `apps/desktop` | TypeScript/CSS | Harmonia UI (vanilla TS + Vite, no framework runtime), custom title bar, Canvas2D visualiser, stage/overlay lyrics cards, dev-only fixture bridge. |
| `apps/ios` | Swift/SwiftUI | QR scanner, sign-in, library/search, remote, player, devices, local player, visualiser. Linked with `libharmonia_ffi.a`. `SystemNowPlaying` publishes iOS Now Playing/Lock Screen metadata, cover art and remote commands for every playback route; `LyricsController`/`LyricsView` add the Now Playing LRCLIB lyrics card. |
| `deploy/` | Docker/YAML/docs | Oracle Cloud VM deployment: Dockerfile, Compose, Caddy, systemd/notes. |

### Dependency graph

```
harmonia-protocol
   ├── harmonia-core ─────────────┬── harmonia-ffi (staticlib for iOS)
   │                              └── harmonia-desktop
   ├── harmonia-spotify ──────────┬── harmonia-backend
   │        (Web API + Soloist)   └── harmonia-desktop
   ├── harmonia-audio (DSP; Windows loopback cfg-gated)
   │        └── harmonia-ffi, harmonia-desktop
   └── harmonia-backend ── HTTP/WSS ── desktop + iOS
```

No crate depends on another client. The backend never depends on desktop or
iOS code. The iOS app only links `harmonia-ffi` (which depends on
`harmonia-protocol`, `harmonia-core`, `harmonia-audio` with no network or
Tokio runtime), keeping the IPA small and buildable on a macOS runner.

## Data flows

### Desktop playback
1. User supplies their own `soloist.exe` path and API key (stored in Windows
   Credential Manager). Harmonia starts it with `--ws 127.0.0.1:0`, private
   data/cache directories and a device name.
2. Rust reads `ws.addr` and `ws.port` from the data directory, connects to the
   local WebSocket and mirrors Soloist events into `PlaybackSnapshot`.
3. UI commands call Tauri `player_command`; Rust translates `PlayerCommand`
   into Soloist commands (`set_repeat` becomes the two repeat switches).
4. Rust also forwards Soloist state to the backend WS (`playback_state`).
   The backend stamps owner/revision, persists it and broadcasts it.
5. If the current playback owner is another device, `player_command` is sent
   as a WS `remote_command` and the UI updates after the new snapshot arrives.

### Windows media session
- `media_session.rs` (Windows only) publishes the synced playback snapshot to
  the System Media Transport Controls (SMTC) via
  `ISystemMediaTransportControlsInterop::GetForWindow`: title, artist, album,
  playback status, timeline, and the track cover as
  `SystemMediaTransportControlsDisplayUpdater.Thumbnail`. The cover reference
  is built with `RandomAccessStreamReference::CreateFromUri` from the track
  `cover_url` (falling back to the album cover when the track cover is missing
  or unusable) only when it is an HTTPS URL with a host and at most 2048
  characters; Windows fetches the image when a
  media-session reader opens the stream. SMTC play/pause/next/previous/seek
  requests route through the same local Soloist or remote-owner command path
  as the UI. Clearing playback (idle or sign-out) clears the display updater.

### Desktop lyrics
- The WebView CSP allows only IPC connections, so the Rust host fetches
  lyrics (`lyrics_get` in `lyrics.rs`) from LRCLIB: `GET /api/get` with track,
  artist, optional album and rounded duration, then `GET /api/search` as a
  fallback when no exact match exists. Search results more than 5 s from the
  track duration are rejected; entries with lyrics are preferred over
  instrumentals. Requests use a descriptive User-Agent (no API key, no tokens
  or device data) and an 8 s timeout; 429 responses surface `Retry-After`.
- `parse_lrc` turns synced LRC into sorted `LyricLine { time_ms, text }`
  entries (multiple timestamps per line and enhanced word tags handled); the
  result also carries plain lyrics, the instrumental flag, source and matched
  track/artist. The UI caches results in memory per track URI + duration,
  highlights the active line from the interpolated playback position, scrolls
  it into view and seeks on line click. The iPhone app mirrors this with a
  native SwiftUI card in Now Playing (direct LRCLIB lookup, see below).

### iOS Now Playing and lyrics
- `SystemNowPlaying` in `apps/ios/Harmonia/Audio` is the only owner of
  `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter`. `AppModel` pushes title,
  artist, album, duration, elapsed time, playback rate and artwork whenever
  local, library or PC-owned playback changes. Local files use embedded
  artwork; remote tracks download the HTTPS track `cover_url` (falling back to
  the album cover) with a 12 s timeout and a small in-memory cache. Lock-screen
  and Control Center play/pause/toggle, next, previous and seek commands call
  the existing `AppModel` command paths; idle playback and sign-out clear the
  now-playing info.
- The iPhone Now Playing sheet has a lyrics button and `LyricsCardView`.
  `LyricsController` and `LyricsService` call LRCLIB directly over HTTPS
  (`GET /api/get`, then `/api/search` with the same 5 s duration filter, 8 s
  timeout, `Retry-After` handling and User-Agent as the desktop host), parse
  LRC with the same rules (multiple timestamps, `[mm:ss.xx]`, `[mm:ss.xxx]`,
  `[hh:mm:ss.xx]`, enhanced word tags) and cache found results in memory per
  `uri|duration_ms`; not-found results are not cached. The card replaces the
  visualiser controls and Up next while open, highlights and auto-scrolls the
  active line on a 0.25 s timeline, seeks on line tap, and shows plain,
  instrumental, not-found + Try again, loading and error states.

### Windows visualisation
- Audio capture thread uses WASAPI process loopback on Soloist's process tree
  (the `soloist.exe` Harmonia started and its children). It receives only that
  process's render audio, so other apps on the PC never affect the visuals.
  This needs Windows 11 / build 20348 or newer. When Soloist is not running,
  capture stops and the UI says visuals start when Soloist is running; there
  is no system-mix fallback.
- Samples feed a 2048-point Hann-windowed FFT. `harmonia-audio` outputs 64
  log-spaced bands, a 128-point waveform, RMS, peak, beat flag and energy.
- Frames are throttled to ~30 fps and emitted over Tauri events while the local
  UI has enabled the visualiser. The canvas interpolates at display refresh.
- Capture also runs while an iPhone watcher is active, even if the desktop
  Stage is closed. Each frame is sent over the sync WebSocket as a compact
  `visualizer_frame` (64 bands + 128 waveform values, no audio); the backend
  relays it only to watcher connections of the same account and stores
  nothing. When neither the desktop nor any watcher needs visuals, capture
  stops.
- Capture failure never stops playback. The UI shows "Visuals paused" with the
  reason and keeps all controls working.
- No audio is recorded, stored or uploaded.

### Catalog and Spotify OAuth
- The backend is the OAuth client. It uses Authorization Code + PKCE with a
  confidential server-side exchange at `${PUBLIC_URL}/v1/auth/spotify/callback`.
- Access and refresh tokens are encrypted at rest with XChaCha20-Poly1305
  using a 256-bit master key from `HARMONIA_MASTER_KEY`.
- Desktop and iOS never see Spotify tokens. They call the backend's
  `/v1/catalog/*` endpoints with Harmonia bearer tokens; the backend maps
  Spotify JSON to canonical models, caches reads briefly and degrades
  gracefully when a Development Mode app lacks an endpoint.

### Authentication and QR pairing
- **Desktop sign-in:** `POST /v1/auth/device/start` → browser page →
  Spotify OAuth → desktop polls `/v1/auth/device/poll` and receives a device
  token pair. This is a standard device-authorization pattern with the Spotify
  login performed in the browser; Spotify never sees a localhost redirect.
- **QR pairing:** the signed-in desktop creates a 2-minute, single-use pairing
  secret (`POST /v1/pairing/sessions`) and renders the returned QR (SVG).
  The iOS app scans `harmonia://pair?...`, then calls
  `POST /v1/pairing/claim` with the secret. The backend checks the secret
  hash, expiry and single-use flag, then issues a new device token pair on
  the same account. The QR contains no long-lived token. The desktop receives
  `device_paired` over WS.
- **Mobile fallback sign-in:** `POST /v1/auth/mobile/start` returns a Spotify
  authorize URL; `ASWebAuthenticationSession` opens it, the backend redirects
  to `harmonia://auth/callback?code=...`, and the app exchanges the one-time
  code at `POST /v1/auth/mobile/exchange`.
- Device tokens: 256 bits of randomness, prefixed (`hmn_at_`, `hmn_rt_`).
  Only SHA-256 hashes are stored. Access tokens last one hour; refresh tokens
  last 30 days and rotate on every use. Reuse of a rotated token revokes the
  device's tokens.

### Sync and remote control
- One WebSocket per device at `/v1/ws`, authenticated with a bearer header.
- Server sends `hello` then `sync_state` (last playback snapshot, revision and
  settings).
- The device that last published `playback_state` is the playback owner. The
  backend never trusts a client-supplied owner id; it uses the authenticated
  connection and stamps `owner_device_id`, `owner_device_name`, `updated_at`
  and `revision`.
- Remote commands are routed to an explicit target or the current owner. The
  target executes the command against Soloist, its own local players, or (on
  the iPhone) opens the official Spotify app, publishes a new snapshot where
  applicable, and sends `command_result`; the backend relays `command_ack` to
  the controller. Offline targets get an immediate `target_offline` ack.
  The chosen playback device (`playback_device_id`) is authoritative: the
  desktop refuses forwarded commands while unsynced or while another device
  is chosen (except `pause`, a safe backstop on sign-out) and answers with an
  error result instead of touching Soloist.
- Settings use a single account document, last write wins by server receive
  time; numeric fields are clamped. Clients adopt `settings_snapshot` unless
  they have a pending local edit.
- History entries are appended by the owner when a track starts. The backend
  stores them and serves paginated reads at `GET /v1/history`.
- Presence: in-memory map of account → device → live connection. DB stores
  devices; `online` is computed from live connections. On connect/disconnect
  the hub broadcasts `device_online`; on pairing/revocation it broadcasts
  `devices_changed`. Revoking a device closes its live sockets, removes any
  visualizer watcher registration and forces the other clients to refresh
  their device list; a desktop that finds its own device missing clears its
  local session instead of staying in a ghost signed-in state. Signing out a
  device that is the chosen playback device clears `playback_device_id` and
  broadcasts `sync_state`; while synced it also stops shared playback and
  clears an idle snapshot that still names the leaving device (while sync is
  off only the choice is cleared, and re-enabling sync starts from a clean
  session). Other clients that still see a missing chosen device fall back to
  themselves.
- Visualizer relay: watchers are tracked per account and connection in memory.
  `visualizer_watch` toggles a watcher; aggregate changes are announced with
  `visualizer_watch_state` so the PC starts or stops capture. The desktop only
  captures/relays for a watcher while it owns playback, and when playback moves
  the new owner is told to start; the phone accepts frames only from the
  playback owner recorded in its current snapshot, so a second signed-in PC
  cannot inject frames. The phone only asks while Now Playing is visible, the
  app is active and the PC owns a playing track.

### Client updates
- The Windows app uses the official Tauri v2 updater. Releases are signed with
  a minisign key whose public half is in `tauri.conf.json`; the private key is
  only in GitHub Actions secret `TAURI_SIGNING_PRIVATE_KEY` (and a local backup
  outside the repository).
- The desktop release workflow attaches `latest.json` plus the signed NSIS
  installer and its `.sig` to a normal (non-prerelease) GitHub release at
  `https://github.com/evictedclient/harmonia-music`. The app checks the manifest
  shortly after start-up and every six hours, verifies the signature on
  download, installs and relaunches automatically on Windows. Settings →
  Account exposes manual check and install actions.
- Sideloaded iOS builds cannot replace themselves. The iPhone app checks the
  GitHub releases API for a newer version, then shows release notes and links
  to the release page and `.ipa` download; the user reinstalls over the app
  with SideStore, AltStore or Sideloadly and keeps local data.

### Device sync, playback device and server songs
- The account has a sync mode (`sync_enabled`) and a chosen playback device
  (`playback_device_id`). Sync / Unsync buttons in the desktop top bar/Devices
  modal and the iPhone Now Playing/Devices tab call `PUT /v1/sync/mode`;
  choosing the PC or the iPhone calls `PUT /v1/sync/device`. The backend
  broadcasts `sync_state` with both fields to every device.
- While synced, only the chosen device may publish `playback_state`; the other
  device shows that snapshot and sends `remote_command`. Changing the chosen
  device broadcasts an idle snapshot so the newly chosen device can publish
  its own state; the old device pauses (desktop pauses Soloist; iPhone stops
  its own players). While unsynced, the backend ignores `playback_state`,
  answers `remote_command` with `sync_disabled` and does not relay live
  visualizer frames; each device plays its own music.
- Desktop `apply_sync_settings` stops Harmonia's Soloist process whenever
  another device is the chosen playback device, even while sync is off.
  Soloist is paused first, then stopped so the PC disappears from Spotify's
  device list and mobile Spotify no longer auto-connects to the desktop.
  `HostState.soloist_suspended` records that Harmonia stopped it; choosing the
  PC again (or turning sync off) restarts Soloist off the WebSocket task, and
  `soloist::start` refuses to run while another device is chosen in sync mode
  (with a post-connect re-check). Soloist that Harmonia did not start is never
  killed. Starting PC playback while unsynced restarts Soloist and reclaims
  `playback_device_id` for the PC.
- Switching the chosen device from the PC to the iPhone (`sync_set_device`)
  captures the Spotify track Soloist was on and sends a remote `play` command
  to the iPhone after the switch; `sync_set_enabled` does the same when
  enabling sync with the iPhone already chosen. The desktop also handles a
  `sync_state` that moves playback away from the PC (for example when the
  iPhone's **Play from** picker changes the device), sending the playing
  Spotify track to the newly chosen device once (same device + track within
  8 seconds is deduplicated). On the iPhone, choosing **This iPhone** while
  the PC plays captures the shared Spotify track and opens it in the official
  Spotify app; the iPhone also opens remote `play` commands in Spotify, so a
  Spotify song moves from Soloist to the phone with no upload and no Spotify
  Connect call.
### Phone Spotify without Spotify Connect
- The iPhone app does not call Spotify Connect endpoints
  (`/v1/playback/connect-devices`, `/v1/playback/handoff`, `/v1/player/*`)
  and has no Connect device picker or polling. Spotify songs tapped on the
  phone call `PUT /v1/sync/device` for this iPhone (also while unsynced, so
  the backend broadcasts `sync_state` and the PC steps aside without enabling
  sync), stop local/server players, and open `spotify:<type>:<id>` in the
  official Spotify app (`openSpotifyApp(uri:)`). The Spotify app plays on the
  phone itself. A short same-URI debounce ignores duplicate open requests when
  the PC handoff and the phone tap fire together; a rejected open is forgotten
  so a retry works.
- `startSpotifyOnPhone` makes the iPhone the chosen device first, then opens
  the Spotify app; **Play from → This iPhone**, the Playback target sheet, the
  Devices Spotify row and the Now Playing empty state all use this path.
- The backend Connect proxy endpoints remain for the desktop UI and other
  clients, but the iPhone flow does not use them.
- Handoff PC → phone: the desktop captures the current Soloist Spotify URI on
  a chosen-device switch and sends `PlayerCommand::Play { uri }` over
  Harmonia's sync WebSocket. The iPhone opens that URI in the official
  Spotify app and acknowledges the command. No Spotify Web API call is made
  for this handoff.
- Harmonia cannot read or control playback inside the Spotify app. The iPhone
  ignores phone-owned server snapshots, shows no fake track, and answers
  non-open remote commands while Spotify is unmanaged with a clear error.
  Local files and Harmonia library songs still publish `PlaybackSnapshot`
  and accept remote commands when the iPhone is chosen.
- Harmonia library: the iPhone uploads audio over `POST /v1/library/tracks`
  (raw body, max 40 MiB, MP3/M4A/MP4/WAV/FLAC). The backend streams the upload
  to `<library_dir>/<account_id>/<id>.<ext>` (default `library` next to the
  SQLite file, `/data/library` in Docker), decodes it with Symphonia in a
  blocking worker, mixes to mono PCM and feeds the shared `harmonia-audio`
  `Analyzer` at a fixed 30 fps schedule (2048-sample silent prime, then chunks
  of `rate / 30` samples). Frames are quantised to the `HMLV` v1 binary
  (20-byte header + 196 bytes per frame: 64 bands u8, 128 waveform i8,
  rms/peak/energy u8, beat flag). The iPhone decodes it in `BakedVisualizer`
  and drives the visualiser from the playback position at 30 fps, so server
  songs show visuals without a PC or sync. Audio streams from
  `GET /v1/library/tracks/{id}/audio` with Range support; the iPhone downloads
  a song once into its cache and plays it with AVPlayer.
- For local files, iOS uses its own AVAudioEngine pipeline; no Spotify or
  backend dependency is needed once signed in/paired for sync.

## Storage (backend SQLite)

| Table | Purpose |
| --- | --- |
| `accounts` | Harmonia account (id, display name, avatar, timestamps). One active Spotify link per account (or created on first Spotify login). |
| `spotify_links` | account_id, Spotify user id, encrypted token bundle, scopes, updated_at. |
| `devices` | id, account_id, name, platform, token hashes? Separate `device_tokens`. created_at, last_seen_at, revoked_at. |
| `device_tokens` | id, device_id, token_hash, kind (access/refresh), expires_at, rotated_from, revoked_at, created_at. |
| `oauth_states` | state hash, PKCE verifier (encrypted or short-lived), flow (device/mobile), return info, expires_at, consumed_at. |
| `device_codes` | device_code_hash, user_code, device_name, platform, status, approved_account_id, expires_at, interval_secs, last_polled_at. |
| `pairing_sessions` | id, account_id, secret_hash, created_by_device_id, expires_at, claimed_at, claimed_by_device_id, cancelled_at. |
| `sync_state` | account_id PK, playback_json, playback_revision, settings_json, settings_updated_at, sync_enabled (default 1), playback_device_id. |
| `library_tracks` | id, account_id, title, artist, album, file_name, format, mime_type, size_bytes, duration_ms, sample_rate, visualizer_fps, visualizer_frames, uploaded_by_device_id, uploaded_by_device_name, created_at. |
| `history` | id, account_id, owner_device_id, owner_device_name, played_at, track_json. |
| `mobile_exchange_codes` | code_hash, account_id, device_name, expires_at, consumed_at. |

SQLite runs in WAL mode with foreign keys and a busy timeout. The persistent
volume is `/data`: it holds `harmonia.db` and `library/` (uploaded audio and
baked visualizer files). Back up the whole volume (see `docs/DEPLOYMENT.md`).

## Security model

- TLS terminates at Caddy; the backend only listens on the Docker network.
- Secrets: only `HARMONIA_MASTER_KEY`, `SPOTIFY_CLIENT_SECRET`,
  `SPOTIFY_CLIENT_ID`, `PUBLIC_URL` and optional admin settings come from env.
  No secret is committed, logged or returned to clients. `.env` files are
  ignored by git.
- Tokens: 256-bit random, stored hashed with SHA-256, compared via DB lookup;
  refresh tokens rotate with reuse detection. Raw pairing secrets and device
  codes are never stored.
- OAuth: server-side state (hashed) + PKCE S256 + exact redirect URI; state
  expires and is single-use. HTML callback pages escape all dynamic values,
  set CSP and `Cache-Control: no-store`.
- Rate limits: per-IP limits on auth/pairing endpoints and per-device WS
  message limits. Body size limit 128 KiB (REST), 256 KiB (WS).
- Remote commands are validated against the target device's account and the
  command schema; clients cannot set owner ids or forge history owners.
- Desktop secrets (device token, Soloist key) live in Windows Credential
  Manager through the `keyring` crate, never in settings JSON.
- iOS tokens live in the Keychain (own app only, no access groups).
- Visualiser audio stays in RAM in the capture thread; live relay frames are
  never stored. Uploaded library songs are stored on the server on purpose
  (the user's own files) under `/data/library/<account_id>/`; audio streaming,
  visualizer downloads and deletes all check the bearer token and account id,
  so one account cannot read another account's library.
- Library uploads are capped at 40 MiB and 60 minutes; text metadata is
  length-checked and control characters are rejected; the body is streamed
  to disk and aborted as soon as the limit is crossed.
- `.ipa` is unsigned; signing happens locally with the user's own Apple ID in
  SideStore/AltStore/Sideloadly.

## Performance decisions

- Rust on every hot path: Soloist WS, sync WS, JSON, SQLite, FFT, WASAPI process loopback.
- Small UI runtime: vanilla TypeScript + Vite; no React/Vue runtime; fonts
  and icons shipped locally; no external requests from the UI.
- Analysis runs in a dedicated worker thread; FFT is 2048 points at 64 bands,
  frames emitted at 30 fps and only while visible. Canvas DPR is capped at 2
  and particle counts scale with area.
- Backend: Tokio multi-thread, one SQLite connection pool, read-through cache
  for catalog GETs (30–60 s TTL), concurrent home-feed fetches with timeouts,
  partial results when Spotify refuses a section.
- Playback position is interpolated locally from anchors; no polling loop.
- Refresh tokens and catalog requests reuse a single reqwest client with
  connection pooling and gzip.

## Known platform limits (by design)

1. Full Spotify tracks cannot stream inside Harmonia on iOS. Harmonia opens
   the official Spotify app with `spotify:` links and does not use Spotify
   Connect; Harmonia cannot read or control playback inside the Spotify app.
2. iOS cannot capture the official Spotify app's audio. Local files show live
   on-device FFT; server songs show baked frames; PC-owned playback mirrors
   the PC's relayed live frames; Spotify in the iPhone's own app has no
   Harmonia visuals.
3. Soloist has no queue removal or arbitrary queue jump; Harmonia offers add
   to queue, skip and play-uri (track selection).
4. Windows visualisation uses WASAPI process loopback and needs Windows 11
   (build 20348 or newer). On older builds capture fails and visuals pause; it
   never widens to the whole system mix. It captures only Soloist's audio.
5. Soloist builds expire after 90 days; the desktop shows a clear renewal
   message and exit code `10` handling.
6. Development Mode Spotify apps are for personal use with an allowlist of
   up to five users.
