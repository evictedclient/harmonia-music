# Desktop bridge contract (Tauri host ↔ UI)

The UI in `apps/desktop/` never calls Soloist, the backend, Windows
Credential Manager or WASAPI directly. It uses a small `Bridge` interface
(`src/bridge.ts`). In the packaged app this calls Tauri commands and listens
to Tauri events. In a plain browser during `npm run dev` only, a dev-only
fixture adapter (`src/dev/fixture-bridge.ts`) implements the same interface
for design review; it must not ship or be reachable in a Tauri window.

Tauri command arguments are camelCase on the JS side and snake_case Rust
parameters (`#[tauri::command(rename_all = "snake_case")]`) unless the
contract below says otherwise. To avoid confusion, all commands take a
**single object argument** where practical, with snake_case keys inside.
Example: `invoke("catalog_search", { query, types, limit, offset })`.

Errors: every command that can fail rejects with `{ code: string, message:
string }` (Rust `BridgeError { code, message }` serialized). The bridge wraps
unknown errors into `{ code: "internal_error", message }`.

## Types (`src/types.ts` mirrors `harmonia-protocol`)

Use the exact snake_case JSON shapes from `docs/API.md`:
`AccountSummary`, `SpotifyProfile`, `DeviceSummary`, `MeResponse`,
`Track`, `PlaylistSummary`, `AlbumSummary`, `AlbumDetail`, `Artist`,
`ArtistDetail`, `PlaylistDetail`, `HomeFeed`, `SearchResults`,
`LibrarySnapshot`, `ConnectDevice`, `PlaybackSnapshot`, `PlayerCommand`,
`HarmoniaSettings`, `PairingSession`, `HistoryPage`, `SnapshotIdResponse`.

Additional desktop-only types:

```ts
type SoloistState = "not_configured" | "stopped" | "starting" | "running" | "expired" | "error";

interface SoloistStatus {
  state: SoloistState;
  device_name: string;
  binary_path: string | null;
  api_key_set: boolean;
  ws_port: number | null;
  version: string | null;
  expires_at: string | null; // build timestamp text if Soloist reports it, else null
  message: string | null;    // human-readable last error or warning
}

interface AudioStatus {
  active: boolean;            // capture requested by UI
  capturing: boolean;         // frames are flowing
  backend: "wasapi_loopback" | "none"; // process loopback on Soloist's process tree
  message: string | null;     // capture failure reason if any
}

interface AuthState {
  signed_in: boolean;
  account: AccountSummary | null;
  spotify: SpotifyProfile | null;
  device: DeviceSummary | null; // current device
  backend_url: string;
  connecting: boolean;          // backend WS or device flow in progress
  flow: DeviceAuthStart | null; // pending browser sign-in
  error: string | null;
}

interface Bootstrap {
  version: string;
  protocol_version: number;
  backend_url: string;
  auth: AuthState;
  settings: HarmoniaSettings;
  soloist: SoloistStatus;
  audio: AudioStatus;
  playback: PlaybackSnapshot | null;
  playback_revision: number;
  online: boolean;
  local_device_id: string | null;
  local_device_name: string;
  has_saved_backend_url: boolean;
}

interface CommandOutcome {
  command_id: string | null; // set when routed to a remote device
  routed_to: "local" | "remote" | "none";
}

interface ToastPayload {
  level: "info" | "success" | "warn" | "error";
  message: string;
}

interface LyricsLine {
  time_ms: number;
  text: string;
}

interface LyricsRequest {
  track_name: string;
  artist_name: string;
  album_name: string;
  duration_ms: number;
}

type LyricsStatus = "synced" | "plain" | "instrumental" | "not_found";

interface LyricsResult {
  status: LyricsStatus;
  synced_lines: LyricsLine[];
  plain_lyrics: string | null;
  instrumental: boolean;
  source: string;              // "LRCLIB"
  matched_track: string | null;
  matched_artist: string | null;
}
```

## Commands

