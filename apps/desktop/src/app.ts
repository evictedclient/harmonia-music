// Harmonia desktop application controller.

import { createBridge } from "./bridge";
import { icon } from "./icons";
import { VisualizerEngine } from "./visualizer";
import type {
  AlbumDetail,
  AlbumSummary,
  Artist,
  ArtistDetail,
  AudioStatus,
  AuthState,
  Bootstrap,
  Bridge,
  BridgeErrorShape,
  CommandAckPayload,
  ConfirmState,
  ConnectDevice,
  ContextMenuItem,
  ContextMenuState,
  DeviceAuthStart,
  DeviceSummary,
  HarmoniaSettings,
  HistoryPage,
  HomeFeed,
  LibrarySnapshot,
  LibraryTab,
  LyricsResult,
  Page,
  PairingSession,
  PlaybackSnapshot,
  PlayerCommand,
  PlaylistDetail,
  RepeatMode,
  SearchResults,
  SearchTab,
  SoloistConfigInput,
  SoloistStatus,
  SpectrumFrame,
  SyncSettings,
  ToastItem,
  Track,
  UpdateInfo,
  VisualizerMode,
  VisualizerPalette,
} from "./types";
import { renderPage, renderSignin, renderAccountMenu, renderContextMenu, renderQueueDrawer, renderSettingsModal, renderDevicesModal, renderCreatePlaylistModal, renderAddToPlaylistModal, renderAddTracksModal, renderConfirmModal, renderToasts, stageOverlaySkeleton, updateStageOverlay, renderRail, renderTopbarRight, renderDock, updateStage, updateLyricsUi, updateLyricsHighlight } from "./ui";
import {
  clamp,
  cssEscape,
  debounce,
  errorMessage,
  estimatePosition,
  fmtCountdown,
  normalizeBackendUrl,
  normalizeError,
  uid,
} from "./utils";

export type SettingsTab = "playback" | "visualizer" | "appearance" | "soloist" | "account";

export interface LoadState {
  loading: boolean;
  error: string | null;
}

export type { ConfirmState } from "./types";

const LOAD_IDLE: LoadState = { loading: false, error: null };
const SOLOIST_DOCS = "https://developer.spotify.com/documentation/soloist";

function sanitizeSettings(input: HarmoniaSettings): HarmoniaSettings {
  const v = input.visualizer;
  const p = input.playback;
  const a = input.appearance;
  return {
    visualizer: {
      ...v,
      sensitivity: Number.isFinite(v.sensitivity) ? clamp(v.sensitivity, 0.5, 2) : 1,
      smoothing: Number.isFinite(v.smoothing) ? clamp(v.smoothing, 0, 0.95) : 0.72,
    },
    playback: {
      ...p,
      seek_step_ms: clamp(Math.round(p.seek_step_ms || 15000), 5000, 60000),
      volume_step: clamp(Math.round(p.volume_step || 5), 1, 20),
    },
    appearance: { ...a },
  };
}

function snapshotShape(s: PlaybackSnapshot | null): string {
  if (!s) return "none";
  return [
    s.track?.uri ?? "",
    s.status,
    s.volume ?? "",
    s.shuffle ? 1 : 0,
    s.repeat,
    s.owner_device_id,
    s.owner_device_name,
    s.context?.uri ?? "",
    s.context?.title ?? "",
    s.source,
    s.queue.upcoming.map((e) => e.uid).join(","),
    s.queue.previous.length,
  ].join("|");
}

export class App {
  bridge!: Bridge;
  version = "0.4.1";
  auth!: AuthState;
  settings!: HarmoniaSettings;
  soloist!: SoloistStatus;
  audio: AudioStatus = { active: false, capturing: false, backend: "none", message: null };
  playback: PlaybackSnapshot | null = null;
  online = false;
  localDeviceId: string | null = null;
  localDeviceName = "This PC";
  syncEnabled = true;
  playbackDeviceId: string | null = null;
  syncBusy = false;
  devices: DeviceSummary[] = [];
  connectDevices: ConnectDevice[] = [];
  connectLoading = false;
  connectError: string | null = null;

  home: HomeFeed | null = null;
  homeState: LoadState = { ...LOAD_IDLE };
  library: LibrarySnapshot | null = null;
  libraryState: LoadState = { ...LOAD_IDLE };
  libraryStale = false;
  playlistDetails: Record<string, PlaylistDetail> = {};
  playlistState: Record<string, LoadState> = {};
  playlistNextOffset: Record<string, number | null> = {};
  albumDetails: Record<string, AlbumDetail> = {};
  albumState: Record<string, LoadState> = {};
  artistDetails: Record<string, ArtistDetail> = {};
  artistState: Record<string, LoadState> = {};
  searchResults: SearchResults | null = null;
  searchLoading = false;
  searchError: string | null = null;
  historyPage: HistoryPage | null = null;
  historyState: LoadState = { ...LOAD_IDLE };
  savedMap = new Map<string, boolean>();

  pages: Page[] = [{ name: "home" }];
  pageIndex = 0;

  // UI state
  stageVisible = typeof window !== "undefined" && window.innerWidth >= 1160;
  stageExpanded = false;
  lyricsOpen = false;
  lyricsResult: LyricsResult | null = null;
  lyricsLoading = false;
  lyricsError: string | null = null;
  queueOpen = false;
  settingsOpen = false;
  settingsTab: SettingsTab = "playback";
  devicesOpen = false;
  accountMenuOpen = false;
  createPlaylistOpen = false;
  createPlaylistForTrack: string | null = null;
  createPlaylistError: string | null = null;
  createPlaylistBusy = false;
  addToPlaylistTrack: Track | null = null;
  addToPlaylistBusy: string | null = null;
  addTracksPlaylistId: string | null = null;
  addTrackFilter = "";
  addTrackBusyUri: string | null = null;
  confirmState: ConfirmState | null = null;
  contextMenu: ContextMenuState | null = null;
  railMobileOpen = false;
  pairing: PairingSession | null = null;
  pairingClaimed: { id: string; name: string } | null = null;
  pairingBusy = false;
  pairingError: string | null = null;
  unlinkBusyId: string | null = null;
  updateInfo: UpdateInfo | null = null;
  updateChecking = false;
  updateInstalling = false;
  handoffBusyId: string | null = null;
  soloistSaving = false;
  signingIn = false;
  signinError: string | null = null;
  signinUrlDraft = "";
  signinCodeCopied = false;
  toasts: ToastItem[] = [];

  engine = new VisualizerEngine();
  visualizerActive = false;
  private attachedCanvases = new Set<HTMLCanvasElement>();
  private clockOffset = 0;
  private lastVolume = 72;
  private seeking = false;
  private searchInputValue = "";
  private searchTimer: number | undefined;
  private searchSeq = 0;
  private settingsPersistTimer: number | undefined;
  private toastTimers = new Map<string, number>();
  private toastActions = new Map<string, () => void>();
  private unsubs: (() => void)[] = [];
  private systemReduceMotion = false;
  private lastShape = "none";
  private initialized = false;
  private lyricsKey = "";
  private lyricsRequestId = 0;
  private lyricsCache = new Map<string, LyricsResult>();

  // ------------------------------------------------------------------ init

  async init(): Promise<void> {
    if (this.initialized) return;
    this.initialized = true;
    if (typeof window.matchMedia === "function") {
      const mq = window.matchMedia("(prefers-reduced-motion: reduce)");
      this.systemReduceMotion = mq.matches;
      mq.addEventListener?.("change", (e) => {
        this.systemReduceMotion = e.matches;
        this.applyVisualizerConfig();
      });
    }
    this.bridge = await createBridge();
    this.engine.onSourceChange = () => this.updateSourceBadges();
    this.bindGlobalEvents();
    await this.subscribeEvents();
    try {
      const boot = await this.bridge.bootstrap();
      this.applyBootstrap(boot);
    } catch (error) {
      const msg = errorMessage(error);
      this.auth = {
        signed_in: false,
        account: null,
        spotify: null,
        device: null,
        backend_url: "",
        connecting: false,
        flow: null,
        error: msg,
      };
      this.settings = sanitizeSettings(this.settings ?? this.defaultSettings());
      this.soloist = this.soloist ?? { state: "not_configured", device_name: "This PC", binary_path: null, api_key_set: false, ws_port: null, version: null, expires_at: null, message: null };
    }
    this.applyVisualizerConfig();
    this.renderAll();
    window.setInterval(() => this.onTick(), 250);
    const input = document.getElementById("global-search") as HTMLInputElement | null;
    if (input) input.value = this.searchInputValue;
  }

  defaultSettings(): HarmoniaSettings {
    return {
      visualizer: { mode: "spectrum", palette: "lantern", sensitivity: 1, smoothing: 0.72, mirror: false },
      playback: { default_connect_device_id: null, launch_soloist_on_start: true, seek_step_ms: 15000, volume_step: 5 },
      appearance: { reduce_motion: false, rail_collapsed: false },
    };
  }

  private applyBootstrap(boot: Bootstrap): void {
    this.version = boot.version;
    this.auth = boot.auth;
    this.settings = sanitizeSettings(boot.settings);
    this.soloist = boot.soloist;
    this.audio = boot.audio;
    this.online = boot.online;
    this.localDeviceId = boot.local_device_id;
    this.localDeviceName = boot.local_device_name || "This PC";
    this.syncEnabled = boot.sync_enabled ?? true;
    this.playbackDeviceId = boot.playback_device_id ?? null;
    this.devices = boot.auth.device ? [boot.auth.device] : [];
    this.applySnapshot(boot.playback, true);
    this.applyVisualizerConfig();
    const input = document.getElementById("global-search") as HTMLInputElement | null;
    if (input) input.value = this.searchInputValue;
  }

  private applyVisualizerConfig(): void {
    if (!this.settings) return;
    this.engine.setConfig(this.settings.visualizer);
    this.engine.setSystemReduceMotion(this.systemReduceMotion || this.settings.appearance.reduce_motion);
  }

  private async subscribeEvents(): Promise<void> {
    const on = async <T>(event: Parameters<Bridge["on"]>[0], handler: (payload: T) => void) => {
      try {
        const off = await this.bridge.on<T>(event, handler);
        this.unsubs.push(off);
      } catch (error) {
        console.warn(`Could not subscribe to ${event}`, error);
      }
    };
    await on<AuthState>("auth://changed", (auth) => this.handleAuthChanged(auth));
    await on<DeviceSummary>("pairing://claimed", (device) => {
      this.pairing = null;
      this.pairingClaimed = { id: device.id, name: device.name };
      this.pairingError = null;
      if (this.devicesOpen) this.renderModalHost();
    });
    await on<SoloistStatus>("soloist://status", (status) => {
      this.soloist = status;
      if (this.settingsOpen && this.settingsTab === "soloist") this.renderModalHost();
    });
    await on<PlaybackSnapshot>("playback://snapshot", (snapshot) => this.applySnapshot(snapshot, false));
    await on<CommandAckPayload>("playback://command_ack", (ack) => {
      if (!ack.ok) {
        const text =
          ack.error === "target_offline"
            ? "That device is offline."
            : ack.error === "command_timeout"
              ? "That device did not respond."
              : ack.error === "not_playing"
                ? "That device has nothing playing. Start a song on it first."
                : ack.error === "sync_disabled"
                  ? "Devices are unsynced. Sync them to control music on another device."
                  : ack.error ?? "The device did not accept that command.";
        this.toast("error", text);
      }
    });
    await on<DeviceSummary[]>("devices://changed", (devices) => {
      this.devices = devices;
      this.syncPairingClaimed(devices);
      if (this.devicesOpen && !this.confirmState) this.renderModalHost();
    });
    await on<HarmoniaSettings>("settings://changed", (settings) => {
      this.settings = sanitizeSettings(settings);
      this.applyVisualizerConfig();
      this.updateWorkspaceClasses();
      if (this.workspaceMounted()) {
        this.renderRail();
        this.refreshVisualizerUi();
        if (this.settingsOpen) this.renderModalHost();
      }
    });
    await on<{ online: boolean; message: string | null }>("sync://status", (status) => {
      this.online = status.online;
      this.updateChrome();
    });
    await on<SyncSettings>("sync://settings", (settings) => {
      this.applySyncSettings(settings);
    });
    await on<SpectrumFrame>("visualizer://frame", (frame) => {
      this.engine.setFrame(frame);
    });
    await on<AudioStatus>("audio://status", (audio) => {
      this.audio = audio;
      if (this.workspaceMounted()) {
        updateStage(this);
        if (this.stageExpanded) updateStageOverlay(this);
        this.updateSourceBadges();
      }
    });
    await on<Record<string, never>>("window://shown", () => {
      // Rust stopped local capture while the window was hidden; document.hidden
      // does not change for a hidden Tauri window, so force a fresh sync.
      this.visualizerActive = false;
      this.syncVisualizers();
    });
    await on<{ level: "info" | "success" | "warn" | "error"; message: string }>("toast://message", (t) => {
      this.toast(t.level, t.message);
    });
    await on<Record<string, never>>("history://changed", () => {
      if (this.page.name === "history") this.loadHistory(true);
    });
  }

