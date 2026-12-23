use laravel::db;
use laravel::model::create;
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
    let invite = usable(&code).await?;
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
    let joined = create!(TrackMember {
        track: &track,
        user: &user,
        reminder: owner_member.map(|member| member.reminder).unwrap_or_default(),
    })
    .await;
    let member = match joined {
        Ok(member) => member,
        // The same person accepting twice at once: the first request already joined them...
        Err(error) if db::is_unique_violation(&error) => return Ok(Json(resource(&user, track).await?)),
        Err(error) => return Err(error),
    };

    // Spends a use only if one is still left, so a family link can't be over-spent by a race...
    let invite_id = invite.id;
    let claimed = db::query!(
        "UPDATE track_invites SET uses = uses + 1, updated_at = now()
         WHERE id = {invite_id} AND revoked_at IS NULL AND expires_at > now()
           AND (max_uses IS NULL OR uses < max_uses)"
    )
    .update()
    .await?;
    if claimed == 0 {
        member.delete().await?;
        laravel::abort!(404, "This invite has expired or was revoked.");
    }

    notifications::member_joined(&track, &user).await?;
    Ok(Json(resource(&user, track).await?))
}
