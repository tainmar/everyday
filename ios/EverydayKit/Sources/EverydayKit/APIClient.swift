import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

public struct APIError: Error, LocalizedError, Sendable {
    public let status: Int
    public let message: String
    public var errorDescription: String? { message }

    public var isConflict: Bool { status == 409 }
    public var isUnauthorized: Bool { status == 401 }
}

public struct Session: Codable, Sendable {
    public let token: String
    public let user: User
}

public struct PhotoPage: Codable, Sendable {
    public let data: [Photo]
    /// Opaque cursor for the next page; nil on the last one.
    public let nextCursor: String?
}

public struct Inbox: Codable, Sendable {
    public let data: [Photo]
    public let remaining: Int
}

/// Thin async client for the Everyday API (`/api/v1`).
public final class APIClient: @unchecked Sendable {
    public let baseURL: URL
    public var token: String?
    private let session: URLSession

    public init(baseURL: URL, token: String? = nil, session: URLSession = .shared) {
        self.baseURL = baseURL
        self.token = token
        self.session = session
    }

    // MARK: Auth

    public func signInWithApple(identityToken: String, name: String?, deviceName: String) async throws -> Session {
        try await send("POST", "auth/apple", json: [
            "identity_token": identityToken,
            "name": name,
            "device_name": deviceName,
        ])
    }

    public func signOut() async throws {
        try await sendEmpty("DELETE", "auth/token")
    }

    public func me() async throws -> User {
        try await send("GET", "me")
    }

    public func deleteAccount() async throws {
        try await sendEmpty("DELETE", "me")
    }

    // MARK: Tracks

    public func tracks() async throws -> [Track] {
        try await send("GET", "tracks")
    }

    public func createTrack(_ track: Track) async throws -> Track {
        try await send("POST", "tracks", body: track)
    }

    /// Owners save everything; contributors may only save their own reminder, position and alerts.
    public func updateTrack(_ track: Track) async throws -> Track {
        let path = "tracks/\(track.id.uuidString.lowercased())"
        return track.isOwner
            ? try await send("PATCH", path, body: track)
            : try await send("PATCH", path, body: track.personalSettings)
    }

    /// Moves the track to Recently Deleted for 7 days, or erases it now with `permanently`.
    public func deleteTrack(_ id: UUID, permanently: Bool = false) async throws {
        try await sendEmpty("DELETE", "tracks/\(id.uuidString.lowercased())", query: Self.deletion(permanently))
    }

    public func restoreTrack(_ id: UUID) async throws -> Track {
        try await send("POST", "tracks/\(id.uuidString.lowercased())/restore", json: [:])
    }

    // MARK: Photos

    public func photos(in track: UUID, cursor: String? = nil, changedSince: Date? = nil, limit: Int = 500) async throws -> PhotoPage {
        var query = [URLQueryItem(name: "limit", value: String(limit))]
        if let cursor { query.append(URLQueryItem(name: "cursor", value: cursor)) }
        if let changedSince {
            query.append(URLQueryItem(name: "changed_since", value: Self.isoFormatter.string(from: changedSince)))
        }
        return try await send("GET", "tracks/\(track.uuidString.lowercased())/photos", query: query)
    }

    /// Every photo of a track, following pagination.
    public func allPhotos(in track: UUID, changedSince: Date? = nil) async throws -> [Photo] {
        var all: [Photo] = []
        var cursor: String?
        repeat {
            let page = try await photos(in: track, cursor: cursor, changedSince: changedSince)
            all += page.data
            cursor = page.nextCursor
        } while cursor != nil
        return all
    }

    /// Records a photo. A day can hold any number of them; resending the same `id` is a no-op, which
    /// makes retries safe. Pass `jpeg` for Everyday Cloud tracks; omit it when the pixels live in
    /// the user's own storage and only `deviceRef` points at them.
    public func createPhoto(
        id: UUID,
        track: UUID,
        takenOn: Day,
        capturedAt: Date,
        source: PhotoSource,
        jpeg: Data?,
        deviceRef: String?
    ) async throws -> Photo {
        let path = "tracks/\(track.uuidString.lowercased())/photos"
        var fields: [String: String] = [
            "id": id.uuidString.lowercased(),
            "taken_on": takenOn.description,
            "captured_at": Self.isoFormatter.string(from: capturedAt),
            "source": source.rawValue,
        ]
        if let deviceRef { fields["device_ref"] = deviceRef }

        guard let jpeg else {
            return try await send("POST", path, json: fields)
        }
        return try await sendMultipart(path, fields: fields, file: ("photo", "\(takenOn).jpg", "image/jpeg", jpeg))
    }

