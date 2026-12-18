// Dev-only browser fixture bridge. Implements the same Bridge interface as the
// Tauri host so every screen can be built and reviewed in a plain browser.
// It is loaded with a dynamic import only when import.meta.env.DEV is true and
// the page is outside Tauri, so production bundles never contain this code.

import type {
  AlbumDetail,
  AlbumSummary,
  ArtistDetail,
  AuthState,
  Bootstrap,
  Bridge,
  CommandOutcome,
  ConnectDevicesResponse,
  CreatePlaylistInput,
  DeviceAuthStart,
  DeviceSummary,
  HarmoniaEventName,
  HarmoniaSettings,
  HistoryPage,
  HomeFeed,
  LibrarySnapshot,
  LyricsLine,
  LyricsRequest,
  LyricsResult,
  PairingSession,
  PlaybackSnapshot,
  PlayerCommand,
  PlaylistDetail,
  PlaylistSummary,
  QueueEntry,
  ReorderPlaylistItemsRequest,
  SavedItemsResponse,
  SearchInput,
  SearchResults,
  SnapshotIdResponse,
  SoloistConfigInput,
  SoloistStatus,
  SpectrumFrame,
  SyncSettings,
  Track,
  UpdateInfo,
} from "../types";
import { createFixtures, makePseudoQrSvg, type Fixtures } from "./fixtures";
import { normalizeBackendUrl, uid } from "../utils";

const SETTINGS_KEY = "harmonia.dev.settings.v1";
const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
const clone = <T>(value: T): T => structuredClone(value);

function defaultSettings(): HarmoniaSettings {
  return {
    visualizer: { mode: "spectrum", palette: "lantern", sensitivity: 1.0, smoothing: 0.72, mirror: false },
    playback: { default_connect_device_id: "cn-iphone-spotify", launch_soloist_on_start: true, seek_step_ms: 15000, volume_step: 5 },
    appearance: { reduce_motion: false, rail_collapsed: false },
  };
}

function mergeSettings(raw: unknown): HarmoniaSettings {
  const d = defaultSettings();
  if (!raw || typeof raw !== "object") return d;
  const r = raw as Partial<HarmoniaSettings>;
  return {
    visualizer: { ...d.visualizer, ...(r.visualizer ?? {}) },
    playback: { ...d.playback, ...(r.playback ?? {}) },
    appearance: { ...d.appearance, ...(r.appearance ?? {}) },
  };
}

export class FixtureBridge implements Bridge {
  private fx: Fixtures;
  private handlers = new Map<string, Set<(payload: unknown) => void>>();
  private tracksByUri = new Map<string, Track>();
  private details = new Map<string, PlaylistDetail>();
  private playlists: PlaylistSummary[];
  private likedUris: Set<string>;
  private savedAlbumUris: Set<string>;
  private followedArtistUris: Set<string>;
  private snapshot: PlaybackSnapshot;
  private syncEnabled = true;
  private playbackDeviceId: string | null = null;
  private settings: HarmoniaSettings;
  private auth: AuthState;
  private soloist: SoloistStatus;
  private audio = { active: false, capturing: false, backend: "wasapi_loopback" as const, message: null as string | null };
  private revision = 12;
  private tickTimer: number | undefined;
  private frameTimer: number | undefined;
  private flowTimer: number | undefined;
  private pairingTimer: number | undefined;
  private deviceSeq = 1;
  private history: HistoryEntryLike[];

  constructor() {
    this.fx = createFixtures();
    for (const t of this.fx.tracks) this.tracksByUri.set(t.uri, t);
    for (const [id, detail] of this.fx.playlistDetails) this.details.set(id, clone(detail));
    this.playlists = clone(this.fx.playlists);
    this.likedUris = new Set(this.fx.likedTrackUris);
    this.savedAlbumUris = new Set(this.fx.savedAlbumUris);
    this.followedArtistUris = new Set(this.fx.followedArtistUris);
    this.history = this.fx.history.map((h) => ({
      ...h,
      track: clone(h.track),
      owner_device_id: h.owner_device_id ?? null,
      owner_device_name: h.owner_device_name ?? null,
    }));

    try {
      const raw = localStorage.getItem(SETTINGS_KEY);
      this.settings = raw ? mergeSettings(JSON.parse(raw)) : clone(this.fx.settings);
    } catch {
      this.settings = clone(this.fx.settings);
    }

    this.playbackDeviceId = this.fx.localDeviceId;
    const first = this.track("spotify:track:t-velvet-static");
    const context = {
      uri: "spotify:playlist:pl-late-ferry",
      kind: "playlist",
      title: "Late Ferry",
      cover_url: "/covers/mix-late-ferry.svg",
    };
    this.snapshot = {
      owner_device_id: this.fx.localDeviceId,
      owner_device_name: this.fx.localDeviceName,
      source: "soloist",
      status: "playing",
      track: clone(first),
      context,
      position: { position_ms: 84_000, timestamp_ms: Date.now(), speed: 1 },
      volume: 72,
      shuffle: false,
      repeat: "off",
      queue: {
        upcoming: this.fx.initialQueueUpcoming.map((uri, i) => ({
          uid: `ctx-${i}`,
          source: "context",
          track: clone(this.track(uri)),
        })),
        previous: this.fx.initialQueuePrevious.map((uri, i) => ({
          uid: `prev-${i}`,
          source: "context",
          track: clone(this.track(uri)),
        })),
      },
      updated_at: Date.now(),
      revision: this.revision,
    };

    this.auth = {
      signed_in: true,
      account: clone(this.fx.account),
      spotify: clone(this.fx.spotify),
      device: clone(this.fx.devices[0]),
      backend_url: "http://127.0.0.1:8787",
      connecting: false,
      flow: null,
      error: null,
    };
    this.soloist = clone(this.fx.soloist);

    this.tickTimer = window.setInterval(() => this.playbackTick(), 1000);
    window.addEventListener("beforeunload", () => {
      if (this.tickTimer) window.clearInterval(this.tickTimer);
      if (this.frameTimer) window.clearInterval(this.frameTimer);
    });
  }

