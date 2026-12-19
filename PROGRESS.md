# Harmonia — progress

Updated: 2026-12-19

## Release v0.4.3 — Spotify on the iPhone without Spotify Connect (latest)

- No-Connect phone playback (iOS build 16):
  - iPhone (`AppModel.swift`, `APIClient.swift`, `Models.swift`, views): removed
    all Spotify Connect use from the iPhone app: `connectDevices`,
    `connectTarget`, Connect device rows/pickers, phone polling
    (`refreshPhoneState`/`startPhonePolling`), target adoption
    (`ensurePhoneSpotifyTarget`/`adoptPendingSpotifyTarget`), Web API handoff
    and `/v1/player/*` calls. Spotify songs tapped on the phone select This
    iPhone (`PUT /v1/sync/device`, also while unsynced so the PC steps aside
    without enabling sync), stop local/server players, and open the official
    Spotify app with `spotify:` links (`startSpotifyOnPhone` /
    `playSpotifyOnPhone`). `choosePlaybackDevice`, the Playback target sheet,
    the Devices row and the Now Playing empty state use the same path. A
    same-URI 5 s debounce covers the PC handoff + phone tap double open and is
    cleared when iOS rejects an open. Incoming `.play(uri)`/`.activate` open
    Spotify and acknowledge; other transports answer with a clear "control it
    in the Spotify app" error. Phone-owned server snapshots are ignored while
    local/library songs still publish and accept remote commands.
    `claimPhonePlaybackDeviceIfNeeded` also claims when no device was chosen.
  - Desktop (`backend.rs`, `commands.rs`, `state.rs`, `soloist.rs`): when
    another device is chosen as playback device (even while unsynced),
    `apply_sync_settings` pauses Soloist and then stops the Harmonia-managed
    Soloist process so the PC leaves Spotify's device list and mobile Spotify
    plays on the phone. `HostState.soloist_suspended` remembers that Harmonia
    stopped it; choosing the PC again / turning sync off restarts Soloist on a
    background task. `soloist::start` refuses to run while another device is
    chosen in sync mode (with a post-connect re-check) and clears the flag only
    after that guard passes; stopping a Starting Soloist no longer leaves a
    spurious Error status/toast (generation checks in both failure branches).
    Starting PC playback while unsynced after the phone stepped Soloist aside
    restarts Soloist and reclaims `playback_device_id` for the PC. Only
    Harmonia's own child process is killed; external Soloist is never touched.
  - Docs: `USAGE.md` (sync/device choice, phone Spotify, "Choosing the phone vs
    the PC", no-Connect behavior), `ARCHITECTURE.md` (new "Phone Spotify
    without Spotify Connect" section, Soloist stop/restart, updated map and
    limits), `README.md`, `SETUP.md`, `SIDELOADING.md`, `DESIGN.md`,
    `RESEARCH.md` (2026-12-19 research: no official iOS streaming SDK,
    librespot/Web Playback limitations, mobile Spotify auto-connect) and the
    iPhone sign-in footnote updated.
- Version bumped to 0.4.3 (iOS build 16) across Cargo workspace/lockfile,
  desktop package/lockfile, `tauri.conf.json`, UI version and fixtures, iOS
  `project.yml` and the iOS version fallback.
- Checks after the edits: `cargo test --locked -p harmonia-desktop` (11 passed),
  `cargo check --locked -p harmonia-desktop` and desktop `npm run build`
  passed. Swift compile is verified by the macOS tag CI run; not run on a
  device or simulator. No backend source changes; live backend stays 0.3.0.
- Release v0.4.3 (tag on `61dbea4`, iOS build 16): runs Windows
  `50511933992`, iOS `50511934017`, backend tag `50511934036`, main CI
  `50511931379` and main backend `50511931445` all passed. Six assets verified
  (all HTTP 200): `Harmonia-0.4.3-unsigned.ipa` 2,677,682 bytes SHA-256
  `863f4db8…24a37e` (`Info.plist` 0.4.3 build 16, `unzip -t` clean), installer
  `Harmonia_0.4.3_x64-setup.exe` 5,245,110 bytes SHA-256 `84148951…0dff0d`,
  `.sig` 436 bytes, `latest.json` 904 bytes (version 0.4.3, URL and signature
  match the uploaded `.sig`), portable zip 7,872,006 bytes SHA-256
  `b51c2c93…4a3c61`, `Harmonia.exe` 21,739,520 bytes SHA-256
  `1a9db406…db4c6`. `/releases/latest` resolves to `v0.4.3`; release notes
  rewritten. Live backend stays 0.3.0 (`/v1/meta`); the v0.4.2 backend fix is
  still in source only and not deployed.
- Audit: one `freebuff-auditor` pass over the v0.4.3 changes; applied fixes:
  always re-PUT `/v1/sync/device` when opening Spotify, block Soloist start
  while another device is chosen in sync mode, generation-check Soloist start
  failures, move resumed Soloist start off the WebSocket task, clear the
  Spotify-open debounce on failure, remove the unused shuffle payload, and
  add the PC → iPhone background caveat to docs. Left as known limits: iOS
  background cannot receive the handoff command or launch Spotify; no live
  iPhone/Spotify test.
- Not tested live: physical iPhone flows (Spotify deep links, Soloist
  stop/restart on Play-from switches, unsynced step-aside/reclaim, PC → iPhone
  handoff while the app is active) and the desktop auto-update to v0.4.3.

## Release v0.4.2 — sync bug fixes across backend, desktop and iPhone (superseded by v0.4.3)

