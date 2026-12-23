use laravel::db;
use laravel::http::{Created, NoContent, UploadedFile};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::{Timestamp, civil::Date};
use laravel::validation::Sometimes;
use serde::Serialize;

use crate::http::guards::current_token_kind;
use crate::http::handlers::tracks::{Deletion, authorize};
use crate::models::{Alignment, Photo, Role, Source, TokenKind, Track, User};
use crate::notifications;
use crate::trash;

#[laravel::query]
pub struct PhotoFilters {
    pub from: Option<Date>,
    pub to: Option<Date>,
    /// Incremental sync: only photos changed at or after this instant...
    pub changed_since: Option<Timestamp>,
    #[default = 200]
    #[validate(between(1, 500))]
    pub limit: u64,
}

/// Multipart for uploads; the iOS app may also send JSON without `photo` to record a capture whose
/// pixels live in the user's own storage (Photos, iCloud, Drive)...
#[laravel::input]
#[validate(authenticated)]
pub struct NewPhoto {
    #[validate(mimes("jpg", "png", "webp", "heic", "heif"), max_kilobytes(20480))]
    pub photo: Option<UploadedFile>,
    #[validate(required, date)]
    pub taken_on: Date,
    pub captured_at: Option<Timestamp>,
    pub id: Option<Uuid>,
    pub source: Option<Source>,
    #[validate(max_length(255))]
    pub device_ref: Option<String>,
    #[validate(max_length(500))]
    pub note: Option<String>,
}

#[laravel::input(fills = Photo)]
#[validate(authenticated)]
pub struct EditPhoto {
    #[validate(max_length(255))]
    pub device_ref: Sometimes<Option<String>>,
    pub alignment: Sometimes<Option<Alignment>>,
    #[validate(max_length(500))]
    pub note: Sometimes<Option<String>>,
}

#[derive(Serialize)]
pub struct PhotoResource {
    #[serde(flatten)]
    pub photo: Photo,
    pub has_blob: bool,
    /// Short-lived signed URL; present only while this server holds the image...
    pub download_url: Option<String>,
}

#[derive(Serialize)]
pub struct PhotoPage {
    pub data: Vec<PhotoResource>,
    /// Opaque; pass back as `cursor` for the next page. Null on the last page...
    pub next_cursor: Option<String>,
}

#[derive(Debug, thiserror::Error, laravel::errors::Status)]
#[error("This photo ID is already used by another track.")]
#[status(409)]
pub struct PhotoIdTaken;