  private handleAuthChanged(auth: AuthState): void {
    const was = this.auth?.signed_in ?? false;
    this.auth = auth;
    if (auth.signed_in) {
      if (!was) {
        this.signingIn = false;
        this.signinError = null;
        void this.afterSignedIn();
      } else if (this.workspaceMounted()) {
        this.renderRail();
      }
    } else {
      if (was || this.workspaceMounted()) {
        this.teardownWorkspace();
        this.resetCaches();
      }
      this.renderSigninOnly();
    }
  }

  private async afterSignedIn(): Promise<void> {
    try {
      const boot = await this.bridge.bootstrap();
      this.applyBootstrap(boot);
    } catch {
      // Keep the auth state from the event if bootstrap cannot refresh yet.
    }
    this.resetData();
    this.pages = [{ name: "home" }];
    this.pageIndex = 0;
    this.signinUrlDraft = "";
    this.signingIn = false;
    this.renderAll();
    this.loadHome();
    this.loadLibrary();
  }

  private resetData(): void {
    this.home = null;
    this.homeState = { ...LOAD_IDLE };
    this.library = null;
    this.libraryState = { ...LOAD_IDLE };
    this.libraryStale = false;
    this.playlistDetails = {};
    this.playlistState = {};
    this.albumDetails = {};
    this.albumState = {};
    this.artistDetails = {};
    this.artistState = {};
    this.searchResults = null;
    this.searchLoading = false;
    this.searchError = null;
    this.historyPage = null;
    this.historyState = { ...LOAD_IDLE };
    this.savedMap.clear();
    this.searchInputValue = "";
    this.lastShape = "none";
    this.lyricsRequestId += 1;
    this.lyricsOpen = false;
    this.lyricsKey = "";
    this.lyricsResult = null;
    this.lyricsLoading = false;
    this.lyricsError = null;
    this.lyricsCache.clear();
  }

  private resetCaches(): void {
    this.resetData();
    this.syncEnabled = true;
    this.playbackDeviceId = null;
    this.syncBusy = false;
    this.devices = [];
    this.connectDevices = [];
    this.pairing = null;
    this.pairingClaimed = null;
    this.settingsOpen = false;
    this.devicesOpen = false;
    this.queueOpen = false;
    this.stageExpanded = false;
    this.accountMenuOpen = false;
    this.contextMenu = null;
    this.pages = [{ name: "home" }];
    this.pageIndex = 0;
  }

  private teardownWorkspace(): void {
    for (const c of [...this.attachedCanvases]) this.engine.detach(c);
    this.attachedCanvases.clear();
    if (this.visualizerActive) {
      this.visualizerActive = false;
      void this.bridge.visualizerSetActive(false).catch(() => undefined);
    }
    this.engine.onSourceChange = () => this.updateSourceBadges();
  }

  // ------------------------------------------------------------- navigation

  get page(): Page {
    return this.pages[this.pageIndex] ?? { name: "home" };
  }

  workspaceMounted(): boolean {
    return Boolean(document.getElementById("workspace"));
  }

  navigate(page: Page, opts: { replace?: boolean; noPush?: boolean } = {}): void {
    const current = this.page;
    if (opts.replace || opts.noPush) {
      this.pages[this.pageIndex] = page;
    } else {
      this.pages = this.pages.slice(0, this.pageIndex + 1);
      this.pages.push(page);
      this.pageIndex = this.pages.length - 1;
    }
    this.accountMenuOpen = false;
    this.contextMenu = null;
    this.railMobileOpen = false;
    if (this.stageExpanded) {
      this.stageExpanded = false;
      this.renderStageOverlayHost();
    }
    if (current.name === "search" && page.name !== "search") {
      this.searchInputValue = "";
      const input = document.getElementById("global-search") as HTMLInputElement | null;
      if (input) input.value = "";
    }
    if (page.name === "search") {
      this.searchInputValue = page.query;
      const input = document.getElementById("global-search") as HTMLInputElement | null;
      if (input) input.value = page.query;
    }
    this.updateWorkspaceClasses();
    this.renderRail();
    this.renderTopbar();
    this.renderContent(true);
    updateStage(this);
    this.renderOverlays();
    const content = document.getElementById("content");
    if (content) content.scrollTop = 0;
  }

  goBack(): void {
    if (this.pageIndex <= 0) return;
    this.pageIndex -= 1;
    this.syncPageAfterHistory();
  }

  goForward(): void {
    if (this.pageIndex >= this.pages.length - 1) return;
    this.pageIndex += 1;
    this.syncPageAfterHistory();
  }

  private syncPageAfterHistory(): void {
    const page = this.page;
    this.accountMenuOpen = false;
    this.contextMenu = null;
    this.stageExpanded = false;
    this.searchInputValue = page.name === "search" ? page.query : "";
    const input = document.getElementById("global-search") as HTMLInputElement | null;
    if (input) input.value = this.searchInputValue;
    this.renderStageOverlayHost();
    this.updateWorkspaceClasses();
    this.renderRail();
    this.renderTopbar();
    this.renderContent(true);
    updateStage(this);
    this.renderOverlays();
  }

  private syncPageData(): void {
    const page = this.page;
    switch (page.name) {
      case "home":
        this.loadHome();
        break;
      case "search":
        if (page.query.trim()) {
          this.scheduleSearch(page.query, false);
        } else {
          if (!this.library && !this.libraryState.loading) this.loadLibrary();
          if (!this.home && !this.homeState.loading) this.loadHome();
        }
        break;
      case "library":
        if (!this.library || this.libraryStale) this.loadLibrary(true);
        break;
      case "liked":
        if (!this.library || this.libraryStale) this.loadLibrary(true);
        break;
      case "playlist":
        this.loadPlaylist(page.id);
        break;
      case "album":
        this.loadAlbum(page.id);
        break;
      case "artist":
        this.loadArtist(page.id);
        break;
      case "history":
        this.loadHistory();
        break;
    }
  }

  private reloadCurrentPage(): void {
    const page = this.page;
    this.homeState.error = null;
    this.libraryState.error = null;
    if (page.name === "home") {
      this.homeState = { ...LOAD_IDLE };
      this.renderContent();
      this.loadHome(true);
    } else if (page.name === "library" || page.name === "liked") {
      this.libraryState = { ...LOAD_IDLE };
      this.renderContent();
      this.loadLibrary(true);
    } else if (page.name === "playlist") {
      this.playlistState[page.id] = { ...LOAD_IDLE };
      this.renderContent();
      this.loadPlaylist(page.id, true);
    } else if (page.name === "album") {
      this.albumState[page.id] = { ...LOAD_IDLE };
      this.renderContent();
      this.loadAlbum(page.id, true);
    } else if (page.name === "artist") {
      this.artistState[page.id] = { ...LOAD_IDLE };
      this.renderContent();
      this.loadArtist(page.id, true);
    } else if (page.name === "history") {
      this.historyState = { ...LOAD_IDLE };
      this.renderContent();
      this.loadHistory(true);
    } else if (page.name === "search") {
      this.searchError = null;
      this.runSearch(page.query.trim(), false);
    }
  }

  // ------------------------------------------------------------- data loading

  private afterData(kind: "home" | "library" | "playlist" | "album" | "artist" | "history" | "search"): void {
    if (kind === "library" || kind === "home") {
      this.renderRail();
    }
    this.renderContent();
    if ((kind === "library" || kind === "home") && (this.addToPlaylistTrack || this.addTracksPlaylistId)) {
      this.renderModalHost();
    }
  }

  loadHome(force = false): void {
    if (this.homeState.loading) return;
    if (this.home && !force) return;
    this.homeState = { loading: true, error: null };
    if (this.page.name === "home") this.renderContent();
    this.bridge
      .catalogHome()
      .then((home) => {
        this.home = home;
        this.homeState = { loading: false, error: null };
        this.seedSavedFromHome(home);
        const uris = [...home.recently_played, ...home.top_tracks].map((t) => t.uri);
        void this.hydrateSaved(uris);
        this.afterData("home");
      })
      .catch((error) => {
        this.homeState = { loading: false, error: normalizeError(error).message };
        if (this.page.name === "home") this.afterData("home");
      });
  }

  loadLibrary(force = false): void {
    if (this.libraryState.loading) return;
    if (this.library && !force && !this.libraryStale) return;
    this.libraryState = { loading: true, error: null };
    if (this.page.name === "library" || this.page.name === "liked") this.renderContent();
    this.bridge
      .catalogLibrary()
      .then((lib) => {
        this.library = lib;
        this.libraryStale = false;
        this.libraryState = { loading: false, error: null };
        for (const t of lib.liked_tracks) this.savedMap.set(t.uri, true);
        for (const a of lib.saved_albums) this.savedMap.set(a.uri, true);
        for (const a of lib.followed_artists) this.savedMap.set(a.uri, true);
        this.afterData("library");
      })
      .catch((error) => {
        this.libraryState = { loading: false, error: normalizeError(error).message };
        if (this.page.name === "library" || this.page.name === "liked") this.afterData("library");
      });
  }

  loadPlaylist(id: string, force = false): void {
    const existing = this.playlistDetails[id];
    const st = this.playlistState[id];
    if (st?.loading) return;
    if (existing && !force) return;
    this.playlistState[id] = { loading: true, error: null };
    if (this.page.name === "playlist" && this.page.id === id) this.renderContent();
    this.bridge
      .catalogPlaylist(id, 0)
      .then((detail) => {
        this.playlistDetails[id] = detail;
        this.playlistNextOffset[id] = detail.next_offset;
        this.playlistState[id] = { loading: false, error: null };
        if (detail.items_available && detail.tracks.length) {
          for (const t of detail.tracks) this.savedMap.set(t.uri, true);
          void this.hydrateSaved(detail.tracks.map((t) => t.uri));
        }
        if (this.page.name === "playlist" && this.page.id === id) this.renderContent();
        if (this.addTracksPlaylistId === id) this.renderModalHost();
      })
      .catch((error) => {
        this.playlistState[id] = { loading: false, error: normalizeError(error).message };
        if (this.page.name === "playlist" && this.page.id === id) this.renderContent();
      });
  }

  loadMorePlaylist(id: string): void {
    const detail = this.playlistDetails[id];
    const offset = this.playlistNextOffset[id] ?? detail?.next_offset ?? null;
    const st = this.playlistState[id];
    if (!detail || offset == null || st?.loading) return;
    this.playlistState[id] = { loading: true, error: null };
    this.bridge
      .catalogPlaylist(id, offset)
      .then((more) => {
        const current = this.playlistDetails[id];
        if (!current) return;
        const known = new Set(current.tracks.map((t) => t.uri));
        const merged = [...current.tracks, ...more.tracks.filter((t) => !known.has(t.uri) || true)];
        this.playlistDetails[id] = { ...current, tracks: merged, next_offset: more.next_offset };
        this.playlistNextOffset[id] = more.next_offset;
        this.playlistState[id] = { loading: false, error: null };
        void this.hydrateSaved(more.tracks.map((t) => t.uri));
        if (this.page.name === "playlist" && this.page.id === id) this.renderContent();
      })
      .catch((error) => {
        this.playlistState[id] = { loading: false, error: normalizeError(error).message };
        this.toast("error", normalizeError(error).message);
        if (this.page.name === "playlist" && this.page.id === id) this.renderContent();
      });
  }

  loadAlbum(id: string, force = false): void {
    if (this.albumState[id]?.loading) return;
    if (this.albumDetails[id] && !force) return;
    this.albumState[id] = { loading: true, error: null };
    if (this.page.name === "album" && this.page.id === id) this.renderContent();
    this.bridge
      .catalogAlbum(id)
      .then((detail) => {
        this.albumDetails[id] = detail;
        this.albumState[id] = { loading: false, error: null };
        void this.hydrateSaved([detail.album.uri, ...detail.tracks.map((t) => t.uri)]);
        if (this.page.name === "album" && this.page.id === id) this.renderContent();
      })
      .catch((error) => {
        this.albumState[id] = { loading: false, error: normalizeError(error).message };
        if (this.page.name === "album" && this.page.id === id) this.renderContent();
      });
  }

  loadArtist(id: string, force = false): void {
    if (this.artistState[id]?.loading) return;
    if (this.artistDetails[id] && !force) return;
    this.artistState[id] = { loading: true, error: null };
    if (this.page.name === "artist" && this.page.id === id) this.renderContent();
    this.bridge
      .catalogArtist(id)
      .then((detail) => {
        this.artistDetails[id] = detail;
        this.artistState[id] = { loading: false, error: null };
        void this.hydrateSaved([detail.artist.uri]);
        if (this.page.name === "artist" && this.page.id === id) this.renderContent();
      })
      .catch((error) => {
        this.artistState[id] = { loading: false, error: normalizeError(error).message };
        if (this.page.name === "artist" && this.page.id === id) this.renderContent();
      });
  }

  loadHistory(force = false): void {
    if (this.historyState.loading) return;
    if (this.historyPage && !force) return;
    this.historyState = { loading: true, error: null };
    if (this.page.name === "history") this.renderContent();
    this.bridge
      .historyList(60, 0)
      .then((page) => {
        this.historyPage = page;
        this.historyState = { loading: false, error: null };
        if (this.page.name === "history") this.renderContent();
      })
      .catch((error) => {
        this.historyState = { loading: false, error: normalizeError(error).message };
        if (this.page.name === "history") this.renderContent();
      });
  }

