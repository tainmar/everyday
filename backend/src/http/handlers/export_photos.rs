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
    let frame = ExportPhoto::query().filter(ExportPhoto::export_id.eq(export.id) & ExportPhoto::photo_id.eq(photo.id));
    laravel::abort_unless(frame.clone().exists().await?, 404)?;

    let Some(file) = &input.photo else {
        update!(frame { is_missing: true }).await?;
        return Ok(NoContent);
    };
    let path = file.store_as(export.directory(), format!("{}.jpg", photo.id)).await?;
    update!(frame {
        path: Some(path.clone()),
        byte_size: Some(file.size() as i64),
        is_missing: false,
    })
    .await?;

    // Whatever closes an export marks it first and erases after, so one of the two sees this copy...
    let is_wanted = Export::find(export.id).await?.is_some_and(|export| export.is_open())
        && Photo::find(photo.id)
            .await?
            .is_some_and(|photo| photo.deleted_at.is_none());
    if !is_wanted {
        storage::delete(&path).await?;
        laravel::abort!(410, "This export is closed.");
    }

    Ok(NoContent)
}
