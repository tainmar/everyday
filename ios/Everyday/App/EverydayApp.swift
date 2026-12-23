import EverydayKit
import SwiftUI

@main
struct EverydayApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            Group {
                if model.isSignedIn {
                    TrackListView()
                } else {
                    SignInView()
                }
            }
            .environment(model)
            .onAppear { delegate.model = model }
            // Universal Links (https://everyday.procrastination.land/join/...) and everyday://join/...
            .onOpenURL { url in
                if let code = InviteCode(url: url) { model.pendingInvite = code }
            }
            .onChange(of: model.lastError) { _, message in
                guard let message else { return }
                model.lastError = nil
                Task { await ErrorAlert.show(message) }
            }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { Task { await model.sync() } }
        }
    }
}
