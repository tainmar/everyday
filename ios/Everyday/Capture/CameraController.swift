import AVFoundation
import SwiftUI
import UIKit

final class CameraController: NSObject, ObservableObject, AVCapturePhotoCaptureDelegate, @unchecked Sendable {
    let session = AVCaptureSession()
    @Published private(set) var position: AVCaptureDevice.Position = .front
    @Published private(set) var isAuthorized = false
    /// The person said no (or a parent/MDM did): the view offers a way to Settings instead of a black box.
    @Published private(set) var accessDenied = false
    @Published private(set) var isCapturing = false

    private let output = AVCapturePhotoOutput()
    private let queue = DispatchQueue(label: "land.procrastination.everyday.camera")
    private var continuation: CheckedContinuation<UIImage?, Never>?

    @MainActor
    func start() async {
        isAuthorized = await AVCaptureDevice.requestAccess(for: .video)
        accessDenied = !isAuthorized
        guard isAuthorized else { return }
        queue.async { [self] in
            configure(position: position)
            session.startRunning()
        }
    }

    func stop() {
        queue.async { [self] in session.stopRunning() }
    }

    func flip() {
        let next: AVCaptureDevice.Position = position == .front ? .back : .front
        position = next
        queue.async { [self] in configure(position: next) }
    }

    /// Nil when there is nothing to capture from (no permission, camera still starting, or a
    /// capture already in flight): `capturePhoto` raises an Objective-C exception in those cases.
    @MainActor
    func capture() async -> UIImage? {
        guard isAuthorized, continuation == nil else { return nil }
        isCapturing = true
        defer { isCapturing = false }
        return await withCheckedContinuation { continuation in
            self.continuation = continuation
            queue.async { [self] in
                guard session.isRunning,
                      let connection = output.connection(with: .video),
                      connection.isEnabled, connection.isActive
                else {
                    DispatchQueue.main.async { self.finish(with: nil) }
                    return
                }
                let settings = AVCapturePhotoSettings(format: [AVVideoCodecKey: AVVideoCodecType.jpeg])
                settings.photoQualityPrioritization = .quality
                output.capturePhoto(with: settings, delegate: self)
            }
        }
    }

    func photoOutput(_ output: AVCapturePhotoOutput, didFinishProcessingPhoto photo: AVCapturePhoto, error: Error?) {
        let image = error == nil ? photo.fileDataRepresentation().flatMap(UIImage.init(data:)) : nil
        DispatchQueue.main.async { self.finish(with: image) }
    }

    @MainActor
    private func finish(with image: UIImage?) {
        continuation?.resume(returning: image)
        continuation = nil
    }

    private func configure(position: AVCaptureDevice.Position) {
        session.beginConfiguration()
        defer { session.commitConfiguration() }

        session.sessionPreset = .photo
        session.inputs.forEach(session.removeInput)
        guard let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: position),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input)
        else { return }
        session.addInput(input)

        if !session.outputs.contains(output), session.canAddOutput(output) {
            session.addOutput(output)
            output.maxPhotoQualityPrioritization = .quality
        }
        if let connection = output.connection(with: .video) {
            if connection.isVideoRotationAngleSupported(90) { connection.videoRotationAngle = 90 }
            // Keep saved selfies mirrored like the preview: people recognize their mirror face. Setting
            // isVideoMirrored while automatic mirroring is on raises an exception, so turn it off first...
            if connection.isVideoMirroringSupported {
                connection.automaticallyAdjustsVideoMirroring = false
                connection.isVideoMirrored = position == .front
            }
        }
    }
}

struct CameraPreview: UIViewRepresentable {
    let session: AVCaptureSession

    func makeUIView(context: Context) -> PreviewView {
        let view = PreviewView()
        view.previewLayer.session = session
        view.previewLayer.videoGravity = .resizeAspectFill
        return view
    }

    func updateUIView(_ uiView: PreviewView, context: Context) {}

    final class PreviewView: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var previewLayer: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
    }
}
