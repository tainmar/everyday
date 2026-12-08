use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::http::handlers::photos::{PhotoResource, resource};
use crate::models::{Photo, Storage, Subject, Track, TrackMember, User};
use crate::trash;

#[derive(Serialize)]
pub struct DeletedTrack {
    pub id: Uuid,
    pub name: String,
    pub subject: Subject,
    pub storage: Storage,
    pub photos_count: u64,
    pub deleted_at: Timestamp,
    pub purges_at: Timestamp,
}

#[derive(Serialize)]
pub struct DeletedPhoto {
    #[serde(flatten)]
    pub photo: PhotoResource,
    pub purges_at: Timestamp,
}

#[derive(Serialize)]
pub struct RecentlyDeleted {
    pub tracks: Vec<DeletedTrack>,
    pub photos: Vec<DeletedPhoto>,
}

/// What this person can still restore: their own deleted tracks, and deleted photos on live tracks
/// they own or that they uploaded themselves. Newest first.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<RecentlyDeleted>> {
    let tracks = deleted_tracks(&user).await?;
    let photos = deleted_photos(&user).await?;

    let mut deleted_tracks = Vec::with_capacity(tracks.len());
    for track in tracks {
        let deleted_at = track.deleted_at.expect("filtered on deleted_at");
        deleted_tracks.push(DeletedTrack {
            photos_count: track.photos().filter(Photo::deleted_at.is_null()).count().await?,
            id: track.id,
            name: track.name,
            subject: track.subject,
            storage: track.storage,
            deleted_at,
            purges_at: trash::purges_at(deleted_at),
        });
    }
    let mut deleted_photos = Vec::with_capacity(photos.len());
    for photo in photos {
        let purges_at = trash::purges_at(photo.deleted_at.expect("filtered on deleted_at"));
        deleted_photos.push(DeletedPhoto {
            photo: resource(photo).await?,
            purges_at,
        });
    }

    Ok(Json(RecentlyDeleted {
        tracks: deleted_tracks,
        photos: deleted_photos,
    }))
}

/// "Delete all now": erases the images of everything listed above without waiting 7 days. The
/// rows stay, soft-deleted, and leave the list.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<NoContent> {
    for photo in deleted_photos(&user).await? {
        trash::purge_photo(photo).await?;
    }
    for track in deleted_tracks(&user).await? {
        trash::purge_track(track).await?;
    }
    Ok(NoContent)
}

async fn deleted_tracks(user: &User) -> laravel::Result<Vec<Track>> {
    user.tracks()
        .filter(Track::deleted_at.is_not_null() & Track::files_purged_at.is_null())
        .latest(Track::deleted_at)
        .get()
        .await
}

async fn deleted_photos(user: &User) -> laravel::Result<Vec<Photo>> {
    let owned = user
        .tracks()
        .filter(Track::deleted_at.is_null())
        .pluck(Track::id)
        .await?;
    let joined = TrackMember::query()
        .filter(TrackMember::user_id.eq(user.id))
        .pluck(TrackMember::track_id)
        .await?;
    Photo::query()
        .filter(
            Photo::deleted_at.is_not_null()
                & Photo::files_purged_at.is_null()
                & (Photo::track_id.is_in(&owned) | (Photo::uploaded_by.eq(user.id) & Photo::track_id.is_in(&joined))),
        )
        .latest(Photo::deleted_at)
        .limit(500)
        .get()
        .await
}
