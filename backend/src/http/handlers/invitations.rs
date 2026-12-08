use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::http::handlers::tracks::{Person, contributors};
use crate::models::{Subject, Track, TrackInvite, User};

/// What someone holding a code sees before joining. No photo and no IDs: a leaked link should
/// reveal as little as possible.
#[derive(Serialize)]
pub struct InvitePreview {
    pub track_name: String,
    pub subject: Subject,
    pub owner: Person,
    pub members_count: u64,
    pub expires_at: Timestamp,
}

pub async fn show(Params(code): Params<String>) -> laravel::Result<Json<InvitePreview>> {
    let invite = usable(&code).await?;
    let track = Track::find_or_fail(invite.track_id).await?;
    let owner = User::find_or_fail(track.user_id).await?;
    Ok(Json(InvitePreview {
        members_count: contributors(&track).await? + 1,
        track_name: track.name,
        subject: track.subject,
        owner: Person::from(&owner),
        expires_at: invite.expires_at,
    }))
}

pub async fn usable(code: &str) -> laravel::Result<TrackInvite> {
    match TrackInvite::usable(code).await? {
        Some(invite) => Ok(invite),
        None => laravel::abort!(404, "This invite has expired or was revoked."),
    }
}
