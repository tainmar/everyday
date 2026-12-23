import Foundation
import Testing
@testable import EverydayKit

struct SharingTests {
    @Test func invite_codes_parse_from_typing_and_links() {
        #expect(InviteCode("abcd-efgh")?.description == "ABCD-EFGH")
        #expect(InviteCode(" ABCDEFGH ")?.raw == "ABCDEFGH")
        #expect(InviteCode("https://everyday.procrastination.land/join/ABCD-EFGH")?.raw == "ABCDEFGH")
        #expect(InviteCode(url: URL(string: "everyday://join/abcd-efgh")!)?.raw == "ABCDEFGH")
    }

    @Test func invite_codes_reject_lookalikes_and_wrong_lengths() {
        #expect(InviteCode("ABCD-EFG0") == nil, "0 is not in the alphabet")
        #expect(InviteCode("ABCD-EFGHJ") == nil)
        #expect(InviteCode("https://everyday.procrastination.land/other/ABCD-EFGH") == nil)
    }

    @Test func push_payloads_map_to_events() {
        let track = UUID()
        let added: [AnyHashable: Any] = ["type": "photo.added", "track_id": track.uuidString.lowercased(), "taken_on": "2026-12-08", "aps": [:]]
        #expect(PushEvent(userInfo: added) == .photoAdded(track: track, day: Day("2026-12-08")!))

        let joined: [AnyHashable: Any] = ["type": "member.joined", "track_id": track.uuidString]
        #expect(PushEvent(userInfo: joined) == .memberJoined(track: track))
        #expect(PushEvent(userInfo: ["type": "export.requested", "track_id": track.uuidString]) == .exportRequested(track: track))
        #expect(PushEvent(userInfo: ["type": "something.else", "track_id": track.uuidString]) == nil)
    }

    @Test func shared_tracks_decode_role_and_owner_but_never_encode_them() throws {
        let json = """
        {"id":"0193f1c2-0000-7000-8000-000000000001","user_id":1,"name":"Léo","subject":"person","storage":"everyday_cloud",
         "guides":{"center_x":0.5,"eyes_y":0.42,"mouth_y":0.64,"visible":true},"timezone":"Europe/Paris",
         "created_at":"2026-12-08T10:00:00.000000Z","updated_at":"2026-12-08T10:00:00.000000Z",
         "role":"contributor","owner":{"id":1,"name":"Ada"},"members_count":3,
         "reminder":{"mode":"off","at":null,"from":null,"until":null,"weekdays":[]},"position":2,"notify_new_photos":false}
        """
        let track = try APIClient.decoder.decode(Track.self, from: Data(json.utf8))
        #expect(track.role == .contributor)
        #expect(track.isShared && !track.isOwner)
        #expect(track.owner?.name == "Ada")
        #expect(!track.notifyNewPhotos)

        let encoded = try JSONSerialization.jsonObject(with: APIClient.encoder.encode(track)) as! [String: Any]
        #expect(encoded["role"] == nil && encoded["owner"] == nil && encoded["members_count"] == nil)
    }
}