- Sync fixes (tag `v0.4.2` on `3e4b0b4`, iOS build 15):
  - Backend (`ws.rs` `stop_playback_after_device_leave`): signing out or
    revoking a device now always clears `playback_device_id` when it was the
    chosen device (even when sync is off), updates the hub cache and
    broadcasts `sync_state`; while synced it still pauses/clears shared
    playback and now also replaces a stale idle snapshot owned by the leaving
    device. New integration test
    `revoking_chosen_idle_device_clears_choice_and_stale_snapshot` covers
    chosen-while-idle revocation, snapshot cleanup, and the remaining PC
    publishing again (revision 3).
  - Desktop (`backend.rs`, `commands.rs`, `state.rs`): the forwarded
    `PlaybackCommand` handler refuses commands while unsynced or while another
    device is chosen (Pause stays allowed as a sign-out backstop) and replies
    with an error `CommandResult` instead of touching Soloist; `SyncState`
    transitions that move playback away from this PC (for example from the
    iPhone's Play-from picker) hand off the playing Spotify track to the new
    device, deduplicated with the `sync_set_device` / `sync_set_enabled`
    sends via `last_handoff` (device + URI within 8 s); the dedupe entry is
    only recorded when the frame was sent; `update_playback_remote` ignores
    snapshots from a device that is not the chosen one; `DevicesChanged` falls
    back to this PC when the chosen device was revoked (client-side recovery
    for the live 0.3.0 backend).
  - iPhone (`AppModel.swift`, `SyncSocket.swift`): routing (`activeRoute`,
    `isRemoteOwner`, `ownerLabel`, `wantsVisualizerWatch`) now follows the
    chosen playback device instead of a stale snapshot owner; tapping a
    Spotify song while the PC is chosen sends it to the PC, and choosing This
    iPhone while the PC plays continues the same Spotify song via
    `playSpotifyOnPhone`; `applyRemoteSnapshot` ignores other-owned snapshots
    while this iPhone is chosen (clearing a stale one), ignores own echoes
    while local/library/Connect playback is live, and drops stale phone-owned
    snapshots after relaunch; `maybeRestorePhoneOwnership` respects the chosen
    device, retries after fetch errors and clears a stale Connect snapshot
    when Spotify does not list the phone; `refreshPhoneState` ignores player
    state whose active Connect device is not `connectTarget`;
    `ensurePhoneSpotifyTarget` / `adoptPendingSpotifyTarget` never steal the
    chosen device from another device; `handleIncomingCommand` rejects
    commands while this iPhone is not chosen; `handoff(to:)` matches a
    computer Connect device to a signed-in Harmonia desktop by name, chooses
    that PC and transfers Spotify to Soloist without setting
    `connectTarget`/polling (and activates the target before claiming the
    phone for speaker handoffs, restoring it on failure); `applyDevices` /
    SyncState repair a chosen device that disappeared; `SyncSocket.send`
    serializes frames on a per-socket chain so Play + queue adds keep their
    order.
  - Docs: `docs/USAGE.md` and `docs/ARCHITECTURE.md` corrected (Spotify tap
    while PC chosen, This iPhone continues the song, phone → PC handoff,
    revoked chosen device cleanup).
- Version bumped to 0.4.2 (iOS build 15) across Cargo workspace/lockfile,
  desktop package/lockfile, `tauri.conf.json`, UI version/fixtures, iOS
  `project.yml` and the iOS version fallback.
- Checks after the edits: `cargo test --locked -p harmonia-backend --test
  integration --test library_sync` (16 + 3 passed), `cargo test --locked
  -p harmonia-desktop` (11 passed), `cargo check --locked -p harmonia-desktop`
  (after the version bump) and desktop `npm run build` passed.
  `cargo fmt --check` reports pre-existing formatting diffs across the repo,
  not fixed here. Swift compiled on the macOS tag run `50505827997`; it was
  not run on a device or simulator.
- Release v0.4.2 (tag on `3e4b0b4`, latest, iOS build 15): runs Windows
  `50505827991`, iOS `50505827997`, backend tag `50505827987`, main CI
  `50505824784` and main backend `50505824746` all passed. Six assets verified
  (all HTTP 200): `Harmonia-0.4.2-unsigned.ipa` 2,757,580 bytes SHA-256
  `d5786f87…5212f3` (`Info.plist` 0.4.2 build 15, `unzip -t` clean),
  installer `Harmonia_0.4.2_x64-setup.exe` 5,215,514 bytes SHA-256
  `0d82cc79…02147b`, `.sig` 436 bytes, `latest.json` 904 bytes (version 0.4.2,
  URL and signature match the uploaded `.sig`), portable zip 7,832,200 bytes
  and `Harmonia.exe` 21,647,360 bytes SHA-256 `5f28165f…bd01a1`.
  `/releases/latest` resolves to `v0.4.2`; release notes rewritten. Live
  backend stays 0.3.0 (`/v1/meta`); the backend fix is in source only and
  takes effect when the backend is redeployed (not deployed here).
- Audit: one `freebuff-auditor` pass over the v0.4.2 changes recommended
  clearing stale opposite-owner snapshots on iPhone, avoiding a race between
  phone speaker handoff and the PC auto-handoff, narrowing the idle-snapshot
  doc claim, and only recording sent handoffs; all were applied. Known
  limits: the backend fix is not live until deploy; desktop Connect matching
  uses the shared Harmonia/Soloist device name.
- Not tested live: physical iPhone flows (Spotify tap while PC chosen, This
  iPhone continuation, phone → speaker/PC handoff, relaunch restore),
  two-device PC + iPhone sync on real Spotify accounts, and the desktop
  auto-update to v0.4.2.

## Release v0.4.1 — Spotify songs on the iPhone with no upload (superseded by v0.4.2)

- Feature (v0.4.0, tag `v0.4.0` on `c489200`, superseded by v0.4.1): Spotify
  songs now play on the iPhone through the official Spotify app via Spotify
  Connect, with no upload and no PC.
  - iPhone (`AppModel.swift`): tapping a Spotify song, album, playlist or
    artist when `activeRoute == .none` calls `ensurePhoneSpotifyTarget`:
    claim this iPhone as playback device if needed, refresh
    `/v1/playback/connect-devices`, pick the official Spotify app on this
    iPhone, set it as `connectTarget`, start polling, and play through
    `/v1/player/play?device_id` (or `/v1/player/queue` for Add to queue). If
    Spotify has not listed the phone yet, `openSpotifyForPhone` opens
    `spotify:<type>:<id>` via the `spotify` URL scheme and
    `adoptPendingSpotifyTarget` adopts the phone's Connect device on the next
    foreground (`handleAppBecameActive`).
  - Remote commands: `handleIncomingCommand` on an idle iPhone auto-selects
    Spotify on the phone for `play`/`activate`; if no target is listed, a
    `play(uri)` opens Spotify via `openSpotifyAppAndWait` and acknowledges
    only after iOS accepts the URL.
  - PC (`commands.rs`): `sync_set_device` and `sync_set_enabled` capture the
    current Soloist Spotify URI (playing or paused) before the switch and,
    when the chosen device is not this PC, send a remote
    `PlayerCommand::Play { uri }` to that device after
    `apply_sync_settings`. WS sync_state replays do not resend.
  - iPhone Devices copy, `README.md`, `docs/USAGE.md`,
    `docs/ARCHITECTURE.md` and `docs/DESIGN.md` updated. No backend changes;
    live backend stays 0.3.0.
- Audit fixes (v0.4.1, tag `v0.4.1` on `d62a3b1`, latest):
  `phoneSpotifyDevice` only considers unrestricted `smartphone` devices
  (exact/partial name match with the Harmonia device name or
  `UIDevice.current.name`, then the only smartphone; no tablets); shared
  `activatePhoneSpotifyTarget` helper used by handoff, auto-select and pending
  adoption; `adoptPendingSpotifyTarget` no longer calls
  `claimPhonePlaybackDeviceIfNeeded`, so returning to Harmonia cannot change
  the chosen device on its own; `openSpotifyAppAndWait` waits for the open
  callback before `commandResult`; `executeConnectCommand` treats `:episode:`
  URIs as tracks; idle Add to queue uses `addSpotifyToQueueOnPhone`; unsynced
  copy and docs state that Spotify allows one active stream per account
  (phone Spotify takes over from Soloist, while local and server songs still
  play alongside the PC).
- Version bumped to 0.4.0 then 0.4.1 (iOS build 13 then 14) across Cargo
  workspace/lockfile, desktop package/lockfile, `tauri.conf.json`, UI
  version/fixtures, iOS `project.yml` and the iOS version fallback.
- Checks: `cargo check --locked -p harmonia-desktop` (no warnings) and
  desktop `npm run build` passed after each bump; `cargo test --locked
  -p harmonia-desktop` (11) passed on v0.4.0. Backend source is unchanged, so
  backend tests were not rerun. Swift compiled on the macOS tag runs
  `50414610605` (v0.4.0) and `50416013457` (v0.4.1); it was not run on a
  device or simulator.
- Release v0.4.0 (tag on `c489200`, superseded): runs Windows `50414610481`,
  iOS `50414610605`, backend tag `50414610624`, main CI `50414606495` and
  main backend `50414606438` all passed; notes were replaced and marked
  superseded.
- Release v0.4.1 (tag on `d62a3b1`, latest, iOS build 14): runs Windows
  `50416013523`, iOS `50416013457`, backend tag `50416013561`, main CI
  `50416009766` and main backend `50416009702` all passed. Six assets verified
  (all HTTP 200): `Harmonia-0.4.1-unsigned.ipa` 2,750,992 bytes SHA-256
  `42078f75…4107b6` (`Info.plist` 0.4.1 build 14, `unzip -t` clean),
  installer `Harmonia_0.4.1_x64-setup.exe` 5,213,795 bytes SHA-256
  `d99e137b…25d92`, `.sig` 436 bytes, `latest.json` 904 bytes (version 0.4.1,
  URL and signature match the uploaded `.sig`), portable zip 7,831,239 bytes
  and `Harmonia.exe` 21,630,976 bytes. `/releases/latest` resolves to
  `v0.4.1`; release notes were rewritten and v0.4.0 marked superseded. Live
  backend 0.3.0 (`/healthz` and `/v1/meta` report 0.3.0).
- Audit: one `freebuff-auditor` pass over v0.4.0 found no compile or release
  blocker; its must-fix items (phone-only target selection, unsynced
  one-stream copy) and worthwhile fixes were applied in v0.4.1. Known limits:
  one Spotify stream per account; PC → idle iPhone needs the iPhone online
  with Harmonia able to reach the Spotify app; Spotify playback on the iPhone
  uses the ambient visual because iOS cannot capture another app's audio.
- Not tested live: tap-to-play Spotify on a physical iPhone (with and without
  the Spotify app listed as a Connect device), PC "Play from → iPhone"
  handing over a song, remote play to an idle iPhone, the Spotify deep-link
  fallback, and the desktop auto-update to v0.4.1.

## Release v0.3.2 — reliable media-key routing and iPhone library polish

- v0.3.2 fixes found in an audit of v0.3.0/v0.3.1:
  - Windows media keys / media overlay (`media_session.rs`) now call
    `commands::dispatch_player_command` instead of their own owner lookup, so
    Play/Pause/Next/Previous/Seek go to the chosen iPhone while synced
    instead of starting Soloist on the PC when the shared snapshot is empty.
  - iOS `BakedVisualizer.swift` keeps one payload `Data` and decodes frames
    on demand (previously it copied the payload three times and pre-decoded
    every frame, about 100+ MB for a 60-minute upload); a failed fetch or
    parse now shows "Ambient visual" instead of a stuck "Loading baked
    visuals…".
  - iPhone server library: delete asks for confirmation;
    `ServerLibraryPlayer` reports an unplayable `AVPlayerItem` through a
    toast; remote-command errors `not_playing` and `sync_disabled` show plain
    text on iPhone and PC.
  - Carries all v0.3.1 fixes: desktop Play routing through the chosen device
    and sync-gated local publishing; iPhone claims the playback device before
    Spotify Connect handoff, stops server playback during handoff, blocks
    remote commands while unsynced, clears cached server songs on sign-out,
    and raises the URLSession resource timeout to 300 s; bundled Caddy
    `read_timeout`/`write_timeout` raised to 10m; README artwork wording
    corrected.
- Backend source is unchanged since v0.3.0; the live backend remains 0.3.0.
- Version bumped to 0.3.2 (iOS build 12) across Cargo workspace/lockfile,
  desktop package/lockfile, `tauri.conf.json`, UI version/fixtures, iOS
  `project.yml` and the iOS version fallback.
- Checks after the v0.3.2 edits: `cargo check --locked -p harmonia-desktop`
  (no warnings), `cargo test --locked -p harmonia-desktop` (11 passed) and
  desktop `npm run build` passed. After the v0.3.1 edits,
  `cargo test --locked -p harmonia-backend` passed (18 unit, 16 integration
  and 2 `library_sync` tests). iOS was not compiled locally; the macOS
  `iOS unsigned IPA` tag run `50410608693` on `fadc235` passed (Rust iOS
  library, XcodeGen, Swift build, IPA package), so the new Swift edits
  compile. They were not run on a phone or simulator.
- Published as a normal release on 2026-12-18: tag `v0.3.2` on `main` commit
  `fadc235`, <https://github.com/evictedclient/harmonia-music/releases/tag/v0.3.2>;
  `/releases/latest` resolves to `v0.3.2`. Runs on `fadc235` all passed:
  Windows `50410608777`, iOS `50410608693`, backend tag `50410608767`, main
  CI `50410604680`, main backend `50410604422`.
- Assets verified (six, all HTTP 200): `Harmonia-0.3.2-unsigned.ipa`
  (2,737,317 bytes, SHA-256 `2c745c33…0794bc5`; `Info.plist` 0.3.2 build 12,
  `unzip -t` clean), installer `Harmonia_0.3.2_x64-setup.exe` 5,217,845 bytes
  SHA-256 `7aa21356…b574e3`, `.sig` 436 bytes, `latest.json` 904 bytes
  (version 0.3.2, URL and signature match the uploaded `.sig`), portable zip
  7,826,245 bytes and `Harmonia.exe` 21,606,912 bytes. Release notes for
  v0.3.2 replaced the generated template; v0.3.0 and v0.3.1 notes were
  corrected (v0.3.0 no longer claims Lock Screen artwork for server songs;
  v0.3.1 is marked superseded).
- v0.3.1 (tag `v0.3.1` on `44c64b5`, superseded by v0.3.2) was published
  earlier the same day: runs Windows `50407430217`, iOS `50407430235`,
  backend tag `50407430224` and main CI `50407424858` passed; the first main
  backend run `50407424932` failed on a transient `ghcr.io` DNS timeout and
  passed on rerun. Its generated release notes were replaced with a fix list.
- Live backend stays 0.3.0 on the Oracle Cloud VM (backend source unchanged
  since v0.3.0): `/healthz` and `/v1/meta` report 0.3.0 and
  `/v1/library/tracks` returns 401 without a token. The bundled Caddyfile now
  uses 10-minute read/write timeouts; the live host Caddy config was not
  changed.
- Audit (one `freebuff-auditor` pass over v0.3.0/v0.3.1) found the SMTC
  routing bypass and the baked-visualizer memory copies fixed here. Left as
  follow-ups: the PC cannot start a song on an idle chosen iPhone (the phone
  reports nothing playing in plain text; start playback on the phone first),
  a backend `JoinError` during baking can leave an orphan audio file, and
  playback-routing tests are still backend-only.
- Not tested live: desktop auto-update (v0.3.0/v0.3.1 → v0.3.2), sync
  controls and the device picker in a running Tauri window, media keys in a
  live Windows session, iPhone server-library upload/playback/baked visuals,
  sync and handoff on a physical iPhone, and real MP3/M4A/FLAC uploads.

## Release v0.3.0 — device sync toggle, server song library, baked visuals

- Sync mode and playback device: a Sync / Unsync button on both the desktop
  app (top bar, rail and Devices modal) and the iPhone app (Now Playing and
  Devices tab) switches the account between one shared playback session and
  independent playback. While synced, either device lists the signed-in
  devices and lets you choose which one plays (PC or iPhone); the other device
  shows the shared track and controls it. While unsynced, each device plays
  its own music and the backend ignores shared playback state, remote
  commands (`sync_disabled`) and visualiser relay.
- Backend: new `sync_state.sync_enabled` (default 1) and
  `sync_state.playback_device_id` columns in migration `0002_sync_and_library.sql`;
  `PUT /v1/sync/mode {enabled}` and `PUT /v1/sync/device {device_id}` return
  `SyncSettings` and broadcast `sync_state` (now carrying `sync_enabled` and
  `playback_device_id`). While synced only the chosen device may publish
  `playback_state`; changing the chosen device clears the shared snapshot so
  the new device publishes its own playback. Re-enabling sync resets any
  stale shared snapshot. Sign-out pause logic is skipped while unsynced.
- Server music library: `POST /v1/library/tracks` streams a raw audio upload
  (max 40 MiB; MP3, M4A/MP4, WAV or FLAC) to disk, decodes it with Symphonia,
  analyses it with the shared `harmonia-audio` analyser and stores baked
  visualiser frames (`HMLV` v1 binary, 30 fps, 64 bands u8 + 128 waveform i8
  + rms/peak/energy/flags = 196 bytes per frame, ~1 MiB for 3 minutes) under
  `<library_dir>/<account_id>/` (default `library` next to the SQLite file,
  `HARMONIA_LIBRARY_DIR` overrides). `GET /v1/library/tracks` lists songs for
  the account; `GET /v1/library/tracks/{id}/audio` streams the file with HTTP
  Range support (200/206/416); `GET /v1/library/tracks/{id}/visualizer`
  returns the baked frames; `DELETE /v1/library/tracks/{id}` removes the row,
  audio and frames. All endpoints are account-scoped and require a bearer
  token. History accepts `library:` URIs; remote `play` accepts `library:` and
  `local:` URIs.
- Windows desktop: sync controls in the top bar (device picker while synced
  plus a Synced/Unsynced button), rail footer, and a Sync section in the
  Devices modal with a playback-device list; the online indicator now reads
  Online/Offline so it is separate from sync. New Tauri commands
  `sync_set_enabled`/`sync_set_device`; the host keeps the latest local
  Soloist snapshot separately from the displayed snapshot, pauses Soloist
  when the iPhone is chosen, restores the local snapshot when this PC is
  chosen or sync turns off, blocks remote commands while unsynced, and only
  relays live visuals while synced with this PC as the chosen player.
- iPhone: Sync/Unsync button and Play from device chips in Now Playing, plus
  Sync and Play-from controls in the Devices tab and sync rows in Settings.
  New `Core/BakedVisualizer.swift` decodes `HMLV` frames; new
  `Audio/ServerLibraryPlayer.swift` downloads server songs to the app cache
  and plays them with AVPlayer (background audio, remote commands for
  play/pause/next/previous/seek, snapshots published when this iPhone is the
  chosen playback device). New `Views/ServerLibraryView.swift` lists server
  songs, uploads audio from Files, plays and deletes them; Library and Devices
  link to it. Baked frames are fetched per song and pushed to the visualiser
  at 30 fps from the playback position, so server songs show visuals without
  the PC or sync; the source badge reads "Baked visuals · Harmonia library".
  Local files keep live on-device FFT; PC-owned playback keeps the live relay.
  Unsynced phones stop receiving shared state and keep playing their own
  songs; if the PC is chosen while synced, phone playback stops.
- Version bumped to 0.3.0 across Cargo workspace/lockfile, desktop
  package/lockfile, `tauri.conf.json`, UI version/fixtures, iOS `project.yml`
  (build 10) and the iOS version fallback.
- Checks: `cargo test --locked -p harmonia-backend` passed 18 unit tests (incl.
  range parser and quantiser), 16 integration tests and the 2 new
  `library_sync` tests (WAV upload -> baked frames -> Range 200/206/416 ->
  account isolation -> delete; sync mode, chosen device gating, unsynced
  remote-command refusal, live-relay gating and re-enable reset);
  `cargo test --locked -p harmonia-protocol -p harmonia-core -p harmonia-audio
  -p harmonia-ffi` passed (7+14 audio tests plus protocol/core/ffi suites);
  `cargo check --locked -p harmonia-desktop -p harmonia-backend` passed with no
  warnings; desktop `npm run build` (`tsc --noEmit && vite build`) passed;
  `cargo test --locked -p harmonia-desktop` passed all 11 tests. The manual
  macOS `iOS unsigned IPA` workflow on commit `8b4813c` passed (run
  `50402773580`: Rust iOS library, XcodeGen, Swift app build, IPA package), so
  the new Swift files compile; they were not run on a phone or simulator.
- Published as a normal release on 2026-12-18: tag `v0.3.0` on `main` commit
  `8b4813c`, <https://github.com/evictedclient/harmonia-music/releases/tag/v0.3.0>.
  `/releases/latest` resolves to `v0.3.0`; the release notes describe the
  v0.3.0 changes. Runs on `8b4813c` all passed: Windows `50403154730`, iOS
  `50403154850`, backend tag `50403154788`, main CI `50402762334`, main
  backend `50402762432`. The iOS tag run attached
  `Harmonia-0.3.0-unsigned.ipa` (2,729,043 bytes SHA-256 `e99e959a…7a8104`;
  `Info.plist` 0.3.0 build 10, zip test clean). All six assets are present and
  return 200: installer 5,215,173 bytes SHA-256 `5ef466af…64bd4f`, `.sig` 436
  bytes, `latest.json` 904 bytes (version 0.3.0, URL and signature match the
  uploaded `.sig`), portable zip 7,825,894 bytes and `Harmonia.exe`
  21,605,888 bytes. The backend tag run built the multi-arch 0.3.0 image.
- Live backend 0.3.0 on the Oracle Cloud VM: server clone pulled to `main`
  `8b4813c`, `.env` backed up to
  `~/harmonia-backups/harmonia-env-20261218-pre-0.3.0.bak` (mode 600),
  `HARMONIA_IMAGE_TAG=0.3.0`, backend container recreated healthy
  (`ghcr.io/evictedclient/harmonia-music-backend:0.3.0`). Public checks:
  `/healthz` 200 `{"status":"ok","version":"0.3.0"}`, `/v1/meta` reports
  0.3.0 / protocol 1 / `spotify_configured: true`, `/device` 400, HTTP→HTTPS
  308, `/v1/library/tracks` and `PUT /v1/sync/mode` return 401 without a
  token, existing sites `hexiumtrades.pp.ua` 200 and `octanetrades.pp.ua` 302,
  container healthy. Authenticated upload/sync calls were not run on the live
  server (covered by local integration tests).
- Not tested live: the new desktop sync controls, device picker and
  phone-owned playback in a running Tauri window (and the live v0.2.7 →
  v0.3.0 desktop auto-update); uploading/playing server songs, baked visuals,
  sync toggle and playback-device choice on a physical iPhone or simulator;
  an actual MP3/M4A/FLAC upload (the automated test covers WAV baking).

## Release v0.2.7 — custom window frame, stage cover, lyrics, media cover, iOS parity

- Custom Windows title bar: `tauri.conf.json` sets `decorations: false`,
  `shadow: true` and `backgroundColor: "#06141B"`; on Windows 11 the host
  calls `DwmSetWindowAttribute` with `DWMWA_WINDOW_CORNER_PREFERENCE` /
  `DWMWCP_ROUND` so the window corners are rounded. `index.html` wraps the app
  in `.app-frame` (`--window-radius: 8px`, abyss/harbour background) with a
  36 px `header.titlebar` (`--title-h`) holding the brand mark, wordmark and
  minimise / maximise / close buttons; `src/titlebar.ts` wires the Tauri
  window API, swaps the maximise label with window state and stays inert in
  the browser preview. `capabilities/default.json` grants only the window
  permissions the bar uses (start dragging, minimise, toggle maximise, close).
  Full-height fixed layers (stage overlay, queue drawer, modals, account
  menu, mobile rail and sign-in atmosphere) start below the title bar, so the
  bar keeps one colour.
- Fixed the big Stage overlay cover bug: `updateStage` and
  `updateStageOverlay` now use `syncSleeveArt` (`src/utils.ts`) and keep the
  existing sleeve `<img>` while the same track URI is shown. Only a track
  change or a missing sleeve rebuilds the art, and the big sleeves load
  eagerly (`cover(..., { eager: true })`). Heart, visualiser mode, palette and
  other UI interactions no longer swap the cover for the album art.
- Windows media-session cover art: `media_session.rs` now sets the SMTC
  display updater thumbnail from the track cover (`track.cover_url`, falling
  back to `track.album.cover_url` when the track URL is missing or not
  HTTPS) with `RandomAccessStreamReference::CreateFromUri`, after checking
  that the URL is HTTPS with a host and at most 2048 characters. The Windows media overlay and
  other apps that read media sessions can now show the artwork instead of a
  generic note icon. The track key includes the cover URL, so a late or
  changed cover refreshes the session; enabled the `windows` crate
  `Storage_Streams` feature (no lockfile change).
- Lyrics: new `apps/desktop/src-tauri/src/lyrics.rs` and `lyrics_get` command
  look up lyrics on LRCLIB (`/api/get`, then `/api/search` fallback within 5 s
  of the track duration, 8 s request timeout, `Retry-After` on 429, descriptive
  User-Agent; no API key; search candidates with no duration are skipped
  when the track duration is known). The parser handles `[mm:ss.xx]`, `[mm:ss.xxx]`,
  `[mm:ss]`, `[hh:mm:ss.xx]`, multiple timestamps per line and enhanced word
  tags; 6 unit tests pass. The UI adds a Lyrics card to the Resonance stage
  sidebar and the full Stage overlay: synced lines are click-to-seek buttons,
  the active line is highlighted and auto-scrolled every 250 ms tick, and
  plain text, instrumental, not found, loading and error states are handled;
  not-found and failed lookups show Try again, and not-found results are not
  cached. Toggle it from the dock, stage header, overlay, the card's X, or
  `L`; `Esc` closes it when no overlay is open.
- iOS parity: new `apps/ios/Harmonia/Audio/SystemNowPlaying.swift` is the single
  owner of `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter`; `AppModel`
  publishes title, artist, album, elapsed time, rate and artwork for local
  files, Spotify on the iPhone (Connect target) and PC-owned playback. Local
  files use embedded art; remote tracks load the HTTPS track cover (album
  cover fallback, same URL limits as the Windows host) with an in-memory
  cache. Lock-screen play/pause/toggle, next, previous and seek call the same
  `AppModel` command paths; idle playback and sign-out clear the session.
  `LocalAudioPlayer` no longer registers its own MediaPlayer handlers. New
  `Core/LyricsController.swift` and `Views/LyricsView.swift` add an LRCLIB
  lyrics card to iOS Now Playing (speech-bubble toggle in the top bar; replaces
  the visualiser controls and Up next while open): `/api/get` then `/api/search`
  fallback, same 5 s duration filter, `Retry-After` and User-Agent as the
  desktop host, LRC parser with multiple timestamps and enhanced word tags,
  synced line highlight/auto-scroll every 250 ms, click-to-seek, plain,
  instrumental, not-found + Try again, loading and error states; found results
  are cached in memory per track URI + duration, not-found results are not.
- Checks: `cargo test --locked` passed all 11 desktop unit tests (6 lyrics,
  3 config, 2 media session) and `cargo check --locked` passed in
  `apps/desktop/src-tauri`; `npm run build` (`tsc --noEmit && vite build`) and
  `npm run tauri build -- --debug --no-bundle` passed (debug app built with
  the new capabilities/config, not launched).
  Browser fixture preview (1440×900,
  2026-12-18): title bar renders at 36 px above the workspace; the Stage
  overlay starts below the bar; the same sleeve `<img>` node kept
  `/covers/velvet-static.svg` after the overlay heart click and after a
  visualiser mode change; lyrics loaded 14 synced lines with the active line
  highlighted and scrolled into view; clicking line 13 seeked playback to
  that line's timestamp (active line moved to it); cover `<img>` and lyrics
  DOM both survived a heart click while lyrics were open; console had no
  errors.
- iOS checks: the Windows PC has no Swift or Xcode toolchain, so the Swift
  changes were not compiled locally; the manual macOS `iOS unsigned IPA`
  workflow on commit `f3355c3` passed (run `50385365259`: Rust iOS library,
  XcodeGen project, unsigned app build and IPA package), and the main CI run
  `50385349734` passed (Rust tests, desktop UI build, Windows desktop check).
  The new iOS flows were not run on a phone or simulator.
- Audit pass: `pick_best` no longer lets candidates with no duration outrank
  a close-duration match when the track duration is known (covered in the
  existing unit test); `not_found` results are no longer cached and show Try
  again; duplicate lyrics updates were removed from `refreshLyricsUi` and
  `renderPlaybackUI`; docs were corrected for Esc order, lyric fonts/colours
  and security wording. All checks above and the debug Tauri build were re-run
  after these fixes.
- Not checked: the custom title bar in a running Tauri app (drag, minimise,
  maximise/restore, close-to-tray, Windows 11 DWM rounded corners), live
  LRCLIB lookup through the Tauri host, the plain/instrumental/not-found/error
  lyrics states in a real window, the cover thumbnail in the Windows media
  overlay or another media-session reader, the 900×620 minimum window size,
  and the iOS Now Playing artwork/commands and lyrics card on a phone or
  simulator.
- Version bumped to 0.2.7 across Cargo workspace/lockfile, desktop
  package/lockfile, `tauri.conf.json`, UI version/fixtures, iOS
  `project.yml` (build 9) and the iOS version fallback.
- Published as a normal release on 2026-12-18: tag `v0.2.7` on `main` commit
  `2fab993`, <https://github.com/evictedclient/harmonia-music/releases/tag/v0.2.7>.
  `/releases/latest` resolves to `v0.2.7`; the release notes were edited to
  describe the v0.2.7 changes. Runs on `2fab993` all passed: Windows
  `50391222639`, iOS `50391222612`, backend tag `50391222526`, main CI
  `50391216513`, main backend `50391216426`. The iOS tag run compiled the
  iOS parity changes and attached `Harmonia-0.2.7-unsigned.ipa` (2,569,505
  bytes SHA-256 `32d29919…070f87`; `Info.plist` 0.2.7 build 9, zip test
  clean). All six assets are present and return 200: installer 5,195,497
  bytes SHA-256 `6f250604…c594430`, `.sig` 436 bytes, `latest.json` 904 bytes
  (version 0.2.7, URL and signature match the uploaded `.sig`), portable zip
  7,804,905 bytes and `Harmonia.exe` 21,512,704 bytes. The backend tag run
  built the multi-arch 0.2.7 image; backend source is unchanged.

## Release v0.2.6

- `harmonia-audio` now normalises
  loudness before analysis so the same song maps to the same bars at any
  Soloist volume. Each window is gained toward a fixed RMS target of 0.10
  (gain clamped 0.05–400, attack 0.35 / release 0.18 per FFT window); raw
  `rms`/`peak` stay unscaled for the UI silence gate, and near-silence below
  RMS 0.00006 or peak 0.0002 holds gain and feeds zeros. Bands, waveform,
  energy and beat all use the normalised window, so desktop visuals and the
  iPhone relay match. Desktop `visualizer.ts` and iOS `VisualizerView.swift`
  multiply the synced sensitivity setting (range unchanged 0.5–2.0) by 3.
- Desktop host: enabled Tauri's `tray-icon` feature, added `tray.rs`, and set a
  tray icon with `Open Harmonia`, `Play / Pause` and `Quit Harmonia`; a left
  click restores the window. Closing the main window prevents close and calls
  `window.hide()`, then stops local capture (`audio::set_local_active(false)`)
  while remote watchers keep capture alive through their own flag. Restoring
  the window emits `window://shown`; the UI forces a fresh visibility sync and
  restarts local capture only if a stage canvas is visible. Soloist and the
  sync WebSocket keep running while hidden. Tray Play / Pause uses the shared
  `commands::dispatch_player_command` helper (remote owner over the sync
  WebSocket or local Soloist); on error it shows the window before emitting a
  warning toast. Quit calls `app.exit(0)` so the existing `RunEvent::Exit`
  cleanup stops Soloist and audio capture.
- Added a Windows single-instance guard (`single_instance.rs`, using existing
  `windows` crate features `Win32_Security` and `Win32_System_Threading`, no
  lockfile change): a per-session named mutex plus a named auto-reset event.
  A later launch signals the event, asks the running app to restore its window
  and exits before Tauri, Soloist or the sync WebSocket start.
- Checks: `cargo test -p harmonia-audio --locked` passed 20 tests (added
  quiet 0.008 vs loud 0.8 playback producing the same bands/waveform/energy,
  very quiet 0.0015 playback still driving bars, below-gate noise staying
  silent; chord/tone tests and the simplified warmed-up chunking check updated
  for the RMS target), `cargo check -p harmonia-desktop --locked` passed with no
  warnings, desktop `npm run build` passed and the debug Tauri build
  (`npm run tauri build -- --debug --no-bundle`) passed.
- Live debug-app checks (Windows 11, live backend and Soloist, WebView2 CDP):
  playing `Gët Busy` on Soloist volume 80 vs 15 gave raw capture peaks
  0.2360/0.2397 vs 0.0062/0.0056 (about 40×) while normalised `max_energy`
  stayed 0.1587–0.2497 across both volumes; the stage badge stayed `Live from
  the song` and the console was clean. After the tray/single-instance changes
  (app pid 14068, Soloist tree root 9800, child 6092, main HWND 262640):
  before close the badge was `Live from the song` at 1:51; closing with
  WM_CLOSE hid the window (`IsWindowVisible` false; log `main window hidden to
  tray`), the badge returned to `Ambient` (local capture stopped; UI
  `document.hidden` still false), the app and Soloist stayed alive, the UI
  stayed `Synced`, and playback continued (1:54, then 2:12 after restore; an
  external process-loopback capture of Soloist measured `max_peak` 0.0126,
  `max_energy` 0.1716 while the window was hidden). Launching a second debug
  instance exited 0 in 295 ms with log `another Harmonia instance is running;
  asked it to show its window`; the first HWND became visible again, only one
  app process and one Soloist tree existed, the badge returned to `Live from
  the song`, sync stayed true and the console was clean. Tray icon setup
  succeeded; the tray click actions (Open Harmonia, Play / Pause, Quit
  Harmonia) were not clicked live because the desktop was in use, and the
  tray Quit cleanup path was not exercised live (test processes were
  force-stopped afterwards with none left). The iOS Swift sensitivity change
  was not compiled locally; the v0.2.6 release workflow builds it.
- Version bumped to 0.2.6 across Cargo workspace/lockfile, desktop
  package/lockfile, `tauri.conf.json`, UI defaults/fixtures, iOS
  `project.yml` (build 8) and the iOS version fallback. Post-bump checks:
  `cargo test -p harmonia-audio --locked` (20 passed),
  `cargo check --locked -p harmonia-desktop -p harmonia-backend`, desktop
  `npm run build` and the production fixture-leak check passed.
- Published as a normal release on 2026-12-18: tag `v0.2.6` on `main` commit
  `422b153`, <https://github.com/evictedclient/harmonia-music/releases/tag/v0.2.6>.
  `/releases/latest` resolves to `v0.2.6`; the release notes were edited to
  describe the v0.2.6 changes. Runs on `422b153` all passed: Windows
  `50359652342`, iOS `50359652448`, backend tag `50359652382`, main CI
  `50359646941`, main backend `50359646769`. The iOS tag run compiled the
  Swift sensitivity change and attached `Harmonia-0.2.6-unsigned.ipa`
  (2,473,747 bytes SHA-256 `93d6806a…817199`; `Info.plist` 0.2.6 build 8).
  All six assets are present: installer 5,162,441 bytes SHA-256
  `fab0c620…2b8300`, `.sig` 436 bytes, `latest.json` 904 bytes (version
  0.2.6, URL and signature match the uploaded `.sig`), portable zip 7,736,165
  bytes and `Harmonia.exe` 21,359,104 bytes. The backend tag run built the
  multi-arch 0.2.6 image (`0.2.6`/`0.2`/`latest`); backend source is
  unchanged, so the live VM stays on 0.2.4.
- Live Windows auto-update v0.2.5 → v0.2.6: launching the installed 0.2.5
  app (pid 10300, Soloist tree 19800/20752) triggered the start-up update
  check; about 12 s later the installed exe was FileVersion 0.2.6 with new
  pid 10816 and one Soloist tree (root 3096, child 28920), with no orphan and
  window title `Harmonia`. Test processes were force-stopped afterwards with
  none left; the installed app is now 0.2.6. The tray menu actions (Open
  Harmonia, Play / Pause, Quit Harmonia) and tray Quit cleanup were still not
  clicked live, and background phone control was not tested on a physical
  iPhone.

## Release v0.2.5

- The Windows visualiser now captures only Soloist's audio. `harmonia-audio`
  activates WASAPI process loopback (`ActivateAudioInterfaceAsync` with
  `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK` and
  `PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE`) for the Soloist process
  Harmonia started instead of the default render device's system mix.
  `start_process_loopback(process_id, ...)` replaces `start_loopback`.
- Desktop host records Soloist's PID when it spawns it, restarts capture when
  Soloist starts again, and stops capture with "Visuals start when Soloist is
  running." while Soloist is not running. The stage badge reads "Live from the
  song" while audible frames arrive and returns to "Ambient" after 1.2 s of
  silence (silence frames still let the bars decay). Process loopback needs
  Windows 11 / build 20348 or newer; it never falls back to capturing the
  whole system mix. Audit follow-ups: timed-out process-loopback activation
  keeps its boxed parameters alive, the capture-failure message names Soloist,
  and the `VisualizerEngine` live state uses a 1.2 s signal tail.
- Local checks before the bump: `cargo test -p harmonia-audio` (17 tests,
  including format, PROPVARIANT layout and PCM16 decode),
  `cargo check --locked -p harmonia-desktop` and desktop `npm run build`
  passed.
- Live Windows 11 (build 26300) capture checks with the process-loopback
  example against a running Soloist tree (root pid 22824, child 9876, ws port
  61655): while Soloist was paused, a separate PowerShell process played a
  440 Hz tone; capturing the tone's own PID gave max_peak 0.2475, while
  capturing Soloist at the same time gave max_peak 0.0000. With Soloist
  playing "Under Your Spell", capturing Soloist gave max_peak 0.0126 and
  energy 0.0160. Starting capture while Soloist was paused and sending play
  0.5 s later gave max_peak 0.0124 once playback began. All runs produced ~40
  frames in 1.5 s at 48 kHz; the installed v0.2.4 app was used to start
  Soloist. A post-audit tone capture still peaked at 0.2475.
- Working-tree desktop app UI test (Windows 11, live backend and Soloist,
  debug build from the working tree with WebView2 remote debugging): the
  Resonance stage started paused (`Ambient`, play button "Play"); pressing
  Play showed "Live from the song" (`is-live`) and playing bars; Pause
  returned the badge to `Ambient` after the 1.2 s tail. Settings → Soloist →
  Stop Soloist changed the panel to `Stopped` (Start button shown), ended the
  Soloist process tree, and the stage showed badge `Ambient` with the note
  "Visuals paused" (tooltip "Visuals start when Soloist is running."). Start
  Soloist returned to `Running` on a new local socket (21579) with a new
  Soloist tree (root pid 21564, child 29016 under app pid 22268); the paused
  note cleared, and Play showed "Live from the song" again. Console was clean;
  the app closed gracefully and stopped Soloist.
- Version bumped to 0.2.5 across Cargo workspace/lockfile, desktop
  package/lockfile, `tauri.conf.json`, UI defaults/fixtures, iOS
  `project.yml` (build 7) and the iOS version fallback. Post-bump checks:
  `cargo check --locked -p harmonia-desktop -p harmonia-backend`,
  `cargo test -p harmonia-audio --locked` (17 passed) and desktop
  `npm run build` passed.
- Audit follow-ups on v0.2.5: the full-stage overlay paused note carries
  `app.audio.message` as its tooltip, Soloist PID clearing happens under the
  Soloist lock with the generation check so an old monitor/stop cannot clear a
  new Soloist's PID, a long frame gap resets the live signal tail, and
  USAGE/DESIGN describe the 1.2 s audible-signal rule.
- Final working-tree UI checks on the rebuilt debug app covered stopping
  Soloist while the song was playing: the badge returned to `Ambient`
  (`is-live` false), `Visuals paused` stayed with the reason tooltip, and the
  full-stage overlay showed the same note and tooltip.
- Published as a normal release on 2026-12-18: tag `v0.2.5` on `main` commit
  `e7bea03`, <https://github.com/evictedclient/harmonia-music/releases/tag/v0.2.5>.
  `/releases/latest` resolves to `v0.2.5`; the release notes describe the
  visualiser changes. Runs all succeeded: Windows `50346098462`, iOS
  `50346098295`, backend tag `50346098296`, main CI `50346074164`, main
  backend `50346074464`. Six assets verified (all URLs 200): IPA 2,473,153
  bytes SHA-256 `7ab26206…3ad36a` (`Info.plist` 0.2.5 build 7), installer
  5,083,820 bytes SHA-256 `2a23cba0…838e02eb`, `.sig` 436 bytes, `latest.json`
  904 bytes (version 0.2.5, URL and signature match the uploaded `.sig`),
  portable zip 7,629,481 bytes, `Harmonia.exe` 21,026,816 bytes. The backend
  tag run built the multi-arch 0.2.5 image (`0.2.5`/`0.2`/`latest`, digest
  `sha256:9005410b…47398b`); backend source is unchanged and the live VM
  stays on 0.2.4.
- Live Windows auto-update v0.2.4 → v0.2.5: launching the installed 0.2.4
  app started one Soloist tree (pid 17936 parent 30036, child 27876), then
  the start-up check updated the installed exe to FileVersion 0.2.5 and
  relaunched it (new pid 21676, one Soloist tree pid 30332 parent 21676,
  child 30668, no orphan). Settings → Account showed `Connected` and
  `Harmonia 0.2.5 protocol v1`; the stage started paused with `Ambient`. Play
  showed `Live from the song`; Stop Soloist while playing changed the panel
  to `Stopped` and the stage to `Ambient` with `Visuals paused` (tooltip
  `Visuals start when Soloist is running.`). Start Soloist returned to
  `Running` (local socket 55083) with a new Soloist tree (root 21316, child
  29976 under 21676); the note cleared, Play showed `Live from the song`, and
  Pause returned to `Ambient`. Console was clean; the app closed gracefully
  and stopped Soloist.

## Release v0.2.4

- Fixes from real iPhone testing and follow-up hardening:
  - Devices keep independent sign-ins. `DELETE /v1/devices/{id}` now accepts
    only the caller's own device id (other ids return `403 forbidden`, "Each
    device signs in separately. Sign out on that device instead."). Desktop
    and iPhone device lists only show a sign-out button on the current device.
  - Signing out stops shared playback: desktop `auth_logout`/`device_unlink`
    pause Soloist first; backend logout/self-revoke sends a `pause`
    `PlaybackCommand` to another online playback owner, persists and broadcasts
    a paused snapshot (or an idle snapshot when the leaving device owned
    playback), and makes a best-effort Spotify pause request; iPhone pauses
    Connect/local/remote playback before signing out; desktop `clear_auth`
    clears playback and the Windows media session.
  - Backend `persist_playback` now stamps the incremented revision into the
    stored snapshot itself; new WS clients receive `playback.revision ==
    playback_revision` in `sync_state`.
  - Desktop publishes locally owned playback optimistically for pause/resume,
    rolls back if Soloist rejects the command, ignores local Soloist events
    after sign-out, and re-checks visualizer relay capture when Soloist changes
    playback ownership.
  - Desktop now publishes now-playing state to Windows System Media Transport
    Controls (`apps/desktop/src-tauri/src/media_session.rs`): title, artist,
    album, playback status, timeline, and play/pause/next/previous/seek
    controls routed to the local Soloist or the remote playback owner. Apps
    that read SMTC (Windows media overlay, Music Presence and similar) can
    detect and control playback; Discord's built-in "Listening to Spotify"
    still only reads the Spotify app itself.
  - iPhone reconnects its WebSocket immediately on returning to the foreground
    and updates pause/resume optimistically; `sync_state` now updates the
    revision high-water mark. Devices view only offers Sign out on this iPhone.
- Version bumped to 0.2.4 across Cargo workspace/lockfile, desktop
  package/lockfile, `tauri.conf.json`, UI defaults/fixtures and iOS
  `project.yml` (build 6). Local checks: `cargo test -p harmonia-backend`
  passed (16 integration tests, including device isolation/sign-out pause and
  stored snapshot revision), `cargo check -p harmonia-backend -p
  harmonia-desktop` passed, desktop `npm run build` passed.
- Published as a normal release on 2026-12-18: tag `v0.2.4` on `main` commit
  `9304a93`, <https://github.com/evictedclient/harmonia-music/releases/tag/v0.2.4>.
  `/releases/latest` resolves to `v0.2.4`. Runs all succeeded: Windows
  `50321637728`, iOS `50321637881`, backend tag `50321637701`, main CI
  `50321835576`, main backend `50321835501`. Six assets verified: IPA
  2,473,127 bytes SHA-256 `de617aed…aff912` (`Info.plist` 0.2.4 build 6),
  installer 5,064,574 bytes SHA-256 `47901502…598877`, `.sig` 436 bytes,
  `latest.json` 904 bytes (version 0.2.4, URL and signature match the
  uploaded `.sig`), portable zip 7,606,531 bytes, `Harmonia.exe` 20,961,280
  bytes.
- Live Windows auto-update: the installed 0.2.3 app updated itself at launch
  to 0.2.4 (new exe FileVersion 0.2.4, new pid 31720) and started one Soloist
  process tree under itself (pid 22344 parent 31720, child 15956, ws port
  26444) with no orphan. Devices modal showed only "Sign out this PC" on the
  PC row and no button on the other device; pairing text and the "Test Phone
  linked." panel matched the new copy. Windows SMTC listing showed
  `app.harmonia.desktop` with title/artist/album/status/timeline and working
  play, pause and next controls: Soloist went Playing → Paused → Playing and
  Next switched "Under Your Skin" → "the kill 2", with SMTC title, artist and
  timeline updating to match.
- Live backend 0.2.4 on the Oracle Cloud VM: server clone pulled to `9304a93`,
  `.env` backed up to `~/harmonia-backups/harmonia-env-20261218-pre-0.2.4.bak`
  (mode 600), `HARMONIA_IMAGE_TAG=0.2.4`, container recreated healthy with
  `ghcr.io/evictedclient/harmonia-music-backend:0.2.4`. Public checks:
  `/healthz` 200 `{"status":"ok","version":"0.2.4"}` with security headers,
  `/v1/meta` reports 0.2.4 / protocol 1 / `spotify_configured: true`, `/device`
  400, HTTP→HTTPS 308, existing host sites `hexiumtrades.pp.ua` 200 and
  `octanetrades.pp.ua` 302.
- Live API/WS checks against 0.2.4 with a newly QR-paired Test Phone: the
  phone token's `DELETE /v1/devices/{desktop_id}` returned 403 "Each device
  signs in separately. Sign out on that device instead." and desktop stayed
  present/online. A fresh WS `sync_state` reported `playback_revision` 880 and
  stored snapshot revision 880. Remote controls from the simulated phone: play
  → playing snapshot in 24 ms, pause → paused snapshot in 24 ms, next while
  paused → new track "Under Your Spell" playing snapshot in 34 ms; 38
  visualizer frames arrived in ~1.5 s while watching. Signing the test phone
  out (`POST /v1/logout`, 204) closed its socket, paused desktop Soloist
  (paused at 903 ms), changed SMTC to Paused, and left the desktop signed in
  and `Synced`.
- Physical iPhone: the mirroring app reported the iPhone was on the lock
  screen ("Unlock screen, then press Start mirroring"), so 0.2.4 was not run on
  the physical phone. The iOS Swift changes compiled on the macOS CI runner
  and packed the 0.2.4 build 6 IPA; sideload it to test the new foreground
  reconnect, optimistic pause and self-only sign-out UI.

## Release v0.2.3

- Patch release with the same app code as v0.2.2 (version bump only),
  published as a normal release on 2026-12-18 to live-test the desktop updater
  fix on the installed v0.2.2 build:
  <https://github.com/evictedclient/harmonia-music/releases/tag/v0.2.3>
  (tag `v0.2.3` on `main`, commit `eb78fef`). `/releases/latest` resolves to
  `v0.2.3`.
- Version bumped to 0.2.3 across Cargo workspace/lockfile, desktop
  package/lockfile, `tauri.conf.json`, UI defaults/fixtures and iOS
  `project.yml` (build 5). Local checks: desktop `npm run build` and
  `cargo check --locked -p harmonia-desktop` passed.
- Runs on `eb78fef`: Windows release `50189268310`, iOS `50189268340`,
  backend tag `50189268291`, main CI `50189263458` and main backend
  `50189263562` — all success. Release assets verified (6 assets, not a
  prerelease, all URLs 200): `Harmonia-0.2.3-unsigned.ipa` (2,473,290 bytes,
  SHA-256 `5586f91197e0e471e61a5f154d633609ffda711672b9553e600327914fdc44ff`;
  `Info.plist` 0.2.3 build 5), `Harmonia_0.2.3_x64-setup.exe` (5,041,454
  bytes, SHA-256
  `49aaac776460fbe84327f4ccf09f9d0d0e7c82f76f434c0c3cc0c8f52e8a05c2`),
  `Harmonia_0.2.3_x64-setup.exe.sig` (436 bytes), `latest.json` (904 bytes;
  version 0.2.3, URL and signature match the uploaded `.sig`),
  `Harmonia-windows-portable.zip` (7,574,681 bytes) and `Harmonia.exe`
  (20,839,936 bytes).
- Live auto-update test (2026-12-18): the installed v0.2.2 app was launched
  and its start-up update check downloaded and installed v0.2.3. The
  relaunched app reports FileVersion 0.2.3 (new pid) and started one Soloist
  process tree under itself (Soloist 2.0.0.36, local socket 15359;
  `soloist.pid`/`ws.addr`/`ws.port` recreated by the new app) with no orphaned
  Soloist left behind. Desktop UI showed `Synced`, Settings → Account
  `Connected` / `Harmonia 0.2.3` / protocol v1, Settings → Soloist `Running`,
  and the stage `Live from system audio`. The earlier v0.2.0 -> v0.2.1 and
  v0.2.1 -> v0.2.2 updates were run by app versions without the stop-Soloist
  fix and both orphaned Soloist; v0.2.2 contains the fix, so the v0.2.2 ->
  v0.2.3 update exercised it. The manual "Check for updates" button was
  clicked on 0.2.3 but no visible result was captured; manual install uses
  the same stop-then-install path as the automatic update.
- Backend 0.2.3 deployed to the live Oracle Cloud VM: server clone pulled to
  `eb78fef`, `.env` backed up to
  `~/harmonia-backups/harmonia-env-20261218-pre-0.2.3.bak` (mode 600),
  `HARMONIA_IMAGE_TAG=0.2.3`, backend container recreated healthy
  (`ghcr.io/evictedclient/harmonia-music-backend:0.2.3`). Public checks:
  `/healthz` 200 `{"status":"ok","version":"0.2.3"}` with security headers,
  `/v1/meta` reports `version: 0.2.3`, `protocol_version: 1`,
  `spotify_configured: true`, `/device` 400 sign-in page, HTTP→HTTPS 308,
  existing sites `hexiumtrades.pp.ua` 200 and `octanetrades.pp.ua` 302, Caddy
  active, backend listens only on `127.0.0.1:8788`.

## Release v0.2.2

- Fixed the desktop auto-update path so Soloist is stopped before the Windows
  updater exits the app (`apps/desktop/src-tauri/src/updater.rs`). A live test
  of v0.2.0 -> v0.2.1 showed the NSIS updater exits with
  `std::process::exit(0)`, skipping the normal Tauri exit event: the old
  Soloist stayed alive, the new app deleted its socket files and could not
  start another Soloist ("Soloist did not start its local socket").
  `install_update` now downloads and verifies the update, awaits
  `soloist::stop`, then installs; automatic and manual updates share this path.
- Version bumped to 0.2.2 across Cargo workspace/lockfile, desktop
  package/lockfile, `tauri.conf.json`, UI defaults/fixtures and iOS
  `project.yml` (build 4).
- Checks: `cargo test --locked --workspace --exclude harmonia-desktop` passed
  (107 tests), `cargo check --locked -p harmonia-desktop` passed and desktop
  `npm run build` passed.
- Published as a normal release on 2026-12-18 (tag `v0.2.2` on `c666b63`) with
  6 assets (`Harmonia-0.2.2-unsigned.ipa`, 2,473,356 bytes, build 4;
  `Harmonia_0.2.2_x64-setup.exe`, 5,042,032 bytes; `.sig`; `latest.json`;
  `Harmonia-windows-portable.zip`, 7,570,483 bytes; `Harmonia.exe`,
  20,839,936 bytes). Runs on `c666b63`: Windows `50187483006`, iOS
  `50187482959`, backend tag `50187482954`, main CI `50187477569`, main
  backend `50187477538` — all success. Backend 0.2.2 was deployed healthy on
  the live VM before the 0.2.3 upgrade. The installed v0.2.1 app updated to
  v0.2.2, but v0.2.1 did not contain the fix, so that update orphaned Soloist
  as expected; the v0.2.2 -> v0.2.3 update confirmed the fix.

## Release v0.2.1

- A clean v0.2.0 install on Windows exposed a desktop sync bug: the WebSocket to
  the HTTPS backend failed with
  `sync WebSocket connect failed error=URL error: TLS support not compiled in`,
  leaving the app Offline and breaking remote control, live device updates and
  visualizer relay. The desktop's `tokio-tungstenite` now enables
  `rustls-tls-webpki-roots` (`apps/desktop/src-tauri/Cargo.toml`); the backend
  protocol is unchanged.
- Devices modal fix: the pairing panel kept showing "<phone> linked." after
  that phone was disconnected. `pairingClaimed` now stores the claimed device
  id and clears when `devices://changed` no longer contains that id (including
  when this PC disconnects it), so a second device with the same name cannot
  keep the panel stuck.
- Version bumped to 0.2.1 across Cargo workspace/lockfile, desktop
  package/lockfile, `tauri.conf.json`, UI defaults/fixtures and iOS
  `project.yml` (build 3).
- Live verification on the final local 0.2.1 build: sign-in/session restored,
  sync shows `Synced` over `wss`; QR pairing, claim via `POST
  /v1/pairing/claim`, device list and Disconnect were exercised; after
  disconnecting a test phone the pairing panel returns to `Show pairing code`;
  Soloist 2.0.0.36 launched from Settings and Spotify Connect device
  "Harmonia Desktop" was selected in the Spotify desktop app; playing from
  Harmonia works and the stage shows `Live from system audio`; a simulated
  iPhone WebSocket client (paired via QR link, `wss /v1/ws`) received 104
  visualizer frames in 4 s (64 bands, 128 waveform values, 48 kHz) from
  "Harmonia Desktop", got `command_ack ok=true` for remote pause, play and
  volume 45 → 40, and saw playback state change. No physical iPhone was
  available.
- Checks: `cargo test --locked --workspace --exclude harmonia-desktop` passed,
  `cargo check --locked -p harmonia-desktop` passed, desktop `npm run build`
  passed, and a local signed `npm run tauri build` produced
  `Harmonia_0.2.1_x64-setup.exe` (5,142,324 bytes, SHA-256
  `dca9d26d5a58f30e7f3a7cd171a93d9fc6ffb5cbebf80c21145a1ee0e2a9bd14`) and
  its `.sig` (436 bytes).

## Release v0.2.0

- Released as a normal (non-prerelease) GitHub release on 2026-12-17:
  <https://github.com/evictedclient/harmonia-music/releases/tag/v0.2.0>
  (tag `v0.2.0` on `main`, commit `c9a274a`). `/releases/latest` redirects to
  `v0.2.0` and `/releases/latest/download/latest.json` resolves.
- Attached assets verified: `Harmonia-0.2.0-unsigned.ipa` (2,473,258 bytes,
  SHA-256 `772262a5da4ac12d2fbf2ec0822c1fcf81403467e7880343b978c541e0cd7e7d`;
  contains `Payload/Harmonia.app`, `Info.plist` reports 0.2.0 build 2),
  `Harmonia_0.2.0_x64-setup.exe` (5,017,947 bytes),
  `Harmonia_0.2.0_x64-setup.exe.sig` (436 bytes), `latest.json` (904 bytes),
  `Harmonia-windows-portable.zip` (7,435,224 bytes) and `Harmonia.exe`
  (20,578,304 bytes). Asset URLs return 200; the `latest.json` Windows entry
  has version 0.2.0, the `v0.2.0` installer URL and a signature equal to the
  uploaded `.sig`. A local signed `npm run tauri build` with
  `TAURI_SIGNING_PRIVATE_KEY` also produced a signed installer and `.sig`,
  confirming the signing setup before tagging.
- Visualizer relay: `harmonia-protocol` adds `visualizer_watch`,
  `visualizer_watch_state`, `visualizer_frame` (64 bands, 128 waveform values,
  rms/peak/beat/energy/sample_rate; no audio). Backend tracks watchers per
  account/connection, relays only to watchers of the same account excluding
  the sender, validates ranges, drops above 45 frames/s with a separate
  limiter, never persists frames, and cleans watchers on disconnect, token
  expiry or revocation. Desktop starts WASAPI loopback when either the local
  canvas or an iPhone watcher needs frames and forwards compact frames over
  the sync WebSocket; the desktop captures for a watcher only while it is the
  playback owner (new owners are notified on handoff) and the iPhone accepts
  frames only from the current playback owner. The iPhone only requests frames
  while Now Playing is visible, the app is active and the PC owns a playing
  track. The iPhone visualizer is a faithful Swift port of
  `apps/desktop/src/visualizer.ts` (five modes, palettes, smoothing, beat
  pulse, mirror, reduced motion) and shows `Live from <PC>`,
  `Live FFT · local file`, waiting or ambient badges.
- Disconnect flow: desktop Devices modal and iPhone Devices screen show
  Disconnect buttons for other devices and Sign out for the current device,
  each with confirmation. Backend revocation closes live sockets and cleans
  watchers; desktop/iOS detect a missing self in `devices_changed`, clear the
  local session and show a plain reason instead of ghosting.
- Auto-updates: desktop uses `tauri-plugin-updater` 2 with minisign signing
  (`TAURI_SIGNING_PRIVATE_KEY` Actions secret, public key in
  `tauri.conf.json`, endpoint
  `https://github.com/evictedclient/harmonia-music/releases/latest/download/latest.json`);
  checks after 8 s and every 6 h, auto-installs and relaunches, plus manual
  Check for updates / Install and restart in Settings → Account. The Windows
  release workflow signs the NSIS build, collects `.sig`, generates
  `latest.json` via `scripts/make-updater-manifest.mjs`, verifies tag/version
  match and publishes normal (non-prerelease) releases. iOS adds
  `Core/UpdateChecker.swift` and a Settings → Updates section with release
  notes, release page and IPA links; sideloaded iOS apps cannot self-replace.
- 0.2.0 version bump across Cargo workspace/lockfile, desktop package/lockfile,
  `tauri.conf.json`, app defaults/fixtures and iOS `project.yml` (build 2).
  Hardcoded user agents derive from the app version. iOS workflow verifies the
  tag against `MARKETING_VERSION`; both release workflows refuse mismatch.
- Docs updated: `API.md`, `ARCHITECTURE.md`, `DESIGN.md`, `USAGE.md`,
  `SETUP.md`, `DEPLOYMENT.md`, `SIDELOADING.md`, `DESKTOP_BRIDGE.md`, README.
- Checks: `cargo test --locked --workspace --exclude harmonia-desktop` passed
  (107 tests: protocol 14, core 14, Spotify 18 + 5 mock API, audio 18, FFI 7,
  backend 16 unit + 15 integration); `cargo check --locked -p harmonia-desktop`
  and desktop `npm run build` passed; workflow YAML and manifest script
  validated; local signed Tauri build produced the installer and `.sig`.
  GitHub runs on `c9a274a`: CI `50154442822`, iOS `50154449615` and Windows
  `50154449236` passed. The iOS run compiled the Swift app and packed the IPA;
  the Windows run built, signed and attached the installer, `.sig`, portable
  zip, `Harmonia.exe` and `latest.json`. The backend tag run `50154449661`
  first hit the 45-minute job timeout while the concurrent `main` run
  `50154442781` failed with a Docker cache unpack race. Rerun attempt 2 of the
  tag run succeeded and published multi-arch `0.2.0` and `0.2` images (digest
  `sha256:f437756d…314e86`, `linux/amd64` + `linux/arm64`). Follow-up commit
  `3bb815c` replaced the image workflow with native `linux/amd64` and
  `linux/arm64` jobs and a concurrency group; main run `50173348316` passed
  in about 3 minutes and updated `latest`/`main` to digest
  `sha256:596f3d6d…082fa5` (same backend source). The release page covers
  both the Windows and iPhone builds.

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

- Backend `0.2.4` is live on the owner's Oracle Cloud ARM VM (Ubuntu 24.04,
  `132.145.26.29`) behind the existing host Caddy. Only the backend container
  runs, published on `127.0.0.1:8788` through the shared-host override
  `deploy/docker-compose.host-caddy.yml`, so the host Caddy sites on 80/443
  stay untouched. The runbook is the "Shared host with existing Caddy" section
  of `docs/DEPLOYMENT.md`.
