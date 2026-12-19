import Foundation

// MARK: - Helpers

enum HarmoniaAppVersion {
    /// Marketing version from Info.plist, with a fallback for previews/tests.
    static let string: String = {
        let raw = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String
        let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return trimmed.isEmpty ? "0.4.1" : trimmed
    }()
}

func harmoniaNowMs() -> Int64 {
    Int64((Date().timeIntervalSince1970 * 1000.0).rounded())
}

func harmoniaFormatDuration(_ ms: Int) -> String {
    let total = max(0, ms / 1000)
    let minutes = total / 60
    let seconds = total % 60
    if minutes >= 60 {
        let hours = minutes / 60
        return String(format: "%d:%02d:%02d", hours, minutes % 60, seconds)
    }
    return String(format: "%d:%02d", minutes, seconds)
}

// MARK: - Account, auth, devices

struct AccountSummary: Codable, Equatable, Identifiable {
    let id: String
    let display_name: String
    let avatar_url: String?
    let created_at: Int64
}

struct SpotifyProfile: Codable, Equatable, Identifiable {
    let id: String
    let display_name: String
    let image_url: String?
    let product: String?
}

struct DeviceSummary: Codable, Equatable, Identifiable {
    let id: String
    var name: String
    var platform: String
    var online: Bool
    var is_current: Bool
    let created_at: Int64
    var last_seen_at: Int64
}

struct TokenPair: Codable, Equatable {
    var access_token: String
    var refresh_token: String
    var access_expires_at: Int64
    var refresh_expires_at: Int64
    var device: DeviceSummary
    var account: AccountSummary
    var spotify: SpotifyProfile?
    var server_time: Int64
}

struct MeResponse: Codable, Equatable {
    var account: AccountSummary
    var spotify: SpotifyProfile?
    var devices: [DeviceSummary]
    var current_device_id: String
    var server_time: Int64
}

struct MobileAuthStart: Codable, Equatable {
    let auth_url: String
    let state: String
}

// MARK: - Catalogue

struct ArtistRef: Codable, Equatable, Identifiable {
    let id: String
    let name: String
}

struct AlbumRef: Codable, Equatable, Identifiable {
    let id: String
    let name: String
    let cover_url: String?
}

struct Track: Codable, Equatable, Identifiable {
    let id: String
    let uri: String
    let title: String
    let artists: [ArtistRef]
    let album: AlbumRef
    let cover_url: String?
    let duration_ms: UInt64
    var explicit: Bool = false
    var preview_url: String? = nil
    var is_playable: Bool? = nil

    var artistLine: String {
        let names = artists.map { $0.name }
        return names.isEmpty ? "Unknown artist" : names.joined(separator: ", ")
    }

    var durationMsInt: Int { Int(min(duration_ms, UInt64(Int.max))) }
}

struct PlaylistSummary: Codable, Equatable, Identifiable {
    let id: String
    let uri: String
    let name: String
    let description: String?
    let owner_name: String
    let cover_url: String?
    let track_count: UInt32
    let is_public: Bool
    let collaborative: Bool
    let owned: Bool

    private enum CodingKeys: String, CodingKey {
        case id, uri, name, description, owner_name, cover_url, track_count, collaborative, owned
        case is_public = "public"
    }
}

struct AlbumSummary: Codable, Equatable, Identifiable {
    let id: String
    let uri: String
    let name: String
    let artists: [ArtistRef]
    let cover_url: String?
    let release_date: String
    let total_tracks: UInt32

    var artistLine: String {
        let names = artists.map { $0.name }
        return names.isEmpty ? "Unknown artist" : names.joined(separator: ", ")
    }

    var year: String {
        String(release_date.prefix(4))
    }
}

struct AlbumDetail: Codable, Equatable {
    let album: AlbumSummary
    let tracks: [Track]
}

struct Artist: Codable, Equatable, Identifiable {
    let id: String
    let uri: String
    let name: String
    let image_url: String?
    var genres: [String] = []
}