| Command | Args | Returns |
| --- | --- | --- |
| `app_bootstrap` | `{}` | `Bootstrap` |
| `save_backend_url` | `{ backend_url: string }` | `AuthState` (normalizes URL, stores locally, reconnects WS if signed in) |
| `auth_start_device_flow` | `{}` | `DeviceAuthStart` (also opens the verification URL in the system browser; state saved in AuthState.flow) |
| `auth_cancel` | `{}` | `AuthState` |
| `auth_logout` | `{}` | `AuthState` |
| `pairing_create` | `{}` | `PairingSession` |
| `pairing_cancel` | `{ session_id: string }` | `void` |
| `device_unlink` | `{ device_id: string }` | `void` (revokes another device in the account; used by the Devices sheet) |
| `soloist_get_status` | `{}` | `SoloistStatus` |
| `soloist_configure` | `{ binary_path?: string | null, api_key?: string | null, device_name?: string | null, auto_launch?: boolean }` | `SoloistStatus` (None keeps field; empty api_key string clears saved key; saves + attempts start when running conditions met) |
| `pick_soloist_binary` | `{}` | `string | null` |
| `soloist_start` | `{}` | `SoloistStatus` |
| `soloist_stop` | `{}` | `SoloistStatus` |
| `open_external` | `{ url: string }` | `void` (only http/https; opens system browser) |
| `player_command` | `{ command: PlayerCommand, target_device_id?: string | null }` | `CommandOutcome` |
| `catalog_home` | `{}` | `HomeFeed` |
| `catalog_search` | `{ query: string, types?: string[], limit?: number, offset?: number }` | `SearchResults` |
| `catalog_library` | `{}` | `LibrarySnapshot` |
| `catalog_playlist` | `{ playlist_id: string, offset?: number }` | `PlaylistDetail` |
| `catalog_album` | `{ album_id: string }` | `AlbumDetail` |
| `catalog_artist` | `{ artist_id: string }` | `ArtistDetail` |
| `library_contains` | `{ uris: string[] }` | `SavedItemsResponse` |
| `library_set_saved` | `{ uri: string, saved: boolean }` | `void` |
| `playlist_create` | `{ name: string, description?: string | null, public?: boolean | null }` | `PlaylistSummary` |
| `playlist_add_items` | `{ playlist_id: string, uris: string[], position?: number | null }` | `SnapshotIdResponse` |
| `playlist_remove_items` | `{ playlist_id: string, uris: string[], snapshot_id?: string | null }` | `SnapshotIdResponse` |
| `playlist_reorder_items` | `{ playlist_id: string, range_start: number, insert_before: number, range_length?: number | null, snapshot_id?: string | null }` | `SnapshotIdResponse` |
| `connect_devices` | `{}` | `ConnectDevicesResponse` |
| `handoff` | `{ device_id: string, play?: boolean | null }` | `void` |
| `history_list` | `{ limit?: number, offset?: number }` | `HistoryPage` |
| `history_clear` | `{}` | `void` |
| `settings_update` | `{ settings: HarmoniaSettings }` | `HarmoniaSettings` (sanitized, saved locally, sent to backend WS if connected) |
| `visualizer_set_active` | `{ active: boolean }` | `AudioStatus` (capture stays on while any remote watcher is active) |
| `lyrics_get` | `{ track_name: string, artist_name: string, album_name: string, duration_ms: number }` | `LyricsResult` (host fetches LRCLIB `/api/get`, then `/api/search` within 5 s of the track duration; rejects with `validation_error`, `lyrics_unavailable` or `lyrics_rate_limited`) |
| `update_check` | `{}` | `UpdateInfo` (`current_version`, `available`, `version`, `notes`, `date`) |
| `update_install` | `{}` | `void`; downloads, verifies and installs a newer signed release, then exits/relaunches (Windows) |

### `player_command` routing

1. If `target_device_id` is given, send a WS `remote_command` to that device
   (must not be this desktop); return `{command_id, routed_to:"remote"}`.
2. Else, if the current playback owner is another device and backend WS is
   connected, send `remote_command` with `target_device_id: None` (server
   routes to owner); return `routed_to:"remote"`.
3. Else send to local Soloist (mapping `PlayerCommand` to Soloist commands,
   including `set_repeat` → `set_repeat_track` + `set_repeat_context`) and
   return `{command_id:null, routed_to:"local"}`.
4. If neither path is available, reject with a specific error:
   `soloist_not_configured`, `soloist_not_running`, or `not_connected`.

When a remote command is acknowledged (`command_ack`), emit
`playback://command_ack` so the UI can reconcile/revert optimistic state.

### Window and background behaviour

- The main window is undecorated (`decorations: false`, `shadow: true`,
  `backgroundColor: "#06141B"`). `index.html` draws a 36 px `header.titlebar`
  (drag region, brand mark, minimise / maximise / close); `src/titlebar.ts`
  uses `getCurrentWindow()` and keeps the maximise/restore icon and label in
  sync via `isMaximized()` and `onResized`. The capability grants only
  `core:window:allow-start-dragging`, `allow-minimize`,
  `allow-toggle-maximize` and `allow-close` (plus the default window
  read/toggle permissions). On Windows the host calls
  `DwmSetWindowAttribute(..., DWMWA_WINDOW_CORNER_PREFERENCE,
  DWMWCP_ROUND)` so the window corners are rounded. The close button calls
  `win.close()`, which still reaches the `CloseRequested` → hide-to-tray
  handler below.
