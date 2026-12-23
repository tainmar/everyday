import Foundation

/// An agent asked for photos that live in the user's own storage. Nothing leaves the phone until
/// they approve; then the phone sends playback-size copies, which the server erases after 24 hours.
public struct ExportRequest: Decodable, Identifiable, Equatable, Sendable {
    public enum Status: String, Decodable, Sendable {
        case waitingForApproval = "waiting_for_approval"
        case copying, ready, declined, expired
    }

    public var id: UUID
    public var trackId: UUID
    /// The name of the API key that asked, for example "Claude".
    public var requestedBy: String
    public var status: Status
    public var total: Int
    public var ready: Int
    public var missing: Int
    /// The photos this phone still has to send, in playback order.
    public var waitingPhotoIds: [UUID]
    public var expiresAt: Date
}

public extension APIClient {
    /// Requests for photos only a phone has: to approve, being sent, or sent and not yet erased.
    func exportRequests() async throws -> [ExportRequest] {
        try await send("GET", "exports")
    }

    func approveExport(_ id: UUID) async throws -> ExportRequest {
        try await send("POST", "exports/\(id.uuidString.lowercased())/approval", json: [:])
    }

    /// Declines a request, or stops an approved one: the server erases what was already sent.
    func declineExport(_ id: UUID) async throws {
        try await sendEmpty("DELETE", "exports/\(id.uuidString.lowercased())")
    }

    func sendCopy(_ jpeg: Data, of photo: UUID, to export: UUID) async throws {
        let _: Empty = try await sendMultipart(
            Self.copyPath(photo, export), method: "PUT", fields: [:],
            file: ("photo", "\(photo.uuidString).jpg", "image/jpeg", jpeg)
        )
    }

    /// Tells the server this photo's original is gone, so the agent doesn't wait for it.
    func reportMissing(_ photo: UUID, in export: UUID) async throws {
        let _: Empty = try await send("PUT", Self.copyPath(photo, export), json: [:])
    }

    private static func copyPath(_ photo: UUID, _ export: UUID) -> String {
        "exports/\(export.uuidString.lowercased())/photos/\(photo.uuidString.lowercased())"
    }
}