struct ArtistDetail: Codable, Equatable {
    let artist: Artist
    let albums: [AlbumSummary]
}

struct PlaylistDetail: Codable, Equatable {
    let playlist: PlaylistSummary
    let tracks: [Track]
    let items_available: Bool
    let next_offset: UInt32?
}

struct HomeFeed: Codable, Equatable {
    var display_name: String = ""
    var playlists: [PlaylistSummary] = []
    var recently_played: [Track] = []
    var top_tracks: [Track] = []
    var top_artists: [Artist] = []
    var saved_albums: [AlbumSummary] = []
    var unavailable: [String] = []
}

struct SearchResults: Codable, Equatable {
    var query: String = ""
    var tracks: [Track] = []
    var albums: [AlbumSummary] = []
    var artists: [Artist] = []
    var playlists: [PlaylistSummary] = []
    var next_offset: UInt32? = nil
    var unavailable: [String] = []
}

struct LibrarySnapshot: Codable, Equatable {
    var playlists: [PlaylistSummary] = []
    var liked_tracks: [Track] = []
    var saved_albums: [AlbumSummary] = []
    var followed_artists: [Artist] = []
    var unavailable: [String] = []
}

struct SavedItemsResponse: Codable, Equatable {
    let saved: [Bool]
}

struct SnapshotIdResponse: Codable, Equatable {
    let snapshot_id: String?
}

struct HistoryEntry: Codable, Equatable, Identifiable {
    let id: String
    let track: Track
    let played_at: Int64
    let owner_device_id: String?
    let owner_device_name: String?
}

struct HistoryPage: Codable, Equatable {
    let entries: [HistoryEntry]
    let total: UInt64
}

// MARK: - Server music library & sync settings

/// A song uploaded to the Harmonia server (`uri` is `library:<id>`).
struct LibraryTrack: Codable, Equatable, Identifiable {
    let id: String
    let uri: String
    let title: String
    let artist: String
    let album: String
    let duration_ms: UInt64
    let size_bytes: UInt64
    let format: String
    let mime_type: String
    let sample_rate: UInt32
    let visualizer_fps: UInt32
    let visualizer_frames: UInt32
    let created_at: Int64
    let uploaded_by_device_name: String?

    var artistLine: String { artist.isEmpty ? "Harmonia library" : artist }
    var albumLine: String { album.isEmpty ? "Harmonia library" : album }
    var durationMsInt: Int { Int(min(duration_ms, UInt64(Int.max))) }

    func asTrack() -> Track {
        Track(
            id: id,
            uri: uri,
            title: title,
            artists: [ArtistRef(id: "library-artist-\(id)", name: artistLine)],
            album: AlbumRef(id: "library-album-\(id)", name: albumLine, cover_url: nil),
            cover_url: nil,
            duration_ms: duration_ms,
            explicit: false,
            preview_url: nil,
            is_playable: true
        )
    }
}

struct LibraryTracksResponse: Codable, Equatable {
    let tracks: [LibraryTrack]
    let total: UInt32
}

struct SyncSettingsResponse: Codable, Equatable {
    let sync_enabled: Bool
    let playback_device_id: String?
}

// MARK: - Connect devices

struct ConnectDevice: Codable, Equatable, Identifiable {
    let id: String
    let name: String
    let device_type: String?
    let is_active: Bool
    let is_private_session: Bool
    let is_restricted: Bool
    let volume_percent: Int?

    var iconName: String {
        let t = (device_type ?? "").lowercased()
        if t.contains("smartphone") || t.contains("tablet") { return "iphone" }
        if t.contains("computer") { return "desktopcomputer" }
        if t.contains("tv") || t.contains("castvideo") { return "tv" }
        if t.contains("speaker") || t.contains("castaudio") { return "hifispeaker" }
        if t.contains("game") { return "gamecontroller" }
        return "hifispeaker.2"
    }
}

struct ConnectDevicesResponse: Codable, Equatable {
    let devices: [ConnectDevice]
}

// MARK: - Playback models