  private seedSavedFromHome(home: HomeFeed): void {
    for (const t of home.recently_played) this.savedMap.set(t.uri, true);
    for (const t of home.top_tracks) this.savedMap.set(t.uri, true);
    for (const a of home.saved_albums) this.savedMap.set(a.uri, true);
  }

  private async hydrateSaved(uris: string[]): Promise<void> {
    const unique = [...new Set(uris)].filter((u) => u && !this.savedMap.has(u));
    if (!unique.length) return;
    for (let i = 0; i < unique.length; i += 40) {
      const chunk = unique.slice(i, i + 40);
      try {
        const res = await this.bridge.libraryContains(chunk);
        chunk.forEach((uri, idx) => {
          const saved = Boolean(res.saved[idx]);
          this.savedMap.set(uri, saved);
          this.updateSavedButtons(uri, saved);
        });
      } catch {
        // Saving state is optional garnish; leave unknown hearts neutral.
      }
    }
  }

  // ------------------------------------------------------------------ search

  private focusSearch(): void {
    const input = document.getElementById("global-search") as HTMLInputElement | null;
    if (input) {
      input.focus();
      input.select();
    }
  }

  private onSearchInput(value: string): void {
    this.searchInputValue = value;
    const page = this.page;
    if (page.name !== "search") {
      if (!value.trim()) return;
      this.searchResults = null;
      this.searchError = null;
      this.navigate({ name: "search", query: value, tab: "all" });
      this.scheduleSearch(value, false);
      return;
    }
    page.query = value;
    this.searchError = null;
    if (!value.trim()) {
      if (this.searchTimer) window.clearTimeout(this.searchTimer);
      this.searchSeq += 1;
      this.searchResults = null;
      this.searchLoading = false;
      this.renderContent();
      return;
    }
    this.scheduleSearch(value, false);
    this.renderContent();
  }

  private scheduleSearch(query: string, immediate: boolean): void {
    if (this.searchTimer) window.clearTimeout(this.searchTimer);
    if (immediate) {
      void this.runSearch(query, false);
      return;
    }
    this.searchLoading = true;
    this.searchTimer = window.setTimeout(() => {
      void this.runSearch(query, false);
    }, 280);
  }

  private async runSearch(query: string, append: boolean): Promise<void> {
    const q = query.trim();
    if (!q) return;
    const seq = ++this.searchSeq;
    if (!append) {
      this.searchLoading = true;
      this.searchError = null;
    }
    if (this.page.name === "search") this.renderContent();
    try {
      const offset = append ? (this.searchResults?.next_offset ?? undefined) : 0;
      const res = await this.bridge.catalogSearch({ query: q, types: ["track", "album", "artist", "playlist"], limit: 5, offset });
      if (seq !== this.searchSeq) return;
      if (this.page.name !== "search" || this.page.query.trim() !== q) {
        this.searchLoading = false;
        return;
      }
      if (append && this.searchResults && this.searchResults.query === q) {
        const prev = this.searchResults;
        const merge = <T extends { uri?: string; id: string }>(a: T[], b: T[]) => {
          const seen = new Set(a.map((x) => x.uri ?? x.id));
          return [...a, ...b.filter((x) => !seen.has(x.uri ?? x.id))];
        };
        this.searchResults = {
          query: q,
          tracks: merge(prev.tracks, res.tracks),
          albums: merge(prev.albums, res.albums),
          artists: merge(prev.artists, res.artists),
          playlists: merge(prev.playlists, res.playlists),
          next_offset: res.next_offset,
          unavailable: res.unavailable,
        };
      } else {
        this.searchResults = res;
      }
      this.searchLoading = false;
      this.searchError = null;
      void this.hydrateSaved(res.tracks.map((t) => t.uri));
      if (this.page.name === "search") this.renderContent();
    } catch (error) {
      if (seq !== this.searchSeq) return;
      this.searchLoading = false;
      this.searchError = normalizeError(error).message;
      if (this.page.name === "search") this.renderContent();
    }
  }

  private loadMoreSearch(): void {
    const page = this.page;
    if (page.name !== "search") return;
    if (!this.searchResults || this.searchResults.next_offset == null || this.searchLoading) return;
    void this.runSearch(page.query, true);
  }

  // --------------------------------------------------------------- rendering

  renderAll(): void {
    if (!this.auth?.signed_in) {
      this.renderSigninOnly();
      return;
    }
    if (!this.workspaceMounted()) this.mountWorkspace();
    this.updateWorkspaceClasses();
    this.renderRail();
    this.renderTopbar();
    this.renderContent(true);
    updateStage(this);
    this.renderDock();
    this.renderOverlays();
    this.updateClock();
  }

  private renderSigninOnly(): void {
    const root = document.getElementById("app");
    if (!root) return;
    const activeId = document.activeElement && document.activeElement.id === "signin-url" ? "signin-url" : null;
    const draft = activeId ? (document.getElementById(activeId) as HTMLInputElement | null)?.value ?? this.signinUrlDraft : this.signinUrlDraft;
    this.signinUrlDraft = draft;
    root.innerHTML = renderSignin(this);
    if (this.toasts.length) this.renderToasts();
  }

  private mountWorkspace(): void {
    const root = document.getElementById("app");
    if (!root) return;
    root.innerHTML = `
      <div class="workspace" id="workspace">
        <aside class="rail" id="rail" aria-label="Sidebar"></aside>
        <div class="rail-scrim" data-action="close:rail-mobile" aria-hidden="true"></div>
        <header class="topbar" id="topbar">
          <div class="topbar-left">
            <button type="button" class="icon-btn mobile-menu-btn" data-action="toggle:rail-mobile" aria-label="Open navigation">${icon("menu", "", 21)}</button>
            <div class="history-nav">
              <button type="button" class="icon-btn top-back" data-action="nav:back" aria-label="Go back" title="Back">${icon("chevronLeft", "", 19)}</button>
              <button type="button" class="icon-btn top-fwd" data-action="nav:forward" aria-label="Go forward" title="Forward">${icon("chevronRight", "", 19)}</button>
            </div>
            <label class="topbar-search" for="global-search">
              ${icon("search", "", 18)}
              <input id="global-search" data-input="global-search" type="search" autocomplete="off" spellcheck="false" placeholder="Search songs, albums, artists, playlists" aria-label="Search" />
              <kbd class="search-kbd">Ctrl K</kbd>
            </label>
          </div>
          <div class="topbar-right" id="topbar-right"></div>
        </header>
        <main class="content" id="content" tabindex="-1"></main>
        <aside class="stage" id="stage" aria-label="Resonance stage">
          <div class="stage-head">
            <div class="stage-heading"><span class="stage-mark"></span><span>Resonance stage</span></div>
            <div class="stage-head-actions">
              <button type="button" class="icon-btn stage-lyrics-btn" data-action="toggle:lyrics" aria-label="Show lyrics" aria-pressed="false" title="Lyrics (L)">${icon("lyrics", "", 18)}</button>
              <button type="button" class="icon-btn" data-action="stage:expand" aria-label="Open full stage" title="Open full stage">${icon("expand", "", 18)}</button>
              <button type="button" class="icon-btn" data-action="toggle:stage" aria-label="Hide stage" title="Hide stage">${icon("x", "", 18)}</button>
            </div>
          </div>
          <div class="stage-viewport" id="stage-viewport">
            <canvas id="stage-canvas" class="stage-canvas" aria-hidden="true"></canvas>
            <div class="stage-veil" aria-hidden="true"></div>
            <div class="stage-art" id="stage-art"></div>
            <div class="stage-badge" id="stage-badge"></div>
          </div>
          <div class="stage-info" id="stage-info"></div>
          <div class="stage-controls" id="stage-controls"></div>
          <div class="stage-queue" id="stage-queue"></div>
          <div class="stage-lyrics" id="stage-lyrics" hidden></div>
        </aside>
        <footer class="dock" id="dock" aria-label="Player"></footer>
      </div>
      <div id="overlay-root">
        <div id="stage-overlay-host"></div>
        <div id="queue-host"></div>
        <div id="modal-host"></div>
        <div id="menu-host"></div>
      </div>
      <div id="toast-root" class="toast-root" aria-live="polite"></div>`;
  }

  private updateWorkspaceClasses(): void {
    const ws = document.getElementById("workspace");
    if (!ws) return;
    ws.classList.toggle("has-stage", this.stageVisible);
    ws.classList.toggle("rail-collapsed", Boolean(this.settings?.appearance.rail_collapsed));
    ws.classList.toggle("rail-open", this.railMobileOpen);
  }

  private renderRail(): void {
    const rail = document.getElementById("rail");
    if (rail) rail.innerHTML = renderRail(this);
    this.updateWorkspaceClasses();
  }

  private renderTopbar(): void {
    const right = document.getElementById("topbar-right");
    if (right) right.innerHTML = renderTopbarRight(this);
    const back = document.querySelector<HTMLButtonElement>(".top-back");
    const fwd = document.querySelector<HTMLButtonElement>(".top-fwd");
    if (back) back.disabled = this.pageIndex <= 0;
    if (fwd) fwd.disabled = this.pageIndex >= this.pages.length - 1;
    const input = document.getElementById("global-search") as HTMLInputElement | null;
    if (input && input.value !== this.searchInputValue) input.value = this.searchInputValue;
  }

  private updateChrome(): void {
    if (!this.workspaceMounted()) return;
    this.renderRail();
    const right = document.getElementById("topbar-right");
    if (right) right.innerHTML = renderTopbarRight(this);
    const owner = document.querySelector<HTMLElement>('[data-el="owner-label"]');
    if (owner && this.playback) {
      const local = !this.localDeviceId || this.playback.owner_device_id === this.localDeviceId;
      owner.textContent = local ? this.localDeviceName : this.playback.owner_device_name;
    }
  }

  private renderContent(resetLoading = false): void {
    void resetLoading;
    const content = document.getElementById("content");
    if (!content) return;
    const page = this.page;
    content.dataset.page = page.name;
    content.innerHTML = renderPage(this);
    this.syncPageData();
  }

  renderDock(): void {
    const dock = document.getElementById("dock");
    if (dock) dock.innerHTML = renderDock(this);
    this.updateWorkspaceClasses();
  }

  private renderOverlays(): void {
    this.renderStageOverlayHost();
    this.renderQueueHost();
    this.renderModalHost();
    this.renderMenuHost();
    this.renderToasts();
    this.updateWorkspaceClasses();
    this.syncVisualizers();
  }

  private renderStageOverlayHost(): void {
    const host = document.getElementById("stage-overlay-host");
    if (!host) return;
    if (!this.auth?.signed_in || !this.stageExpanded) {
      host.innerHTML = "";
      return;
    }
    if (!host.querySelector(".stage-overlay")) {
      host.innerHTML = stageOverlaySkeleton();
    }
    updateStageOverlay(this);
    this.syncVisualizers();
  }

  private renderQueueHost(): void {
    const host = document.getElementById("queue-host");
    if (!host) return;
    host.innerHTML = this.auth?.signed_in && this.queueOpen ? renderQueueDrawer(this) : "";
  }

  private renderModalHost(): void {
    const host = document.getElementById("modal-host");
    if (!host) return;
    if (!this.auth?.signed_in) {
      host.innerHTML = "";
      return;
    }
    const html =
      renderConfirmModal(this) ||
      renderCreatePlaylistModal(this) ||
      renderAddToPlaylistModal(this) ||
      renderAddTracksModal(this) ||
      renderSettingsModal(this) ||
      renderDevicesModal(this) ||
      "";
    host.innerHTML = html;
    if (this.pairing) this.updatePairingCountdown();
  }

  private renderMenuHost(): void {
    const host = document.getElementById("menu-host");
    if (!host) return;
    host.innerHTML = renderContextMenu(this) + renderAccountMenu(this);
  }

  private renderToasts(): void {
    const host = document.getElementById("toast-root");
    if (host) host.innerHTML = renderToasts(this);
  }

  private renderPlaybackUI(): void {
    if (!this.workspaceMounted()) return;
    if (this.lyricsOpen) this.ensureLyrics();
    updateStage(this);
    this.renderDock();
    this.updateStageOverlayIfOpen();
    if (this.queueOpen) this.renderQueueHost();
    this.updateActiveRows();
    this.updateClock();
  }

  private updateStageOverlayIfOpen(): void {
    if (this.stageExpanded) updateStageOverlay(this);
  }

  private refreshVisualizerUi(): void {
    if (!this.workspaceMounted()) return;
    updateStage(this);
    this.updateStageOverlayIfOpen();
    if (this.settingsOpen && this.settingsTab === "visualizer") this.renderModalHost();
  }

  private updateActiveRows(): void {
    const current = this.playback?.track?.uri ?? "";
    const playing = this.playback?.status === "playing";
    document.querySelectorAll<HTMLElement>(".track-row").forEach((row) => {
      const active = row.dataset.uri === current;
      row.classList.toggle("is-active", active);
      row.classList.toggle("is-playing", active && playing);
    });
  }

  private updateSourceBadges(): void {
    const live = this.engine.isLive();
    document.querySelectorAll<HTMLElement>("[data-el='source-badge']").forEach((el) => {
      el.classList.toggle("is-live", live);
      el.innerHTML = `<i></i>${live ? "Live from the song" : "Ambient"}`;
    });
  }

