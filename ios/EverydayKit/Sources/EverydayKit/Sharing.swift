import Foundation

/// An invite code as people read, type and link it: `ABCD-EFGH`. Accepts the bare code (any case,
/// with or without the dash) or a link to it, `https://<host>/join/ABCD-EFGH` or `everyday://join/ABCD-EFGH`.
public struct InviteCode: Equatable, Identifiable, Sendable, CustomStringConvertible {
    /// No 0/O, 1/I/L or U, matching the server.
    static let alphabet = Set("ABCDEFGHJKMNPQRSTVWXYZ23456789")

    /// The 8 code characters, no dash.
    public let raw: String
    public var id: String { raw }

    public init?(_ text: String) {
        let candidate: String
        if let url = URL(string: text.trimmingCharacters(in: .whitespacesAndNewlines)), let fromURL = Self.code(in: url) {
            candidate = fromURL
        } else {
            candidate = text
        }
        let raw = candidate.uppercased().filter { $0.isLetter || $0.isNumber }
        guard raw.count == 8, raw.allSatisfy(Self.alphabet.contains) else { return nil }
        self.raw = raw
    }

    public init?(url: URL) {
        guard let code = Self.code(in: url) else { return nil }
        self.init(code)
    }

    public var description: String { "\(raw.prefix(4))-\(raw.suffix(4))" }

    private static func code(in url: URL) -> String? {
        let parts = ([url.host ?? ""] + url.pathComponents).filter { !$0.isEmpty && $0 != "/" }
        guard let join = parts.firstIndex(of: "join"), parts.indices.contains(join + 1) else { return nil }
        return parts[join + 1]
    }
}

/// What a push from the server means for this phone.
public enum PushEvent: Equatable, Sendable {
    /// Someone else on the track added a photo for `day`: if that's today, today's reminder is moot.
    case photoAdded(track: UUID, day: Day)
    case memberJoined(track: UUID)
    /// An agent asks for photos only this phone can reach.
    case exportRequested(track: UUID)

    public init?(userInfo: [AnyHashable: Any]) {
        guard let type = userInfo["type"] as? String,
              let trackID = (userInfo["track_id"] as? String).flatMap(UUID.init(uuidString:))
        else { return nil }
        switch type {
        case "photo.added":
            guard let day = (userInfo["taken_on"] as? String).flatMap({ Day($0) }) else { return nil }
            self = .photoAdded(track: trackID, day: day)
        case "member.joined":
            self = .memberJoined(track: trackID)
        case "export.requested":
            self = .exportRequested(track: trackID)
        default:
            return nil
        }
    }
}
