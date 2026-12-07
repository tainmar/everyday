use laravel::http::{Created, NoContent, UploadedFile};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::{Timestamp, civil::Date};
use laravel::validation::Sometimes;
use serde::Serialize;

use crate::http::guards::current_token_kind;
use crate::http::handlers::tracks::authorize;
use crate::models::{Alignment, Photo, Source, TokenKind, Track, User};

const MAX_PAGE: usize = 500;

#[laravel::query]
pub struct PhotoFilters {
    pub from: Option<Date>,
    pub to: Option<Date>,
    /// Incremental sync: only photos changed at or after this instant...
    pub changed_since: Option<Timestamp>,
    #[default = 200]
    #[validate(between(1, 500))]
    pub limit: usize,
    pub after: Option<Date>,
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
    #[serde(default)]
    pub replace: bool,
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
    /// Pass back as `after` to fetch the next page; null on the last page...
    pub next_after: Option<Date>,
}

#[derive(Debug, thiserror::Error, laravel::errors::Status)]
#[error("A photo already exists for this day. Send replace=true to overwrite it.")]
#[status(409)]
pub struct DayAlreadyTaken;

pub async fn index(
    Authenticated(user): Authenticated<User>,
    track: Track,
    Query(filters): Query<PhotoFilters>,
) -> laravel::Result<Json<PhotoPage>> {
    authorize(&user, &track).await?;

    let mut query = track.photos().order_by(Photo::taken_on);
    if let Some(from) = filters.from {
        query = query.filter(Photo::taken_on.ge(from));
    }
    if let Some(to) = filters.to {
        query = query.filter(Photo::taken_on.le(to));
    }
    if let Some(after) = filters.after {
        query = query.filter(Photo::taken_on.gt(after));
    }
    if let Some(since) = filters.changed_since {
        query = query.filter(Photo::updated_at.ge(since));
    }

    let limit = filters.limit.min(MAX_PAGE);
    let mut photos = query.limit(limit as u64 + 1).get().await?;
    let has_more = photos.len() > limit;
    photos.truncate(limit);

    let next_after = has_more.then(|| photos.last().map(|p| p.taken_on)).flatten();
    let mut data = Vec::with_capacity(photos.len());
    for photo in photos {
        data.push(resource(photo).await?);
    }

    Ok(Json(PhotoPage { data, next_after }))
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

    let existing = track
        .photos()
        .filter(Photo::taken_on.eq(input.taken_on))
        .first()
        .await?;
    if let Some(existing) = existing {
        if existing.id == input.id.unwrap_or_default() && !input.replace {
            return Ok(Created(resource(existing).await?));
        }
        if !input.replace {
            return Err(DayAlreadyTaken.into());
        }
        delete_blob(&existing).await?;
        existing.delete().await?;
    }

    let id = input.id.unwrap_or_else(laravel::str::uuid7);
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

    let photo = create!(Photo {
        id,
        track: &track,
        taken_on: input.taken_on,
        captured_at: input.captured_at.unwrap_or_else(|| laravel::now().timestamp()),
        source,
        blob_path,
        content_type,
        byte_size,
        device_ref: input.device_ref,
        note: input.note,
    })
    .await?;

    Ok(Created(resource(photo).await?))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    track: Track,
    photo: Photo,
) -> laravel::Result<Json<PhotoResource>> {
    authorize(&user, &track).await?;

    Ok(Json(resource(photo).await?))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    track: Track,
    mut photo: Photo,
    Valid(input): Valid<EditPhoto>,
) -> laravel::Result<Json<PhotoResource>> {
    authorize(&user, &track).await?;

    update!(photo { ..input }).await?;

    Ok(Json(resource(photo).await?))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    track: Track,
    photo: Photo,
) -> laravel::Result<NoContent> {
    authorize(&user, &track).await?;

    delete_blob(&photo).await?;
    photo.delete().await?;

    Ok(NoContent)
}

pub async fn resource(photo: Photo) -> laravel::Result<PhotoResource> {
    let download_url = match &photo.blob_path {
        Some(path) => Some(storage::temporary_url(path, 30.minutes()).await?),
        None => None,
    };

    Ok(PhotoResource {
        has_blob: photo.has_blob(),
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