  private syncVisualizers(): void {
    if (!this.auth?.signed_in) {
      for (const c of [...this.attachedCanvases]) this.engine.detach(c);
      this.attachedCanvases.clear();
      if (this.visualizerActive) {
        this.visualizerActive = false;
        void this.bridge.visualizerSetActive(false).catch(() => undefined);
      }
      return;
    }
    const desired = new Set<HTMLCanvasElement>();
    if (!this.stageExpanded) {
      const stageCanvas = document.getElementById("stage-canvas") as HTMLCanvasElement | null;
      if (stageCanvas && stageCanvas.getClientRects().length > 0) desired.add(stageCanvas);
    } else {
      const overlayCanvas = document.getElementById("overlay-canvas") as HTMLCanvasElement | null;
      if (overlayCanvas && overlayCanvas.getClientRects().length > 0) desired.add(overlayCanvas);
    }
    for (const c of [...this.attachedCanvases]) {
      if (!desired.has(c) || !c.isConnected) {
        this.engine.detach(c);
        this.attachedCanvases.delete(c);
      }
    }
    for (const c of desired) {
      if (!this.attachedCanvases.has(c)) {
        this.engine.attach(c);
        this.attachedCanvases.add(c);
      }
    }
    const shouldBeActive = desired.size > 0 && !document.hidden;
    if (shouldBeActive !== this.visualizerActive) {
      this.visualizerActive = shouldBeActive;
      this.bridge
        .visualizerSetActive(shouldBeActive)
        .then((audio) => {
          this.audio = audio;
          if (this.workspaceMounted()) {
            updateStage(this);
            this.updateStageOverlayIfOpen();
            this.updateSourceBadges();
          }
        })
        .catch((error) => {
          this.visualizerActive = false;
          this.audio = { ...this.audio, active: false, capturing: false, message: normalizeError(error).message };
          if (this.workspaceMounted()) {
            updateStage(this);
            this.updateStageOverlayIfOpen();
          }
        });
    }
  }

  // ------------------------------------------------------------------- clock

  now(): number {
    return Date.now() + this.clockOffset;
  }

  currentPosition(): number {
    const pb = this.playback;
    if (!pb) return 0;
    return estimatePosition(pb.position, this.now(), pb.track?.duration_ms);
  }

  private onTick(): void {
    if (!this.auth?.signed_in) return;
    this.updateClock();
    if (this.pairing) {
      const remaining = Math.ceil((this.pairing.expires_at - Date.now()) / 1000);
      if (remaining <= 0) {
        const id = this.pairing.id;
        this.pairing = null;
        void this.bridge.cancelPairing(id).catch(() => undefined);
        this.toast("warn", "That pairing code expired. Create a new one.");
        if (this.devicesOpen) this.renderModalHost();
      } else {
        this.updatePairingCountdown();
      }
    }
  }

  private updatePairingCountdown(): void {
    if (!this.pairing) return;
    const remaining = Math.max(0, Math.ceil((this.pairing.expires_at - Date.now()) / 1000));
    document.querySelectorAll<HTMLElement>('[data-el="pairing-countdown"]').forEach((el) => {
      el.textContent = fmtCountdown(remaining);
    });
  }

  private updateClock(): void {
    const pb = this.playback;
    const track = pb?.track ?? null;
    const dur = track?.duration_ms ?? 0;
    const pos = pb ? estimatePosition(pb.position, this.now(), dur) : 0;
    const pct = dur > 0 ? clamp((pos / dur) * 100, 0, 100) : 0;
    const activeTag = document.activeElement?.tagName;
    document.querySelectorAll<HTMLElement>('[data-el="elapsed"]').forEach((el) => (el.textContent = pos > 0 || track ? this.fmt(pos) : "0:00"));
    document.querySelectorAll<HTMLElement>('[data-el="mini-progress"]').forEach((el) => (el.style.width = `${pct.toFixed(2)}%`));
    document.querySelectorAll<HTMLInputElement>('input[data-slider="seek"]').forEach((input) => {
      if (this.seeking || activeTag === "INPUT" && document.activeElement === input) return;
      input.max = String(Math.max(1, dur));
      input.value = String(Math.max(0, Math.min(pos, Math.max(1, dur))));
      input.style.setProperty("--fill", `${pct.toFixed(2)}%`);
      input.setAttribute("aria-valuetext", `${this.fmt(pos)} of ${this.fmt(dur)}`);
    });
    if (this.lyricsOpen) updateLyricsHighlight(this);
  }

  private fmt(ms: number): string {
    const total = Math.max(0, Math.floor(ms / 1000));
    return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
  }

  // ------------------------------------------------------------------ toasts

  toast(level: ToastItem["level"], message: string, opts: { actionLabel?: string; action?: () => void; duration?: number } = {}): void {
    const id = uid("toast");
    const item: ToastItem = { id, level, message, actionLabel: opts.actionLabel, action: opts.action };
    this.toasts = [...this.toasts.slice(-3), item];
    if (opts.action) this.toastActions.set(id, opts.action);
    const timer = window.setTimeout(() => this.dismissToast(id), opts.duration ?? (opts.action ? 6500 : 4500));
    this.toastTimers.set(id, timer);
    this.renderToasts();
  }

  dismissToast(id: string): void {
    const timer = this.toastTimers.get(id);
    if (timer) window.clearTimeout(timer);
    this.toastTimers.delete(id);
    this.toastActions.delete(id);
    this.toasts = this.toasts.filter((t) => t.id !== id);
    this.renderToasts();
  }

  // --------------------------------------------------------------- snapshots

  private applySnapshot(snapshot: PlaybackSnapshot | null, force = false): void {
    const incoming = snapshot ?? null;
    this.playback = incoming;
    if (incoming) {
      const candidate = incoming.updated_at ? incoming.updated_at - Date.now() : 0;
      if (Math.abs(candidate) < 6 * 3600_000) this.clockOffset = clamp(candidate, -6 * 3600_000, 6 * 3600_000);
      if (incoming.volume != null && incoming.volume > 0) this.lastVolume = incoming.volume;
    }
    const shape = snapshotShape(incoming);
    if (force || shape !== this.lastShape) {
      this.lastShape = shape;
      if (this.workspaceMounted()) this.renderPlaybackUI();
    } else if (this.workspaceMounted()) {
      this.updateClock();
    }
  }

  private updateActiveSnapshotLocal(mutator: (s: PlaybackSnapshot) => void): PlaybackSnapshot | null {
    if (!this.playback) return null;
    const prev = structuredClone(this.playback);
    mutator(this.playback);
    this.renderPlaybackUI();
    return prev;
  }

  // ------------------------------------------------------------- player logic

  private async sendCommand(command: PlayerCommand, opts: { prev?: PlaybackSnapshot | null; successToast?: string; errorToast?: boolean } = {}): Promise<boolean> {
    try {
      await this.bridge.playerCommand(command);
      if (opts.successToast) this.toast("success", opts.successToast);
      return true;
    } catch (error) {
      const err = normalizeError(error);
      if (opts.prev) {
        this.playback = opts.prev;
        this.renderPlaybackUI();
      }
      if (opts.errorToast !== false) {
        if (err.code.startsWith("soloist")) {
          this.toast("error", err.message, { actionLabel: "Open settings", action: () => this.openSettings("soloist") });
        } else {
          this.toast("error", err.message);
        }
      }
      return false;
    }
  }

  async togglePlay(): Promise<void> {
    const pb = this.playback;
    if (!pb?.track) {
      this.toast("info", "Nothing is playing yet. Choose something from your library.");
      return;
    }
    const playing = pb.status === "playing";
    const prev = this.updateActiveSnapshotLocal((s) => {
      const pos = estimatePosition(s.position, this.now(), s.track?.duration_ms);
      const dur = s.track?.duration_ms ?? 0;
      if (playing) {
        s.status = "paused";
        s.position = { position_ms: Math.round(Math.min(pos, dur || pos)), timestamp_ms: this.now(), speed: 0 };
      } else {
        s.status = "playing";
        s.position = { position_ms: pos >= dur && dur > 0 ? 0 : Math.round(pos), timestamp_ms: this.now(), speed: 1 };
      }
    });
    await this.sendCommand({ action: playing ? "pause" : "play", ...(playing ? {} : { uri: null }) } as PlayerCommand, { prev });
  }

  async playTrack(uri: string): Promise<void> {
    if (!uri) return;
    await this.sendCommand({ action: "play", uri });
  }

  async playContext(uri: string, shuffle: boolean): Promise<void> {
    if (!uri) return;
    if (shuffle && this.playback?.shuffle !== true) {
      const ok = await this.sendCommand({ action: "set_shuffle", enabled: true });
      if (!ok) return;
    }
    await this.sendCommand({ action: "play", uri });
  }

  async playLiked(shuffle: boolean): Promise<void> {
    const all = this.likedTracks();
    if (!all.length) {
      this.toast("info", "No liked songs yet. Tap a heart and it will wait here.");
      return;
    }
    let ordered = [...all];
    if (shuffle) {
      ordered = [...ordered];
      for (let i = ordered.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [ordered[i], ordered[j]] = [ordered[j], ordered[i]];
      }
    }
    const [first, ...rest] = ordered;
    const ok = await this.sendCommand(
      { action: "set_shuffle", enabled: shuffle },
      { errorToast: false },
    );
    void ok;
    const played = await this.sendCommand({ action: "play", uri: first.uri });
    if (!played) return;
    if (rest.length) {
      try {
        // Soloist inserts each added track at the front of Up Next, so add in reverse.
        for (let i = Math.min(rest.length, 30) - 1; i >= 0; i--) {
          await this.bridge.playerCommand({ action: "add_to_queue", uri: rest[i].uri });
        }
        this.toast("info", `Playing ${all.length} liked songs.`);
      } catch (error) {
        this.toast("warn", `Playing the first song. Could not queue the rest: ${normalizeError(error).message}`);
      }
    }
  }

  async playerNext(): Promise<void> {
    await this.sendCommand({ action: "next" });
  }

  async playerPrevious(): Promise<void> {
    await this.sendCommand({ action: "previous" });
  }

  async toggleShuffle(): Promise<void> {
    if (!this.playback?.track) return;
    const next = !this.playback.shuffle;
    const prev = this.updateActiveSnapshotLocal((s) => {
      s.shuffle = next;
    });
    await this.sendCommand({ action: "set_shuffle", enabled: next }, { prev });
  }

  async cycleRepeat(): Promise<void> {
    if (!this.playback?.track) return;
    const order: RepeatMode[] = ["off", "context", "track"];
    const next = order[(order.indexOf(this.playback.repeat) + 1) % order.length];
    const prev = this.updateActiveSnapshotLocal((s) => {
      s.repeat = next;
    });
    await this.sendCommand({ action: "set_repeat", mode: next }, { prev });
  }

  async seekTo(positionMs: number): Promise<void> {
    const pb = this.playback;
    const dur = pb?.track?.duration_ms ?? 0;
    if (!pb?.track) return;
    const pos = clamp(Math.round(positionMs), 0, Math.max(0, dur));
    const prev = this.updateActiveSnapshotLocal((s) => {
      s.position = { position_ms: pos, timestamp_ms: this.now(), speed: s.status === "playing" ? 1 : 0 };
    });
    await this.sendCommand({ action: "seek", position_ms: pos }, { prev });
  }

  async setVolume(volume: number): Promise<void> {
    const pb = this.playback;
    if (!pb || pb.volume == null) return;
    const v = clamp(Math.round(volume), 0, 100);
    if (v > 0) this.lastVolume = v;
    const prev = this.updateActiveSnapshotLocal((s) => {
      s.volume = v;
    });
    await this.sendCommand({ action: "set_volume", volume: v }, { prev });
  }

  async toggleMute(): Promise<void> {
    const pb = this.playback;
    if (!pb || pb.volume == null) return;
    const next = pb.volume === 0 ? this.lastVolume || 60 : 0;
    const prev = this.updateActiveSnapshotLocal((s) => {
      s.volume = next;
    });
    await this.sendCommand({ action: "set_volume", volume: next }, { prev });
  }

  async addToQueue(uri: string): Promise<void> {
    await this.sendCommand({ action: "add_to_queue", uri }, { successToast: "Added to queue." });
  }

  async seekBy(deltaMs: number): Promise<void> {
    if (!this.playback?.track) return;
    await this.seekTo(this.currentPosition() + deltaMs);
  }

  async volumeBy(delta: number): Promise<void> {
    if (this.playback?.volume == null) return;
    await this.setVolume(this.playback.volume + delta);
  }

  // ------------------------------------------------------------------- saved

  isSaved(uri: string): boolean {
    return this.savedMap.get(uri) ?? false;
  }

  likedTracks(): Track[] {
    return this.library?.liked_tracks ?? [];
  }

  candidateTracks(): Track[] {
    const all: Track[] = [
      ...(this.library?.liked_tracks ?? []),
      ...(this.home?.top_tracks ?? []),
      ...(this.home?.recently_played ?? []),
      ...(this.searchResults?.tracks ?? []),
      ...Object.values(this.albumDetails).flatMap((a) => a.tracks),
    ];
    const seen = new Set<string>();
    const out: Track[] = [];
    for (const t of all) {
      if (!seen.has(t.uri)) {
        seen.add(t.uri);
        out.push(t);
      }
    }
    return out.slice(0, 80);
  }

