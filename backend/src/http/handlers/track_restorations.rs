use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::http::handlers::tracks::{TrackResource, resource};
use crate::models::{Track, TrackPolicy, User};

/// Brings a track back from Recently Deleted with its photos, members and settings. 410 once its
/// images have been erased.
pub async fn store(Authenticated(user): Authenticated<User>, mut track: Track) -> laravel::Result<Json<TrackResource>> {
    laravel::abort_unless(TrackPolicy::manage(&user, &track), 404)?;
    laravel::abort_if(track.files_purged_at.is_some(), 410)?;
    update!(track {
        deleted_at: None::<Timestamp>
    })
    .await?;
    Ok(Json(resource(&user, track).await?))
}
