# Harmonia — progress

Updated: 2026-12-17

## Release v0.1.0

- Tag `v0.1.0` on `main` (tag workflow commit `66925e9`), GitHub prerelease:
  <https://github.com/evictedclient/harmonia-music/releases/tag/v0.1.0>.
- Attached and verified assets: `Harmonia-0.1.0-unsigned.ipa` (2,400,879 bytes,
  SHA-256 `d899eb70861b3b34944fbfce6095c1a24adeb21d23309a39ed096c90b1148e08`;
  downloaded, zip test clean, contains `Payload/Harmonia.app/{Harmonia,Info.plist,Assets.car,fonts}`),
  `Harmonia_0.1.0_x64-setup.exe` (4,600,798 bytes), `Harmonia-windows-portable.zip`
  (6,586,020 bytes, contains `Harmonia.exe`), and `Harmonia.exe` (18,404,864 bytes).
- Backend image tags `0.1.0`, `0.1`, `latest`, `main` at
  `ghcr.io/evictedclient/harmonia-music-backend`; `0.1.0` manifest index lists
  `linux/amd64` and `linux/arm64` (digest `sha256:ac8a0036…45bfe`).
- Tag workflow runs: iOS `50095944075`, Windows `50095944102`, backend image
  `50095944103`; main CI `50095933840` — all success.

## Live deployment

- Backend `0.1.0` is live on the owner's Oracle Cloud ARM VM (Ubuntu 24.04,
  `132.145.26.29`) behind the existing host Caddy. Only the backend container
  runs, published on `127.0.0.1:8788` through the shared-host override
  `deploy/docker-compose.host-caddy.yml`, so the host Caddy sites on 80/443
  stay untouched. The runbook is the "Shared host with existing Caddy" section
  of `docs/DEPLOYMENT.md`.
- Public URL uses an sslip.io hostname that resolves to the VM; the host Caddy
  site block has a Let's Encrypt certificate. Verified from the internet:
  `/healthz` 200 (`version: "0.1.0"`) with security headers, `/v1/meta` with
  `protocol_version: 1` and `spotify_configured: false`, `/device` sign-in page
  (400 no-code), HTTP 308 to HTTPS, existing host sites still up, and port 8788
  not reachable publicly.
- Server `.env` is mode 600 with a generated 32-byte `HARMONIA_MASTER_KEY`.
  Spotify credentials are blank: sign-in and catalogue return 503 until
  `SPOTIFY_CLIENT_ID` and `SPOTIFY_CLIENT_SECRET` are added and the redirect URI
  `https://harmonia.132.145.26.29.sslip.io/v1/auth/spotify/callback` is
  registered in the Spotify developer app. An initial data-volume and `.env`
  backup is in `~/harmonia-backups` (mode 700, `.env` copy mode 600).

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
  artifact. The `v0.1.0` tag run's tag-only release job attached
  `Harmonia-0.1.0-unsigned.ipa` to the GitHub prerelease (run `50095944075`).
- Windows release workflow built the Tauri app + NSIS installer, created the
  portable zip with PowerShell `Compress-Archive`, and attached all three
  assets to the prerelease (run `50095944102`).
- Backend image workflow built and pushed the multi-arch image
  (`linux/amd64`, `linux/arm64`) to GHCR with tags `0.1.0`, `0.1`, `latest`
  (tag run `50095944103`).
- Live Oracle Cloud deployment: HTTPS certificate valid to 2027-03-17;
  `/healthz`, `/v1/meta`, `/device` and HTTP→HTTPS redirect verified from outside;
  existing host sites `hexiumtrades.pp.ua` (200) and `octanetrades.pp.ua` (302)
  stayed available.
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
- Local Docker/Caddy run on Windows (no local Docker daemon). The live
  Oracle VM uses the existing host Caddy instead of the repository's bundled
  Caddy; authenticated Spotify/pairing/sync checks on the live server wait for
  Spotify credentials.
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
