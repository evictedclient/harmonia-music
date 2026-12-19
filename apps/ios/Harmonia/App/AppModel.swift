import AuthenticationServices
import Combine
import Foundation
import UIKit

enum ToastLevel {
    case info, success, warn, error
}

struct ToastMessage: Identifiable, Equatable {
    let id = UUID()
    let level: ToastLevel
    let text: String
}

enum ActiveRoute {
    case local
    case library
    case connect(ConnectDevice)
    case remote
    case none
}

/// A Spotify item to start on this iPhone through the official Spotify app.
private enum SpotifyPhoneRequest {
    case track(String)
    case context(String, shuffle: Bool)
    case tracks([String], shuffle: Bool)
}

@MainActor
final class AppModel: ObservableObject {
    let api: APIClient
    let socket: SyncSocket
    let localPlayer: LocalAudioPlayer
    let libraryPlayer: ServerLibraryPlayer
    let remoteVisualizer: RemoteVisualizerFeed
    let lyrics: LyricsController
    private let systemNowPlaying: SystemNowPlaying
    private let store: SessionStore

    @Published var baseURL: String
    @Published var session: TokenPair? {
        didSet {
            if session == nil, connectTarget != nil {
                connectTarget = nil
            }
        }
    }
    @Published var me: MeResponse?
    @Published var devices: [DeviceSummary] = []
    @Published var wsConnected: Bool = false
    @Published var settings: HarmoniaSettings
    @Published var playback: PlaybackSnapshot? = nil {
        didSet {
            syncSystemNowPlaying()
        }
    }
    @Published var connectDevices: [ConnectDevice] = []
    @Published var connectTarget: ConnectDevice? = nil
    @Published var likedURIs: Set<String> = []
    @Published var toast: ToastMessage? = nil
    @Published var authError: String? = nil
    @Published var isSigningIn: Bool = false
    @Published var didBootstrap: Bool = false
    @Published var historyRefreshToken: Int = 0
    @Published var updateInfo: AppUpdateInfo? = nil
    @Published var isCheckingForUpdates: Bool = false
    @Published var updateCheckMessage: String? = nil
    @Published var syncEnabled: Bool = true
    @Published var playbackDeviceId: String? = nil
    @Published var syncBusy: Bool = false
    @Published var serverTracks: [LibraryTrack] = []
    @Published var serverLibraryLoading: Bool = false
    @Published var serverLibraryError: String? = nil
    @Published var bakedVisualizerReady: Bool = false
    @Published var bakedVisualizerFailed: Bool = false

    private var cancellables = Set<AnyCancellable>()
    private var settingsUpdatedAt: Int64 = 0
    private var pendingSettingsPublish = false
    private var settingsPublishTask: Task<Void, Never>? = nil
    private var reconnectAttempt = 0
    private var reconnectTask: Task<Void, Never>? = nil
    private var phonePollTask: Task<Void, Never>? = nil
    private var toastTask: Task<Void, Never>? = nil
    private var authContext: WebAuthContext? = nil
    private var didRestoreOwnership = false
    private var pendingSpotifyAdopt = false
    private var lastPhoneTrackURI: String? = nil
    private var lastServerRevision: UInt64 = 0
    private var phoneUpcoming: [QueueEntry] = []
    private var serverClockOffsetMs: Int64 = 0
    private var visualizerWatching = false
    private var visualizerScreenActive = false
    private var didNotifyUpdate = false
    private var bakedVisualizers: [String: BakedVisualizerData] = [:]
    private var bakedOrder: [String] = []
    private var bakedLoopTask: Task<Void, Never>? = nil
    private var libraryPlaybackSeq: UInt64 = 0

    init(store: SessionStore = .shared) {
        self.store = store
        self.api = APIClient(store: store)
        self.socket = SyncSocket()
        self.localPlayer = LocalAudioPlayer()
        self.libraryPlayer = ServerLibraryPlayer()
        self.remoteVisualizer = RemoteVisualizerFeed()
        self.lyrics = LyricsController()
        self.systemNowPlaying = SystemNowPlaying()
        self.baseURL = store.baseURL
        let savedTokens = store.loadTokens()
        self.session = savedTokens
        if let savedTokens {
            self.me = MeResponse(
                account: savedTokens.account,
                spotify: savedTokens.spotify,
                devices: [savedTokens.device],
                current_device_id: savedTokens.device.id,
                server_time: savedTokens.server_time
            )
            self.devices = [savedTokens.device]
        }
        let cached = (store.loadSettings() ?? HarmoniaSettings()).sanitized()
        self.settings = cached

        localPlayer.onStateChange = { [weak self] in
            self?.handleLocalPlayerChange()
        }
        localPlayer.onTrackStarted = { [weak self] track in
            self?.handleLocalTrackStarted(track)
        }
        libraryPlayer.onStateChange = { [weak self] in
            self?.handleLibraryPlayerChange()
        }
        libraryPlayer.onTrackStarted = { [weak self] track in
            self?.handleLibraryTrackStarted(track)
        }
        libraryPlayer.onTrackEnded = { [weak self] in
            self?.skipLibraryNext(manual: false)
        }
        libraryPlayer.onNextRequest = { [weak self] in
            self?.skipNext()
        }
        libraryPlayer.onPreviousRequest = { [weak self] in
            self?.skipPrevious()
        }
        libraryPlayer.onPlayRequest = { [weak self] track in
            guard let self else { return }
            self.playServerTrack(track, in: self.libraryPlayer.playlist)
        }
        libraryPlayer.objectWillChange
            .sink { [weak self] _ in self?.objectWillChange.send() }
            .store(in: &cancellables)
        lyrics.objectWillChange
            .sink { [weak self] _ in self?.objectWillChange.send() }
            .store(in: &cancellables)
        systemNowPlaying.onPlay = { [weak self] in
            guard let self, self.hasActivePlayback, !self.isPlaying else { return }
            self.togglePlayPause()
        }
        systemNowPlaying.onPause = { [weak self] in
            guard let self, self.hasActivePlayback, self.isPlaying else { return }
            self.togglePlayPause()
        }
        systemNowPlaying.onTogglePlayPause = { [weak self] in
            guard let self, self.hasActivePlayback else { return }
            self.togglePlayPause()
        }
        systemNowPlaying.onNext = { [weak self] in
            guard let self, self.hasActivePlayback else { return }
            self.skipNext()
        }
        systemNowPlaying.onPrevious = { [weak self] in
            guard let self, self.hasActivePlayback else { return }
            self.skipPrevious()
        }
        systemNowPlaying.onSeek = { [weak self] targetMs in
            guard let self, self.hasActivePlayback else { return }
            self.seek(toMs: targetMs)
        }
        socket.onMessage = { [weak self] message in
            self?.handleServerMessage(message)
        }
        socket.onStateChange = { [weak self] connected in
            self?.handleSocketState(connected)
        }
        localPlayer.objectWillChange
            .sink { [weak self] _ in self?.objectWillChange.send() }
            .store(in: &cancellables)

        Task { [weak self] in
            guard let self else { return }
            await self.api.setAuthFailureHandler {
                Task { @MainActor [weak self] in
                    self?.handleSessionExpired()
                }
            }
        }
    }

    // MARK: - Computed state

    nonisolated static var appVersion: String {
        HarmoniaAppVersion.string
    }

    var myDeviceId: String? {
        session?.device.id ?? me?.current_device_id
    }

    var myDeviceName: String {
        session?.device.name ?? "This iPhone"
    }

    var accountName: String {
        me?.account.display_name ?? session?.account.display_name ?? "Listener"
    }

    var spotifyProfile: SpotifyProfile? {
        me?.spotify ?? session?.spotify
    }

    var isSignedIn: Bool { session != nil }

    var currentTrack: Track? {
        playback?.track
    }

    var isPlaying: Bool {
        if localPlayer.isActive { return localPlayer.isPlaying }
        if libraryPlayer.isActive { return libraryPlayer.isPlaying }
        return playback?.isPlaying ?? false
    }

    var currentShuffle: Bool {
        if localPlayer.isActive { return localPlayer.shuffle }
        if libraryPlayer.isActive { return libraryPlayer.shuffle }
        return playback?.shuffle ?? false
    }

    var currentRepeat: RepeatMode {
        if localPlayer.isActive { return localPlayer.repeatMode }
        if libraryPlayer.isActive { return libraryPlayer.repeatMode }
        return playback?.repeat ?? .off
    }

    var currentVolumePercent: Int {
        if localPlayer.isActive { return Int((localPlayer.volume * 100.0).rounded()) }
        if libraryPlayer.isActive { return Int((libraryPlayer.volume * 100.0).rounded()) }
        return playback?.volume ?? connectTarget?.volume_percent ?? 60
    }

    /// True when phone playback state should be sent to the shared session.
    var shouldPublishSharedPlayback: Bool {
        guard syncEnabled, let myId = myDeviceId else { return false }
        guard let chosen = playbackDeviceId else { return true }
        return chosen == myId
    }

    /// Device chosen to play the shared session (falls back to the current owner).
    var effectivePlaybackDeviceId: String? {
        if let chosen = playbackDeviceId { return chosen }
        if let owner = playback?.owner_device_id, !owner.isEmpty { return owner }
        return syncEnabled ? myDeviceId : nil
    }

    /// The other device that plays the shared session, if any. While synced the
    /// chosen device is authoritative even when the shared snapshot is empty or
    /// still names an old owner.
    private var remotePlaybackDeviceId: String? {
        guard syncEnabled, let myId = myDeviceId else { return nil }
        if let chosen = playbackDeviceId {
            return chosen == myId ? nil : chosen
        }
        if let owner = playback?.owner_device_id, !owner.isEmpty, owner != myId {
            return owner
        }
        return nil
    }

    var activeRoute: ActiveRoute {
        if localPlayer.isActive { return .local }
        if libraryPlayer.isActive { return .library }
        if let target = connectTarget { return .connect(target) }
        if remotePlaybackDeviceId != nil { return .remote }
        return .none
    }

    var ownerLabel: String {
        if localPlayer.isActive { return "Local files" }
        if libraryPlayer.isActive { return "Harmonia library" }
        if let target = connectTarget { return target.name }
        if let remoteId = remotePlaybackDeviceId {
            if let snapshot = playback, snapshot.owner_device_id == remoteId, !snapshot.owner_device_name.isEmpty {
                return snapshot.owner_device_name
            }
            if let device = devices.first(where: { $0.id == remoteId }) {
                return device.name
            }
            return "Another device"
        }
        if let playback, playback.owner_device_id == myDeviceId, !playback.owner_device_name.isEmpty {
            return playback.owner_device_name
        }
        return "Nothing playing"
    }

