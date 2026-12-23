use laravel::prelude::*;

use crate::exports;
use crate::http::handlers::exports::{ExportResource, ensure_open, resource};
use crate::models::{Export, User};

/// The person said yes on their phone. Repeating it changes nothing.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut export: Export,
) -> laravel::Result<Json<ExportResource>> {
    ensure_open(&user, &export)?;
    exports::approve(&mut export).await?;
    Ok(Json(resource(export).await?))
}
