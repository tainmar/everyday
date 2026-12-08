import EverydayKit
import Observation
import UIKit

@MainActor
@Observable
final class AppModel {
    private(set) var user: User?
    private(set) var tracks: [Track] = []
    private(set) var photos: [UUID: [Photo]] = [:]
    private(set) var isSyncing = false
    /// People on each shared track, loaded when a shared track is opened.
    private(set) var members: [UUID: [Member]] = [:]
    /// An invite opened from a link, waiting for the user to accept or dismiss it.
    var pendingInvite: InviteCode?
    var lastError: String?

    let api: APIClient
    private let outbox = Outbox()

    var isSignedIn: Bool { api.token != nil }

    init() {
        api = APIClient(baseURL: Config.apiURL, token: Keychain.get("api.token"))
    }

    // MARK: Session

    func signIn(identityToken: String, name: String?) async {
        await run {
            let session = try await self.api.signInWithApple(
                identityToken: identityToken, name: name, deviceName: UIDevice.current.name
            )
            self.api.token = session.token
            Keychain.set(session.token, for: "api.token")
            self.user = session.user
            _ = await NotificationScheduler.requestPermission()
            UIApplication.shared.registerForRemoteNotifications()
            await self.sync()
        }
    }

    func signOut() async {
        try? await api.signOut()
        forgetSession()
    }

    func deleteAccount() async {
        await run {
            try await self.api.deleteAccount()
            for track in self.tracks { await LocalCache.shared.removeAll(track: track.id) }
            self.forgetSession()
        }
    }

    private func forgetSession() {
        api.token = nil
        Keychain.set(nil, for: "api.token")
        user = nil
        tracks = []
        photos = [:]
        members = [:]
    }

    // MARK: Sync

    func sync() async {
        guard isSignedIn, !isSyncing else { return }
        isSyncing = true
        defer { isSyncing = false }

        await run {
            await self.outbox.flush(api: self.api)
            self.user = try await self.api.me()
            self.tracks = try await self.api.tracks().sorted { $0.position < $1.position }
            for track in self.tracks {
                self.photos[track.id] = Playback.ordered(try await self.api.allPhotos(in: track.id))
            }
            try await self.drainInbox()
            await self.rescheduleReminders()
        }
    }

    /// Agent imports for Photos/iCloud/Drive tracks wait on the server until a device moves them
    /// into the track's own storage; only then is the server copy deleted.
    private func drainInbox() async throws {
        var inbox = try await api.inbox()
        while !inbox.data.isEmpty {
            for photo in inbox.data {
                guard let track = tracks.first(where: { $0.id == photo.trackId }), let url = photo.downloadUrl else { continue }
                let (data, _) = try await URLSession.shared.data(from: url)
                let reference = try await PhotoStores.store(for: track.storage, api: api)
                    .save(data, photo: photo.id, track: track, day: photo.takenOn, capturedAt: photo.capturedAt)
                var updated = try await api.releaseServerCopy(photo: photo.id, track: track.id, deviceRef: reference)
                try await LocalCache.shared.store(data, photo: photo.id, track: track.id)
                if updated.alignment == nil, let image = UIImage(data: data),
                   let alignment = await LandmarkDetector.detect(in: image, subject: track.subject) {
                    updated = try await api.updateAlignment(alignment, photo: photo.id, track: track.id)
                }
                replace(updated)
            }
            inbox = try await api.inbox()
        }
    }

    func rescheduleReminders() async {
        let taken = photos.mapValues { Set($0.map(\.takenOn)) }
        await NotificationScheduler.reschedule(tracks: tracks, takenDays: taken)
    }

    // MARK: Tracks

    func save(_ track: Track) async {
        await run {
            let saved = self.tracks.contains(where: { $0.id == track.id })
                ? try await self.api.updateTrack(track)
                : try await self.api.createTrack(track)
            if let index = self.tracks.firstIndex(where: { $0.id == saved.id }) {
                self.tracks[index] = saved
            } else {
                self.tracks.append(saved)
                self.photos[saved.id] = []
            }
            await self.rescheduleReminders()
        }
    }

    func delete(_ track: Track) async {
        await run {
            try await self.api.deleteTrack(track.id)
            self.tracks.removeAll { $0.id == track.id }
            self.photos[track.id] = nil
            await LocalCache.shared.removeAll(track: track.id)
            await self.rescheduleReminders()
        }
    }

    // MARK: Recently Deleted

    private(set) var recentlyDeleted = RecentlyDeleted(tracks: [], photos: [])

    func loadRecentlyDeleted() async {
        await run { self.recentlyDeleted = try await self.api.recentlyDeleted() }
    }

    func restore(_ deleted: DeletedTrack) async {
        await run {
            _ = try await self.api.restoreTrack(deleted.id)
            await self.sync()
            self.recentlyDeleted.tracks.removeAll { $0.id == deleted.id }
        }
    }

