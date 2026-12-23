//! Exports: how an agent gets pictures out, usually to make a video.
//!
//! Everyday Cloud tracks are ready at once. For Photos, iCloud and Drive tracks the server has no
//! pictures: the phone asks its owner, then sends playback-size copies that are erased 24 hours
//! later. Nothing leaves the phone without that approval.

use std::collections::BTreeMap;

use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::civil::Date;

use crate::models::{AccessToken, Export, ExportPhoto, ExportStatus, Photo, Track, User};

pub const LIFETIME_HOURS: i64 = 24;
pub const MAX_PICTURES: usize = 5000;
const MAX_OPEN_EXPORTS: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frames {
    OnePerDay,
    EveryPhoto,
}

pub struct Selection {
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub frames: Frames,
}

/// Of the pictures still on the track: how many can be downloaded, how many the phone has yet to
/// send, and how many it could not find.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub total: i64,
    pub ready: i64,
    pub waiting: i64,
    pub missing: i64,
}

pub async fn create(user: &User, track: &Track, key: &AccessToken, selection: Selection) -> laravel::Result<Export> {
    let open = Export::query()
        .filter(Export::user_id.eq(user.id) & Export::files_purged_at.is_null())
        .count()
        .await?;
    if open >= MAX_OPEN_EXPORTS {
        laravel::abort!(
            429,
            "There are already {MAX_OPEN_EXPORTS} exports. Use one of those, or wait until they expire."
        );
    }

    let photos = select(track, &selection).await?;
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
        for chunk in photos.chunks(1000) {
            let rows: Vec<Row> = chunk
                .iter()
                .map(|photo| Row {
                    export_id: export.id,
                    photo_id: photo.id,
                })
                .collect();
            db::query!("INSERT INTO export_photos (export_id, photo_id) VALUES {...rows(export_id, photo_id)}")
                .insert()
                .await?;
        }
        Ok(export)
    })
    .await
}

struct Row {
    export_id: Uuid,
    photo_id: Uuid,
}

/// The same choice as the app's player: every photo in order, or each day's first photo with a
/// usable face, else its first.
async fn select(track: &Track, selection: &Selection) -> laravel::Result<Vec<Photo>> {
    let mut query = track
        .photos()
        .filter(Photo::deleted_at.is_null())
        .order_by(Photo::taken_on)
        .order_by(Photo::captured_at)
        .order_by(Photo::id);
    if let Some(from) = selection.from {
        query = query.filter(Photo::taken_on.ge(from));
    }
    if let Some(to) = selection.to {
        query = query.filter(Photo::taken_on.le(to));
    }
    let photos = query.get().await?;
    if selection.frames == Frames::EveryPhoto {
        return Ok(photos);
    }

    let mut days: BTreeMap<Date, Photo> = BTreeMap::new();
    for photo in photos {
        match days.get(&photo.taken_on) {
            Some(picked) if is_aligned(picked) || !is_aligned(&photo) => {}
            _ => {
                days.insert(photo.taken_on, photo);
            }
        }
    }
    Ok(days.into_values().collect())
}

fn is_aligned(photo: &Photo) -> bool {
    photo
        .alignment
        .as_ref()
        .is_some_and(|alignment| alignment.is_plausible())
}

pub async fn progress(export: &Export) -> laravel::Result<Progress> {
    #[derive(Default, db::FromRow)]
    struct Counts {
        total: i64,
        ready: i64,
        missing: i64,
    }
    let counts: Counts = db::query!(
        "SELECT COUNT(*) AS total,
                COUNT(*) FILTER (WHERE export_photos.path IS NOT NULL OR photos.blob_path IS NOT NULL) AS ready,
                COUNT(*) FILTER (WHERE export_photos.path IS NULL AND photos.blob_path IS NULL AND export_photos.is_missing) AS missing
         FROM export_photos JOIN photos ON photos.id = export_photos.photo_id
         WHERE export_photos.export_id = {export.id} AND photos.deleted_at IS NULL"
    )
    .select_one_as()
    .await?
    .unwrap_or_default();
    Ok(Progress {
        total: counts.total,
        ready: counts.ready,
        missing: counts.missing,
        waiting: counts.total - counts.ready - counts.missing,
    })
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

/// Files first, then the rows, so a failure is retried rather than forgotten.
async fn erase(export: &mut Export) -> laravel::Result<()> {
    storage::delete_directory(&export.directory()).await?;
    export.frames().delete().await?;
    update!(export {
        files_purged_at: Some(laravel::now().timestamp())
    })
    .await
}

/// Revoking an API key ends its exports: the key is deleted next, and the rows cascade.
pub async fn erase_all_of(key: &AccessToken) -> laravel::Result<()> {
    let exports = Export::query().filter(Export::access_token_id.eq(key.id)).get().await?;
    for export in exports {
        storage::delete_directory(&export.directory()).await?;
    }
    Ok(())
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
    let exports = Export::query()
        .filter(Export::track_id.eq(track.id) & Export::files_purged_at.is_null())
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
