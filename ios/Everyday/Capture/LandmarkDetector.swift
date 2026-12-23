import EverydayKit
import ImageIO
import UIKit
import Vision

/// Finds eyes (and mouth) on-device with Vision. People use face landmarks; pets use the animal
/// body-pose model, which reports eyes and nose for cats and dogs. Nothing leaves the phone.
enum LandmarkDetector {
    static func detect(in image: UIImage, subject: Subject) async -> Alignment? {
        guard let cgImage = image.cgImage else { return nil }
        let orientation = CGImagePropertyOrientation(image.imageOrientation)

        return await Task.detached(priority: .userInitiated) {
            let result: Alignment?
            switch subject {
            case .pet: result = (try? animal(cgImage, orientation)) ?? (try? face(cgImage, orientation))
            case .person, .other: result = try? face(cgImage, orientation)
            }
            return result.flatMap { AlignmentMath.isPlausible($0) ? $0 : nil }
        }.value
    }

    private static func face(_ image: CGImage, _ orientation: CGImagePropertyOrientation) throws -> Alignment? {
        let request = VNDetectFaceLandmarksRequest()
        try VNImageRequestHandler(cgImage: image, orientation: orientation).perform([request])

        // The biggest face is the subject; strangers in the background are smaller...
        guard let face = request.results?.max(by: { $0.boundingBox.width < $1.boundingBox.width }),
              let landmarks = face.landmarks,
              let leftPupil = landmarks.leftPupil.flatMap({ center(of: $0, in: face.boundingBox) }),
              let rightPupil = landmarks.rightPupil.flatMap({ center(of: $0, in: face.boundingBox) })
        else { return nil }

        let mouth = landmarks.outerLips.flatMap { center(of: $0, in: face.boundingBox) }
        let (left, right) = leftPupil.x < rightPupil.x ? (leftPupil, rightPupil) : (rightPupil, leftPupil)

        return Alignment(
            leftEye: left, rightEye: right, mouth: mouth,
            confidence: Double(face.confidence), detector: "vision.face"
        )
    }

    private static func animal(_ image: CGImage, _ orientation: CGImagePropertyOrientation) throws -> Alignment? {
        let request = VNDetectAnimalBodyPoseRequest()
        try VNImageRequestHandler(cgImage: image, orientation: orientation).perform([request])

        guard let pose = request.results?.first,
              let leftEye = try? pose.recognizedPoint(.leftEye), leftEye.confidence > 0.3,
              let rightEye = try? pose.recognizedPoint(.rightEye), rightEye.confidence > 0.3
        else { return nil }

        let nose = (try? pose.recognizedPoint(.nose)).flatMap { $0.confidence > 0.3 ? flip($0.location) : nil }
        let a = flip(leftEye.location), b = flip(rightEye.location)
        let (left, right) = a.x < b.x ? (a, b) : (b, a)

        return Alignment(
            leftEye: left, rightEye: right, mouth: nose,
            confidence: Double(min(leftEye.confidence, rightEye.confidence)), detector: "vision.animal"
        )
    }

    /// Vision uses a bottom-left origin; the API and AlignmentMath use top-left...
    private static func flip(_ point: CGPoint) -> Point {
        Point(x: Double(point.x), y: Double(1 - point.y))
    }

    private static func center(of region: VNFaceLandmarkRegion2D, in box: CGRect) -> Point? {
        let points = region.normalizedPoints
        guard !points.isEmpty else { return nil }
        let x = points.map(\.x).reduce(0, +) / CGFloat(points.count)
        let y = points.map(\.y).reduce(0, +) / CGFloat(points.count)
        return flip(CGPoint(x: box.minX + x * box.width, y: box.minY + y * box.height))
    }
}

extension CGImagePropertyOrientation {
    init(_ orientation: UIImage.Orientation) {
        switch orientation {
        case .up: self = .up
        case .down: self = .down
        case .left: self = .left
        case .right: self = .right
        case .upMirrored: self = .upMirrored
        case .downMirrored: self = .downMirrored
        case .leftMirrored: self = .leftMirrored
        case .rightMirrored: self = .rightMirrored
        @unknown default: self = .up
        }
    }
}
