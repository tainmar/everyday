//! Recently Deleted. Deleting is a soft delete: the track and photo rows stay in the database for
//! good, hidden everywhere. Only the stored images are erased, 7 days later (or at once when the
//! person asks), and from then on the item can no longer be restored.
//!
//! Device-storage photos skip the wait: the app removes the original from Photos/iCloud/Drive
//! at the same moment, so there is nothing left to bring back.

use laravel::model::update;
use laravel::prelude::*;
use laravel::storage;
use laravel::time::Timestamp;

use crate::models::{Photo, Track};

pub const RETENTION_DAYS: i64 = 7;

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

    let now = laravel::now().timestamp();
    track
        .photos()
        .update()
        .blob_path(None::<String>)
        .files_purged_at(Some(now))
        .await?;
    update!(track {
        files_purged_at: Some(now)
    })
    .await
}

pub async fn purge_photo(mut photo: Photo) -> laravel::Result<()> {
    trash_photo(&mut photo).await?;
    if let Some(path) = &photo.blob_path {
        storage::delete(path).await?;
    }
    update!(photo {
        blob_path: None::<String>,
        files_purged_at: Some(laravel::now().timestamp())
    })
    .await
}

/// Runs hourly inside the web server (see `app.rs`). Safe to run on several replicas at once.
pub async fn purge_expired() -> laravel::Result<()> {
    let cutoff = laravel::now().timestamp().minus(RETENTION_DAYS.days());

    let tracks = Track::query()
        .filter(Track::deleted_at.lt(cutoff) & Track::files_purged_at.is_null())
        .get()
        .await?;
    for track in tracks {
        purge_track(track).await?;
    }
    let photos = Photo::query()
        .filter(Photo::deleted_at.lt(cutoff) & Photo::files_purged_at.is_null())
        .limit(1000)
        .get()
        .await?;
    for photo in photos {
        purge_photo(photo).await?;
    }
    Ok(())
}
