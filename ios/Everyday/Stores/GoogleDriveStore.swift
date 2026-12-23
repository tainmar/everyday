import AuthenticationServices
import CryptoKit
import EverydayKit
import UIKit

/// Google Drive via the REST API and OAuth 2 (PKCE) — no Google SDK. Files live in a visible
/// "Everyday/<track>" folder the user owns. Uses the narrow `drive.file` scope: the app only ever
/// sees files it created.
struct GoogleDriveStore: PhotoStore {
    func save(_ jpeg: Data, photo: UUID, track: Track, day: Day, capturedAt: Date) async throws -> String {
        let token = try await GoogleAuth.shared.accessToken()
        let folder = try await folderID(path: ["Everyday", track.name], token: token)

        let boundary = "everyday-\(UUID().uuidString)"
        let metadata = try JSONSerialization.data(withJSONObject: ["name": "\(day)_\(photo.uuidString.prefix(8)).jpg", "parents": [folder]])
        var body = Data()
        body.append("--\(boundary)\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n")
        body.append(metadata)
        body.append("\r\n--\(boundary)\r\nContent-Type: image/jpeg\r\n\r\n")
        body.append(jpeg)
        body.append("\r\n--\(boundary)--\r\n")

        var request = URLRequest(url: URL(string: "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id")!)
        request.httpMethod = "POST"
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("multipart/related; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        request.httpBody = body

        let json = try await Self.json(for: request)
        guard let id = json["id"] as? String else { throw PhotoStoreError.notFound }
        return id
    }

    func load(_ reference: String) async throws -> Data {
        var request = URLRequest(url: URL(string: "https://www.googleapis.com/drive/v3/files/\(reference)?alt=media")!)
        request.setValue("Bearer \(try await GoogleAuth.shared.accessToken())", forHTTPHeaderField: "Authorization")
        let (data, response) = try await URLSession.shared.data(for: request)
        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: return data
        case 404: throw PhotoStoreError.notFound
        default: throw PhotoStoreError.unreachable("Google Drive")
        }
    }

    func delete(_ reference: String) async throws {
        var request = URLRequest(url: URL(string: "https://www.googleapis.com/drive/v3/files/\(reference)")!)
        request.httpMethod = "DELETE"
        request.setValue("Bearer \(try await GoogleAuth.shared.accessToken())", forHTTPHeaderField: "Authorization")
        let (_, response) = try await URLSession.shared.data(for: request)
        guard let status = (response as? HTTPURLResponse)?.statusCode, status == 404 || (200..<300).contains(status) else {
            throw PhotoStoreError.unreachable("Google Drive")
        }
    }

    private func folderID(path: [String], token: String) async throws -> String {
        var parent = "root"
        for name in path {
            let escaped = name.replacingOccurrences(of: "'", with: "\\'")
            let q = "name = '\(escaped)' and mimeType = 'application/vnd.google-apps.folder' and '\(parent)' in parents and trashed = false"
            var components = URLComponents(string: "https://www.googleapis.com/drive/v3/files")!
            components.queryItems = [URLQueryItem(name: "q", value: q), URLQueryItem(name: "fields", value: "files(id)")]
            var search = URLRequest(url: components.url!)
            search.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")

            if let files = try await Self.json(for: search)["files"] as? [[String: Any]], let id = files.first?["id"] as? String {
                parent = id
                continue
            }

            var create = URLRequest(url: URL(string: "https://www.googleapis.com/drive/v3/files?fields=id")!)
            create.httpMethod = "POST"
            create.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
            create.setValue("application/json", forHTTPHeaderField: "Content-Type")
            create.httpBody = try JSONSerialization.data(withJSONObject: [
                "name": name, "mimeType": "application/vnd.google-apps.folder", "parents": [parent],
            ])
            guard let id = try await Self.json(for: create)["id"] as? String else { throw PhotoStoreError.notFound }
            parent = id
        }
        return parent
    }

    private static func json(for request: URLRequest) async throws -> [String: Any] {
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let status = (response as? HTTPURLResponse)?.statusCode, (200..<300).contains(status) else {
            throw PhotoStoreError.notAuthorized("Google Drive")
        }
        return (try JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
    }
}

/// OAuth 2 for installed apps with PKCE, refresh token in the Keychain.
@MainActor
final class GoogleAuth: NSObject, ASWebAuthenticationPresentationContextProviding {
    static let shared = GoogleAuth()

