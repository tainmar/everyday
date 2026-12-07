import EverydayKit
import UIKit

/// Playback-resolution copies of every frame, kept on device whatever the track's durable storage.
/// Playing 3,000 frames straight from PhotoKit, CloudKit or Drive would be unwatchable.
actor LocalCache {
    static let shared = LocalCache()
    static let maxDimension: CGFloat = 1440

    private let root: URL

    init() {
        root = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("frames", isDirectory: true)
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    func url(track: UUID, day: Day) -> URL {
        root.appendingPathComponent(track.uuidString, isDirectory: true).appendingPathComponent("\(day).jpg")
    }

    func contains(track: UUID, day: Day) -> Bool {
        FileManager.default.fileExists(atPath: url(track: track, day: day).path)
    }

    func store(_ data: Data, track: UUID, day: Day) throws {
        let target = url(track: track, day: day)
        try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
        let downsized = UIImage(data: data).flatMap { Self.downsize($0).jpegData(compressionQuality: 0.85) } ?? data
        try downsized.write(to: target, options: .atomic)
    }

    func image(track: UUID, day: Day) -> UIImage? {
        UIImage(contentsOfFile: url(track: track, day: day).path)
    }

    func remove(track: UUID, day: Day) {
        try? FileManager.default.removeItem(at: url(track: track, day: day))
    }

    func removeAll(track: UUID) {
        try? FileManager.default.removeItem(at: root.appendingPathComponent(track.uuidString, isDirectory: true))
    }

    static func downsize(_ image: UIImage) -> UIImage {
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