  private findTrack(uri: string): Track | null {
    const pools: (Track | undefined | null)[] = [
      this.playback?.track,
      ...(this.library?.liked_tracks ?? []),
      ...(this.home?.top_tracks ?? []),
      ...(this.home?.recently_played ?? []),
      ...(this.searchResults?.tracks ?? []),
      ...Object.values(this.playlistDetails).flatMap((p) => p.tracks),
      ...Object.values(this.albumDetails).flatMap((a) => a.tracks),
    ];
    return pools.find((t) => t?.uri === uri) ?? null;
  }

  private findAlbum(uri: string): AlbumSummary | null {
    const candidates: AlbumSummary[] = [
      ...(this.library?.saved_albums ?? []),
      ...Object.values(this.albumDetails).map((a) => a.album),
      ...(this.home?.saved_albums ?? []),
    ];
    return candidates.find((a) => a.uri === uri) ?? null;
  }

  private findArtist(uri: string): Artist | null {
    const candidates: Artist[] = [
      ...(this.library?.followed_artists ?? []),
      ...Object.values(this.artistDetails).map((a) => a.artist),
      ...(this.home?.top_artists ?? []),
    ];
    return candidates.find((a) => a.uri === uri) ?? null;
  }

  private updateSavedButtons(uri: string, saved: boolean): void {
    document.querySelectorAll<HTMLButtonElement>(`[data-action="toggle:saved"][data-uri="${cssEscape(uri)}"]`).forEach((btn) => {
      btn.classList.toggle("is-liked", saved);
      btn.setAttribute("aria-pressed", String(saved));
      if (btn.classList.contains("tr-heart") || btn.classList.contains("dock-heart") || btn.classList.contains("stage-heart") || btn.hasAttribute("data-icon-only")) {
        btn.innerHTML = icon(saved ? "heartFilled" : "heart", "", btn.classList.contains("stage-heart") ? 21 : btn.classList.contains("dock-heart") ? 19 : 18);
        const label = btn.getAttribute("aria-label") ?? "";
        if (label) {
          btn.setAttribute("aria-label", saved ? label.replace(/^Save /, "Remove from ").replace("Liked songs", "Liked songs") : label.replace(/^Remove from /, "Save to "));
        }
      }
    });
  }

  private applySavedToLibrary(uri: string, saved: boolean, removedTrack?: Track): void {
    const lib = this.library;
    if (!lib) {
      this.libraryStale = true;
      return;
    }
    if (uri.startsWith("spotify:track:")) {
      if (saved) {
        const t = this.findTrack(uri);
        if (t) {
          if (!lib.liked_tracks.some((x) => x.uri === uri)) lib.liked_tracks.unshift(t);
        } else this.libraryStale = true;
      } else {
        lib.liked_tracks = lib.liked_tracks.filter((t) => t.uri !== uri);
      }
    } else if (uri.startsWith("spotify:album:")) {
      if (saved) {
        const a = this.findAlbum(uri);
        if (a) {
          if (!lib.saved_albums.some((x) => x.uri === uri)) lib.saved_albums.unshift(a);
        } else this.libraryStale = true;
      } else {
        lib.saved_albums = lib.saved_albums.filter((a) => a.uri !== uri);
      }
    } else if (uri.startsWith("spotify:artist:")) {
      if (saved) {
        const a = this.findArtist(uri);
        if (a) {
          if (!lib.followed_artists.some((x) => x.uri === uri)) lib.followed_artists.unshift(a);
        } else this.libraryStale = true;
      } else {
        lib.followed_artists = lib.followed_artists.filter((a) => a.uri !== uri);
      }
    }
    void removedTrack;
  }

  async toggleSaved(uri: string): Promise<void> {
    if (!uri) return;
    const prev = this.isSaved(uri);
    const next = !prev;
    this.savedMap.set(uri, next);
    this.applySavedToLibrary(uri, next);
    this.updateSavedButtons(uri, next);
    const page = this.page;
    if (page.name === "library" || page.name === "liked" || page.name === "album" || page.name === "artist") {
      this.renderContent();
    }
    this.renderRail();
    this.updateStageOverlayIfOpen();
    const isTrack = uri.startsWith("spotify:track:");
    const label = isTrack ? (next ? "Saved to Liked songs." : "Removed from Liked songs.") : uri.startsWith("spotify:album:") ? (next ? "Album saved to your library." : "Album removed from your library.") : next ? "Following artist." : "Unfollowed artist.";
    try {
      await this.bridge.librarySetSaved(uri, next);
      this.libraryStale = true;
      if (page.name === "library" || page.name === "liked") {
        // The library cache was updated locally; keep showing it without a spinner.
        this.libraryStale = false;
      }
      this.toast("success", label, { actionLabel: "Undo", action: () => void this.toggleSaved(uri) });
    } catch (error) {
      this.savedMap.set(uri, prev);
      this.applySavedToLibrary(uri, prev);
      this.updateSavedButtons(uri, prev);
      if (page.name === "library" || page.name === "liked" || page.name === "album" || page.name === "artist") this.renderContent();
      this.toast("error", normalizeError(error).message);
    }
  }

  // ----------------------------------------------------------- visual & UI setters

  private async persistSettings(): Promise<void> {
    if (this.settingsPersistTimer) {
      window.clearTimeout(this.settingsPersistTimer);
      this.settingsPersistTimer = undefined;
    }
    try {
      const saved = await this.bridge.settingsUpdate(structuredClone(this.settings));
      const sanitized = sanitizeSettings(saved);
      if (JSON.stringify(sanitized) !== JSON.stringify(this.settings)) {
        this.settings = sanitized;
        this.applyVisualizerConfig();
        this.refreshVisualizerUi();
      }
    } catch (error) {
      this.toast("warn", `Could not save settings: ${normalizeError(error).message}`);
    }
  }

  private schedulePersistSettings(): void {
    if (this.settingsPersistTimer) window.clearTimeout(this.settingsPersistTimer);
    this.settingsPersistTimer = window.setTimeout(() => void this.persistSettings(), 450);
  }

  setVisualizer(patch: Partial<HarmoniaSettings["visualizer"]>, opts: { debounce?: boolean; quiet?: boolean } = {}): void {
    this.settings.visualizer = { ...this.settings.visualizer, ...patch };
    this.applyVisualizerConfig();
    if (!opts.quiet) this.refreshVisualizerUi();
    if (opts.debounce) this.schedulePersistSettings();
    else void this.persistSettings();
  }

  async setSetting(key: string, value: string | boolean): Promise<void> {
    const s = this.settings;
    switch (key) {
      case "launch_soloist":
        s.playback.launch_soloist_on_start = Boolean(value);
        break;
      case "seek_step":
        s.playback.seek_step_ms = clamp(Number(value) * 1000 || 15000, 5000, 60000);
        break;
      case "volume_step":
        s.playback.volume_step = clamp(Math.round(Number(value) || 5), 1, 20);
        break;
      case "default_connect_device":
        s.playback.default_connect_device_id = String(value) || null;
        break;
      case "reduce_motion":
        s.appearance.reduce_motion = Boolean(value);
        this.applyVisualizerConfig();
        break;
      case "rail_collapsed":
        s.appearance.rail_collapsed = Boolean(value);
        this.renderRail();
        break;
      case "mirror":
        s.visualizer.mirror = Boolean(value);
        this.applyVisualizerConfig();
        this.refreshVisualizerUi();
        break;
      default:
        return;
    }
    await this.persistSettings();
  }

  // --------------------------------------------------------------- overlays

  // ------------------------------------------------------------ sync mode

  applySyncSettings(settings: SyncSettings): void {
    this.syncEnabled = settings.sync_enabled;
    this.playbackDeviceId = settings.playback_device_id;
    this.renderSyncUi();
  }

  /// Effective device that plays the shared session while synced.
  effectivePlaybackDeviceId(): string | null {
    return this.playbackDeviceId ?? this.playback?.owner_device_id ?? this.localDeviceId;
  }

  playbackDeviceName(deviceId: string | null): string {
    if (!deviceId) return this.localDeviceName;
    if (deviceId === this.localDeviceId) return this.localDeviceName;
    return this.devices.find((d) => d.id === deviceId)?.name ?? this.playback?.owner_device_name ?? "Device";
  }

  async toggleSync(): Promise<void> {
    if (!this.auth?.signed_in || this.syncBusy) return;
    this.syncBusy = true;
    this.renderSyncUi();
    try {
      const settings = await this.bridge.syncSetEnabled(!this.syncEnabled);
      this.applySyncSettings(settings);
      this.toast(
        "success",
        settings.sync_enabled
          ? "Devices synced. Choose where music plays."
          : "Devices unsynced. Each device plays on its own.",
      );
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    } finally {
      this.syncBusy = false;
      this.renderSyncUi();
    }
  }

  async choosePlaybackDevice(deviceId: string): Promise<void> {
    if (!deviceId || this.syncBusy) return;
    this.syncBusy = true;
    this.renderSyncUi();
    try {
      const settings = await this.bridge.syncSetDevice(deviceId);
      this.applySyncSettings(settings);
      this.toast("info", `Playback device: ${this.playbackDeviceName(deviceId)}`);
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    } finally {
      this.syncBusy = false;
      this.renderSyncUi();
    }
  }

  private renderSyncUi(): void {
    if (!this.workspaceMounted()) return;
    this.renderTopbar();
    this.renderRail();
    this.renderDock();
    updateStage(this);
    this.updateStageOverlayIfOpen();
    if (this.devicesOpen) this.renderModalHost();
  }

  openDevices(): void {
    this.devicesOpen = true;
    this.settingsOpen = false;
    this.accountMenuOpen = false;
    this.contextMenu = null;
    this.queueOpen = false;
    this.stageExpanded = false;
    this.railMobileOpen = false;
    this.renderStageOverlayHost();
    this.renderModalHost();
    this.renderMenuHost();
    this.renderOverlays();
    this.refreshConnectDevices();
  }

  openSettings(tab: SettingsTab = "playback"): void {
    this.settingsOpen = true;
    this.settingsTab = tab;
    this.devicesOpen = false;
    this.accountMenuOpen = false;
    this.contextMenu = null;
    this.queueOpen = false;
    this.stageExpanded = false;
    this.createPlaylistOpen = false;
    this.addToPlaylistTrack = null;
    this.addTracksPlaylistId = null;
    this.confirmState = null;
    this.railMobileOpen = false;
    this.renderStageOverlayHost();
    this.renderOverlays();
    if (tab === "playback" && !this.connectDevices.length && !this.connectLoading) this.refreshConnectDevices();
  }

  openAccountMenu(): void {
    this.accountMenuOpen = !this.accountMenuOpen;
    this.contextMenu = null;
    this.renderMenuHost();
  }

  closeMenus(): void {
    this.contextMenu = null;
    this.accountMenuOpen = false;
    this.renderMenuHost();
  }

  openQueue(): void {
    this.queueOpen = !this.queueOpen;
    this.accountMenuOpen = false;
    this.contextMenu = null;
    this.railMobileOpen = false;
    this.renderQueueHost();
    this.renderMenuHost();
    this.renderOverlays();
  }

  toggleLyrics(): void {
    const track = this.playback?.track ?? null;
    if (!this.lyricsOpen && !track) {
      this.toast("info", "Nothing is playing yet. Play a song to see its lyrics.");
      return;
    }
    this.lyricsOpen = !this.lyricsOpen;
    if (this.lyricsOpen) {
      this.lyricsError = null;
      // The lyrics card lives in the stage panel/overlay. At widths where the
      // sidebar stage is hidden, open it so the card is visible.
      if (!this.stageExpanded && !this.stageVisible && typeof window !== "undefined" && window.innerWidth >= 900) {
        this.stageVisible = true;
        this.updateWorkspaceClasses();
      }
      this.ensureLyrics();
    } else {
      this.lyricsRequestId += 1;
      this.lyricsLoading = false;
    }
    this.refreshLyricsUi();
  }

  private refreshLyricsUi(): void {
    if (!this.workspaceMounted()) return;
    updateStage(this);
    this.updateStageOverlayIfOpen();
    this.renderDock();
  }

  private updateLyricsViews(): void {
    if (!this.workspaceMounted()) return;
    updateLyricsUi(this);
  }

  private ensureLyrics(): void {
    const track = this.playback?.track ?? null;
    if (!track) {
      this.lyricsRequestId += 1;
      this.lyricsKey = "";
      this.lyricsResult = null;
      this.lyricsLoading = false;
      this.lyricsError = null;
      return;
    }
    const key = `${track.uri}|${track.duration_ms}`;
    if (this.lyricsKey === key && (this.lyricsLoading || this.lyricsResult || this.lyricsError)) return;
    this.lyricsKey = key;
    const cached = this.lyricsCache.get(key);
    if (cached) {
      this.lyricsRequestId += 1;
      this.lyricsResult = cached;
      this.lyricsLoading = false;
      this.lyricsError = null;
      return;
    }
    const requestId = ++this.lyricsRequestId;
    this.lyricsResult = null;
    this.lyricsError = null;
    this.lyricsLoading = true;
    const artist = track.artists.map((a) => a.name).join(", ");
    this.bridge
      .lyricsGet({
        track_name: track.title,
        artist_name: artist,
        album_name: track.album.name,
        duration_ms: track.duration_ms,
      })
      .then((result) => {
        if (requestId !== this.lyricsRequestId || !this.lyricsOpen) return;
        this.lyricsLoading = false;
        this.lyricsResult = result;
        if (result.status !== "not_found") this.lyricsCache.set(key, result);
        this.updateLyricsViews();
      })
      .catch((error) => {
        if (requestId !== this.lyricsRequestId || !this.lyricsOpen) return;
        this.lyricsLoading = false;
        this.lyricsResult = null;
        this.lyricsError = errorMessage(error);
        this.updateLyricsViews();
      });
  }

