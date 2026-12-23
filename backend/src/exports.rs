//! Exports: how an agent gets pictures out, usually to make a video.
//!
//! Everyday Cloud tracks are ready at once. For Photos, iCloud and Drive tracks the server has no
//! pictures: the phone asks its owner, then sends playback-size copies that are erased 24 hours
//! later. Nothing leaves the phone without that approval.

use laravel::db::{self, Condition};
use laravel::model::{create, row, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::{Timestamp, civil::Date};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

use crate::models::{AccessToken, Alignment, Export, ExportPhoto, ExportStatus, Photo, Track, User};

pub const LIFETIME_HOURS: i64 = 24;
pub const MAX_PICTURES: usize = 5000;
const MAX_OPEN_EXPORTS: u64 = 20;
/// Railway cuts a request after 15 minutes: this much gets through at 5 Mbit/s.
const MAX_ZIP_BYTES: i64 = 500_000_000;

// Not a doc comment: this is also an MCP argument, and agents would read it as its description...
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Pictures {
    #[default]
    OnePerDay,
    EveryPhoto,
}

/// Of the pictures still on the track: how many can be downloaded, how many the phone has yet to
/// send, and how many it could not find.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, db::FromRow)]
pub struct Progress {
    pub total: i64,
    pub ready: i64,
    pub waiting: i64,
    pub missing: i64,
}

pub async fn create(
    user: &User,
    track: &Track,
    key: &AccessToken,
    from: Option<Date>,
    to: Option<Date>,
    pictures: Pictures,
) -> laravel::Result<Export> {
    let open = Export::query()
        .filter(Export::access_token_id.eq(key.id) & Export::open())
        .count()
        .await?;
    if open >= MAX_OPEN_EXPORTS {
        laravel::abort!(
            429,
            "There are already {MAX_OPEN_EXPORTS} exports. Use one of those, or wait until they expire."
        );
    }

    let photos = select(track.playback(from, to).get().await?, pictures);
    if photos.is_empty() {
        laravel::abort!(422, "This track has no photos in that period.");
    }
    if photos.len() > MAX_PICTURES {
        laravel::abort!(
            422,
            "That is {} photos; an export holds up to {MAX_PICTURES}. Ask for a shorter period or one photo per day.",
            photos.len()
        );
    }

    let now = laravel::now().timestamp();
    db::transaction(async |_| {
        // A new request replaces the one still waiting on the phone, so nobody faces a pile of them...
        Export::query()
            .filter(
                Export::access_token_id.eq(key.id)
                    & Export::track_id.eq(track.id)
                    & Export::approved_at.is_null()
                    & Export::declined_at.is_null(),
            )
            .delete()
            .await?;
        let export = create!(Export {
            id: laravel::str::uuid7(),
            track,
            user,
            access_token: key,
            approved_at: track.storage.is_on_server().then_some(now),
            expires_at: now.plus(LIFETIME_HOURS.hours()),
        })
        .await?;
        ExportPhoto::insert(photos.iter().map(|photo_id| {
            row!(ExportPhoto {
                export_id: export.id,
                photo_id: *photo_id
            })
        }))
        .await?;
        Ok(export)
    })
    .await
}

/// The same choice as the app's player: every photo in order, or each day's first photo with a
/// usable face, else its first.
fn select(photos: Vec<Photo>, pictures: Pictures) -> Vec<Uuid> {
    match pictures {
        Pictures::EveryPhoto => photos.iter().map(|photo| photo.id).collect(),
        Pictures::OnePerDay => photos
            .chunk_by(|a, b| a.taken_on == b.taken_on)
            .map(|day| day.iter().find(|photo| photo.has_usable_face()).unwrap_or(&day[0]).id)
            .collect(),
    }
}

pub async fn progress(export: &Export) -> laravel::Result<Progress> {
    let progress = db::query!(
        "SELECT COUNT(*) AS total,
                COUNT(*) FILTER (WHERE file IS NOT NULL) AS ready,
                COUNT(*) FILTER (WHERE file IS NULL AND NOT is_missing) AS waiting,
                COUNT(*) FILTER (WHERE file IS NULL AND is_missing) AS missing
         FROM (
             SELECT COALESCE(photos.blob_path, export_photos.path) AS file, export_photos.is_missing
             FROM export_photos JOIN photos ON photos.id = export_photos.photo_id
             WHERE export_photos.export_id = {export.id} AND photos.deleted_at IS NULL
         ) AS pictures"
    )
    .select_one_as()
    .await?;
    Ok(progress.unwrap_or_default())
}

/// A picture that can be downloaded now. Its position counts the whole export, including pictures that
/// are missing or were deleted since, so it never changes from one download to the next.
#[derive(db::FromRow)]
pub struct Picture {
    pub position: i64,
    pub path: String,
    pub byte_size: i64,
    pub taken_on: Date,
    pub captured_at: Timestamp,
    pub alignment: Option<Alignment>,
    pub note: Option<String>,
}

/// In playback order, the order `create` stored them in.
pub async fn pictures(export: &Export) -> laravel::Result<Vec<Picture>> {
    db::query!(
        "SELECT * FROM (
             SELECT ROW_NUMBER() OVER (ORDER BY export_photos.id) AS position,
                    COALESCE(photos.blob_path, export_photos.path) AS path,
                    COALESCE(export_photos.byte_size, photos.byte_size, 0) AS byte_size,
                    photos.taken_on, photos.captured_at, photos.alignment, photos.note, photos.deleted_at
             FROM export_photos JOIN photos ON photos.id = export_photos.photo_id
             WHERE export_photos.export_id = {export.id}
         ) AS pictures
         WHERE path IS NOT NULL AND deleted_at IS NULL
         ORDER BY position"
    )
    .select_as()
    .await
}