  // ------------------------------------------------------------------ events

  async on<T>(event: HarmoniaEventName, handler: (payload: T) => void): Promise<() => void> {
    let set = this.handlers.get(event);
    const first = !set;
    if (!set) {
      set = new Set();
      this.handlers.set(event, set);
    }
    set.add(handler as (payload: unknown) => void);
    if (first && event === "devices://changed") {
      window.setTimeout(() => {
        if (set?.has(handler as (payload: unknown) => void)) (handler as (payload: unknown) => void)(clone(this.devices()));
      }, 0);
    }
    return () => {
      set?.delete(handler as (payload: unknown) => void);
    };
  }

  private emit<T>(event: HarmoniaEventName, payload: T): void {
    const set = this.handlers.get(event);
    if (!set) return;
    for (const handler of set) {
      try {
        handler(clone(payload));
      } catch (error) {
        console.error(`[fixture] handler for ${event} failed`, error);
      }
    }
  }

  // ------------------------------------------------------------- playback

  private track(uri: string): Track {
    const found = this.tracksByUri.get(uri);
    if (found) return found;
    const first = this.fx.tracks[0];
    return first;
  }

  private playbackTick(): void {
    if (this.snapshot.status !== "playing" || !this.snapshot.track) return;
    const now = Date.now();
    const prev = this.snapshot.position;
    const elapsed = Math.max(0, now - prev.timestamp_ms);
    const duration = this.snapshot.track.duration_ms;
    const position = prev.position_ms + Math.round(elapsed * Math.max(0, prev.speed));
    if (position >= duration) {
      if (this.snapshot.repeat === "track") {
        this.snapshot.position = { position_ms: 0, timestamp_ms: now, speed: 1 };
        this.publish();
      } else if (!this.advance(false)) {
        this.snapshot.position = { position_ms: duration, timestamp_ms: now, speed: 0 };
        this.snapshot.status = "paused";
        this.publish();
      }
      return;
    }
    this.snapshot.position = { position_ms: position, timestamp_ms: now, speed: 1 };
    this.publish();
  }

  private contextTracks(contextUri: string | null | undefined): Track[] {
    if (!contextUri) return [];
    if (contextUri.startsWith("spotify:playlist:")) {
      const id = contextUri.slice("spotify:playlist:".length);
      const d = this.details.get(id);
      if (d && d.tracks.length) return d.tracks;
      return this.fx.tracks.slice(0, 6);
    }
    if (contextUri.startsWith("spotify:album:")) {
      const albumId = contextUri.slice("spotify:album:".length);
      return this.fx.tracks.filter((t) => t.album.id === albumId);
    }
    return [];
  }

  private queueEntries(tracks: Track[], startIndex: number, limit = 8): QueueEntry[] {
    const out: QueueEntry[] = [];
    for (let i = 0; i < limit && i < tracks.length; i++) {
      const t = tracks[(startIndex + i) % tracks.length];
      out.push({ uid: `ctx-${t.id}-${i}`, source: "context", track: clone(t) });
    }
    return out;
  }

  private startTrack(track: Track, contextUri: string | null, status: "playing" | "paused" = "playing"): void {
    const now = Date.now();
    const old = this.snapshot.track;
    if (old) {
      this.snapshot.queue.previous = [
        { uid: `played-${old.id}-${now}`, source: "context", track: clone(old) },
        ...this.snapshot.queue.previous,
      ].slice(0, 20);
    }
    const queued = contextUri ? [] : this.snapshot.queue.upcoming.filter((e) => e.source === "queue");
    if (contextUri) {
      const ctxTracks = this.contextTracks(contextUri);
      const idx = ctxTracks.findIndex((t) => t.uri === track.uri);
      const upcoming = idx >= 0 ? this.queueEntries(ctxTracks, idx + 1) : [];
      // Keep manually queued tracks first.
      const manual = this.snapshot.queue.upcoming.filter((e) => e.source === "queue");
      const orderFirst = manual.filter((e) => e.track.uri === track.uri);
      const restManual = manual.filter((e) => e.track.uri !== track.uri);
      this.snapshot.queue.upcoming = [...restManual, ...upcoming].filter(
        (e) => orderFirst.length === 0 || e.uid !== orderFirst[0]?.uid,
      );
    } else if (queued.length) {
      this.snapshot.queue.upcoming = queued;
    }
    this.snapshot.track = clone(track);
    this.snapshot.position = { position_ms: 0, timestamp_ms: now, speed: status === "playing" ? 1 : 0 };
    this.snapshot.status = status;
    this.addHistory(track);
    this.publish();
  }

  private addHistory(track: Track): void {
    const latest = this.history[0];
    if (latest && latest.track.uri === track.uri && Date.now() - latest.played_at < 30_000) return;
    this.history.unshift({
      id: uid("hist"),
      track: clone(track),
      played_at: Date.now(),
      owner_device_id: this.snapshot.owner_device_id,
      owner_device_name: this.snapshot.owner_device_name,
    });
    this.history = this.history.slice(0, 80);
    this.emit("history://changed", {});
  }