    var isRemoteOwner: Bool {
        guard !localPlayer.isActive, !libraryPlayer.isActive, connectTarget == nil else { return false }
        return remotePlaybackDeviceId != nil
    }

    var hasActivePlayback: Bool {
        if localPlayer.isActive { return true }
        if libraryPlayer.isActive { return true }
        return playback?.track != nil && playback?.status != .idle
    }

    func artworkData(for track: Track?) -> Data? {
        guard let track, let local = localPlayer.currentTrack, local.asTrack().uri == track.uri else { return nil }
        return local.artwork_data
    }

    func currentPositionMs() -> Double {
        if localPlayer.isActive {
            return localPlayer.currentPositionMs()
        }
        if libraryPlayer.isActive {
            return libraryPlayer.currentPositionMs()
        }
        guard let snapshot = playback else { return 0 }
        let duration = Double(snapshot.track?.duration_ms ?? 0)
        let now = harmoniaNowMs() + serverClockOffsetMs
        let elapsed = Double(max(0, now - snapshot.position.timestamp_ms)) * max(0, snapshot.position.speed)
        let raw = Double(snapshot.position.position_ms) + elapsed
        if duration > 0 {
            return min(duration, max(0, raw))
        }
        return max(0, raw)
    }

    func currentDurationMs() -> Double {
        if localPlayer.isActive { return Double(localPlayer.durationMs) }
        if libraryPlayer.isActive { return Double(libraryPlayer.durationMs) }
        return Double(playback?.track?.duration_ms ?? 0)
    }

    func progressFraction() -> Double {
        let duration = currentDurationMs()
        guard duration > 0 else { return 0 }
        return min(1.0, max(0.0, currentPositionMs() / duration))
    }

    // MARK: - Launch & session

    func onLaunch() async {
        guard !didBootstrap else { return }
        didBootstrap = true
        if let normalized = APIClient.normalizeBaseURL(baseURL) {
            baseURL = normalized
            store.saveBaseURL(normalized)
        }
        guard session != nil else { return }
        connectSocket()
        await refreshMe()
        Task { [weak self] in
            guard let self, self.session != nil else { return }
            await self.checkForUpdates(silent: true)
        }
    }

    func refreshMe() async {
        guard session != nil else { return }
        do {
            let response = try await api.me()
            me = response
            session?.spotify = response.spotify
            if let updated = session {
                store.saveTokens(updated)
            }
            applyDevices(response.devices)
        } catch {
            // Offline is shown via the sync chip; a 401 is handled by the API
            // client's single-flight refresh or auth failure callback.
        }
    }

    func saveBaseURL(_ raw: String) -> Bool {
        guard let normalized = APIClient.normalizeBaseURL(raw) else { return false }
        baseURL = normalized
        store.saveBaseURL(normalized)
        if session != nil {
            connectSocket()
        }
        return true
    }

    private func applyDevices(_ newDevices: [DeviceSummary]) {
        let currentId = myDeviceId
        if session != nil, let currentId, !newDevices.isEmpty,
           !newDevices.contains(where: { $0.id == currentId }) {
            Task { [weak self] in
                await self?.performSignOut(revoke: false, expired: true, reason: "This iPhone was disconnected.")
            }
            return
        }
        devices = newDevices.map { device in
            var copy = device
            copy.is_current = device.id == currentId
            return copy
        }
        me?.devices = devices
        repairMissingPlaybackDeviceIfNeeded()
    }

    /// If the chosen playback device was revoked, choose this iPhone again so
    /// the shared session does not stay pointed at a device that is gone.
    private func repairMissingPlaybackDeviceIfNeeded() {
        guard syncEnabled, !syncBusy, let myId = myDeviceId,
              let chosen = playbackDeviceId, chosen != myId,
              devices.contains(where: { $0.id == myId }),
              !devices.contains(where: { $0.id == chosen }) else { return }
        syncBusy = true
        Task { [weak self] in
            guard let self else { return }
            do {
                let settings = try await self.api.syncSetDevice(myId)
                self.applySyncSettingsResponse(settings)
            } catch {
                // Best effort; the next sync_state or device list can retry.
            }
            self.syncBusy = false
        }
    }

    private func connectSocket() {
        guard let current = session,
              let url = APIClient.webSocketURL(baseURL: store.baseURL) else { return }
        reconnectTask?.cancel()
        reconnectTask = nil
        let expectedDeviceId = current.device.id
        Task { [weak self] in
            guard let self else { return }
            do {
                let token = try await self.api.validAccessToken()
                guard !Task.isCancelled, self.session?.device.id == expectedDeviceId else { return }
                self.socket.connect(url: url, token: token)
            } catch {
                guard self.session != nil else { return }
                self.scheduleReconnect()
            }
        }
    }

    private func scheduleReconnect() {
        guard session != nil else { return }
        reconnectTask?.cancel()
        reconnectAttempt += 1
        let exponent = Double(min(reconnectAttempt, 4))
        let delaySeconds = min(30.0, pow(2.0, exponent))
        reconnectTask = Task { [weak self] in
            do {
                try await Task.sleep(nanoseconds: UInt64(delaySeconds * 1_000_000_000.0))
            } catch {
                return
            }
            guard let self, !Task.isCancelled, self.session != nil else { return }
            self.connectSocket()
            // Revalidate the session while reconnecting so a device revoked
            // from another device signs out promptly instead of ghosting.
            Task { [weak self] in
                await self?.refreshMe()
            }
        }
    }

    /// Called when the app returns to the foreground. iOS can suspend the
    /// socket while the app is in the background or the phone is locked, so
    /// replace it immediately instead of waiting for a stale ping timeout or a
    /// long reconnect backoff.
    func handleAppBecameActive() {
        guard session != nil, !isSigningIn else { return }
        reconnectTask?.cancel()
        reconnectTask = nil
        reconnectAttempt = 0
        connectSocket()
        if pendingSpotifyAdopt {
            Task { [weak self] in
                await self?.adoptPendingSpotifyTarget()
            }
        }
    }

    private func handleSocketState(_ connected: Bool) {
        wsConnected = connected
        if connected {
            reconnectAttempt = 0
            reconnectTask?.cancel()
            reconnectTask = nil
            socket.send(.requestSync)
            if visualizerWatching {
                socket.send(.visualizerWatch(active: true))
            }
            if pendingSettingsPublish {
                socket.send(.settingsUpdate(settings))
                pendingSettingsPublish = false
            }
        } else {
            scheduleReconnect()
        }
    }

    private func handleSessionExpired() {
        guard session != nil, !isSigningIn else { return }
        Task { [weak self] in
            await self?.performSignOut(revoke: false, expired: true, reason: nil)
        }
    }

    // MARK: - Pairing & sign-in

    func signInWithPairing(link: PairingLink, deviceName: String) async throws {
        guard let base = APIClient.normalizeBaseURL(link.url) else {
            let error = APIError(code: "bad_link", message: "The pairing link has an invalid server address.")
            authError = error.message
            throw error
        }
        isSigningIn = true
        authError = nil
        defer { isSigningIn = false }
        let trimmedName = String(deviceName.trimmingCharacters(in: .whitespacesAndNewlines).prefix(64))
        let finalName = trimmedName.isEmpty ? "iPhone" : trimmedName
        do {
            let pair = try await api.claimPairing(baseURL: base, token: link.token, deviceName: finalName)
            finishSignIn(pair: pair, baseURL: base)
        } catch let error as APIError {
            authError = error.message
            throw error
        } catch {
            let apiError = APIError(code: "pairing_failed", message: "Could not link this iPhone.")
            authError = apiError.message
            throw apiError
        }
    }

    func signInWithSpotify(baseURL raw: String) async throws {
        guard let base = APIClient.normalizeBaseURL(raw) else {
            let error = APIError(code: "bad_url", message: "Enter a valid server address, such as https://music.example.com.")
            authError = error.message
            throw error
        }
        isSigningIn = true
        authError = nil
        defer { isSigningIn = false }
        do {
            let start = try await api.startMobileAuth(baseURL: base, deviceName: deviceNameForSignIn())
            guard let authURL = URL(string: start.auth_url) else {
                throw APIError(code: "oauth_failed", message: "The backend returned an invalid sign-in address.")
            }
            let callbackURL = try await runWebAuth(authURL: authURL)
            let items = URLComponents(url: callbackURL, resolvingAgainstBaseURL: false)?.queryItems ?? []
            if let oauthError = items.first(where: { $0.name == "error" })?.value, !oauthError.isEmpty {
                throw APIError(code: "oauth_denied", message: "Spotify sign-in did not complete: \(oauthError).")
            }
            guard let code = items.first(where: { $0.name == "code" })?.value, !code.isEmpty else {
                throw APIError(code: "oauth_failed", message: "Spotify sign-in did not return a code.")
            }
            let returnedState = items.first(where: { $0.name == "state" })?.value ?? ""
            guard returnedState == start.state else {
                throw APIError(code: "oauth_state", message: "The sign-in response did not match this request. Try again.")
            }
            let pair = try await api.exchangeMobileAuth(baseURL: base, exchangeCode: code, deviceName: deviceNameForSignIn())
            finishSignIn(pair: pair, baseURL: base)
        } catch let error as APIError {
            if error.code != "oauth_cancelled" {
                authError = error.message
            }
            throw error
        } catch {
            let apiError = APIError(code: "oauth_failed", message: "Spotify sign-in was cancelled or did not complete.")
            authError = apiError.message
            throw apiError
        }
    }

    func cancelPendingSignIn() {
        authContext?.session?.cancel()
    }

    private func deviceNameForSignIn() -> String {
        let raw = UIDevice.current.name.trimmingCharacters(in: .whitespacesAndNewlines)
        return raw.isEmpty ? "iPhone" : String(raw.prefix(64))
    }

