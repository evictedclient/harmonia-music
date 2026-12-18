import AVFoundation
import Combine
import Foundation

/// Plays songs from the Harmonia server library on this iPhone. Songs are
/// downloaded to the app cache first and played with AVPlayer, so no desktop
/// or Spotify is needed. Visuals use baked frames from the server.
@MainActor
final class ServerLibraryPlayer: NSObject, ObservableObject {
    @Published private(set) var currentTrack: LibraryTrack? = nil
    @Published private(set) var playlist: [LibraryTrack] = []
    @Published private(set) var currentIndex: Int? = nil
    @Published private(set) var isActive = false
    @Published private(set) var isPlaying = false
    @Published private(set) var durationMs: Int = 0
    @Published private(set) var shuffle = false
    @Published private(set) var repeatMode: RepeatMode = .off
    @Published var loadingTrackId: String? = nil
    @Published var errorMessage: String? = nil
    @Published var volume: Double = 0.9 {
        didSet {
            let clamped = min(1.0, max(0.0, volume))
            if abs(clamped - volume) > 0.0001 {
                volume = clamped
                return
            }
            player?.volume = Float(clamped)
            notifyState()
        }
    }

    /// Called after playback, queue, seek or volume state changes.
    var onStateChange: (() -> Void)? = nil
    /// Called when a library track starts (for history sync and baked visuals).
    var onTrackStarted: ((LibraryTrack) -> Void)? = nil
    /// Called when the current track reaches its end.
    var onTrackEnded: (() -> Void)? = nil
    var onNextRequest: (() -> Void)? = nil
    var onPreviousRequest: (() -> Void)? = nil
    var onPlayRequest: ((LibraryTrack) -> Void)? = nil

    private var player: AVPlayer? = nil
    private var timeObserver: Any? = nil
    private var endObserver: NSObjectProtocol? = nil
    private var timeControlObservation: NSKeyValueObservation? = nil
    private var itemStatusObservation: NSKeyValueObservation? = nil
    private var anchorPositionMs: Double = 0
    private var anchorTimestampMs: Int64 = 0
    private var isSeeking = false

    override init() {
        super.init()
    }

    // MARK: - Playback

    func beginPlayback(track: LibraryTrack, playlist: [LibraryTrack], fileURL: URL, autoplay: Bool = true) {
        configureSession()
        let list = playlist.isEmpty ? [track] : playlist
        self.playlist = list
        self.currentIndex = list.firstIndex(where: { $0.id == track.id }) ?? 0
        teardownPlayer()
        loadingTrackId = nil
        errorMessage = nil
        let item = AVPlayerItem(url: fileURL)
        let nextPlayer = AVPlayer(playerItem: item)
        nextPlayer.volume = Float(min(1.0, max(0.0, volume)))
        nextPlayer.automaticallyWaitsToMinimizeStalling = true
        player = nextPlayer
        currentTrack = track
        durationMs = track.durationMsInt
        anchorPositionMs = 0
        anchorTimestampMs = harmoniaNowMs()
        isActive = true
        isPlaying = autoplay
        attachObservers(player: nextPlayer, item: item)
        if autoplay {
            nextPlayer.play()
        }
        onTrackStarted?(track)
        notifyState()
    }

