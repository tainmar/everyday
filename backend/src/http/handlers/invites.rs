use laravel::http::{Created, NoContent};
use laravel::model::update;
use laravel::prelude::*;
use laravel::url;
use serde::Serialize;

use crate::http::handlers::tracks::authorize_owner;
use crate::models::{Track, TrackInvite, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewInvite {
    #[serde(default = "default_days")]
    #[validate(between(1, 30))]
    pub expires_in_days: i64,
    /// Omit for a family link anyone holding it may use until it expires.
    #[validate(between(1, 50))]
    pub max_uses: Option<i32>,
}

fn default_days() -> i64 {
    7
}

#[derive(Serialize)]
pub struct IssuedInvite {
    #[serde(flatten)]
    pub invite: TrackInvite,
    /// Shown exactly once: only its SHA-256 is stored...
    pub code: String,
    pub url: String,
}

/// Invites still waiting to be used; expired, revoked and used-up ones are left out.
pub async fn index(Authenticated(user): Authenticated<User>, track: Track) -> laravel::Result<Json<Vec<TrackInvite>>> {
    authorize_owner(&user, &track).await?;
    let invites = track
        .invites()
        .filter(TrackInvite::revoked_at.is_null())
        .latest(TrackInvite::created_at)
        .get()
        .await?;
    Ok(Json(invites.into_iter().filter(TrackInvite::is_usable).collect()))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    track: Track,
    Valid(input): Valid<NewInvite>,
) -> laravel::Result<Created<IssuedInvite>> {
    authorize_owner(&user, &track).await?;
    if !track.storage.is_on_server() {
        laravel::abort!(422, "Move this track to Everyday Cloud before sharing it.");
    }

    let issued = TrackInvite::issue(&track, &user, input.expires_in_days, input.max_uses).await?;
    Ok(Created(IssuedInvite {
        url: url::to(&format!("/join/{}", issued.code)),
        code: issued.code,
        invite: issued.invite,
    }))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    track: Track,
    mut track_invite: TrackInvite,
) -> laravel::Result<NoContent> {
    authorize_owner(&user, &track).await?;
    update!(track_invite {
        revoked_at: Some(laravel::now().timestamp())
    })
    .await?;
    Ok(NoContent)
}
