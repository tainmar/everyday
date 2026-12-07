import EverydayKit
import Photos
import UIKit

/// One album per track in the user's Photos library ("Everyday · Rex"). References are PHAsset
/// local identifiers, which are per-device: on a new phone the app re-matches by album + date.
struct PhotosLibraryStore: PhotoStore {
    func save(_ jpeg: Data, track: Track, day: Day) async throws -> String {
        try await authorize()
        let album = try await album(named: "Everyday · \(track.name)")
        var identifier: String?

        try await PHPhotoLibrary.shared().performChanges {
            let request = PHAssetCreationRequest.forAsset()
            request.addResource(with: .photo, data: jpeg, options: nil)
            request.creationDate = day.date(atMinute: 12 * 60, in: track.timeZone)
            identifier = request.placeholderForCreatedAsset?.localIdentifier
            if let placeholder = request.placeholderForCreatedAsset {
                PHAssetCollectionChangeRequest(for: album)?.addAssets([placeholder] as NSArray)
            }
        }

        guard let identifier else { throw PhotoStoreError.notFound }
        return identifier
    }

    func load(_ reference: String) async throws -> Data {
        try await authorize()
        guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [reference], options: nil).firstObject else {
            throw PhotoStoreError.notFound
        }
        let options = PHImageRequestOptions()
        options.isNetworkAccessAllowed = true
        options.deliveryMode = .highQualityFormat
        options.version = .current

        return try await withCheckedThrowingContinuation { continuation in
            PHImageManager.default().requestImageDataAndOrientation(for: asset, options: options) { data, _, _, _ in
                if let data { continuation.resume(returning: data) } else { continuation.resume(throwing: PhotoStoreError.notFound) }
            }
        }
    }

    func delete(_ reference: String) async throws {
        let assets = PHAsset.fetchAssets(withLocalIdentifiers: [reference], options: nil)
        guard assets.count > 0 else { return }
        try await PHPhotoLibrary.shared().performChanges {
            PHAssetChangeRequest.deleteAssets(assets)
        }
    }

    private func authorize() async throws {
        let status = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        guard status == .authorized || status == .limited else {
            throw PhotoStoreError.notAuthorized("your photo library")
        }
    }

    private func album(named title: String) async throws -> PHAssetCollection {
        let options = PHFetchOptions()
        options.predicate = NSPredicate(format: "title = %@", title)
        if let existing = PHAssetCollection.fetchAssetCollections(with: .album, subtype: .any, options: options).firstObject {
            return existing
        }

        var identifier: String?
        try await PHPhotoLibrary.shared().performChanges {
            identifier = PHAssetCollectionChangeRequest.creationRequestForAssetCollection(withTitle: title)
                .placeholderForCreatedAssetCollection.localIdentifier
        }
        guard let identifier,
              let album = PHAssetCollection.fetchAssetCollections(withLocalIdentifiers: [identifier], options: nil).firstObject
        else { throw PhotoStoreError.notFound }
        return album
    }
}
