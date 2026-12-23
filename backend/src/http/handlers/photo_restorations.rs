use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::http::handlers::photos::{PhotoResource, resource};
use crate::http::handlers::tracks::authorize;
use crate::models::{Photo, Role, Track, User};

/// Same rule as deleting: the owner restores anyone's photo, a contributor only their own. 410
/// once the image has been erased.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    track: Track,
    mut photo: Photo,
) -> laravel::Result<Json<PhotoResource>> {
    let role = authorize(&user, &track).await?;
    laravel::abort_unless(role == Role::Owner || photo.uploaded_by == Some(user.id), 403)?;
    laravel::abort_if(photo.files_purged_at.is_some(), 410)?;
    update!(photo {
        deleted_at: None::<Timestamp>
    })
    .await?;
    Ok(Json(resource(photo).await?))
}