  private advance(manual: boolean): boolean {
    const upcoming = this.snapshot.queue.upcoming;
    let next: Track | null = null;
    if (upcoming.length > 0) {
      const entry = upcoming.shift()!;
      next = entry.track;
    } else if (this.snapshot.context) {
      const ctx = this.contextTracks(this.snapshot.context.uri);
      if (ctx.length > 0) {
        const currentIdx = ctx.findIndex((t) => t.uri === this.snapshot.track?.uri);
        const nextIdx = (currentIdx + 1) % ctx.length;
        next = ctx[nextIdx];
        if (currentIdx === ctx.length - 1) {
          this.snapshot.queue.upcoming = this.queueEntries(ctx, 0, Math.min(ctx.length - 1, 5));
        }
      }
    }
    if (!next) return false;
    if (manual && this.snapshot.status === "paused") {
      // Manual next while paused starts the next track in the fixture.
    }
    const old = this.snapshot.track;
    if (old) {
      this.snapshot.queue.previous = [
        { uid: `played-${old.id}-${Date.now()}`, source: "context", track: clone(old) },
        ...this.snapshot.queue.previous,
      ].slice(0, 20);
      if (old.uri === next.uri) {
        this.snapshot.position = { position_ms: 0, timestamp_ms: Date.now(), speed: 1 };
        this.snapshot.status = "playing";
        this.publish();
        return true;
      }
    }
    this.snapshot.track = clone(next);
    this.snapshot.position = { position_ms: 0, timestamp_ms: Date.now(), speed: 1 };
    this.snapshot.status = "playing";
    this.addHistory(next);
    this.publish();
    return true;
  }

  private publish(): void {
    this.revision += 1;
    this.snapshot.revision = this.revision;
    this.snapshot.updated_at = Date.now();
    this.emit("playback://snapshot", clone(this.snapshot));
  }

  private resolvePlay(uri: string): { track: Track; contextUri: string | null; context?: PlaybackSnapshot["context"] } | null {
    if (uri.startsWith("spotify:track:")) {
      const t = this.tracksByUri.get(uri);
      return t ? { track: t, contextUri: null } : null;
    }
    if (uri.startsWith("spotify:playlist:")) {
      const id = uri.slice("spotify:playlist:".length);
      const summary = this.playlists.find((p) => p.id === id);
      const tracks = this.contextTracks(uri);
      if (!tracks.length) return null;
      return {
        track: tracks[0],
        contextUri: uri,
        context: {
          uri,
          kind: "playlist",
          title: summary?.name ?? "Playlist",
          cover_url: summary?.cover_url ?? null,
        },
      };
    }
    if (uri.startsWith("spotify:album:")) {
      const tracks = this.contextTracks(uri);
      if (!tracks.length) return null;
      const album = this.fx.albums.find((a) => a.uri === uri);
      return {
        track: tracks[0],
        contextUri: uri,
        context: { uri, kind: "album", title: album?.name ?? tracks[0].album.name, cover_url: album?.cover_url ?? null },
      };
    }
    return null;
  }

  private applyCommand(command: PlayerCommand): void {
    const now = Date.now();
    const currentPos = (): number => {
      const p = this.snapshot.position;
      if (this.snapshot.status !== "playing") return p.position_ms;
      return p.position_ms + Math.max(0, now - p.timestamp_ms) * Math.max(0, p.speed);
    };
    switch (command.action) {
      case "play": {
        if (command.uri) {
          const resolved = this.resolvePlay(command.uri);
          if (resolved) {
            if (resolved.context) this.snapshot.context = resolved.context;
            const manual = this.snapshot.queue.upcoming.filter((e) => e.source === "queue");
            this.snapshot.queue.upcoming = manual;
            this.startTrack(resolved.track, resolved.contextUri ?? this.snapshot.context?.uri ?? null);
          }
          return;
        }
        if (!this.snapshot.track) {
          const first = this.fx.tracks[0];
          this.snapshot.context = {
            uri: "spotify:playlist:pl-late-ferry",
            kind: "playlist",
            title: "Late Ferry",
            cover_url: "/covers/mix-late-ferry.svg",
          };
          this.startTrack(first, "spotify:playlist:pl-late-ferry");
          return;
        }
        const pos = currentPos();
        const finished = this.snapshot.track && pos >= this.snapshot.track.duration_ms;
        if (finished) {
          this.snapshot.position = { position_ms: 0, timestamp_ms: now, speed: 1 };
        } else {
          this.snapshot.position = { position_ms: Math.round(pos), timestamp_ms: now, speed: 1 };
        }
        this.snapshot.status = "playing";
        this.publish();
        return;
      }
      case "pause": {
        const pos = currentPos();
        this.snapshot.position = { position_ms: Math.round(pos), timestamp_ms: now, speed: 0 };
        this.snapshot.status = "paused";
        this.publish();
        return;
      }
      case "next":
        this.advance(true);
        return;
      case "previous": {
        const previous = this.snapshot.queue.previous.shift();
        if (previous) {
          const old = this.snapshot.track;
          if (old) {
            this.snapshot.queue.upcoming.unshift({ uid: uid("back"), source: "context", track: clone(old) });
          }
          this.snapshot.track = clone(previous.track);
          this.snapshot.position = { position_ms: 0, timestamp_ms: now, speed: 1 };
          this.snapshot.status = "playing";
          this.addHistory(previous.track);
          this.publish();
          return;
        }
        const pos = currentPos();
        if (pos > 3000) {
          this.snapshot.position = { position_ms: 0, timestamp_ms: now, speed: this.snapshot.status === "playing" ? 1 : 0 };
          this.publish();
        }
        return;
      }
      case "seek": {
        const duration = this.snapshot.track?.duration_ms ?? 0;
        const position = Math.max(0, Math.min(command.position_ms, Math.max(0, duration)));
        this.snapshot.position = { position_ms: position, timestamp_ms: now, speed: this.snapshot.status === "playing" ? 1 : 0 };
        this.publish();
        return;
      }
      case "set_volume":
        this.snapshot.volume = Math.max(0, Math.min(100, Math.round(command.volume)));
        this.publish();
        return;
      case "set_shuffle": {
        this.snapshot.shuffle = command.enabled;
        if (command.enabled) {
          const ctx = this.contextTracks(this.snapshot.context?.uri);
          const current = this.snapshot.track;
          const pool = ctx.filter((t) => !current || t.uri !== current.uri);
          // Deterministic but lively "shuffle": rotate and interleave.
          const rotated = pool.slice(2).concat(pool.slice(0, 2));
          const queued = this.snapshot.queue.upcoming.filter((e) => e.source === "queue");
          this.snapshot.queue.upcoming = [
            ...queued,
            ...rotated.map((t, i) => ({ uid: `shuf-${t.id}-${i}`, source: "context", track: clone(t) })),
          ];
        } else if (this.snapshot.context) {
          const ctx = this.contextTracks(this.snapshot.context.uri);
          const idx = ctx.findIndex((t) => t.uri === this.snapshot.track?.uri);
          const queued = this.snapshot.queue.upcoming.filter((e) => e.source === "queue");
          this.snapshot.queue.upcoming = [
            ...queued,
            ...(idx >= 0 ? this.queueEntries(ctx, idx + 1) : []),
          ];
        }
        this.publish();
        return;
      }
      case "set_repeat":
        this.snapshot.repeat = command.mode;
        this.publish();
        return;
      case "add_to_queue": {
        const t = this.tracksByUri.get(command.uri);
        if (!t) return;
        this.snapshot.queue.upcoming.unshift({ uid: uid("queue"), source: "queue", track: clone(t) });
        this.publish();
        return;
      }
      case "activate":
      case "deactivate":
        this.publish();
        return;
    }
  }

