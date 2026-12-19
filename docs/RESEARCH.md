# Harmonia — research notes

Research date: 2026-12-16. These findings shaped the architecture. They come
from official Spotify documentation, the Spotify Soloist repository, the live
Spotifast documentation and its public repository, and Apple/SideStore docs.

## 1. Spotify Soloist

Sources:
- https://developer.spotify.com/documentation/soloist/concepts/overview
- https://developer.spotify.com/documentation/soloist/concepts/authentication
- https://developer.spotify.com/documentation/soloist/reference/command-line
- https://developer.spotify.com/documentation/soloist/reference/websocket-api
- https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates
- https://developer.spotify.com/documentation/soloist/howtos/basic-integration
- https://github.com/spotify/soloist

What it is:
- Spotify's official headless Spotify Connect client. Audio is decoded by
  Spotify's own engine and rendered through the OS mixer: WASAPI on Windows,
  PipeWire/PulseAudio on Linux, Core Audio on macOS.
- Platforms: x86_64 Windows, Linux (x86_64, ARMv7, AArch64), Apple Silicon Mac.
  **There is no iOS build.**
- An API key is required at startup. The account that generates the key must
  have Premium. The key belongs to that user and must not be shared, embedded
  in client code or committed. Builds expire 90 days after their build date
  and exit with code `10` when expired.
- Soloist has no configuration file. Start it with flags:
  `soloist -n NAME -k KEY --ws 127.0.0.1:0 -D DATA_DIR -C CACHE_DIR`.
- The archives may not be redistributed. Harmonia never bundles Soloist; the
  user downloads it from Spotify and gives the app the path and their key.
- Local API: opt-in JSON WebSocket at `ws://ADDR:PORT`. It has **no
  authentication, TLS or Origin checks** and is a local-only integration
  surface. Harmonia binds it to `127.0.0.1` and discovers the chosen port from
  `ws.addr` / `ws.port` in the data directory.
- Events: `auth_state`, `playback_state`, `position_sync`, `queue_changed`,
  `track_changed`, `playback_changed`, `volume_changed`, `device_changed`,
  `context_changed`, `options_changed`, `command_result`, `error`.
- Commands: `get_auth_state`, `get_state`, `get_queue`, `play`,
  `pause`, `skip_next`, `skip_prev`, `seek`, `set_volume`, `set_shuffle`,
  `set_repeat_context`, `set_repeat_track`, `add_to_queue`, `activate`,
  `deactivate`.
- Limits relevant to Harmonia:
  - No PCM/audio tap. Visualisation requires OS-level loopback capture.
  - Queue control is limited to "add track URI" (inserted next), skip and
    state queries. There is no "remove from queue" or "jump to queue entry".
  - `add_to_queue` accepts only track URIs.
  - Repeat is two booleans (`repeat_track`, `repeat_context`), not one enum.
  - Control commands are accepted asynchronously; `command_result` does not
    mean the state has changed yet. Always update UI from events.
  - Single-track mode is one URI only and not used by Harmonia.

## 2. What Spotifast does

Sources:
- https://spotifast.rocks/ and https://spotifast.rocks/soloist
- https://github.com/spotifast-app/spotifast
- https://github.com/crmne/spotifast

Spotifast is a native Rust desktop Spotify client with a small memory footprint,
Soloist playback, control of other Connect devices, library/search/playlist
editing, queue and lyrics panels, Winamp skins, and visualisers (spectrum,
oscilloscope, MilkDrop) plus a ten-band EQ. On Linux/macOS it taps Soloist
through private audio routes. On Windows it captures only the Soloist process
tree with WASAPI process loopback for the visualisers; audible EQ is not
available there.

Harmonia takes the same core idea (native Rust, Soloist as the playback engine,
lightweight UI, audio-reactive visuals) and adds cross-device sync, QR
pairing, iOS remote/handoff/local playback, and its own visual identity. We do
not copy Spotifast code or assets. In Harmonia, Windows visualisation uses
WASAPI process loopback on Soloist's process tree, so it captures only the
song's audio and other sounds do not move the visuals. No audio is saved or
sent anywhere.

## 3. Spotify Web API in 2026

Sources:
- https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide
- https://developer.spotify.com/documentation/web-api/references/changes/february-2026
- https://developer.spotify.com/documentation/web-api/concepts/access-tiers
- https://developer.spotify.com/documentation/web-api/concepts/redirect_uri
- https://developer.spotify.com/documentation/web-api/references/changes/february-2026
- https://developer.spotify.com/documentation/web-api/concepts/scopes

Restrictions that matter:
- New apps start in Development Mode ("Personal" tier). The app owner needs
  active Spotify Premium. Up to five Spotify users can authorize one app.
  Extended Quota Mode is restricted to verified businesses with large reach;
  Harmonia is designed for personal use.
- New Development Mode apps (after 2026-02-11) have no batch fetch endpoints
  (`GET /tracks?ids=`, `/albums?ids=`, `/artists?ids=`, …), no browse
  categories/new releases, no artist top tracks, no other users' profiles or
  playlists, no audio features/analysis, no recommendations. Fields such as
  `popularity`, `followers`, `email`, `country` and `product` are omitted.
