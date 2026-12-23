use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::storage;

use crate::models::User;

pub async fn show(Authenticated(user): Authenticated<User>) -> Json<User> {
    Json(user)
}

/// Account deletion (required by App Store guideline 5.1.1(v)): server copies go with the rows...
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<NoContent> {
    let id = user.id;
    erase_files(id).await?;
    user.delete().await?;
    // Again, for uploads that were still on their way in...
    erase_files(id).await?;

    Ok(NoContent)
}

async fn erase_files(user_id: u64) -> laravel::Result<()> {
    storage::delete_directory(&format!("exports/{user_id}")).await?;
    storage::delete_directory(&format!("users/{user_id}")).await
}
