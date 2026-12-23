use laravel::http::{NoContent, UploadedFile};
use laravel::model::update;
use laravel::prelude::*;
use laravel::storage;

use crate::http::handlers::exports::ensure_open;
use crate::http::handlers::photos::ensure_live;
use crate::models::{Export, ExportPhoto, Photo, User};

/// A temporary copy of one picture, or nothing when the phone cannot find it (the original was
/// deleted from Photos, or lives only on another device).
#[laravel::input]
#[validate(authenticated)]
pub struct ExportCopy {
    #[validate(mimes("jpg"), max_kilobytes(5120))]
    pub photo: Option<UploadedFile>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    export: Export,
    photo: Photo,
    Valid(input): Valid<ExportCopy>,
) -> laravel::Result<NoContent> {
    ensure_open(&user, &export)?;
    laravel::abort_if(export.approved_at.is_none(), 409)?;
    ensure_live(&photo)?;
    let mut frame = ExportPhoto::first_where(ExportPhoto::export_id.eq(export.id) & ExportPhoto::photo_id.eq(photo.id))
        .await?
        .or_abort(404)?;

    let Some(file) = &input.photo else {
        update!(frame { is_missing: true }).await?;
        return Ok(NoContent);
    };
    let path = file.store_as(export.directory(), format!("{}.jpg", photo.id)).await?;

    // Declining, expiry or erasing may have cleaned up while this copy was on its way in...
    let export = Export::find_or_fail(export.id).await?;
    let photo = Photo::find_or_fail(photo.id).await?;
    if !export.is_open() || photo.deleted_at.is_some() {
        storage::delete(&path).await?;
        laravel::abort!(410, "This export is closed.");
    }
    update!(frame {
        path: Some(path),
        is_missing: false,
    })
    .await?;

    Ok(NoContent)
}
