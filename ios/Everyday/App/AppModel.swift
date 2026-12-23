import EverydayKit
import Observation
import UIKit

@MainActor
@Observable
final class AppModel {
    private(set) var isSignedIn: Bool
    private(set) var user: User?
    private(set) var tracks: [Track] = []
    private(set) var photos: [UUID: [Photo]] = [:]
    private(set) var isSyncing = false
    /// Photos taken on this phone that haven't reached their storage and the server yet.
    private(set) var pendingUploads = 0
    /// People on each shared track, loaded when a shared track is opened.
    private(set) var members: [UUID: [Member]] = [:]
    private(set) var recentlyDeleted = RecentlyDeleted()
    /// An invite opened from a link, waiting for the user to sign in, then accept or dismiss it.
    var pendingInvite: InviteCode?
    /// Agents asking for photos that only this phone can reach, or being sent them.
    private(set) var exportRequests: [ExportRequest] = []
    private(set) var isSendingCopies = false
    /// The request on screen. A new one opens by itself, once.
    var reviewedRequest: ExportRequest?
    var lastError: String?

    let api: APIClient
    private let outbox = Outbox()
    private var delivering: Set<UUID> = []
    private var announcedRequests: Set<UUID> = []

    init() {
        let token = Keychain.get("api.token")
        api = APIClient(baseURL: Config.apiURL, token: token)
        isSignedIn = token != nil
    }

    // MARK: Session

    func signIn(identityToken: String, name: String?) async {
        await run {
            let session = try await api.signInWithApple(
                identityToken: identityToken, name: name, deviceName: UIDevice.current.name
            )
            api.token = session.token
            Keychain.set(session.token, for: "api.token")
            user = session.user
            isSignedIn = true
            UIApplication.shared.registerForRemoteNotifications()
            await sync()
        }
    }

    func signOut() async {
        try? await api.signOut()
        forgetSession()
    }

    func deleteAccount() async {
        await run {
            try await api.deleteAccount()
            for track in tracks { await LocalCache.shared.removeAll(track: track.id) }
            await outbox.removeAll()
            forgetSession()
        }
    }

    /// Nothing of this person may stay behind for the next one, reminders and Drive access included.
    private func forgetSession() {
        api.token = nil
        Keychain.set(nil, for: "api.token")
        isSignedIn = false
        user = nil
        tracks = []
        photos = [:]
        members = [:]
        recentlyDeleted = RecentlyDeleted()
        exportRequests = []
        reviewedRequest = nil
        NotificationScheduler.cancelAll()
        GoogleAuth.shared.disconnect()
    }

    // MARK: Sync

    func sync() async {
        guard isSignedIn, !isSyncing else { return }
        isSyncing = true
        defer { isSyncing = false }

        let done: Void? = await run {
            user = try await api.me()
            tracks = try await api.tracks().sorted { $0.position < $1.position }
            for track in tracks {
                photos[track.id] = Playback.ordered(try await api.allPhotos(in: track.id))
            }
            await flushOutbox()
            await rescheduleReminders()
            try await loadExportRequests()
        }
        // Last, so an import that can't be saved doesn't hold back reminders and requests...
        if done != nil { await run { try await drainInbox() } }
    }

    /// Agent imports for Photos/iCloud/Drive tracks wait on the server until a device moves them
    /// into the track's own storage; only then is the server copy deleted.
    private func drainInbox() async throws {
        while true {
            let waiting = try await api.inbox().data.compactMap { photo in
                tracks.first { $0.id == photo.trackId }.map { (photo, $0) }
            }
            // Photos of a track this phone hasn't loaded yet wait for the next sync...
            guard !waiting.isEmpty else { return }

            for (photo, track) in waiting {
                guard let url = photo.downloadUrl else { throw PhotoStoreError.notFound }
                let data = try await EverydayCloudStore().load(url.absoluteString)
                // First, because it fails on anything but a picture: the server has the only good copy...
                try await LocalCache.shared.store(data, photo: photo.id, track: track.id)
                let reference = try await track.storage.store
                    .save(data, photo: photo.id, track: track, day: photo.takenOn, capturedAt: photo.capturedAt)
                let moved = try await api.releaseServerCopy(photo: photo.id, track: track.id, deviceRef: reference)
                replace(moved)
                await align(moved, in: track)
            }
        }
    }

    func rescheduleReminders() async {
        let taken = photos.mapValues { Set($0.map(\.takenOn)) }
        await NotificationScheduler.reschedule(tracks: tracks, takenDays: taken)
    }

    // MARK: Tracks

