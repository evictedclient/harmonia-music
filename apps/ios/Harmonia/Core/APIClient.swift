import Foundation

/// Error body returned by the backend, or a local transport error.
struct APIError: Error, LocalizedError, Decodable, Equatable {
    let code: String
    let message: String

    var errorDescription: String? { message }

    static func transport(_ error: Error) -> APIError {
        let ns = error as NSError
        if ns.domain == NSURLErrorDomain {
            switch ns.code {
            case NSURLErrorNotConnectedToInternet, NSURLErrorNetworkConnectionLost, NSURLErrorCannotConnectToHost, NSURLErrorCannotFindHost, NSURLErrorTimedOut:
                return APIError(code: "offline", message: "Cannot reach Harmonia. Check the server address and your connection.")
            default:
                break
            }
        }
        return APIError(code: "network_error", message: "The request did not complete. Try again.")
    }
}

private struct ErrorEnvelope: Decodable {
    let error: APIError
}

private struct ClaimBody: Encodable {
    let token: String
    let device_name: String
    let platform: String
}

private struct MobileStartBody: Encodable {
    let device_name: String
}

private struct MobileExchangeBody: Encodable {
    let exchange_code: String
    let device_name: String
    let platform: String
}

private struct RefreshBody: Encodable {
    let refresh_token: String
}

private struct CreatePlaylistBody: Encodable {
    let name: String
    let description: String?
    let `public`: Bool?
}

private struct AddItemsBody: Encodable {
    let uris: [String]
    let position: UInt32?
}

private struct RemoveItemsBody: Encodable {
    let uris: [String]
    let snapshot_id: String?
}

private struct ReorderItemsBody: Encodable {
    let range_start: Int
    let insert_before: Int
    let range_length: Int?
    let snapshot_id: String?
}

private struct LibraryItemsBody: Encodable {
    let uris: [String]
}

private struct HandoffBody: Encodable {
    let device_id: String
    let play: Bool?
}

private struct DeviceScopedBody: Encodable {
    let device_id: String?
}

private struct PlayBody: Encodable {
    let device_id: String?
    let uris: [String]?
    let context_uri: String?
    let offset_uri: String?
    let position_ms: UInt64?
}

private struct SeekBody: Encodable {
    let device_id: String?
    let position_ms: UInt64
}

private struct VolumeBody: Encodable {
    let device_id: String?
    let volume: Int
}

private struct ShuffleBody: Encodable {
    let device_id: String?
    let enabled: Bool
}

private struct RepeatBody: Encodable {
    let device_id: String?
    let mode: RepeatMode
}

private struct QueueAddBody: Encodable {
    let device_id: String?
    let uri: String
}

private struct SyncModeBody: Encodable {
    let enabled: Bool
}

private struct SyncDeviceBody: Encodable {
    let device_id: String
}

