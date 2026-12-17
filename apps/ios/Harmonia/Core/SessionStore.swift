import Foundation

/// Persists the backend URL and cached settings in UserDefaults and tokens in
/// the Keychain. No secrets are written to UserDefaults.
final class SessionStore {
    static let shared = SessionStore()

    private let baseURLKey = "harmonia.baseURL"
    private let settingsKey = "harmonia.settings"
    private let tokenAccount = "session.tokens"

    private init() {}

    var baseURL: String {
        get { UserDefaults.standard.string(forKey: baseURLKey) ?? "" }
        set { UserDefaults.standard.set(newValue, forKey: baseURLKey) }
    }

    func saveBaseURL(_ value: String) {
        UserDefaults.standard.set(value, forKey: baseURLKey)
    }

    func loadTokens() -> TokenPair? {
        guard let data = KeychainStore.shared.getData(account: tokenAccount) else { return nil }
        return try? JSONDecoder().decode(TokenPair.self, from: data)
    }

    @discardableResult
    func saveTokens(_ tokens: TokenPair) -> Bool {
        guard let data = try? JSONEncoder().encode(tokens) else { return false }
        return KeychainStore.shared.setData(data, account: tokenAccount)
    }

    func clearTokens() {
        KeychainStore.shared.delete(account: tokenAccount)
    }

    func loadSettings() -> HarmoniaSettings? {
        guard let data = UserDefaults.standard.data(forKey: settingsKey) else { return nil }
        return try? JSONDecoder().decode(HarmoniaSettings.self, from: data)
    }

    func saveSettings(_ settings: HarmoniaSettings) {
        if let data = try? JSONEncoder().encode(settings) {
            UserDefaults.standard.set(data, forKey: settingsKey)
        }
    }
}
