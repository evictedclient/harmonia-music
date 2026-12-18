import Foundation
import MediaPlayer
import UIKit

/// Accepts only trimmed HTTPS URLs with a host and at most 2048 characters.
func normalizedCoverURL(_ raw: String?) -> String? {
    guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
          !trimmed.isEmpty,
          trimmed.count <= 2048,
          let url = URL(string: trimmed),
          url.scheme?.lowercased() == "https",
          let host = url.host,
          !host.isEmpty else { return nil }
    return trimmed
}

/// One snapshot of what the system Now Playing panel should show.
struct SystemNowPlayingItem {
    let key: String
    let title: String
    let artist: String
    let album: String
    let durationMs: Double
    let positionMs: Double
    let isPlaying: Bool
    let coverURL: String?
    let artworkData: Data?
}

/// Publishes the current track to iOS Now Playing / Lock Screen / Control
/// Center for every playback route (local files, Spotify Connect target and
/// PC-owned playback) and sends lock-screen commands back to the app.
@MainActor
final class SystemNowPlaying {
    var onPlay: (() -> Void)?
    var onPause: (() -> Void)?
    var onTogglePlayPause: (() -> Void)?
    var onNext: (() -> Void)?
    var onPrevious: (() -> Void)?
    var onSeek: ((Double) -> Void)?

    private var currentKey: String?
    private var currentItem: SystemNowPlayingItem?
    private var currentCoverURL: String?
    private var artworkTask: Task<Void, Never>?
    private var artworkCache: [String: UIImage] = [:]
    private var commandsRegistered = false

    init() {
        registerCommands()
    }

    // MARK: - Public updates

    func update(_ item: SystemNowPlayingItem?) {
        guard let item else {
            clear()
            return
        }
        let keyChanged = currentKey != item.key
        if keyChanged {
            currentKey = item.key
            artworkTask?.cancel()
            artworkTask = nil
            currentCoverURL = nil
        }
        publish(item)
        if keyChanged {
            loadArtworkIfNeeded(for: item)
        }
    }

    func clear() {
        artworkTask?.cancel()
        artworkTask = nil
        currentKey = nil
        currentItem = nil
        currentCoverURL = nil
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        MPNowPlayingInfoCenter.default().playbackState = .stopped
    }

    // MARK: - Now Playing info

    private func publish(_ item: SystemNowPlayingItem) {
        currentItem = item
        var info = baseInfo(for: item)
        if let image = resolveArtwork(for: item) {
            info[MPMediaItemPropertyArtwork] = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        MPNowPlayingInfoCenter.default().playbackState = item.isPlaying ? .playing : .paused
    }

    private func baseInfo(for item: SystemNowPlayingItem) -> [String: Any] {
        var info: [String: Any] = [
            MPNowPlayingInfoPropertyElapsedPlaybackTime: max(0, item.positionMs) / 1000.0,
            MPNowPlayingInfoPropertyPlaybackRate: item.isPlaying ? 1.0 : 0.0
        ]
        if !item.title.isEmpty {
            info[MPMediaItemPropertyTitle] = item.title
        }
        if !item.artist.isEmpty {
            info[MPMediaItemPropertyArtist] = item.artist
        }
        if !item.album.isEmpty {
            info[MPMediaItemPropertyAlbumTitle] = item.album
        }
        if item.durationMs > 0 {
            info[MPMediaItemPropertyPlaybackDuration] = item.durationMs / 1000.0
        }
        return info
    }

    private func resolveArtwork(for item: SystemNowPlayingItem) -> UIImage? {
        if let data = item.artworkData, let image = UIImage(data: data) {
            return image
        }
        if let raw = normalizedCoverURL(item.coverURL), let cached = artworkCache[raw] {
            return cached
        }
        return nil
    }

    // MARK: - Cover artwork

    private func loadArtworkIfNeeded(for item: SystemNowPlayingItem) {
        if item.artworkData != nil { return }
        guard let raw = normalizedCoverURL(item.coverURL) else { return }
        if artworkCache[raw] != nil { return }
        if currentCoverURL == raw { return }
        guard let url = URL(string: raw) else { return }
        currentCoverURL = raw
        let key = item.key
        artworkTask = Task { @MainActor [weak self] in
            var request = URLRequest(url: url, timeoutInterval: 12)
            request.httpMethod = "GET"
            request.setValue(
                "Harmonia/\(HarmoniaAppVersion.string) (https://github.com/evictedclient/harmonia-music)",
                forHTTPHeaderField: "User-Agent"
            )
            guard let (data, response) = try? await URLSession.shared.data(for: request),
                  let http = response as? HTTPURLResponse,
                  (200..<300).contains(http.statusCode),
                  let image = UIImage(data: data) else { return }
            guard !Task.isCancelled, let self, self.currentKey == key else { return }
            if self.artworkCache.count >= 24 {
                self.artworkCache.removeAll()
            }
            self.artworkCache[raw] = image
            guard let current = self.currentItem else { return }
            var info = self.baseInfo(for: current)
            info[MPMediaItemPropertyArtwork] = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        }
    }

    // MARK: - Remote command center

    private func registerCommands() {
        guard !commandsRegistered else { return }
        commandsRegistered = true
        let center = MPRemoteCommandCenter.shared()
        center.playCommand.isEnabled = true
        center.pauseCommand.isEnabled = true
        center.togglePlayPauseCommand.isEnabled = true
        center.nextTrackCommand.isEnabled = true
        center.previousTrackCommand.isEnabled = true
        center.changePlaybackPositionCommand.isEnabled = true
        center.skipForwardCommand.isEnabled = false
        center.skipBackwardCommand.isEnabled = false

        center.playCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.onPlay?() }
            return .success
        }
        center.pauseCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.onPause?() }
            return .success
        }
        center.togglePlayPauseCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.onTogglePlayPause?() }
            return .success
        }
        center.nextTrackCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.onNext?() }
            return .success
        }
        center.previousTrackCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in self?.onPrevious?() }
            return .success
        }
        center.changePlaybackPositionCommand.addTarget { [weak self] event in
            guard let positionEvent = event as? MPChangePlaybackPositionCommandEvent else {
                return .commandFailed
            }
            let targetMs = positionEvent.positionTime * 1000.0
            Task { @MainActor [weak self] in self?.onSeek?(targetMs) }
            return .success
        }
    }
}