- Deployed 2026-12-18 from server clone `~/harmonia` on `main` at `9304a93`:
  backed up `.env` to
  `~/harmonia-backups/harmonia-env-20261218-pre-0.2.4.bak` (mode 600), set
  `HARMONIA_IMAGE_TAG=0.2.4`, pulled
  `ghcr.io/evictedclient/harmonia-music-backend:0.2.4`, recreated only the
  backend container and confirmed it healthy. Earlier live upgrades: 0.2.0 on
  2026-12-17 from `c9a274a` (backup
  `~/harmonia-backups/harmonia-env-20261217-pre-0.2.0.bak`), then 0.2.1,
  0.2.2 (`c666b63`) and 0.2.3 (`eb78fef`) on 2026-12-18 (backups
  `~/harmonia-backups/harmonia-env-20261218-pre-0.2.2.bak` and
  `harmonia-env-20261218-pre-0.2.3.bak`).
- Public URL uses an sslip.io hostname that resolves to the VM; the host Caddy
  site block has a Let's Encrypt certificate. Verified from the internet after
  the 0.2.4 deploy: `/healthz` 200 (`{"status":"ok","version":"0.2.4"}`)
  with security headers, `/v1/meta` reports `version: 0.2.4`,
  `protocol_version: 1` and `spotify_configured: true`, `/device` returns the
  400 sign-in page, HTTP redirects 308 to HTTPS, existing host sites
  `hexiumtrades.pp.ua` (200) and `octanetrades.pp.ua` (302) stayed up, Caddy is
  active, and the backend listens only on `127.0.0.1:8788`.