- Windows media session (`media_session.rs`, Windows only) mirrors each
  playback snapshot into SMTC: title, artist, album, status, timeline, and
  the track cover as the display updater thumbnail
  (`RandomAccessStreamReference::CreateFromUri` for an HTTPS cover URL of at
  most 2048 characters, falling back to the album cover when the track cover
  is missing or unusable). SMTC button and
  seek events route through the same local Soloist / remote owner path as
  `player_command`.
- Closing the `main` window is intercepted (`CloseRequested` → `hide()`); the
  process, Soloist child, sync WebSocket and tray icon keep running. Because
  `document.hidden` does not change for a hidden Tauri window, the host also
  calls `audio::set_local_active(false)` on hide; remote watchers keep capture
  on via their own request flag.
- Left-clicking the tray icon, choosing **Open Harmonia**, or launching
  Harmonia again shows, unminimizes and focuses the window, then emits
  `window://shown`. The UI treats that as a fresh visibility sync and asks for
  local capture again only if a stage canvas is visible.
- A Windows single-instance guard (`single_instance.rs`) uses a per-session
  named mutex plus a named auto-reset event: a second launch signals the event
  to show the running window and exits before Tauri, Soloist or the sync
  WebSocket start.
- The tray menu's **Play / Pause** calls the same `dispatch_player_command`
  helper as `player_command` with no target: a `remote_command` when another
  device owns playback, otherwise a local Soloist play/pause. On error it
  shows the window and emits a normal warning toast so the message is visible.
- **Quit Harmonia** calls `app.exit(0)`, which runs the existing
  `RunEvent::Exit` cleanup (`soloist::stop` and `audio::shutdown`).
- Hiding the window does not depend on the frontend: while hidden, a remote
  iOS visualiser watcher still triggers capture through `visualizer_watch`
  and frames relay over the sync WebSocket.

### Library & catalog behaviour

- These commands call the backend REST API with the stored device access
  token. On `401`, try one token refresh (single-flight), persist the new
  token pair, and retry once. On failure, clear auth if refresh fails and
  emit `auth://changed`.
- While offline or signed out, catalog commands reject with `offline` /
  `not_signed_in` and a plain message. The UI shows an offline state; no fake
  data.
- `catalog_search` defaults: `types=["track","album","artist","playlist"]`,
  `limit=5`, `offset=0`. Host caps limit at 10.
- `settings_update` persists immediately even when offline; when the WS
  reconnects, it publishes the local settings document (so offline edits win
  on reconnect).
- A remote iOS watcher (`visualizer_watch` over the sync WebSocket) also
  triggers loopback capture even when the desktop Stage is closed, but only
  while this PC is the playback owner; the audio loop forwards compact
  64-band/128-waveform frames back as `visualizer_frame` only while a watcher
  is active or the local canvas needs frames.
- If `devices_changed` no longer includes this desktop's own device id (it was
  disconnected from another device), the host clears its session, stops
  capture/WS and emits `auth://changed` with a plain notice. A backend WS HTTP
  401 triggers the normal refresh/clear path.
- `update_check` and the background loop use `tauri-plugin-updater`; failure
  is logged and retried silently in the background, while manual checks return
  `update_check_failed`/`update_failed` errors for toasts.

### Lyrics lookup

- `lyrics_get` runs in the Rust host because the WebView CSP allows only IPC
  connections. It sends URL-encoded `track_name`, `artist_name`, optional
  `album_name` and rounded `duration` to `https://lrclib.net/api/get` with
  User-Agent `Harmonia/<version> (https://github.com/evictedclient/harmonia-music)`
  and an 8 s timeout; on 404 (or an empty result) it calls `/api/search` and
  picks the closest result whose duration is within 5 s of the track,
  preferring entries with lyrics over instrumentals. A 429 returns
  `lyrics_rate_limited` with any `Retry-After` seconds in the message;
  network and 5xx errors return `lyrics_unavailable`; empty, overlong or
  control-character metadata returns `validation_error`. No tokens, account
  or device data are sent.
- Synced timestamps are parsed in Rust (multiple timestamps per line and
  enhanced word tags handled) into `synced_lines`. The UI caches results in
  memory per `${uri}|${duration_ms}` and never calls LRCLIB from JavaScript.

## Events (Rust → UI)

Listen with `listen<T>(event, handler)` from `@tauri-apps/api/event`.

