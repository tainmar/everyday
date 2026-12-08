import EverydayKit
import SwiftUI

struct PlayerView: View {
    let track: Track
    @Environment(AppModel.self) private var model

    @State private var index = 0
    @State private var current: UIImage?
    @State private var fps = 12.0
    @State private var isPlaying = false
    @State private var aligned = true
    @State private var exportURL: URL?
    @State private var exportProgress: Double?
    @State private var frames = FrameCache()
    @State private var mode = PlaybackMode.everyPhoto

    /// Live preview renders small; export renders full size, one frame at a time.
    private let previewCanvas = CGSize(width: 540, height: 720)
    private let exportCanvas = CGSize(width: 1080, height: 1440)

    private var all: [Photo] { model.photos[track.id] ?? [] }
    private var photos: [Photo] { Playback.frames(all, mode: mode) }
    private var hasSeveralPerDay: Bool { Playback.dayCount(all) < all.count }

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

            if photos.count > 1 {
                Slider(
                    value: Binding(get: { Double(index) }, set: { index = Int($0) }),
                    in: 0...Double(photos.count - 1)
                )
            }

            HStack {
                Button { isPlaying.toggle() } label: {
                    Image(systemName: isPlaying ? "pause.fill" : "play.fill").font(.title)
                }
                .disabled(photos.isEmpty)
                Spacer()
                Text("\(Int(fps)) fps").monospacedDigit()
                Stepper("", value: $fps, in: 2...60, step: 2).labelsHidden()
            }

            if hasSeveralPerDay {
                Picker("Frames", selection: $mode) {
                    Text("Every photo").tag(PlaybackMode.everyPhoto)
                    Text("One per day").tag(PlaybackMode.onePerDay)
                }
                .pickerStyle(.segmented)
            }

            Toggle("Align faces", isOn: $aligned)

            HStack {
                if let exportProgress {
                    ProgressView(value: exportProgress) { Text("Exporting…") }
                } else {
                    Button("Export video") { export() }.disabled(photos.isEmpty)
                }
                if let exportURL { ShareLink(item: exportURL) }
            }
        }
        .padding()
        .navigationTitle(track.name)
        .task(id: FrameKey(index: index, aligned: aligned, mode: mode)) { await show(index) }
        .task(id: isPlaying) { await play() }
        .onChange(of: aligned) { _, _ in frames = FrameCache() }
        .onChange(of: mode) { _, _ in
            frames = FrameCache()
            index = 0
        }
    }

    private func label(for photo: Photo) -> String {
        guard hasSeveralPerDay, mode == .everyPhoto else { return photo.takenOn.description }
        return "\(photo.takenOn) \(photo.capturedAt.formatted(date: .omitted, time: .shortened))"
    }

    private func show(_ index: Int) async {
        guard photos.indices.contains(index) else { return }
        current = await render(index, canvas: previewCanvas, cache: true)
        // Warm the next few frames so playback doesn't stall on storage round-trips...
        for next in (index + 1)..<min(index + 6, photos.count) where frames.image(for: next) == nil {
            _ = await render(next, canvas: previewCanvas, cache: true)
        }
    }

    private func render(_ index: Int, canvas: CGSize, cache: Bool) async -> UIImage? {
        if cache, let hit = frames.image(for: index) { return hit }
        let photo = photos[index]
        guard let source = await model.frame(for: photo, in: track) else { return nil }
        let image = FrameRenderer.render(source, alignment: photo.alignment, track: track, canvas: canvas, aligned: aligned)
        if cache { frames.store(image, for: index) }
        return image
    }

    private func play() async {
        while isPlaying, !photos.isEmpty {
            try? await Task.sleep(for: .seconds(1 / fps))
            index = (index + 1) % photos.count
        }
    }

    private func export() {
        exportProgress = 0
        let count = photos.count
        Task {
            exportURL = try? await VideoExporter.export(count: count, size: exportCanvas, fps: Int32(fps)) { index in
                exportProgress = Double(index) / Double(count)
                return await render(index, canvas: exportCanvas, cache: false)
            }
            exportProgress = nil
        }
    }
}

private struct FrameKey: Equatable {
    let index: Int
    let aligned: Bool
    let mode: PlaybackMode
}

/// Bounded: NSCache evicts under memory pressure, and the cost limit caps it at ~150 preview frames.
final class FrameCache {
    private let cache: NSCache<NSNumber, UIImage> = {
        let cache = NSCache<NSNumber, UIImage>()
        cache.countLimit = 150
        return cache
    }()

    func image(for index: Int) -> UIImage? { cache.object(forKey: NSNumber(value: index)) }
    func store(_ image: UIImage, for index: Int) { cache.setObject(image, forKey: NSNumber(value: index)) }
}