- Server `.env` is mode 600 with a generated 32-byte `HARMONIA_MASTER_KEY` and
  Spotify client credentials added with `~/set-harmonia-spotify.sh` (redirect
  URI `https://harmonia.132.145.26.29.sslip.io/v1/auth/spotify/callback`).
  The owner confirmed live Spotify sign-in and device pairing work on 0.1.0.
  Data-volume and `.env` backups are in `~/harmonia-backups` (mode 700).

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
- [x] 0.2.0: PC→iPhone visualizer relay and matching Swift visualizer,
      Disconnect/Sign out flows with ghost-session cleanup, signed desktop
      auto-updater with `latest.json`, iOS release checker, normal `v0.2.0`
      GitHub release and live backend 0.2.0 deploy on Oracle Cloud.
- [x] 0.2.1: desktop sync WebSocket TLS (`rustls-tls-webpki-roots`) and stale
      pairing-panel fix after a phone is disconnected.
- [x] 0.2.2: updater stops Soloist before installing an update; 0.2.3 verified
      the fix live with a clean v0.2.2 -> v0.2.3 auto-update.
- [x] 0.2.4: self-only device sign-out, sign-out pauses shared playback,
      stored snapshot revision fix, optimistic desktop/phone pause/resume with
      rollback, foreground phone reconnect, visualizer capture reconciliation
      and Windows SMTC media session; live v0.2.3 -> v0.2.4 auto-update,
      backend 0.2.4 deploy and SMTC controls verified.
