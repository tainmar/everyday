use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::http::handlers::photos::{PhotoResource, delete_blob, resource};
use crate::http::handlers::tracks::authorize;
use crate::models::{Photo, Track, User};

#[laravel::input]
#[validate(authenticated)]
pub struct ImportedBlob {
    /// Where the device put the image (PHAsset id, CloudKit record, Drive file id)...
    #[validate(max_length(255))]
    pub device_ref: Sometimes<Option<String>>,
}

/// The device confirms it copied an inbox image into the track's own storage, so the server copy
/// can go. This is what keeps "Photos / iCloud / Drive" tracks from silently living on our bucket...
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    track: Track,
    mut photo: Photo,
    Valid(input): Valid<ImportedBlob>,
) -> laravel::Result<Json<PhotoResource>> {
    authorize(&user, &track).await?;

    delete_blob(&photo).await?;

    let device_ref = match input.device_ref {
        Sometimes::Present(device_ref) => device_ref,
        Sometimes::Missing => photo.device_ref.clone(),
    };
    update!(photo {
        blob_path: None::<String>,
        content_type: None::<String>,
        byte_size: None::<i64>,
        device_ref,
    })
    .await?;

    Ok(Json(resource(photo).await?))
}
