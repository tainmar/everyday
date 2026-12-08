import Foundation
import Testing
@testable import EverydayKit

struct PlaybackTests {
    func photo(_ day: String, _ time: String, aligned: Bool = false) -> Photo {
        Photo(
            id: UUID(), trackId: UUID(), takenOn: Day(day)!,
            capturedAt: ISO8601DateFormatter().date(from: "\(day)T\(time):00Z")!,
            source: .camera, uploadedBy: nil, contentType: nil, deviceRef: nil,
            alignment: aligned
                ? Alignment(leftEye: Point(x: 0.4, y: 0.4), rightEye: Point(x: 0.6, y: 0.4), confidence: 0.9, detector: "t")
                : nil,
            note: nil, hasBlob: false, downloadUrl: nil, updatedAt: nil
        )
    }

    @Test func everyPhotoPlaysAllOfThemInCaptureOrder() {
        let photos = [photo("2025-01-02", "18:00"), photo("2025-01-01", "09:00"), photo("2025-01-02", "07:00")]
        let frames = Playback.frames(photos, mode: .everyPhoto)

        #expect(frames.count == 3)
        #expect(frames.map(\.capturedAt) == frames.map(\.capturedAt).sorted())
    }

    @Test func onePerDayPrefersAnAlignedPhoto() {
        let morningBlur = photo("2025-01-02", "07:00")
        let noonFace = photo("2025-01-02", "12:00", aligned: true)
        let photos = [photo("2025-01-01", "09:00"), morningBlur, noonFace, photo("2025-01-03", "08:00")]

        let frames = Playback.frames(photos, mode: .onePerDay)

        #expect(frames.map(\.takenOn.description) == ["2025-01-01", "2025-01-02", "2025-01-03"])
        #expect(frames[1].id == noonFace.id)
        #expect(Playback.dayCount(photos) == 3)
    }
}
