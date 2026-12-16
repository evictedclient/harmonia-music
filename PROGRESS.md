# Harmonia — progress

Updated: 2026-12-16 (initial scaffold)

## Done
- [x] Research: Soloist runtime and WebSocket API, Spotifast feature set,
      2026 Web API restrictions, iOS streaming limits, sideloading constraints.
- [x] Architecture and shared contracts documented (`docs/ARCHITECTURE.md`,
      `docs/API.md`, `docs/DESIGN.md`, `docs/DESKTOP_BRIDGE.md`).
- [x] `harmonia-protocol` (REST, WS, settings, pairing URI) with tests.
- [x] `harmonia-core` (position interpolation, queue/shuffle/repeat) with tests.

## In progress (parallel feature branches)
- [ ] Backend, security and Oracle Cloud deployment.
- [ ] Spotify Web API + Soloist client, DSP and WASAPI loopback.
- [ ] Desktop UI (Tide-line instrument).
- [ ] Desktop Rust host (Soloist manager, sync client, catalog proxy).
- [ ] iOS app, FFI library and unsigned IPA workflow.

## Next
- [ ] Integrate branches through pull requests and CI.
- [ ] Build Windows release and downloadable unsigned iOS IPA.
- [ ] Deployment guide verification and final audit.