    public func updateAlignment(_ alignment: Alignment?, photo: UUID, track: UUID) async throws -> Photo {
        struct Body: Encodable { let alignment: Alignment? }
        return try await send("PATCH", "tracks/\(track.uuidString.lowercased())/photos/\(photo.uuidString.lowercased())", body: Body(alignment: alignment))
    }

    /// Everyday Cloud photos wait 7 days in Recently Deleted; others are erased at once.
    public func deletePhoto(_ photo: UUID, track: UUID, permanently: Bool = false) async throws {
        try await sendEmpty("DELETE", "tracks/\(track.uuidString.lowercased())/photos/\(photo.uuidString.lowercased())", query: Self.deletion(permanently))
    }

    public func restorePhoto(_ photo: UUID, track: UUID) async throws -> Photo {
        try await send("POST", "tracks/\(track.uuidString.lowercased())/photos/\(photo.uuidString.lowercased())/restore", json: [:])
    }

    public func recentlyDeleted() async throws -> RecentlyDeleted {
        try await send("GET", "recently-deleted")
    }

    /// Erases everything in Recently Deleted now, without waiting for the 7 days.
    public func emptyRecentlyDeleted() async throws {
        try await sendEmpty("DELETE", "recently-deleted")
    }

    private static func deletion(_ permanently: Bool) -> [URLQueryItem] {
        permanently ? [URLQueryItem(name: "permanently", value: "true")] : []
    }

    /// Confirms the device copied an inbox photo into the track's own storage.
    public func releaseServerCopy(photo: UUID, track: UUID, deviceRef: String?) async throws -> Photo {
        try await send("DELETE", "tracks/\(track.uuidString.lowercased())/photos/\(photo.uuidString.lowercased())/blob", json: ["device_ref": deviceRef])
    }

    public func inbox() async throws -> Inbox {
        try await send("GET", "inbox")
    }

    /// Uploads the pixels of a photo recorded without them: how a Photos/iCloud/Drive track moves
    /// to Everyday Cloud before it can be shared. Safe to repeat.
    public func uploadBlob(_ jpeg: Data, photo: UUID, track: UUID) async throws -> Photo {
        let path = "tracks/\(track.uuidString.lowercased())/photos/\(photo.uuidString.lowercased())/blob"
        return try await sendMultipart(path, method: "PUT", fields: [:], file: ("photo", "\(photo.uuidString).jpg", "image/jpeg", jpeg))
    }

    // MARK: Sharing

    public func members(of track: UUID) async throws -> [Member] {
        try await send("GET", "tracks/\(track.uuidString.lowercased())/members")
    }

    /// Removes someone (owner), or leaves the track (your own membership).
    public func removeMember(_ membership: Int, from track: UUID) async throws {
        try await sendEmpty("DELETE", "tracks/\(track.uuidString.lowercased())/members/\(membership)")
    }

    public func invites(for track: UUID) async throws -> [Invite] {
        try await send("GET", "tracks/\(track.uuidString.lowercased())/invites")
    }

    public func createInvite(for track: UUID, expiresInDays: Int = 7, maxUses: Int? = nil) async throws -> Invite {
        struct Body: Encodable { let expiresInDays: Int; let maxUses: Int? }
        return try await send("POST", "tracks/\(track.uuidString.lowercased())/invites", body: Body(expiresInDays: expiresInDays, maxUses: maxUses))
    }

    public func revokeInvite(_ invite: Int, for track: UUID) async throws {
        try await sendEmpty("DELETE", "tracks/\(track.uuidString.lowercased())/invites/\(invite)")
    }

    public func invitePreview(_ code: InviteCode) async throws -> InvitePreview {
        try await send("GET", "invites/\(code.raw)")
    }

    public func acceptInvite(_ code: InviteCode) async throws -> Track {
        try await send("POST", "invites/\(code.raw)/accept", json: [:])
    }

    // MARK: Push

    public func registerPush(deviceToken: Data, sandbox: Bool) async throws {
        struct Body: Encodable { let token: String; let sandbox: Bool }
        let hex = deviceToken.map { String(format: "%02x", $0) }.joined()
        let _: Empty = try await send("PUT", "auth/token/push", body: Body(token: hex, sandbox: sandbox))
    }

