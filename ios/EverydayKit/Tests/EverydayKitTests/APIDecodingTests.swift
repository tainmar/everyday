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
        #expect(object["notify_new_photos"] as? Bool == true)
        #expect(object["role"] == nil && object["members_count"] == nil)
    }

    @Test func decodesAnAgentsPhotoRequest() throws {
        let json = """
        [{"id":"01a2a18b-5daf-77e4-b948-63ae3487740e","track_id":"01a2a18b-3d19-7a23-945c-6faee3d30dd3",
          "requested_by":"Claude","status":"waiting_for_approval","total":2,"ready":0,"missing":0,
          "waiting_photo_ids":["01a2a18b-500c-7a95-be06-a1e253aceb8d","01a2a18b-500c-7a95-be06-a1e253aceb8e"],
          "expires_at":"2026-12-24T06:16:34.974542Z","created_at":"2026-12-23T06:16:34Z"}]
        """
        let request = try APIClient.decoder.decode([ExportRequest].self, from: Data(json.utf8))[0]

        #expect(request.status == .waitingForApproval)
        #expect(request.requestedBy == "Claude")
        #expect(request.waitingPhotoIds.count == 2)
    }

    @Test func decodesATrackSharedByItsOwner() throws {
        let json = """
        {"id":"01a25073-d634-75e7-adb0-177fa711816e","user_id":7,"name":"Léo","subject":"person","storage":"everyday_cloud",
         "guides":{"center_x":0.5,"eyes_y":0.42,"mouth_y":0.64,"visible":true},"timezone":"Europe/Paris",
         "created_at":"2026-12-07T12:21:38Z","updated_at":"2026-12-07T12:21:38Z","deleted_at":null,
         "role":"contributor","owner":{"id":7,"name":"Ana"},"members_count":2,
         "reminder":{"mode":"off","at":null,"from":null,"until":null,"weekdays":[]},"position":0,"notify_new_photos":true}
        """
        let track = try APIClient.decoder.decode(Track.self, from: Data(json.utf8))

        #expect(track.storage == .everydayCloud)
        #expect(!track.isOwner && track.isShared)
        #expect(track.owner?.displayName == "Ana")
    }

    /// The server refuses a mode without its times, so choosing one must be enough to save it.
    @Test func everyReminderModeCarriesTheTimesItNeeds() {
        var reminder = Reminder(mode: .random)
        reminder.fillInTimes()
        #expect(reminder.from == "09:00" && reminder.until == "20:00" && reminder.at == nil)

        reminder = Reminder(mode: .fixed, at: "07:15")
        reminder.fillInTimes()
        #expect(reminder.at == "07:15")
    }

    @Test func newTracksDefaultToICloud() {
        #expect(Track(name: "Me").storage == .icloud)
    }
}

struct RecentlyDeletedDecodingTests {
    @Test func recently_deleted_decodes_tracks_and_flattened_photos() throws {
        let json = """
        {"tracks":[{"id":"0193f1c2-0000-7000-8000-000000000001","name":"Rex","subject":"pet","storage":"everyday_cloud",
                    "photos_count":42,"deleted_at":"2026-12-08T10:00:00.000000Z","purges_at":"2026-12-15T10:00:00.000000Z"}],
         "photos":[{"id":"0193f1c3-0000-7000-8000-000000000002","track_id":"0193f1c2-0000-7000-8000-000000000009",
                    "taken_on":"2026-12-07","captured_at":"2026-12-07T08:00:00Z","source":"camera","uploaded_by":3,
                    "content_type":"image/jpeg","byte_size":1000,"device_ref":null,"alignment":null,"note":null,
                    "created_at":"2026-12-07T08:00:01Z","updated_at":"2026-12-08T09:00:00Z","deleted_at":"2026-12-08T09:00:00Z",
                    "has_blob":true,"download_url":"https://example.com/x","purges_at":"2026-12-15T09:00:00Z"}]}
        """
        let bin = try APIClient.decoder.decode(RecentlyDeleted.self, from: Data(json.utf8))
        #expect(bin.tracks.first?.photosCount == 42)
        #expect(bin.photos.first?.photo.uploadedBy == 3)
        #expect(bin.photos.first?.photo.deletedAt != nil)
        let deleted = bin.photos[0]
        #expect(deleted.purgesAt.timeIntervalSince(deleted.photo.deletedAt!) == 7 * 86_400)
    }

    @Test func days_left_reads_naturally() {
        let now = Date(timeIntervalSince1970: 0)
        #expect(Date(timeIntervalSince1970: 6.5 * 86_400).daysLeft(from: now) == "6 days left")
        #expect(Date(timeIntervalSince1970: 1.2 * 86_400).daysLeft(from: now) == "1 day left")
        #expect(Date(timeIntervalSince1970: 3_600).daysLeft(from: now) == "less than a day left")
    }
}