| Event | Payload | When |
| --- | --- | --- |
| `auth://changed` | `AuthState` | sign-in start/poll progress, approval, logout, token refresh failure, backend WS connect changes |
| `pairing://claimed` | `DeviceSummary` | backend WS reports `device_paired` for the QR this desktop created |
| `soloist://status` | `SoloistStatus` | Soloist state, port, version, errors, expiry (also exit code 10) |
| `playback://snapshot` | `PlaybackSnapshot` | any Soloist event or remote/server snapshot that changes canonical state |
| `playback://command_ack` | `{ command_id: string, ok: boolean, error: string | null }` | remote command finished |
| `devices://changed` | `DeviceSummary[]` | WS `devices_changed` / `device_online` |
| `settings://changed` | `HarmoniaSettings` | remote settings arrived via `sync_state` or `settings_snapshot` |
| `sync://status` | `{ online: boolean, message: string | null }` | WS connect/disconnect/reconnect; UI may also rely on auth.changed/bootstrapping |
| `visualizer://frame` | `SpectrumFrame` | ~30 fps only while active capture exists |
| `audio://status` | `AudioStatus` | capture started/stopped/failed |
| `window://shown` | `{}` | main window restored from tray/single-instance; UI re-runs its visibility sync so local capture resumes only when a stage canvas is visible |
| `toast://message` | `ToastPayload` | background notices: "iPhone linked", Soloist expired, handoff complete, command failed, update installing/failed |
| `history://changed` | `{}` | a track start was appended locally; UI refreshes history if visible |

`SpectrumFrame`: `{ bands: number[64], waveform: number[128], rms: number,
peak: number, beat: boolean, energy: number, sample_rate: number }`.

## UI bridge surface (`src/bridge.ts`)

```ts
export interface Bridge {
  bootstrap(): Promise<Bootstrap>;
  saveBackendUrl(backendUrl: string): Promise<AuthState>;
  startDeviceFlow(): Promise<DeviceAuthStart>;
  cancelAuth(): Promise<AuthState>;
  logout(): Promise<AuthState>;
  createPairing(): Promise<PairingSession>;
  cancelPairing(sessionId: string): Promise<void>;
  soloistStatus(): Promise<SoloistStatus>;
  configureSoloist(input: SoloistConfigInput): Promise<SoloistStatus>;
  pickSoloistBinary(): Promise<string | null>;
  startSoloist(): Promise<SoloistStatus>;
  stopSoloist(): Promise<SoloistStatus>;
  openExternal(url: string): Promise<void>;
  playerCommand(command: PlayerCommand, targetDeviceId?: string | null): Promise<CommandOutcome>;
  catalogHome(): Promise<HomeFeed>;
  catalogSearch(input: SearchInput): Promise<SearchResults>;
  catalogLibrary(): Promise<LibrarySnapshot>;
  catalogPlaylist(playlistId: string, offset?: number): Promise<PlaylistDetail>;
  catalogAlbum(albumId: string): Promise<AlbumDetail>;
  catalogArtist(artistId: string): Promise<ArtistDetail>;
  libraryContains(uris: string[]): Promise<SavedItemsResponse>;
  librarySetSaved(uri: string, saved: boolean): Promise<void>;
  playlistCreate(input: CreatePlaylistInput): Promise<PlaylistSummary>;
  playlistAddItems(playlistId: string, uris: string[], position?: number | null): Promise<SnapshotIdResponse>;
  playlistRemoveItems(playlistId: string, uris: string[], snapshotId?: string | null): Promise<SnapshotIdResponse>;
  playlistReorderItems(playlistId: string, input: ReorderPlaylistItemsRequest): Promise<SnapshotIdResponse>;
  connectDevices(): Promise<ConnectDevicesResponse>;
  handoff(deviceId: string, play?: boolean | null): Promise<void>;
  historyList(limit?: number, offset?: number): Promise<HistoryPage>;
  historyClear(): Promise<void>;
  settingsUpdate(settings: HarmoniaSettings): Promise<HarmoniaSettings>;
  visualizerSetActive(active: boolean): Promise<AudioStatus>;
  lyricsGet(input: LyricsRequest): Promise<LyricsResult>;
  updateCheck(): Promise<UpdateInfo>;
  updateInstall(): Promise<void>;
  on<T>(event: HarmoniaEventName, handler: (payload: T) => void): Promise<() => void>;
}
```

Names of Tauri events are identical to `HarmoniaEventName`.

## Dev-only fixture bridge

`src/dev/fixture-bridge.ts` is used only when `import.meta.env.DEV` is true
and the page is not inside Tauri. It provides a complete, realistic listening
library (playlists, albums, artists, tracks, liked songs, devices, a queue)
with locally generated SVG covers, a simulated playback clock, working
search/filter, settings persistence in `localStorage`, a fake visualizer
stream generated from musical noise (clearly flagged ambient), and simulated
pairing/soloist/catalog responses. This lets `npm run dev` show every state
for design review, plus deterministic synced lyrics (14 lines over the track duration after a 320 ms delay) for `lyricsGet`. Production build must dead-code-eliminate it: guard with
`if (import.meta.env.DEV && !isTauri())`, never use it as fallback in a Tauri
window or in `npm run build`.
