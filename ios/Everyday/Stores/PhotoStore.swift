import EverydayKit
import Foundation

/// Durable home for a track's pixels. The server only ever sees images for `everydayCloud`
/// tracks (and, transiently, agent imports waiting in the inbox).
protocol PhotoStore: Sendable {
    /// Saves the image and returns an opaque reference to find it again. Named after the photo ID,
    /// never the day: several photos can share a day.
    func save(_ jpeg: Data, photo: UUID, track: Track, day: Day, capturedAt: Date) async throws -> String
    func load(_ reference: String) async throws -> Data
    /// Succeeds if the image is already gone. Throws `CancellationError` if the person says no.
    func delete(_ reference: String) async throws
}

enum PhotoStoreError: LocalizedError {
    case notAuthorized(String)
    case notFound
    case notConfigured(String)
    /// Offline, or the service refused for now. Unlike `notFound`, trying again can work.
    case unreachable(String)

    var errorDescription: String? {
        switch self {
        case .notAuthorized(let what): "Everyday needs access to \(what)."
        case .notFound: "That photo is no longer in its storage."
        case .notConfigured(let what): "\(what) isn't configured in this build."
        case .unreachable(let what): "\(what) can't be reached right now."
        }
    }
}

extension StorageKind {
    var store: PhotoStore {
        switch self {
        case .photos: PhotosLibraryStore()
        case .icloud: ICloudStore()
        case .googleDrive: GoogleDriveStore()
        case .everydayCloud: EverydayCloudStore()
        }
    }
}

/// Pixels go up with the photo record itself (see `AppModel.capture`), so there is nothing to save
/// separately; loading follows the short-lived signed URL the API returns.
struct EverydayCloudStore: PhotoStore {
    func save(_ jpeg: Data, photo: UUID, track: Track, day: Day, capturedAt: Date) async throws -> String { "server" }

    func load(_ reference: String) async throws -> Data {
        guard let url = URL(string: reference) else { throw PhotoStoreError.notFound }
        let (data, response) = try await URLSession.shared.data(from: url)
        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: return data
        case 404: throw PhotoStoreError.notFound
        default: throw PhotoStoreError.unreachable("Everyday Cloud") // Most often an expired link.
        }
    }

    func delete(_ reference: String) async throws {}
}