/// Splits an export into zips small enough to download in one request.
pub fn zips(pictures: &[Picture]) -> Vec<&[Picture]> {
    let mut size = pictures.first().map_or(0, |first| first.byte_size);
    pictures
        .chunk_by(|_, next| {
            size += next.byte_size;
            let fits = size <= MAX_ZIP_BYTES;
            if !fits {
                size = next.byte_size;
            }
            fits
        })
        .collect()
}

pub fn status(export: &Export, progress: &Progress) -> ExportStatus {
    if export.declined_at.is_some() {
        ExportStatus::Declined
    } else if !export.is_open() {
        ExportStatus::Expired
    } else if export.approved_at.is_none() {
        ExportStatus::WaitingForApproval
    } else if progress.waiting > 0 {
        ExportStatus::Copying
    } else {
        ExportStatus::Ready
    }
}

/// The pictures the phone still has to send, in playback order.
pub async fn waiting_photo_ids(export: &Export) -> laravel::Result<Vec<Uuid>> {
    db::query!(
        "SELECT photos.id
         FROM export_photos JOIN photos ON photos.id = export_photos.photo_id
         WHERE export_photos.export_id = {export.id}
           AND export_photos.path IS NULL AND NOT export_photos.is_missing
           AND photos.blob_path IS NULL AND photos.deleted_at IS NULL
         ORDER BY photos.taken_on, photos.captured_at, photos.id"
    )
    .select_as::<Uuid>()
    .await
}

/// The full 24 hours start at approval, not when the agent asked.
pub async fn approve(export: &mut Export) -> laravel::Result<()> {
    if export.approved_at.is_none() {
        let now = laravel::now().timestamp();
        update!(export {
            approved_at: Some(now),
            expires_at: now.plus(LIFETIME_HOURS.hours()),
        })
        .await?;
    }
    Ok(())
}

pub async fn decline(export: &mut Export) -> laravel::Result<()> {
    update!(export {
        declined_at: Some(laravel::now().timestamp())
    })
    .await?;
    erase(export).await
}

/// Closed first, so a copy still on its way in is refused. Then files before rows: whatever fails
/// here is retried by `purge_expired`.
async fn erase(export: &mut Export) -> laravel::Result<()> {
    if export.is_open() {
        update!(export {
            expires_at: laravel::now().timestamp()
        })
        .await?;
    }
    storage::delete_directory(&export.directory()).await?;
    export.frames().delete().await?;
    update!(export {
        files_purged_at: Some(laravel::now().timestamp())
    })
    .await
}

pub async fn erase_all_of(key: &AccessToken) -> laravel::Result<()> {
    erase_where(Export::access_token_id.eq(key.id)).await
}

/// "Erase now" must not leave a copy behind in an export.
pub async fn erase_copies_of_photo(photo: &Photo) -> laravel::Result<()> {
    let copies = ExportPhoto::query()
        .filter(ExportPhoto::photo_id.eq(photo.id) & ExportPhoto::path.is_not_null())
        .get()
        .await?;
    for mut copy in copies {
        if let Some(path) = &copy.path {
            storage::delete(path).await?;
        }
        update!(copy { path: None::<String> }).await?;
    }
    Ok(())
}

pub async fn erase_copies_of_track(track: &Track) -> laravel::Result<()> {
    erase_where(Export::track_id.eq(track.id)).await
}

async fn erase_where(condition: Condition) -> laravel::Result<()> {
    let exports = Export::query()
        .filter(condition & Export::files_purged_at.is_null())
        .get()
        .await?;
    for mut export in exports {
        erase(&mut export).await?;
    }
    Ok(())
}

/// Runs hourly inside the web server (see `app.rs`).
pub async fn purge_expired() -> laravel::Result<()> {
    let expired = Export::query()
        .filter(Export::expires_at.lt(laravel::now().timestamp()) & Export::files_purged_at.is_null())
        .limit(500)
        .get()
        .await?;
    for mut export in expired {
        let id = export.id;
        if let Err(error) = erase(&mut export).await {
            tracing::error!(%error, export_id = %id, "could not erase an expired export");
        }
    }
    Ok(())
}
