//! Recently Deleted. Deleting a track, or a photo on an Everyday Cloud track, only marks it; the
//! rows and the stored images go for good 7 days later, unless restored first. Device-storage
//! photos are deleted at once because the app removes the original from Photos/iCloud/Drive too.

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
    update!(track {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await
}

pub async fn trash_photo(photo: &mut Photo) -> laravel::Result<()> {
    update!(photo {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await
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

/// Images first, then rows: a failure leaves a row to retry, never an orphaned image.
pub async fn purge_track(track: Track) -> laravel::Result<()> {
    storage::delete_directory(&track.blob_directory()).await?;
    track.delete().await
}

pub async fn purge_photo(photo: Photo) -> laravel::Result<()> {
    if let Some(path) = &photo.blob_path {
        storage::delete(path).await?;
    }
    photo.delete().await
}

/// Runs hourly inside the web server (see `app.rs`). Safe to run on several replicas at once.
pub async fn purge_expired() -> laravel::Result<()> {
    let cutoff = laravel::now().timestamp().minus(RETENTION_DAYS.days());

    let tracks = Track::query().filter(Track::deleted_at.lt(cutoff)).get().await?;
    for track in tracks {
        purge_track(track).await?;
    }
    let photos = Photo::query()
        .filter(Photo::deleted_at.lt(cutoff))
        .limit(1000)
        .get()
        .await?;
    for photo in photos {
        purge_photo(photo).await?;
    }
    Ok(())
}
