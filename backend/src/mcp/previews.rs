use std::io::Cursor;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use laravel::storage;
use laravel::task;
use tokio::sync::Semaphore;

const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;

/// A 48-megapixel original needs ~150 MB once decoded, so only two are open at a time...
static DECODERS: Semaphore = Semaphore::const_new(2);

/// A small upright JPEG in base64, at most `budget` bytes before encoding. `None` when the format
/// can't be decoded here (HEIC) or it would take too much memory.
pub async fn preview(path: &str, budget: usize) -> laravel::Result<Option<String>> {
    let permit = DECODERS.acquire().await?;
    let bytes = storage::get_with_limit(path, MAX_FILE_BYTES).await?;
    let preview = task::spawn_blocking(move || {
        // Decoding carries on when the client hangs up, so it holds the permit itself...
        let _permit = permit;
        shrink(bytes.as_ref(), budget)
    });
    Ok(preview.await?)
}

fn shrink(bytes: &[u8], budget: usize) -> Option<String> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    // The limits above cover the decoder's own buffers, not the picture it is about to fill...
    limits.reserve(decoder.total_bytes()).ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture = picture.resize(
        1024.min(picture.width()),
        1024.min(picture.height()),
        FilterType::Triangle,
    );
    picture.apply_orientation(orientation);

    let sizes = [(1024, 78), (768, 74), (640, 70), (512, 66), (384, 60), (256, 50)];
    sizes.into_iter().find_map(|(edge, quality)| {
        let bound = edge.min(picture.width().max(picture.height()));
        let mut jpeg = Vec::new();
        picture
            .resize(bound, bound, FilterType::Triangle)
            .to_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, quality))
            .ok()?;
        (jpeg.len() <= budget || edge == 256).then(|| BASE64_STANDARD.encode(jpeg))
    })
}
