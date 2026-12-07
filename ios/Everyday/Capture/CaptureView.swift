import EverydayKit
import SwiftUI

/// Camera with the track's guides and an onion skin of the most recent frame, so today's photo
/// lines up with yesterday's before alignment even has to fix it.
struct CaptureView: View {
    let track: Track
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @StateObject private var camera = CameraController()

    @State private var showGuides = true
    @State private var ghostOpacity = 0.35
    @State private var ghost: UIImage?
    @State private var captured: UIImage?
    @State private var isSaving = false

    var body: some View {
        VStack(spacing: 16) {
            ZStack {
                if let captured {
                    Image(uiImage: captured).resizable().scaledToFill()
                } else {
                    CameraPreview(session: camera.session)
                    if let ghost {
                        Image(uiImage: ghost).resizable().scaledToFill().opacity(ghostOpacity)
                    }
                }
                if showGuides { GuidesOverlay(guides: track.guides) }
            }
            .aspectRatio(3 / 4, contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: 16))

            if captured == nil {
                HStack {
                    Image(systemName: "square.on.square.dashed")
                    Slider(value: $ghostOpacity, in: 0...0.8)
                        .disabled(ghost == nil)
                    Toggle(isOn: $showGuides) { Image(systemName: "grid") }
                        .toggleStyle(.button)
                }
                .padding(.horizontal)

                HStack(spacing: 48) {
                    Button { dismiss() } label: { Image(systemName: "xmark").font(.title2) }
                    Button {
                        Task { captured = await camera.capture() }
                    } label: {
                        Circle().strokeBorder(.primary, lineWidth: 4).frame(width: 72, height: 72)
                    }
                    Button { camera.flip() } label: { Image(systemName: "arrow.triangle.2.circlepath.camera").font(.title2) }
                }
            } else {
                HStack(spacing: 24) {
                    Button("Retake") { captured = nil }
                        .buttonStyle(.bordered)
                    Button(isSaving ? "Saving…" : "Use photo") { save() }
                        .buttonStyle(.borderedProminent)
                        .disabled(isSaving)
                }
            }
        }
        .padding()
        .task {
            await camera.start()
            if let last = model.photos[track.id]?.last {
                ghost = await model.frame(for: last, in: track)
            }
        }
        .onDisappear { camera.stop() }
    }

    private func save() {
        guard let captured else { return }
        isSaving = true
        Task {
            await model.capture(captured, for: track, on: model.today(for: track), source: .camera)
            isSaving = false
            dismiss()
        }
    }
}