  // ---------------------------------------------------------- bootstrap/auth

  private authState(): AuthState {
    return clone(this.auth);
  }

  private emitAuth(): void {
    this.emit("auth://changed", this.authState());
  }

  private devices(): DeviceSummary[] {
    return clone(this.fx.devices);
  }

  async bootstrap(): Promise<Bootstrap> {
    return {
      version: "0.3.2",
      protocol_version: 1,
      backend_url: this.auth.backend_url,
      auth: this.authState(),
      settings: clone(this.settings),
      soloist: clone(this.soloist),
      audio: clone(this.audio),
      playback: clone(this.snapshot),
      playback_revision: this.snapshot.revision,
      online: this.auth.signed_in,
      local_device_id: this.fx.localDeviceId,
      local_device_name: this.fx.localDeviceName,
      has_saved_backend_url: true,
      sync_enabled: this.syncEnabled,
      playback_device_id: this.playbackDeviceId,
    };
  }

  private syncSettings(): SyncSettings {
    return { sync_enabled: this.syncEnabled, playback_device_id: this.playbackDeviceId };
  }

  async syncSetEnabled(enabled: boolean): Promise<SyncSettings> {
    await this.delay(120);
    this.syncEnabled = enabled;
    if (enabled && !this.playbackDeviceId) this.playbackDeviceId = this.fx.localDeviceId;
    if (!enabled && this.snapshot.owner_device_id !== this.fx.localDeviceId) {
      this.snapshot = {
        ...this.snapshot,
        owner_device_id: this.fx.localDeviceId,
        owner_device_name: this.fx.localDeviceName,
      };
      this.emit("playback://snapshot", clone(this.snapshot));
    }
    this.emit("sync://settings", this.syncSettings());
    return this.syncSettings();
  }

  async syncSetDevice(deviceId: string): Promise<SyncSettings> {
    await this.delay(120);
    const device = this.fx.devices.find((d) => d.id === deviceId);
    if (!device) {
      throw { code: "not_found", message: "That device is not signed in to this account." };
    }
    this.playbackDeviceId = deviceId;
    if (deviceId !== this.fx.localDeviceId) {
      this.snapshot = {
        ...this.snapshot,
        owner_device_id: deviceId,
        owner_device_name: device.name,
        status: "idle",
        track: null,
        context: null,
        position: { position_ms: 0, timestamp_ms: Date.now(), speed: 0 },
        queue: { previous: [], upcoming: [] },
      };
      this.emit("playback://snapshot", clone(this.snapshot));
    } else if (this.snapshot.owner_device_id !== this.fx.localDeviceId) {
      this.snapshot = {
        ...this.snapshot,
        owner_device_id: this.fx.localDeviceId,
        owner_device_name: this.fx.localDeviceName,
      };
      this.emit("playback://snapshot", clone(this.snapshot));
    }
    this.emit("sync://settings", this.syncSettings());
    return this.syncSettings();
  }

  async saveBackendUrl(backendUrl: string): Promise<AuthState> {
    const cleaned = normalizeBackendUrl(backendUrl);
    if (!/^https?:\/\/[^/\s]+/i.test(cleaned)) {
      throw { code: "validation_error", message: "Enter a backend URL such as https://music.example.com." };
    }
    this.auth.backend_url = cleaned;
    this.auth.error = null;
    this.emitAuth();
    return this.authState();
  }

  async startDeviceFlow(): Promise<DeviceAuthStart> {
    const start: DeviceAuthStart = {
      device_code: uid("devcode"),
      user_code: "TIDE-4281",
      verification_url: "https://developer.spotify.com/documentation/web-api",
      expires_in: 600,
      interval: 2,
    };
    this.auth.flow = start;
    this.auth.connecting = true;
    this.auth.error = null;
    this.emitAuth();
    if (this.flowTimer) window.clearTimeout(this.flowTimer);
    this.flowTimer = window.setTimeout(() => {
      this.auth.signed_in = true;
      this.auth.connecting = false;
      this.auth.flow = null;
      this.auth.account = clone(this.fx.account);
      this.auth.spotify = clone(this.fx.spotify);
      this.auth.device = clone(this.fx.devices[0]);
      this.auth.error = null;
      this.emitAuth();
      this.emit("toast://message", { level: "success", message: "Signed in as Alex Mercer." });
    }, 4500);
    return start;
  }

