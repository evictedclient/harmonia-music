import AuthenticationServices
import UIKit

/// Keeps the ASWebAuthenticationSession alive and supplies a presentation
/// anchor without relying on SwiftUI-only APIs.
final class WebAuthContext: NSObject, ASWebAuthenticationPresentationContextProviding {
    var session: ASWebAuthenticationSession?

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        if let window = scenes.flatMap({ $0.windows }).first(where: { $0.isKeyWindow }) {
            return window
        }
        if let window = scenes.first?.windows.first {
            return window
        }
        return UIWindow(frame: .zero)
    }
}
