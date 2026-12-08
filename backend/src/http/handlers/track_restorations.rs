use laravel::prelude::*;

use crate::http::handlers::tracks::{TrackResource, resource};
use crate::models::{Track, TrackPolicy, User};
use crate::trash;

/// Brings a track back from Recently Deleted with its photos, members and settings.
pub async fn store(Authenticated(user): Authenticated<User>, mut track: Track) -> laravel::Result<Json<TrackResource>> {
    laravel::abort_unless(TrackPolicy::manage(&user, &track), 404)?;
    if track.deleted_at.is_some() {
        trash::restore_track(&mut track).await?;
    }
    Ok(Json(resource(&user, track).await?))
}
