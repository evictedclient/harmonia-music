# Harmonia — components

| Component | Path | Status |
| --- | --- | --- |
| Shared contracts | `crates/harmonia-protocol` | done, tested; visualizer relay messages shipped in 0.2.0 |
| Shared core logic | `crates/harmonia-core` | done, tested |
| Spotify + Soloist client | `crates/harmonia-spotify` | done, tested |
| Audio DSP + WASAPI process loopback | `crates/harmonia-audio` | done, tested; process loopback limited to Soloist's process tree shipped in v0.2.5 (live Windows loopback check and working-tree app UI test passed); v0.2.6 adds loudness normalisation before FFT/waveform with raw `rms`/`peak` kept for the live gate (20 tests passed, live volume 80 vs 15 check passed) |
| iOS C ABI static library | `crates/harmonia-ffi` | done, tested, cross-checked for `aarch64-apple-ios` |
| Backend + deploy | `crates/harmonia-backend`, `deploy/` | done, tested; multi-arch 0.2.4 image on GHCR; live 0.2.4 on Oracle Cloud ARM VM behind host Caddy with Spotify configured (0.1.0 sign-in + pairing confirmed by owner; 0.2.4 `/healthz`, `/v1/meta`, self-only device DELETE and logout playback pause verified live) |
| Desktop UI | `apps/desktop/src` | done, builds; production bundle clean; Soloist-only visualiser badge/note copy and 1.2 s live tail in v0.2.5; self-only sign-out UI, sign-out copy and new pairing copy shipped in v0.2.4; Disconnect buttons, update controls and pairing-claim fix shipped in v0.2.1–v0.2.3; v0.2.6 multiplies visualiser sensitivity by 3× (build passed) |
| Desktop host | `apps/desktop/src-tauri` | done, checks/builds; Soloist PID-targeted process-loopback capture controller with stopped-Soloist paused note in v0.2.5; sync WebSocket TLS (rustls) fixed in v0.2.1; updater stops Soloist before install (v0.2.2); Windows SMTC media session, optimistic pause/resume rollback and sign-out Soloist pause in v0.2.4; live v0.2.3 → v0.2.4 auto-update and SMTC controls verified (new app 0.2.4, Soloist Running, no orphan); live v0.2.4 → v0.2.5 auto-update and visualiser states verified (new app 0.2.5, Soloist Running, no orphan); v0.2.6 adds tray icon, hide-to-tray on close (local capture pauses while hidden, remote watchers keep it), `window://shown` capture restore, single-instance restore via Windows mutex/event, shared player-command routing and background playback/sync (live checked: close hides and playback/sync continue; second launch restored the existing window in 295 ms with one Soloist tree; tray click actions and tray Quit not clicked live); live v0.2.5 → v0.2.6 auto-update verified (new app 0.2.6, one Soloist tree, no orphan) |
| iOS app | `apps/ios` | done, compiles on macOS CI; 0.2.6 unsigned IPA packed (build 8) with 3× visualiser sensitivity; 0.2.5 added Soloist-audio copy in Now Playing; foreground reconnect, optimistic pause, self-only sign-out UI and updated pairing copy in v0.2.4 (no physical device test) |
| CI / release | `.github/workflows` | done; normal `v0.2.6` release verified with signed installer, `.sig`, `latest.json`, IPA (0.2.6 build 8), portable zip and multi-arch 0.2.6 backend image; runs on `422b153` all passed (Windows `50359652342`, iOS `50359652448`, backend tag `50359652382`, main CI `50359646941`, main backend `50359646769`); live v0.2.5 → v0.2.6 desktop auto-update verified |
| Docs / vault | `docs/`, Obsidian | done; see repository docs and vault project note |

## Shared interfaces
- Wire contract: `crates/harmonia-protocol` and `docs/API.md`.
- Desktop bridge: `docs/DESKTOP_BRIDGE.md`.
- Design system: `docs/DESIGN.md`.
- iOS C ABI: `crates/harmonia-ffi/include/harmonia_core.h` (see `docs/ARCHITECTURE.md`).

## Worktrees and branches
- All feature PRs (#13 backend, #14 audio/FFI, #15 desktop UI, #16 iOS) are merged on `main`.
- Historical feature branches/worktrees remain locally for reference; `main` is authoritative.