- [x] 0.2.5: Soloist-only WASAPI process-loopback visualiser, "Live from the
      song" badge with 1.2 s tail, "Visuals paused" reason when Soloist is
      stopped, version bump with iOS build 7, and live v0.2.4 -> v0.2.5
      auto-update verified.
- [x] 0.2.6: loudness-normalised bars at any Soloist volume, 3× visualiser
      sensitivity on desktop and iPhone, tray background mode with
      hide-on-close and single-instance restore, iOS build 8, and live
      v0.2.5 -> v0.2.6 auto-update verified.
- [x] 0.2.7: custom rounded Windows title bar, stable Stage cover, LRCLIB
      lyrics on desktop and iPhone Now Playing, Windows SMTC cover art, iPhone
      Now Playing artwork/commands for every route, iOS build 9, release
      assets verified.
- [x] 0.3.0: device Sync/Unsync button on desktop and iPhone, playback-device
      choice while synced, independent playback while unsynced, server song
      library with upload/stream/delete, baked server visualizer frames on
      iPhone, iOS build 10, release assets verified, backend 0.3.0 live.

## Verified

- `cargo test --locked --workspace --exclude harmonia-desktop`: 107 tests pass
  (protocol 14, core 14, Spotify 18 + 5 mock API, audio 18, FFI 7, backend 16
  unit + 15 integration).
