import SwiftUI

@main
struct HarmoniaApp: App {
    @StateObject private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(model)
                .preferredColorScheme(.dark)
                .tint(.lantern)
                .onChange(of: scenePhase) { _, phase in
                    if phase == .active {
                        model.handleAppBecameActive()
                    }
                }
        }
    }
}