  retryLyrics(): void {
    const track = this.playback?.track ?? null;
    if (!this.lyricsOpen || !track) return;
    this.lyricsCache.delete(`${track.uri}|${track.duration_ms}`);
    this.lyricsKey = "";
    this.lyricsRequestId += 1;
    this.lyricsError = null;
    this.lyricsResult = null;
    this.lyricsLoading = false;
    this.ensureLyrics();
    this.updateLyricsViews();
  }

  openStageOverlay(): void {
    this.stageExpanded = true;
    this.queueOpen = false;
    this.accountMenuOpen = false;
    this.contextMenu = null;
    this.settingsOpen = false;
    this.devicesOpen = false;
    this.confirmState = null;
    this.createPlaylistOpen = false;
    this.addToPlaylistTrack = null;
    this.addTracksPlaylistId = null;
    this.stageVisible = false;
    this.renderQueueHost();
    this.renderModalHost();
    this.renderMenuHost();
    this.updateWorkspaceClasses();
    this.renderStageOverlayHost();
  }

  closeStageOverlay(): void {
    this.stageExpanded = false;
    this.stageVisible = typeof window !== "undefined" && window.innerWidth >= 900;
    this.renderStageOverlayHost();
    this.updateWorkspaceClasses();
    updateStage(this);
    this.renderDock();
    this.syncVisualizers();
  }

  openCreatePlaylist(forTrackUri: string | null): void {
    this.createPlaylistOpen = true;
    this.createPlaylistForTrack = forTrackUri;
    this.createPlaylistError = null;
    this.createPlaylistBusy = false;
    this.addToPlaylistTrack = null;
    this.addTracksPlaylistId = null;
    this.confirmState = null;
    this.renderModalHost();
    window.setTimeout(() => (document.getElementById("cp-name") as HTMLInputElement | null)?.focus(), 30);
  }

  openAddToPlaylist(track: Track): void {
    this.addToPlaylistTrack = track;
    this.addToPlaylistBusy = null;
    this.createPlaylistOpen = false;
    this.addTracksPlaylistId = null;
    this.confirmState = null;
    this.renderModalHost();
    if (!this.library) this.loadLibrary();
  }

  openAddTracks(playlistId: string): void {
    this.addTracksPlaylistId = playlistId;
    this.addTrackFilter = "";
    this.addTrackBusyUri = null;
    this.addToPlaylistTrack = null;
    this.createPlaylistOpen = false;
    this.confirmState = null;
    this.renderModalHost();
    if (!this.library) this.loadLibrary();
    if (!this.home) this.loadHome();
  }

  confirm(title: string, message: string, confirmLabel: string, onConfirm: () => void | Promise<void>, opts: { danger?: boolean; cancelLabel?: string } = {}): void {
    this.confirmState = { title, message, confirmLabel, cancelLabel: opts.cancelLabel, danger: opts.danger, onConfirm };
    this.renderModalHost();
  }

  // ----------------------------------------------------------------- pairing

  async startPairing(): Promise<void> {
    if (this.pairingBusy) return;
    this.pairingBusy = true;
    this.pairingError = null;
    this.pairingClaimed = null;
    this.renderModalHost();
    try {
      const session = await this.bridge.createPairing();
      this.pairing = session;
    } catch (error) {
      this.pairingError = normalizeError(error).message;
    } finally {
      this.pairingBusy = false;
      if (this.devicesOpen) this.renderModalHost();
    }
  }

  async cancelPairing(): Promise<void> {
    const current = this.pairing;
    this.pairing = null;
    if (current) {
      try {
        await this.bridge.cancelPairing(current.id);
      } catch {
        // Expiring locally is enough if the session already ended.
      }
    }
    if (this.devicesOpen) this.renderModalHost();
  }

  async copyPairingLink(): Promise<void> {
    if (!this.pairing) return;
    try {
      await navigator.clipboard.writeText(this.pairing.payload);
      this.toast("success", "Pairing link copied. It works once and expires in two minutes.");
    } catch {
      this.toast("warn", "Clipboard access is not available. Show the QR code on your iPhone instead.");
    }
  }

  async refreshConnectDevices(): Promise<void> {
    if (this.connectLoading) return;
    this.connectLoading = true;
    this.connectError = null;
    if (this.devicesOpen) this.renderModalHost();
    try {
      const res = await this.bridge.connectDevices();
      this.connectDevices = res.devices;
    } catch (error) {
      this.connectError = normalizeError(error).message;
    } finally {
      this.connectLoading = false;
      if (this.devicesOpen) this.renderModalHost();
      else if (this.settingsOpen && this.settingsTab === "playback") {
        const select = document.getElementById("set-connect") as HTMLSelectElement | null;
        if (select) {
          // Refresh the options without disturbing the rest of the modal.
          const current = this.settings.playback.default_connect_device_id ?? "";
          select.innerHTML = `<option value="">Ask every time</option>${this.connectDevices.map((d) => `<option value="${d.id.replaceAll('"', "&quot;")}" ${d.id === current ? "selected" : ""}>${d.name.replaceAll("&", "&amp;").replaceAll("<", "&lt;")}</option>`).join("")}`;
        }
      }
    }
  }

  async handoffTo(deviceId: string): Promise<void> {
    if (this.handoffBusyId) return;
    this.handoffBusyId = deviceId;
    if (this.devicesOpen) this.renderModalHost();
    try {
      await this.bridge.handoff(deviceId, true);
      this.connectDevices = this.connectDevices.map((d) => ({ ...d, is_active: d.id === deviceId }));
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    } finally {
      this.handoffBusyId = null;
      await this.refreshConnectDevices();
      if (this.devicesOpen) this.renderModalHost();
    }
  }

  private syncPairingClaimed(devices: DeviceSummary[]): void {
    const claimed = this.pairingClaimed;
    if (claimed && !devices.some((d) => d.id === claimed.id)) {
      this.pairingClaimed = null;
    }
  }

  async unlinkDevice(id: string): Promise<void> {
    // Devices keep separate sign-ins. This action only signs out this PC when
    // its own row is chosen; never fall back to signing out this PC for a
    // missing or different device id.
    const dev = this.devices.find((d) => d.id === id);
    const isCurrent = dev
      ? dev.is_current || dev.id === this.localDeviceId
      : id === this.auth.device?.id;
    if (!isCurrent) return;
    await this.logout();
  }

  async checkForUpdates(manual = true): Promise<void> {
    if (this.updateChecking || this.updateInstalling) return;
    this.updateChecking = true;
    if (this.settingsOpen && this.settingsTab === "account") this.renderModalHost();
    try {
      const info = await this.bridge.updateCheck();
      this.updateInfo = info;
      if (manual) {
        if (info.available) {
          this.toast("info", `Harmonia ${info.version ?? "update"} is available.`);
        } else {
          this.toast("success", "Harmonia is up to date.");
        }
      }
    } catch (error) {
      if (manual) this.toast("error", normalizeError(error).message);
    } finally {
      this.updateChecking = false;
      if (this.settingsOpen && this.settingsTab === "account") this.renderModalHost();
    }
  }

  async installUpdate(): Promise<void> {
    if (this.updateInstalling || this.updateChecking) return;
    this.updateInstalling = true;
    if (this.settingsOpen && this.settingsTab === "account") this.renderModalHost();
    try {
      this.toast("info", `Installing Harmonia ${this.updateInfo?.version ?? "update"}…`);
      await this.bridge.updateInstall();
      if (this.settingsOpen && this.settingsTab === "account") this.renderModalHost();
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    } finally {
      this.updateInstalling = false;
      if (this.settingsOpen && this.settingsTab === "account") this.renderModalHost();
    }
  }

  // -------------------------------------------------------------- soloist

  async pickSoloistBinary(): Promise<void> {
    try {
      const picked = await this.bridge.pickSoloistBinary();
      if (picked) {
        const input = document.getElementById("soloist-path") as HTMLInputElement | null;
        if (input) {
          input.value = picked;
          input.focus();
        }
      }
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    }
  }

  async startSoloist(): Promise<void> {
    try {
      const s = await this.bridge.startSoloist();
      this.soloist = s;
      if (this.settingsOpen) this.renderModalHost();
      if (s.state === "running") this.toast("success", "Soloist is running on this PC.");
      else if (s.state === "error" || s.state === "not_configured") this.toast("warn", s.message ?? "Soloist could not start. Check the setup below.");
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    }
  }

  async stopSoloist(): Promise<void> {
    try {
      this.soloist = await this.bridge.stopSoloist();
      if (this.settingsOpen) this.renderModalHost();
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    }
  }

  async openExternal(url: string): Promise<void> {
    try {
      await this.bridge.openExternal(url);
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    }
  }

  // ------------------------------------------------------------------ auth

  private async submitSignin(form: HTMLFormElement): Promise<void> {
    const urlInput = form.querySelector<HTMLInputElement>("#signin-url");
    const raw = urlInput?.value ?? "";
    const url = normalizeBackendUrl(raw);
    if (!url || !/^https?:\/\/[^/\s]+/i.test(url)) {
      this.signinError = "Enter a backend URL such as https://music.example.com or http://127.0.0.1:8787.";
      this.signinUrlDraft = raw;
      this.renderSigninOnly();
      return;
    }
    this.signinUrlDraft = url;
    this.signinError = null;
    this.signingIn = true;
    this.renderSigninOnly();
    try {
      const auth = await this.bridge.saveBackendUrl(url);
      this.auth = { ...this.auth, ...auth };
      const flow: DeviceAuthStart = await this.bridge.startDeviceFlow();
      this.auth = { ...this.auth, flow, connecting: true, error: null };
    } catch (error) {
      this.signinError = normalizeError(error).message;
    } finally {
      this.signingIn = false;
      this.renderSigninOnly();
    }
  }

  async openVerification(): Promise<void> {
    if (this.auth.flow) await this.openExternal(this.auth.flow.verification_url);
  }

  async cancelAuth(): Promise<void> {
    try {
      const auth = await this.bridge.cancelAuth();
      this.auth = { ...this.auth, ...auth, flow: null, connecting: false };
    } catch (error) {
      this.signinError = normalizeError(error).message;
    }
    this.renderSigninOnly();
  }

  async copySigninCode(): Promise<void> {
    const code = this.auth.flow?.user_code;
    if (!code) return;
    try {
      await navigator.clipboard.writeText(code);
      this.signinCodeCopied = true;
      this.toast("success", "Code copied.");
    } catch {
      this.toast("warn", "Clipboard access is not available. Select and copy the code.");
    }
  }

  async logout(): Promise<void> {
    this.accountMenuOpen = false;
    this.confirmState = null;
    try {
      const auth = await this.bridge.logout();
      this.handleAuthChanged(auth);
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    }
  }

  // --------------------------------------------------------------- playlists

  async submitCreatePlaylist(form: HTMLFormElement): Promise<void> {
    if (this.createPlaylistBusy) return;
    const name = (form.querySelector<HTMLInputElement>("#cp-name")?.value ?? "").trim();
    const desc = (form.querySelector<HTMLTextAreaElement>("#cp-desc")?.value ?? "").trim();
    const isPublic = Boolean(form.querySelector<HTMLInputElement>("#cp-public")?.checked);
    if (!name) {
      this.createPlaylistError = "Give the playlist a name.";
      this.renderModalHost();
      window.setTimeout(() => (document.getElementById("cp-name") as HTMLInputElement | null)?.focus(), 20);
      return;
    }
    this.createPlaylistBusy = true;
    this.createPlaylistError = null;
    this.renderModalHost();
    const forTrack = this.createPlaylistForTrack;
    try {
      const playlist = await this.bridge.playlistCreate({ name, description: desc || null, public: isPublic });
      if (forTrack) {
        try {
          await this.bridge.playlistAddItems(playlist.id, [forTrack], null);
        } catch (error) {
          this.toast("warn", `Playlist created, but the song could not be added: ${normalizeError(error).message}`);
        }
      }
      this.createPlaylistOpen = false;
      this.createPlaylistForTrack = null;
      this.createPlaylistBusy = false;
      this.libraryStale = true;
      this.toast("success", forTrack ? `Created “${playlist.name}” and added the song.` : `Created “${playlist.name}”.`);
      this.playlistDetails[playlist.id] = {
        playlist,
        tracks: [],
        items_available: true,
        next_offset: null,
      };
      this.navigate({ name: "playlist", id: playlist.id });
      void this.loadLibrary(true);
    } catch (error) {
      this.createPlaylistBusy = false;
      this.createPlaylistError = normalizeError(error).message;
      this.renderModalHost();
    }
  }

  private markPlaylistChanged(playlistId: string): void {
    this.libraryStale = true;
    const detail = this.playlistDetails[playlistId];
    if (detail) {
      const lib = this.library;
      if (lib) {
        const p = lib.playlists.find((x) => x.id === playlistId);
        if (p) p.track_count = detail.tracks.length;
      }
      this.playlistState[playlistId] = { loading: false, error: null };
    }
  }

