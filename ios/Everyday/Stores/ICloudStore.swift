import CloudKit
import EverydayKit
import Foundation

/// The user's private CloudKit database: counts against their iCloud quota, never ours, and Apple
/// can't hand it to us either. References are CKRecord names.
struct ICloudStore: PhotoStore {
    let containerID: String

    private var database: CKDatabase { CKContainer(identifier: containerID).privateCloudDatabase }

    func save(_ jpeg: Data, track: Track, day: Day) async throws -> String {
        guard try await CKContainer(identifier: containerID).accountStatus() == .available else {
            throw PhotoStoreError.notAuthorized("iCloud (sign in under Settings)")
        }

        let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).jpg")
        try jpeg.write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }

        // Deterministic name: re-saving a day overwrites it instead of piling up duplicates...
        let recordID = CKRecord.ID(recordName: "\(track.id.uuidString)_\(day)")
        let record = (try? await database.record(for: recordID)) ?? CKRecord(recordType: "DailyPhoto", recordID: recordID)
        record["trackID"] = track.id.uuidString as CKRecordValue
        record["day"] = day.description as CKRecordValue
        record["image"] = CKAsset(fileURL: file)

        let saved = try await database.save(record)
        return saved.recordID.recordName
    }

    func load(_ reference: String) async throws -> Data {
        let record = try await database.record(for: CKRecord.ID(recordName: reference))
        guard let asset = record["image"] as? CKAsset, let url = asset.fileURL else { throw PhotoStoreError.notFound }
        return try Data(contentsOf: url)
    }

    func delete(_ reference: String) async throws {
        _ = try await database.deleteRecord(withID: CKRecord.ID(recordName: reference))
    }
}