- `cargo check --locked -p harmonia-desktop`, desktop `npm run build` and the
  production fixture-leak check pass; GitHub CI `50154442822` passes.
- Local signed `npm run tauri build` produced `Harmonia_0.2.0_x64-setup.exe`
  and its `.sig`; the public release assets, `.sig`/`latest.json` signature
  match, non-prerelease status and `/releases/latest` redirect were verified.
- iOS tag run `50154449615` compiled the Rust static library and Swift app on
  the macOS runner and attached `Harmonia-0.2.0-unsigned.ipa` (verified 0.2.0
  build 2 from `Info.plist`). Windows tag run `50154449236` built the signed
  NSIS installer, portable zip, `Harmonia.exe` and `latest.json`.
- Backend tag run `50154449661` (rerun attempt 2) built and pushed the
  multi-arch `0.2.0`/`0.2` image (`linux/amd64`, `linux/arm64`, digest
  `sha256:f437756d…314e86`). The first tag attempt hit the 45-minute job
  timeout and the concurrent `main` attempt failed with a Docker cache unpack
  race. Follow-up commit `3bb815c` replaced the workflow with native
  `linux/amd64`/`linux/arm64` jobs and a concurrency group; main run
  `50173348316` passed in about 3 minutes and `latest`/`main` now point to
  digest `sha256:596f3d6d…082fa5` (same backend source).
