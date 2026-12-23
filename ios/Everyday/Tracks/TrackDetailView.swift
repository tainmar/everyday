import EverydayKit
import ImageIO
import Photos
import PhotosUI
import SwiftUI

struct TrackDetailView: View {
    let track: Track
    @Environment(AppModel.self) private var model
    @State private var capturing = false
    @State private var editing = false
    @State private var sharing = false
    @State private var picking = false
    @State private var picked: [PhotosPickerItem] = []
    @State private var adding: (done: Int, total: Int)?
    @State private var deleting: Photo?

    private var photos: [Photo] { model.photos[track.id] ?? [] }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HStack(spacing: 12) {
                    Button { capturing = true } label: {
                        Label(model.hasPhoto(in: track, on: model.today(for: track)) ? "Take another" : "Take today's photo",
                              systemImage: "camera.fill")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)

                    NavigationLink { PlayerView(track: track) } label: {
                        Label("Play", systemImage: "play.fill").frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                    .disabled(photos.isEmpty)
                }

                if let adding {
                    ProgressView(value: Double(adding.done), total: Double(adding.total)) {
                        Text("Adding \(adding.done) of \(adding.total)…")
                    }
                }

                if let first = photos.first {
                    Text("^[\(photos.count) photo](inflect: true) since \(first.takenOn.text)")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }

                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 2), count: 4), spacing: 2) {
                    ForEach(photos.reversed()) { photo in
                        Thumbnail(photo: photo, track: track)
                            .contextMenu {
                                if let uploader = model.uploaderName(of: photo, in: track) {
                                    Text("Added by \(uploader)")
                                }
                                if model.canDelete(photo, in: track) {
                                    Button("Delete", role: .destructive) { deleting = photo }
                                }
                            }
                    }
                }
            }
            .padding()
        }
        .navigationTitle(track.name)
        .toolbar {
            Menu("More", systemImage: "ellipsis.circle") {
                Button("Share with family", systemImage: "person.badge.plus") { sharing = true }
                Button("Add photos from library", systemImage: "photo.on.rectangle") { picking = true }
                    .disabled(adding != nil)
                Button("Edit track", systemImage: "slider.horizontal.3") { editing = true }
            }
        }
        .fullScreenCover(isPresented: $capturing) { CaptureView(track: track) }
        .sheet(isPresented: $editing) { TrackEditorView(track: track) }
        .sheet(isPresented: $sharing) { ShareTrackView(track: track) }
        .photosPicker(isPresented: $picking, selection: $picked, maxSelectionCount: 500, matching: .images, photoLibrary: .shared())
        .confirmationDialog("Delete this photo?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
                            presenting: deleting) { photo in
            Button("Delete photo", role: .destructive) { Task { await model.delete(photo, in: track) } }
        } message: { _ in
            Text(track.storage == .everydayCloud
                 ? "You can restore it from Settings › Recently deleted for 7 days."
                 : "It is also deleted from where this track keeps its photos. Everyday can't bring it back.")
        }
        .task(id: track.membersCount) {
            if track.isShared { await model.loadMembers(of: track) }
        }
        .onChange(of: picked) { _, items in
            guard !items.isEmpty else { return }
            picked = []
            Task {
                await LibraryImporter.add(items, to: track, model: model) { done in adding = (done, items.count) }
                adding = nil
            }
        }
    }
}

private struct Thumbnail: View {
    let photo: Photo
    let track: Track
    @Environment(AppModel.self) private var model
    @State private var image: UIImage?

    var body: some View {
        Color.secondary.opacity(0.15)
            .aspectRatio(3 / 4, contentMode: .fit)
            .overlay {
                if let image { Image(uiImage: image).resizable().scaledToFill() }
            }
            .clipped()
            .task { image = await model.thumbnail(for: photo, in: track) }
            // The grid keeps the state of cells it scrolled past...
            .onDisappear { image = nil }
    }
}

/// Backfills from the user's library, dated by when each photo was taken, in the track's zone. Every
/// picked photo is added, even several from one day; only re-picking the exact same shot
/// (same capture instant) is skipped.
enum LibraryImporter {
    @MainActor
    static func add(_ items: [PhotosPickerItem], to track: Track, model: AppModel, progress: (Int) -> Void) async {
        // The picker works without this, but then PhotoKit won't say when a photo was taken...
        _ = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        var taken = Set((model.photos[track.id] ?? []).map { $0.capturedAt.timeIntervalSince1970.rounded() })
        var skipped = 0

        await ScreenAwake.during {
            for (index, item) in items.enumerated() {
                progress(index)
                let known = libraryDate(of: item)
                if let known, taken.contains(known.timeIntervalSince1970.rounded()) { continue }
                guard let data = try? await item.loadTransferable(type: Data.self),
                      let image = UIImage(data: data),
                      let date = known ?? exifDate(in: data, timeZone: track.timeZone)
                else {
                    skipped += 1
                    continue
                }
                guard taken.insert(date.timeIntervalSince1970.rounded()).inserted else { continue }
                await model.capture(image, for: track, source: .library, capturedAt: date)
            }
        }
        if skipped > 0 {
            model.lastError = "\(skipped) of \(items.count) photos were not added: they couldn't be opened, or don't say when they were taken."
        }
    }

    private static func libraryDate(of item: PhotosPickerItem) -> Date? {
        item.itemIdentifier.flatMap { PHAsset.fetchAssets(withLocalIdentifiers: [$0], options: nil).firstObject?.creationDate }
    }

    private static func exifDate(in data: Data, timeZone: TimeZone) -> Date? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let exif = properties[kCGImagePropertyExifDictionary] as? [CFString: Any],
              let taken = exif[kCGImagePropertyExifDateTimeOriginal] as? String
        else { return nil }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = timeZone
        formatter.dateFormat = "yyyy:MM:dd HH:mm:ss"
        return formatter.date(from: taken)
    }
}
