import EverydayKit
import Photos
import PhotosUI
import SwiftUI

struct TrackDetailView: View {
    let track: Track
    @Environment(AppModel.self) private var model
    @State private var capturing = false
    @State private var editing = false
    @State private var importing: [PhotosPickerItem] = []

    private var photos: [Photo] { model.photos[track.id] ?? [] }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HStack(spacing: 12) {
                    Button { capturing = true } label: {
                        Label(model.photo(in: track, on: model.today(for: track)) == nil ? "Take today's photo" : "Retake today",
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

                Text("\(photos.count) days · since \(photos.first?.takenOn.description ?? "today")")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)

                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 2), count: 4), spacing: 2) {
                    ForEach(photos.reversed()) { photo in
                        Thumbnail(photo: photo, track: track)
                            .contextMenu {
                                Button("Delete", role: .destructive) { Task { await model.delete(photo, in: track) } }
                            }
                    }
                }
            }
            .padding()
        }
        .navigationTitle(track.name)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                PhotosPicker(selection: $importing, maxSelectionCount: 500, matching: .images, photoLibrary: .shared()) {
                    Image(systemName: "square.and.arrow.down")
                }
                Button { editing = true } label: { Image(systemName: "slider.horizontal.3") }
            }
        }
        .fullScreenCover(isPresented: $capturing) { CaptureView(track: track) }
        .sheet(isPresented: $editing) { TrackEditorView(track: track) }
        .onChange(of: importing) { _, items in
            guard !items.isEmpty else { return }
            Task {
                await LibraryImporter.import(items, into: track, model: model)
                importing = []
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
            .task { image = await model.frame(for: photo, in: track) }
    }
}

/// Backfills days from the user's library, dated by each asset's capture date in the track's zone.
/// Days that already have a photo are skipped rather than overwritten.
enum LibraryImporter {
    @MainActor
    static func `import`(_ items: [PhotosPickerItem], into track: Track, model: AppModel) async {
        var taken = Set((model.photos[track.id] ?? []).map(\.takenOn))
        for item in items {
            guard let identifier = item.itemIdentifier,
                  let asset = PHAsset.fetchAssets(withLocalIdentifiers: [identifier], options: nil).firstObject,
                  let created = asset.creationDate
            else { continue }
            let day = Day(created, in: track.timeZone)
            guard !taken.contains(day),
                  let data = try? await item.loadTransferable(type: Data.self),
                  let image = UIImage(data: data)
            else { continue }

            await model.capture(image, for: track, on: day, source: .library, capturedAt: created)
            taken.insert(day)
        }
    }
}