  async addTrackToPlaylist(playlistId: string, uri: string, stayInAddTracks = false): Promise<void> {
    const detail = this.playlistDetails[playlistId];
    const track = this.findTrack(uri);
    if (!detail || !track) {
      this.toast("error", "That song is not available right now.");
      return;
    }
    if (stayInAddTracks) {
      if (this.addTrackBusyUri) return;
      this.addTrackBusyUri = uri;
      this.renderModalHost();
    } else {
      if (this.addToPlaylistBusy) return;
      this.addToPlaylistBusy = playlistId;
      this.renderModalHost();
    }
    try {
      await this.bridge.playlistAddItems(playlistId, [uri], null);
      const target = this.playlistDetails[playlistId];
      if (target) {
        target.tracks = [...target.tracks, track];
        target.playlist = { ...target.playlist, track_count: target.playlist.track_count + 1 };
      }
      this.markPlaylistChanged(playlistId);
      if (stayInAddTracks) {
        this.addTrackBusyUri = null;
        if (this.page.name === "playlist" && this.page.id === playlistId) this.renderContent();
        this.renderModalHost();
        this.toast("success", `Added “${track.title}”.`);
      } else {
        this.addToPlaylistBusy = null;
        const name = detail.playlist.name;
        this.addToPlaylistTrack = null;
        this.renderModalHost();
        if (this.page.name === "playlist" && this.page.id === playlistId) this.renderContent();
        this.toast("success", `Added to ${name}.`);
      }
    } catch (error) {
      this.addTrackBusyUri = null;
      this.addToPlaylistBusy = null;
      this.renderModalHost();
      this.toast("error", normalizeError(error).message);
    }
  }

  async removeFromPlaylist(playlistId: string, uri: string, index: number): Promise<void> {
    const detail = this.playlistDetails[playlistId];
    if (!detail) return;
    const prev = structuredClone(detail);
    const track = detail.tracks[index];
    detail.tracks = detail.tracks.filter((_, i) => i !== index);
    detail.playlist = { ...detail.playlist, track_count: Math.max(0, detail.tracks.length) };
    this.markPlaylistChanged(playlistId);
    if (this.page.name === "playlist" && this.page.id === playlistId) this.renderContent();
    try {
      await this.bridge.playlistRemoveItems(playlistId, [uri], null);
      this.toast("success", `Removed “${track?.title ?? "song"}” from ${prev.playlist.name}.`);
    } catch (error) {
      this.playlistDetails[playlistId] = prev;
      if (this.page.name === "playlist" && this.page.id === playlistId) this.renderContent();
      this.toast("error", normalizeError(error).message);
    }
  }

  async movePlaylistItem(playlistId: string, index: number, dir: -1 | 1): Promise<void> {
    const detail = this.playlistDetails[playlistId];
    if (!detail) return;
    const target = index + dir;
    if (index < 0 || index >= detail.tracks.length || target < 0 || target >= detail.tracks.length) return;
    const prev = [...detail.tracks];
    const next = [...detail.tracks];
    [next[index], next[target]] = [next[target], next[index]];
    detail.tracks = next;
    if (this.page.name === "playlist" && this.page.id === playlistId) this.renderContent();
    const insertBefore = dir < 0 ? index - 1 : index + 2;
    try {
      await this.bridge.playlistReorderItems(playlistId, { range_start: index, insert_before: insertBefore, range_length: 1, snapshot_id: null });
      this.libraryStale = true;
    } catch (error) {
      detail.tracks = prev;
      if (this.page.name === "playlist" && this.page.id === playlistId) this.renderContent();
      this.toast("error", normalizeError(error).message);
    }
  }

  // --------------------------------------------------------------- menu builds

  openTrackMenu(uri: string, playlistId: string, rowIndex: number, event: MouseEvent): void {
    const track = this.findTrack(uri);
    if (!track) return;
    const saved = this.isSaved(uri);
    const items: ContextMenuItem[] = [
      { label: "Play next", icon: "listPlus", action: () => void this.addToQueue(uri) },
      { label: "Add to playlist", icon: "plus", action: () => this.openAddToPlaylist(track) },
      { label: "Go to album", icon: "disc", action: () => this.navigate({ name: "album", id: track.album.id }) },
    ];
    const firstArtist = track.artists[0];
    if (firstArtist?.id) {
      items.push({ label: "Go to artist", icon: "user", action: () => this.navigate({ name: "artist", id: firstArtist.id }) });
    }
    items.push({
      label: saved ? "Remove from Liked songs" : "Save to Liked songs",
      icon: saved ? "heartFilled" : "heart",
      action: () => void this.toggleSaved(uri),
    });
    const detail = playlistId ? this.playlistDetails[playlistId] : undefined;
    if (playlistId && detail?.playlist.owned && rowIndex >= 0) {
      const len = detail.tracks.length;
      items.push({ label: "Move up", icon: "arrowUp", disabled: rowIndex <= 0, action: () => void this.movePlaylistItem(playlistId, rowIndex, -1) });
      items.push({ label: "Move down", icon: "arrowDown", disabled: rowIndex >= len - 1, action: () => void this.movePlaylistItem(playlistId, rowIndex, 1) });
      items.push({ label: "Remove from this playlist", icon: "minus", danger: true, action: () => void this.removeFromPlaylist(playlistId, uri, rowIndex) });
    }
    this.accountMenuOpen = false;
    this.contextMenu = { x: event.clientX || 120, y: event.clientY || 160, title: track.title, items };
    this.renderMenuHost();
  }

  // ------------------------------------------------------------- event wiring

  private bindGlobalEvents(): void {
    document.addEventListener("click", this.onDocumentClick);
    document.addEventListener("submit", this.onDocumentSubmit);
    document.addEventListener("input", this.onDocumentInput);
    document.addEventListener("change", this.onDocumentChange);
    document.addEventListener("keydown", this.onDocumentKeyDown);
    document.addEventListener("visibilitychange", () => this.syncVisualizers());
    document.addEventListener(
      "error",
      (event) => {
        const target = event.target;
        if (target instanceof HTMLImageElement) {
          target.closest("[data-cover]")?.classList.add("is-missing");
        }
      },
      true,
    );
    window.addEventListener(
      "resize",
      debounce(() => {
        if (window.innerWidth >= 900 && this.railMobileOpen) {
          this.railMobileOpen = false;
          this.updateWorkspaceClasses();
        }
        if (window.innerWidth < 900 && this.stageVisible) {
          this.stageVisible = false;
          this.updateWorkspaceClasses();
        }
        if (this.workspaceMounted()) {
          this.renderTopbar();
          this.syncVisualizers();
        }
      }, 120),
    );
  }

  private onDocumentClick = (event: MouseEvent): void => {
    const target = event.target as HTMLElement | null;
    if (!target) return;
    const menuBtn = target.closest<HTMLElement>("[data-menu-index]");
    if (menuBtn && menuBtn.closest(".context-menu")) {
      event.preventDefault();
      const idx = Number(menuBtn.dataset.menuIndex);
      const item = this.contextMenu?.items[idx];
      this.contextMenu = null;
      this.renderMenuHost();
      item?.action();
      return;
    }
    const el = target.closest<HTMLElement>("[data-action]");
    if (el) {
      if (el.hasAttribute("disabled")) return;
      const action = el.dataset.action ?? "";
      if (action) {
        event.preventDefault();
        void this.handleAction(action, el, event);
      }
      return;
    }
    if (this.contextMenu || this.accountMenuOpen) this.closeMenus();
  };

  private onDocumentSubmit = (event: SubmitEvent): void => {
    const form = event.target;
    if (!(form instanceof HTMLFormElement)) return;
    event.preventDefault();
    const kind = form.dataset.form;
    if (kind === "signin") void this.submitSignin(form);
    else if (kind === "create-playlist") void this.submitCreatePlaylist(form);
    else if (kind === "soloist") void this.submitSoloist(form);
  };

  private async submitSoloist(form: HTMLFormElement): Promise<void> {
    if (this.soloistSaving) return;
    const path = (form.querySelector<HTMLInputElement>("#soloist-path")?.value ?? "").trim();
    const key = (form.querySelector<HTMLInputElement>("#soloist-key")?.value ?? "").trim();
    const name = (form.querySelector<HTMLInputElement>("#soloist-name")?.value ?? "").trim();
    this.soloistSaving = true;
    this.renderModalHost();
    try {
      const input: SoloistConfigInput = {
        binary_path: path || null,
        device_name: name || null,
        auto_launch: this.settings.playback.launch_soloist_on_start,
      };
      if (key) input.api_key = key;
      const status = await this.bridge.configureSoloist(input);
      this.soloist = status;
      this.toast("success", status.message ?? "Soloist setup saved.");
    } catch (error) {
      this.toast("error", normalizeError(error).message);
    } finally {
      this.soloistSaving = false;
      if (this.settingsOpen) this.renderModalHost();
    }
  }