    /// False when it wasn't saved, so the form keeps what was typed.
    func save(_ track: Track) async -> Bool {
        let done: Void? = await run {
            let saved = tracks.contains(where: { $0.id == track.id })
                ? try await api.updateTrack(track)
                : try await api.createTrack(track)
            if let index = tracks.firstIndex(where: { $0.id == saved.id }) {
                tracks[index] = saved
            } else {
                tracks.append(saved)
                photos[saved.id] = []
            }
            await rescheduleReminders()
        }
        return done != nil
    }

    func delete(_ track: Track) async {
        await run {
            try await api.deleteTrack(track.id)
            await forget(track)
        }
    }

    private func forget(_ track: Track) async {
        tracks.removeAll { $0.id == track.id }
        photos[track.id] = nil
        members[track.id] = nil
        await LocalCache.shared.removeAll(track: track.id)
        await rescheduleReminders()
    }

    // MARK: Recently Deleted

    func loadRecentlyDeleted() async {
        await run { recentlyDeleted = try await api.recentlyDeleted() }
    }

    func restore(_ deleted: DeletedTrack) async {
        await run {
            _ = try await api.restoreTrack(deleted.id)
            await sync()
            recentlyDeleted.tracks.removeAll { $0.id == deleted.id }
        }
    }

    func restore(_ deleted: DeletedPhoto) async {
        await run {
            replace(try await api.restorePhoto(deleted.photo.id, track: deleted.photo.trackId))
            recentlyDeleted.photos.removeAll { $0.id == deleted.id }
        }
    }

    func erase(_ deleted: DeletedTrack) async {
        await run {
            try await api.deleteTrack(deleted.id, permanently: true)
            recentlyDeleted.tracks.removeAll { $0.id == deleted.id }
        }
    }

    func erase(_ deleted: DeletedPhoto) async {
        await run {
            try await api.deletePhoto(deleted.photo.id, track: deleted.photo.trackId, permanently: true)
            recentlyDeleted.photos.removeAll { $0.id == deleted.id }
        }
    }

    func emptyRecentlyDeleted() async {
        await run {
            try await api.emptyRecentlyDeleted()
            recentlyDeleted = RecentlyDeleted()
        }
    }

    // MARK: Sharing

    func loadMembers(of track: Track) async {
        await run { members[track.id] = try await api.members(of: track.id) }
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
        await run { try await api.createInvite(for: track.id, maxUses: maxUses) }
    }

    func accept(_ code: InviteCode) async -> Track? {
        await run {
            let track = try await api.acceptInvite(code)
            await sync()
            return track
        }
    }

    /// Removes someone from a track you own, or takes you off a track you joined.
    func remove(_ member: Member, from track: Track) async {
        guard let membership = member.id else { return }
        await run {
            try await api.removeMember(membership, from: track.id)
            if member.user.id == user?.id {
                await forget(track)
            } else {
                members[track.id]?.removeAll { $0.id == membership }
                await sync()
            }
        }
    }

    /// Shared tracks live on Everyday Cloud. Uploads every photo from the track's current storage,
    /// then switches storage. Running it again resumes: uploaded photos are skipped. Returns how
    /// many photos aren't on this device; unless that is zero, the track stays where it is.
    func moveToCloud(_ track: Track, progress: (Int, Int) -> Void) async -> Int {
        let pending = (photos[track.id] ?? []).filter { !$0.hasBlob }
        var missing = 0
        await run {
            try await ScreenAwake.during {
                for (index, photo) in pending.enumerated() {
                    progress(index, pending.count)
                    if let jpeg = try await fullSizeJPEG(of: photo, in: track) {
                        replace(try await api.uploadBlob(jpeg, photo: photo.id, track: track.id))
                    } else {
                        missing += 1
                    }
                }
            }
            guard missing == 0 else { return }
            var moved = track
            moved.storage = .everydayCloud
            _ = await save(moved)
        }
        return missing
    }

    /// The smaller playback copy stands in only for an original that is gone for good. Any other
    /// failure throws: a network hiccup must not swap an original for a reduced copy.
    private func fullSizeJPEG(of photo: Photo, in track: Track) async throws -> Data? {
        var image: UIImage?
        if let reference = photo.deviceRef {
            do { image = UIImage(data: try await track.storage.store.load(reference)) } catch PhotoStoreError.notFound {}
        }
        if image == nil { image = await LocalCache.shared.image(photo: photo.id, track: track.id) }
        return image?.jpegData(compressionQuality: 0.9)
    }

    // MARK: Photo requests from agents