pub async fn index(
    Authenticated(user): Authenticated<User>,
    track: Track,
    Query(filters): Query<PhotoFilters>,
) -> laravel::Result<Json<PhotoPage>> {
    authorize(&user, &track).await?;

    let mut query = track.playback(filters.from, filters.to);
    if let Some(since) = filters.changed_since {
        query = query.filter(Photo::updated_at.ge(since));
    }

    let page = query.cursor_paginate(filters.limit).await?;
    let next_cursor = page.next_cursor();
    let mut data = Vec::new();
    for photo in page.into_items() {
        data.push(resource(photo).await?);
    }

    Ok(Json(PhotoPage { data, next_cursor }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    track: Track,
    Valid(input): Valid<NewPhoto>,
) -> laravel::Result<Created<PhotoResource>> {
    authorize(&user, &track).await?;

    let from_agent = current_token_kind() == Some(TokenKind::ApiKey);
    if input.photo.is_none() && (from_agent || track.storage.is_on_server()) {
        laravel::abort!(422, "The photo field is required for this track.");
    }
    if input.taken_on > laravel::time::today().plus(1.days()) {
        laravel::abort!(422, "The taken on date can't be in the future.");
    }

    // Retries after a dropped connection resend the same client ID: answer with what's stored...
    if let Some(id) = input.id
        && let Some(existing) = Photo::find(id).await?
    {
        return already_stored(existing, &track).await;
    }

    let id = input.id.unwrap_or_else(laravel::str::uuid7);
    // An agent has no device storage, and a device_ref would hide its upload from the inbox...
    let device_ref = if from_agent { None } else { input.device_ref };
    let source = match (from_agent, input.source) {
        (true, _) => Source::Api,
        (false, Some(Source::Api)) | (false, None) => Source::Camera,
        (false, Some(source)) => source,
    };

    let (blob_path, content_type, byte_size) = match &input.photo {
        Some(file) => {
            let extension = file.extension().unwrap_or("jpg");
            let path = file
                .store_as(track.blob_directory(), format!("{id}.{extension}"))
                .await?;
            (
                Some(path),
                file.content_type().map(str::to_owned),
                Some(file.size() as i64),
            )
        }
        None => (None, None, None),
    };

    let inserted = create!(Photo {
        id,
        track: &track,
        taken_on: input.taken_on,
        captured_at: input.captured_at.unwrap_or_else(|| laravel::now().timestamp()),
        source,
        uploaded_by: user.id,
        blob_path: blob_path.clone(),
        content_type,
        byte_size,
        device_ref,
        note: input.note,
    })
    .await;
    let photo = match inserted {
        Ok(photo) => photo,
        // Two retries raced past the lookup above; the loser answers like a retry would...
        Err(error) if db::is_unique_violation(&error) => {
            let existing = Photo::find_or_fail(id).await?;
            if blob_path.is_some() && blob_path != existing.blob_path {
                discard(blob_path.as_deref()).await;
            }
            return already_stored(existing, &track).await;
        }
        Err(error) => {
            discard(blob_path.as_deref()).await;
            return Err(error);
        }
    };

    if let Some(path) = &photo.blob_path {
        ensure_not_erased(id, path).await?;
    }

    // The photo is saved; a push failure must not turn the upload into an error...
    if let Err(error) = notifications::photo_added(&track, &photo, &user).await {
        laravel::report(error);
    }

    Ok(Created(resource(photo).await?))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    track: Track,
    photo: Photo,
) -> laravel::Result<Json<PhotoResource>> {
    authorize(&user, &track).await?;
    ensure_live(&photo)?;

    Ok(Json(resource(photo).await?))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    track: Track,
    mut photo: Photo,
    Valid(input): Valid<EditPhoto>,
) -> laravel::Result<Json<PhotoResource>> {
    let role = authorize(&user, &track).await?;
    ensure_live(&photo)?;
    // Same rule as deleting: a contributor edits only their own photos...
    laravel::abort_unless(role == Role::Owner || photo.uploaded_by == Some(user.id), 403)?;

    update!(photo { ..input }).await?;

    Ok(Json(resource(photo).await?))
}

/// A soft delete either way. On Everyday Cloud tracks the image waits 7 days in Recently Deleted;
/// elsewhere the app also deletes the original from Photos/iCloud/Drive, so it can't come back.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    track: Track,
    mut photo: Photo,
    Query(deletion): Query<Deletion>,
) -> laravel::Result<NoContent> {
    let role = authorize(&user, &track).await?;
    // Contributors may take back their own photos; only the owner curates everyone's...
    laravel::abort_unless(role == Role::Owner || photo.uploaded_by == Some(user.id), 403)?;

    if deletion.permanently || !track.storage.is_on_server() {
        trash::purge_photo(photo).await?;
    } else {
        trash::trash_photo(&mut photo).await?;
    }
    Ok(NoContent)
}

/// The same client ID sent twice is a no-op; reusing it on another track is a client bug.
async fn already_stored(existing: Photo, track: &Track) -> laravel::Result<Created<PhotoResource>> {
    if existing.track_id != track.id {
        return Err(PhotoIdTaken.into());
    }
    Ok(Created(resource(existing).await?))
}

/// An image stored for a row that never got written would be an orphan nobody can see or erase.
async fn discard(path: Option<&str>) {
    if let Some(path) = path
        && let Err(error) = storage::delete(path).await
    {
        laravel::report(error);
    }
}

/// An upload can take minutes, and its photo, track or account may be erased meanwhile. Erasing marks
/// the row first and deletes files after, so checking once the row has its file leaves no gap.
pub async fn ensure_not_erased(id: Uuid, path: &str) -> laravel::Result<()> {
    let photo = Photo::query()
        .filter(Photo::id.eq(id))
        .with(Photo::track)
        .first()
        .await?;
    match photo {
        Some(photo) if photo.deleted_at.is_none() && photo.track.deleted_at.is_none() => return Ok(()),
        Some(photo) => trash::purge_photo(photo).await?,
        None => storage::delete(path).await?,
    }
    laravel::abort!(404)
}

/// Photos in Recently Deleted answer 404 everywhere but restore and erase.
pub fn ensure_live(photo: &Photo) -> laravel::Result<()> {
    laravel::abort_if(photo.deleted_at.is_some(), 404)
}

pub async fn resource(photo: Photo) -> laravel::Result<PhotoResource> {
    let download_url = match &photo.blob_path {
        Some(path) => Some(storage::temporary_url(path, 30.minutes()).await?),
        None => None,
    };

    Ok(PhotoResource {
        has_blob: photo.blob_path.is_some(),
        photo,
        download_url,
    })
}

pub async fn delete_blob(photo: &Photo) -> laravel::Result<()> {
    if let Some(path) = &photo.blob_path {
        storage::delete(path).await?;
    }

    Ok(())
}
