use laravel::model::{create, update};
use laravel::prelude::*;

use crate::http::handlers::invitations::usable;
use crate::http::handlers::tracks::{TrackResource, resource};
use crate::models::{Track, TrackMember, User};
use crate::notifications;

/// Joins the track the code points at. Accepting twice, or accepting your own track's invite,
/// just returns the track without spending a use.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(code): Params<String>,
) -> laravel::Result<Json<TrackResource>> {
    let mut invite = usable(&code).await?;
    let track = Track::find_or_fail(invite.track_id).await?;

    if TrackMember::role_of(&user, &track).await?.is_some() {
        return Ok(Json(resource(&user, track).await?));
    }
    if !track.storage.is_on_server() {
        laravel::abort!(409, "This track is no longer shared.");
    }

    // A new member starts from the owner's reminder: whoever is with the kid gets nudged too...
    let owner_member =
        TrackMember::first_where(TrackMember::track_id.eq(track.id) & TrackMember::user_id.eq(track.user_id)).await?;
    create!(TrackMember {
        track: &track,
        user: &user,
        reminder: owner_member.map(|member| member.reminder).unwrap_or_default(),
    })
    .await?;
    update!(invite { uses += 1 }).await?;

    notifications::member_joined(&track, &user).await?;
    Ok(Json(resource(&user, track).await?))
}
