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

public struct Track: Codable, Identifiable, Equatable, Sendable {
    public var id: UUID
    public var name: String
    public var subject: Subject
    public var storage: StorageKind
    public var guides: Guides
    public var reminder: Reminder
    public var timezone: String
    public var position: Int

    public init(
        id: UUID = UUID(),
        name: String,
        subject: Subject = .person,
        storage: StorageKind = .photos,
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
    }

    public var timeZone: TimeZone { TimeZone(identifier: timezone) ?? .current }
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
    public var contentType: String?
    public var deviceRef: String?
    public var alignment: Alignment?
    public var note: String?
    public var hasBlob: Bool
    public var downloadUrl: URL?
    public var updatedAt: Date?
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
