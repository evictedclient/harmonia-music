# Harmonia

A native music player, live visualiser and device ecosystem built around
Spotify Soloist and the Spotify Web API. Rust is the primary language: the
Windows host, backend, Spotify client, audio analysis and shared iOS core are
all Rust.

- **Windows desktop** — Tauri 2 + Rust + lightweight TypeScript UI. Plays
  through the user's own Spotify Soloist daemon, renders real-time visuals from
  Soloist's own audio with WASAPI process loopback and a Rust FFT analyser, and
  syncs through the backend. The window uses its own rounded title bar, and the
  Resonance stage and full Stage view can show synced or plain lyrics from
  [LRCLIB](https://lrclib.net).
- **iPhone companion** — SwiftUI app with QR login/pairing, real-time remote
  control, independent playback through the official Spotify app (no Spotify
  Connect), and an offline local-file player with live FFT visualiser.
  Spotify songs, albums and playlists tapped on the iPhone select This iPhone,
  stop Soloist on the PC so mobile Spotify does not connect back to the
  desktop, and open in the official Spotify app on the phone (Spotify Premium
  needed; no upload). When the PC was playing a Spotify song, Harmonia sends
  its track URI over its own WebSocket so the iPhone opens the same song.
  Now Playing / Lock Screen / Control Center show the current track metadata
  and cover art for local files, server songs and PC-owned playback, and Now
  Playing has the same LRCLIB lyrics card as the desktop app. Songs uploaded
  to the server play on the iPhone with visualizer frames baked on upload, so
  visuals work without the PC. A Sync / Unsync button on both apps shares one
  session (with a choice of playback device); when unsynced, the iPhone can
  play local and server songs alongside the PC, while Spotify itself plays on
  one device at a time.
- **Backend** — single-binary Axum + SQLite service that brokers Spotify OAuth,
  encrypts tokens at rest, pairs devices by QR, syncs playback state, settings,
  queues and history over WebSockets, and proxies desktop Connect and Spotify
  Web API controls. Runs on a
  small Oracle Cloud VM with Docker and Caddy.
- **Updates** — the Windows app checks for and auto-installs signed releases
  through the Tauri updater (with manual check/install in Settings); the
  iPhone app checks GitHub releases and links the new IPA for sideloading,
  since iOS cannot self-update a sideloaded app.
- **Automation** — GitHub Actions builds and tests Rust, packages the Windows
  app (signed updater artifacts + `latest.json`), builds the backend image, and
  compiles an unsigned sideloadable iOS IPA on a macOS runner. No Mac,
  TestFlight or paid Apple Developer account is needed.

Read [`docs/RESEARCH.md`](docs/RESEARCH.md) for the platform facts and limits
that shaped the design, and [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for
the system design.

## Downloads

Latest release: <https://github.com/evictedclient/harmonia-music/releases/latest>
(`v0.4.3`). `v0.4.3` removes Spotify Connect from the iPhone app: Spotify
songs tapped on the phone open in the official Spotify app and play on the
phone, and choosing This iPhone stops Soloist on the PC so mobile Spotify no
longer auto-connects to the desktop; switching back to the PC restarts
Soloist. `v0.4.2` fixed sync bugs across the backend, Windows app and
iPhone app: a revoked chosen device clears cleanly, stale remote commands and
stale snapshots are ignored, switching playback from the iPhone continues the
current Spotify song on the newly chosen device, and phone → PC handoff
selects the PC instead of treating its Soloist device as the iPhone's player.
`v0.4.1` made Spotify songs play on the iPhone with no upload through the
official Spotify app and Spotify Connect (superseded by v0.4.3). `v0.4.0`
introduced that flow and `v0.4.1` fixed audit findings (phone-only target
selection, remote play acknowledgement, episodes, idle Add to queue, unsynced
copy).
Earlier, `v0.3.2` fixed desktop media keys, lowered baked visualizer memory,
confirmed server song deletion and improved error messages; `v0.3.0` added
the Sync / Unsync button on Windows and iPhone with a playback-device choice
while synced, a server song library for your own audio, and baked visualizer
frames saved on the server. `v0.2.7` adds the custom rounded Windows title bar, keeps the big
Stage cover stable, adds LRCLIB lyrics on desktop and iPhone Now Playing,
shows the cover in the Windows media session, and brings iPhone Now Playing /
Lock Screen artwork, controls and the lyrics card to parity with Windows.
The v0.2.5 → v0.2.6 desktop auto-update was verified live on Windows.
`v0.2.6` multiplies visualiser sensitivity by 3 on desktop and
iPhone and normalises loudness so bars move the same at any Soloist volume.
Closing the window now hides Harmonia to the tray while Soloist, playback and
phone sync keep running; local visual capture pauses while hidden, a tray menu
offers Open Harmonia, Play / Pause and Quit Harmonia, and launching Harmonia
again restores the existing window instead of starting a second copy.
`v0.2.5` makes the Windows visualiser capture only Soloist's audio
with WASAPI process loopback (Windows 11 / build 20348 or newer), shows `Live
from the song` while the song is audible, returns to `Ambient` after 1.2 s of
silence, and shows `Visuals paused` with `Visuals start when Soloist is
running.` while Soloist is stopped. `v0.2.4` keeps every device's sign-in
separate (signing out on one device never signs out the others), pauses
playback everywhere when a device signs out, exposes playback to Windows
media controls and apps that read media sessions via SMTC, makes phone
pause/resume immediate and reconnects the phone socket when it returns to the
foreground (the v0.2.3 → v0.2.4 desktop auto-update was verified live on
Windows). `v0.2.2` stops Soloist before
the desktop updater installs, so the updated app starts Soloist cleanly.
`v0.2.1` fixed desktop sync over HTTPS (WebSocket TLS) and the stale pairing
panel after a phone is disconnected. `v0.2.0` added the PC-faithful iPhone
visualizer relay, device disconnect controls and the desktop auto-updater;
`v0.1.0` is the earlier prerelease.
You still need your own Spotify developer app, Spotify Premium and a
user-supplied Soloist build + API key.

| Asset | Use |
| --- | --- |
| `Harmonia-<version>-unsigned.ipa` | Unsigned iPhone build; sideload with SideStore, AltStore or Sideloadly (see [`docs/SIDELOADING.md`](docs/SIDELOADING.md)) |
| `Harmonia_<version>_x64-setup.exe` | Signed Windows x64 installer with auto-update support |
| `Harmonia-windows-portable.zip` | Portable Windows executable |
| `latest.json` | Tauri updater manifest used by the Windows app |
| `ghcr.io/evictedclient/harmonia-music-backend:<version>` | Multi-arch backend image for Oracle Cloud (see [`docs/DEPLOYMENT.md`](docs/DEPLOYMENT.md)) |

## Repository layout

```
crates/
  harmonia-protocol/   REST, WS, settings and QR-pairing contracts
  harmonia-core/       position interpolation + queue logic (desktop & iOS)
  harmonia-spotify/    2026 Spotify Web API client, OAuth helpers, Soloist WS
  harmonia-audio/      FFT analyser (all platforms) + WASAPI process loopback (Windows)
  harmonia-backend/    Axum API, SQLite, sync hub, OAuth broker
  harmonia-ffi/        C ABI static library for iOS
apps/
  desktop/             Windows app: Vite/TS UI + src-tauri Rust host
  ios/                 SwiftUI companion app (XcodeGen project)
deploy/                Oracle Cloud Docker/Caddy/systemd deployment
docs/                  research, architecture, API contract, design, guides
.github/workflows/     CI, Windows build, iOS IPA, backend image
```

## Documentation

| Document | Contents |
| --- | --- |
| [`docs/SETUP.md`](docs/SETUP.md) | Prerequisites, Spotify developer app, local development |
| [`docs/DEPLOYMENT.md`](docs/DEPLOYMENT.md) | Oracle Cloud VM, Docker, Caddy, GitHub image builds |
| [`docs/SIDELOADING.md`](docs/SIDELOADING.md) | Build and install the IPA with SideStore, AltStore or Sideloadly |
| [`docs/USAGE.md`](docs/USAGE.md) | Everyday use, Soloist setup, remote control, phone Spotify, visualiser |
| [`docs/API.md`](docs/API.md) | REST/WebSocket/pairing contract |
| [`docs/DESIGN.md`](docs/DESIGN.md) | Tide-line instrument design system |
| [`docs/SECURITY.md`](docs/SECURITY.md) | Threat model, secrets, token handling, reporting |
| [`docs/DESKTOP_BRIDGE.md`](docs/DESKTOP_BRIDGE.md) | Tauri commands, events and UI bridge |

## Quick start (Windows development)

```powershell
# 1. Backend (terminal 1)
copy .env.example .env       # fill in Spotify credentials and HARMONIA_MASTER_KEY
cargo run -p harmonia-backend

# 2. Desktop UI in a browser with the dev fixture (terminal 2, design preview)
cd apps/desktop
npm install
npm run dev                  # http://127.0.0.1:1420

# 3. Packaged desktop app (terminal 2)
cd apps/desktop
npm run tauri dev
```

See [`docs/SETUP.md`](docs/SETUP.md) for generating keys, registering the
Spotify redirect URI and getting your own Spotify Soloist build.

## Important platform facts

- **Spotify Premium is required** for the Spotify developer app (Development
  Mode), Soloist playback and Spotify playback in the official iPhone app.
  Soloist API keys are personal: generate your own; Harmonia never embeds or
  shares one.
- **Soloist is not bundled.** Download it from Spotify and point Harmonia at
  the executable. Builds expire 90 days after their build date.
- **iOS cannot stream full Spotify tracks in a third-party app.** On the
  iPhone, Harmonia opens the official Spotify app with a deep link and stops
  Soloist on the PC so Spotify plays on the phone; it does not use Spotify
  Connect. Harmonia's built-in players play local files and server songs.
- **Audio-reactive visuals** capture only Soloist's process tree on Windows
  with WASAPI process loopback (Windows 11 / build 20348 or newer), so other
  apps on the PC do not move them. The
  iPhone mirrors the PC's live visualizer when the PC owns playback (compact
  spectrum frames over the sync WebSocket, no audio) and runs live FFT for
  local files; when Spotify plays in its own app on the iPhone, Harmonia
  shows no visuals because iOS does not allow capturing another app's audio.
- **Sideloaded builds are unsigned here.** SideStore, AltStore or Sideloadly
  signs on your device with your free Apple ID (7-day expiry, 3-app limit).

## License

MIT. Harmonia is an unofficial client and is not affiliated with or endorsed
by Spotify. Spotify and Spotify Soloist are trademarks of Spotify AB.
