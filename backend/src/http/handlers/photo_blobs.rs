use laravel::http::UploadedFile;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::http::handlers::photos::{PhotoResource, delete_blob, ensure_live, ensure_not_erased, resource};
use crate::http::handlers::tracks::authorize_owner;
use crate::models::{Photo, Track, User};

#[laravel::input]
#[validate(authenticated)]
pub struct PhotoBlob {
    #[validate(required, mimes("jpg", "png", "webp", "heic", "heif"), max_kilobytes(20480))]
    pub photo: UploadedFile,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ImportedBlob {
    /// Where the device put the image (PHAsset id, CloudKit record, Drive file id)...
    #[validate(max_length(255))]
    pub device_ref: Sometimes<Option<String>>,
}

/// Attaches pixels to a photo recorded without them: how the app moves a Photos, iCloud or Drive
/// track to Everyday Cloud before sharing it. Re-sending replaces the stored image, so an
/// interrupted move can simply run again.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    track: Track,
    mut photo: Photo,
    Valid(input): Valid<PhotoBlob>,
) -> laravel::Result<Json<PhotoResource>> {
    authorize_owner(&user, &track).await?;
    ensure_live(&photo)?;
    delete_blob(&photo).await?;

    let extension = input.photo.extension().unwrap_or("jpg");
    let path = input
        .photo
        .store_as(track.blob_directory(), format!("{}.{extension}", photo.id))
        .await?;
    // By query: unlike the model's own update, it doesn't fail when the photo is gone...
    update!(Photo::query().filter(Photo::id.eq(photo.id)) {
        blob_path: Some(path.clone()),
        content_type: input.photo.content_type().map(str::to_owned),
        byte_size: Some(input.photo.size() as i64),
    })
    .await?;
    ensure_not_erased(photo.id, &path).await?;
    photo.refresh().await?;

    Ok(Json(resource(photo).await?))
}

/// The device confirms it copied an inbox image into the track's own storage, so the server copy
/// can go. This is what keeps "Photos / iCloud / Drive" tracks from silently living on our bucket...
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    track: Track,
    mut photo: Photo,
    Valid(input): Valid<ImportedBlob>,
) -> laravel::Result<Json<PhotoResource>> {
    authorize_owner(&user, &track).await?;
    ensure_live(&photo)?;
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