enum PlaybackStatus: String, Codable {
    case idle
    case playing
    case paused
    case buffering
}

enum PlaybackSource: String, Codable {
    case soloist
    case connect
    case local
    case notPlaying = "none"
}

enum RepeatMode: String, Codable, CaseIterable {
    case off
    case context
    case track

    var next: RepeatMode {
        switch self {
        case .off: return .context
        case .context: return .track
        case .track: return .off
        }
    }

    var symbolName: String {
        switch self {
        case .off, .context: return "repeat"
        case .track: return "repeat.1"
        }
    }

    var isActive: Bool { self != .off }
}

struct PositionAnchor: Codable, Equatable {
    var position_ms: UInt64 = 0
    var timestamp_ms: Int64 = 0
    var speed: Double = 0
}

struct ContextRef: Codable, Equatable {
    let uri: String
    let kind: String
    let title: String
    let cover_url: String?
}

struct QueueEntry: Codable, Equatable, Identifiable {
    let uid: String
    let source: String
    let track: Track

    var id: String { uid }
}

struct QueueSnapshot: Codable, Equatable {
    var previous: [QueueEntry] = []
    var upcoming: [QueueEntry] = []
}

struct PlaybackSnapshot: Codable, Equatable {
    var owner_device_id: String = ""
    var owner_device_name: String = ""
    var source: PlaybackSource = .notPlaying
    var status: PlaybackStatus = .idle
    var track: Track? = nil
    var context: ContextRef? = nil
    var position: PositionAnchor = PositionAnchor()
    var volume: Int? = nil
    var shuffle: Bool = false
    var `repeat`: RepeatMode = .off
    var queue: QueueSnapshot = QueueSnapshot()
    var updated_at: Int64 = 0
    var revision: UInt64 = 0

    var isPlaying: Bool { status == .playing || status == .buffering }
}

struct SpotifyPlayerState: Codable, Equatable {
    let device: ConnectDevice?
    let status: PlaybackStatus
    let track: Track?
    let context_uri: String?
    let position_ms: UInt64
    let timestamp_ms: Int64
    let shuffle: Bool
    let `repeat`: RepeatMode
    let volume_percent: Int?
}

enum PlayerCommand: Equatable {
    case play(uri: String?)
    case pause
    case next
    case previous
    case seek(positionMs: UInt64)
    case setVolume(volume: Int)
    case setShuffle(enabled: Bool)
    case setRepeat(mode: RepeatMode)
    case addToQueue(uri: String)
    case activate
    case deactivate
}

extension PlayerCommand: Codable {
    private enum CodingKeys: String, CodingKey {
        case action, uri, position_ms, volume, enabled, mode
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let action = try c.decode(String.self, forKey: .action)
        switch action {
        case "play":
            self = .play(uri: try c.decodeIfPresent(String.self, forKey: .uri))
        case "pause":
            self = .pause
        case "next":
            self = .next
        case "previous":
            self = .previous
        case "seek":
            self = .seek(positionMs: try c.decode(UInt64.self, forKey: .position_ms))
        case "set_volume":
            self = .setVolume(volume: try c.decode(Int.self, forKey: .volume))
        case "set_shuffle":
            self = .setShuffle(enabled: try c.decode(Bool.self, forKey: .enabled))
        case "set_repeat":
            self = .setRepeat(mode: try c.decode(RepeatMode.self, forKey: .mode))
        case "add_to_queue":
            self = .addToQueue(uri: try c.decode(String.self, forKey: .uri))
        case "activate":
            self = .activate
        case "deactivate":
            self = .deactivate
        default:
            throw DecodingError.dataCorruptedError(forKey: .action, in: c, debugDescription: "Unknown player action: \(action)")
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .play(let uri):
            try c.encode("play", forKey: .action)
            if let uri { try c.encode(uri, forKey: .uri) }
        case .pause:
            try c.encode("pause", forKey: .action)
        case .next:
            try c.encode("next", forKey: .action)
        case .previous:
            try c.encode("previous", forKey: .action)
        case .seek(let positionMs):
            try c.encode("seek", forKey: .action)
            try c.encode(positionMs, forKey: .position_ms)
        case .setVolume(let volume):
            try c.encode("set_volume", forKey: .action)
            try c.encode(volume, forKey: .volume)
        case .setShuffle(let enabled):
            try c.encode("set_shuffle", forKey: .action)
            try c.encode(enabled, forKey: .enabled)
        case .setRepeat(let mode):
            try c.encode("set_repeat", forKey: .action)
            try c.encode(mode, forKey: .mode)
        case .addToQueue(let uri):
            try c.encode("add_to_queue", forKey: .action)
            try c.encode(uri, forKey: .uri)
        case .activate:
            try c.encode("activate", forKey: .action)
        case .deactivate:
            try c.encode("deactivate", forKey: .action)
        }
    }
}

