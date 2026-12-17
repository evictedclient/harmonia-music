# Harmonia — components

| Component | Path | Status |
| --- | --- | --- |
| Shared contracts | `crates/harmonia-protocol` | done, tested |
| Shared core logic | `crates/harmonia-core` | done, tested |
| Spotify + Soloist client | `crates/harmonia-spotify` | done, tested |
| Audio DSP + WASAPI loopback | `crates/harmonia-audio` | done, tested (WASAPI smoke on Windows) |
| iOS C ABI static library | `crates/harmonia-ffi` | done, tested, cross-checked for `aarch64-apple-ios` |
| Backend + deploy | `crates/harmonia-backend`, `deploy/` | done, tested; container image built in CI; live on Oracle Cloud ARM VM behind host Caddy (Spotify credentials pending) |
| Desktop UI | `apps/desktop/src` | done, builds; production bundle clean |
| Desktop host | `apps/desktop/src-tauri` | done, `cargo check` passes; Windows installer built |
| iOS app | `apps/ios` | done, compiles on macOS CI; unsigned IPA packed |
| CI / release | `.github/workflows` | done; tag `v0.1.0` release verified — iOS IPA, Windows installer/portable zip and multi-arch GHCR image |
| Docs / vault | `docs/`, Obsidian | done; see repository docs and vault project note |

## Shared interfaces
- Wire contract: `crates/harmonia-protocol` and `docs/API.md`.
- Desktop bridge: `docs/DESKTOP_BRIDGE.md`.
- Design system: `docs/DESIGN.md`.
- iOS C ABI: `crates/harmonia-ffi/include/harmonia_core.h` (see `docs/ARCHITECTURE.md`).

## Worktrees and branches
- All feature PRs (#13 backend, #14 audio/FFI, #15 desktop UI, #16 iOS) are merged on `main`.
- Historical feature branches/worktrees remain locally for reference; `main` is authoritative.
