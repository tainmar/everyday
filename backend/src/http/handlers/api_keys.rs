use laravel::config::Section;
use laravel::http::{Created, NoContent};
use laravel::model::update;
use laravel::prelude::*;
use serde::Serialize;

use crate::config::services::Limits;
use crate::exports;
use crate::models::{AccessToken, TokenKind, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewApiKey {
    #[validate(required, max_length(100))]
    pub name: String,
}

#[derive(Serialize)]
pub struct IssuedApiKey {
    #[serde(flatten)]
    pub key: AccessToken,
    /// Shown exactly once: only its SHA-256 is stored...
    pub token: String,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<AccessToken>>> {
    let keys = user
        .access_tokens()
        .filter(AccessToken::kind.eq(TokenKind::ApiKey))
        .latest(AccessToken::created_at)
        .get()
        .await?;

    Ok(Json(keys))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    limits: Section<Limits>,
    Valid(input): Valid<NewApiKey>,
) -> laravel::Result<Created<IssuedApiKey>> {
    let existing = user
        .access_tokens()
        .filter(AccessToken::kind.eq(TokenKind::ApiKey))
        .count()
        .await?;
    if existing >= limits.max_api_keys {
        laravel::abort!(422, "You already have the maximum number of API keys.");
    }

    let issued = AccessToken::issue(&user, TokenKind::ApiKey, &input.name).await?;

    Ok(Created(IssuedApiKey {
        key: issued.token,
        token: issued.plaintext,
    }))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mut access_token: AccessToken,
) -> laravel::Result<NoContent> {
    laravel::abort_if(
        access_token.user_id != user.id || access_token.kind != TokenKind::ApiKey,
        404,
    )?;

    // Erasing can take a while or fail; the key must stop working right now either way...
    update!(access_token {
        token_hash: AccessToken::hash(&laravel::str::random(40))
    })
    .await?;
    exports::erase_all_of(&access_token).await?;
    access_token.delete().await?;

    Ok(NoContent)
}