    func restore(_ deleted: DeletedPhoto) async {
        await run {
            let photo = try await self.api.restorePhoto(deleted.photo.id, track: deleted.photo.trackId)
            self.replace(photo)
            self.recentlyDeleted.photos.removeAll { $0.id == deleted.id }
        }
    }

    func erase(_ deleted: DeletedTrack) async {
        await run {
            try await self.api.deleteTrack(deleted.id, permanently: true)
            self.recentlyDeleted.tracks.removeAll { $0.id == deleted.id }
        }
    }

    func erase(_ deleted: DeletedPhoto) async {
        await run {
            try await self.api.deletePhoto(deleted.photo.id, track: deleted.photo.trackId, permanently: true)
            self.recentlyDeleted.photos.removeAll { $0.id == deleted.id }
        }
    }

    func emptyRecentlyDeleted() async {
        await run {
            try await self.api.emptyRecentlyDeleted()
            self.recentlyDeleted = RecentlyDeleted(tracks: [], photos: [])
        }
    }

    // MARK: Sharing

    func loadMembers(of track: Track) async {
        await run { self.members[track.id] = try await self.api.members(of: track.id) }
    }

    /// The name to credit a photo to on a shared track, if it wasn't the signed-in user.
    func uploaderName(of photo: Photo, in track: Track) -> String? {
        guard track.isShared, let uploader = photo.uploadedBy, uploader != user?.id else { return nil }
        return members[track.id]?.first { $0.user.id == uploader }?.user.displayName
    }

    func canDelete(_ photo: Photo, in track: Track) -> Bool {
        track.isOwner || photo.uploadedBy == user?.id
    }

    func createInvite(for track: Track, maxUses: Int?) async -> Invite? {
        var invite: Invite?
        await run { invite = try await self.api.createInvite(for: track.id, maxUses: maxUses) }
        return invite
    }

    func accept(_ code: InviteCode) async -> Track? {
        var joined: Track?
        await run {
            let track = try await self.api.acceptInvite(code)
            joined = track
            await self.sync()
        }
        return joined
    }

    /// Removes someone from a track you own, or takes you off a track you joined.
    func remove(_ member: Member, from track: Track) async {
        guard let membership = member.id else { return }
        await run {
            try await self.api.removeMember(membership, from: track.id)
            if member.user.id == self.user?.id {
                self.tracks.removeAll { $0.id == track.id }
                self.photos[track.id] = nil
                self.members[track.id] = nil
                await LocalCache.shared.removeAll(track: track.id)
                await self.rescheduleReminders()
            } else {
                self.members[track.id]?.removeAll { $0.id == membership }
                await self.sync()
            }
        }
    }

    /// Shared tracks live on Everyday Cloud. Uploads every photo's pixels from the track's current
    /// storage (or, when the original is gone, from the playback cache), then switches storage.
    /// Re-running resumes: photos already uploaded are skipped. Returns how many photos could not
    /// be found on this device; when that is not zero the track stays where it is.
    func moveToCloud(_ track: Track, progress: @escaping @MainActor (Int, Int) -> Void) async -> Int {
        let pending = (photos[track.id] ?? []).filter { !$0.hasBlob }
        let store = PhotoStores.store(for: track.storage, api: api)
        var missing = 0

        UIApplication.shared.isIdleTimerDisabled = true
        defer { UIApplication.shared.isIdleTimerDisabled = false }

        for (index, photo) in pending.enumerated() {
            progress(index, pending.count)
            var original: Data?
            if let reference = photo.deviceRef { original = try? await store.load(reference) }
            if original == nil {
                let cached = await LocalCache.shared.url(photo: photo.id, track: track.id)
                original = try? Data(contentsOf: cached)
            }
            guard let jpeg = original.flatMap(UIImage.init(data:))?.jpegData(compressionQuality: 0.9) else {
                missing += 1
                continue
            }
            do {
                replace(try await api.uploadBlob(jpeg, photo: photo.id, track: track.id))
            } catch {
                lastError = error.localizedDescription
                return pending.count - index
            }
        }
        progress(pending.count, pending.count)

        guard missing == 0 else { return missing }
        var moved = track
        moved.storage = .everydayCloud
        await save(moved)
        return 0
    }

    // MARK: Push

    func didRegisterForPush(deviceToken: Data) async {
        guard isSignedIn else { return }
        #if DEBUG
        let sandbox = true
        #else
        let sandbox = false
        #endif
        try? await api.registerPush(deviceToken: deviceToken, sandbox: sandbox)
    }

    /// Someone else on a shared track took today's photo: today's reminder is moot ("whoever is
    /// with them" already did it). Then pull the new photo in.
    func handle(_ event: PushEvent) async {
        switch event {
        case .photoAdded(let trackID, let day):
            if let track = tracks.first(where: { $0.id == trackID }), day == today(for: track) {
                NotificationScheduler.cancel(track: trackID, day: day)
            }
        case .memberJoined(let trackID):
            members[trackID] = nil
        }
        await sync()
    }

    // MARK: Photos

