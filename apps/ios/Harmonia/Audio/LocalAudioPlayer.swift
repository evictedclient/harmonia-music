import AVFoundation
import Combine
import Foundation
import MediaPlayer
import UIKit

// MARK: - Local library files

enum LocalLibraryFiles {
    static var directory: URL {
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true)
        return docs.appendingPathComponent("LocalLibrary", isDirectory: true)
    }

    static var indexURL: URL {
        directory.appendingPathComponent("library.json")
    }

    static func ensureDirectory() {
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }
}

struct LocalTrack: Codable, Equatable, Identifiable {
    let id: String
    let file_name: String
    var title: String
    var artist: String
    var album: String
    var duration_ms: Int
    var artwork_data: Data?

    var url: URL {
        LocalLibraryFiles.directory.appendingPathComponent(file_name)
    }

    var displayArtist: String {
        artist.isEmpty ? "Local file" : artist
    }

    var displayAlbum: String {
        album.isEmpty ? "Local files" : album
    }

    func asTrack() -> Track {
        let artistRef = ArtistRef(id: "local-artist-\(id)", name: displayArtist)
        let albumRef = AlbumRef(id: "local-album-\(id)", name: displayAlbum, cover_url: nil)
        return Track(
            id: id,
            uri: "local:\(id)",
            title: title,
            artists: [artistRef],
            album: albumRef,
            cover_url: nil,
            duration_ms: UInt64(max(0, duration_ms)),
            explicit: false,
            preview_url: nil,
            is_playable: true
        )
    }
}

// MARK: - Audio tap analyser

/// Bridges AVAudioEngine tap buffers to the shared Rust FFT analyser. Used
/// from the audio tap thread only.
final class AudioTapAnalyzer {
    private let analyzer: HarmoniaAnalyzer?

    init?() {
        guard let created = HarmoniaAnalyzer() else { return nil }
        analyzer = created
    }

    func process(_ buffer: AVAudioPCMBuffer) -> SpectrumFrame? {
        guard let analyzer, let channels = buffer.floatChannelData else { return nil }
        let frameCount = Int(buffer.frameLength)
        guard frameCount > 0 else { return nil }
        let channelCount = Int(buffer.format.channelCount)
        guard channelCount > 0 else { return nil }
        var mono = [Float](repeating: 0, count: frameCount)
        for channel in 0..<channelCount {
            let channelData = channels[channel]
            for frame in 0..<frameCount {
                mono[frame] += channelData[frame]
            }
        }
        if channelCount > 1 {
            let scale = 1.0 / Float(channelCount)
            for frame in 0..<frameCount {
                mono[frame] *= scale
            }
        }
        return analyzer.process(samples: mono, sampleRate: buffer.format.sampleRate)
    }
}

// MARK: - Local player

/// Independent local-file playback with queue, shuffle, repeat, lock-screen
/// controls and real FFT data for the visualiser. Runs without the desktop or
/// the backend; Spotify audio is never touched by this class.
@MainActor
final class LocalAudioPlayer: NSObject, ObservableObject {
    @Published private(set) var tracks: [LocalTrack] = []
    @Published private(set) var currentTrackIndex: Int? = nil
    @Published private(set) var isActive: Bool = false
    @Published private(set) var isPlaying: Bool = false
    @Published private(set) var anchorPositionMs: Double = 0
    @Published private(set) var anchorTimestampMs: Int64 = 0
    @Published private(set) var durationMs: Int = 0
    @Published private(set) var shuffle: Bool = false
    @Published private(set) var repeatMode: RepeatMode = .off
    @Published private(set) var spectrum: SpectrumFrame? = nil
    @Published var errorMessage: String? = nil
    @Published var volume: Double = 0.9 {
        didSet {
            let clamped = min(1.0, max(0.0, volume))
            if abs(clamped - volume) > 0.0001 {
                volume = clamped
                return
            }
            playerNode.volume = Float(clamped)
            notifyState()
        }
    }

    /// Called after playback, queue, seek or volume state changes.
    var onStateChange: (() -> Void)?
    /// Called when a new local track starts (for history sync).
    var onTrackStarted: ((LocalTrack) -> Void)?

    private let engine = AVAudioEngine()
    private let playerNode = AVAudioPlayerNode()
    private var file: AVAudioFile? = nil
    private var queue: HarmoniaQueue? = HarmoniaQueue()
    private var tapAnalyzer: AudioTapAnalyzer? = nil
    private var tapInstalled = false
    private var segmentGeneration = 0

