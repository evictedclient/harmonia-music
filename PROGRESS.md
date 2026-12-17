# Harmonia — progress

Updated: 2026-12-17

## Done and merged on `main`

- [x] Research: Soloist runtime and WebSocket API, 2026 Web API limits, iOS
      streaming limits, sideloading constraints (`docs/RESEARCH.md`).
- [x] Architecture, API, design, desktop bridge and security docs.
- [x] Shared crates: `harmonia-protocol` (wire models, WS messages, settings,
      QR pairing), `harmonia-core` (position interpolation, queue/shuffle/repeat).
- [x] `harmonia-spotify`: 2026 Web API client, OAuth + PKCE helpers and
      Soloist WebSocket client/state mapper with loopback-only endpoint checks.
- [x] `harmonia-backend`: Axum + SQLite auth, browser device flow, QR pairing,
      mobile OAuth fallback, XChaCha20-Poly1305 Spotify vault, catalog/player
      proxy, WebSocket sync hub with remote commands, history and rate limits.
      Revocation and token expiry close live WebSockets; expired auth rows are
      cleaned up.
- [x] Deployment: `Dockerfile`, `deploy/docker-compose.yml`, `deploy/Caddyfile`,
      `.env.example`, Oracle Cloud guide. Caddy receives only the two public
      TLS variables; `.env` goes to the backend only.
- [x] `harmonia-audio` (FFT, bands, beat detection, WASAPI loopback on Windows)
      and `harmonia-ffi` (C ABI static library for iOS).
- [x] Desktop UI: Tide-line instrument interface (search, library, playlists,
      player, queue, settings, Resonance stage visualiser) in
      `apps/desktop/src`.
- [x] Desktop host: Tauri 2 app (`apps/desktop/src-tauri`) with Soloist
      management, sync client, backend proxy, audio capture and Credential
      Manager storage.
- [x] iOS SwiftUI app (`apps/ios`): QR pairing, remote, Spotify Connect
      handoff, local-file player and visualiser, Keychain session, sign-out
      refresh guard. XcodeGen project with no paid entitlements.
- [x] CI/CD workflows: Linux Rust tests, desktop UI build, Windows desktop
      check, macOS unsigned IPA build + release attachment, Windows release
      build, multi-arch backend image to GHCR.

## Verified

- `cargo test --locked --workspace --exclude harmonia-desktop`: 104 tests pass
  (protocol 13, core 14, Spotify 18 + 5 mock API, audio 18, FFI 7, backend 16
  unit + 13 integration).
- `cargo check --locked -p harmonia-desktop`, desktop `npm run build` and the
  production fixture-leak check pass; GitHub CI (Linux + Windows jobs) passes.
- iOS workflow compiles the Rust static library and Swift app on a macOS 15
  runner, packs `Payload/Harmonia.app` into an unsigned IPA and uploads the
  artifact. The `v0.1.0` tag run attaches the IPA to the GitHub prerelease.
- Backend image workflow builds and pushes the multi-arch image to
  `ghcr.io/evictedclient/harmonia-music-backend`.
- Local Windows debug/release builds and a WASAPI loopback capture smoke test
  were run earlier; see `docs/SETUP.md`.

## Not verified locally (needs credentials/hardware)

- Live Spotify sign-in, catalog and playback (no Spotify Premium credentials or
  developer app secrets on this PC).
- Soloist playback (user-supplied Soloist binary and API key not present).
- End-to-end phone pairing, remote control, Connect handoff, local audio and
  visualiser on a physical iPhone (build is compile-verified and packed only).
- Hand-driven desktop UI click-through; automated builds and screenshots exist,
  but the current release was not clicked through end to end.
- Docker/Caddy run and an Oracle Cloud VM deployment (no local Docker daemon or
  OCI account); the GHCR image is built in CI.
- Sideloading with SideStore, AltStore or Sideloadly on an iPhone.
- Playlist/library mutations against a live Spotify account.

## Known limits

- iOS cannot stream full Spotify tracks inside a third-party app; "Spotify on
  this iPhone" hands playback to the official Spotify app via Connect. Live FFT
  visuals on iOS run only for local files; Spotify playback shows an ambient
  visual.
- Soloist and Spotify API keys are user-supplied and not bundled. Soloist builds
  expire after 90 days.
- Spotify Development Mode limits catalogue sections and allows up to five
  users.
- iOS compile warnings remain for deprecated `AVAsset` metadata APIs.
