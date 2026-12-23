import EverydayKit
import Photos
import UIKit

/// One album per track in the user's Photos library ("Everyday · Rex"). References are PHAsset
/// local identifiers, which are per-device: a new phone can't find these photos again.
struct PhotosLibraryStore: PhotoStore {
    func save(_ jpeg: Data, photo: UUID, track: Track, day: Day, capturedAt: Date) async throws -> String {
        // With access to selected photos only, iOS lets the app add photos but not make albums...
        let access = try await authorize()
        let album = access == .limited ? nil : try await self.album(named: "Everyday · \(track.name)")
        let created = Identifier()

        try await PHPhotoLibrary.shared().performChanges {
            let request = PHAssetCreationRequest.forAsset()
            request.addResource(with: .photo, data: jpeg, options: nil)
            request.creationDate = capturedAt
            created.value = request.placeholderForCreatedAsset?.localIdentifier
            if let album, let placeholder = request.placeholderForCreatedAsset {
                PHAssetCollectionChangeRequest(for: album)?.addAssets([placeholder] as NSArray)
            }
        }

        guard let identifier = created.value else { throw PhotoStoreError.notFound }
        return identifier
    }

    func load(_ reference: String) async throws -> Data {
        _ = try await authorize()
        guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [reference], options: nil).firstObject else {
            throw PhotoStoreError.notFound
        }
        let options = PHImageRequestOptions()
        options.isNetworkAccessAllowed = true
        options.deliveryMode = .highQualityFormat
        options.version = .current

        return try await withCheckedThrowingContinuation { continuation in
            PHImageManager.default().requestImageDataAndOrientation(for: asset, options: options) { data, _, _, _ in
                if let data { continuation.resume(returning: data) } else { continuation.resume(throwing: PhotoStoreError.unreachable("Photos")) }
            }
        }
    }

    func delete(_ reference: String) async throws {
        _ = try await authorize()
        let assets = PHAsset.fetchAssets(withLocalIdentifiers: [reference], options: nil)
        guard assets.count > 0 else { return }
        do {
            try await PHPhotoLibrary.shared().performChanges { PHAssetChangeRequest.deleteAssets(assets) }
        } catch let error as PHPhotosError where error.code == .userCancelled {
            throw CancellationError()
        }
    }

    private func authorize() async throws -> PHAuthorizationStatus {
        let status = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        guard status == .authorized || status == .limited else {
            throw PhotoStoreError.notAuthorized("your photo library")
        }
        return status
    }

    private func album(named title: String) async throws -> PHAssetCollection {
        let options = PHFetchOptions()
        options.predicate = NSPredicate(format: "title = %@", title)
        if let existing = PHAssetCollection.fetchAssetCollections(with: .album, subtype: .any, options: options).firstObject {
            return existing
        }

        let created = Identifier()
        try await PHPhotoLibrary.shared().performChanges {
            created.value = PHAssetCollectionChangeRequest.creationRequestForAssetCollection(withTitle: title)
                .placeholderForCreatedAssetCollection.localIdentifier
        }
        guard let identifier = created.value,
              let album = PHAssetCollection.fetchAssetCollections(withLocalIdentifiers: [identifier], options: nil).firstObject
        else { throw PhotoStoreError.notFound }
        return album
    }
}

/// Carries the placeholder's identifier out of `performChanges`, whose block may run on another
/// thread: a captured `var` can't be mutated there. PhotoKit runs the block once, before returning.
private final class Identifier: @unchecked Sendable {
    var value: String?
}
