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
    /// Photos taken on this phone that haven't reached their storage and the server yet.
    private(set) var pendingUploads = 0
    /// People on each shared track, loaded when a shared track is opened.
    private(set) var members: [UUID: [Member]] = [:]
    /// An invite opened from a link, waiting for the user to accept or dismiss it.
    var pendingInvite: InviteCode?
    /// Agents asking for photos that only this phone can reach, or being sent them.
    private(set) var exportRequests: [ExportRequest] = []
    /// The request on screen. A new one opens by itself, once.
    var reviewedRequest: ReviewedRequest?
    var lastError: String?

    let api: APIClient
    private let outbox = Outbox()
    private var isSendingCopies = false
    private var announcedRequests: Set<UUID> = []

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
            await self.outbox.removeAll()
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
        exportRequests = []
        reviewedRequest = nil
    }

    // MARK: Sync

    func sync() async {
        guard isSignedIn, !isSyncing else { return }
        isSyncing = true
        defer { isSyncing = false }

        await run {
            self.user = try await self.api.me()
            self.tracks = try await self.api.tracks().sorted { $0.position < $1.position }
            for track in self.tracks {
                self.photos[track.id] = Playback.ordered(try await self.api.allPhotos(in: track.id))
            }
            await self.flushOutbox()
            try await self.drainInbox()
            await self.rescheduleReminders()
            try await self.loadExportRequests()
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

    // MARK: Photo requests from agents

    private func loadExportRequests() async throws {
        exportRequests = try await api.exportRequests()
        if reviewedRequest == nil,
           let new = exportRequests.first(where: { $0.status == .waitingForApproval && !announcedRequests.contains($0.id) }) {
            announcedRequests.insert(new.id)
            reviewedRequest = ReviewedRequest(id: new.id)
        }
        // Approved earlier, then interrupted...
        Task { await self.sendCopies() }
    }

    func approve(_ request: ExportRequest) async {
        await run {
            let approved = try await self.api.approveExport(request.id)
            if approved.status == .copying {
                self.update(approved)
                await self.sendCopies()
            } else {
                // The server already had every photo, from an agent's import...
                self.exportRequests.removeAll { $0.id == request.id }
            }
        }
    }

    func decline(_ request: ExportRequest) async {
        await run {
            try await self.api.declineExport(request.id)
            self.exportRequests.removeAll { $0.id == request.id }
        }
    }

    private func update(_ request: ExportRequest) {
        guard let index = exportRequests.firstIndex(where: { $0.id == request.id }) else { return }
        exportRequests[index] = request
    }

    /// Sends what every approved request still waits for, one request at a time.
    private func sendCopies() async {
        guard !isSendingCopies else { return }
        isSendingCopies = true
        UIApplication.shared.isIdleTimerDisabled = true
        defer {
            isSendingCopies = false
            UIApplication.shared.isIdleTimerDisabled = false
        }

        while let request = exportRequests.first(where: { $0.status == .copying }) {
            do {
                try await sendCopies(for: request)
                exportRequests.removeAll { $0.id == request.id }
            } catch let error as APIError where error.isUnauthorized {
                return forgetSession()
            } catch {
                // What is left goes at the next sync...
                lastError = "Some photos couldn't be sent: \(error.localizedDescription)"
                return
            }
        }
    }

    private func sendCopies(for request: ExportRequest) async throws {
        guard let track = tracks.first(where: { $0.id == request.trackId }) else { return }
        for id in request.waitingPhotoIds {
            // Gone from the list: declined on this phone, or signed out...
            guard var current = exportRequests.first(where: { $0.id == request.id }) else { return }
            guard let photo = photos[track.id]?.first(where: { $0.id == id }) else { continue }
            do {
                if let jpeg = try await playbackCopy(of: photo, in: track) {
                    try await api.sendCopy(jpeg, of: id, to: request.id)
                    current.ready += 1
                } else {
                    try await api.reportMissing(id, in: request.id)
                    current.missing += 1
                }
            } catch let error as APIError where error.status == 404 {
                continue // The photo was deleted meanwhile.
            } catch let error as APIError where error.status == 410 {
                return // The request expired, or was stopped on another phone.
            }
            update(current)
        }
    }

    /// Nil when the original is gone for good. Throws when it just can't be reached right now, so
    /// being offline never makes a photo look lost.
    private func playbackCopy(of photo: Photo, in track: Track) async throws -> Data? {
        if await !LocalCache.shared.contains(photo: photo.id, track: track.id) {
            guard let reference = photo.deviceRef else { return nil }
            do {
                let original = try await PhotoStores.store(for: track.storage, api: api).load(reference)
                try await LocalCache.shared.store(original, photo: photo.id, track: track.id)
            } catch PhotoStoreError.notFound {
                return nil
            }
        }
        // Drawn again as a plain JPEG: no location or other metadata leaves the phone...
        return await LocalCache.shared.image(photo: photo.id, track: track.id)?.jpegData(compressionQuality: 0.85)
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
        case .exportRequested:
            break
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

    /// Adds a photo to the day (never replaces one). The full-resolution JPEG goes to the outbox on
    /// disk before anything else, so no failure after this point loses the picture: storing it in the
    /// track's storage and recording it on the server are each retried until they succeed (the
    /// client-generated ID makes retries idempotent). Only a definitive server refusal drops it.
    func capture(_ image: UIImage, for track: Track, on day: Day, source: PhotoSource, capturedAt: Date = Date(), id: UUID = UUID()) async {
        guard let jpeg = image.jpegData(compressionQuality: 0.9) else { return }
        let pending = PendingCapture(id: id, track: track.id, day: day, capturedAt: capturedAt, source: source)
        do {
            try await outbox.add(pending, jpeg: jpeg)
            try await LocalCache.shared.store(jpeg, photo: id, track: track.id)
        } catch {
            lastError = error.localizedDescription
            return
        }
        NotificationScheduler.cancel(track: track.id, day: day)
        await deliver(pending, to: track, now: true)
        pendingUploads = await outbox.count()
    }

    private func flushOutbox() async {
        for pending in await outbox.all() where pending.isDue() {
            guard let track = tracks.first(where: { $0.id == pending.track }) else {
                // The track may be in Recently Deleted and come back, so wait well past that window...
                if pending.capturedAt < Date().addingTimeInterval(-30 * 86_400) { await outbox.remove(pending.id) }
                continue
            }
            await deliver(pending, to: track, now: false)
        }
        pendingUploads = await outbox.count()
    }

    /// One attempt at the remaining steps of a pending capture. Errors are reported only for the
    /// photo just taken; background retries stay quiet until they succeed or are refused.
    private func deliver(_ pending: PendingCapture, to track: Track, now: Bool) async {
        var pending = pending
        do {
            let jpeg = try await outbox.jpeg(for: pending.id)
            let isCloud = track.storage == .everydayCloud
            if !isCloud && pending.deviceRef == nil {
                pending.deviceRef = try await PhotoStores.store(for: track.storage, api: api)
                    .save(jpeg, photo: pending.id, track: track, day: pending.day, capturedAt: pending.capturedAt)
                // Saved before the upload, so a retry never puts a second copy in the person's library...
                try await outbox.update(pending)
            }
            let saved = try await api.createPhoto(
                id: pending.id, track: track.id, takenOn: pending.day, capturedAt: pending.capturedAt,
                source: pending.source, jpeg: isCloud ? jpeg : nil, deviceRef: isCloud ? nil : pending.deviceRef
            )
            await outbox.remove(pending.id)
            replace(saved)
            await align(saved, in: track)
        } catch let error as APIError where error.isUnauthorized {
            forgetSession()
        } catch let error as APIError where PendingCapture.refusedForGood(error.status) {
            await outbox.remove(pending.id)
            lastError = error.localizedDescription
        } catch {
            pending.attempts += 1
            pending.nextAttemptAt = Date().addingTimeInterval(pending.backoff(after: error))
            try? await outbox.update(pending)
            if now && !(error is URLError) {
                lastError = "\(error.localizedDescription) The photo is saved on this iPhone and Everyday will keep trying."
            }
        }
    }

    private func align(_ photo: Photo, in track: Track) async {
        guard photo.alignment == nil,
              let image = await LocalCache.shared.image(photo: photo.id, track: track.id),
              let alignment = await LandmarkDetector.detect(in: image, subject: track.subject),
              let updated = try? await api.updateAlignment(alignment, photo: photo.id, track: track.id)
        else { return }
        replace(updated)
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

/// `sheet(item:)` needs Identifiable; the view follows the live request by its ID.
struct ReviewedRequest: Identifiable {
    let id: UUID
}

/// A photo taken on this phone that hasn't fully landed yet. Its full-resolution JPEG sits next to
/// the outbox index until the server has the record (and, for cloud tracks, the pixels).
struct PendingCapture: Codable, Identifiable {
    let id: UUID
    let track: UUID
    let day: Day
    let capturedAt: Date
    let source: PhotoSource
    /// Set once the pixels are in the track's own storage (Photos, iCloud, Drive).
    var deviceRef: String?
    var attempts = 0
    var nextAttemptAt = Date.distantPast

    func isDue(at date: Date = Date()) -> Bool { nextAttemptAt <= date }

    /// The track is gone, this person left it, the ID belongs to another track, or the server says
    /// the request itself is invalid. Retrying can't change any of those answers.
    static func refusedForGood(_ status: Int) -> Bool {
        [403, 404, 409, 410, 422].contains(status)
    }

    /// Offline is retried at every sync; anything else backs off up to an hour.
    func backoff(after error: Error) -> TimeInterval {
        guard !(error is URLError) else { return 0 }
        return min(30 * pow(2, Double(min(attempts, 10))), 3600)
    }
}

/// Durable queue of pending captures, in Application Support (never purged by the system).
actor Outbox {
    private let root: URL
    private var index: URL { root.appendingPathComponent("index.json") }

    init() {
        root = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("outbox", isDirectory: true)
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    func add(_ capture: PendingCapture, jpeg: Data) throws {
        try jpeg.write(to: file(for: capture.id), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        try update(capture)
    }

    func update(_ capture: PendingCapture) throws {
        var pending = all().filter { $0.id != capture.id }
        pending.append(capture)
        try save(pending)
    }

    func remove(_ id: UUID) {
        try? save(all().filter { $0.id != id })
        try? FileManager.default.removeItem(at: file(for: id))
    }

    func removeAll() {
        try? FileManager.default.removeItem(at: root)
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    func jpeg(for id: UUID) throws -> Data {
        try Data(contentsOf: file(for: id))
    }

    func all() -> [PendingCapture] {
        (try? Data(contentsOf: index)).flatMap { try? JSONDecoder().decode([PendingCapture].self, from: $0) } ?? []
    }

    func count() -> Int { all().count }

    private func file(for id: UUID) -> URL {
        root.appendingPathComponent("\(id.uuidString).jpg")
    }

    private func save(_ pending: [PendingCapture]) throws {
        try JSONEncoder().encode(pending).write(to: index, options: .atomic)
    }
}
