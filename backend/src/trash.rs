//! Recently Deleted. Deleting is a soft delete: the track and photo rows stay in the database for
//! good, hidden everywhere. The stored images are erased 7 days later (or at once when the person
//! asks), together with the personal details on the rows: notes, face landmarks, device
//! references and the track's name (often a child's). From then on nothing can be restored.
//!
//! Device-storage photos skip the wait: the app removes the original from Photos/iCloud/Drive
//! at the same moment, so there is nothing left to bring back.

use laravel::cache;
use laravel::model::update;
use laravel::prelude::*;
use laravel::storage;
use laravel::time::Timestamp;

use crate::exports;
use crate::models::{Alignment, Photo, Track};

pub const RETENTION_DAYS: i64 = 7;

/// What a purged track is called from then on: the row stays, the name it was given does not.
pub const PURGED_TRACK_NAME: &str = "Deleted track";

pub fn purges_at(deleted_at: Timestamp) -> Timestamp {
    deleted_at.plus(RETENTION_DAYS.days())
}

pub async fn trash_track(track: &mut Track) -> laravel::Result<()> {
    if track.deleted_at.is_none() {
        update!(track {
            deleted_at: Some(laravel::now().timestamp())
        })
        .await?;
    }
    Ok(())
}

pub async fn trash_photo(photo: &mut Photo) -> laravel::Result<()> {
    if photo.deleted_at.is_none() {
        update!(photo {
            deleted_at: Some(laravel::now().timestamp())
        })
        .await?;
    }
    Ok(())
}

/// Only while the images still exist.
pub fn restorable_track(track: &Track) -> bool {
    track.files_purged_at.is_none()
}

pub fn restorable_photo(photo: &Photo) -> bool {
    photo.files_purged_at.is_none()
}

pub async fn restore_track(track: &mut Track) -> laravel::Result<()> {
    update!(track {
        deleted_at: None::<Timestamp>
    })
    .await
}

pub async fn restore_photo(photo: &mut Photo) -> laravel::Result<()> {
    update!(photo {
        deleted_at: None::<Timestamp>
    })
    .await
}

/// Soft-deletes the track if it isn't already, then erases every image stored for it. Images
/// first, then the marks: a failure leaves the track to retry, never a mark over a live image.
pub async fn purge_track(mut track: Track) -> laravel::Result<()> {
    trash_track(&mut track).await?;
    storage::delete_directory(&track.blob_directory()).await?;
    exports::erase_copies_of_track(&track).await?;

    let now = laravel::now().timestamp();
    track
        .photos()
        .update()
        .blob_path(None::<String>)
        .device_ref(None::<String>)
        .alignment(None::<Alignment>)
        .note(None::<String>)
        .files_purged_at(Some(now))
        .await?;
    update!(track {
        name: PURGED_TRACK_NAME.to_owned(),
        files_purged_at: Some(now)
    })
    .await
}

pub async fn purge_photo(mut photo: Photo) -> laravel::Result<()> {
    trash_photo(&mut photo).await?;
    if let Some(path) = &photo.blob_path {
        storage::delete(path).await?;
    }
    exports::erase_copies_of_photo(&photo).await?;
    update!(photo {
        blob_path: None::<String>,
        device_ref: None::<String>,
        alignment: None::<Alignment>,
        note: None::<String>,
        files_purged_at: Some(laravel::now().timestamp())
    })
    .await
}

/// Runs hourly inside the web server (see `app.rs`). One replica at a time; the others skip.
pub async fn purge_expired() -> laravel::Result<()> {
    cache::lock("purge-trash", 50.minutes())?
        .get(async || purge_expired_now().await)
        .await?;
    Ok(())
}

/// One item that can't be erased (a storage hiccup, a bad path) must not block everyone else's
/// erasure, hour after hour: it is reported and retried on the next run.
async fn purge_expired_now() -> laravel::Result<()> {
    let cutoff = laravel::now().timestamp().minus(RETENTION_DAYS.days());
    let (mut purged, mut failed) = (0_u32, 0_u32);

    let tracks = Track::query()
        .filter(Track::deleted_at.lt(cutoff) & Track::files_purged_at.is_null())
        .limit(200)
        .get()
        .await?;
    for track in tracks {
        let id = track.id;
        match purge_track(track).await {
            Ok(()) => purged += 1,
            Err(error) => {
                failed += 1;
                tracing::error!(%error, track_id = %id, "could not purge a deleted track");
            }
        }
    }
    let photos = Photo::query()
        .filter(Photo::deleted_at.lt(cutoff) & Photo::files_purged_at.is_null())
        .limit(1000)
        .get()
        .await?;
    for photo in photos {
        let id = photo.id;
        match purge_photo(photo).await {
            Ok(()) => purged += 1,
            Err(error) => {
                failed += 1;
                tracing::error!(%error, photo_id = %id, "could not purge a deleted photo");
            }
        }
    }

    tracing::info!(purged, failed, "purged Recently Deleted");
    Ok(())
}