    private func loadExportRequests() async throws {
        exportRequests = try await api.exportRequests()
        if reviewedRequest == nil,
           let new = exportRequests.first(where: { $0.status == .waitingForApproval && !announcedRequests.contains($0.id) }) {
            announcedRequests.insert(new.id)
            reviewedRequest = new
        }
        // Also picks up what an earlier run left unsent...
        Task { await sendCopies() }
    }

    func approve(_ request: ExportRequest) async {
        await run {
            _ = try await api.approveExport(request.id)
            try await loadExportRequests()
        }
    }

    func decline(_ request: ExportRequest) async {
        await run {
            try await api.declineExport(request.id)
            exportRequests.removeAll { $0.id == request.id }
        }
    }

    /// Sends what every approved request still waits for, one request at a time.
    private func sendCopies() async {
        guard !isSendingCopies else { return }
        isSendingCopies = true
        defer { isSendingCopies = false }

        var tried: Set<UUID> = []
        while let request = exportRequests.first(where: { $0.status == .copying && !tried.contains($0.id) }) {
            tried.insert(request.id)
            await run {
                try await ScreenAwake.during { try await sendCopies(for: request) }
                exportRequests = try await api.exportRequests()
            }
        }
    }

    /// A photo that can't be sent goes to the back of the line, so it never blocks the others. After
    /// a few rounds the rest waits for the next sync.
    private func sendCopies(for request: ExportRequest) async throws {
        guard let track = tracks.first(where: { $0.id == request.trackId }) else { return }
        var waiting = request.waitingPhotoIds
        for pause in [2, 4, 8, 16, 0] {
            var failed: [UUID] = []
            var failure: Error?
            for (position, id) in waiting.enumerated() {
                // Gone from the list: declined on this phone, or signed out...
                guard exportRequests.contains(where: { $0.id == request.id }) else { return }
                guard let photo = photos[track.id]?.first(where: { $0.id == id }) else { continue }
                do {
                    let isSent = try await sendCopy(of: photo, in: track, to: request.id)
                    update(request.id) { if isSent { $0.ready += 1 } else { $0.missing += 1 } }
                } catch let error as APIError where error.isUnauthorized {
                    throw error
                } catch let error as APIError where error.status == 404 {
                    continue // The photo was deleted meanwhile.
                } catch let error as APIError where error.status == 410 {
                    return // The request expired, or was stopped on another phone.
                } catch let error as URLError {
                    failed += waiting[position...]
                    failure = error
                    break
                } catch {
                    failed.append(id)
                    failure = error
                }
            }
            guard let failure else { return }
            if pause == 0 { throw failure }
            waiting = failed
            try await Task.sleep(for: .seconds(pause))
        }
    }

    /// False when the original is gone for good and there is nothing to send.
    private func sendCopy(of photo: Photo, in track: Track, to request: UUID) async throws -> Bool {
        // Drawn again as a plain JPEG: no location or other metadata leaves the phone...
        guard let jpeg = try await loadFrame(photo, in: track)?.jpegData(compressionQuality: 0.85) else {
            try await api.reportMissing(photo.id, in: request)
            return false
        }
        try await api.sendCopy(jpeg, of: photo.id, to: request)
        return true
    }

