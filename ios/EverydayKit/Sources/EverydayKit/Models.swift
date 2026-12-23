import Foundation

public enum Subject: String, Codable, CaseIterable, Sendable {
    case person, pet, other
}

/// Where a track's pixels live. Only `everydayCloud` keeps them on the Everyday server.
public enum StorageKind: String, Codable, CaseIterable, Sendable {
    case everydayCloud = "everyday_cloud"
    case photos
    case icloud
    case googleDrive = "google_drive"
}

/// Overlay guides as fractions of the frame (0 = top/left).
public struct Guides: Codable, Equatable, Sendable {
    public var centerX: Double
    public var eyesY: Double
    public var mouthY: Double
    public var visible: Bool

    public init(centerX: Double = 0.5, eyesY: Double = 0.42, mouthY: Double = 0.64, visible: Bool = true) {
        self.centerX = centerX
        self.eyesY = eyesY
        self.mouthY = mouthY
        self.visible = visible
    }

    public static let `default` = Guides()

    /// Pets have eyes higher in the frame relative to the muzzle; this keeps a nose in shot.
    public static let pet = Guides(centerX: 0.5, eyesY: 0.38, mouthY: 0.58, visible: true)
}

public enum ReminderMode: String, Codable, CaseIterable, Sendable {
    case off, fixed, random
}

/// Times are "HH:mm" in the track's time zone; weekdays are ISO (1 = Monday), empty = every day.
public struct Reminder: Codable, Equatable, Sendable {
    public var mode: ReminderMode
    public var at: String?
    public var from: String?
    public var until: String?
    public var weekdays: [Int]

    public init(mode: ReminderMode, at: String? = nil, from: String? = nil, until: String? = nil, weekdays: [Int] = []) {
        self.mode = mode
        self.at = at
        self.from = from
        self.until = until
        self.weekdays = weekdays
    }

    public static let `default` = Reminder(mode: .fixed, at: "09:00")
}

public enum Role: String, Codable, Sendable {
    case owner, contributor
}

/// Another person on a track. The server never shares other people's email addresses.
public struct Person: Codable, Identifiable, Equatable, Sendable {
    public var id: Int
    public var name: String

    public init(id: Int, name: String) {
        self.id = id
        self.name = name
    }

    public var displayName: String { name.isEmpty ? "Someone" : name }
}

/// A track as the signed-in person sees it. `name` through `timezone` are shared and only the owner
/// edits them; `reminder`, `position` and `notifyNewPhotos` are this person's own.
public struct Track: Codable, Identifiable, Equatable, Sendable {
    public var id: UUID
    public var name: String
    public var subject: Subject
    public var storage: StorageKind
    public var guides: Guides
    public var reminder: Reminder
    public var timezone: String
    public var position: Int
    public var notifyNewPhotos: Bool
    public private(set) var role: Role
    public private(set) var owner: Person?
    public private(set) var membersCount: Int

    public init(
        id: UUID = UUID(),
        name: String,
        subject: Subject = .person,
        // iCloud by default: it follows the person to a new phone. Photos-library references are
        // per-device local identifiers, so a new phone can't find those pictures by reference...
        storage: StorageKind = .icloud,
        guides: Guides = .default,
        reminder: Reminder = .default,
        timezone: String = TimeZone.current.identifier,
        position: Int = 0
    ) {
        self.id = id
        self.name = name
        self.subject = subject
        self.storage = storage
        self.guides = guides
        self.reminder = reminder
        self.timezone = timezone
        self.position = position
        self.notifyNewPhotos = true
        self.role = .owner
        self.owner = nil
        self.membersCount = 1
    }

    public var timeZone: TimeZone { TimeZone(identifier: timezone) ?? .current }
    public var isOwner: Bool { role == .owner }
    public var isShared: Bool { membersCount > 1 }

    enum CodingKeys: String, CodingKey {
        case id, name, subject, storage, guides, reminder, timezone, position, notifyNewPhotos, role, owner, membersCount
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        subject = try c.decodeIfPresent(Subject.self, forKey: .subject) ?? .person
        storage = try c.decodeIfPresent(StorageKind.self, forKey: .storage) ?? .photos
        guides = try c.decodeIfPresent(Guides.self, forKey: .guides) ?? .default
        reminder = try c.decodeIfPresent(Reminder.self, forKey: .reminder) ?? .default
        timezone = try c.decodeIfPresent(String.self, forKey: .timezone) ?? "UTC"
        position = try c.decodeIfPresent(Int.self, forKey: .position) ?? 0
        notifyNewPhotos = try c.decodeIfPresent(Bool.self, forKey: .notifyNewPhotos) ?? true
        role = try c.decodeIfPresent(Role.self, forKey: .role) ?? .owner
        owner = try c.decodeIfPresent(Person.self, forKey: .owner)
        membersCount = try c.decodeIfPresent(Int.self, forKey: .membersCount) ?? 1
    }