- Release page updated to cover both Windows installer/updater and iPhone IPA;
  CI workflow fixes for portable-zip/`latest.json` workflow artifacts were
  committed in `3bb815c` and passed CI run `50173348588`.
- Live Oracle Cloud deployment runs backend 0.2.4: `/healthz` 200
  (`version: "0.2.4"`) with security headers, `/v1/meta` reports 0.2.4 with
  `protocol_version: 1` and `spotify_configured: true`, `/device` responds,
  HTTP→HTTPS 308 works, container is healthy and existing host sites
  `hexiumtrades.pp.ua` (200) and `octanetrades.pp.ua` (302) stayed available;
  HTTPS certificate valid to 2027-03-17.
- v0.2.1 live pass on Windows: sync `Synced` over `wss`; QR pairing, claim,
  device list and Disconnect worked; the pairing panel returned to `Show
  pairing code` after disconnect; Soloist 2.0.0.36 launched from Settings and
  Spotify Connect device "Harmonia Desktop" played from Harmonia with stage
  `Live from system audio`; a simulated paired iPhone WebSocket client
  received 104 visualizer frames in 4 s (64 bands, 128 waveform values,
  48 kHz), `command_ack ok=true` for remote pause, play and volume 45 → 40,
  and saw playback state change. No physical iPhone was available.