  async cancelAuth(): Promise<AuthState> {
    if (this.flowTimer) {
      window.clearTimeout(this.flowTimer);
      this.flowTimer = undefined;
    }
    this.auth.flow = null;
    this.auth.connecting = false;
    this.emitAuth();
    return this.authState();
  }

  async logout(): Promise<AuthState> {
    if (this.flowTimer) window.clearTimeout(this.flowTimer);
    if (this.pairingTimer) window.clearTimeout(this.pairingTimer);
    this.auth.signed_in = false;
    this.auth.connecting = false;
    this.auth.flow = null;
    this.auth.account = null;
    this.auth.spotify = null;
    this.auth.device = null;
    this.auth.error = null;
    this.emitAuth();
    return this.authState();
  }

  // --------------------------------------------------------------- pairing

  async createPairing(): Promise<PairingSession> {
    const bytes = new Uint8Array(32);
    crypto.getRandomValues(bytes);
    const token = btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
    const payload = `harmonia://pair?v=1&url=${encodeURIComponent(this.auth.backend_url)}&token=${token}`;
    const expiresIn = 120;
    const session: PairingSession = {
      id: uid("pair"),
      payload,
      qr_svg: makePseudoQrSvg(token),
      expires_at: Date.now() + expiresIn * 1000,
      expires_in_secs: expiresIn,
    };
    if (this.pairingTimer) window.clearTimeout(this.pairingTimer);
    this.pairingTimer = window.setTimeout(() => {
      let dev = this.fx.devices.find((d) => d.name === "iPhone 15");
      if (!dev) {
        dev = {
          id: `dev-iphone-${this.deviceSeq++}`,
          name: "iPhone 15",
          platform: "ios",
          online: true,
          is_current: false,
          created_at: Date.now(),
          last_seen_at: Date.now(),
        };
        this.fx.devices.push(dev);
      } else {
        dev.online = true;
        dev.last_seen_at = Date.now();
      }
      this.emit("pairing://claimed", clone(dev));
      this.emit("devices://changed", this.devices());
      this.emit("toast://message", { level: "success", message: "iPhone 15 linked. It can now control this PC." });
    }, 8000);
    return session;
  }

  async cancelPairing(sessionId: string): Promise<void> {
    void sessionId;
    if (this.pairingTimer) {
      window.clearTimeout(this.pairingTimer);
      this.pairingTimer = undefined;
    }
  }

  // --------------------------------------------------------------- soloist

  private emitSoloist(): void {
    this.emit("soloist://status", clone(this.soloist));
  }

  async soloistStatus(): Promise<SoloistStatus> {
    return clone(this.soloist);
  }

  async configureSoloist(input: SoloistConfigInput): Promise<SoloistStatus> {
    if (input.binary_path !== undefined) this.soloist.binary_path = input.binary_path;
    if (input.api_key !== undefined) {
      this.soloist.api_key_set = Boolean(input.api_key && input.api_key.trim().length > 0);
    }
    const deviceName = input.device_name;
    if (typeof deviceName === "string" && deviceName.trim()) {
      this.soloist.device_name = deviceName.trim();
    }
    if (!this.soloist.binary_path || !this.soloist.api_key_set) {
      this.soloist.state = "not_configured";
      this.soloist.message = "Add the Soloist executable and your API key.";
      this.soloist.ws_port = null;
    } else if (this.soloist.state === "running") {
      this.soloist.message = "Saved. Restart Soloist to apply the new setup.";
    } else if (this.soloist.state === "starting") {
      this.soloist.message = null;
    } else {
      this.soloist.state = "stopped";
      this.soloist.message = "Ready to start.";
    }
    this.emitSoloist();
    return clone(this.soloist);
  }

  async pickSoloistBinary(): Promise<string | null> {
    return "C:\\Users\\alex\\Downloads\\soloist\\soloist.exe";
  }

  async startSoloist(): Promise<SoloistStatus> {
    if (!this.soloist.binary_path || !this.soloist.api_key_set) {
      this.soloist.state = "not_configured";
      this.soloist.message = "Add the Soloist executable and your API key first.";
      this.emitSoloist();
      return clone(this.soloist);
    }
    this.soloist.state = "starting";
    this.soloist.message = null;
    this.emitSoloist();
    await wait(800);
    this.soloist.state = "running";
    this.soloist.ws_port = 51234;
    this.soloist.version = "1.8.0 · build 2026-11-28";
    this.soloist.expires_at = "2027-02-26";
    this.soloist.message = null;
    this.emitSoloist();
    this.emit("toast://message", { level: "success", message: "Soloist is running on this PC." });
    return clone(this.soloist);
  }

  async stopSoloist(): Promise<SoloistStatus> {
    this.soloist.state = "stopped";
    this.soloist.ws_port = null;
    this.soloist.message = "Stopped.";
    this.emitSoloist();
    return clone(this.soloist);
  }

  // --------------------------------------------------------------- external

