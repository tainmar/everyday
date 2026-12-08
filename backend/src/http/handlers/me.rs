use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::storage;

use crate::models::User;

pub async fn show(Authenticated(user): Authenticated<User>) -> Json<User> {
    Json(user)
}

/// Account deletion (required by App Store guideline 5.1.1(v)): server copies go with the rows...
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<NoContent> {
    storage::delete_directory(&format!("users/{}", user.id)).await?;
    user.delete().await?;

    Ok(NoContent)
}