// MARK: - Settings

enum VisualizerMode: String, Codable, CaseIterable, Identifiable {
    case spectrum, bloom, ribbon, drift, horizon

    var id: String { rawValue }

    var title: String {
        switch self {
        case .spectrum: return "Spectrum"
        case .bloom: return "Bloom"
        case .ribbon: return "Ribbon"
        case .drift: return "Drift"
        case .horizon: return "Horizon"
        }
    }
}

enum VisualizerPalette: String, Codable, CaseIterable, Identifiable {
    case lantern, tidal, orchid, coral, mono

    var id: String { rawValue }

    var title: String {
        switch self {
        case .lantern: return "Lantern"
        case .tidal: return "Tidal"
        case .orchid: return "Orchid"
        case .coral: return "Coral"
        case .mono: return "Mono"
        }
    }
}

struct VisualizerSettings: Codable, Equatable {
    var mode: VisualizerMode = .spectrum
    var palette: VisualizerPalette = .lantern
    var sensitivity: Double = 1.0
    var smoothing: Double = 0.72
    var mirror: Bool = false
}

struct PlaybackSettings: Codable, Equatable {
    var default_connect_device_id: String? = nil
    var launch_soloist_on_start: Bool = true
    var seek_step_ms: UInt32 = 15000
    var volume_step: UInt8 = 5
}

struct AppearanceSettings: Codable, Equatable {
    var reduce_motion: Bool = false
    var rail_collapsed: Bool = false
}

struct HarmoniaSettings: Codable, Equatable {
    var visualizer: VisualizerSettings = VisualizerSettings()
    var playback: PlaybackSettings = PlaybackSettings()
    var appearance: AppearanceSettings = AppearanceSettings()

    func sanitized() -> HarmoniaSettings {
        var copy = self
        copy.visualizer.sensitivity = copy.visualizer.sensitivity.isFinite
            ? min(2.0, max(0.5, copy.visualizer.sensitivity)) : 1.0
        copy.visualizer.smoothing = copy.visualizer.smoothing.isFinite
            ? min(0.95, max(0.0, copy.visualizer.smoothing)) : 0.72
        copy.playback.seek_step_ms = min(60000, max(5000, copy.playback.seek_step_ms))
        copy.playback.volume_step = min(20, max(1, copy.playback.volume_step))
        if let id = copy.playback.default_connect_device_id, id.isEmpty || id.count > 128 {
            copy.playback.default_connect_device_id = nil
        }
        return copy
    }
}

// MARK: - History payload

struct HistoryAppend: Codable, Equatable {
    let track: Track
    let played_at: Int64
}

// MARK: - Visualizer relay

/// Spectrum frame relayed from another signed-in device over the sync socket.
/// Matches the backend `VisualizerFrame` wire model (bands 64, waveform 128).
struct VisualizerFrame: Codable, Equatable {
    var bands: [Float]
    var waveform: [Float]
    var rms: Float
    var peak: Float
    var energy: Float
    var beat: Bool
    var sample_rate: UInt32

    private enum CodingKeys: String, CodingKey {
        case bands, waveform, rms, peak, energy, beat
        case sample_rate
    }

