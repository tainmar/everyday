use laravel::http::NoContent;
use laravel::prelude::*;

use crate::models::AccessToken;

/// Signs the calling device out by revoking the very token it authenticated with...
pub async fn destroy(request: Request) -> laravel::Result<NoContent> {
    let token = request.bearer_token().or_abort(401)?;

    if let Some(token) = AccessToken::find_by_plaintext(token).await? {
        token.delete().await?;
    }

    Ok(NoContent)
}
