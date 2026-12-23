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
/// can't be decoded here (HEIC).
pub async fn preview(path: &str, budget: usize) -> laravel::Result<Option<String>> {
    let _permit = DECODERS.acquire().await?;
    let bytes = storage::get_with_limit(path, MAX_FILE_BYTES).await?;
    Ok(task::spawn_blocking(move || shrink(bytes.as_ref(), budget)).await?)
}

fn shrink(bytes: &[u8], budget: usize) -> Option<String> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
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
        let resized = if picture.width().max(picture.height()) > edge {
            picture.resize(edge, edge, FilterType::Triangle)
        } else {
            picture.clone()
        };
        let mut jpeg = Vec::new();
        resized
            .to_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, quality))
            .ok()?;
        (jpeg.len() <= budget || edge == 256).then(|| BASE64_STANDARD.encode(jpeg))
    })
}
