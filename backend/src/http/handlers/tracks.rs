use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::validation::Sometimes;

use crate::models::{Guides, Reminder, Storage, Subject, Track, TrackPolicy, User};

#[laravel::input(fills = Track)]
#[validate(authenticated)]
pub struct NewTrack {
    /// Lets the app create tracks offline and sync later without duplicates...
    #[fill(skip)]
    pub id: Option<Uuid>,
    #[validate(required, max_length(100))]
    pub name: String,
    pub subject: Sometimes<Subject>,
    pub storage: Sometimes<Storage>,
    #[serde(default)]
    pub guides: Guides,
    #[serde(default)]
    pub reminder: Reminder,
    #[validate(timezone)]
    pub timezone: Sometimes<String>,
    pub position: Sometimes<i32>,
}

#[laravel::input(fills = Track)]
#[validate(authenticated)]
pub struct EditTrack {
    #[validate(required, max_length(100))]
    pub name: Sometimes<String>,
    pub subject: Sometimes<Subject>,
    pub storage: Sometimes<Storage>,
    pub guides: Sometimes<Guides>,
    pub reminder: Sometimes<Reminder>,
    #[validate(timezone)]
    pub timezone: Sometimes<String>,
    pub position: Sometimes<i32>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<Track>>> {
    let tracks = user
        .tracks()
        .order_by(Track::position)
        .order_by(Track::created_at)
        .get()
        .await?;

    Ok(Json(tracks))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NewTrack>,
) -> laravel::Result<Created<Track>> {
    if let Some(id) = input.id
        && let Some(existing) = Track::find(id).await?
    {
        laravel::abort_if(existing.user_id != user.id, 409)?;
        return Ok(Created(existing));
    }

    let id = input.id.unwrap_or_else(laravel::str::uuid7);
    let track = create!(Track {
        id,
        user: &user,
        ..input
    })
    .await?;

    Ok(Created(track))
}

pub async fn show(Authenticated(user): Authenticated<User>, track: Track) -> laravel::Result<Json<Track>> {
    authorize(&user, &track).await?;

    Ok(Json(track))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut track: Track,
    Valid(input): Valid<EditTrack>,
) -> laravel::Result<Json<Track>> {
    authorize(&user, &track).await?;

    update!(track { ..input }).await?;

    Ok(Json(track))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, track: Track) -> laravel::Result<NoContent> {
    authorize(&user, &track).await?;

    storage::delete_directory(&track.blob_directory()).await?;
    track.delete().await?;

    Ok(NoContent)
}

/// Other users' tracks answer 404, not 403, so their IDs can't be probed...
pub async fn authorize(user: &User, track: &Track) -> laravel::Result<()> {
    laravel::abort_unless(TrackPolicy::manage(user, track), 404)
}