  async openExternal(url: string): Promise<void> {
    if (!/^https?:\/\//i.test(url)) throw { code: "validation_error", message: "Only web links can be opened." };
    window.open(url, "_blank", "noopener,noreferrer");
  }

  // ------------------------------------------------------------- player cmd

  async playerCommand(command: PlayerCommand, targetDeviceId?: string | null): Promise<CommandOutcome> {
    void targetDeviceId;
    if (this.soloist.state !== "running" && this.snapshot.owner_device_id === this.fx.localDeviceId) {
      if (command.action === "play" || command.action === "add_to_queue") {
        throw {
          code: "soloist_not_running",
          message: "Soloist is not running. Open Settings and start Soloist to play on this PC.",
        };
      }
    }
    const remote = this.syncEnabled && this.snapshot.owner_device_id !== this.fx.localDeviceId;
    this.applyCommand(command);
    if (remote) {
      const commandId = uid("cmd");
      window.setTimeout(() => {
        this.emit("playback://command_ack", { command_id: commandId, ok: true, error: null });
      }, 350);
      return { command_id: commandId, routed_to: "remote" };
    }
    return { command_id: null, routed_to: "local" };
  }

  // ---------------------------------------------------------------- catalog

  private async delay(ms = 180): Promise<void> {
    await wait(ms);
  }

  private likedTracks(): Track[] {
    return [...this.likedUris]
      .map((uri) => this.tracksByUri.get(uri))
      .filter((t): t is Track => Boolean(t));
  }

  private savedAlbums(): AlbumSummary[] {
    return this.fx.albums.filter((a) => this.savedAlbumUris.has(a.uri));
  }

  private followedArtists() {
    return this.fx.artists.filter((a) => this.followedArtistUris.has(a.uri));
  }

  private albumDetail(album: AlbumSummary): AlbumDetail {
    return { album: clone(album), tracks: clone(this.fx.tracks.filter((t) => t.album.id === album.id)) };
  }

  async catalogHome(): Promise<HomeFeed> {
    await this.delay(160);
    const recently = this.history.slice(0, 6).map((h) => clone(h.track));
    return {
      display_name: this.fx.displayName,
      playlists: clone(this.playlists).slice(0, 5),
      recently_played: recently,
      top_tracks: [
        "t-tidal",
        "t-neon-orchard",
        "t-blue-hour-radio",
        "t-harbour-lights",
        "t-ferry-dawn",
      ].map((id) => clone(this.track(`spotify:track:${id}`))),
      top_artists: clone(this.fx.artists.slice(0, 5)),
      saved_albums: clone(this.savedAlbums()).slice(0, 5),
      unavailable: [],
    };
  }

  async catalogSearch(input: SearchInput): Promise<SearchResults> {
    await this.delay(220);
    const q = input.query.trim().toLowerCase();
    const limit = Math.min(10, Math.max(1, input.limit ?? 5));
    const offset = Math.max(0, input.offset ?? 0);
    if (!q) {
      return { query: input.query, tracks: [], albums: [], artists: [], playlists: [], next_offset: null, unavailable: [] };
    }
    const has = (s: string | null | undefined) => (s ?? "").toLowerCase().includes(q);
    const tracks = this.fx.tracks.filter(
      (t) => has(t.title) || t.artists.some((a) => has(a.name)) || has(t.album.name),
    );
    const albums = this.fx.albums.filter((a) => has(a.name) || a.artists.some((x) => has(x.name)));
    const artists = this.fx.artists.filter((a) => has(a.name) || a.genres.some((g) => has(g)));
    const playlists = this.playlists.filter(
      (p) => has(p.name) || p.description !== null && has(p.description) || has(p.owner_name),
    );
    const page = <T>(items: T[]) => items.slice(offset, offset + limit);
    const next = [tracks, albums, artists, playlists].some((items) => items.length > offset + limit);
    return {
      query: input.query,
      tracks: clone(page(tracks)),
      albums: clone(page(albums)),
      artists: clone(page(artists)),
      playlists: clone(page(playlists)),
      next_offset: next ? offset + limit : null,
      unavailable: [],
    };
  }

  async catalogLibrary(): Promise<LibrarySnapshot> {
    await this.delay(150);
    return {
      playlists: clone(this.playlists),
      liked_tracks: clone(this.likedTracks()),
      saved_albums: clone(this.savedAlbums()),
      followed_artists: clone(this.followedArtists()),
      unavailable: [],
    };
  }

  async catalogPlaylist(playlistId: string, offset = 0): Promise<PlaylistDetail> {
    await this.delay(160);
    const detail = this.details.get(playlistId);
    if (!detail) throw { code: "not_found", message: "That playlist is not in this library." };
    const summary = this.playlists.find((p) => p.id === playlistId) ?? detail.playlist;
    const all = detail.tracks;
    const pageSize = 100;
    return {
      playlist: clone({ ...summary, track_count: summary.owned ? all.length : summary.track_count }),
      tracks: clone(all.slice(offset, offset + pageSize)),
      items_available: detail.items_available,
      next_offset: all.length > offset + pageSize ? offset + pageSize : null,
    };
  }

  async catalogAlbum(albumId: string): Promise<AlbumDetail> {
    await this.delay(150);
    const album = this.fx.albums.find((a) => a.id === albumId);
    if (!album) throw { code: "not_found", message: "That album was not found." };
    return clone(this.albumDetail(album));
  }

  async catalogArtist(artistId: string): Promise<ArtistDetail> {
    await this.delay(150);
    const artist = this.fx.artists.find((a) => a.id === artistId);
    if (!artist) throw { code: "not_found", message: "That artist was not found." };
    return {
      artist: clone(artist),
      albums: clone(this.fx.albums.filter((a) => a.artists.some((x) => x.id === artistId))),
    };
  }

  async libraryContains(uris: string[]): Promise<SavedItemsResponse> {
    return {
      saved: uris.map((uri) => {
        if (uri.startsWith("spotify:track:")) return this.likedUris.has(uri);
        if (uri.startsWith("spotify:album:")) return this.savedAlbumUris.has(uri);
        if (uri.startsWith("spotify:artist:")) return this.followedArtistUris.has(uri);
        if (uri.startsWith("spotify:playlist:")) return this.playlists.some((p) => p.uri === uri);
        return false;
      }),
    };
  }

  async librarySetSaved(uri: string, saved: boolean): Promise<void> {
    await this.delay(80);
    if (uri.startsWith("spotify:track:")) {
      if (saved) this.likedUris.add(uri);
      else this.likedUris.delete(uri);
    } else if (uri.startsWith("spotify:album:")) {
      if (saved) this.savedAlbumUris.add(uri);
      else this.savedAlbumUris.delete(uri);
    } else if (uri.startsWith("spotify:artist:")) {
      if (saved) this.followedArtistUris.add(uri);
      else this.followedArtistUris.delete(uri);
    }
  }

  async playlistCreate(input: CreatePlaylistInput): Promise<PlaylistSummary> {
    await this.delay(180);
    const name = input.name.trim();
    if (!name) throw { code: "validation_error", message: "Give the playlist a name." };
    const id = `pl-${uid("new")}`;
    const summary: PlaylistSummary = {
      id,
      uri: `spotify:playlist:${id}`,
      name,
      description: input.description?.trim() || null,
      owner_name: this.fx.account.display_name,
      cover_url: null,
      track_count: 0,
      public: Boolean(input.public),
      collaborative: false,
      owned: true,
    };
    this.playlists.unshift(summary);
    this.details.set(id, { playlist: summary, tracks: [], items_available: true, next_offset: null });
    return clone(summary);
  }

  async playlistAddItems(playlistId: string, uris: string[], position?: number | null): Promise<SnapshotIdResponse> {
    await this.delay(140);
    const detail = this.details.get(playlistId);
    if (!detail) throw { code: "not_found", message: "Playlist not found." };
    if (!detail.playlist.owned) throw { code: "forbidden", message: "You can only edit playlists you own." };
    const incoming = uris
      .map((u) => this.tracksByUri.get(u))
      .filter((t): t is Track => Boolean(t))
      .map((t) => clone(t));
    const at = position != null ? Math.max(0, Math.min(position, detail.tracks.length)) : detail.tracks.length;
    detail.tracks.splice(at, 0, ...incoming);
    detail.playlist.track_count = detail.tracks.length;
    return { snapshot_id: `snap-${this.revision++}` };
  }

  async playlistRemoveItems(playlistId: string, uris: string[], snapshotId?: string | null): Promise<SnapshotIdResponse> {
    void snapshotId;
    await this.delay(140);
    const detail = this.details.get(playlistId);
    if (!detail) throw { code: "not_found", message: "Playlist not found." };
    for (const uri of uris) {
      const idx = detail.tracks.findIndex((t) => t.uri === uri);
      if (idx >= 0) detail.tracks.splice(idx, 1);
    }
    detail.playlist.track_count = detail.tracks.length;
    return { snapshot_id: `snap-${this.revision++}` };
  }

  async playlistReorderItems(playlistId: string, input: ReorderPlaylistItemsRequest): Promise<SnapshotIdResponse> {
    await this.delay(140);
    const detail = this.details.get(playlistId);
    if (!detail) throw { code: "not_found", message: "Playlist not found." };
    const len = detail.tracks.length;
    const start = Math.max(0, Math.min(input.range_start, len - 1));
    const count = Math.max(1, input.range_length ?? 1);
    const insert = Math.max(0, Math.min(input.insert_before, len));
    if (start >= len) throw { code: "validation_error", message: "That item is no longer in the playlist." };
    if (insert >= start && insert <= start + count) {
      return { snapshot_id: `snap-${this.revision++}` };
    }
    const [moved] = detail.tracks.splice(start, count);
    const target = insert > start ? insert - count : insert;
    detail.tracks.splice(Math.max(0, Math.min(target, detail.tracks.length)), 0, moved);
    return { snapshot_id: `snap-${this.revision++}` };
  }

  // ------------------------------------------------------ devices & connect

  async connectDevices(): Promise<ConnectDevicesResponse> {
    await this.delay(120);
    const owner = this.snapshot.owner_device_id;
    const activeId =
      owner === this.fx.localDeviceId
        ? "cn-soloist-pc"
        : owner === "dev-iphone" || owner.startsWith("dev-iphone-")
          ? "cn-iphone-spotify"
          : "cn-kitchen-speaker";
    const devices = this.fx.connectDevices.map((d) => ({ ...clone(d), is_active: d.id === activeId }));
    return { devices };
  }

  async unlinkDevice(id: string): Promise<void> {
    await this.delay(140);
    const dev = this.fx.devices.find((d) => d.id === id);
    if (!dev) throw { code: "not_found", message: "That device is no longer linked." };
    if (dev.is_current) throw { code: "validation_error", message: "Sign out to disconnect this PC." };
    this.fx.devices = this.fx.devices.filter((d) => d.id !== id);
    this.emit("devices://changed", this.devices());
  }

  async updateCheck(): Promise<UpdateInfo> {
    await this.delay(120);
    return {
      current_version: "0.3.2",
      available: false,
      version: null,
      notes: null,
      date: null,
    };
  }

  async updateInstall(): Promise<void> {
    await this.delay(200);
  }

  async handoff(deviceId: string, play?: boolean | null): Promise<void> {
    await this.delay(320);
    const target = this.fx.connectDevices.find((d) => d.id === deviceId);
    if (!target) throw { code: "spotify_device_not_found", message: "That playback device is no longer available." };
    if (deviceId === "cn-soloist-pc") {
      this.snapshot.owner_device_id = this.fx.localDeviceId;
      this.snapshot.owner_device_name = this.fx.localDeviceName;
      this.snapshot.source = "soloist";
    } else if (deviceId === "cn-iphone-spotify") {
      this.snapshot.owner_device_id = "dev-iphone";
      this.snapshot.owner_device_name = "Alex's iPhone";
      this.snapshot.source = "connect";
    } else {
      this.snapshot.owner_device_id = "cn-kitchen-speaker";
      this.snapshot.owner_device_name = target.name;
      this.snapshot.source = "connect";
    }
    if (play !== false && this.snapshot.track) {
      this.snapshot.status = "playing";
      this.snapshot.position = {
        position_ms: this.currentPosition(),
        timestamp_ms: Date.now(),
        speed: 1,
      };
    }
    this.publish();
    this.emit("toast://message", { level: "success", message: `Playback moved to ${target.name}.` });
  }

  private currentPosition(): number {
    const p = this.snapshot.position;
    if (this.snapshot.status !== "playing") return p.position_ms;
    return Math.min(
      this.snapshot.track?.duration_ms ?? Number.MAX_SAFE_INTEGER,
      Math.round(p.position_ms + Math.max(0, Date.now() - p.timestamp_ms) * Math.max(0, p.speed)),
    );
  }

  // ---------------------------------------------------------------- history

  async historyList(limit = 50, offset = 0): Promise<HistoryPage> {
    await this.delay(100);
    return {
      entries: clone(this.history.slice(offset, offset + limit)),
      total: this.history.length,
    };
  }

  async historyClear(): Promise<void> {
    await this.delay(100);
    this.history = [];
    this.emit("history://changed", {});
  }

  // ----------------------------------------------------------------- lyrics

  async lyricsGet(input: LyricsRequest): Promise<LyricsResult> {
    await this.delay(320);
    const title = input.track_name.trim();
    if (!title) {
      const error = new Error("This song has no title to look up.") as Error & { code: string };
      error.code = "validation_error";
      throw error;
    }
    const duration = Math.max(90_000, input.duration_ms || 210_000);
    const templates = [
      `${title} on the late-night wire`,
      "Static settles into gold",
      `${input.artist_name.trim() || "The room"} keeps the harbour warm`,
      "Count the streetlights one by one",
      "Every shadow learns to sway",
      "Hold the moment, let it run",
      "Low tide talking through the wall",
      "I can hear the signal fall",
      "Blue hour blooming in the glass",
      "Let the quiet hours pass",
      `${title}, still ringing in my head`,
      "Half a word away from home",
      "Turn the lantern down to low",
      "Keep the chorus, let it go",
    ];
    const start = duration * 0.05;
    const end = duration * 0.9;
    const step = (end - start) / (templates.length - 1);
    const synced_lines: LyricsLine[] = templates.map((text, index) => ({
      time_ms: Math.round(start + step * index),
      text,
    }));
    return {
      status: "synced",
      synced_lines,
      plain_lyrics: templates.join("\n"),
      instrumental: false,
      source: "LRCLIB",
      matched_track: title,
      matched_artist: input.artist_name.trim() || null,
    };
  }

  // --------------------------------------------------------------- settings

  async settingsUpdate(settings: HarmoniaSettings): Promise<HarmoniaSettings> {
    this.settings = mergeSettings(settings);
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(this.settings));
    } catch {
      // Ignore storage failures in private-mode browsers.
    }
    return clone(this.settings);
  }

  // -------------------------------------------------------------- visualizer

  private startFrames(): void {
    if (this.frameTimer) return;
    const started = performance.now();
    this.frameTimer = window.setInterval(() => {
      const t = (performance.now() - started) / 1000;
      const playing = this.snapshot.status === "playing";
      const amp = playing ? 1 : 0.22;
      const beatPhase = t % 0.5;
      const beat = playing && beatPhase < 0.07;
      const beatPulse = beat ? 1 : Math.exp(-beatPhase * 6);
      const bands: number[] = [];
      const peaks = [6, 13, 21, 32, 46, 56];
      for (let i = 0; i < 64; i++) {
        const u = i / 63;
        const base = Math.pow(1 - u, 1.6) * 0.36 + 0.05;
        let harmonic = 0;
        for (let p = 0; p < peaks.length; p++) {
          const center = peaks[p];
          const height = 0.34 + 0.26 * Math.sin(t * (1.1 + p * 0.37) + p * 1.9) + 0.14 * beatPulse;
          harmonic += height * Math.exp(-Math.pow((i - center) / (3.4 + p * 0.7), 2));
        }
        const shimmer = 0.06 * Math.sin(t * 5.1 + i * 0.71) + 0.04 * Math.sin(t * 9.3 - i * 0.39);
        const v = Math.max(0, Math.min(1, (base + harmonic + shimmer) * amp));
        bands.push(v);
      }
      const waveform: number[] = [];
      for (let i = 0; i < 128; i++) {
        const x = i / 127;
        const w =
          0.32 * Math.sin(x * 12.3 + t * 4.1) +
          0.2 * Math.sin(x * 31.7 - t * 6.3) +
          0.12 * Math.sin(x * 58.1 + t * 9.1);
        waveform.push(Math.max(-1, Math.min(1, w * amp * (0.75 + 0.25 * beatPulse))));
      }
      const rms = Math.sqrt(bands.reduce((s, b) => s + b * b, 0) / bands.length);
      const frame: SpectrumFrame = {
        bands,
        waveform,
        rms,
        peak: Math.min(1, Math.max(...bands) * 1.15),
        beat,
        energy: Math.min(1, rms * 1.8 + beatPulse * 0.2),
        sample_rate: 48000,
      };
      this.emit("visualizer://frame", frame);
    }, 33);
  }

  async visualizerSetActive(active: boolean): Promise<{ active: boolean; capturing: boolean; backend: "wasapi_loopback" | "none"; message: string | null }> {
    this.audio.active = active;
    if (active) {
      if (!this.audio.capturing) {
        await wait(90);
        this.audio.capturing = true;
        this.audio.message = null;
      }
      this.startFrames();
    } else if (this.frameTimer) {
      window.clearInterval(this.frameTimer);
      this.frameTimer = undefined;
      this.audio.capturing = false;
    }
    this.emit("audio://status", clone(this.audio));
    return clone(this.audio);
  }
}

interface HistoryEntryLike {
  id: string;
  track: Track;
  played_at: number;
  owner_device_id: string | null;
  owner_device_name: string | null;
}
