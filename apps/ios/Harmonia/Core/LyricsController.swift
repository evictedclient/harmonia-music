import Combine
import Foundation

// MARK: - Models

struct LyricsLine: Equatable {
    let timeMs: Int
    let text: String
}

enum LyricsStatus: Equatable {
    case synced
    case plain
    case instrumental
    case notFound
}

struct LyricsResult: Equatable {
    let status: LyricsStatus
    let syncedLines: [LyricsLine]
    let plainLyrics: String?
}

struct LyricsError: LocalizedError {
    let message: String

    var errorDescription: String? { message }
}

/// Returns the index of the last lyric line at or before `positionMs`, or -1.
func activeLyricIndex(lines: [LyricsLine], positionMs: Double) -> Int {
    var low = 0
    var high = lines.count - 1
    var found = -1
    while low <= high {
        let mid = (low + high) / 2
        if Double(lines[mid].timeMs) <= positionMs {
            found = mid
            low = mid + 1
        } else {
            high = mid - 1
        }
    }
    return found
}

// MARK: - LRCLIB service

private struct LrcLibTrack: Decodable {
    let duration: Double?
    let instrumental: Bool?
    let plainLyrics: String?
    let syncedLyrics: String?
}

/// Direct LRCLIB lookup (HTTPS, no account or app data). Mirrors the desktop
/// host's `/api/get` then `/api/search` fallback, duration filter and parser.
struct LyricsService {
    private enum LookupOutcome {
        case success(Data)
        case notFound
    }

    private let base = "https://lrclib.net/api"

    func fetch(
        trackName: String,
        artistName: String,
        albumName: String,
        durationMs: Int
    ) async throws -> LyricsResult {
        let title = try Self.clean(trackName, label: "song title", max: 200)
        let artist = try Self.clean(artistName, label: "artist name", max: 200)
        let album = try Self.clean(albumName, label: "album name", max: 200)
        guard !title.isEmpty else {
            throw LyricsError(message: "This song has no title to look up.")
        }
        let durationSecs = durationMs > 0 ? Int((Double(durationMs) / 1000.0).rounded()) : 0

        var getItems = [
            URLQueryItem(name: "track_name", value: title),
            URLQueryItem(name: "artist_name", value: artist)
        ]
        if !album.isEmpty {
            getItems.append(URLQueryItem(name: "album_name", value: album))
        }
        if durationSecs > 0 {
            getItems.append(URLQueryItem(name: "duration", value: String(durationSecs)))
        }

        let getOutcome = try await request(path: "get", query: getItems)
        if case .success(let data) = getOutcome {
            let track: LrcLibTrack
            do {
                track = try JSONDecoder().decode(LrcLibTrack.self, from: data)
            } catch {
                throw LyricsError(message: "LRCLIB sent an unexpected answer. Try again.")
            }
            let result = Self.toResult(track)
            if result.status != .notFound {
                return result
            }
        }

        var searchItems = [
            URLQueryItem(name: "track_name", value: title),
            URLQueryItem(name: "artist_name", value: artist)
        ]
        if !album.isEmpty {
            searchItems.append(URLQueryItem(name: "album_name", value: album))
        }
        let searchOutcome = try await request(path: "search", query: searchItems)
        let searchData: Data
        switch searchOutcome {
        case .success(let data):
            searchData = data
        case .notFound:
            throw LyricsError(message: "LRCLIB could not answer that request. Try again.")
        }
        let candidates: [LrcLibTrack]
        do {
            candidates = try JSONDecoder().decode([LrcLibTrack].self, from: searchData)
        } catch {
            throw LyricsError(message: "LRCLIB sent an unexpected answer. Try again.")
        }
        guard let best = Self.pickBest(candidates, durationSecs: durationSecs) else {
            return Self.notFoundResult()
        }
        return Self.toResult(best)
    }

    private func request(path: String, query: [URLQueryItem]) async throws -> LookupOutcome {
        var components = URLComponents(string: "\(base)/\(path)")
        components?.queryItems = query
        guard let url = components?.url else {
            throw LyricsError(message: "Could not build the lyrics address.")
        }
        var request = URLRequest(url: url, timeoutInterval: 8)
        request.httpMethod = "GET"
        request.setValue(
            "Harmonia/\(HarmoniaAppVersion.string) (https://github.com/evictedclient/harmonia-music)",
            forHTTPHeaderField: "User-Agent"
        )
        request.setValue("application/json", forHTTPHeaderField: "Accept")

        let result: (Data, URLResponse)
        do {
            result = try await URLSession.shared.data(for: request)
        } catch {
            if error is CancellationError {
                throw error
            }
            if let urlError = error as? URLError {
                if urlError.code == .cancelled {
                    throw CancellationError()
                }
                if urlError.code == .timedOut {
                    throw LyricsError(message: "LRCLIB took too long to answer. Try again.")
                }
            }
            throw LyricsError(message: "Could not reach LRCLIB. Check your connection and try again.")
        }

        guard let http = result.1 as? HTTPURLResponse else {
            throw LyricsError(message: "LRCLIB could not answer that request. Try again.")
        }
        switch http.statusCode {
        case 200..<300:
            return .success(result.0)
        case 404:
            return .notFound
        case 429:
            let retry = (http.value(forHTTPHeaderField: "Retry-After") ?? "")
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if let seconds = Int(retry), seconds > 0 {
                throw LyricsError(message: "LRCLIB is busy right now. Try again in \(seconds) seconds.")
            }
            throw LyricsError(message: "LRCLIB is busy right now. Try again in a moment.")
        default:
            throw LyricsError(message: "LRCLIB could not answer that request. Try again.")
        }
    }

