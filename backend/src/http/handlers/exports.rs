use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::exports;
use crate::models::{AccessToken, Export, ExportStatus, Track, User};

/// A request the phone shows its owner, and what is left to send once they said yes.
#[derive(Serialize)]
pub struct ExportResource {
    pub id: Uuid,
    pub track_id: Uuid,
    /// The name of the API key that asked, for example "Claude".
    pub requested_by: String,
    pub status: ExportStatus,
    pub total: i64,
    pub ready: i64,
    pub missing: i64,
    pub waiting_photo_ids: Vec<Uuid>,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
}

/// Only what needs this phone: requests to approve, and approved ones with pictures left to send.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<ExportResource>>> {
    let open = Export::query()
        .filter(
            Export::user_id.eq(user.id)
                & Export::declined_at.is_null()
                & Export::files_purged_at.is_null()
                & Export::expires_at.gt(laravel::now().timestamp()),
        )
        .oldest(Export::created_at)
        .get()
        .await?;

    let mut waiting = Vec::new();
    for export in open {
        let track = Track::find_or_fail(export.track_id).await?;
        if track.deleted_at.is_some() || track.storage.is_on_server() {
            continue;
        }
        let resource = resource(export).await?;
        if matches!(
            resource.status,
            ExportStatus::WaitingForApproval | ExportStatus::Copying
        ) {
            waiting.push(resource);
        }
    }
    Ok(Json(waiting))
}

/// Declines the request, or stops an approved one. Copies already sent are erased at once.
pub async fn destroy(Authenticated(user): Authenticated<User>, mut export: Export) -> laravel::Result<NoContent> {
    laravel::abort_if(export.user_id != user.id, 404)?;
    exports::decline(&mut export).await?;
    Ok(NoContent)
}

pub async fn resource(export: Export) -> laravel::Result<ExportResource> {
    let progress = exports::progress(&export).await?;
    let requested_by = AccessToken::find_or_fail(export.access_token_id).await?.name;
    Ok(ExportResource {
        id: export.id,
        track_id: export.track_id,
        requested_by,
        status: exports::status(&export, &progress),
        total: progress.total,
        ready: progress.ready,
        missing: progress.missing,
        waiting_photo_ids: exports::waiting_photo_ids(&export).await?,
        expires_at: export.expires_at,
        created_at: export.created_at,
    })
}

/// Declined, expired or erased exports accept nothing more.
pub fn ensure_open(user: &User, export: &Export) -> laravel::Result<()> {
    laravel::abort_if(export.user_id != user.id, 404)?;
    laravel::abort_unless(export.is_open(), 410)
}