    private func configureSession() {
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, mode: .default, options: [])
        try? session.setActive(true)
    }

    private func attachObservers(player: AVPlayer, item: AVPlayerItem) {
        let interval = CMTime(seconds: 0.5, preferredTimescale: 600)
        timeObserver = player.addPeriodicTimeObserver(forInterval: interval, queue: .main) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, self.isActive, !self.isSeeking else { return }
                self.anchorPositionMs = self.currentPositionMs()
                self.anchorTimestampMs = harmoniaNowMs()
            }
        }
        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime,
            object: item,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.handleTrackEnded()
            }
        }
        itemStatusObservation = item.observe(\.status, options: [.new]) { [weak self] observed, _ in
            guard observed.status == .failed else { return }
            Task { @MainActor [weak self] in
                guard let self, self.isActive else { return }
                self.isPlaying = false
                self.errorMessage = "This song cannot be played on this iPhone."
                self.notifyState()
            }
        }
        timeControlObservation = player.observe(\.timeControlStatus, options: [.new]) { [weak self] observed, _ in
            let playing = observed.timeControlStatus == .playing
            Task { @MainActor [weak self] in
                guard let self, self.isActive, !self.isSeeking else { return }
                if self.isPlaying != playing {
                    self.isPlaying = playing
                    if !playing {
                        self.anchorPositionMs = self.currentPositionMs()
                        self.anchorTimestampMs = harmoniaNowMs()
                    }
                    self.notifyState()
                }
            }
        }
    }

    private func handleTrackEnded() {
        guard isActive else { return }
        isPlaying = false
        anchorPositionMs = Double(durationMs)
        anchorTimestampMs = harmoniaNowMs()
        notifyState()
        onTrackEnded?()
    }

    func currentPositionMs() -> Double {
        guard isActive else { return 0 }
        if let player {
            let seconds = player.currentTime().seconds
            if seconds.isFinite, seconds >= 0 {
                let ms = seconds * 1000.0
                if durationMs > 0 {
                    return min(Double(durationMs), max(0, ms))
                }
                return max(0, ms)
            }
        }
        return anchorPositionMs
    }

    func togglePlayPause() {
        guard isActive else { return }
        if isPlaying {
            pause()
        } else {
            resume()
        }
    }

    func pause() {
        guard isActive else { return }
        anchorPositionMs = currentPositionMs()
        anchorTimestampMs = harmoniaNowMs()
        player?.pause()
        if isPlaying {
            isPlaying = false
            notifyState()
        }
    }

    func resume() {
        guard isActive else { return }
        if durationMs > 0, anchorPositionMs >= Double(durationMs) - 120 {
            seek(toMs: 0)
        }
        anchorTimestampMs = harmoniaNowMs()
        player?.play()
        if !isPlaying {
            isPlaying = true
            notifyState()
        }
    }

    func seek(toMs milliseconds: Double) {
        guard isActive else { return }
        let upper = durationMs > 0 ? Double(durationMs) : milliseconds
        let target = min(max(0, milliseconds), upper)
        anchorPositionMs = target
        anchorTimestampMs = harmoniaNowMs()
        isSeeking = true
        let time = CMTime(seconds: target / 1000.0, preferredTimescale: 600)
        player?.seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.isSeeking = false
            }
        }
        notifyState()
    }

    func restartCurrent() {
        guard isActive else { return }
        seek(toMs: 0)
        if !isPlaying {
            resume()
        } else {
            player?.play()
        }
    }

    func nextTrack(wrap: Bool) -> LibraryTrack? {
        guard let index = currentIndex, !playlist.isEmpty else { return nil }
        if index + 1 < playlist.count {
            return playlist[index + 1]
        }
        return wrap ? playlist.first : nil
    }

    func previousTrack() -> LibraryTrack? {
        guard let index = currentIndex, !playlist.isEmpty, index > 0 else { return nil }
        return playlist[index - 1]
    }

    func setShuffle(_ enabled: Bool) {
        guard shuffle != enabled else { return }
        shuffle = enabled
        if enabled, let index = currentIndex, playlist.count > 2, index < playlist.count {
            let current = playlist[index]
            let rest = playlist.enumerated().filter { $0.offset != index }.map { $0.element }
            playlist = [current] + rest.shuffled()
            currentIndex = 0
        }
        notifyState()
    }

    func setRepeatMode(_ mode: RepeatMode) {
        repeatMode = mode
        notifyState()
    }

    func finish() {
        teardownPlayer()
        isActive = false
        isPlaying = false
        currentTrack = nil
        currentIndex = nil
        durationMs = 0
        anchorPositionMs = 0
        anchorTimestampMs = harmoniaNowMs()
        notifyState()
    }

    func stop() {
        playlist = []
        finish()
    }

    private func teardownPlayer() {
        if let observer = timeObserver, let activePlayer = player {
            activePlayer.removeTimeObserver(observer)
        }
        timeObserver = nil
        if let endObserver {
            NotificationCenter.default.removeObserver(endObserver)
        }
        endObserver = nil
        timeControlObservation?.invalidate()
        timeControlObservation = nil
        itemStatusObservation?.invalidate()
        itemStatusObservation = nil
        player?.pause()
        player = nil
        loadingTrackId = nil
    }

    private func notifyState() {
        onStateChange?()
    }

    // MARK: - Snapshot & remote commands

    func makeSnapshot(ownerId: String, ownerName: String) -> PlaybackSnapshot? {
        guard isActive, let track = currentTrack else { return nil }
        var snapshot = PlaybackSnapshot()
        snapshot.owner_device_id = ownerId
        snapshot.owner_device_name = ownerName
        snapshot.source = .local
        snapshot.status = isPlaying ? .playing : .paused
        snapshot.track = track.asTrack()
        snapshot.context = ContextRef(uri: "library:all", kind: "library", title: "Harmonia library", cover_url: nil)
        snapshot.position = PositionAnchor(
            position_ms: UInt64(max(0, anchorPositionMs.rounded())),
            timestamp_ms: anchorTimestampMs,
            speed: isPlaying ? 1.0 : 0.0
        )
        snapshot.volume = Int((min(1.0, max(0.0, volume)) * 100.0).rounded())
        snapshot.shuffle = shuffle
        snapshot.repeat = repeatMode
        var queue = QueueSnapshot()
        if let index = currentIndex {
            queue.upcoming = playlist.dropFirst(index + 1).prefix(20).map { item in
                QueueEntry(uid: item.id, source: "library", track: item.asTrack())
            }
        }
        snapshot.queue = queue
        return snapshot
    }

    /// Applies a remote-control command from another synced device. Returns
    /// false when this player cannot serve the command.
    func applyRemoteCommand(_ command: PlayerCommand) -> Bool {
        guard isActive else { return false }
        switch command {
        case .play(let uri):
            if let uri {
                guard uri.hasPrefix("library:") else { return false }
                if let match = playlist.first(where: { $0.uri == uri }) {
                    if match.id == currentTrack?.id {
                        resume()
                    } else {
                        onPlayRequest?(match)
                    }
                    return true
                }
                return false
            }
            resume()
            return true
        case .pause:
            pause()
            return true
        case .next:
            onNextRequest?()
            return true
        case .previous:
            onPreviousRequest?()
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
            setRepeatMode(mode)
            return true
        case .addToQueue:
            return false
        case .activate, .deactivate:
            return false
        }
    }
}