    private var token: String?
    private var expiresAt = Date.distantPast
    private var session: ASWebAuthenticationSession?

    func disconnect() {
        Keychain.set(nil, for: "google.refresh")
        token = nil
    }

    func accessToken() async throws -> String {
        if let token, expiresAt > Date().addingTimeInterval(60) { return token }
        guard let clientID = Config.googleClientID else { throw PhotoStoreError.notConfigured("Google Drive") }
        if let refresh = Keychain.get("google.refresh") {
            do {
                return try await exchange(["client_id": clientID, "grant_type": "refresh_token", "refresh_token": refresh])
            } catch PhotoStoreError.notAuthorized {
                disconnect() // Access was withdrawn: ask again below.
            }
        }

        let verifier = Self.randomVerifier()
        let challenge = Data(SHA256.hash(data: Data(verifier.utf8))).base64URLEncoded
        let redirect = "\(Self.reversed(clientID)):/oauth2redirect"
        var components = URLComponents(string: "https://accounts.google.com/o/oauth2/v2/auth")!
        components.queryItems = [
            URLQueryItem(name: "client_id", value: clientID),
            URLQueryItem(name: "redirect_uri", value: redirect),
            URLQueryItem(name: "response_type", value: "code"),
            URLQueryItem(name: "scope", value: "https://www.googleapis.com/auth/drive.file"),
            URLQueryItem(name: "code_challenge", value: challenge),
            URLQueryItem(name: "code_challenge_method", value: "S256"),
            URLQueryItem(name: "access_type", value: "offline"),
            URLQueryItem(name: "prompt", value: "consent"),
        ]

        let callback = try await authenticate(url: components.url!, scheme: Self.reversed(clientID))
        guard let code = URLComponents(url: callback, resolvingAgainstBaseURL: false)?
            .queryItems?.first(where: { $0.name == "code" })?.value
        else { throw PhotoStoreError.notAuthorized("Google Drive") }

        return try await exchange([
            "client_id": clientID, "grant_type": "authorization_code", "code": code,
            "code_verifier": verifier, "redirect_uri": redirect,
        ])
    }

    private func authenticate(url: URL, scheme: String) async throws -> URL {
        defer { session = nil }
        return try await withCheckedThrowingContinuation { continuation in
            let session = ASWebAuthenticationSession(url: url, callbackURLScheme: scheme) { url, error in
                if let url { continuation.resume(returning: url) } else {
                    continuation.resume(throwing: error ?? PhotoStoreError.notAuthorized("Google Drive"))
                }
            }
            session.presentationContextProvider = self
            session.start()
            self.session = session
        }
    }

    private func exchange(_ form: [String: String]) async throws -> String {
        var request = URLRequest(url: URL(string: "https://oauth2.googleapis.com/token")!)
        request.httpMethod = "POST"
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.httpBody = form.map { "\($0.key)=\($0.value.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "")" }
            .joined(separator: "&").data(using: .utf8)

        let (data, response) = try await URLSession.shared.data(for: request)
        // Google answers 400 to a withdrawn or used code; anything else may pass...
        guard let status = (response as? HTTPURLResponse)?.statusCode, status < 500 else {
            throw PhotoStoreError.unreachable("Google Drive")
        }
        let json = (try JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
        guard let token = json["access_token"] as? String else { throw PhotoStoreError.notAuthorized("Google Drive") }
        if let refresh = json["refresh_token"] as? String { Keychain.set(refresh, for: "google.refresh") }
        self.token = token
        expiresAt = Date().addingTimeInterval(json["expires_in"] as? Double ?? 3600)
        return token
    }

    nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated {
            UIApplication.shared.activeWindow ?? ASPresentationAnchor()
        }
    }

    private static func reversed(_ clientID: String) -> String {
        clientID.split(separator: ".").reversed().joined(separator: ".")
    }

    private static func randomVerifier() -> String {
        var bytes = [UInt8](repeating: 0, count: 32)
        _ = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        return Data(bytes).base64URLEncoded
    }
}

private extension Data {
    var base64URLEncoded: String {
        base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    mutating func append(_ string: String) {
        append(Data(string.utf8))
    }
}
