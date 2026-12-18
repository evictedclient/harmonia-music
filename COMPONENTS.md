# Harmonia — components

| Component | Path | Status |
| --- | --- | --- |
| Shared contracts | `crates/harmonia-protocol` | done, tested; visualizer relay messages shipped in 0.2.0 |
| Shared core logic | `crates/harmonia-core` | done, tested |
| Spotify + Soloist client | `crates/harmonia-spotify` | done, tested |
| Audio DSP + WASAPI process loopback | `crates/harmonia-audio` | done, tested; process loopback limited to Soloist's process tree shipped in v0.2.5 (live Windows loopback check and working-tree app UI test passed) |
| iOS C ABI static library | `crates/harmonia-ffi` | done, tested, cross-checked for `aarch64-apple-ios` |
| Backend + deploy | `crates/harmonia-backend`, `deploy/` | done, tested; multi-arch 0.2.4 image on GHCR; live 0.2.4 on Oracle Cloud ARM VM behind host Caddy with Spotify configured (0.1.0 sign-in + pairing confirmed by owner; 0.2.4 `/healthz`, `/v1/meta`, self-only device DELETE and logout playback pause verified live) |
| Desktop UI | `apps/desktop/src` | done, builds; production bundle clean; Soloist-only visualiser badge/note copy and 1.2 s live tail in v0.2.5; self-only sign-out UI, sign-out copy and new pairing copy shipped in v0.2.4; Disconnect buttons, update controls and pairing-claim fix shipped in v0.2.1–v0.2.3 |
| Desktop host | `apps/desktop/src-tauri` | done, checks/builds; Soloist PID-targeted process-loopback capture controller with stopped-Soloist paused note in v0.2.5; sync WebSocket TLS (rustls) fixed in v0.2.1; updater stops Soloist before install (v0.2.2); Windows SMTC media session, optimistic pause/resume rollback and sign-out Soloist pause in v0.2.4; live v0.2.3 → v0.2.4 auto-update and SMTC controls verified (new app 0.2.4, Soloist Running, no orphan) |
| iOS app | `apps/ios` | done, compiles on macOS CI; 0.2.4 unsigned IPA packed (build 6); foreground reconnect, optimistic pause, self-only sign-out UI and updated pairing copy in v0.2.4 (no physical device test) |
| CI / release | `.github/workflows` | done; normal `v0.2.4` release verified with signed installer, `.sig`, `latest.json`, IPA, portable zip and multi-arch 0.2.4 backend image; runs on `9304a93` all passed (Windows `50321637728`, iOS `50321637881`, backend tag `50321637701`, main CI `50321835576`, main backend `50321835501`) |
| Docs / vault | `docs/`, Obsidian | done; see repository docs and vault project note |

## Shared interfaces
- Wire contract: `crates/harmonia-protocol` and `docs/API.md`.
- Desktop bridge: `docs/DESKTOP_BRIDGE.md`.
- Design system: `docs/DESIGN.md`.
- iOS C ABI: `crates/harmonia-ffi/include/harmonia_core.h` (see `docs/ARCHITECTURE.md`).

## Worktrees and branches
- All feature PRs (#13 backend, #14 audio/FFI, #15 desktop UI, #16 iOS) are merged on `main`.
- Historical feature branches/worktrees remain locally for reference; `main` is authoritative.