/// Async REST client. Holds no UI state; `AppModel` owns the session.
actor APIClient {
    private let store: SessionStore
    private let urlSession: URLSession
    private var refreshTask: Task<TokenPair, Error>?
    private var sessionEpoch: UInt64 = 0
    private var authFailureHandler: (@Sendable () -> Void)?

    init(store: SessionStore = .shared) {
        self.store = store
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 30
        // Server-song uploads, downloads and baked visualizers can be large.
        configuration.timeoutIntervalForResource = 300
        configuration.waitsForConnectivity = false
        configuration.httpCookieStorage = nil
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        self.urlSession = URLSession(configuration: configuration)
    }

    func setAuthFailureHandler(_ handler: @escaping @Sendable () -> Void) {
        authFailureHandler = handler
    }

    // MARK: - URL helpers

    static func normalizeBaseURL(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, var comps = URLComponents(string: trimmed) else { return nil }
        guard let scheme = comps.scheme?.lowercased(), scheme == "http" || scheme == "https" else { return nil }
        guard let host = comps.host, !host.isEmpty else { return nil }
        if scheme == "http" {
            let localHosts = ["localhost", "127.0.0.1", "::1", "[::1]"]
            guard localHosts.contains(host.lowercased()) else { return nil }
        }
        comps.query = nil
        comps.fragment = nil
        var path = comps.path
        if path == "/" { path = "" }
        while path.hasSuffix("/") { path.removeLast() }
        comps.path = path
        return comps.url?.absoluteString
    }

    static func webSocketURL(baseURL: String) -> URL? {
        guard var comps = URLComponents(string: baseURL) else { return nil }
        let secure = comps.scheme?.lowercased() == "https"
        comps.scheme = secure ? "wss" : "ws"
        var path = comps.path
        if path.hasSuffix("/") { path.removeLast() }
        comps.path = path + "/v1/ws"
        comps.query = nil
        comps.fragment = nil
        return comps.url
    }

    private func makeURL(base: String, path: String, query: [URLQueryItem]) throws -> URL {
        guard var comps = URLComponents(string: base) else {
            throw APIError(code: "bad_url", message: "The server address is not valid.")
        }
        var basePath = comps.path
        if basePath == "/" || basePath.isEmpty { basePath = "" }
        while basePath.hasSuffix("/") { basePath.removeLast() }
        comps.path = basePath + path
        comps.queryItems = query.isEmpty ? nil : query
        guard let url = comps.url else {
            throw APIError(code: "bad_url", message: "The server address is not valid.")
        }
        return url
    }

    // MARK: - Token handling

    /// Returns a valid access token, refreshing it when needed. Refresh calls
    /// are single-flight so a rotating refresh token is never spent twice.
    func validAccessToken(forceRefresh: Bool = false) async throws -> String {
        guard let tokens = store.loadTokens() else {
            throw APIError(code: "not_signed_in", message: "Sign in first.")
        }
        if !forceRefresh && tokens.access_expires_at > harmoniaNowMs() + 30_000 {
            return tokens.access_token
        }
        let epoch = sessionEpoch
        let task: Task<TokenPair, Error>
        if let existing = refreshTask {
            task = existing
        } else {
            let refreshToken = tokens.refresh_token
            let created = Task<TokenPair, Error> {
                try await Self.performRefresh(urlSession: self.urlSession, baseURL: self.store.baseURL, refreshToken: refreshToken)
            }
            refreshTask = created
            task = created
        }
        do {
            let pair = try await task.value
            refreshTask = nil
            // A sign-out or a different sign-in can happen while refresh is in
            // flight. Never write those tokens back into a cleared Keychain.
            guard epoch == sessionEpoch,
                  let current = store.loadTokens(),
                  current.refresh_token == tokens.refresh_token,
                  current.device.id == tokens.device.id else {
                throw APIError(code: "not_signed_in", message: "Sign in first.")
            }
            store.saveTokens(pair)
            return pair.access_token
        } catch {
            refreshTask = nil
            if let apiError = error as? APIError, apiError.code == "unauthorized" || apiError.code == "session_expired" {
                authFailureHandler?()
                throw APIError(code: "session_expired", message: "Your session expired. Scan the desktop QR code again.")
            }
            throw error
        }
    }

    private static func performRefresh(urlSession: URLSession, baseURL: String, refreshToken: String) async throws -> TokenPair {
        let normalized = baseURL.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard let url = URL(string: normalized + "/v1/device/refresh") else {
            throw APIError(code: "bad_url", message: "The server address is not valid.")
        }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try? JSONEncoder().encode(RefreshBody(refresh_token: refreshToken))
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await urlSession.data(for: request)
        } catch {
            throw APIError.transport(error)
        }
        guard let http = response as? HTTPURLResponse else {
            throw APIError(code: "network_error", message: "The server sent an unexpected response.")
        }
        guard (200..<300).contains(http.statusCode) else {
            throw decodeError(data: data, status: http.statusCode)
        }
        do {
            return try JSONDecoder().decode(TokenPair.self, from: data)
        } catch {
            throw APIError(code: "decode_error", message: "The server sent an unexpected response.")
        }
    }

    // MARK: - Core request

    private func rawRequest(method: String, base: String, path: String, query: [URLQueryItem] = [], bodyData: Data? = nil, token: String?) async throws -> (Data, HTTPURLResponse) {
        let url = try makeURL(base: base, path: path, query: query)
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("Harmonia-iOS/\(HarmoniaAppVersion.string)", forHTTPHeaderField: "User-Agent")
        if let bodyData {
            request.httpBody = bodyData
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let token {
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        do {
            let (data, response) = try await urlSession.data(for: request)
            guard let http = response as? HTTPURLResponse else {
                throw APIError(code: "network_error", message: "The server sent an unexpected response.")
            }
            return (data, http)
        } catch let api as APIError {
            throw api
        } catch {
            throw APIError.transport(error)
        }
    }

    private static func decodeError(data: Data, status: Int) -> APIError {
        if let envelope = try? JSONDecoder().decode(ErrorEnvelope.self, from: data) {
            return envelope.error
        }
        switch status {
        case 400: return APIError(code: "bad_request", message: "The server rejected the request.")
        case 401: return APIError(code: "unauthorized", message: "Sign in again to continue.")
        case 403: return APIError(code: "forbidden", message: "Spotify did not allow this request.")
        case 404: return APIError(code: "not_found", message: "That item was not found.")
        case 409: return APIError(code: "conflict", message: "That action conflicts with the current state.")
        case 410: return APIError(code: "gone", message: "That code has expired.")
        case 413: return APIError(code: "too_large", message: "The request is too large.")
        case 429: return APIError(code: "rate_limited", message: "Too many requests. Wait a moment and try again.")
        case 500...599: return APIError(code: "server_error", message: "The Harmonia backend had a problem. Try again.")
        default: return APIError(code: "http_error", message: "The request failed (\(status)).")
        }
    }

    private func authorizedRequest<T: Decodable>(_ type: T.Type, method: String, path: String, query: [URLQueryItem] = [], bodyData: Data? = nil, retryOn401: Bool = true) async throws -> T {
        let base = store.baseURL
        let token = try await validAccessToken()
        let (data, http) = try await rawRequest(method: method, base: base, path: path, query: query, bodyData: bodyData, token: token)
        if http.statusCode == 401 && retryOn401 {
            let fresh = try await validAccessToken(forceRefresh: true)
            let (retryData, retryHTTP) = try await rawRequest(method: method, base: base, path: path, query: query, bodyData: bodyData, token: fresh)
            guard (200..<300).contains(retryHTTP.statusCode) else {
                throw Self.decodeError(data: retryData, status: retryHTTP.statusCode)
            }
            do {
                return try JSONDecoder().decode(T.self, from: retryData)
            } catch {
                throw APIError(code: "decode_error", message: "The server sent an unexpected response.")
            }
        }
        guard (200..<300).contains(http.statusCode) else {
            throw Self.decodeError(data: data, status: http.statusCode)
        }
        do {
            return try JSONDecoder().decode(T.self, from: data)
        } catch {
            throw APIError(code: "decode_error", message: "The server sent an unexpected response.")
        }
    }

    private func authorizedNoContent(method: String, path: String, query: [URLQueryItem] = [], bodyData: Data? = nil, retryOn401: Bool = true) async throws {
        let base = store.baseURL
        let token = try await validAccessToken()
        let (data, http) = try await rawRequest(method: method, base: base, path: path, query: query, bodyData: bodyData, token: token)
        if http.statusCode == 401 && retryOn401 {
            let fresh = try await validAccessToken(forceRefresh: true)
            let (retryData, retryHTTP) = try await rawRequest(method: method, base: base, path: path, query: query, bodyData: bodyData, token: fresh)
            guard (200..<300).contains(retryHTTP.statusCode) else {
                throw Self.decodeError(data: retryData, status: retryHTTP.statusCode)
            }
            return
        }
        guard (200..<300).contains(http.statusCode) else {
            throw Self.decodeError(data: data, status: http.statusCode)
        }
    }

    private func unauthorizedRequest<T: Decodable>(_ type: T.Type, base: String, path: String, bodyData: Data? = nil) async throws -> T {
        let (data, http) = try await rawRequest(method: "POST", base: base, path: path, bodyData: bodyData, token: nil)
        guard (200..<300).contains(http.statusCode) else {
            throw Self.decodeError(data: data, status: http.statusCode)
        }
        do {
            return try JSONDecoder().decode(T.self, from: data)
        } catch {
            throw APIError(code: "decode_error", message: "The server sent an unexpected response.")
        }
    }

    private func encode<T: Encodable>(_ value: T) throws -> Data {
        do {
            return try JSONEncoder().encode(value)
        } catch {
            throw APIError(code: "encode_error", message: "Could not prepare the request.")
        }
    }

    // MARK: - Public sign-in endpoints

    func claimPairing(baseURL: String, token: String, deviceName: String) async throws -> TokenPair {
        let body = try encode(ClaimBody(token: token, device_name: deviceName, platform: "ios"))
        return try await unauthorizedRequest(TokenPair.self, base: baseURL, path: "/v1/pairing/claim", bodyData: body)
    }

    func startMobileAuth(baseURL: String, deviceName: String) async throws -> MobileAuthStart {
        let body = try encode(MobileStartBody(device_name: deviceName))
        return try await unauthorizedRequest(MobileAuthStart.self, base: baseURL, path: "/v1/auth/mobile/start", bodyData: body)
    }

    func exchangeMobileAuth(baseURL: String, exchangeCode: String, deviceName: String) async throws -> TokenPair {
        let body = try encode(MobileExchangeBody(exchange_code: exchangeCode, device_name: deviceName, platform: "ios"))
        return try await unauthorizedRequest(TokenPair.self, base: baseURL, path: "/v1/auth/mobile/exchange", bodyData: body)
    }

    // MARK: - Account & devices

    func me() async throws -> MeResponse {
        try await authorizedRequest(MeResponse.self, method: "GET", path: "/v1/me")
    }

    /// Stop any in-flight refresh from persisting tokens after sign-out.
    func invalidateSession() {
        sessionEpoch &+= 1
        refreshTask?.cancel()
        refreshTask = nil
    }

    /// Revoke the device with an explicit token so local tokens can be cleared
    /// before the network call finishes.
    func logout(accessToken: String) async throws {
        let base = store.baseURL
        let (data, http) = try await rawRequest(method: "POST", base: base, path: "/v1/logout", bodyData: nil, token: accessToken)
        guard (200..<300).contains(http.statusCode) else {
            throw Self.decodeError(data: data, status: http.statusCode)
        }
    }

    func unlinkDevice(id: String) async throws {
        try await authorizedNoContent(method: "DELETE", path: "/v1/devices/\(id)")
    }

    // MARK: - Catalogue

    func home() async throws -> HomeFeed {
        try await authorizedRequest(HomeFeed.self, method: "GET", path: "/v1/catalog/home")
    }

    func search(query: String, types: [String] = ["track", "album", "artist", "playlist"], limit: Int = 5, offset: Int = 0) async throws -> SearchResults {
        let items = [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "type", value: types.joined(separator: ",")),
            URLQueryItem(name: "limit", value: String(min(10, max(1, limit)))),
            URLQueryItem(name: "offset", value: String(max(0, offset)))
        ]
        return try await authorizedRequest(SearchResults.self, method: "GET", path: "/v1/catalog/search", query: items)
    }

    func library() async throws -> LibrarySnapshot {
        try await authorizedRequest(LibrarySnapshot.self, method: "GET", path: "/v1/catalog/library")
    }

    func playlist(id: String, offset: Int = 0, limit: Int = 50) async throws -> PlaylistDetail {
        let query = [
            URLQueryItem(name: "offset", value: String(max(0, offset))),
            URLQueryItem(name: "limit", value: String(max(1, min(100, limit))))
        ]
        return try await authorizedRequest(PlaylistDetail.self, method: "GET", path: "/v1/catalog/playlists/\(id)", query: query)
    }

    func createPlaylist(name: String, description: String?, isPublic: Bool) async throws -> PlaylistSummary {
        let body = try encode(CreatePlaylistBody(name: name, description: description, public: isPublic))
        return try await authorizedRequest(PlaylistSummary.self, method: "POST", path: "/v1/catalog/playlists", bodyData: body)
    }

    func addPlaylistItems(playlistId: String, uris: [String]) async throws -> SnapshotIdResponse {
        let body = try encode(AddItemsBody(uris: uris, position: nil))
        return try await authorizedRequest(SnapshotIdResponse.self, method: "POST", path: "/v1/catalog/playlists/\(playlistId)/items", bodyData: body)
    }

    func removePlaylistItems(playlistId: String, uris: [String], snapshotId: String?) async throws -> SnapshotIdResponse {
        let body = try encode(RemoveItemsBody(uris: uris, snapshot_id: snapshotId))
        return try await authorizedRequest(SnapshotIdResponse.self, method: "DELETE", path: "/v1/catalog/playlists/\(playlistId)/items", bodyData: body)
    }

    func reorderPlaylistItems(playlistId: String, rangeStart: Int, insertBefore: Int, rangeLength: Int? = 1, snapshotId: String?) async throws -> SnapshotIdResponse {
        let body = try encode(ReorderItemsBody(range_start: rangeStart, insert_before: insertBefore, range_length: rangeLength, snapshot_id: snapshotId))
        return try await authorizedRequest(SnapshotIdResponse.self, method: "PUT", path: "/v1/catalog/playlists/\(playlistId)/items", bodyData: body)
    }

    func album(id: String) async throws -> AlbumDetail {
        try await authorizedRequest(AlbumDetail.self, method: "GET", path: "/v1/catalog/albums/\(id)")
    }

    func artist(id: String) async throws -> ArtistDetail {
        try await authorizedRequest(ArtistDetail.self, method: "GET", path: "/v1/catalog/artists/\(id)")
    }

    func libraryContains(uris: [String]) async throws -> SavedItemsResponse {
        let query = [URLQueryItem(name: "uris", value: uris.joined(separator: ","))]
        return try await authorizedRequest(SavedItemsResponse.self, method: "GET", path: "/v1/catalog/library/contains", query: query)
    }

    func setSaved(uri: String, saved: Bool) async throws {
        let body = try encode(LibraryItemsBody(uris: [uri]))
        try await authorizedNoContent(method: saved ? "PUT" : "DELETE", path: "/v1/catalog/library", bodyData: body)
    }

    // MARK: - Connect & player

    func connectDevices() async throws -> ConnectDevicesResponse {
        try await authorizedRequest(ConnectDevicesResponse.self, method: "GET", path: "/v1/playback/connect-devices")
    }

    func handoff(deviceId: String, play: Bool = true) async throws {
        let body = try encode(HandoffBody(device_id: deviceId, play: play))
        try await authorizedNoContent(method: "POST", path: "/v1/playback/handoff", bodyData: body)
    }

    func playerState() async throws -> SpotifyPlayerState {
        try await authorizedRequest(SpotifyPlayerState.self, method: "GET", path: "/v1/player/state")
    }

    func playerPlay(deviceId: String?, uris: [String]? = nil, contextUri: String? = nil, offsetUri: String? = nil, positionMs: UInt64? = nil) async throws {
        let body = try encode(PlayBody(device_id: deviceId, uris: uris, context_uri: contextUri, offset_uri: offsetUri, position_ms: positionMs))
        try await authorizedNoContent(method: "POST", path: "/v1/player/play", bodyData: body)
    }

    func playerPause(deviceId: String?) async throws {
        let body = try encode(DeviceScopedBody(device_id: deviceId))
        try await authorizedNoContent(method: "POST", path: "/v1/player/pause", bodyData: body)
    }

    func playerNext(deviceId: String?) async throws {
        let body = try encode(DeviceScopedBody(device_id: deviceId))
        try await authorizedNoContent(method: "POST", path: "/v1/player/next", bodyData: body)
    }

    func playerPrevious(deviceId: String?) async throws {
        let body = try encode(DeviceScopedBody(device_id: deviceId))
        try await authorizedNoContent(method: "POST", path: "/v1/player/previous", bodyData: body)
    }

    func playerSeek(deviceId: String?, positionMs: UInt64) async throws {
        let body = try encode(SeekBody(device_id: deviceId, position_ms: positionMs))
        try await authorizedNoContent(method: "POST", path: "/v1/player/seek", bodyData: body)
    }

    func playerVolume(deviceId: String?, volume: Int) async throws {
        let body = try encode(VolumeBody(device_id: deviceId, volume: min(100, max(0, volume))))
        try await authorizedNoContent(method: "POST", path: "/v1/player/volume", bodyData: body)
    }

    func playerShuffle(deviceId: String?, enabled: Bool) async throws {
        let body = try encode(ShuffleBody(device_id: deviceId, enabled: enabled))
        try await authorizedNoContent(method: "POST", path: "/v1/player/shuffle", bodyData: body)
    }

    func playerRepeat(deviceId: String?, mode: RepeatMode) async throws {
        let body = try encode(RepeatBody(device_id: deviceId, mode: mode))
        try await authorizedNoContent(method: "POST", path: "/v1/player/repeat", bodyData: body)
    }

    func playerQueue(deviceId: String?, uri: String) async throws {
        let body = try encode(QueueAddBody(device_id: deviceId, uri: uri))
        try await authorizedNoContent(method: "POST", path: "/v1/player/queue", bodyData: body)
    }

    // MARK: - Sync mode & chosen playback device

    func syncSetEnabled(_ enabled: Bool) async throws -> SyncSettingsResponse {
        let body = try encode(SyncModeBody(enabled: enabled))
        return try await authorizedRequest(SyncSettingsResponse.self, method: "PUT", path: "/v1/sync/mode", bodyData: body)
    }

    func syncSetDevice(_ deviceId: String) async throws -> SyncSettingsResponse {
        let body = try encode(SyncDeviceBody(device_id: deviceId))
        return try await authorizedRequest(SyncSettingsResponse.self, method: "PUT", path: "/v1/sync/device", bodyData: body)
    }

    // MARK: - Server music library

    func libraryTracks() async throws -> LibraryTracksResponse {
        try await authorizedRequest(LibraryTracksResponse.self, method: "GET", path: "/v1/library/tracks")
    }

    func libraryDelete(id: String) async throws {
        try await authorizedNoContent(method: "DELETE", path: "/v1/library/tracks/\(id)")
    }

    func libraryUpload(fileURL: URL, title: String, artist: String, album: String) async throws -> LibraryTrack {
        let base = store.baseURL
        let filename = fileURL.lastPathComponent
        let query = [
            URLQueryItem(name: "title", value: title),
            URLQueryItem(name: "artist", value: artist),
            URLQueryItem(name: "album", value: album),
            URLQueryItem(name: "filename", value: filename)
        ]
        let url = try makeURL(base: base, path: "/v1/library/tracks", query: query)
        var token = try await validAccessToken()
        for attempt in 0..<2 {
            var request = URLRequest(url: url)
            request.httpMethod = "POST"
            request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
            request.setValue("Harmonia-iOS/\(HarmoniaAppVersion.string)", forHTTPHeaderField: "User-Agent")
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
            request.timeoutInterval = 300
            let data: Data
            let response: URLResponse
            do {
                (data, response) = try await urlSession.upload(for: request, fromFile: fileURL)
            } catch {
                throw APIError.transport(error)
            }
            guard let http = response as? HTTPURLResponse else {
                throw APIError(code: "network_error", message: "The server sent an unexpected response.")
            }
            if http.statusCode == 401 && attempt == 0 {
                token = try await validAccessToken(forceRefresh: true)
                continue
            }
            guard (200..<300).contains(http.statusCode) else {
                throw Self.decodeError(data: data, status: http.statusCode)
            }
            do {
                return try JSONDecoder().decode(LibraryTrack.self, from: data)
            } catch {
                throw APIError(code: "decode_error", message: "The server sent an unexpected response.")
            }
        }
        throw APIError(code: "unauthorized", message: "Sign in again to continue.")
    }

    private static func serverLibraryDirectory() -> URL {
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true)
        let dir = caches.appendingPathComponent("ServerLibrary", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    /// Remove downloaded server songs (called on sign-out).
    static func clearServerLibraryCache() {
        try? FileManager.default.removeItem(at: serverLibraryDirectory())
    }

    /// Download a server song into the app cache (once) and return its file URL.
    func libraryAudioFile(for track: LibraryTrack) async throws -> URL {
        let dir = Self.serverLibraryDirectory()
        let ext = track.format.isEmpty ? "audio" : track.format
        let destination = dir.appendingPathComponent("\(track.id).\(ext)")
        if FileManager.default.fileExists(atPath: destination.path) {
            return destination
        }
        let base = store.baseURL
        let path = "/v1/library/tracks/\(track.id)/audio"
        var token = try await validAccessToken()
        for attempt in 0..<2 {
            let url = try makeURL(base: base, path: path, query: [])
            var request = URLRequest(url: url)
            request.httpMethod = "GET"
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
            request.setValue("Harmonia-iOS/\(HarmoniaAppVersion.string)", forHTTPHeaderField: "User-Agent")
            request.timeoutInterval = 180
            let tempURL: URL
            let response: URLResponse
            do {
                (tempURL, response) = try await urlSession.download(for: request)
            } catch {
                throw APIError.transport(error)
            }
            guard let http = response as? HTTPURLResponse else {
                throw APIError(code: "network_error", message: "The server sent an unexpected response.")
            }
            if http.statusCode == 401 && attempt == 0 {
                token = try await validAccessToken(forceRefresh: true)
                continue
            }
            guard (200..<300).contains(http.statusCode) else {
                let data = (try? Data(contentsOf: tempURL)) ?? Data()
                throw Self.decodeError(data: data, status: http.statusCode)
            }
            if FileManager.default.fileExists(atPath: destination.path) {
                try? FileManager.default.removeItem(at: destination)
            }
            do {
                try FileManager.default.moveItem(at: tempURL, to: destination)
                return destination
            } catch {
                throw APIError(code: "storage_error", message: "Could not save the song on this iPhone.")
            }
        }
        throw APIError(code: "unauthorized", message: "Sign in again to continue.")
    }

    func libraryVisualizer(trackId: String) async throws -> Data {
        let base = store.baseURL
        let path = "/v1/library/tracks/\(trackId)/visualizer"
        var token = try await validAccessToken()
        for attempt in 0..<2 {
            let (data, http) = try await rawRequest(method: "GET", base: base, path: path, query: [], bodyData: nil, token: token)
            if http.statusCode == 401 && attempt == 0 {
                token = try await validAccessToken(forceRefresh: true)
                continue
            }
            guard (200..<300).contains(http.statusCode) else {
                throw Self.decodeError(data: data, status: http.statusCode)
            }
            return data
        }
        throw APIError(code: "unauthorized", message: "Sign in again to continue.")
    }

    // MARK: - History

    func history(limit: Int = 50, offset: Int = 0) async throws -> HistoryPage {
        let query = [
            URLQueryItem(name: "limit", value: String(min(100, max(1, limit)))),
            URLQueryItem(name: "offset", value: String(max(0, offset)))
        ]
        return try await authorizedRequest(HistoryPage.self, method: "GET", path: "/v1/history", query: query)
    }
}
