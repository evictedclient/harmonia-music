# Harmonia — components

| Component | Path | Status |
| --- | --- | --- |
| Shared contracts | `crates/harmonia-protocol` | done, tested; visualizer relay messages added for 0.2.0 |
| Shared core logic | `crates/harmonia-core` | done, tested |
| Spotify + Soloist client | `crates/harmonia-spotify` | done, tested |
| Audio DSP + WASAPI loopback | `crates/harmonia-audio` | done, tested (WASAPI smoke on Windows) |
| iOS C ABI static library | `crates/harmonia-ffi` | done, tested, cross-checked for `aarch64-apple-ios` |
| Backend + deploy | `crates/harmonia-backend`, `deploy/` | done, tested; container image built in CI; live 0.1.0 on Oracle Cloud ARM VM behind host Caddy with Spotify configured (owner confirmed sign-in + pairing). 0.2.0 visualizer relay/disconnect cleanup not deployed yet |
| Desktop UI | `apps/desktop/src` | done, builds; production bundle clean; Disconnect buttons and update controls added (uncommitted 0.2.0) |
| Desktop host | `apps/desktop/src-tauri` | done, `cargo check` passes; Windows installer built; WASAPI frame relay to watchers and Tauri updater added (auto-update not live-tested) |
| iOS app | `apps/ios` | done, compiles on macOS CI; unsigned IPA packed; 0.2.0 adds desktop-faithful visualizer port + relay feed, Disconnect flow and GitHub update checker (Swift changes not yet compiled locally) |
| CI / release | `.github/workflows` | done; tag `v0.1.0` release verified. 0.2.0 workflows add updater signing, `latest.json` manifest, version/tag checks and non-prerelease releases (uncommitted; not yet run) |
| Docs / vault | `docs/`, Obsidian | done; see repository docs and vault project note |

## Shared interfaces
- Wire contract: `crates/harmonia-protocol` and `docs/API.md`.
- Desktop bridge: `docs/DESKTOP_BRIDGE.md`.
- Design system: `docs/DESIGN.md`.
- iOS C ABI: `crates/harmonia-ffi/include/harmonia_core.h` (see `docs/ARCHITECTURE.md`).

## Worktrees and branches
- All feature PRs (#13 backend, #14 audio/FFI, #15 desktop UI, #16 iOS) are merged on `main`.
- Historical feature branches/worktrees remain locally for reference; `main` is authoritative.
