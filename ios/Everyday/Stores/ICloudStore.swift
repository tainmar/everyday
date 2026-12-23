import CloudKit
import EverydayKit
import Foundation

/// The user's private CloudKit database: counts against their iCloud quota, never ours, and Apple
/// can't hand it to us either. References are CKRecord names.
struct ICloudStore: PhotoStore {
    private var database: CKDatabase { CKContainer.default().privateCloudDatabase }

    func save(_ jpeg: Data, photo: UUID, track: Track, day: Day, capturedAt: Date) async throws -> String {
        guard try await CKContainer.default().accountStatus() == .available else {
            throw PhotoStoreError.notAuthorized("iCloud (sign in under Settings)")
        }

        let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).jpg")
        try jpeg.write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }

        // Named after the photo ID, so a retried save overwrites itself instead of duplicating...
        let recordID = CKRecord.ID(recordName: photo.uuidString)
        let record = (try? await database.record(for: recordID)) ?? CKRecord(recordType: "DailyPhoto", recordID: recordID)
        record["trackID"] = track.id.uuidString as CKRecordValue
        record["day"] = day.description as CKRecordValue
        record["capturedAt"] = capturedAt as CKRecordValue
        record["image"] = CKAsset(fileURL: file)

        let saved = try await database.save(record)
        return saved.recordID.recordName
    }

    func load(_ reference: String) async throws -> Data {
        let record: CKRecord
        do {
            record = try await database.record(for: CKRecord.ID(recordName: reference))
        } catch let error as CKError where error.code == .unknownItem {
            throw PhotoStoreError.notFound
        }
        guard let asset = record["image"] as? CKAsset, let url = asset.fileURL else { throw PhotoStoreError.notFound }
        return try Data(contentsOf: url)
    }

    func delete(_ reference: String) async throws {
        do {
            _ = try await database.deleteRecord(withID: CKRecord.ID(recordName: reference))
        } catch let error as CKError where error.code == .unknownItem {}
    }
}
