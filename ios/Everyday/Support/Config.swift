import Foundation

enum Config {
    static let productionAPIURL = URL(string: "https://everyday.procrastination.land")!

    /// Set per build configuration (Config/*.xcconfig). A release build never talks to anything but
    /// an https server, whatever ended up in the plist.
    static var apiURL: URL {
        let configured = string("EverydayAPIURL").flatMap(URL.init(string:))
        #if DEBUG
        return configured ?? URL(string: "http://localhost:8000")!
        #else
        guard let configured, configured.scheme == "https" else { return productionAPIURL }
        return configured
        #endif
    }

    static var cloudKitContainer: String {
        string("CloudKitContainer") ?? "iCloud.land.procrastination.everyday"
    }

    static var sentryDSN: String? {
        string("SentryDSN").flatMap { $0.isEmpty ? nil : $0 }
    }

    static var googleClientID: String? {
        string("GoogleClientID").flatMap { $0.isEmpty ? nil : $0 }
    }

    private static func string(_ key: String) -> String? {
        Bundle.main.object(forInfoDictionaryKey: key) as? String
    }
}