    // MARK: API keys

    public func apiKeys() async throws -> [APIKey] {
        try await send("GET", "api-keys")
    }

    public func createAPIKey(name: String) async throws -> APIKey {
        try await send("POST", "api-keys", json: ["name": name])
    }

    public func revokeAPIKey(_ id: Int) async throws {
        try await sendEmpty("DELETE", "api-keys/\(id)")
    }

    // MARK: Transport

    nonisolated(unsafe) public static let isoFormatter: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter
    }()

    nonisolated(unsafe) public static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        decoder.dateDecodingStrategy = .custom { decoder in
            let raw = try decoder.singleValueContainer().decode(String.self)
            let plain = ISO8601DateFormatter()
            if let date = isoFormatter.date(from: raw) ?? plain.date(from: raw) { return date }
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "Bad date \(raw)"))
        }
        return decoder
    }()

    nonisolated(unsafe) public static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        encoder.dateEncodingStrategy = .custom { date, encoder in
            var container = encoder.singleValueContainer()
            try container.encode(isoFormatter.string(from: date))
        }
        return encoder
    }()

    private func send<T: Decodable>(_ method: String, _ path: String, query: [URLQueryItem] = [], json: [String: String?]) async throws -> T {
        let body = try JSONSerialization.data(withJSONObject: json.mapValues { $0 ?? NSNull() as Any })
        return try await perform(request(method, path, query: query, body: body, contentType: "application/json"))
    }

    private func send<T: Decodable>(_ method: String, _ path: String, query: [URLQueryItem] = []) async throws -> T {
        try await perform(request(method, path, query: query, body: nil, contentType: nil))
    }

    private func send<T: Decodable, B: Encodable>(_ method: String, _ path: String, body: B) async throws -> T {
        try await perform(request(method, path, query: [], body: Self.encoder.encode(body), contentType: "application/json"))
    }

    private func sendEmpty(_ method: String, _ path: String, query: [URLQueryItem] = []) async throws {
        let (data, response) = try await session.data(for: request(method, path, query: query, body: nil, contentType: nil))
        try Self.check(data: data, response: response)
    }

    private func sendMultipart<T: Decodable>(_ path: String, method: String = "POST", fields: [String: String], file: (field: String, name: String, type: String, data: Data)) async throws -> T {
        let boundary = "everyday-\(UUID().uuidString)"
        var body = Data()
        for (key, value) in fields.sorted(by: { $0.key < $1.key }) {
            body.append("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(key)\"\r\n\r\n\(value)\r\n")
        }
        body.append("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(file.field)\"; filename=\"\(file.name)\"\r\nContent-Type: \(file.type)\r\n\r\n")
        body.append(file.data)
        body.append("\r\n--\(boundary)--\r\n")
        return try await perform(request(method, path, query: [], body: body, contentType: "multipart/form-data; boundary=\(boundary)"))
    }

    private func request(_ method: String, _ path: String, query: [URLQueryItem], body: Data?, contentType: String?) -> URLRequest {
        var components = URLComponents(url: baseURL.appendingPathComponent("api/v1/\(path)"), resolvingAgainstBaseURL: false)!
        if !query.isEmpty { components.queryItems = query }
        var request = URLRequest(url: components.url!)
        request.httpMethod = method
        request.httpBody = body
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if let contentType { request.setValue(contentType, forHTTPHeaderField: "Content-Type") }
        if let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        return request
    }

    private func perform<T: Decodable>(_ request: URLRequest) async throws -> T {
        let (data, response) = try await session.data(for: request)
        try Self.check(data: data, response: response)
        if T.self == Empty.self, let empty = Empty() as? T { return empty }
        return try Self.decoder.decode(T.self, from: data)
    }

    private static func check(data: Data, response: URLResponse) throws {
        guard let http = response as? HTTPURLResponse else { return }
        guard !(200..<300).contains(http.statusCode) else { return }
        let message = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["message"] as? String
        throw APIError(status: http.statusCode, message: message ?? HTTPURLResponse.localizedString(forStatusCode: http.statusCode))
    }
}

/// For 204 responses.
struct Empty: Decodable {}

private extension Data {
    mutating func append(_ string: String) {
        append(Data(string.utf8))
    }
}
