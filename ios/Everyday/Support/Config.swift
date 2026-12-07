import Foundation

enum Config {
    static var apiURL: URL {
        URL(string: string("EverydayAPIURL") ?? "http://localhost:8000")!
    }

    static var cloudKitContainer: String {
        string("CloudKitContainer") ?? "iCloud.io.everyday.app"
    }

    static var googleClientID: String? {
        string("GoogleClientID").flatMap { $0.isEmpty ? nil : $0 }
    }

    private static func string(_ key: String) -> String? {
        Bundle.main.object(forInfoDictionaryKey: key) as? String
    }
}
