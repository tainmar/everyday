import Foundation
import Testing
@testable import EverydayKit

struct AlignmentMathTests {
    func close(_ a: Double, _ b: Double) -> Bool { abs(a - b) < 1e-6 }

    @Test func eyesLandOnTheGuides() {
        let alignment = Alignment(
            leftEye: Point(x: 0.30, y: 0.50), rightEye: Point(x: 0.50, y: 0.46),
            confidence: 0.9, detector: "test"
        )
        let guides = Guides(centerX: 0.5, eyesY: 0.4, mouthY: 0.6)
        let t = AlignmentMath.transform(
            for: alignment, source: (3024, 4032), canvas: (1080, 1440), guides: guides, subject: .person
        )

        let left = t.apply(Point(x: 0.30 * 3024, y: 0.50 * 4032))
        let right = t.apply(Point(x: 0.50 * 3024, y: 0.46 * 4032))
        let spacing = 0.2 * 1440.0

        #expect(close(left.x, 540 - spacing / 2) && close(left.y, 576))
        #expect(close(right.x, 540 + spacing / 2) && close(right.y, 576))
    }

    @Test func tiltedHeadsAreLeveled() {
        let p = (Point(x: 0, y: 0), Point(x: 1, y: 1))
        let q = (Point(x: 0, y: 0), Point(x: 2.squareRoot(), y: 0))
        let t = AlignmentMath.similarity(mapping: p, to: q)!
        #expect(close(t.rotation, -.pi / 4))
        #expect(close(t.scale, 1))
    }

    @Test func coincidentEyesFallBackToAspectFill() {
        let alignment = Alignment(leftEye: Point(x: 0.5, y: 0.5), rightEye: Point(x: 0.5, y: 0.5), confidence: 1, detector: "t")
        let t = AlignmentMath.transform(for: alignment, source: (1000, 2000), canvas: (500, 500), guides: .default, subject: .person)
        #expect(t == AlignmentMath.fit(source: (1000, 2000), canvas: (500, 500)))
        #expect(close(t.a, 0.5) && close(t.ty, -250))
    }

    @Test func implausibleDetectionsAreRejected() {
        let good = Alignment(leftEye: Point(x: 0.4, y: 0.4), rightEye: Point(x: 0.6, y: 0.41), confidence: 0.9, detector: "t")
        var upsideDown = good
        upsideDown.rightEye = Point(x: 0.41, y: 0.7)
        var unsure = good
        unsure.confidence = 0.1

        #expect(AlignmentMath.isPlausible(good))
        #expect(!AlignmentMath.isPlausible(upsideDown))
        #expect(!AlignmentMath.isPlausible(unsure))
    }
}
