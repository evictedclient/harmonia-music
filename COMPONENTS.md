# Harmonia — components

| Component | Path | Status |
| --- | --- | --- |
| Shared contracts | `crates/harmonia-protocol` | done, tested; visualizer relay messages shipped in 0.2.0 |
| Shared core logic | `crates/harmonia-core` | done, tested |
| Spotify + Soloist client | `crates/harmonia-spotify` | done, tested |
| Audio DSP + WASAPI loopback | `crates/harmonia-audio` | done, tested (WASAPI smoke on Windows) |
| iOS C ABI static library | `crates/harmonia-ffi` | done, tested, cross-checked for `aarch64-apple-ios` |
| Backend + deploy | `crates/harmonia-backend`, `deploy/` | done, tested; multi-arch 0.2.0 image on GHCR; live 0.2.0 on Oracle Cloud ARM VM behind host Caddy with Spotify configured (0.1.0 sign-in + pairing confirmed by owner; 0.2.0 relay ready for device test) |
| Desktop UI | `apps/desktop/src` | done, builds; production bundle clean; Disconnect buttons and update controls shipped in v0.2.0 |
| Desktop host | `apps/desktop/src-tauri` | done, checks/builds; signed Windows installer + Tauri updater shipped in v0.2.0; WASAPI frame relay added (auto-update install/relaunch not live-tested) |
| iOS app | `apps/ios` | done, compiles on macOS CI; 0.2.0 unsigned IPA packed; visualizer port + relay feed, Disconnect flow and GitHub update checker shipped (no device test) |
| CI / release | `.github/workflows` | done; normal `v0.2.0` release verified with signed installer, `.sig`, `latest.json`, IPA, portable zip and multi-arch 0.2.0 backend image (tag image job rerun after a 45-minute timeout; workflow now builds native amd64/arm64 images with serialized runs, main run `50173348316` passed and updated `latest`/`main`) |
| Docs / vault | `docs/`, Obsidian | done; see repository docs and vault project note |

## Shared interfaces
- Wire contract: `crates/harmonia-protocol` and `docs/API.md`.
- Desktop bridge: `docs/DESKTOP_BRIDGE.md`.
- Design system: `docs/DESIGN.md`.
- iOS C ABI: `crates/harmonia-ffi/include/harmonia_core.h` (see `docs/ARCHITECTURE.md`).

## Worktrees and branches
- All feature PRs (#13 backend, #14 audio/FFI, #15 desktop UI, #16 iOS) are merged on `main`.
- Historical feature branches/worktrees remain locally for reference; `main` is authoritative.
