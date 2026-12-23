import AVFoundation
import UIKit

enum VideoExporter {
    enum ExportError: LocalizedError {
        case writerFailed
        var errorDescription: String? { "The video couldn't be made. Keep Everyday open and try again." }
    }

    /// Streams frames from `frame(index)` into an H.264 file, holding one frame in memory at a time.
    @MainActor
    static func export(count: Int, size: CGSize, fps: Int32, frame: (Int) async -> UIImage?) async throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("everyday-\(UUID().uuidString).mp4")
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: Int(size.width),
            AVVideoHeightKey: Int(size.height),
        ])
        input.expectsMediaDataInRealTime = false
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32ARGB,
            kCVPixelBufferWidthKey as String: Int(size.width),
            kCVPixelBufferHeightKey as String: Int(size.height),
        ])
        writer.add(input)
        guard writer.startWriting() else { throw ExportError.writerFailed }
        writer.startSession(atSourceTime: .zero)

        var written: Int64 = 0
        for index in 0..<count {
            guard let image = await frame(index) else { continue }
            // An encoder that failed (the app was suspended, the disk is full) never gets ready again...
            while !input.isReadyForMoreMediaData, writer.status == .writing { try await Task.sleep(for: .milliseconds(5)) }
            guard let pool = adaptor.pixelBufferPool, let buffer = pixelBuffer(from: image, size: size, pool: pool) else { continue }
            guard adaptor.append(buffer, withPresentationTime: CMTime(value: written, timescale: fps)) else { break }
            written += 1
        }

        guard writer.status == .writing, written > 0 else { throw writer.error ?? ExportError.writerFailed }
        input.markAsFinished()
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? ExportError.writerFailed }
        return url
    }

    private static func pixelBuffer(from image: UIImage, size: CGSize, pool: CVPixelBufferPool) -> CVPixelBuffer? {
        var buffer: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer)
        guard let buffer, let cgImage = image.cgImage else { return nil }

        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
        let context = CGContext(
            data: CVPixelBufferGetBaseAddress(buffer), width: Int(size.width), height: Int(size.height),
            bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(buffer),
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue
        )
        context?.draw(cgImage, in: CGRect(origin: .zero, size: size))
        return buffer
    }
}