- v0.2.2 -> v0.2.3 desktop auto-update on Windows: the installed 0.2.2 app's
  start-up check installed v0.2.3, relaunched as 0.2.3, and started a single
  new Soloist process tree under the new app (local socket 15359) with no
  orphaned Soloist; UI showed `Synced`, `Connected`, `Harmonia 0.2.3`,
  protocol v1, Soloist `Running`, and `Live from system audio`.
- v0.2.3 -> v0.2.4 desktop auto-update on Windows: launch of the installed
  0.2.3 app updated it to FileVersion 0.2.4 (new pid 31720) and started one
  Soloist tree under the new app (pid 22344 parent 31720, child 15956, ws port
  26444). Devices modal showed only self sign-out; SMTC session
  `app.harmonia.desktop` exposed title/artist/album/status/timeline and its
  play, pause and next controls drove Soloist and updated the SMTC metadata.
- v0.2.4 backend live checks: phone token DELETE of desktop device returned
  403 and desktop stayed online; new WS sync_state showed stored snapshot
  revision equal to `playback_revision` (880); simulated paired phone remote
  play/pause/next produced snapshots in 24–34 ms and 38 visualizer frames in
  ~1.5 s; phone logout paused desktop Soloist (903 ms), set SMTC Paused and
  kept the desktop signed in. Test counts: `cargo test -p harmonia-backend`
  passed 16 integration tests (incl. new `devices_stay_independent_and_sign_out_pauses_playback`),
  `cargo check -p harmonia-backend -p harmonia-desktop` and desktop
  `npm run build` passed.
- v0.2.4 -> v0.2.5 desktop auto-update on Windows: launching the installed
  0.2.4 app updated it to FileVersion 0.2.5 (new pid 21676) and started one
  Soloist tree under the new app (root 30332 parent 21676, child 30668, no
  orphan). Settings → Account showed `Connected` and `Harmonia 0.2.5
  protocol v1`. In working-tree debug and installed 0.2.5 UI tests, the stage
  badge showed `Live from the song` when playing, `Ambient` when paused, and
  `Visuals paused` with the tooltip `Visuals start when Soloist is running.`
  when Soloist was stopped (paused or mid-song); restarting Soloist restored
  capture on a new socket (55083) and `Live from the song` after Play.
- v0.2.7 release verified: six assets on tag `2fab993` all return 200, IPA
  `Info.plist` 0.2.7 build 9, `latest.json` version/signature match, runs
  Windows `50391222639`, iOS `50391222612`, backend tag `50391222526`, main
  CI `50391216513`, main backend `50391216426` all passed.
- v0.3.0 release verified: six assets on tag `8b4813c` all return 200, IPA
  `Info.plist` 0.3.0 build 10, `latest.json` version/signature match, runs
  Windows `50403154730`, iOS `50403154850`, backend tag `50403154788`, main
  CI `50402762334`, main backend `50402762432` all passed; backend 0.3.0 live
  healthy at `/healthz` and `/v1/meta` with the new endpoints returning 401
  without a token.
- Local Windows debug/release builds and a WASAPI loopback capture smoke test
  were run earlier; see `docs/SETUP.md`.

## Not verified locally (needs hardware/live testing)

- Live Spotify sign-in and pairing were confirmed by the owner; on Windows,
  Soloist playback, desktop sync, QR pairing/claim/disconnect, the visualizer
  relay (with a simulated iPhone client) and the desktop auto-update
  v0.2.2 -> v0.2.3 were exercised. Real Spotify catalogue/playback/queue/
  playlist mutations and visualizer mirroring on a physical iPhone have not
  been exercised end to end.
- Physical iPhone: install the unsigned IPA with SideStore/AltStore/Sideloadly,
  QR pairing, remote control, Connect handoff, local-file FFT playback, PC→
  iPhone visualizer mirroring, self sign-out and Settings → Updates. The 0.2.4
  iOS Swift changes (foreground reconnect, optimistic pause, self-only sign-out
  UI) compile on macOS CI and pack the IPA, but were not run on a device or
  simulator; the iPhone mirroring window reported the phone was locked.
- Desktop Sign out button while playing was not clicked live (it would clear
  the PC session); the phone sign-out pause was verified live on the PC, and
  the desktop `auth_logout`/`clear_auth` pause and media-session clear paths
  pass cargo check and backend tests.
- iOS Swift compiles on the macOS CI runner and the workflow packs/uploads the
  unsigned IPA, but no simulator or device UI run was done locally.
- Desktop UI was driven through the visualiser states (playing, paused,
  stopped, restarted and stop while playing) in the working-tree debug build
  and installed v0.2.5; the rest of the app was not clicked through end to
  end in this release.
- Local Docker/Caddy run on Windows (no local Docker daemon). The live
  Oracle VM uses the existing host Caddy instead of the repository's bundled
  Caddy.
- Sideloading with SideStore, AltStore or Sideloadly on an iPhone.
- v0.2.7 was not auto-update-tested live on Windows and was not run on a
  phone or simulator; the native title bar, live LRCLIB lyrics, the SMTC
  cover in the Windows media overlay and the iPhone Lock Screen
  art/commands/lyrics card still need live or device checks.
- v0.3.0 was not auto-update-tested live on Windows and was not run on a
  phone or simulator; the desktop sync toggle/device picker, phone-owned
  playback controlled from the PC, iPhone server-library upload/playback,
  baked visualizer playback and sync toggle/device choice still need live or
  device checks. Upload decoding in the automated test uses WAV; MP3, M4A and
  FLAC uploads were not exercised by a sample file.
- v0.4.3 was not run on a phone or simulator: iPhone Spotify deep-link opens
  (`spotify:track/album/playlist:`), Soloist stop/restart when switching Play
  from This iPhone ↔ PC, unsynced step-aside/reclaim, and PC → iPhone handoff
  while the Harmonia app is active still need live checks.
- Playlist/library mutations against a live Spotify account.

## Known limits

- iOS cannot stream full Spotify tracks inside a third-party app. Harmonia on
  the iPhone opens the official Spotify app with `spotify:` links and stops
  Soloist on the PC so Spotify plays on the phone; it does not use Spotify
  Connect and cannot read or control the Spotify app's playback. Mobile
  Spotify can still auto-connect to a separately running Soloist on the PC.
  Live FFT visuals run for local files, server songs use baked frames, and
  PC-owned playback is mirrored live to the iPhone over the relay; Spotify in
  the iPhone's own app has no Harmonia visuals.
- Soloist and Spotify API keys are user-supplied and not bundled. Soloist builds
  expire after 90 days.
- Spotify Development Mode limits catalogue sections and allows up to five
  users.
- iOS compile warnings remain for deprecated `AVAsset` metadata APIs.
