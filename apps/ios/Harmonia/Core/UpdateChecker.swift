import Foundation

/// A newer Harmonia release found on GitHub. Sideloaded iOS apps cannot
/// replace themselves, so the app links the owner to the release and IPA.
struct AppUpdateInfo: Equatable {
    let version: String
    let tag: String
    let notes: String
    let releasePageURL: URL
    let ipaURL: URL?
}

enum UpdateCheckError: LocalizedError, Equatable {
    case badURL
    case network
    case server(Int)
    case malformed

    var errorDescription: String? {
        switch self {
        case .badURL:
            return "The update address is not valid."
        case .network:
            return "Could not reach GitHub to check for updates. Check your connection and try again."
        case .server(let status):
            return "GitHub returned an error while checking for updates (\(status))."
        case .malformed:
            return "GitHub sent an update list that Harmonia could not read."
        }
    }
}

private struct GitHubRelease: Decodable {
    let tag_name: String
    let html_url: String
    let body: String?
    let draft: Bool
    let prerelease: Bool
    let assets: [GitHubAsset]
}

private struct GitHubAsset: Decodable {
    let name: String
    let browser_download_url: String
}

enum UpdateChecker {
    static let releasesURL = "https://api.github.com/repos/evictedclient/harmonia-music/releases?per_page=20"

    /// Return the newest published release with a version greater than
    /// `currentVersion`, including prereleases. Returns nil when up to date.
    static func fetchLatest(currentVersion: String) async throws -> AppUpdateInfo? {
        guard let url = URL(string: releasesURL) else { throw UpdateCheckError.badURL }
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 15
        configuration.timeoutIntervalForResource = 25
        configuration.waitsForConnectivity = false
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        let session = URLSession(configuration: configuration)
        defer { session.invalidateAndCancel() }

        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue("2022-11-28", forHTTPHeaderField: "X-GitHub-Api-Version")
        request.setValue("Harmonia-iOS/\(currentVersion)", forHTTPHeaderField: "User-Agent")

        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: request)
        } catch {
            throw UpdateCheckError.network
        }
        guard let http = response as? HTTPURLResponse else {
            throw UpdateCheckError.malformed
        }
        guard (200..<300).contains(http.statusCode) else {
            throw UpdateCheckError.server(http.statusCode)
        }

        guard let releases = try? JSONDecoder().decode([GitHubRelease].self, from: data) else {
            throw UpdateCheckError.malformed
        }

        guard let current = parseVersion(currentVersion) else {
            throw UpdateCheckError.malformed
        }

        var best: (release: GitHubRelease, version: String, parts: [Int])?
        for release in releases where !release.draft {
            let tag = release.tag_name.trimmingCharacters(in: .whitespacesAndNewlines)
            guard let parts = parseVersion(tag), isNewer(parts, than: current) else { continue }
            let version = (tag.hasPrefix("v") || tag.hasPrefix("V")) ? String(tag.dropFirst()) : tag
            if let currentBest = best {
                if isNewer(parts, than: currentBest.parts) {
                    best = (release, version, parts)
                }
            } else {
                best = (release, version, parts)
            }
        }
        guard let found = best else { return nil }
        guard let releaseURL = URL(string: found.release.html_url) else {
            throw UpdateCheckError.malformed
        }
        let ipaAsset = found.release.assets.first { asset in
            asset.name.lowercased().hasSuffix(".ipa") && asset.name.lowercased().contains("unsigned")
        } ?? found.release.assets.first { $0.name.lowercased().hasSuffix(".ipa") }
        let ipaURL = ipaAsset.flatMap { URL(string: $0.browser_download_url) }
        return AppUpdateInfo(
            version: found.version,
            tag: found.release.tag_name,
            notes: (found.release.body ?? "").trimmingCharacters(in: .whitespacesAndNewlines),
            releasePageURL: releaseURL,
            ipaURL: ipaURL
        )
    }

    /// Compare numeric major.minor.patch parts. A prerelease suffix after `-`
    /// is ignored for ordering, so `v0.2.0-beta.1` compares as `0.2.0`.
    static func parseVersion(_ raw: String) -> [Int]? {
        var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.hasPrefix("v") || text.hasPrefix("V") {
            text.removeFirst()
        }
        if let dash = text.firstIndex(of: "-") {
            text = String(text[..<dash])
        }
        if let plus = text.firstIndex(of: "+") {
            text = String(text[..<plus])
        }
        let pieces = text.split(separator: ".", omittingEmptySubsequences: false)
        guard !pieces.isEmpty, pieces.count <= 4 else { return nil }
        var parts: [Int] = []
        for piece in pieces {
            guard !piece.isEmpty, let value = Int(piece), value >= 0 else { return nil }
            parts.append(value)
        }
        return parts
    }

    static func isNewer(_ lhs: [Int], than rhs: [Int]) -> Bool {
        let count = max(lhs.count, rhs.count)
        for index in 0..<count {
            let left = index < lhs.count ? lhs[index] : 0
            let right = index < rhs.count ? rhs[index] : 0
            if left != right { return left > right }
        }
        return false
    }
}
