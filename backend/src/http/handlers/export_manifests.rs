use laravel::db;
use laravel::prelude::*;
use laravel::storage;
use laravel::time::{Timestamp, civil::Date};
use serde::Serialize;

use crate::exports;
use crate::http::handlers::tracks::authorize;
use crate::models::{Alignment, Export, ExportStatus, Guides, Subject, Track, User};

/// Everything needed to rebuild the timelapse: the pictures in order, where the face is in each,
/// and where the track wants it on screen. `docs/make-video.py` turns this into an MP4.
#[derive(Serialize)]
pub struct Manifest {
    pub track: ManifestTrack,
    pub status: ExportStatus,
    pub frames: Vec<Frame>,
    /// Pictures the phone could not find, or has not sent yet.
    pub missing: i64,
    pub waiting: i64,
    pub expires_at: Timestamp,
}

#[derive(Serialize)]
pub struct ManifestTrack {
    pub name: String,
    pub subject: Subject,
    pub guides: Guides,
}

#[derive(Serialize)]
pub struct Frame {
    /// Numbered in playback order, so a plain directory listing is already the video's order.
    pub file: String,
    pub url: String,
    pub taken_on: Date,
    pub captured_at: Timestamp,
    pub alignment: Option<Alignment>,
    pub note: Option<String>,
}

#[derive(db::FromRow)]
struct Picture {
    path: String,
    taken_on: Date,
    captured_at: Timestamp,
    alignment: Option<Alignment>,
    note: Option<String>,
}

/// Reached through a signed link, so a script can use it without holding the API key. The link
/// stops working when the export expires, is declined, or its API key is revoked.
pub async fn show(export: Export) -> laravel::Result<Json<Manifest>> {
    laravel::abort_unless(export.is_open(), 410)?;
    let user = User::find_or_fail(export.user_id).await?;
    let track = Track::find_or_fail(export.track_id).await?;
    authorize(&user, &track).await?;

    let pictures = db::query!(
        "SELECT COALESCE(photos.blob_path, export_photos.path) AS path,
                photos.taken_on, photos.captured_at, photos.alignment, photos.note
         FROM export_photos JOIN photos ON photos.id = export_photos.photo_id
         WHERE export_photos.export_id = {export.id} AND photos.deleted_at IS NULL
           AND COALESCE(photos.blob_path, export_photos.path) IS NOT NULL
         ORDER BY photos.taken_on, photos.captured_at, photos.id"
    )
    .select_as::<Picture>()
    .await?;

    let mut frames = Vec::with_capacity(pictures.len());
    for (index, picture) in pictures.into_iter().enumerate() {
        let extension = picture.path.rsplit_once('.').map_or("jpg", |(_, extension)| extension);
        frames.push(Frame {
            file: format!("{:05}_{}.{extension}", index + 1, picture.taken_on),
            url: storage::temporary_url(&picture.path, 1.hours()).await?,
            taken_on: picture.taken_on,
            captured_at: picture.captured_at,
            alignment: picture.alignment,
            note: picture.note,
        });
    }

    let progress = exports::progress(&export).await?;
    Ok(Json(Manifest {
        track: ManifestTrack {
            name: track.name,
            subject: track.subject,
            guides: track.guides,
        },
        status: exports::status(&export, &progress),
        frames,
        missing: progress.missing,
        waiting: progress.waiting,
        expires_at: export.expires_at,
    }))
}