    private func update(_ request: UUID, _ change: (inout ExportRequest) -> Void) {
        guard let index = exportRequests.firstIndex(where: { $0.id == request }) else { return }
        change(&exportRequests[index])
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

    func hasPhoto(in track: Track, on day: Day) -> Bool {
        photos[track.id]?.contains { $0.takenOn == day } ?? false
    }

    func today(for track: Track) -> Day {
        Day(Date(), in: track.timeZone)
    }

    /// Adds a photo to its day (never replaces one). The full-resolution JPEG goes to the outbox on
    /// disk before anything else, so no failure after this point loses the picture: storing it in the
    /// track's storage and recording it on the server are each retried until they succeed (the
    /// client-generated ID makes retries idempotent). Only a definitive server refusal drops it.
    func capture(_ image: UIImage, for track: Track, source: PhotoSource, capturedAt: Date = Date()) async {
        guard let jpeg = image.jpegData(compressionQuality: 0.9) else { return }
        let day = Day(capturedAt, in: track.timeZone)
        let pending = PendingCapture(id: UUID(), track: track.id, day: day, capturedAt: capturedAt, source: source)
        do {
            try await outbox.add(pending, jpeg: jpeg)
            try await LocalCache.shared.store(jpeg, photo: pending.id, track: track.id)
        } catch {
            lastError = error.localizedDescription
            return
        }
        NotificationScheduler.cancel(track: track.id, day: day)
        await deliver(pending.id, to: track, isNew: true)
        pendingUploads = await outbox.all().count
    }

    private func flushOutbox() async {
        for pending in await outbox.all() {
            if let track = tracks.first(where: { $0.id == pending.track }) {
                await deliver(pending.id, to: track, isNew: false)
            } else if pending.queuedAt < Date().addingTimeInterval(-30 * 86_400) {
                // The track may be in Recently Deleted and come back, so this waits well past that window...
                await outbox.remove(pending.id)
            }
        }
        pendingUploads = await outbox.all().count
    }

    /// One attempt at the remaining steps of a pending capture. Errors are reported only for the
    /// photo just taken; later attempts stay quiet until they succeed or are refused.
    private func deliver(_ id: UUID, to track: Track, isNew: Bool) async {
        // A sync can start while the photo just taken is still on its way: one attempt at a time...
        guard delivering.insert(id).inserted else { return }
        defer { delivering.remove(id) }
        guard var pending = await outbox.capture(id) else { return }
        do {
            let jpeg = try await outbox.jpeg(for: id)
            let isCloud = track.storage == .everydayCloud
            if !isCloud && pending.deviceRef == nil {
                pending.deviceRef = try await track.storage.store
                    .save(jpeg, photo: id, track: track, day: pending.day, capturedAt: pending.capturedAt)
                // Saved before the upload, so a retry never puts a second copy in the person's library...
                try await outbox.update(pending)
            }
            let saved = try await api.createPhoto(
                id: id, track: track.id, takenOn: pending.day, capturedAt: pending.capturedAt,
                source: pending.source, jpeg: isCloud ? jpeg : nil, deviceRef: isCloud ? nil : pending.deviceRef
            )
            await outbox.remove(id)
            replace(saved)
            await align(saved, in: track)
        } catch let error as APIError where error.isUnauthorized {
            forgetSession()
        } catch let error as APIError where PendingCapture.refusedForGood(error.status) {
            await outbox.remove(id)
            lastError = error.localizedDescription
        } catch {
            if isNew && !(error is URLError) {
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

    /// The original goes first: if that is refused (iOS asks before deleting from Photos), the photo
    /// stays on the track.
    func delete(_ photo: Photo, in track: Track) async {
        await run {
            if let reference = photo.deviceRef, track.storage != .everydayCloud {
                try await track.storage.store.delete(reference)
            }
            try await api.deletePhoto(photo.id, track: track.id)
            photos[track.id]?.removeAll { $0.id == photo.id }
            await LocalCache.shared.remove(photo: photo.id, track: track.id)
        }
    }

    /// The playback copy of a photo, or nil if it can't be loaded now.
    func frame(for photo: Photo, in track: Track) async -> UIImage? {
        try? await loadFrame(photo, in: track)
    }

    func thumbnail(for photo: Photo, in track: Track) async -> UIImage? {
        if let ready = await LocalCache.shared.thumbnail(photo: photo.id, track: track.id) { return ready }
        _ = await frame(for: photo, in: track)
        return await LocalCache.shared.thumbnail(photo: photo.id, track: track.id)
    }

    /// Fetched from the track's storage on first use. Nil when the original is gone for good; throws
    /// when it just can't be reached right now, so being offline never makes a photo look lost.
    private func loadFrame(_ photo: Photo, in track: Track) async throws -> UIImage? {
        if let cached = await LocalCache.shared.image(photo: photo.id, track: track.id) { return cached }
        let reference = track.storage == .everydayCloud ? photo.downloadUrl?.absoluteString : photo.deviceRef
        guard let reference else { return nil }
        do {
            let original = try await track.storage.store.load(reference)
            try await LocalCache.shared.store(original, photo: photo.id, track: track.id)
        } catch PhotoStoreError.notFound {
            return nil
        }
        return await LocalCache.shared.image(photo: photo.id, track: track.id)
    }

    private func replace(_ photo: Photo) {
        let others = (photos[photo.trackId] ?? []).filter { $0.id != photo.id }
        photos[photo.trackId] = Playback.ordered(others + [photo])
    }

    // MARK: Plumbing

    /// Nil when it failed; the error is then on screen, unless the person cancelled.
    @discardableResult
    func run<T>(_ work: () async throws -> T) async -> T? {
        do {
            return try await work()
        } catch let error as APIError where error.isUnauthorized {
            forgetSession()
        } catch is CancellationError {
        } catch {
            lastError = error.localizedDescription
        }
        return nil
    }
}