    /// Writes only what a client may send: role, owner and member count are the server's to say.
    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(id, forKey: .id)
        try c.encode(name, forKey: .name)
        try c.encode(subject, forKey: .subject)
        try c.encode(storage, forKey: .storage)
        try c.encode(guides, forKey: .guides)
        try c.encode(reminder, forKey: .reminder)
        try c.encode(timezone, forKey: .timezone)
        try c.encode(position, forKey: .position)
        try c.encode(notifyNewPhotos, forKey: .notifyNewPhotos)
    }

    /// What a contributor may change on a shared track.
    public var personalSettings: PersonalSettings {
        PersonalSettings(reminder: reminder, position: position, notifyNewPhotos: notifyNewPhotos)
    }
}

public struct PersonalSettings: Codable, Equatable, Sendable {
    public var reminder: Reminder
    public var position: Int
    public var notifyNewPhotos: Bool
}

public struct Member: Codable, Identifiable, Equatable, Sendable {
    /// The membership to delete to remove this person, or to leave. Nil only for a legacy owner row.
    public var id: Int?
    public var user: Person
    public var role: Role
    public var joinedAt: Date
}

public struct Invite: Codable, Identifiable, Equatable, Sendable {
    public var id: Int
    public var hint: String
    public var expiresAt: Date
    public var maxUses: Int?
    public var uses: Int
    /// Present only in the response that created the invite.
    public var code: String?
    public var url: URL?
}

public struct InvitePreview: Codable, Equatable, Sendable {
    public var trackName: String
    public var subject: Subject
    public var owner: Person
    public var membersCount: Int
    public var expiresAt: Date
}

public struct Point: Codable, Equatable, Sendable {
    public var x: Double
    public var y: Double

    public init(x: Double, y: Double) {
        self.x = x
        self.y = y
    }
}

/// Landmarks normalized to the original image, top-left origin. `leftEye` is the eye on the
/// image's left side (the subject's right eye in a non-mirrored photo).
public struct Alignment: Codable, Equatable, Sendable {
    public var leftEye: Point
    public var rightEye: Point
    public var mouth: Point?
    public var confidence: Double
    public var detector: String
    public var manual: Bool

    public init(leftEye: Point, rightEye: Point, mouth: Point? = nil, confidence: Double, detector: String, manual: Bool = false) {
        self.leftEye = leftEye
        self.rightEye = rightEye
        self.mouth = mouth
        self.confidence = confidence
        self.detector = detector
        self.manual = manual
    }
}

public enum PhotoSource: String, Codable, Sendable {
    case camera, library, api
}

public struct Photo: Codable, Identifiable, Equatable, Sendable {
    public var id: UUID
    public var trackId: UUID
    public var takenOn: Day
    public var capturedAt: Date
    public var source: PhotoSource
    /// Who added it; nil once that person deleted their account.
    public var uploadedBy: Int?
    public var contentType: String?
    public var deviceRef: String?
    public var alignment: Alignment?
    public var note: String?
    public var hasBlob: Bool
    public var downloadUrl: URL?
    public var updatedAt: Date?
    /// Set while the photo is in Recently Deleted.
    public var deletedAt: Date?
}

/// Recently Deleted: everything here is erased for good at `purgesAt`, 7 days after deletion.
public struct RecentlyDeleted: Decodable, Sendable {
    public var tracks: [DeletedTrack]
    public var photos: [DeletedPhoto]

    public init(tracks: [DeletedTrack] = [], photos: [DeletedPhoto] = []) {
        self.tracks = tracks
        self.photos = photos
    }
}

public struct DeletedTrack: Decodable, Identifiable, Equatable, Sendable {
    public var id: UUID
    public var name: String
    public var subject: Subject
    public var storage: StorageKind
    public var photosCount: Int
    public var deletedAt: Date
    public var purgesAt: Date
}

public struct DeletedPhoto: Decodable, Identifiable, Equatable, Sendable {
    public var photo: Photo
    public var purgesAt: Date
    public var id: UUID { photo.id }

    enum CodingKeys: String, CodingKey { case purgesAt }

    public init(from decoder: Decoder) throws {
        photo = try Photo(from: decoder)
        purgesAt = try decoder.container(keyedBy: CodingKeys.self).decode(Date.self, forKey: .purgesAt)
    }
}

public extension Date {
    /// "6 days left", "1 day left", "less than a day left" for Recently Deleted rows.
    func daysLeft(from now: Date = Date()) -> String {
        let days = Int(timeIntervalSince(now) / 86_400)
        switch days {
        case ..<1: return "less than a day left"
        case 1: return "1 day left"
        default: return "\(days) days left"
        }
    }
}

public struct User: Codable, Equatable, Sendable {
    public var id: Int
    public var name: String
    public var email: String?
}

public struct APIKey: Codable, Identifiable, Equatable, Sendable {
    public var id: Int
    public var name: String
    public var hint: String
    public var lastUsedAt: Date?
    public var createdAt: Date
    /// Present only in the response that created the key.
    public var token: String?
}