  private onDocumentInput = (event: Event): void => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement)) return;
    const inputKind = target.dataset.input;
    if (inputKind === "global-search") {
      this.onSearchInput(target.value);
      return;
    }
    if (inputKind === "add-tracks-filter") {
      this.addTrackFilter = target.value;
      this.renderModalHost();
      const fresh = document.getElementById("add-tracks-filter") as HTMLInputElement | null;
      if (fresh) {
        fresh.focus();
        const len = fresh.value.length;
        fresh.setSelectionRange(len, len);
      }
      return;
    }
    const slider = target.dataset.slider;
    if (!slider) return;
    const value = Number(target.value);
    if (slider === "seek") {
      this.seeking = true;
      const dur = this.playback?.track?.duration_ms ?? 0;
      const pct = dur > 0 ? clamp((value / dur) * 100, 0, 100) : 0;
      target.style.setProperty("--fill", `${pct.toFixed(2)}%`);
      document.querySelectorAll<HTMLElement>('[data-el="elapsed"]').forEach((el) => (el.textContent = this.fmt(value)));
      target.setAttribute("aria-valuetext", `${this.fmt(value)} of ${this.fmt(dur)}`);
    } else if (slider === "volume") {
      const pct = clamp(value, 0, 100);
      target.style.setProperty("--fill", `${pct}%`);
      target.setAttribute("aria-valuetext", `${pct} percent`);
    } else if (slider === "sensitivity" || slider === "smoothing") {
      const patch: Partial<HarmoniaSettings["visualizer"]> = slider === "sensitivity" ? { sensitivity: value } : { smoothing: value };
      this.settings.visualizer = { ...this.settings.visualizer, ...patch };
      this.applyVisualizerConfig();
      const norm = slider === "sensitivity" ? (value - 0.5) / 1.5 : value / 0.95;
      target.style.setProperty("--fill", `${clamp(norm * 100, 0, 100).toFixed(1)}%`);
      const out = document.querySelector<HTMLOutputElement>(`[data-el="${slider}-out"]`);
      if (out) out.textContent = slider === "sensitivity" ? `${value.toFixed(2)}×` : value.toFixed(2);
      this.schedulePersistSettings();
    }
  };

  private onDocumentChange = (event: Event): void => {
    const target = event.target;
    if (target instanceof HTMLInputElement) {
      const slider = target.dataset.slider;
      if (slider === "seek") {
        this.seeking = false;
        void this.seekTo(Number(target.value));
        return;
      }
      if (slider === "volume") {
        void this.setVolume(Number(target.value));
        return;
      }
      if (slider === "sensitivity" || slider === "smoothing") {
        void this.persistSettings();
        this.refreshVisualizerUi();
        return;
      }
      if (target.dataset.setting) {
        void this.setSetting(target.dataset.setting, target.type === "checkbox" ? target.checked : target.value);
        if (target.dataset.setting === "mirror" && this.settingsOpen && this.settingsTab === "visualizer") this.renderModalHost();
        return;
      }
    }
    if (target instanceof HTMLSelectElement && target.dataset.select === "playback-device") {
      void this.choosePlaybackDevice(target.value);
      return;
    }
    if (target instanceof HTMLSelectElement && target.dataset.setting) {
      void this.setSetting(target.dataset.setting, target.value);
    }
  };

  private onDocumentKeyDown = (event: KeyboardEvent): void => {
    const editable = targetIsEditable(event.target);
    const mod = event.ctrlKey || event.metaKey;
    if (mod && event.key.toLowerCase() === "k" && this.auth?.signed_in) {
      event.preventDefault();
      this.focusSearch();
      return;
    }
    if (event.key === "Escape") {
      if (this.contextMenu || this.accountMenuOpen) {
        this.closeMenus();
        return;
      }
      if (this.confirmState) {
        this.confirmState = null;
        this.renderModalHost();
        return;
      }
      if (this.addTracksPlaylistId) {
        this.addTracksPlaylistId = null;
        this.renderModalHost();
        return;
      }
      if (this.addToPlaylistTrack) {
        this.addToPlaylistTrack = null;
        this.renderModalHost();
        return;
      }
      if (this.createPlaylistOpen) {
        this.createPlaylistOpen = false;
        this.createPlaylistForTrack = null;
        this.renderModalHost();
        return;
      }
      if (this.settingsOpen) {
        this.settingsOpen = false;
        this.renderModalHost();
        return;
      }
      if (this.devicesOpen) {
        this.devicesOpen = false;
        if (this.pairing) void this.cancelPairing();
        this.renderModalHost();
        return;
      }
      if (this.queueOpen) {
        this.queueOpen = false;
        this.renderQueueHost();
        return;
      }
      if (this.lyricsOpen && !this.stageExpanded) {
        this.toggleLyrics();
        return;
      }
      if (this.stageExpanded) {
        this.closeStageOverlay();
        return;
      }
      if (this.railMobileOpen) {
        this.railMobileOpen = false;
        this.updateWorkspaceClasses();
        return;
      }
      return;
    }
    if (editable || !this.auth?.signed_in) return;
    if (event.key === "/" && !mod && !event.altKey) {
      event.preventDefault();
      this.focusSearch();
      return;
    }
    if (mod || event.altKey) return;
    if (this.settingsOpen || this.devicesOpen || this.createPlaylistOpen || this.addToPlaylistTrack || this.addTracksPlaylistId || this.confirmState) return;
    switch (event.key.toLowerCase()) {
      case " ":
        event.preventDefault();
        void this.togglePlay();
        break;
      case "arrowleft":
        event.preventDefault();
        void this.seekBy(-(event.shiftKey ? this.settings.playback.seek_step_ms : 5000));
        break;
      case "arrowright":
        event.preventDefault();
        void this.seekBy(event.shiftKey ? this.settings.playback.seek_step_ms : 5000);
        break;
      case "arrowup":
        event.preventDefault();
        void this.volumeBy(this.settings.playback.volume_step);
        break;
      case "arrowdown":
        event.preventDefault();
        void this.volumeBy(-this.settings.playback.volume_step);
        break;
      case "m":
        void this.toggleMute();
        break;
      case "s":
        void this.toggleShuffle();
        break;
      case "r":
        void this.cycleRepeat();
        break;
      case "q":
        this.openQueue();
        break;
      case "f": {
        const track = this.playback?.track;
        if (track) void this.toggleSaved(track.uri);
        break;
      }
      case "v":
        this.toggleStage();
        break;
      case "l":
        this.toggleLyrics();
        break;
      default:
        break;
    }
  };

  toggleStage(): void {
    if (window.innerWidth < 900) {
      if (this.stageExpanded) this.closeStageOverlay();
      else this.openStageOverlay();
      return;
    }
    if (this.stageVisible) {
      this.stageVisible = false;
      this.updateWorkspaceClasses();
      updateStage(this);
      this.renderDock();
      this.syncVisualizers();
    } else {
      this.stageExpanded = false;
      this.stageVisible = true;
      this.updateWorkspaceClasses();
      updateStage(this);
      this.renderDock();
      this.syncVisualizers();
    }
  }

  // ---------------------------------------------------------------- actions

  private async handleAction(action: string, el: HTMLElement, event: MouseEvent): Promise<void> {
    const ds = el.dataset;
    switch (action) {
      case "nav:home":
        this.navigate({ name: "home" });
        break;
      case "nav:search": {
        if (this.page.name === "search") {
          this.searchInputValue = "";
          const input = document.getElementById("global-search") as HTMLInputElement | null;
          if (input) input.value = "";
          const page = this.page;
          page.query = "";
          page.tab = "all";
          this.searchResults = null;
          this.searchLoading = false;
          this.searchError = null;
          this.searchSeq += 1;
          this.renderContent();
          this.focusSearch();
        } else {
          this.navigate({ name: "search", query: "", tab: "all" });
          window.setTimeout(() => this.focusSearch(), 20);
        }
        break;
      }
      case "nav:library":
        this.navigate({ name: "library", tab: (ds.tab as LibraryTab) ?? "playlists" }, { replace: this.page.name === "library" });
        break;
      case "nav:liked":
        this.navigate({ name: "liked" });
        break;
      case "nav:devices":
        this.openDevices();
        break;
      case "nav:history":
      case "open:history":
        this.navigate({ name: "history" });
        break;
      case "nav:settings":
      case "open:settings":
        this.openSettings("playback");
        break;
      case "nav:back":
        this.goBack();
        break;
      case "nav:forward":
        this.goForward();
        break;
      case "open:playlist":
        if (ds.id) this.navigate({ name: "playlist", id: ds.id });
        break;
      case "open:album":
        if (ds.id) this.navigate({ name: "album", id: ds.id });
        break;
      case "open:artist":
        if (ds.id) this.navigate({ name: "artist", id: ds.id });
        break;
      case "open:context": {
        const uri = ds.uri ?? "";
        const kind = ds.kind ?? (uri.split(":")[1] ?? "");
        const id = uri.split(":").slice(2).join(":");
        if (kind === "playlist" && id) this.navigate({ name: "playlist", id });
        else if (kind === "album" && id) this.navigate({ name: "album", id });
        break;
      }
      case "account:menu":
        this.openAccountMenu();
        break;
      case "toggle:rail":
        await this.setSetting("rail_collapsed", !this.settings.appearance.rail_collapsed);
        break;
      case "toggle:rail-mobile":
        this.railMobileOpen = !this.railMobileOpen;
        this.updateWorkspaceClasses();
        break;
      case "close:rail-mobile":
        this.railMobileOpen = false;
        this.updateWorkspaceClasses();
        break;
      case "toggle:stage":
      case "player:visualizer":
        this.toggleStage();
        break;
      case "stage:expand":
      case "player:expand":
        this.openStageOverlay();
        break;
      case "stage:close":
        this.closeStageOverlay();
        break;
      case "close:account-menu":
      case "close:context-menu":
        this.closeMenus();
        break;
      case "play:pause":
        await this.togglePlay();
        break;
      case "play:track":
      case "queue:play-track":
        if (ds.uri) await this.playTrack(ds.uri);
        break;
      case "play:context":
        if (ds.uri) await this.playContext(ds.uri, false);
        break;
      case "play:shuffle-context":
        if (ds.uri) await this.playContext(ds.uri, true);
        break;
      case "play:liked":
        await this.playLiked(ds.shuffle === "true");
        break;
      case "player:next":
        await this.playerNext();
        break;
      case "player:prev":
        await this.playerPrevious();
        break;
      case "player:shuffle":
        await this.toggleShuffle();
        break;
      case "player:repeat":
        await this.cycleRepeat();
        break;
      case "player:mute":
        await this.toggleMute();
        break;
      case "player:queue":
        this.openQueue();
        break;
      case "sync:toggle":
        await this.toggleSync();
        break;
      case "sync:device":
        if (ds.id) await this.choosePlaybackDevice(ds.id);
        break;
      case "toggle:lyrics":
        this.toggleLyrics();
        break;
      case "lyrics:close":
        if (this.lyricsOpen) this.toggleLyrics();
        break;
      case "lyrics:retry":
        this.retryLyrics();
        break;
      case "lyrics:seek":
        if (ds.time) await this.seekTo(Number(ds.time));
        break;
      case "toggle:saved":
        if (ds.uri) await this.toggleSaved(ds.uri);
        break;
      case "search:tab": {
        const page = this.page;
        if (page.name === "search") {
          page.tab = (ds.tab as SearchTab) ?? "all";
          this.renderContent();
        }
        break;
      }
      case "search:more":
        this.loadMoreSearch();
        break;
      case "library:tab": {
        const tab = (ds.tab as LibraryTab) ?? "playlists";
        if (this.page.name === "library") {
          this.navigate({ name: "library", tab }, { replace: true });
        } else {
          this.navigate({ name: "library", tab });
        }
        break;
      }
      case "retry:page":
        this.reloadCurrentPage();
        break;
      case "retry:home":
        this.homeState = { ...LOAD_IDLE };
        this.loadHome(true);
        break;
      case "retry:library":
        this.libraryState = { ...LOAD_IDLE };
        this.loadLibrary(true);
        break;
      case "retry:history":
        this.historyState = { ...LOAD_IDLE };
        this.loadHistory(true);
        break;
      case "retry:search": {
        const page = this.page;
        if (page.name === "search") {
          this.searchError = null;
          void this.runSearch(page.query, false);
        }
        break;
      }
      case "menu:track":
        if (ds.uri) {
          event.stopPropagation();
          this.openTrackMenu(ds.uri, ds.playlist ?? "", Number(ds.rowIndex ?? -1), event);
        }
        break;
      case "playlist:create":
        this.openCreatePlaylist(null);
        break;
      case "playlist:new-for-track": {
        const track = this.addToPlaylistTrack;
        this.openCreatePlaylist(track?.uri ?? null);
        break;
      }
      case "playlist:add-tracks":
        if (ds.id) this.openAddTracks(ds.id);
        break;
      case "playlist:more":
        if (ds.id) this.loadMorePlaylist(ds.id);
        break;
      case "playlist:add-existing":
        if (ds.playlist && ds.uri) await this.addTrackToPlaylist(ds.playlist, ds.uri, false);
        break;
      case "playlist:add-track":
        if (ds.playlist && ds.uri) await this.addTrackToPlaylist(ds.playlist, ds.uri, true);
        break;
      case "close:create-playlist":
        this.createPlaylistOpen = false;
        this.createPlaylistForTrack = null;
        this.createPlaylistError = null;
        this.renderModalHost();
        break;
      case "close:add-playlist":
        this.addToPlaylistTrack = null;
        this.addToPlaylistBusy = null;
        this.renderModalHost();
        break;
      case "close:add-tracks":
        this.addTracksPlaylistId = null;
        this.addTrackBusyUri = null;
        this.renderModalHost();
        break;
      case "close:settings":
        this.settingsOpen = false;
        this.renderModalHost();
        break;
      case "close:devices":
        this.devicesOpen = false;
        if (this.pairing) void this.cancelPairing();
        this.renderModalHost();
        break;
      case "close:queue":
        this.queueOpen = false;
        this.renderQueueHost();
        break;
      case "settings:tab": {
        const tab = (ds.tab as SettingsTab) ?? "playback";
        this.settingsTab = tab;
        this.renderModalHost();
        if (tab === "playback" && !this.connectDevices.length && !this.connectLoading) this.refreshConnectDevices();
        break;
      }
      case "visualizer:mode":
        if (ds.mode) this.setVisualizer({ mode: ds.mode as VisualizerMode });
        break;
      case "visualizer:palette":
        if (ds.palette) this.setVisualizer({ palette: ds.palette as VisualizerPalette });
        break;
      case "visualizer:mirror":
        this.setVisualizer({ mirror: !this.settings.visualizer.mirror });
        break;
      case "pairing:create":
        await this.startPairing();
        break;
      case "pairing:cancel":
        await this.cancelPairing();
        break;
      case "pairing:copy":
        await this.copyPairingLink();
        break;
      case "connect:refresh":
        await this.refreshConnectDevices();
        break;
      case "handoff":
        if (ds.id) await this.handoffTo(ds.id);
        break;
      case "device:unlink": {
        const id = ds.id ?? "";
        const dev = this.devices.find((d) => d.id === id);
        const isCurrent = dev
          ? dev.is_current || dev.id === this.localDeviceId
          : id === this.auth.device?.id;
        if (!isCurrent) break;
        this.confirm(
          "Sign out this PC?",
          "Playback on this PC will pause and this PC will be signed out. Your iPhone and other devices stay signed in. Pair this PC again to reconnect.",
          "Sign out this PC",
          () => this.logout(),
          { danger: true, cancelLabel: "Keep connected" },
        );
        break;
      }
      case "update:check":
        await this.checkForUpdates(true);
        break;
      case "update:install":
        await this.installUpdate();
        break;
      case "soloist:pick":
        await this.pickSoloistBinary();
        break;
      case "soloist:start":
        await this.startSoloist();
        break;
      case "soloist:stop":
        await this.stopSoloist();
        break;
      case "soloist:docs":
        await this.openExternal(SOLOIST_DOCS);
        break;
      case "history:clear":
        this.confirm("Clear listening history?", "This removes every played entry for this account on all devices. It cannot be undone.", "Clear history", async () => {
          try {
            await this.bridge.historyClear();
            this.historyPage = { entries: [], total: 0 };
            this.historyState = { loading: false, error: null };
            if (this.page.name === "history") this.renderContent();
            this.toast("success", "History cleared.");
          } catch (error) {
            this.toast("error", normalizeError(error).message);
          }
        }, { danger: true, cancelLabel: "Keep history" });
        break;
      case "auth:logout":
        this.confirm("Sign out this PC?", "Playback will pause and this PC will be signed out. Your iPhone and other devices stay signed in. Pair this PC again to reconnect.", "Sign out this PC", () => this.logout(), { danger: true, cancelLabel: "Keep connected" });
        break;
      case "confirm:accept": {
        const cb = this.confirmState?.onConfirm;
        this.confirmState = null;
        this.renderModalHost();
        if (cb) await cb();
        this.renderModalHost();
        break;
      }
      case "confirm:cancel":
        this.confirmState = null;
        this.renderModalHost();
        break;
      case "toast:dismiss":
        if (ds.toastId) this.dismissToast(ds.toastId);
        break;
      case "toast:action": {
        const id = ds.toastId ?? "";
        const cb = this.toastActions.get(id);
        this.dismissToast(id);
        cb?.();
        break;
      }
      case "signin:open":
        await this.openVerification();
        break;
      case "signin:cancel":
        await this.cancelAuth();
        break;
      case "signin:copycode":
        await this.copySigninCode();
        break;
      default:
        break;
    }
  }
}

function targetIsEditable(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

// Re-export types used by UI helper modules.
export type { BridgeErrorShape };
