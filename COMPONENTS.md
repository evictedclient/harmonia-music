# Harmonia — components

| Component | Path | Status |
| --- | --- | --- |
| Shared contracts | `crates/harmonia-protocol` | done, tested; visualizer relay messages shipped in 0.2.0 |
| Shared core logic | `crates/harmonia-core` | done, tested |
| Spotify + Soloist client | `crates/harmonia-spotify` | done, tested |
| Audio DSP + WASAPI loopback | `crates/harmonia-audio` | done, tested (WASAPI smoke on Windows) |
| iOS C ABI static library | `crates/harmonia-ffi` | done, tested, cross-checked for `aarch64-apple-ios` |
| Backend + deploy | `crates/harmonia-backend`, `deploy/` | done, tested; multi-arch 0.2.3 image on GHCR; live 0.2.3 on Oracle Cloud ARM VM behind host Caddy with Spotify configured (0.1.0 sign-in + pairing confirmed by owner; 0.2.3 `/healthz` and `/v1/meta` verified) |
| Desktop UI | `apps/desktop/src` | done, builds; production bundle clean; Disconnect buttons, update controls and pairing-claim fix shipped in v0.2.1–v0.2.3 |
| Desktop host | `apps/desktop/src-tauri` | done, checks/builds; sync WebSocket TLS (rustls) fixed in v0.2.1; updater stops Soloist before install (v0.2.2); live v0.2.2 → v0.2.3 auto-update verified (new app 0.2.3, Soloist Running, no orphan) |
| iOS app | `apps/ios` | done, compiles on macOS CI; 0.2.3 unsigned IPA packed (build 5); visualizer port + relay feed, Disconnect flow and GitHub update checker shipped (no physical device test) |
| CI / release | `.github/workflows` | done; normal `v0.2.3` release verified with signed installer, `.sig`, `latest.json`, IPA, portable zip and multi-arch 0.2.3 backend image; runs on `eb78fef` all passed (Windows `50189268310`, iOS `50189268340`, backend tag `50189268291`, main CI `50189263458`, main backend `50189263562`) |
| Docs / vault | `docs/`, Obsidian | done; see repository docs and vault project note |

## Shared interfaces
- Wire contract: `crates/harmonia-protocol` and `docs/API.md`.
- Desktop bridge: `docs/DESKTOP_BRIDGE.md`.
- Design system: `docs/DESIGN.md`.
- iOS C ABI: `crates/harmonia-ffi/include/harmonia_core.h` (see `docs/ARCHITECTURE.md`).

## Worktrees and branches
- All feature PRs (#13 backend, #14 audio/FFI, #15 desktop UI, #16 iOS) are merged on `main`.
- Historical feature branches/worktrees remain locally for reference; `main` is authoritative.
