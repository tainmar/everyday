import UIKit

extension UIApplication {
    var activeWindow: UIWindow? {
        connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
    }
}

/// Keeps the screen on during long work, which iOS would otherwise suspend. Uses can overlap.
@MainActor
enum ScreenAwake {
    private static var uses = 0 {
        didSet { UIApplication.shared.isIdleTimerDisabled = uses > 0 }
    }

    static func during<T>(_ work: () async throws -> T) async rethrows -> T {
        uses += 1
        defer { uses -= 1 }
        return try await work()
    }
}

@MainActor
enum ErrorAlert {
    /// Shown above whatever is open: a SwiftUI alert on the root view stays hidden behind a sheet.
    static func show(_ message: String) async {
        guard var top = UIApplication.shared.activeWindow?.rootViewController else { return }
        while let next = top.presentedViewController {
            if next.isBeingPresented || next.isBeingDismissed {
                try? await Task.sleep(for: .milliseconds(100))
            } else {
                top = next
            }
        }
        if (top as? UIAlertController)?.message == message { return }
        let alert = UIAlertController(title: "Something went wrong", message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        top.present(alert, animated: true)
    }
}