    override init() {
        super.init()
        LocalLibraryFiles.ensureDirectory()
        engine.attach(playerNode)
        playerNode.volume = Float(volume)
        loadLibrary()
        registerRemoteCommands()
        registerNotifications()
    }

    // MARK: Library persistence & import

    private func loadLibrary() {
        guard let data = try? Data(contentsOf: LocalLibraryFiles.indexURL),
              let saved = try? JSONDecoder().decode([LocalTrack].self, from: data) else {
            tracks = []
            return
        }
        tracks = saved.filter { FileManager.default.fileExists(atPath: $0.url.path) }
    }

    private func saveLibrary() {
        guard let data = try? JSONEncoder().encode(tracks) else { return }
        try? data.write(to: LocalLibraryFiles.indexURL, options: .atomic)
    }

    /// Copy picked files into the app's Documents/LocalLibrary folder and
    /// append them to the library. Returns the newly imported tracks.
    func importFiles(_ urls: [URL]) async -> [LocalTrack] {
        var added: [LocalTrack] = []
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer {
                if scoped { url.stopAccessingSecurityScopedResource() }
            }
            do {
                let track = try Self.copyIntoLibrary(url: url)
                tracks.append(track)
                added.append(track)
            } catch {
                errorMessage = "Could not import \(url.lastPathComponent)."
            }
        }
        if !added.isEmpty {
            saveLibrary()
            rebuildQueueKeepingCurrent()
        }
        return added
    }

    @discardableResult
    func importIncomingFile(from url: URL) -> Bool {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
            let track = try Self.copyIntoLibrary(url: url)
            tracks.append(track)
            saveLibrary()
            rebuildQueueKeepingCurrent()
            return true
        } catch {
            errorMessage = "Could not import \(url.lastPathComponent)."
            return false
        }
    }

    private static func copyIntoLibrary(url: URL) throws -> LocalTrack {
        LocalLibraryFiles.ensureDirectory()
        let ext = url.pathExtension.isEmpty ? "audio" : url.pathExtension.lowercased()
        let id = UUID().uuidString
        let fileName = "\(id).\(ext)"
        let destination = LocalLibraryFiles.directory.appendingPathComponent(fileName)
        if FileManager.default.fileExists(atPath: destination.path) {
            try FileManager.default.removeItem(at: destination)
        }
        try FileManager.default.copyItem(at: url, to: destination)
        return makeLocalTrack(id: id, fileName: fileName, url: destination, fallbackTitle: url.deletingPathExtension().lastPathComponent)
    }

    private static func makeLocalTrack(id: String, fileName: String, url: URL, fallbackTitle: String) -> LocalTrack {
        var duration = 0
        if let audioFile = try? AVAudioFile(forReading: url), audioFile.processingFormat.sampleRate > 0 {
            duration = Int((Double(audioFile.length) / audioFile.processingFormat.sampleRate * 1000.0).rounded())
        }
        var title = fallbackTitle
        var artist = ""
        var album = ""
        var artwork: Data? = nil
        let asset = AVURLAsset(url: url)
        for item in asset.commonMetadata {
            if item.commonKey == .commonKeyTitle, let value = item.stringValue, !value.isEmpty {
                title = value
            } else if item.commonKey == .commonKeyArtist, let value = item.stringValue, !value.isEmpty {
                artist = value
            } else if item.commonKey == .commonKeyAlbumName, let value = item.stringValue, !value.isEmpty {
                album = value
            } else if item.commonKey == .commonKeyArtwork, let data = item.dataValue {
                artwork = data
            }
        }
        return LocalTrack(
            id: id,
            file_name: fileName,
            title: title,
            artist: artist,
            album: album,
            duration_ms: duration,
            artwork_data: artwork
        )
    }

    // MARK: Derived state

    var currentTrack: LocalTrack? {
        guard let index = currentTrackIndex, tracks.indices.contains(index) else { return nil }
        return tracks[index]
    }

    func currentPositionMs() -> Double {
        guard isActive else { return 0 }
        if isPlaying {
            let elapsed = Double(max(0, harmoniaNowMs() - anchorTimestampMs))
            return min(Double(durationMs), max(0, anchorPositionMs + elapsed))
        }
        return min(Double(durationMs), max(0, anchorPositionMs))
    }

    // MARK: Transport

    func playList(startAt index: Int) {
        guard tracks.indices.contains(index) else { return }
        let ids = tracks.map { $0.id }
        queue?.replace(
            items: ids,
            startAt: index,
            shuffle: shuffle,
            repeatMode: repeatMode,
            seed: UInt64.random(in: 1...UInt64.max)
        )
        startTrack(at: index)
    }

    func play(trackID: String) {
        guard let index = tracks.firstIndex(where: { $0.id == trackID }) else { return }
        playList(startAt: index)
    }

    func togglePlayPause() {
        if isActive {
            if isPlaying {
                pause()
            } else {
                resume()
            }
        } else if let index = currentTrackIndex, tracks.indices.contains(index) {
            startTrack(at: index)
        } else if let first = tracks.indices.first {
            playList(startAt: first)
        }
    }

    func pause() {
        guard isActive, isPlaying else { return }
        anchorPositionMs = currentPositionMs()
        anchorTimestampMs = harmoniaNowMs()
        playerNode.pause()
        isPlaying = false
        notifyState()
    }

    func resume() {
        guard isActive else {
            if let index = currentTrackIndex, tracks.indices.contains(index) {
                startTrack(at: index)
            } else if let first = tracks.indices.first {
                playList(startAt: first)
            }
            return
        }
        if anchorPositionMs >= Double(durationMs) - 120 {
            anchorPositionMs = 0
            anchorTimestampMs = harmoniaNowMs()
            scheduleSegment(fromMs: 0, autoPlay: true)
        } else {
            playerNode.play()
            anchorTimestampMs = harmoniaNowMs()
        }
        isPlaying = true
        notifyState()
    }

    func seek(toMs milliseconds: Double) {
        guard isActive else { return }
        let target = min(max(0, milliseconds), Double(durationMs))
        anchorPositionMs = target
        anchorTimestampMs = harmoniaNowMs()
        scheduleSegment(fromMs: target, autoPlay: isPlaying)
        notifyState()
    }

    func skipNext() {
        guard isActive else { return }
        advance(manual: true)
    }

    func skipPrevious() {
        guard isActive else { return }
        if currentPositionMs() > 3000 {
            seek(toMs: 0)
            return
        }
        if let previous = queue?.previous() {
            startTrack(at: previous)
        } else {
            seek(toMs: 0)
        }
    }

    func setShuffle(_ enabled: Bool) {
        guard shuffle != enabled else { return }
        shuffle = enabled
        if let current = queue?.setShuffle(enabled, seed: UInt64.random(in: 1...UInt64.max)) {
            if isActive, current != currentTrackIndex, let index = currentTrackIndex, tracks.indices.contains(index) {
                // The Rust queue keeps the current item first when shuffling,
                // so this should only happen before playback starts.
                _ = queue?.jump(to: index)
            }
        }
        notifyState()
    }

    func cycleRepeat() {
        repeatMode = repeatMode.next
        queue?.setRepeat(repeatMode)
        notifyState()
    }

    func stop() {
        segmentGeneration += 1
        playerNode.stop()
        if engine.isRunning {
            engine.stop()
        }
        if tapInstalled {
            engine.mainMixerNode.removeTap(onBus: 0)
            tapInstalled = false
        }
        tapAnalyzer = nil
        file = nil
        isActive = false
        isPlaying = false
        currentTrackIndex = nil
        anchorPositionMs = 0
        anchorTimestampMs = harmoniaNowMs()
        durationMs = 0
        spectrum = nil
        notifyState()
    }

    // MARK: Engine & scheduling

    private func startTrack(at index: Int) {
        guard tracks.indices.contains(index) else {
            finishQueue()
            return
        }
        let track = tracks[index]
        do {
            let audioFile = try AVAudioFile(forReading: track.url)
            try configureEngine(file: audioFile)
            file = audioFile
            currentTrackIndex = index
            let computed = audioFile.processingFormat.sampleRate > 0
                ? Int((Double(audioFile.length) / audioFile.processingFormat.sampleRate * 1000.0).rounded())
                : 0
            durationMs = track.duration_ms > 0 ? track.duration_ms : computed
            anchorPositionMs = 0
            anchorTimestampMs = harmoniaNowMs()
            isActive = true
            isPlaying = true
            scheduleSegment(fromMs: 0, autoPlay: true)
            spectrum = nil
            notifyState()
            onTrackStarted?(track)
        } catch {
            errorMessage = "Could not play \(track.title)."
            finishQueue()
        }
    }

    private func configureEngine(file: AVAudioFile) throws {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playback, mode: .default, options: [])
        try session.setActive(true)

        if engine.isRunning {
            engine.stop()
        }
        playerNode.stop()
        engine.disconnectNodeOutput(playerNode)
        engine.connect(playerNode, to: engine.mainMixerNode, format: file.processingFormat)

        if tapInstalled {
            engine.mainMixerNode.removeTap(onBus: 0)
            tapInstalled = false
        }
        tapAnalyzer = nil
        if let tap = AudioTapAnalyzer() {
            tapAnalyzer = tap
            engine.mainMixerNode.installTap(onBus: 0, bufferSize: 2048, format: nil) { [weak self] buffer, _ in
                guard let frame = tap.process(buffer) else { return }
                Task { @MainActor [weak self] in
                    self?.spectrum = frame
                }
            }
            tapInstalled = true
        }
        playerNode.volume = Float(volume)
        engine.prepare()
        try engine.start()
    }

    private func scheduleSegment(fromMs milliseconds: Double, autoPlay: Bool) {
        guard let file else { return }
        let sampleRate = file.processingFormat.sampleRate
        let totalFrames = file.length
        guard sampleRate > 0, totalFrames > 0 else { return }
        let requested = AVAudioFramePosition((max(0, milliseconds) / 1000.0) * sampleRate)
        let startFrame = max(0, min(totalFrames - 1, requested))
        let remaining = totalFrames - startFrame
        let frameCount = AVAudioFrameCount(min(remaining, AVAudioFramePosition(UInt32.max)))
        guard frameCount > 0 else { return }

        segmentGeneration += 1
        let generation = segmentGeneration
        playerNode.stop()
        playerNode.scheduleSegment(
            file,
            startingFrame: startFrame,
            frameCount: frameCount,
            at: nil,
            completionCallbackType: .dataPlayedBack
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.handleSegmentFinished(generation: generation)
            }
        }
        if autoPlay {
            playerNode.play()
        }
    }

    private func handleSegmentFinished(generation: Int) {
        guard generation == segmentGeneration, isActive, isPlaying else { return }
        advance(manual: false)
    }

    private func advance(manual: Bool) {
        if let next = queue?.next(manual: manual), tracks.indices.contains(next) {
            startTrack(at: next)
            return
        }
        if manual {
            seek(toMs: 0)
        } else {
            finishQueue()
        }
    }

    private func finishQueue() {
        segmentGeneration += 1
        playerNode.stop()
        isPlaying = false
        isActive = false
        if durationMs > 0 {
            anchorPositionMs = Double(durationMs)
        }
        anchorTimestampMs = harmoniaNowMs()
        spectrum = nil
        notifyState()
    }

    private func rebuildQueueKeepingCurrent() {
        guard let queue else { return }
        let ids = tracks.map { $0.id }
        if let current = currentTrackIndex, tracks.indices.contains(current) {
            queue.replace(
                items: ids,
                startAt: current,
                shuffle: shuffle,
                repeatMode: repeatMode,
                seed: UInt64.random(in: 1...UInt64.max)
            )
        } else {
            queue.replace(items: ids, startAt: nil, shuffle: false, repeatMode: repeatMode, seed: 1)
        }
    }

    // MARK: Snapshot & remote commands

    func makeSnapshot(ownerId: String, ownerName: String) -> PlaybackSnapshot? {
        guard isActive, let index = currentTrackIndex, tracks.indices.contains(index) else { return nil }
        let track = tracks[index]
        var queueSnapshot = QueueSnapshot()
        if let queue {
            queueSnapshot.upcoming = queue.upcoming().compactMap { itemIndex in
                guard tracks.indices.contains(itemIndex) else { return nil }
                let item = tracks[itemIndex]
                return QueueEntry(uid: item.id, source: "local", track: item.asTrack())
            }
            queueSnapshot.previous = queue.played().compactMap { itemIndex in
                guard tracks.indices.contains(itemIndex) else { return nil }
                let item = tracks[itemIndex]
                return QueueEntry(uid: item.id, source: "local", track: item.asTrack())
            }
        }
        var snapshot = PlaybackSnapshot()
        snapshot.owner_device_id = ownerId
        snapshot.owner_device_name = ownerName
        snapshot.source = .local
        snapshot.status = isPlaying ? .playing : .paused
        snapshot.track = track.asTrack()
        snapshot.context = ContextRef(uri: "local:library", kind: "local", title: "Local files", cover_url: nil)
        snapshot.position = PositionAnchor(
            position_ms: UInt64(max(0, anchorPositionMs.rounded())),
            timestamp_ms: anchorTimestampMs,
            speed: isPlaying ? 1.0 : 0.0
        )
        snapshot.volume = Int((min(1.0, max(0.0, volume)) * 100.0).rounded())
        snapshot.shuffle = shuffle
        snapshot.repeat = repeatMode
        snapshot.queue = queueSnapshot
        return snapshot
    }

    /// Applies a remote-control command when local playback is the active
    /// owner. Returns false when the command cannot be served by local files.
    func applyRemoteCommand(_ command: PlayerCommand) -> Bool {
        guard isActive else { return false }
        switch command {
        case .play(let uri):
            if let uri, !uri.hasPrefix("local:") { return false }
            resume()
            return true
        case .pause:
            pause()
            return true
        case .next:
            skipNext()
            return true
        case .previous:
            skipPrevious()
            return true
        case .seek(let positionMs):
            seek(toMs: Double(positionMs))
            return true
        case .setVolume(let newVolume):
            volume = Double(min(100, max(0, newVolume))) / 100.0
            return true
        case .setShuffle(let enabled):
            setShuffle(enabled)
            return true
        case .setRepeat(let mode):
            repeatMode = mode
            queue?.setRepeat(mode)
            notifyState()
            return true
        case .addToQueue:
            return false
        case .activate, .deactivate:
            return false
        }
    }

    private func notifyState() {
        updateNowPlayingInfo()
        onStateChange?()
    }

    // MARK: Now Playing & remote command center

    private func registerRemoteCommands() {
        let center = MPRemoteCommandCenter.shared()
        center.playCommand.isEnabled = true
        center.pauseCommand.isEnabled = true
        center.togglePlayPauseCommand.isEnabled = true
        center.nextTrackCommand.isEnabled = true
        center.previousTrackCommand.isEnabled = true
        center.changePlaybackPositionCommand.isEnabled = true

        center.playCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.resume() }
            return .success
        }
        center.pauseCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.pause() }
            return .success
        }
        center.togglePlayPauseCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.togglePlayPause() }
            return .success
        }
        center.nextTrackCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.skipNext() }
            return .success
        }
        center.previousTrackCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.skipPrevious() }
            return .success
        }
        center.changePlaybackPositionCommand.addTarget { [weak self] event in
            guard let positionEvent = event as? MPChangePlaybackPositionCommandEvent else {
                return .commandFailed
            }
            let targetMs = positionEvent.positionTime * 1000.0
            Task { @MainActor [weak self] in self?.seek(toMs: targetMs) }
            return .success
        }
    }

    private func registerNotifications() {
        _ = NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification,
            object: nil,
            queue: .main
        ) { [weak self] notification in
            let rawType = (notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt) ?? 0
            let rawOptions = (notification.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt) ?? 0
            Task { @MainActor [weak self] in
                guard let self else { return }
                if AVAudioSession.InterruptionType(rawValue: rawType) == .began {
                    if self.isPlaying { self.pause() }
                } else if AVAudioSession.InterruptionType(rawValue: rawType) == .ended {
                    let options = AVAudioSession.InterruptionOptions(rawValue: rawOptions)
                    if options.contains(.shouldResume), self.isActive, !self.isPlaying {
                        try? AVAudioSession.sharedInstance().setActive(true)
                        self.resume()
                    }
                }
            }
        }
    }

    private func updateNowPlayingInfo() {
        guard isActive, let track = currentTrack else {
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
            MPNowPlayingInfoCenter.default().playbackState = .stopped
            return
        }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: track.title,
            MPMediaItemPropertyArtist: track.displayArtist,
            MPMediaItemPropertyAlbumTitle: track.displayAlbum,
            MPMediaItemPropertyPlaybackDuration: Double(durationMs) / 1000.0,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: currentPositionMs() / 1000.0,
            MPNowPlayingInfoPropertyPlaybackRate: isPlaying ? 1.0 : 0.0
        ]
        if let data = track.artwork_data, let image = UIImage(data: data) {
            let artwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            info[MPMediaItemPropertyArtwork] = artwork
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        MPNowPlayingInfoCenter.default().playbackState = isPlaying ? .playing : .paused
    }
}
