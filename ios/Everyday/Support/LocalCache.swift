import ImageIO
import UIKit

/// Playback-resolution copies of every frame, kept on device whatever the track's durable storage.
/// Playing 3,000 frames straight from PhotoKit, CloudKit or Drive would be unwatchable.
actor LocalCache {
    static let shared = LocalCache()
    private static let maxDimension: CGFloat = 1440

    private let root = URL.applicationSupportDirectory.appending(path: "frames")

    /// Keyed by photo ID: a day can hold any number of photos.
    private func url(photo: UUID, track: UUID) -> URL {
        root.appending(path: track.uuidString).appending(path: "\(photo.uuidString).jpg")
    }

    /// Fails on anything that isn't a picture.
    func store(_ data: Data, photo: UUID, track: UUID) throws {
        guard let jpeg = UIImage(data: data).flatMap({ Self.downsize($0).jpegData(compressionQuality: 0.85) }) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let target = url(photo: photo, track: track)
        try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
        try jpeg.write(to: target, options: .atomic)
    }

    func image(photo: UUID, track: UUID) -> UIImage? {
        UIImage(contentsOfFile: url(photo: photo, track: track).path)
    }

    /// A grid shows hundreds at once: decoded at playback size, they would exhaust the memory.
    func thumbnail(photo: UUID, track: UUID) -> UIImage? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 400,
        ]
        guard let source = CGImageSourceCreateWithURL(url(photo: photo, track: track) as CFURL, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else { return nil }
        return UIImage(cgImage: image)
    }

    func remove(photo: UUID, track: UUID) {
        try? FileManager.default.removeItem(at: url(photo: photo, track: track))
    }

    func removeAll(track: UUID) {
        try? FileManager.default.removeItem(at: root.appending(path: track.uuidString))
    }

    private static func downsize(_ image: UIImage) -> UIImage {
        let longest = max(image.size.width, image.size.height)
        guard longest > maxDimension else { return image }
        let scale = maxDimension / longest
        let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
        let format = UIGraphicsImageRendererFormat.default()
        format.scale = 1
        return UIGraphicsImageRenderer(size: size, format: format).image { _ in
            image.draw(in: CGRect(origin: .zero, size: size))
        }
    }
}