    private func runWebAuth(authURL: URL) async throws -> URL {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<URL, Error>) in
            let context = WebAuthContext()
            self.authContext = context
            let session = ASWebAuthenticationSession(
                url: authURL,
                callbackURLScheme: "harmonia"
            ) { [weak self] callbackURL, error in
                Task { @MainActor [weak self] in
                    self?.authContext = nil
                    if let callbackURL {
                        continuation.resume(returning: callbackURL)
                    } else if (error as? ASWebAuthenticationSessionError)?.code == .canceledLogin {
                        continuation.resume(throwing: APIError(code: "oauth_cancelled", message: "Sign-in was cancelled."))
                    } else {
                        continuation.resume(throwing: APIError(code: "oauth_failed", message: "Sign-in did not complete. Check the server address and try again."))
                    }
                }
            }
            session.presentationContextProvider = context
            session.prefersEphemeralWebBrowserSession = false
            context.session = session
            if !session.start() {
                self.authContext = nil
                continuation.resume(throwing: APIError(code: "oauth_failed", message: "Could not open the sign-in page."))
            }
        }
    }

    private func finishSignIn(pair: TokenPair, baseURL base: String) {
        let normalized = APIClient.normalizeBaseURL(base) ?? base
        store.saveBaseURL(normalized)
        self.baseURL = normalized
        Task { [api] in await api.invalidateSession() }
        store.saveTokens(pair)
        session = pair
        me = MeResponse(
            account: pair.account,
            spotify: pair.spotify,
            devices: [pair.device],
            current_device_id: pair.device.id,
            server_time: pair.server_time
        )
        devices = [pair.device]
        applyDevices([pair.device])
        authError = nil
        wsConnected = false
        reconnectAttempt = 0
        lastServerRevision = 0
        didRestoreOwnership = false
        visualizerScreenActive = false
        visualizerWatching = false
        remoteVisualizer.clear()
        connectTarget = nil
        pendingSpotifyAdopt = false
        phoneUpcoming = []
        lastPhoneTrackURI = nil
        likedURIs = []
        syncEnabled = true
        playbackDeviceId = nil
        syncBusy = false
        serverTracks = []
        serverLibraryLoading = false
        serverLibraryError = nil
        bakedVisualizers.removeAll()
        bakedOrder.removeAll()
        resetBakedVisualizer()
        libraryPlayer.stop()
        playback = nil
        systemNowPlaying.clear()
        lyrics.reset()
        connectSocket()
        Task { [weak self] in
            guard let self else { return }
            await self.refreshMe()
            await self.refreshConnectDevices()
            await self.checkForUpdates(silent: true)
        }
    }

    func signOut() async {
        await performSignOut(revoke: true, expired: false, reason: nil)
    }

    /// Stop music before signing out. Local files stop below; Connect playback
    /// is paused through Spotify and PC playback gets a remote pause command.
    /// The backend also pauses the playback owner on logout as a backstop.
    private func pausePlaybackBeforeSignOut() async {
        if localPlayer.isActive || libraryPlayer.isActive {
            return
        }
        if let target = connectTarget {
            try? await api.playerPause(deviceId: target.id)
            return
        }
        if isRemoteOwner && wsConnected {
            socket.send(.remoteCommand(
                commandId: UUID().uuidString,
                targetDeviceId: nil,
                command: .pause
            ))
            try? await Task.sleep(nanoseconds: 300_000_000)
        }
    }

    private func performSignOut(revoke: Bool, expired: Bool, reason: String?) async {
        let hadSession = session != nil
        let previousSession = session
        let previousAccessToken = previousSession?.access_token
        if hadSession && revoke {
            await pausePlaybackBeforeSignOut()
        }
        session = nil
        await api.invalidateSession()
        store.clearTokens()
        me = nil
        devices = []
        wsConnected = false
        visualizerScreenActive = false
        visualizerWatching = false
        remoteVisualizer.clear()
        reconnectTask?.cancel()
        reconnectTask = nil
        phonePollTask?.cancel()
        phonePollTask = nil
        connectTarget = nil
        pendingSpotifyAdopt = false
        phoneUpcoming = []
        lastPhoneTrackURI = nil
        localPlayer.stop()
        libraryPlayer.stop()
        resetBakedVisualizer()
        bakedVisualizers.removeAll()
        bakedOrder.removeAll()
        APIClient.clearServerLibraryCache()
        serverTracks = []
        serverLibraryLoading = false
        serverLibraryError = nil
        syncEnabled = true
        playbackDeviceId = nil
        syncBusy = false
        socket.disconnect()
        if hadSession && revoke, let previousAccessToken {
            try? await api.logout(accessToken: previousAccessToken)
        }
        playback = nil
        systemNowPlaying.clear()
        lyrics.reset()
        connectDevices = []
        likedURIs = []
        lastServerRevision = 0
        didRestoreOwnership = false
        pendingSettingsPublish = false
        settingsPublishTask?.cancel()
        settingsPublishTask = nil
        historyRefreshToken += 1
        if expired {
            authError = reason ?? "Your session expired. Scan the desktop QR code again."
        }
    }

    // MARK: - Settings

    func updateSettings(_ transform: (inout HarmoniaSettings) -> Void) {
        var copy = settings
        transform(&copy)
        applyLocalSettings(copy.sanitized(), publish: true)
    }

    func updateSettings(_ newValue: HarmoniaSettings) {
        applyLocalSettings(newValue.sanitized(), publish: true)
    }

    private func applyLocalSettings(_ clean: HarmoniaSettings, publish: Bool) {
        settings = clean
        store.saveSettings(clean)
        // Protect a local edit from an older server sync_state arriving on
        // reconnect. Uses the backend clock offset learned from hello.
        settingsUpdatedAt = max(settingsUpdatedAt, harmoniaNowMs() + serverClockOffsetMs)
        guard publish else { return }
        pendingSettingsPublish = true
        settingsPublishTask?.cancel()
        guard wsConnected else { return }
        // Debounce slider drags so a stream of ticks becomes one WS frame.
        settingsPublishTask = Task { [weak self] in
            do {
                try await Task.sleep(nanoseconds: 450_000_000)
            } catch {
                return
            }
            guard let self, !Task.isCancelled, self.wsConnected else { return }
            self.socket.send(.settingsUpdate(self.settings))
            self.pendingSettingsPublish = false
        }
    }

    private func applyRemoteSettings(_ remote: HarmoniaSettings, updatedAt: Int64) {
        guard updatedAt >= settingsUpdatedAt else { return }
        settingsUpdatedAt = updatedAt
        let clean = remote.sanitized()
        settings = clean
        store.saveSettings(clean)
        pendingSettingsPublish = false
        settingsPublishTask?.cancel()
    }

    // MARK: - Server messages

    private func handleServerMessage(_ message: ServerMessage) {
        switch message {
        case .hello(let hello):
            serverClockOffsetMs = hello.server_time - harmoniaNowMs()
            applyDevices(hello.devices)
            if me == nil {
                me = MeResponse(
                    account: hello.account,
                    spotify: hello.spotify,
                    devices: devices,
                    current_device_id: hello.current_device.id,
                    server_time: hello.server_time
                )
            } else {
                me?.account = hello.account
                me?.spotify = hello.spotify
                me?.devices = devices
                me?.current_device_id = hello.current_device.id
                me?.server_time = hello.server_time
            }
            if session != nil {
                session?.spotify = hello.spotify
                if let updated = session {
                    store.saveTokens(updated)
                }
            }
        case .pong:
            break
        case .syncState(let state):
            let oldEnabled = syncEnabled
            let oldDevice = playbackDeviceId
            syncEnabled = state.sync_enabled
            playbackDeviceId = state.playback_device_id
            applySyncConsequences(previousEnabled: oldEnabled, previousDevice: oldDevice)
            if let snapshot = state.playback {
                applyRemoteSnapshot(snapshot)
            } else if syncEnabled, playback?.owner_device_id == myDeviceId,
                      !localPlayer.isActive, !libraryPlayer.isActive, connectTarget == nil {
                // No stored session: drop a stale phone-owned snapshot.
                playback = nil
            }
            if state.playback_revision > lastServerRevision {
                lastServerRevision = state.playback_revision
            }
            applyRemoteSettings(state.settings, updatedAt: state.settings_updated_at)
            repairMissingPlaybackDeviceIfNeeded()
            maybeRestorePhoneOwnership()
        case .playbackSnapshot(let snapshot):
            applyRemoteSnapshot(snapshot)
        case .playbackCommand(let commandId, let fromDeviceId, let fromDeviceName, let command):
            Task { [weak self] in
                await self?.handleIncomingCommand(
                    commandId: commandId,
                    fromDeviceId: fromDeviceId,
                    fromDeviceName: fromDeviceName,
                    command: command
                )
            }
        case .commandAck(_, let ok, let error):
            if !ok {
                showToast(Self.commandErrorText(error), level: .warn)
            }
        case .settingsSnapshot(let settings, let updatedAt):
            applyRemoteSettings(settings, updatedAt: updatedAt)
        case .devicesChanged(let newDevices):
            applyDevices(newDevices)
        case .devicePaired(let device):
            var updated = devices.filter { $0.id != device.id }
            updated.append(device)
            applyDevices(updated)
            if device.id != myDeviceId {
                showToast("\(device.name) linked.", level: .success)
            }
        case .deviceOnline(let deviceId, let online):
            if let index = devices.firstIndex(where: { $0.id == deviceId }) {
                devices[index].online = online
                me?.devices = devices
            }
        case .historyStored:
            break
        case .visualizerFrame(let fromDeviceId, _, let frame, _):
            // Only the current playback owner's frames are valid while synced;
            // this stops a second signed-in PC from flickering frames into the
            // phone and ignores relay frames while devices are unsynced.
            guard syncEnabled, fromDeviceId != myDeviceId,
                  let ownerId = playback?.owner_device_id,
                  ownerId == fromDeviceId,
                  playback?.track?.uri.hasPrefix("library:") != true else { break }
            remoteVisualizer.push(frame)
        case .visualizerWatchState:
            break
        case .error(let code, let message):
            if code == "unauthorized" {
                handleSessionExpired()
            } else {
                showToast(message, level: .warn)
            }
        case .unknown:
            break
        }
    }

    private func applyRemoteSnapshot(_ snapshot: PlaybackSnapshot) {
        guard syncEnabled, let myId = myDeviceId else { return }
        let owner = snapshot.owner_device_id
        if let chosen = playbackDeviceId {
            if chosen == myId {
                // This iPhone is chosen: only its own live player or an idle
                // snapshot may replace what it shows.
                if owner != myId, !owner.isEmpty {
                    if let current = playback, current.owner_device_id != myId {
                        playback = nil
                        refreshVisualizerWatchDemand()
                    }
                    return
                }
            } else {
                // Another device is chosen and is the only source.
                if localPlayer.isActive { localPlayer.stop() }
                if libraryPlayer.isActive { libraryPlayer.stop() }
                if owner != chosen, !owner.isEmpty {
                    if let current = playback, current.owner_device_id != chosen {
                        playback = nil
                        refreshVisualizerWatchDemand()
                    }
                    return
                }
            }
        } else if owner != myId, localPlayer.isActive || libraryPlayer.isActive {
            return
        }
        if owner == myId {
            // Live phone playback is the source of truth; never replace it with
            // a server echo of an older phone snapshot.
            if localPlayer.isActive || libraryPlayer.isActive || connectTarget != nil {
                return
            }
            // After a relaunch, snapshots owned by this iPhone are stale unless
            // they are Connect snapshots that ownership restore can reattach.
            if snapshot.source != .connect {
                return
            }
        }
        if owner == myId {
            remoteVisualizer.clear()
        }
        if snapshot.revision != 0 {
            if snapshot.revision < lastServerRevision {
                return
            }
            lastServerRevision = snapshot.revision
        }
        playback = snapshot
        refreshVisualizerWatchDemand()
    }

    private static func commandErrorText(_ error: String?) -> String {
        guard let error, !error.isEmpty else { return "The device did not accept the command." }
        switch error {
        case "target_offline": return "That device is offline."
        case "command_timeout": return "The device did not respond."
        case "bad_request": return "The device rejected the command."
        case "not_playing": return "That device has nothing playing. Start a song on it first."
        case "sync_disabled": return "Devices are unsynced. Sync them to control music on another device."
        default: return error
        }
    }

    // MARK: - Sync mode, library and server visuals

    func toggleSync() {
        guard session != nil, !syncBusy else { return }
        let target = !syncEnabled
        syncBusy = true
        Task { [weak self] in
            guard let self else { return }
            do {
                let settings = try await self.api.syncSetEnabled(target)
                self.applySyncSettingsResponse(settings)
                self.showToast(settings.sync_enabled ? "Devices synced. Choose where music plays." : "Devices unsynced. Each device plays on its own.", level: .success)
            } catch {
                self.showToast(error.localizedDescription, level: .warn)
            }
            self.syncBusy = false
        }
    }

    func choosePlaybackDevice(_ deviceId: String) {
        guard session != nil, !syncBusy, !deviceId.isEmpty else { return }
        // Switching to this iPhone while another device plays the shared
        // session continues the same Spotify song here.
        var handoffURI: String? = nil
        if syncEnabled, deviceId == myDeviceId, let snapshot = playback,
           snapshot.owner_device_id != myDeviceId,
           !localPlayer.isActive, !libraryPlayer.isActive, connectTarget == nil,
           snapshot.status == .playing || snapshot.status == .paused,
           let uri = snapshot.track?.uri, uri.hasPrefix("spotify:") {
            handoffURI = uri
        }
        syncBusy = true
        Task { [weak self] in
            guard let self else { return }
            do {
                let settings = try await self.api.syncSetDevice(deviceId)
                self.applySyncSettingsResponse(settings)
                let name = self.devices.first(where: { $0.id == deviceId })?.name ?? "Device"
                self.showToast("Playback device: \(name)", level: .info)
                if let handoffURI, settings.sync_enabled,
                   let myId = self.myDeviceId, deviceId == myId,
                   settings.playback_device_id == myId {
                    self.playSpotifyOnPhone(.track(handoffURI))
                }
            } catch {
                self.showToast(error.localizedDescription, level: .warn)
            }
            self.syncBusy = false
        }
    }

    private func applySyncSettingsResponse(_ settings: SyncSettingsResponse) {
        let oldEnabled = syncEnabled
        let oldDevice = playbackDeviceId
        syncEnabled = settings.sync_enabled
        playbackDeviceId = settings.playback_device_id
        applySyncConsequences(previousEnabled: oldEnabled, previousDevice: oldDevice)
        repairMissingPlaybackDeviceIfNeeded()
    }

    /// React to sync mode or chosen-device changes: only the chosen device
    /// plays while synced; unsynced devices play independently.
    private func applySyncConsequences(previousEnabled: Bool, previousDevice: String?) {
        _ = previousEnabled
        _ = previousDevice
        let myId = myDeviceId
        if syncEnabled {
            if let myId, playbackDeviceId == nil || playbackDeviceId == myId {
                if localPlayer.isActive { publishLocalSnapshotIfAllowed() }
                if libraryPlayer.isActive { publishLibrarySnapshotIfAllowed() }
                if connectTarget != nil { refreshPhoneStateAsync() }
            } else {
                // Another device plays the shared session; quiet this iPhone.
                if localPlayer.isActive { localPlayer.stop() }
                if libraryPlayer.isActive { libraryPlayer.stop() }
                if let target = connectTarget {
                    connectTarget = nil
                    pendingSpotifyAdopt = false
                    phonePollTask?.cancel()
                    phonePollTask = nil
                    Task { [api] in try? await api.playerPause(deviceId: target.id) }
                }
            }
        } else {
            // Unsynced: drop the other device's shared session from this phone.
            if !localPlayer.isActive, !libraryPlayer.isActive, connectTarget == nil {
                if let current = playback, let myId, current.owner_device_id != myId {
                    playback = nil
                }
            }
        }
        refreshBakedVisualizerLoop()
        refreshVisualizerWatchDemand()
    }

    private func refreshPhoneStateAsync() {
        Task { [weak self] in
            await self?.refreshPhoneState(publish: true, showErrors: false)
        }
    }

    private func claimPhonePlaybackDeviceIfNeeded() async -> Bool {
        guard syncEnabled, let myId = myDeviceId, let chosen = playbackDeviceId, chosen != myId else { return true }
        do {
            let settings = try await api.syncSetDevice(myId)
            let oldEnabled = syncEnabled
            let oldDevice = playbackDeviceId
            syncEnabled = settings.sync_enabled
            playbackDeviceId = settings.playback_device_id
            applySyncConsequences(previousEnabled: oldEnabled, previousDevice: oldDevice)
            return settings.sync_enabled && (settings.playback_device_id == nil || settings.playback_device_id == myId)
        } catch {
            showToast(error.localizedDescription, level: .warn)
            return false
        }
    }

    private func publishLocalSnapshotIfAllowed() {
        guard let myId = myDeviceId, let snapshot = localPlayer.makeSnapshot(ownerId: myId, ownerName: myDeviceName) else { return }
        playback = snapshot
        if shouldPublishSharedPlayback, wsConnected {
            socket.send(.playbackState(snapshot))
        }
    }

    private func publishLibrarySnapshotIfAllowed() {
        guard let myId = myDeviceId, let snapshot = libraryPlayer.makeSnapshot(ownerId: myId, ownerName: myDeviceName) else { return }
        playback = snapshot
        if shouldPublishSharedPlayback, wsConnected {
            socket.send(.playbackState(snapshot))
        }
    }

    // MARK: - Server library

    func loadServerLibrary() async {
        guard session != nil else { return }
        serverLibraryLoading = true
        serverLibraryError = nil
        do {
            let response = try await api.libraryTracks()
            serverTracks = response.tracks
        } catch {
            serverLibraryError = error.localizedDescription
        }
        serverLibraryLoading = false
    }

    func uploadServerTracks(_ urls: [URL]) async {
        guard session != nil else { return }
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer {
                if scoped { url.stopAccessingSecurityScopedResource() }
            }
            let title = url.deletingPathExtension().lastPathComponent
            do {
                let uploaded = try await api.libraryUpload(fileURL: url, title: title, artist: "", album: "")
                showToast("Uploaded “\(uploaded.title)”.", level: .success)
            } catch {
                showToast("Could not upload \(url.lastPathComponent): \(error.localizedDescription)", level: .warn)
            }
        }
        await loadServerLibrary()
    }

    func deleteServerTrack(_ track: LibraryTrack) async {
        do {
            try await api.libraryDelete(id: track.id)
            if libraryPlayer.currentTrack?.id == track.id {
                libraryPlayer.stop()
            }
            serverTracks.removeAll { $0.id == track.id }
        } catch {
            showToast(error.localizedDescription, level: .warn)
        }
    }

    func playServerTrack(_ track: LibraryTrack, in playlist: [LibraryTrack]? = nil) {
        guard session != nil else { return }
        let list: [LibraryTrack] = {
            if let playlist, !playlist.isEmpty { return playlist }
            if !serverTracks.isEmpty { return serverTracks }
            return [track]
        }()
        if syncEnabled, let myId = myDeviceId, let chosen = playbackDeviceId, chosen != myId {
            Task { [weak self] in
                guard let self else { return }
                guard await self.claimPhonePlaybackDeviceIfNeeded() else { return }
                self.playServerTrack(track, in: list)
            }
            return
        }
        if localPlayer.isActive { localPlayer.stop() }
        if let target = connectTarget {
            connectTarget = nil
            pendingSpotifyAdopt = false
            phonePollTask?.cancel()
            phonePollTask = nil
            Task { [api] in try? await api.playerPause(deviceId: target.id) }
        }
        libraryPlayer.errorMessage = nil
        libraryPlayer.loadingTrackId = track.id
        libraryPlaybackSeq &+= 1
        let seq = libraryPlaybackSeq
        Task { [weak self] in
            guard let self else { return }
            do {
                let fileURL = try await self.api.libraryAudioFile(for: track)
                guard self.libraryPlaybackSeq == seq else { return }
                self.libraryPlayer.beginPlayback(track: track, playlist: list, fileURL: fileURL, autoplay: true)
            } catch {
                guard self.libraryPlaybackSeq == seq else { return }
                self.libraryPlayer.loadingTrackId = nil
                self.showToast("Could not play \(track.title): \(error.localizedDescription)", level: .warn)
            }
        }
    }

    private func skipLibraryNext(manual: Bool) {
        guard libraryPlayer.isActive else { return }
        if libraryPlayer.repeatMode == .track {
            libraryPlayer.restartCurrent()
            return
        }
        if let next = libraryPlayer.nextTrack(wrap: libraryPlayer.repeatMode == .context) {
            playServerTrack(next, in: libraryPlayer.playlist)
        } else if manual {
            libraryPlayer.seek(toMs: 0)
        } else {
            libraryPlayer.finish()
        }
    }

    // MARK: - Baked visualiser (server songs)

    private func ensureBakedVisualizer(for trackId: String) {
        if bakedVisualizers[trackId] != nil {
            bakedVisualizerFailed = false
            if libraryPlayer.currentTrack?.id == trackId { bakedVisualizerReady = true }
            refreshBakedVisualizerLoop()
            return
        }
        bakedVisualizerReady = false
        bakedVisualizerFailed = false
        Task { [weak self] in
            guard let self else { return }
            do {
                let data = try await self.api.libraryVisualizer(trackId: trackId)
                guard let parsed = BakedVisualizerData.parse(data) else {
                    if self.libraryPlayer.currentTrack?.id == trackId { self.bakedVisualizerFailed = true }
                    return
                }
                if self.bakedVisualizers[trackId] == nil {
                    if self.bakedVisualizers.count >= 2, let oldest = self.bakedOrder.first {
                        self.bakedVisualizers.removeValue(forKey: oldest)
                        self.bakedOrder.removeFirst()
                    }
                    self.bakedVisualizers[trackId] = parsed
                    self.bakedOrder.append(trackId)
                }
                if self.libraryPlayer.currentTrack?.id == trackId {
                    self.bakedVisualizerReady = true
                    self.refreshBakedVisualizerLoop()
                }
            } catch {
                // Visuals stay ambient when baked data is unavailable.
                if self.libraryPlayer.currentTrack?.id == trackId { self.bakedVisualizerFailed = true }
            }
        }
    }

    private func resetBakedVisualizer() {
        bakedLoopTask?.cancel()
        bakedLoopTask = nil
        bakedVisualizerReady = false
        bakedVisualizerFailed = false
    }

    private func refreshBakedVisualizerLoop() {
        let trackId = libraryPlayer.currentTrack?.id ?? ""
        let shouldRun = visualizerScreenActive && libraryPlayer.isActive && bakedVisualizers[trackId] != nil
        if !shouldRun {
            bakedLoopTask?.cancel()
            bakedLoopTask = nil
            return
        }
        if bakedLoopTask != nil { return }
        bakedLoopTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                if self.libraryPlayer.isActive, self.visualizerScreenActive,
                   let id = self.libraryPlayer.currentTrack?.id,
                   let data = self.bakedVisualizers[id],
                   let frame = data.asSpectrumFrame(atMs: self.libraryPlayer.currentPositionMs()) {
                    self.remoteVisualizer.pushSpectrum(frame)
                }
                do {
                    try await Task.sleep(nanoseconds: 33_000_000)
                } catch {
                    return
                }
            }
        }
    }

    // MARK: - Local playback callbacks

    private func handleLocalPlayerChange() {
        guard let myId = myDeviceId else { return }
        if localPlayer.isActive {
            guard let snapshot = localPlayer.makeSnapshot(ownerId: myId, ownerName: myDeviceName) else { return }
            remoteVisualizer.clear()
            playback = snapshot
            if shouldPublishSharedPlayback, wsConnected {
                socket.send(.playbackState(snapshot))
            }
        } else if let current = playback, current.owner_device_id == myId, current.source == .local, !(current.track?.uri.hasPrefix("library:") ?? false) {
            var idle = PlaybackSnapshot()
            idle.owner_device_id = myId
            idle.owner_device_name = myDeviceName
            idle.source = .local
            idle.status = .idle
            playback = idle
            if shouldPublishSharedPlayback, wsConnected {
                socket.send(.playbackState(idle))
            }
        }
        refreshVisualizerWatchDemand()
    }

    private func handleLibraryPlayerChange() {
        guard let myId = myDeviceId else { return }
        if let error = libraryPlayer.errorMessage {
            libraryPlayer.errorMessage = nil
            showToast(error, level: .warn)
        }
        if libraryPlayer.isActive {
            guard let snapshot = libraryPlayer.makeSnapshot(ownerId: myId, ownerName: myDeviceName) else { return }
            playback = snapshot
            if shouldPublishSharedPlayback, wsConnected {
                socket.send(.playbackState(snapshot))
            }
        } else if let current = playback, current.owner_device_id == myId, current.source == .local, current.track?.uri.hasPrefix("library:") ?? false {
            var idle = PlaybackSnapshot()
            idle.owner_device_id = myId
            idle.owner_device_name = myDeviceName
            idle.source = .local
            idle.status = .idle
            playback = idle
            remoteVisualizer.clear()
            if shouldPublishSharedPlayback, wsConnected {
                socket.send(.playbackState(idle))
            }
        }
        refreshBakedVisualizerLoop()
        refreshVisualizerWatchDemand()
    }

    private func handleLibraryTrackStarted(_ track: LibraryTrack) {
        remoteVisualizer.clear()
        historyRefreshToken += 1
        ensureBakedVisualizer(for: track.id)
        refreshBakedVisualizerLoop()
        if wsConnected {
            socket.send(.historyAppend(HistoryAppend(track: track.asTrack(), played_at: harmoniaNowMs())))
        }
    }

    private func handleLocalTrackStarted(_ track: LocalTrack) {
        historyRefreshToken += 1
        if wsConnected {
            socket.send(.historyAppend(HistoryAppend(track: track.asTrack(), played_at: harmoniaNowMs())))
        }
    }

    private func syncSystemNowPlaying() {
        guard hasActivePlayback, let track = currentTrack else {
            systemNowPlaying.update(nil)
            return
        }
        let localArtwork = localPlayer.isActive ? localPlayer.currentTrack?.artwork_data : nil
        let coverURL = normalizedCoverURL(track.cover_url) ?? normalizedCoverURL(track.album.cover_url)
        let duration = currentDurationMs()
        let key = "\(track.uri)|\(coverURL ?? "")|\(Int(duration))|\(localArtwork?.count ?? 0)"
        let item = SystemNowPlayingItem(
            key: key,
            title: track.title,
            artist: track.artistLine,
            album: track.album.name,
            durationMs: duration,
            positionMs: currentPositionMs(),
            isPlaying: isPlaying,
            coverURL: coverURL,
            artworkData: localArtwork
        )
        systemNowPlaying.update(item)
    }

    // MARK: - Lyrics

    func toggleLyrics() {
        let track = playback?.track
        if !lyrics.isOpen && track == nil {
            showToast("Nothing is playing yet. Play a song to see its lyrics.", level: .info)
            return
        }
        lyrics.toggle(track: track)
    }

    func closeLyrics() {
        lyrics.close()
    }

    func retryLyrics() {
        lyrics.retry(track: playback?.track)
    }

    func lyricsTrackChanged() {
        lyrics.trackChanged(playback?.track)
    }

    func startLocalPlayback(at index: Int) {
        guard localPlayer.tracks.indices.contains(index) else { return }
        if syncEnabled, let myId = myDeviceId, let chosen = playbackDeviceId, chosen != myId {
            Task { [weak self] in
                guard let self else { return }
                guard await self.claimPhonePlaybackDeviceIfNeeded() else { return }
                self.startLocalPlaybackNow(at: index)
            }
            return
        }
        startLocalPlaybackNow(at: index)
    }

    private func startLocalPlaybackNow(at index: Int) {
        guard localPlayer.tracks.indices.contains(index) else { return }
        if libraryPlayer.isActive { libraryPlayer.stop() }
        phonePollTask?.cancel()
        phonePollTask = nil
        connectTarget = nil
        pendingSpotifyAdopt = false
        remoteVisualizer.clear()
        localPlayer.playList(startAt: index)
        refreshVisualizerWatchDemand()
    }

    func importLocalFiles(_ urls: [URL]) async {
        let added = await localPlayer.importFiles(urls)
        if !added.isEmpty {
            showToast(added.count == 1 ? "Added “\(added[0].title)” to local files." : "Added \(added.count) files to local files.", level: .success)
        } else if let error = localPlayer.errorMessage {
            showToast(error, level: .warn)
        }
    }

    // MARK: - Connect devices, handoff & phone playback

    func refreshConnectDevices(showErrors: Bool = false) async {
        guard session != nil else { return }
        do {
            let response = try await api.connectDevices()
            connectDevices = response.devices
        } catch {
            if showErrors {
                showToast(error.localizedDescription, level: .warn)
            }
        }
    }

    /// The official Spotify app running on this iPhone, if Spotify lists it.
    /// Only phone devices are considered; a name match wins, and one phone
    /// device is used when the name differs between Harmonia and Spotify.
    private func phoneSpotifyDevice(in devices: [ConnectDevice]) -> ConnectDevice? {
        let phones = devices.filter { device in
            let type = (device.device_type ?? "").lowercased()
            return !device.is_restricted && !type.contains("computer") && type.contains("smartphone")
        }
        guard !phones.isEmpty else { return nil }
        let names = [myDeviceName, UIDevice.current.name]
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
            .filter { !$0.isEmpty }
        if let exact = phones.first(where: {
            names.contains($0.name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
        }) {
            return exact
        }
        if let partial = phones.first(where: { device in
            let name = device.name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            return names.contains(where: { $0.contains(name) || name.contains($0) })
        }) {
            return partial
        }
        return phones.count == 1 ? phones[0] : nil
    }

    /// Make a Connect device the phone's target and start polling its state.
    private func activatePhoneSpotifyTarget(_ target: ConnectDevice) {
        connectTarget = target
        pendingSpotifyAdopt = false
        didRestoreOwnership = true
        phoneUpcoming = []
        lastPhoneTrackURI = nil
        connectDevices = connectDevices.map { item in
            guard item.id == target.id else { return item }
            return ConnectDevice(
                id: item.id,
                name: item.name,
                device_type: item.device_type,
                is_active: true,
                is_private_session: item.is_private_session,
                is_restricted: item.is_restricted,
                volume_percent: item.volume_percent
            )
        }
        startPhonePolling()
    }

    /// Match a Spotify Connect computer device to a signed-in Harmonia desktop.
    /// Harmonia and its Soloist process use the same device name.
    private func desktopDevice(for target: ConnectDevice) -> DeviceSummary? {
        let type = (target.device_type ?? "").lowercased()
        guard type.contains("computer") else { return nil }
        let name = target.name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !name.isEmpty else { return nil }
        let desktops = devices.filter { device in
            let platform = device.platform.lowercased()
            return platform != "ios" && platform != "android"
        }
        if let exact = desktops.first(where: {
            $0.name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == name
        }) {
            return exact
        }
        return desktops.first(where: { device in
            let candidate = device.name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            guard candidate.count >= 3, name.count >= 3 else { return false }
            return name.contains(candidate) || candidate.contains(name)
        })
    }

    /// Make this iPhone the chosen playback device and select the official
    /// Spotify app on this iPhone as the Connect target, if Spotify lists it.
    private func ensurePhoneSpotifyTarget() async -> ConnectDevice? {
        guard session != nil else { return nil }
        if let existing = connectTarget { return existing }
        // Never take over the Connect target while another device is chosen.
        if syncEnabled, let myId = myDeviceId, let chosen = playbackDeviceId, chosen != myId {
            return nil
        }
        guard await claimPhonePlaybackDeviceIfNeeded() else { return nil }
        if let existing = connectTarget { return existing }
        do {
            let response = try await api.connectDevices()
            connectDevices = response.devices
            guard let target = phoneSpotifyDevice(in: response.devices) else { return nil }
            if localPlayer.isActive { localPlayer.stop() }
            if libraryPlayer.isActive { libraryPlayer.stop() }
            activatePhoneSpotifyTarget(target)
            return target
        } catch {
            showToast(error.localizedDescription, level: .warn)
            return nil
        }
    }

    /// Adopt the official Spotify app after Harmonia opened it for a song.
    /// This never changes the chosen playback device on its own.
    private func adoptPendingSpotifyTarget() async {
        guard pendingSpotifyAdopt, connectTarget == nil, session != nil,
              !localPlayer.isActive, !libraryPlayer.isActive else { return }
        if syncEnabled, let myId = myDeviceId, let chosen = playbackDeviceId, chosen != myId {
            pendingSpotifyAdopt = false
            return
        }
        do {
            let response = try await api.connectDevices()
            connectDevices = response.devices
            guard let target = phoneSpotifyDevice(in: response.devices) else { return }
            activatePhoneSpotifyTarget(target)
            await refreshPhoneState(publish: true, showErrors: false)
        } catch {
            // The user can tap the song again; nothing else to clean up.
        }
    }

    /// Move Spotify playback to a Connect target and control it through the
    /// Web API. Works for the official Spotify app on this iPhone as well as
    /// speakers and desktops.
    func handoff(to device: ConnectDevice) async {
        if let pc = desktopDevice(for: device) {
            await handOffToDesktop(pc, connectDevice: device)
            return
        }
        let previousTarget = connectTarget
        if connectTarget?.id != device.id {
            // Select the target before changing the chosen device: the PC may
            // send its current Spotify track as soon as it sees the switch, and
            // that command must go to this target rather than start the phone.
            activatePhoneSpotifyTarget(device)
        }
        if syncEnabled, let myId = myDeviceId, let chosen = playbackDeviceId, chosen != myId {
            if !(await claimPhonePlaybackDeviceIfNeeded()) {
                restorePhoneTarget(previousTarget, attempted: device)
                return
            }
        }
        do {
            try await api.handoff(deviceId: device.id, play: true)
            localPlayer.stop()
            if libraryPlayer.isActive { libraryPlayer.stop() }
            await refreshPhoneState(publish: true, showErrors: false)
            showToast("Playing on \(device.name).", level: .success)
        } catch {
            restorePhoneTarget(previousTarget, attempted: device)
            showToast(error.localizedDescription, level: .warn)
        }
    }

    private func restorePhoneTarget(_ previous: ConnectDevice?, attempted: ConnectDevice) {
        guard connectTarget?.id == attempted.id else { return }
        if let previous {
            activatePhoneSpotifyTarget(previous)
        } else {
            connectTarget = nil
            pendingSpotifyAdopt = false
            phonePollTask?.cancel()
            phonePollTask = nil
        }
    }

    /// Move Spotify playback to a Harmonia desktop's Soloist Connect device.
    /// The desktop is chosen as the Harmonia playback device and then publishes
    /// its own Soloist state, so the iPhone must not claim ownership or poll the
    /// desktop's Connect device as if it were phone playback.
    private func handOffToDesktop(_ pc: DeviceSummary, connectDevice: ConnectDevice) async {
        guard pc.online else {
            showToast("\(pc.name) is offline. Open Harmonia on that PC and try again.", level: .warn)
            return
        }
        if syncEnabled, playbackDeviceId != pc.id {
            do {
                let settings = try await api.syncSetDevice(pc.id)
                applySyncSettingsResponse(settings)
            } catch {
                showToast(error.localizedDescription, level: .warn)
                return
            }
        }
        do {
            try await api.handoff(deviceId: connectDevice.id, play: true)
            localPlayer.stop()
            if libraryPlayer.isActive { libraryPlayer.stop() }
            if connectTarget != nil {
                connectTarget = nil
                pendingSpotifyAdopt = false
                phonePollTask?.cancel()
                phonePollTask = nil
            }
            didRestoreOwnership = false
            if let current = playback, current.owner_device_id == myDeviceId {
                playback = nil
                refreshVisualizerWatchDemand()
            }
            showToast("Playing on \(connectDevice.name).", level: .success)
        } catch {
            showToast(error.localizedDescription, level: .warn)
        }
    }

    private func maybeRestorePhoneOwnership() {
        guard syncEnabled, let myId = myDeviceId else { return }
        if let chosen = playbackDeviceId, chosen != myId {
            // Another device is chosen: drop stale phone-owned state and stop
            // treating this iPhone's Spotify app as the shared player.
            if connectTarget != nil {
                connectTarget = nil
                pendingSpotifyAdopt = false
                phonePollTask?.cancel()
                phonePollTask = nil
            }
            if let current = playback, current.owner_device_id == myId {
                playback = nil
                refreshVisualizerWatchDemand()
            }
            return
        }
        guard !didRestoreOwnership, connectTarget == nil, !localPlayer.isActive, !libraryPlayer.isActive,
              let snapshot = playback,
              snapshot.owner_device_id == myId, snapshot.source == .connect else { return }
        didRestoreOwnership = true
        Task { [weak self] in
            guard let self else { return }
            do {
                let response = try await self.api.connectDevices()
                self.connectDevices = response.devices
                guard self.syncEnabled, self.playbackDeviceId == nil || self.playbackDeviceId == myId else {
                    self.didRestoreOwnership = false
                    return
                }
                if self.connectTarget == nil {
                    let active = self.phoneSpotifyDevice(in: response.devices)
                        ?? response.devices.first(where: {
                            $0.is_active && ($0.device_type ?? "").lowercased().contains("smartphone")
                        })
                    if let active {
                        self.activatePhoneSpotifyTarget(active)
                        await self.refreshPhoneState(publish: false, showErrors: false)
                    } else {
                        // Spotify does not list this iPhone: drop the stale
                        // snapshot instead of showing fake playback.
                        self.didRestoreOwnership = false
                        if let current = self.playback, current.owner_device_id == myId, current.source == .connect {
                            self.playback = nil
                            self.refreshVisualizerWatchDemand()
                        }
                    }
                }
            } catch {
                // Retry on the next sync_state; until then the UI stays idle.
                self.didRestoreOwnership = false
            }
        }
    }

    private func startPhonePolling() {
        phonePollTask?.cancel()
        phonePollTask = Task { [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.sleep(nanoseconds: 2_500_000_000)
                } catch {
                    return
                }
                guard let self, !Task.isCancelled, self.connectTarget != nil else { return }
                await self.refreshPhoneState(publish: true, showErrors: false)
            }
        }
    }

    func refreshPhoneState(publish: Bool, showErrors: Bool = false) async {
        guard let target = connectTarget, let myId = myDeviceId else { return }
        do {
            let state = try await api.playerState()
            guard connectTarget?.id == target.id else { return }
            if let active = state.device, active.id != target.id {
                // Another Spotify device (for example the PC's Soloist) is
                // active: never publish its state as this iPhone's playback.
                return
            }
            let snapshot = snapshotFromConnectState(state, ownerId: myId, ownerName: myDeviceName)
            playback = snapshot
            refreshVisualizerWatchDemand()
            if publish && shouldPublishSharedPlayback && wsConnected {
                socket.send(.playbackState(snapshot))
            }
            if state.status == .playing, let track = state.track {
                if lastPhoneTrackURI != track.uri {
                    lastPhoneTrackURI = track.uri
                    phoneUpcoming.removeAll { $0.track.uri == track.uri }
                    if wsConnected {
                        socket.send(.historyAppend(HistoryAppend(track: track, played_at: harmoniaNowMs())))
                    }
                    historyRefreshToken += 1
                }
            } else if state.status == .idle || state.status == .paused {
                if state.status == .idle {
                    lastPhoneTrackURI = nil
                }
            }
        } catch {
            if showErrors {
                showToast(error.localizedDescription, level: .warn)
            }
        }
    }

    private func snapshotFromConnectState(_ state: SpotifyPlayerState, ownerId: String, ownerName: String) -> PlaybackSnapshot {
        var snapshot = PlaybackSnapshot()
        snapshot.owner_device_id = ownerId
        snapshot.owner_device_name = ownerName
        snapshot.source = .connect
        snapshot.status = state.status
        snapshot.track = state.track
        if let uri = state.context_uri, !uri.isEmpty {
            snapshot.context = contextRef(from: uri)
        } else if let current = playback?.context, playback?.source == .connect {
            snapshot.context = current
        }
        let speed: Double = state.status == .playing ? 1.0 : 0.0
        snapshot.position = PositionAnchor(
            position_ms: state.position_ms,
            timestamp_ms: state.timestamp_ms,
            speed: speed
        )
        snapshot.volume = state.volume_percent ?? connectTarget?.volume_percent
        snapshot.shuffle = state.shuffle
        snapshot.repeat = state.repeat
        snapshot.queue = QueueSnapshot(previous: [], upcoming: phoneUpcoming.filter { $0.track.uri != state.track?.uri })
        return snapshot
    }

    private func contextRef(from uri: String) -> ContextRef {
        let parts = uri.split(separator: ":").map(String.init)
        let kind = parts.count >= 2 ? parts[1] : "context"
        let title: String
        switch kind {
        case "playlist": title = "Playlist"
        case "album": title = "Album"
        case "artist": title = "Artist"
        case "show": title = "Podcast"
        default: title = "Spotify"
        }
        return ContextRef(uri: uri, kind: kind, title: title, cover_url: nil)
    }

    // MARK: - Player commands

    func togglePlayPause() {
        if localPlayer.isActive {
            localPlayer.togglePlayPause()
            return
        }
        if libraryPlayer.isActive {
            libraryPlayer.togglePlayPause()
            return
        }
        if connectTarget != nil {
            let shouldPause = playback?.isPlaying ?? false
            runConnectAction { api, deviceId in
                if shouldPause {
                    try await api.playerPause(deviceId: deviceId)
                } else {
                    try await api.playerPlay(deviceId: deviceId)
                }
            }
            return
        }
        let shouldPause = playback?.isPlaying ?? false
        if wsConnected {
            applyOptimisticPlayPause(shouldPause: shouldPause)
        }
        sendRemoteCommand(shouldPause ? .pause : .play(uri: nil))
    }

    /// Flip playback immediately for pause/resume so the phone UI never waits
    /// for the round trip to the PC. The next server snapshot confirms it.
    private func applyOptimisticPlayPause(shouldPause: Bool) {
        guard let current = playback, current.track != nil else { return }
        let now = harmoniaNowMs() + serverClockOffsetMs
        let duration = Double(current.track?.duration_ms ?? 0)
        let elapsed = Double(max(0, now - current.position.timestamp_ms)) * max(0, current.position.speed)
        var position = Double(current.position.position_ms) + elapsed
        if duration > 0 {
            position = min(duration, max(0, position))
        }
        var next = current
        if shouldPause {
            next.status = .paused
            next.position = PositionAnchor(
                position_ms: UInt64(max(0, position.rounded())),
                timestamp_ms: now,
                speed: 0
            )
        } else {
            if duration > 0, position >= duration - 120 {
                position = 0
            }
            next.status = .playing
            next.position = PositionAnchor(
                position_ms: UInt64(max(0, position.rounded())),
                timestamp_ms: now,
                speed: 1
            )
        }
        playback = next
    }

    func skipNext() {
        if localPlayer.isActive {
            localPlayer.skipNext()
        } else if libraryPlayer.isActive {
            skipLibraryNext(manual: true)
        } else if connectTarget != nil {
            runConnectAction { api, deviceId in try await api.playerNext(deviceId: deviceId) }
        } else {
            sendRemoteCommand(.next)
        }
    }

    func skipPrevious() {
        if localPlayer.isActive {
            localPlayer.skipPrevious()
        } else if libraryPlayer.isActive {
            if libraryPlayer.currentPositionMs() > 3000 {
                libraryPlayer.seek(toMs: 0)
            } else if let previous = libraryPlayer.previousTrack() {
                playServerTrack(previous, in: libraryPlayer.playlist)
            } else {
                libraryPlayer.seek(toMs: 0)
            }
        } else if connectTarget != nil {
            runConnectAction { api, deviceId in try await api.playerPrevious(deviceId: deviceId) }
        } else {
            sendRemoteCommand(.previous)
        }
    }

    func seek(toMs milliseconds: Double) {
        let target = max(0, milliseconds)
        if localPlayer.isActive {
            localPlayer.seek(toMs: target)
        } else if libraryPlayer.isActive {
            libraryPlayer.seek(toMs: target)
        } else if connectTarget != nil {
            let position = UInt64(target.rounded())
            runConnectAction { api, deviceId in try await api.playerSeek(deviceId: deviceId, positionMs: position) }
        } else {
            sendRemoteCommand(.seek(positionMs: UInt64(target.rounded())))
        }
    }

    func seekBy(deltaMs: Double) {
        seek(toMs: currentPositionMs() + deltaMs)
    }

    func setVolume(_ percent: Int) {
        let clamped = min(100, max(0, percent))
        if localPlayer.isActive {
            localPlayer.volume = Double(clamped) / 100.0
        } else if libraryPlayer.isActive {
            libraryPlayer.volume = Double(clamped) / 100.0
        } else         if connectTarget != nil {
            playback?.volume = clamped
            runConnectAction { api, deviceId in try await api.playerVolume(deviceId: deviceId, volume: clamped) }
        } else {
            playback?.volume = clamped
            sendRemoteCommand(.setVolume(volume: clamped))
        }
    }

    func toggleShuffle() {
        let newValue = !currentShuffle
        if localPlayer.isActive {
            localPlayer.setShuffle(newValue)
        } else if libraryPlayer.isActive {
            libraryPlayer.setShuffle(newValue)
        } else if connectTarget != nil {
            runConnectAction { api, deviceId in try await api.playerShuffle(deviceId: deviceId, enabled: newValue) }
        } else {
            if playback != nil { playback?.shuffle = newValue }
            sendRemoteCommand(.setShuffle(enabled: newValue))
        }
    }

    func cycleRepeat() {
        let mode = currentRepeat.next
        if localPlayer.isActive {
            localPlayer.cycleRepeat()
        } else if libraryPlayer.isActive {
            libraryPlayer.setRepeatMode(mode)
        } else if connectTarget != nil {
            runConnectAction { api, deviceId in try await api.playerRepeat(deviceId: deviceId, mode: mode) }
        } else {
            if playback != nil { playback?.repeat = mode }
            sendRemoteCommand(.setRepeat(mode: mode))
        }
    }

    private func runConnectAction(_ action: @escaping @Sendable (APIClient, String) async throws -> Void) {
        guard let target = connectTarget else { return }
        Task { [weak self] in
            guard let self else { return }
            do {
                try await action(self.api, target.id)
                await self.refreshPhoneState(publish: true, showErrors: false)
            } catch {
                self.showToast(error.localizedDescription, level: .warn)
            }
        }
    }

    private func sendRemoteCommand(_ command: PlayerCommand, targetDeviceId: String? = nil) {
        guard wsConnected else {
            showToast("Offline. Changes will sync when the connection returns.", level: .warn)
            return
        }
        guard syncEnabled else {
            showToast("Devices are unsynced. Sync them to control music on another device.", level: .info)
            return
        }
        let commandId = UUID().uuidString
        socket.send(.remoteCommand(commandId: commandId, targetDeviceId: targetDeviceId, command: command))
    }

    // MARK: - Play entry points

    /// Play a Spotify song, album, playlist or artist on this iPhone through
    /// the official Spotify app (Spotify Connect). No upload or desktop needed.
    private func playSpotifyOnPhone(_ request: SpotifyPhoneRequest) {
        guard session != nil else { return }
        Task { [weak self] in
            guard let self else { return }
            if let target = await self.ensurePhoneSpotifyTarget() {
                await self.runPhoneSpotifyRequest(request, deviceId: target.id)
            } else {
                self.openSpotifyForPhone(request)
            }
        }
    }

    private func runPhoneSpotifyRequest(_ request: SpotifyPhoneRequest, deviceId: String) async {
        do {
            switch request {
            case .track(let uri):
                try await api.playerPlay(deviceId: deviceId, uris: [uri])
            case .context(let uri, let shuffle):
                try await api.playerPlay(deviceId: deviceId, contextUri: uri)
                if shuffle {
                    try await api.playerShuffle(deviceId: deviceId, enabled: true)
                }
            case .tracks(let uris, let shuffle):
                try await api.playerPlay(deviceId: deviceId, uris: Array(uris.prefix(100)))
                if shuffle {
                    try await api.playerShuffle(deviceId: deviceId, enabled: true)
                }
            }
            await refreshPhoneState(publish: true, showErrors: false)
        } catch {
            showToast(error.localizedDescription, level: .warn)
        }
    }

    /// Open the official Spotify app with a song or collection when Spotify has
    /// not listed this iPhone as a Connect device yet. Spotify starts playback
    /// itself and registers the iPhone as a device.
    private func openSpotifyForPhone(_ request: SpotifyPhoneRequest) {
        let uri: String?
        switch request {
        case .track(let value):
            uri = value
        case .context(let value, _):
            uri = value
        case .tracks(let values, _):
            uri = values.first
        }
        let hasSpotifyApp = URL(string: "spotify://").map { UIApplication.shared.canOpenURL($0) } ?? false
        guard hasSpotifyApp else {
            showToast("Install the official Spotify app on this iPhone to play Spotify songs here.", level: .info)
            return
        }
        if let uri, openSpotifyApp(uri: uri) {
            showToast("Opening Spotify on this iPhone…", level: .info)
        } else {
            showToast("Open the Spotify app on this iPhone, then tap the song again.", level: .info)
        }
    }

    @discardableResult
    private func openSpotifyApp(uri: String) -> Bool {
        guard uri.hasPrefix("spotify:"), let url = URL(string: uri),
              let spotifyApp = URL(string: "spotify://"),
              UIApplication.shared.canOpenURL(spotifyApp) else { return false }
        pendingSpotifyAdopt = true
        UIApplication.shared.open(url) { [weak self] opened in
            Task { @MainActor [weak self] in
                guard let self else { return }
                if !opened {
                    self.pendingSpotifyAdopt = false
                    self.showToast("Could not open the official Spotify app.", level: .warn)
                }
            }
        }
        return true
    }

    /// Open the official Spotify app with a URI and wait for iOS to accept it.
    private func openSpotifyAppAndWait(uri: String) async -> Bool {
        guard uri.hasPrefix("spotify:"), let url = URL(string: uri),
              let spotifyApp = URL(string: "spotify://"),
              UIApplication.shared.canOpenURL(spotifyApp) else { return false }
        pendingSpotifyAdopt = true
        let opened = await withCheckedContinuation { (continuation: CheckedContinuation<Bool, Never>) in
            UIApplication.shared.open(url) { success in
                continuation.resume(returning: success)
            }
        }
        if !opened {
            pendingSpotifyAdopt = false
        }
        return opened
    }

    func play(track: Track) {
        switch activeRoute {
        case .local:
            showToast("Local files are playing. Choose a Spotify device in Devices to play Spotify tracks.", level: .info)
        case .library:
            showToast("Harmonia library songs are playing. Stop them before playing Spotify tracks.", level: .info)
        case .connect:
            runConnectAction { api, deviceId in
                try await api.playerPlay(deviceId: deviceId, uris: [track.uri])
            }
        case .remote:
            sendRemoteCommand(.play(uri: track.uri))
        case .none:
            playSpotifyOnPhone(.track(track.uri))
        }
    }

    func playContext(uri: String, shuffle: Bool = false) {
        switch activeRoute {
        case .local:
            showToast("Local files are playing. Stop them before starting a Spotify context.", level: .info)
        case .library:
            showToast("Harmonia library songs are playing. Stop them before starting a Spotify context.", level: .info)
        case .connect:
            runConnectAction { api, deviceId in
                try await api.playerPlay(deviceId: deviceId, contextUri: uri)
                if shuffle {
                    try await api.playerShuffle(deviceId: deviceId, enabled: true)
                }
            }
        case .remote:
            sendRemoteCommand(.play(uri: uri))
            if shuffle {
                sendRemoteCommand(.setShuffle(enabled: true))
            }
        case .none:
            playSpotifyOnPhone(.context(uri, shuffle: shuffle))
        }
    }

    func playTracks(_ tracks: [Track], shuffle: Bool = false) {
        guard !tracks.isEmpty else { return }
        let ordered = shuffle ? tracks.shuffled() : tracks
        switch activeRoute {
        case .local:
            showToast("Local files are playing. Stop them before starting Spotify tracks.", level: .info)
        case .library:
            showToast("Harmonia library songs are playing. Stop them before starting Spotify tracks.", level: .info)
        case .connect:
            let uris = Array(ordered.prefix(100)).map { $0.uri }
            runConnectAction { api, deviceId in
                try await api.playerPlay(deviceId: deviceId, uris: uris)
                if shuffle {
                    try await api.playerShuffle(deviceId: deviceId, enabled: true)
                }
            }
        case .remote:
            guard let first = ordered.first else { return }
            sendRemoteCommand(.play(uri: first.uri))
            let tail = Array(ordered.dropFirst().prefix(12))
            for track in tail.reversed() {
                sendRemoteCommand(.addToQueue(uri: track.uri))
            }
            if shuffle {
                sendRemoteCommand(.setShuffle(enabled: true))
            }
        case .none:
            playSpotifyOnPhone(.tracks(ordered.map { $0.uri }, shuffle: shuffle))
        }
    }

    func addToQueue(track: Track) {
        switch activeRoute {
        case .local:
            showToast("The local queue only holds your imported files.", level: .info)
        case .library:
            showToast("The library queue holds your server songs.", level: .info)
        case .connect:
            guard connectTarget != nil else { return }
            Task { [weak self] in
                guard let self, let target = self.connectTarget else { return }
                do {
                    try await self.api.playerQueue(deviceId: target.id, uri: track.uri)
                    self.phoneUpcoming.append(QueueEntry(uid: track.uri, source: "queue", track: track))
                    await self.refreshPhoneState(publish: true, showErrors: false)
                    self.showToast("Added “\(track.title)” to the queue.", level: .success)
                } catch {
                    self.showToast(error.localizedDescription, level: .warn)
                }
            }
        case .remote:
            sendRemoteCommand(.addToQueue(uri: track.uri))
            showToast("Added “\(track.title)” to the queue.", level: .info)
        case .none:
            addSpotifyToQueueOnPhone(track)
        }
    }

    private func addSpotifyToQueueOnPhone(_ track: Track) {
        guard session != nil else { return }
        Task { [weak self] in
            guard let self else { return }
            guard let target = await self.ensurePhoneSpotifyTarget() else {
                self.showToast("Start a Spotify song on this iPhone first, then add songs to the queue.", level: .info)
                return
            }
            do {
                try await self.api.playerQueue(deviceId: target.id, uri: track.uri)
                self.phoneUpcoming.append(QueueEntry(uid: track.uri, source: "queue", track: track))
                await self.refreshPhoneState(publish: true, showErrors: false)
                self.showToast("Added “\(track.title)” to the queue.", level: .success)
            } catch {
                self.showToast(error.localizedDescription, level: .warn)
            }
        }
    }

    // MARK: - Incoming remote commands

    private func handleIncomingCommand(commandId: String, fromDeviceId: String, fromDeviceName: String, command: PlayerCommand) async {
        _ = fromDeviceId
        _ = fromDeviceName
        if syncEnabled, let myId = myDeviceId, let chosen = playbackDeviceId, chosen != myId {
            socket.send(.commandResult(
                commandId: commandId,
                ok: false,
                error: "This iPhone is not the chosen playback device."
            ))
            return
        }
        if libraryPlayer.isActive {
            if libraryPlayer.applyRemoteCommand(command) {
                socket.send(.commandResult(commandId: commandId, ok: true, error: nil))
                return
            }
            socket.send(.commandResult(commandId: commandId, ok: false, error: "This command is not available for library playback."))
            return
        }
        if localPlayer.isActive {
            if localPlayer.applyRemoteCommand(command) {
                socket.send(.commandResult(commandId: commandId, ok: true, error: nil))
                return
            }
            if let target = connectTarget {
                await executeConnectCommand(commandId: commandId, command: command, deviceId: target.id)
            } else {
                socket.send(.commandResult(commandId: commandId, ok: false, error: "This command is not available for local playback."))
            }
            return
        }
        if let target = connectTarget {
            await executeConnectCommand(commandId: commandId, command: command, deviceId: target.id)
            return
        }
        // The PC chose this iPhone (or sent a song to it) while Spotify on this
        // iPhone is idle: start the official Spotify app here automatically.
        let startsSpotify: Bool
        switch command {
        case .play, .activate:
            startsSpotify = true
        default:
            startsSpotify = false
        }
        if startsSpotify, let target = await ensurePhoneSpotifyTarget() {
            await executeConnectCommand(commandId: commandId, command: command, deviceId: target.id)
            return
        }
        if case .play(let uri?) = command, uri.hasPrefix("spotify:") {
            if await openSpotifyAppAndWait(uri: uri) {
                socket.send(.commandResult(commandId: commandId, ok: true, error: nil))
            } else {
                socket.send(.commandResult(
                    commandId: commandId,
                    ok: false,
                    error: "The iPhone could not open Spotify. Open the Spotify app on the iPhone and try again."
                ))
            }
            return
        }
        socket.send(.commandResult(commandId: commandId, ok: false, error: "not_playing"))
    }

    private func executeConnectCommand(commandId: String, command: PlayerCommand, deviceId: String) async {
        do {
            switch command {
            case .play(let uri):
                if let uri {
                    if uri.contains(":track:") || uri.contains(":episode:") {
                        try await api.playerPlay(deviceId: deviceId, uris: [uri])
                    } else {
                        try await api.playerPlay(deviceId: deviceId, contextUri: uri)
                    }
                } else {
                    try await api.playerPlay(deviceId: deviceId)
                }
            case .pause:
                try await api.playerPause(deviceId: deviceId)
            case .next:
                try await api.playerNext(deviceId: deviceId)
            case .previous:
                try await api.playerPrevious(deviceId: deviceId)
            case .seek(let positionMs):
                try await api.playerSeek(deviceId: deviceId, positionMs: positionMs)
            case .setVolume(let volume):
                try await api.playerVolume(deviceId: deviceId, volume: volume)
            case .setShuffle(let enabled):
                try await api.playerShuffle(deviceId: deviceId, enabled: enabled)
            case .setRepeat(let mode):
                try await api.playerRepeat(deviceId: deviceId, mode: mode)
            case .addToQueue(let uri):
                try await api.playerQueue(deviceId: deviceId, uri: uri)
            case .activate:
                try await api.handoff(deviceId: deviceId, play: true)
            case .deactivate:
                break
            }
            await refreshPhoneState(publish: true, showErrors: false)
            socket.send(.commandResult(commandId: commandId, ok: true, error: nil))
        } catch {
            socket.send(.commandResult(commandId: commandId, ok: false, error: error.localizedDescription))
        }
    }

    // MARK: - Catalogue helpers

    func fetchHome() async throws -> HomeFeed {
        let feed = try await api.home()
        var uris = feed.recently_played.map { $0.uri }
        uris.append(contentsOf: feed.top_tracks.map { $0.uri })
        await refreshLikedStatus(uris: uris)
        return feed
    }

    func fetchLibrary() async throws -> LibrarySnapshot {
        let library = try await api.library()
        for track in library.liked_tracks {
            likedURIs.insert(track.uri)
        }
        return library
    }

    func search(query: String, offset: Int = 0) async throws -> SearchResults {
        let results = try await api.search(query: query, offset: offset)
        await refreshLikedStatus(uris: results.tracks.map { $0.uri })
        return results
    }

    func fetchPlaylist(id: String, offset: Int = 0) async throws -> PlaylistDetail {
        let detail = try await api.playlist(id: id, offset: offset)
        await refreshLikedStatus(uris: detail.tracks.map { $0.uri })
        return detail
    }

    func fetchAlbum(id: String) async throws -> AlbumDetail {
        let detail = try await api.album(id: id)
        await refreshLikedStatus(uris: detail.tracks.map { $0.uri })
        return detail
    }

    func fetchArtist(id: String) async throws -> ArtistDetail {
        try await api.artist(id: id)
    }

    func refreshLikedStatus(uris: [String]) async {
        let unique = Array(Set(uris.filter { !$0.isEmpty })).sorted()
        guard !unique.isEmpty, session != nil else { return }
        var index = 0
        while index < unique.count {
            let upper = min(index + 40, unique.count)
            let chunk = Array(unique[index..<upper])
            index = upper
            do {
                let response = try await api.libraryContains(uris: chunk)
                for (offset, saved) in response.saved.enumerated() where offset < chunk.count {
                    if saved {
                        likedURIs.insert(chunk[offset])
                    } else {
                        likedURIs.remove(chunk[offset])
                    }
                }
            } catch {
                return
            }
        }
    }

    func isLiked(_ track: Track) -> Bool {
        likedURIs.contains(track.uri)
    }

    func toggleLiked(_ track: Track) async {
        guard !track.uri.isEmpty else { return }
        let wasLiked = likedURIs.contains(track.uri)
        if wasLiked {
            likedURIs.remove(track.uri)
        } else {
            likedURIs.insert(track.uri)
        }
        do {
            try await api.setSaved(uri: track.uri, saved: !wasLiked)
        } catch {
            if wasLiked {
                likedURIs.insert(track.uri)
            } else {
                likedURIs.remove(track.uri)
            }
            showToast(error.localizedDescription, level: .warn)
        }
    }

    func createPlaylist(name: String, description: String?, isPublic: Bool) async throws -> PlaylistSummary {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw APIError(code: "validation_error", message: "Enter a playlist name.")
        }
        let summary = try await api.createPlaylist(name: trimmed, description: description, isPublic: isPublic)
        showToast("Created “\(summary.name)” in your Spotify library.", level: .success)
        return summary
    }

    // MARK: - Visualizer relay

    /// Called by Now Playing while the screen is visible and the app is active.
    /// The PC is only asked to stream frames when it owns a playing track, so
    /// opening Now Playing for local or phone playback never wakes PC capture.
    func setVisualizerScreenActive(_ active: Bool) {
        visualizerScreenActive = active
        refreshBakedVisualizerLoop()
        refreshVisualizerWatchDemand()
    }

    private var wantsVisualizerWatch: Bool {
        guard visualizerScreenActive, session != nil,
              let remoteId = remotePlaybackDeviceId,
              let snapshot = playback, let track = snapshot.track,
              snapshot.owner_device_id == remoteId else {
            return false
        }
        return !track.uri.hasPrefix("library:")
    }

    private func refreshVisualizerWatchDemand() {
        let wants = wantsVisualizerWatch
        guard wants != visualizerWatching else { return }
        visualizerWatching = wants
        if wsConnected {
            socket.send(.visualizerWatch(active: wants))
        }
        if !wants {
            remoteVisualizer.clear()
        }
    }

    // MARK: - Devices

    func unlinkDevice(_ device: DeviceSummary) async {
        // Devices keep separate sign-ins; this phone can only sign itself out.
        guard device.id == myDeviceId else { return }
        await signOut()
    }

    // MARK: - Updates

    /// Check GitHub for a newer release. Sideloaded iPhone apps cannot install
    /// updates themselves, so this surfaces the update and release links.
    func checkForUpdates(silent: Bool = false) async {
        if isCheckingForUpdates { return }
        isCheckingForUpdates = true
        defer { isCheckingForUpdates = false }
        do {
            let info = try await UpdateChecker.fetchLatest(currentVersion: Self.appVersion)
            updateInfo = info
            if let info {
                updateCheckMessage = "Update \(info.version) available"
                if silent && !didNotifyUpdate {
                    didNotifyUpdate = true
                    showToast("Harmonia \(info.version) is available. Open Settings → Updates.", level: .info)
                }
            } else {
                updateInfo = nil
                updateCheckMessage = "Up to date"
                if !silent {
                    showToast("Harmonia is up to date.", level: .success)
                }
            }
        } catch {
            if !silent {
                updateCheckMessage = "Could not check for updates"
                showToast(error.localizedDescription, level: .warn)
            }
        }
    }

    // MARK: - Toasts

    func showToast(_ text: String, level: ToastLevel = .info) {
        let message = ToastMessage(level: level, text: text)
        toast = message
        toastTask?.cancel()
        toastTask = Task { [weak self] in
            do {
                try await Task.sleep(nanoseconds: 3_600_000_000)
            } catch {
                return
            }
            guard let self, !Task.isCancelled else { return }
            if self.toast?.id == message.id {
                self.toast = nil
            }
        }
    }

    func dismissToast() {
        toastTask?.cancel()
        toast = nil
    }
}
