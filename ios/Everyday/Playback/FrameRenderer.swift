import EverydayKit
import UIKit

/// Draws one frame onto a fixed canvas, warped so the eyes sit on the track's guides. Used by both
/// the live player and the video exporter, so what you see is what you export.
enum FrameRenderer {
    static func render(
        _ image: UIImage, alignment: Alignment?, track: Track, canvas: CGSize, aligned: Bool, caption: String?
    ) -> UIImage {
        let source = (width: Double(image.size.width), height: Double(image.size.height))
        let target = (width: Double(canvas.width), height: Double(canvas.height))
        let similarity = aligned && alignment.map(AlignmentMath.isPlausible) == true
            ? AlignmentMath.transform(for: alignment!, source: source, canvas: target, guides: track.guides, subject: track.subject)
            : AlignmentMath.fit(source: source, canvas: target)

        let format = UIGraphicsImageRendererFormat.default()
        format.scale = 1
        return UIGraphicsImageRenderer(size: canvas, format: format).image { context in
            UIColor.black.setFill()
            context.fill(CGRect(origin: .zero, size: canvas))
            context.cgContext.saveGState()
            context.cgContext.concatenate(CGAffineTransform(
                a: similarity.a, b: similarity.b, c: -similarity.b, d: similarity.a,
                tx: similarity.tx, ty: similarity.ty
            ))
            image.draw(at: .zero)
            context.cgContext.restoreGState()
            if let caption { draw(caption, on: canvas) }
        }
    }

    private static func draw(_ caption: String, on canvas: CGSize) {
        let size = canvas.height / 32
        let text = NSAttributedString(string: caption, attributes: [
            .font: UIFont.systemFont(ofSize: size, weight: .semibold),
            .foregroundColor: UIColor.white,
            // Negative: fills the letters as well as outlining them...
            .strokeColor: UIColor.black,
            .strokeWidth: -4,
        ])
        let width = text.size().width
        text.draw(at: CGPoint(x: (canvas.width - width) / 2, y: canvas.height * 17 / 18 - size))
    }
}