    /// Every photo of that day, in capture order. A day can hold any number of them.
    func photos(in track: Track, on day: Day) -> [Photo] {
        (photos[track.id] ?? []).filter { $0.takenOn == day }
    }

    func hasPhoto(in track: Track, on day: Day) -> Bool {
        photos[track.id]?.contains { $0.takenOn == day } ?? false
    }

    func today(for track: Track) -> Day {
        Day(Date(), in: track.timeZone)
    }

    /// Adds a photo to the day (never replaces one), stores the pixels where the track wants them,
    /// records it on the server, caches a playback copy and computes alignment. Network failures
    /// park the capture in the outbox; its client-generated ID makes the later retry idempotent.
    func capture(_ image: UIImage, for track: Track, on day: Day, source: PhotoSource, capturedAt: Date = Date(), id: UUID = UUID()) async {
        guard let jpeg = image.jpegData(compressionQuality: 0.9) else { return }

        await run {
            try await LocalCache.shared.store(jpeg, photo: id, track: track.id)
            NotificationScheduler.cancel(track: track.id, day: day)

            let isCloud = track.storage == .everydayCloud
            let reference = isCloud ? nil : try await PhotoStores.store(for: track.storage, api: self.api)
                .save(jpeg, photo: id, track: track, day: day, capturedAt: capturedAt)
            let pending = PendingCapture(
                id: id, track: track.id, day: day, capturedAt: capturedAt, source: source,
                jpeg: isCloud ? jpeg : nil, deviceRef: reference
            )

            do {
                var saved = try await pending.send(api: self.api)
                self.replace(saved)
                if let alignment = await LandmarkDetector.detect(in: image, subject: track.subject) {
                    saved = try await self.api.updateAlignment(alignment, photo: saved.id, track: track.id)
                    self.replace(saved)
                }
            } catch let error as URLError {
                await self.outbox.park(pending)
                throw error
            }
        }
    }

    func setAlignment(_ alignment: Alignment?, for photo: Photo) async {
        await run {
            let updated = try await self.api.updateAlignment(alignment, photo: photo.id, track: photo.trackId)
            self.replace(updated)
        }
    }

    func delete(_ photo: Photo, in track: Track) async {
        await run {
            if let reference = photo.deviceRef, track.storage != .everydayCloud {
                try? await PhotoStores.store(for: track.storage, api: self.api).delete(reference)
            }
            try await self.api.deletePhoto(photo.id, track: track.id)
            self.photos[track.id]?.removeAll { $0.id == photo.id }
            await LocalCache.shared.remove(photo: photo.id, track: track.id)
        }
    }

    /// The playback copy of a frame, fetched from the track's storage on first use.
    func frame(for photo: Photo, in track: Track) async -> UIImage? {
        if let cached = await LocalCache.shared.image(photo: photo.id, track: track.id) { return cached }

        let store = PhotoStores.store(for: track.storage, api: api)
        let reference = track.storage == .everydayCloud ? photo.downloadUrl?.absoluteString : photo.deviceRef
        guard let reference, let data = try? await store.load(reference) else { return nil }

        try? await LocalCache.shared.store(data, photo: photo.id, track: track.id)
        return await LocalCache.shared.image(photo: photo.id, track: track.id)
    }

    private func replace(_ photo: Photo) {
        var list = photos[photo.trackId] ?? []
        list.removeAll { $0.id == photo.id }
        list.append(photo)
        photos[photo.trackId] = Playback.ordered(list)
    }

    // MARK: Plumbing

    private func run(_ work: @escaping () async throws -> Void) async {
        do {
            try await work()
        } catch let error as APIError where error.isUnauthorized {
            forgetSession()
        } catch {
            lastError = error.localizedDescription
        }
    }
}

/// A capture the server hasn't acknowledged yet. The pixels are already safe in the local cache
/// (and in the track's storage, for non-cloud tracks).
struct PendingCapture: Codable {
    let id: UUID
    let track: UUID
    let day: Day
    let capturedAt: Date
    let source: PhotoSource
    let jpeg: Data?
    let deviceRef: String?

    func send(api: APIClient) async throws -> Photo {
        try await api.createPhoto(
            id: id, track: track, takenOn: day, capturedAt: capturedAt, source: source,
            jpeg: jpeg, deviceRef: deviceRef
        )
    }
}

actor Outbox {
    private let file = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("outbox.json")

    func park(_ capture: PendingCapture) {
        var pending = load().filter { $0.id != capture.id }
        pending.append(capture)
        save(pending)
    }

    func flush(api: APIClient) async {
        var remaining: [PendingCapture] = []
        for capture in load() {
            do {
                _ = try await capture.send(api: api)
            } catch is URLError {
                remaining.append(capture)
            } catch {
                // The server rejected it for good (track deleted, etc.); keep the local copy only...
            }
        }
        save(remaining)
    }

    private func load() -> [PendingCapture] {
        (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([PendingCapture].self, from: $0) } ?? []
    }

    private func save(_ pending: [PendingCapture]) {
        try? JSONEncoder().encode(pending).write(to: file, options: .atomic)
    }
}
