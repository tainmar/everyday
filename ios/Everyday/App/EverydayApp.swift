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
            .sheet(item: Binding(
                get: { model.isSignedIn ? model.pendingInvite.map(IdentifiedCode.init) : nil },
                set: { model.pendingInvite = $0?.code }
            )) { item in
                JoinView(code: item.code).environment(model)
            }
            .alert("Something went wrong", isPresented: Binding(
                get: { model.lastError != nil },
                set: { if !$0 { model.lastError = nil } }
            )) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(model.lastError ?? "")
            }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { Task { await model.sync() } }
        }
    }
}

/// `sheet(item:)` needs Identifiable; an invite opened before sign-in waits until after it.
struct IdentifiedCode: Identifiable {
    let code: InviteCode
    var id: String { code.raw }
}
