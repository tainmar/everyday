use laravel::prelude::*;
use serde::Serialize;

use crate::http::handlers::photos::{PhotoResource, resource};
use crate::models::{Photo, Storage, Track, User};

const INBOX_PAGE: u64 = 100;

#[derive(Serialize)]
pub struct Inbox {
    pub data: Vec<PhotoResource>,
    pub remaining: u64,
}

/// Images that reached the server (agent imports) but belong to tracks stored on the device side.
/// Photos with a `device_ref` are excluded: the device already has them (a move to Everyday Cloud
/// uploads them while the track is still on the device side).
/// The app drains this into Photos / iCloud / Drive, then deletes each server copy...
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Inbox>> {
    let track_ids: Vec<_> = user
        .tracks()
        .filter(Track::storage.ne(Storage::EverydayCloud) & Track::deleted_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|track| track.id)
        .collect();

    let pending = Photo::query().filter(
        Photo::track_id.is_in(track_ids)
            & Photo::blob_path.is_not_null()
            & Photo::device_ref.is_null()
            & Photo::deleted_at.is_null(),
    );
    let remaining = pending.clone().count().await?;
    let photos = pending.order_by(Photo::taken_on).limit(INBOX_PAGE).get().await?;

    let mut data = Vec::with_capacity(photos.len());
    for photo in photos {
        data.push(resource(photo).await?);
    }

    Ok(Json(Inbox { data, remaining }))
}
