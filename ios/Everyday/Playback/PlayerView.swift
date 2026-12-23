import EverydayKit
import SwiftUI

struct PlayerView: View {
    let track: Track
    @Environment(AppModel.self) private var model

    @State private var index = 0
    @State private var current: UIImage?
    @State private var fps = 12
    @State private var isPlaying = false
    @State private var aligned = true
    @State private var mode = PlaybackMode.everyPhoto
    @State private var video: URL?
    @State private var videoProgress: Double?
    @State private var frames = FrameCache()

    /// Live preview renders small; the video renders full size, one frame at a time.
    private let previewCanvas = CGSize(width: 540, height: 720)
    private let videoCanvas = CGSize(width: 1080, height: 1440)

    private var all: [Photo] { model.photos[track.id] ?? [] }
    private var photos: [Photo] { Playback.frames(all, mode: mode) }
    private var hasSeveralPerDay: Bool { Playback.dayCount(all) < all.count }
    private var look: Look { Look(fps: fps, aligned: aligned, mode: mode) }

    var body: some View {
        VStack(spacing: 16) {
            ZStack(alignment: .bottomLeading) {
                Color.black
                if let current {
                    Image(uiImage: current).resizable().scaledToFit()
                }
                if photos.indices.contains(index) {
                    Text(label(for: photos[index]))
                        .font(.caption.monospacedDigit())
                        .padding(6)
                        .background(.ultraThinMaterial, in: Capsule())
                        .padding(8)
                }
            }
            .aspectRatio(3 / 4, contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: 16))

            HStack(spacing: 16) {
                Button { isPlaying.toggle() } label: {
                    Image(systemName: isPlaying ? "pause.fill" : "play.fill").font(.title)
                }
                .accessibilityLabel(isPlaying ? "Pause" : "Play")
                .disabled(photos.isEmpty)
                if photos.count > 1 {
                    Slider(
                        value: Binding(get: { Double(index) }, set: { index = Int($0) }),
                        in: 0...Double(photos.count - 1)
                    )
                    .accessibilityLabel("Position")
                }
            }

            Picker("Speed", selection: $fps) {
                Text("Slow").tag(6)
                Text("Normal").tag(12)
                Text("Fast").tag(30)
            }
            .pickerStyle(.segmented)

            if hasSeveralPerDay {
                Picker("Frames", selection: $mode) {
                    Text("Every photo").tag(PlaybackMode.everyPhoto)
                    Text("One per day").tag(PlaybackMode.onePerDay)
                }
                .pickerStyle(.segmented)
            }

            Toggle("Line up faces", isOn: $aligned)

            if let videoProgress {
                ProgressView(value: videoProgress) { Text("Making the video… Keep Everyday open.") }
            } else if let video {
                ShareLink("Share video", item: video).buttonStyle(.borderedProminent)
            } else {
                Button("Make a video") { makeVideo() }
                    .buttonStyle(.borderedProminent)
                    .disabled(photos.isEmpty)
            }
        }
        .padding()
        .navigationTitle(track.name)
        .task(id: Position(index: index, look: look)) { await show(index) }
        .task(id: isPlaying) { await play() }
        .onChange(of: mode) { index = 0 }
        .onChange(of: look) { video = nil }
    }

    private func label(for photo: Photo) -> String {
        guard hasSeveralPerDay, mode == .everyPhoto else { return photo.takenOn.text }
        return "\(photo.takenOn.text), \(photo.capturedAt.formatted(date: .omitted, time: .shortened))"
    }

    private func show(_ index: Int) async {
        let photos = self.photos
        guard photos.indices.contains(index) else { return }
        current = await preview(photos[index])
        // Warm the next few frames so playback doesn't stall on storage round-trips...
        for photo in photos[index...].dropFirst().prefix(5) { _ = await preview(photo) }
    }

    private func preview(_ photo: Photo) async -> UIImage? {
        let key = "\(photo.id) \(aligned)"
        if let hit = frames.image(for: key) { return hit }
        guard let image = await render(photo, canvas: previewCanvas, aligned: aligned) else { return nil }
        frames.store(image, for: key)
        return image
    }

    private func render(_ photo: Photo, canvas: CGSize, aligned: Bool) async -> UIImage? {
        guard let source = await model.frame(for: photo, in: track) else { return nil }
        return FrameRenderer.render(source, alignment: photo.alignment, track: track, canvas: canvas, aligned: aligned)
    }

    private func play() async {
        while isPlaying, !photos.isEmpty {
            try? await Task.sleep(for: .seconds(1 / Double(fps)))
            index = (index + 1) % photos.count
        }
    }

    /// Works on the photos and settings of the moment it starts: both can change before it ends.
    private func makeVideo() {
        let (photos, look) = (self.photos, self.look)
        isPlaying = false
        videoProgress = 0
        Task {
            let made = await model.run {
                try await ScreenAwake.during {
                    try await VideoExporter.export(count: photos.count, size: videoCanvas, fps: Int32(look.fps)) { index in
                        videoProgress = Double(index) / Double(photos.count)
                        return await render(photos[index], canvas: videoCanvas, aligned: look.aligned)
                    }
                }
            }
            videoProgress = nil
            if look == self.look { video = made }
        }
    }
}

/// What the person chose: changing any of it makes the finished video outdated.
private struct Look: Equatable {
    let fps: Int
    let aligned: Bool
    let mode: PlaybackMode
}

private struct Position: Equatable {
    let index: Int
    let look: Look
}

/// Bounded: NSCache evicts under memory pressure, and never holds more than 150 preview frames.
private final class FrameCache {
    private let cache: NSCache<NSString, UIImage> = {
        let cache = NSCache<NSString, UIImage>()
        cache.countLimit = 150
        return cache
    }()

    func image(for key: String) -> UIImage? { cache.object(forKey: key as NSString) }
    func store(_ image: UIImage, for key: String) { cache.setObject(image, forKey: key as NSString) }
}