    func asSpectrumFrame() -> SpectrumFrame {
        SpectrumFrame(
            bands: bands,
            waveform: waveform,
            rms: rms,
            peak: peak,
            energy: energy,
            beat: beat,
            sampleRate: Double(sample_rate),
            serial: 0
        )
    }
}

// MARK: - WebSocket server messages

struct HelloMessage: Equatable {
    let protocol_version: Int
    let server_time: Int64
    let account: AccountSummary
    let spotify: SpotifyProfile?
    let current_device: DeviceSummary
    let devices: [DeviceSummary]
    let latest_revision: UInt64
}

struct SyncStateMessage: Equatable {
    let playback: PlaybackSnapshot?
    let playback_revision: UInt64
    let settings: HarmoniaSettings
    let settings_updated_at: Int64
    let sync_enabled: Bool
    let playback_device_id: String?
}

enum ServerMessage: Equatable {
    case hello(HelloMessage)
    case pong(nonce: UInt64)
    case syncState(SyncStateMessage)
    case playbackSnapshot(PlaybackSnapshot)
    case playbackCommand(commandId: String, fromDeviceId: String, fromDeviceName: String, command: PlayerCommand)
    case commandAck(commandId: String, ok: Bool, error: String?)
    case settingsSnapshot(settings: HarmoniaSettings, updatedAt: Int64)
    case devicesChanged([DeviceSummary])
    case devicePaired(DeviceSummary)
    case deviceOnline(deviceId: String, online: Bool)
    case historyStored(id: String, playedAt: Int64)
    case visualizerFrame(fromDeviceId: String, fromDeviceName: String, frame: VisualizerFrame, sentAtMs: Int64)
    case visualizerWatchState(active: Bool)
    case error(code: String, message: String)
    case unknown(String)

    static func decode(from data: Data) -> ServerMessage? {
        guard let envelope = try? JSONDecoder().decode(ServerEnvelope.self, from: data) else {
            return nil
        }
        switch envelope.type {
        case "hello":
            guard let protocolVersion = envelope.protocol_version,
                  let serverTime = envelope.server_time,
                  let account = envelope.account,
                  let currentDevice = envelope.current_device else {
                return .unknown("malformed_hello")
            }
            return .hello(HelloMessage(
                protocol_version: protocolVersion,
                server_time: serverTime,
                account: account,
                spotify: envelope.spotify,
                current_device: currentDevice,
                devices: envelope.devices ?? [],
                latest_revision: envelope.latest_revision ?? 0
            ))
        case "pong":
            return .pong(nonce: envelope.nonce ?? 0)
        case "sync_state":
            return .syncState(SyncStateMessage(
                playback: envelope.playback,
                playback_revision: envelope.playback_revision ?? 0,
                settings: (envelope.settings ?? HarmoniaSettings()).sanitized(),
                settings_updated_at: envelope.settings_updated_at ?? 0,
                sync_enabled: envelope.sync_enabled ?? true,
                playback_device_id: envelope.playback_device_id
            ))
        case "playback_snapshot":
            guard let snapshot = envelope.snapshot else { return .unknown("malformed_snapshot") }
            return .playbackSnapshot(snapshot)
        case "playback_command":
            guard let commandId = envelope.command_id,
                  let fromId = envelope.from_device_id,
                  let command = envelope.command else {
                return .unknown("malformed_command")
            }
            return .playbackCommand(
                commandId: commandId,
                fromDeviceId: fromId,
                fromDeviceName: envelope.from_device_name ?? "Another device",
                command: command
            )
        case "command_ack":
            return .commandAck(
                commandId: envelope.command_id ?? "",
                ok: envelope.ok ?? false,
                error: envelope.error
            )
        case "settings_snapshot":
            return .settingsSnapshot(
                settings: (envelope.settings ?? HarmoniaSettings()).sanitized(),
                updatedAt: envelope.updated_at ?? envelope.settings_updated_at ?? 0
            )
        case "devices_changed":
            return .devicesChanged(envelope.devices ?? [])
        case "device_paired":
            guard let device = envelope.device else { return .unknown("malformed_device") }
            return .devicePaired(device)
        case "device_online":
            return .deviceOnline(deviceId: envelope.device_id ?? "", online: envelope.online ?? false)
        case "history_stored":
            return .historyStored(id: envelope.id ?? "", playedAt: envelope.played_at ?? 0)
        case "visualizer_frame":
            guard let frame = envelope.frame else { return .unknown("malformed_visualizer_frame") }
            return .visualizerFrame(
                fromDeviceId: envelope.from_device_id ?? "",
                fromDeviceName: envelope.from_device_name ?? "Another device",
                frame: frame,
                sentAtMs: envelope.sent_at_ms ?? 0
            )
        case "visualizer_watch_state":
            return .visualizerWatchState(active: envelope.active ?? false)
        case "error":
            return .error(code: envelope.code ?? "error", message: envelope.message ?? "Request failed.")
        default:
            return .unknown(envelope.type)
        }
    }
}

