// Harmonia protocol & desktop bridge types. Keep in sync with
// crates/harmonia-protocol and docs/API.md + docs/DESKTOP_BRIDGE.md.

export type Platform = "windows" | "macos" | "linux" | "ios" | "android" | "web";
export type PlaybackStatus = "idle" | "playing" | "paused" | "buffering";
export type PlaybackSource = "soloist" | "connect" | "local" | "none";
export type RepeatMode = "off" | "context" | "track";
export type VisualizerMode = "spectrum" | "bloom" | "ribbon" | "drift" | "horizon";
export type VisualizerPalette = "lantern" | "tidal" | "orchid" | "coral" | "mono";

export interface AccountSummary {
  id: string;
  display_name: string;
  avatar_url: string | null;
  created_at: number;
}

export interface SpotifyProfile {
  id: string;
  display_name: string;
  image_url: string | null;
  product?: string | null;
}

export interface DeviceSummary {
  id: string;
  name: string;
  platform: Platform;
  online: boolean;
  is_current: boolean;
  created_at: number;
  last_seen_at: number;
}

export interface DeviceAuthStart {
  device_code: string;
  user_code: string;
  verification_url: string;
  expires_in: number;
  interval: number;
}

export interface TokenPair {
  access_token: string;
  refresh_token: string;
  access_expires_at: number;
  refresh_expires_at: number;
  device: DeviceSummary;
  account: AccountSummary;
  spotify: SpotifyProfile | null;
  server_time: number;
}

export interface ArtistRef {
  id: string;
  name: string;
}

export interface AlbumRef {
  id: string;
  name: string;
  cover_url: string | null;
}

export interface Track {
  id: string;
  uri: string;
  title: string;
  artists: ArtistRef[];
  album: AlbumRef;
  cover_url: string | null;
  duration_ms: number;
  explicit: boolean;
  preview_url?: string | null;
  is_playable?: boolean | null;
}

export interface PlaylistSummary {
  id: string;
  uri: string;
  name: string;
  description: string | null;
  owner_name: string;
  cover_url: string | null;
  track_count: number;
  public: boolean;
  collaborative: boolean;
  owned: boolean;
}

export interface AlbumSummary {
  id: string;
  uri: string;
  name: string;
  artists: ArtistRef[];
  cover_url: string | null;
  release_date: string;
  total_tracks: number;
}

export interface AlbumDetail {
  album: AlbumSummary;
  tracks: Track[];
}

export interface Artist {
  id: string;
  uri: string;
  name: string;
  image_url: string | null;
  genres: string[];
}

export interface ArtistDetail {
  artist: Artist;
  albums: AlbumSummary[];
}

export interface PlaylistDetail {
  playlist: PlaylistSummary;
  tracks: Track[];
  items_available: boolean;
  next_offset: number | null;
}

export interface HomeFeed {
  display_name: string;
  playlists: PlaylistSummary[];
  recently_played: Track[];
  top_tracks: Track[];
  top_artists: Artist[];
  saved_albums: AlbumSummary[];
  unavailable: string[];
}

export interface SearchResults {
  query: string;
  tracks: Track[];
  albums: AlbumSummary[];
  artists: Artist[];
  playlists: PlaylistSummary[];
  next_offset: number | null;
  unavailable: string[];
}

export interface LibrarySnapshot {
  playlists: PlaylistSummary[];
  liked_tracks: Track[];
  saved_albums: AlbumSummary[];
  followed_artists: Artist[];
  unavailable: string[];
}

export interface ConnectDevice {
  id: string;
  name: string;
  device_type: string | null;
  is_active: boolean;
  is_private_session: boolean;
  is_restricted: boolean;
  volume_percent: number | null;
}

export interface ConnectDevicesResponse {
  devices: ConnectDevice[];
}

export interface SnapshotIdResponse {
  snapshot_id: string | null;
}

export interface SavedItemsResponse {
  saved: boolean[];
}

export interface PairingSession {
  id: string;
  payload: string;
  qr_svg: string;
  expires_at: number;
  expires_in_secs: number;
}

export interface QueueEntry {
  uid: string;
  source: string;
  track: Track;
}

export interface QueueSnapshot {
  previous: QueueEntry[];
  upcoming: QueueEntry[];
}

export interface ContextRef {
  uri: string;
  kind: string;
  title: string;
  cover_url: string | null;
}

export interface PositionAnchor {
  position_ms: number;
  timestamp_ms: number;
  speed: number;
}

export interface PlaybackSnapshot {
  owner_device_id: string;
  owner_device_name: string;
  source: PlaybackSource;
  status: PlaybackStatus;
  track: Track | null;
  context: ContextRef | null;
  position: PositionAnchor;
  volume: number | null;
  shuffle: boolean;
  repeat: RepeatMode;
  queue: QueueSnapshot;
  updated_at: number;
  revision: number;
}

export type PlayerCommand =
  | { action: "play"; uri?: string | null }
  | { action: "pause" }
  | { action: "next" }
  | { action: "previous" }
  | { action: "seek"; position_ms: number }
  | { action: "set_volume"; volume: number }
  | { action: "set_shuffle"; enabled: boolean }
  | { action: "set_repeat"; mode: RepeatMode }
  | { action: "add_to_queue"; uri: string }
  | { action: "activate" }
  | { action: "deactivate" };

export interface HistoryEntry {
  id: string;
  track: Track;
  played_at: number;
  owner_device_id?: string | null;
  owner_device_name?: string | null;
}

export interface HistoryPage {
  entries: HistoryEntry[];
  total: number;
}

export interface VisualizerSettings {
  mode: VisualizerMode;
  palette: VisualizerPalette;
  sensitivity: number;
  smoothing: number;
  mirror: boolean;
}

