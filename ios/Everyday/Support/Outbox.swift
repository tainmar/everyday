import EverydayKit
import Foundation

/// A photo taken on this phone that hasn't fully landed yet. Its full-resolution JPEG sits next to
/// the outbox index until the server has the record (and, for cloud tracks, the pixels).
struct PendingCapture: Codable, Identifiable {
    let id: UUID
    let track: UUID
    let day: Day
    let capturedAt: Date
    let source: PhotoSource
    var queuedAt = Date()
    /// Set once the pixels are in the track's own storage (Photos, iCloud, Drive).
    var deviceRef: String?

    /// The track is gone, this person left it, the ID belongs to another track, or the server says
    /// the request itself is invalid. Retrying can't change any of those answers.
    static func refusedForGood(_ status: Int) -> Bool {
        [403, 404, 409, 410, 422].contains(status)
    }
}

/// Durable queue of pending captures, in Application Support (never purged by the system).
actor Outbox {
    private let root = URL.applicationSupportDirectory.appending(path: "outbox")
    private var index: URL { root.appending(path: "index.json") }

    init() {
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    func add(_ capture: PendingCapture, jpeg: Data) throws {
        try jpeg.write(to: file(for: capture.id), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        try update(capture)
    }

    func update(_ capture: PendingCapture) throws {
        try save(all().filter { $0.id != capture.id } + [capture])
    }

    func remove(_ id: UUID) {
        try? save(all().filter { $0.id != id })
        try? FileManager.default.removeItem(at: file(for: id))
    }

    func removeAll() {
        try? FileManager.default.removeItem(at: root)
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    func jpeg(for id: UUID) throws -> Data {
        try Data(contentsOf: file(for: id))
    }

    func capture(_ id: UUID) -> PendingCapture? {
        all().first { $0.id == id }
    }

    func all() -> [PendingCapture] {
        (try? Data(contentsOf: index)).flatMap { try? JSONDecoder().decode([PendingCapture].self, from: $0) } ?? []
    }

    private func file(for id: UUID) -> URL {
        root.appending(path: "\(id.uuidString).jpg")
    }

    private func save(_ pending: [PendingCapture]) throws {
        try JSONEncoder().encode(pending).write(to: index, options: .atomic)
    }
}