    // MARK: Validation & picking results

    private static func clean(_ value: String, label: String, max: Int) throws -> String {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.count > max {
            throw LyricsError(message: "That \(label) is too long to look up lyrics.")
        }
        if trimmed.unicodeScalars.contains(where: { $0.value == 0 || $0.value == 10 || $0.value == 13 }) {
            throw LyricsError(message: "That \(label) is not valid for a lyrics lookup.")
        }
        return trimmed
    }

    private static func notFoundResult() -> LyricsResult {
        LyricsResult(status: .notFound, syncedLines: [], plainLyrics: nil)
    }

    private static func toResult(_ track: LrcLibTrack) -> LyricsResult {
        let lines = parseLRC(track.syncedLyrics ?? "")
        let plain = (track.plainLyrics ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let plainValue = plain.isEmpty ? nil : plain
        let instrumental = track.instrumental ?? false
        if !lines.isEmpty {
            return LyricsResult(status: .synced, syncedLines: lines, plainLyrics: plainValue)
        }
        if plainValue != nil {
            return LyricsResult(status: .plain, syncedLines: [], plainLyrics: plainValue)
        }
        if instrumental {
            return LyricsResult(status: .instrumental, syncedLines: [], plainLyrics: nil)
        }
        return notFoundResult()
    }

    private static func hasLyrics(_ track: LrcLibTrack) -> Bool {
        let synced = (track.syncedLyrics ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let plain = (track.plainLyrics ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return !synced.isEmpty || !plain.isEmpty
    }

    private static func pickBest(_ candidates: [LrcLibTrack], durationSecs: Int) -> LrcLibTrack? {
        let target = Double(durationSecs)
        let pool = candidates.filter { candidate in
            guard let duration = candidate.duration else { return target <= 0 }
            return target <= 0 || abs(duration - target) <= 5.0
        }
        return pool.min { a, b in
            let rankA = hasLyrics(a) ? 0 : ((a.instrumental ?? false) ? 1 : 2)
            let rankB = hasLyrics(b) ? 0 : ((b.instrumental ?? false) ? 1 : 2)
            if rankA != rankB { return rankA < rankB }
            let diffA = target > 0 ? (abs((a.duration ?? target) - target) * 10.0).rounded() : 0
            let diffB = target > 0 ? (abs((b.duration ?? target) - target) * 10.0).rounded() : 0
            return diffA < diffB
        }
    }

    // MARK: LRC parser

    static func parseLRC(_ input: String) -> [LyricsLine] {
        var lines: [LyricsLine] = []
        for raw in input.components(separatedBy: .newlines) {
            var rest = raw.trimmingCharacters(in: .whitespaces)
            var times: [Int] = []
            while rest.hasPrefix("[") {
                guard let closeIndex = rest.firstIndex(of: "]") else { break }
                let tagStart = rest.index(after: rest.startIndex)
                let tag = String(rest[tagStart..<closeIndex])
                guard let timeMs = parseTimeTag(tag) else { break }
                times.append(timeMs)
                rest = String(rest[rest.index(after: closeIndex)...]).trimmingCharacters(in: .whitespaces)
            }
            if times.isEmpty { continue }
            let cleaned = stripWordTags(rest).trimmingCharacters(in: .whitespacesAndNewlines)
            if cleaned.isEmpty { continue }
            for timeMs in times {
                lines.append(LyricsLine(timeMs: timeMs, text: cleaned))
            }
        }
        return lines.sorted { $0.timeMs < $1.timeMs }
    }

    private static func parseTimeTag(_ tag: String) -> Int? {
        let parts = tag.split(separator: ":", omittingEmptySubsequences: false).map(String.init)
        guard parts.count == 2 || parts.count == 3 else { return nil }
        var totalSeconds = 0
        for part in parts.dropLast() {
            guard isDigits(part), let value = Int(part) else { return nil }
            let (sum, sumOverflow) = totalSeconds.addingReportingOverflow(value)
            if sumOverflow { return nil }
            let (next, mulOverflow) = sum.multipliedReportingOverflow(by: 60)
            if mulOverflow { return nil }
            totalSeconds = next
        }
        guard let last = parts.last else { return nil }
        let secParts = last.split(separator: ".", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
        guard let whole = secParts.first, isDigits(whole), let seconds = Int(whole) else { return nil }
        var millis = 0
        if secParts.count == 2 {
            let frac = secParts[1]
            if !frac.isEmpty {
                guard isDigits(frac) else { return nil }
                let padded = frac.count >= 3 ? String(frac.prefix(3)) : frac + String(repeating: "0", count: 3 - frac.count)
                guard let value = Int(padded) else { return nil }
                millis = value
            }
        }
        let (wholeMillis, secondsOverflow) = seconds.multipliedReportingOverflow(by: 1000)
        if secondsOverflow { return nil }
        let (secondMillis, millisOverflow) = wholeMillis.addingReportingOverflow(millis)
        if millisOverflow { return nil }
        let (baseMillis, baseOverflow) = totalSeconds.multipliedReportingOverflow(by: 1000)
        if baseOverflow { return nil }
        let (totalMillis, totalOverflow) = baseMillis.addingReportingOverflow(secondMillis)
        if totalOverflow { return nil }
        return totalMillis
    }

    private static func isDigits(_ text: String) -> Bool {
        !text.isEmpty && text.unicodeScalars.allSatisfy { $0.value >= 48 && $0.value <= 57 }
    }

    /// Drop enhanced LRC word tags such as `<00:12.34>` while keeping ordinary
    /// angle-bracketed text.
    private static func stripWordTags(_ input: String) -> String {
        var out = ""
        let chars = Array(input)
        var index = 0
        while index < chars.count {
            let c = chars[index]
            if c != "<" {
                out.append(c)
                index += 1
                continue
            }
            var probe = ""
            var closed = false
            var cursor = index + 1
            while cursor < chars.count {
                let next = chars[cursor]
                if next == ">" {
                    cursor += 1
                    closed = true
                    break
                }
                if probe.count > 16 {
                    break
                }
                probe.append(next)
                cursor += 1
            }
            let firstIsDigit = probe.unicodeScalars.first.map { $0.value >= 48 && $0.value <= 57 } ?? false
            let isWordTag = firstIsDigit && probe.contains(":")
            if closed && isWordTag {
                index = cursor
                continue
            }
            out.append("<")
            out.append(probe)
            if closed {
                out.append(">")
            }
            index = cursor
        }
        return out
    }
}

extension Track {
    var lyricsCacheKey: String { "\(uri)|\(duration_ms)" }
}

// MARK: - Controller

@MainActor
final class LyricsController: ObservableObject {
    @Published var isOpen = false
    @Published private(set) var isLoading = false
    @Published private(set) var result: LyricsResult?
    @Published private(set) var errorMessage: String?

    private var cache: [String: LyricsResult] = [:]
    private var key = ""
    private var requestId = 0
    private var task: Task<Void, Never>?

    func toggle(track: Track?) {
        if isOpen {
            close()
        } else {
            isOpen = true
            errorMessage = nil
            load(track: track)
        }
    }

    func close() {
        guard isOpen else { return }
        isOpen = false
        requestId += 1
        task?.cancel()
        task = nil
        isLoading = false
    }

    func trackChanged(_ track: Track?) {
        guard isOpen else { return }
        guard let track else {
            requestId += 1
            task?.cancel()
            task = nil
            isLoading = false
            result = nil
            errorMessage = nil
            key = ""
            return
        }
        load(track: track)
    }

    func retry(track: Track?) {
        guard let track else { return }
        let targetKey = track.lyricsCacheKey
        cache.removeValue(forKey: targetKey)
        key = ""
        requestId += 1
        task?.cancel()
        task = nil
        result = nil
        errorMessage = nil
        isLoading = false
        load(track: track)
    }

    func reset() {
        requestId += 1
        task?.cancel()
        task = nil
        isOpen = false
        isLoading = false
        result = nil
        errorMessage = nil
        cache.removeAll()
        key = ""
    }

    private func load(track: Track?) {
        guard let track else { return }
        let newKey = track.lyricsCacheKey
        if key == newKey && (isLoading || result != nil || errorMessage != nil) {
            return
        }
        key = newKey
        let id = requestId + 1
        requestId = id
        task?.cancel()
        task = nil
        if let cached = cache[newKey] {
            isLoading = false
            errorMessage = nil
            result = cached
            return
        }
        isLoading = true
        result = nil
        errorMessage = nil
        let title = track.title
        let artist = track.artistLine
        let album = track.album.name
        let durationMs = track.durationMsInt
        task = Task { @MainActor [weak self] in
            do {
                let fetched = try await LyricsService().fetch(
                    trackName: title,
                    artistName: artist,
                    albumName: album,
                    durationMs: durationMs
                )
                guard !Task.isCancelled, let self, self.requestId == id, self.isOpen else { return }
                self.isLoading = false
                self.result = fetched
                if fetched.status != .notFound {
                    self.cache[newKey] = fetched
                }
            } catch {
                if error is CancellationError { return }
                if let urlError = error as? URLError, urlError.code == .cancelled { return }
                guard !Task.isCancelled, let self, self.requestId == id, self.isOpen else { return }
                self.isLoading = false
                self.result = nil
                self.errorMessage = (error as? LyricsError)?.message ?? error.localizedDescription
            }
        }
    }
}
