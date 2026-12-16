# Harmonia — components

| Component | Path | Owner branch | Status |
| --- | --- | --- | --- |
| Shared contracts | `crates/harmonia-protocol` | `main` | done, tested |
| Shared core logic | `crates/harmonia-core` | `main` | done, tested |
| Spotify + Soloist client | `crates/harmonia-spotify` | `feat/spotify-audio` | in progress |
| Audio DSP + WASAPI | `crates/harmonia-audio` | `feat/spotify-audio` | in progress |
| Backend + deploy | `crates/harmonia-backend`, `deploy/` | `feat/backend` | in progress |
| Desktop UI | `apps/desktop` (except `src-tauri`) | `feat/desktop-ui` | in progress |
| Desktop host | `apps/desktop/src-tauri` | `feat/desktop-host` | in progress |
| iOS app + FFI | `apps/ios`, `crates/harmonia-ffi` | `feat/ios-app` | in progress |
| CI / release | `.github/workflows` | `feat/ci-release` | in progress |
| Docs / vault | `docs/`, Obsidian | `main` | ongoing |

## Shared interfaces
- Wire contract: `crates/harmonia-protocol` and `docs/API.md`.
- Desktop bridge: `docs/DESKTOP_BRIDGE.md`.
- Design system: `docs/DESIGN.md`.
- iOS C ABI: `crates/harmonia-ffi/include/harmonia_core.h` (see `docs/ARCHITECTURE.md`).
