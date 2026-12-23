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

    static var sentryDSN: String? { string("SentryDSN") }
    static var googleClientID: String? { string("GoogleClientID") }

    private static func string(_ key: String) -> String? {
        let value = Bundle.main.object(forInfoDictionaryKey: key) as? String
        return value?.isEmpty == false ? value : nil
    }
}