export interface PlaybackSettings {
  default_connect_device_id: string | null;
  launch_soloist_on_start: boolean;
  seek_step_ms: number;
  volume_step: number;
}

export interface AppearanceSettings {
  reduce_motion: boolean;
  rail_collapsed: boolean;
}

export interface HarmoniaSettings {
  visualizer: VisualizerSettings;
  playback: PlaybackSettings;
  appearance: AppearanceSettings;
}

export interface SpectrumFrame {
  bands: number[];
  waveform: number[];
  rms: number;
  peak: number;
  beat: boolean;
  energy: number;
  sample_rate: number;
}

// ---------------------------------------------------------------------------
// Desktop-only bridge types (docs/DESKTOP_BRIDGE.md)
// ---------------------------------------------------------------------------

export type SoloistState =
  | "not_configured"
  | "stopped"
  | "starting"
  | "running"
  | "expired"
  | "error";

export interface SoloistStatus {
  state: SoloistState;
  device_name: string;
  binary_path: string | null;
  api_key_set: boolean;
  ws_port: number | null;
  version: string | null;
  expires_at: string | null;
  message: string | null;
}

export interface AudioStatus {
  active: boolean;
  capturing: boolean;
  backend: "wasapi_loopback" | "none";
  message: string | null;
}

export interface AuthState {
  signed_in: boolean;
  account: AccountSummary | null;
  spotify: SpotifyProfile | null;
  device: DeviceSummary | null;
  backend_url: string;
  connecting: boolean;
  flow: DeviceAuthStart | null;
  error: string | null;
}

export interface Bootstrap {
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
  sync_enabled: boolean;
  playback_device_id: string | null;
}

export interface CommandOutcome {
  command_id: string | null;
  routed_to: "local" | "remote" | "none";
}

export interface SyncSettings {
  sync_enabled: boolean;
  playback_device_id: string | null;
}

export interface ToastPayload {
  level: "info" | "success" | "warn" | "error";
  message: string;
}

export interface BridgeErrorShape {
  code: string;
  message: string;
}

export interface SoloistConfigInput {
  binary_path?: string | null;
  api_key?: string | null;
  device_name?: string | null;
  auto_launch?: boolean;
}

export interface SearchInput {
  query: string;
  types?: string[];
  limit?: number;
  offset?: number;
}

export interface CreatePlaylistInput {
  name: string;
  description?: string | null;
  public?: boolean | null;
}

export interface ReorderPlaylistItemsRequest {
  range_start: number;
  insert_before: number;
  range_length?: number | null;
  snapshot_id?: string | null;
}

export interface CommandAckPayload {
  command_id: string;
  ok: boolean;
  error: string | null;
}

export interface SyncStatusPayload {
  online: boolean;
  message: string | null;
}

export interface UpdateInfo {
  current_version: string;
  available: boolean;
  version: string | null;
  notes: string | null;
  date: string | null;
}

export interface LyricsLine {
  time_ms: number;
  text: string;
}

export interface LyricsRequest {
  track_name: string;
  artist_name: string;
  album_name: string;
  duration_ms: number;
}

export type LyricsStatus = "synced" | "plain" | "instrumental" | "not_found";

export interface LyricsResult {
  status: LyricsStatus;
  synced_lines: LyricsLine[];
  plain_lyrics: string | null;
  instrumental: boolean;
  source: string;
  matched_track: string | null;
  matched_artist: string | null;
}

export const HARMONIA_EVENTS = [
  "auth://changed",
  "pairing://claimed",
  "soloist://status",
  "playback://snapshot",
  "playback://command_ack",
  "devices://changed",
  "settings://changed",
  "sync://status",
  "sync://settings",
  "visualizer://frame",
  "audio://status",
  "window://shown",
  "toast://message",
  "history://changed",
] as const;

export type HarmoniaEventName = (typeof HARMONIA_EVENTS)[number];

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
  syncSetEnabled(enabled: boolean): Promise<SyncSettings>;
  syncSetDevice(deviceId: string): Promise<SyncSettings>;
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
  unlinkDevice(deviceId: string): Promise<void>;
  lyricsGet(input: LyricsRequest): Promise<LyricsResult>;
  updateCheck(): Promise<UpdateInfo>;
  updateInstall(): Promise<void>;
  on<T>(event: HarmoniaEventName, handler: (payload: T) => void): Promise<() => void>;
}

// ---------------------------------------------------------------------------
// UI-only types
// ---------------------------------------------------------------------------

export type LibraryTab = "playlists" | "liked" | "albums" | "artists";
export type SearchTab = "all" | "songs" | "albums" | "artists" | "playlists";

export type Page =
  | { name: "home" }
  | { name: "search"; query: string; tab: SearchTab }
  | { name: "library"; tab: LibraryTab }
  | { name: "liked" }
  | { name: "playlist"; id: string; tab?: "tracks" | "edit" }
  | { name: "album"; id: string }
  | { name: "artist"; id: string }
  | { name: "history" };

export interface ToastItem {
  id: string;
  level: "info" | "success" | "warn" | "error";
  message: string;
  actionLabel?: string;
  action?: () => void;
}

export interface ContextMenuState {
  x: number;
  y: number;
  title?: string;
  items: ContextMenuItem[];
}

export interface ContextMenuItem {
  label: string;
  icon?: string;
  danger?: boolean;
  disabled?: boolean;
  action: () => void;
}

export interface ConfirmState {
  title: string;
  message: string;
  confirmLabel: string;
  cancelLabel?: string;
  danger?: boolean;
  onConfirm: () => void | Promise<void>;
}

export interface BridgeError extends Error {
  code: string;
}