private struct ServerEnvelope: Decodable {
    let type: String
    let protocol_version: Int?
    let server_time: Int64?
    let account: AccountSummary?
    let spotify: SpotifyProfile?
    let current_device: DeviceSummary?
    let devices: [DeviceSummary]?
    let latest_revision: UInt64?
    let nonce: UInt64?
    let playback: PlaybackSnapshot?
    let playback_revision: UInt64?
    let settings: HarmoniaSettings?
    let settings_updated_at: Int64?
    let updated_at: Int64?
    let snapshot: PlaybackSnapshot?
    let command_id: String?
    let from_device_id: String?
    let from_device_name: String?
    let command: PlayerCommand?
    let ok: Bool?
    let error: String?
    let device: DeviceSummary?
    let device_id: String?
    let online: Bool?
    let id: String?
    let played_at: Int64?
    let frame: VisualizerFrame?
    let sent_at_ms: Int64?
    let active: Bool?
    let code: String?
    let message: String?
    let sync_enabled: Bool?
    let playback_device_id: String?
}

// MARK: - WebSocket client messages

enum ClientMessage {
    case ping(nonce: UInt64)
    case requestSync
    case playbackState(PlaybackSnapshot)
    case remoteCommand(commandId: String, targetDeviceId: String?, command: PlayerCommand)
    case commandResult(commandId: String, ok: Bool, error: String?)
    case settingsUpdate(HarmoniaSettings)
    case historyAppend(HistoryAppend)
    case visualizerWatch(active: Bool)

    func encoded() throws -> Data {
        var object: [String: Any]
        switch self {
        case .ping(let nonce):
            object = ["type": "ping", "nonce": nonce]
        case .requestSync:
            object = ["type": "request_sync"]
        case .playbackState(let snapshot):
            object = ["type": "playback_state", "snapshot": try Self.jsonObject(snapshot)]
        case .remoteCommand(let commandId, let targetDeviceId, let command):
            object = [
                "type": "remote_command",
                "command_id": commandId,
                "command": try Self.jsonObject(command)
            ]
            if let targetDeviceId {
                object["target_device_id"] = targetDeviceId
            }
        case .commandResult(let commandId, let ok, let error):
            object = ["type": "command_result", "command_id": commandId, "ok": ok]
            if let error {
                object["error"] = error
            }
        case .settingsUpdate(let settings):
            object = ["type": "settings_update", "settings": try Self.jsonObject(settings)]
        case .historyAppend(let entry):
            object = ["type": "history_append", "entry": try Self.jsonObject(entry)]
        case .visualizerWatch(let active):
            object = ["type": "visualizer_watch", "active": active]
        }
        return try JSONSerialization.data(withJSONObject: object, options: [])
    }

    private static func jsonObject<T: Encodable>(_ value: T) throws -> Any {
        let data = try JSONEncoder().encode(value)
        return try JSONSerialization.jsonObject(with: data, options: [])
    }
}