- Search `limit` is capped at 10 (default 5). Use `offset` to page.
- Library mutations use generic URIs:
  - `PUT /me/library` with `uris` (body or query accepted by the API; the
    migration guide uses a JSON body), max 40 URIs.
  - `DELETE /me/library` with `uris`, max 40.
  - `GET /me/library/contains?uris=...` → array of booleans, max 40.
  - `GET /me/tracks`, `/me/albums`, `/me/following`, `/me/playlists` still
    exist for reading the user's library.
- Playlist item endpoints are renamed to `/playlists/{id}/items`. Playlist
  responses use `items` instead of `tracks`; items are only returned for
  playlists the user owns or collaborates on. For other playlists Harmonia
  shows metadata and plays the playlist URI through Soloist instead of
  pretending it has a track list.
- Still available and used: `/me`, `/search`, `/me/playlists`, `/playlists/{id}`,
  `/playlists/{id}/items`, `/me/tracks`, `/me/albums`, `/me/following`,
  `/me/top/{tracks,artists}`, `/me/player/recently-played`, `/tracks/{id}`,
  `/albums/{id}`, `/artists/{id}`, `/artists/{id}/albums`, all `/me/player/*`
  endpoints (Premium for control).
- OAuth redirect URIs must be HTTPS, an explicit HTTP loopback IP such as
  `http://127.0.0.1:PORT` (`localhost` is not allowed), or a custom scheme for
  mobile/desktop. Harmonia's backend uses one HTTPS callback:
  `${PUBLIC_URL}/v1/auth/spotify/callback`. Clients never register a loopback
  listener; the backend owns the OAuth exchange and keeps tokens encrypted.

## 4. Mobile playback and visualisation on iOS

Sources:
- https://developer.spotify.com/documentation/ios
- https://developer.spotify.com/blog/2022-07-15-mobile-streaming-sdks-update
- https://community.spotify.com/t5/Spotify-for-Developers/is-it-possible-to-play-audio-in-my-own-app-using-spotify-api/td-p/7377980
- https://developer.spotify.com/compliance-tips

Findings:
- The old Spotify mobile streaming SDKs stopped working on 2022-09-01.
  Spotify does not let third-party iOS apps stream full Spotify tracks.
- The current Spotify iOS SDK (App Remote) only controls the official Spotify
  app installed on the phone. Playback stays inside the official app.
- The Web API playback endpoints (`PUT /me/player`, `/play`, `/pause`,
  `/seek`, `/volume`, `/shuffle`, `/repeat`, `POST /me/player/queue`) can
  transfer playback to an official Spotify app device and control it. This
  needs Premium and a registered device from `GET /me/player/devices`.
- **Conclusion (updated 2026-12-19):** "independent mobile playback" in
  Harmonia means:
  1. **Spotify on the phone without Spotify Connect:** mobile Spotify
     remembers its last active device, so while Soloist runs on the PC,
     pressing Play on the phone can control the PC instead. The iPhone app
     therefore opens the official Spotify app with `spotify:` links (no
     Connect device list, polling, or `/v1/player/*` calls) and selects This
     iPhone as the shared playback device. The desktop stops Harmonia's
     Soloist process whenever another device is chosen, so the PC leaves
     Spotify's device list and Spotify plays on the phone; choosing the PC
     again restarts Soloist. Spotify Premium and the official Spotify app are
     required.
  2. **Local audio:** the iOS app also has a real local-file player
     (`AVAudioEngine`) for audio the user owns. It works offline, supports
     queue/shuffle/repeat, lock-screen controls and a real FFT visualiser
     computed in shared Rust. Server songs use the same baked-visual approach.
- **Why not stream Spotify inside the app:** there is no official iOS SDK for
  full-track streaming (the old mobile SDK stopped in 2022; App Remote only
  controls the official app; the Web Playback SDK is itself a Spotify Connect
  device needing Premium and EME, and is not documented for WKWebView).
  `librespot` is unofficial (against Spotify's terms), unsupported on iOS
  upstream, and recent Spotify changes make newer accounts fail with audio
  key errors; it is not a dependable base for Harmonia.
- **iOS visualiser limitation:** iOS cannot capture another app's audio.
  Harmonia shows no visuals for Spotify playing in the Spotify app; when the
  PC owns playback the phone mirrors the PC's relayed frames. Real
  audio-reactive visuals run for local files, baked frames for server songs,
  and Soloist's audio on Windows (WASAPI process loopback). This is stated in
  the UI and docs.

## 5. Sideloading without a Mac or paid account

Sources:
- https://docs.sidestore.io/docs/faq
- https://www.sideloadly.io/faq
- https://developer.apple.com/documentation/xcode/configuring-background-execution-modes

- An unsigned `.ipa` can be compiled on a GitHub-hosted macOS runner with
  `xcodebuild ... CODE_SIGNING_ALLOWED=NO`, then zipped as
  `Payload/Harmonia.app`.
- SideStore, AltStore and Sideloadly re-sign it with the user's free Apple ID.
  Free accounts expire after 7 days, allow up to 3 active sideloaded apps and
  need a refresh. No TestFlight, App Store Connect or paid membership is used.
- Harmonia iOS avoids paid entitlements: no push, iCloud, Sign in with Apple,
  App Groups, associated domains or extensions. It uses only Info.plist
  privacy strings (`NSCameraUsageDescription` for QR scanning,
  `NSLocalNetworkUsageDescription` for local backends), the `harmonia://` URL
  scheme, and `UIBackgroundModes: [audio]` for local playback.
- Camera, Keychain (own app only), local storage, networking and background
  audio do not require paid provisioning.
