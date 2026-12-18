// Production bridge: every call goes through the Tauri host commands and
// events documented in docs/DESKTOP_BRIDGE.md.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AlbumDetail,
  ArtistDetail,
  AudioStatus,
  AuthState,
  Bootstrap,
  Bridge,
  BridgeError,
  CommandOutcome,
  ConnectDevicesResponse,
  CreatePlaylistInput,
  DeviceAuthStart,
  HarmoniaEventName,
  HarmoniaSettings,
  HistoryPage,
  HomeFeed,
  LibrarySnapshot,
  LyricsRequest,
  LyricsResult,
  PairingSession,
  PlayerCommand,
  PlaylistDetail,
  PlaylistSummary,
  ReorderPlaylistItemsRequest,
  SavedItemsResponse,
  SearchInput,
  SearchResults,
  SnapshotIdResponse,
  SoloistConfigInput,
  SoloistStatus,
  SyncSettings,
  TokenPair,
  UpdateInfo,
} from "./types";
import { normalizeError } from "./utils";

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function call<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    const e = normalizeError(error);
    const wrapped = new Error(e.message) as BridgeError;
    wrapped.code = e.code;
    throw wrapped;
  }
}

export class TauriBridge implements Bridge {
  bootstrap(): Promise<Bootstrap> {
    return call("app_bootstrap");
  }
  saveBackendUrl(backendUrl: string): Promise<AuthState> {
    return call("save_backend_url", { backend_url: backendUrl });
  }
  startDeviceFlow(): Promise<DeviceAuthStart> {
    return call("auth_start_device_flow");
  }
  cancelAuth(): Promise<AuthState> {
    return call("auth_cancel");
  }
  logout(): Promise<AuthState> {
    return call("auth_logout");
  }
  createPairing(): Promise<PairingSession> {
    return call("pairing_create");
  }
  cancelPairing(sessionId: string): Promise<void> {
    return call("pairing_cancel", { session_id: sessionId });
  }
  soloistStatus(): Promise<SoloistStatus> {
    return call("soloist_get_status");
  }
  configureSoloist(input: SoloistConfigInput): Promise<SoloistStatus> {
    return call("soloist_configure", {
      binary_path: input.binary_path,
      api_key: input.api_key,
      device_name: input.device_name,
      auto_launch: input.auto_launch,
    });
  }
  pickSoloistBinary(): Promise<string | null> {
    return call("pick_soloist_binary");
  }
  startSoloist(): Promise<SoloistStatus> {
    return call("soloist_start");
  }
  stopSoloist(): Promise<SoloistStatus> {
    return call("soloist_stop");
  }
  openExternal(url: string): Promise<void> {
    return call("open_external", { url });
  }
  playerCommand(command: PlayerCommand, targetDeviceId?: string | null): Promise<CommandOutcome> {
    return call("player_command", {
      command,
      target_device_id: targetDeviceId ?? null,
    });
  }
  syncSetEnabled(enabled: boolean): Promise<SyncSettings> {
    return call("sync_set_enabled", { enabled });
  }
  syncSetDevice(deviceId: string): Promise<SyncSettings> {
    return call("sync_set_device", { device_id: deviceId });
  }
  catalogHome(): Promise<HomeFeed> {
    return call("catalog_home");
  }
  catalogSearch(input: SearchInput): Promise<SearchResults> {
    return call("catalog_search", {
      query: input.query,
      types: input.types,
      limit: input.limit,
      offset: input.offset,
    });
  }
  catalogLibrary(): Promise<LibrarySnapshot> {
    return call("catalog_library");
  }
  catalogPlaylist(playlistId: string, offset = 0): Promise<PlaylistDetail> {
    return call("catalog_playlist", { playlist_id: playlistId, offset });
  }
  catalogAlbum(albumId: string): Promise<AlbumDetail> {
    return call("catalog_album", { album_id: albumId });
  }
  catalogArtist(artistId: string): Promise<ArtistDetail> {
    return call("catalog_artist", { artist_id: artistId });
  }
  libraryContains(uris: string[]): Promise<SavedItemsResponse> {
    return call("library_contains", { uris });
  }
  librarySetSaved(uri: string, saved: boolean): Promise<void> {
    return call("library_set_saved", { uri, saved });
  }
  playlistCreate(input: CreatePlaylistInput): Promise<PlaylistSummary> {
    return call("playlist_create", {
      name: input.name,
      description: input.description ?? null,
      public: input.public ?? null,
    });
  }
  playlistAddItems(playlistId: string, uris: string[], position?: number | null): Promise<SnapshotIdResponse> {
    return call("playlist_add_items", {
      playlist_id: playlistId,
      uris,
      position: position ?? null,
    });
  }
  playlistRemoveItems(playlistId: string, uris: string[], snapshotId?: string | null): Promise<SnapshotIdResponse> {
    return call("playlist_remove_items", {
      playlist_id: playlistId,
      uris,
      snapshot_id: snapshotId ?? null,
    });
  }
  playlistReorderItems(playlistId: string, input: ReorderPlaylistItemsRequest): Promise<SnapshotIdResponse> {
    return call("playlist_reorder_items", {
      playlist_id: playlistId,
      range_start: input.range_start,
      insert_before: input.insert_before,
      range_length: input.range_length ?? null,
      snapshot_id: input.snapshot_id ?? null,
    });
  }
  connectDevices(): Promise<ConnectDevicesResponse> {
    return call("connect_devices");
  }
  handoff(deviceId: string, play?: boolean | null): Promise<void> {
    return call("handoff", { device_id: deviceId, play: play ?? null });
  }
  historyList(limit = 50, offset = 0): Promise<HistoryPage> {
    return call("history_list", { limit, offset });
  }
  historyClear(): Promise<void> {
    return call("history_clear");
  }
  settingsUpdate(settings: HarmoniaSettings): Promise<HarmoniaSettings> {
    return call("settings_update", { settings });
  }
  visualizerSetActive(active: boolean): Promise<AudioStatus> {
    return call("visualizer_set_active", { active });
  }
  unlinkDevice(deviceId: string): Promise<void> {
    return call("device_unlink", { device_id: deviceId });
  }
  lyricsGet(input: LyricsRequest): Promise<LyricsResult> {
    return call("lyrics_get", {
      track_name: input.track_name,
      artist_name: input.artist_name,
      album_name: input.album_name,
      duration_ms: input.duration_ms,
    });
  }
  updateCheck(): Promise<UpdateInfo> {
    return call("update_check");
  }
  updateInstall(): Promise<void> {
    return call("update_install");
  }
  async on<T>(event: HarmoniaEventName, handler: (payload: T) => void): Promise<() => void> {
    const unlisten = await listen<T>(event, (e) => handler(e.payload));
    return () => unlisten();
  }
}

// Re-exported for the sign-in screen's optional token preview typing.
export type { TokenPair };
