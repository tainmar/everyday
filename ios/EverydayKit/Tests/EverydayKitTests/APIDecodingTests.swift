import Foundation
import Testing
@testable import EverydayKit

struct APIDecodingTests {
    @Test func decodesThePhotoPageTheServerSends() throws {
        let json = """
        {"data":[{"id":"01a25073-d63f-77fc-89e4-5bbde758f1b8","track_id":"01a25073-d634-75e7-adb0-177fa711816e",
        "taken_on":"2025-03-14","captured_at":"2026-12-07T12:21:38.498065Z","source":"api","content_type":"image/heif",
        "byte_size":2048,"device_ref":null,"alignment":{"left_eye":{"x":0.4,"y":0.4},"right_eye":{"x":0.6,"y":0.41},
        "mouth":null,"confidence":0.93,"detector":"vision.face","manual":false},"note":null,
        "created_at":"2026-12-07T12:21:38Z","updated_at":"2026-12-07T12:21:38Z","has_blob":true,
        "download_url":"https://example.com/x?sig=1"}],"next_cursor":"eyJ0YWtlbl9vbiI6IjIwMjUifQ"}
        """
        let page = try APIClient.decoder.decode(PhotoPage.self, from: Data(json.utf8))

        #expect(page.data.count == 1)
        #expect(page.data[0].takenOn == Day("2025-03-14"))
        #expect(page.data[0].source == .api)
        #expect(page.data[0].alignment?.rightEye.y == 0.41)
        #expect(page.nextCursor == "eyJ0YWtlbl9vbiI6IjIwMjUifQ")
    }

    @Test func encodesTracksInTheServersShape() throws {
        let track = Track(name: "Rex", subject: .pet, storage: .googleDrive, reminder: Reminder(mode: .random, from: "08:00", until: "10:00"))
        let object = try JSONSerialization.jsonObject(with: APIClient.encoder.encode(track)) as! [String: Any]

        #expect(object["storage"] as? String == "google_drive")
        #expect((object["guides"] as? [String: Any])?["eyes_y"] as? Double == 0.42)
        #expect((object["reminder"] as? [String: Any])?["mode"] as? String == "random")
    }
}
