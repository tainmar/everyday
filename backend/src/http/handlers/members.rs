use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::http::handlers::tracks::{Person, authorize};
use crate::models::{Role, Track, TrackMember, User};

#[derive(Serialize)]
pub struct MemberResource {
    /// The membership to DELETE to remove someone (or leave). Null only for an owner created
    /// before memberships existed.
    pub id: Option<u64>,
    pub user: Person,
    pub role: Role,
    pub joined_at: Timestamp,
}

/// Everyone on the track, owner first. Any member may see who else is on it.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    track: Track,
) -> laravel::Result<Json<Vec<MemberResource>>> {
    authorize(&user, &track).await?;
    let members = track.members().oldest(TrackMember::created_at).get().await?;
    let user_ids: Vec<u64> = members
        .iter()
        .map(|member| member.user_id)
        .chain([track.user_id])
        .collect();
    let people = User::query().filter(User::id.is_in(&user_ids)).get().await?;
    let person = |id: u64| people.iter().find(|p| p.id == id).map(Person::from).unwrap_or_default();

    let owner_row = members.iter().find(|member| member.user_id == track.user_id);
    let mut resources = vec![MemberResource {
        id: owner_row.map(|member| member.id),
        user: person(track.user_id),
        role: Role::Owner,
        joined_at: track.created_at,
    }];
    resources.extend(
        members
            .iter()
            .filter(|member| member.user_id != track.user_id)
            .map(|member| MemberResource {
                id: Some(member.id),
                user: person(member.user_id),
                role: Role::Contributor,
                joined_at: member.created_at,
            }),
    );
    Ok(Json(resources))
}

/// The owner removes a contributor, or a contributor leaves. Their photos stay on the track.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    track: Track,
    track_member: TrackMember,
) -> laravel::Result<NoContent> {
    let role = authorize(&user, &track).await?;
    if track_member.user_id == track.user_id {
        laravel::abort!(422, "The owner can't leave their own track. Delete it instead.");
    }
    laravel::abort_unless(role == Role::Owner || track_member.user_id == user.id, 403)?;
    track_member.delete().await?;
    Ok(NoContent)
}
