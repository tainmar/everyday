use laravel::http::Created;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{AccessToken, TokenKind, User};
use crate::services::apple::AppleIdentity;

#[laravel::input]
#[validate(anyone)]
pub struct AppleSignIn {
    #[validate(required, max_length(4096))]
    pub identity_token: String,
    /// Apple only shares the user's name on the very first authorization, so the app forwards it...
    #[validate(max_length(255))]
    pub name: Option<String>,
    #[validate(required, max_length(100))]
    pub device_name: String,
}

#[derive(Serialize)]
pub struct Session {
    pub token: String,
    pub user: User,
}

pub async fn store(
    apple: Inject<AppleIdentity>,
    Valid(input): Valid<AppleSignIn>,
) -> laravel::Result<Created<Session>> {
    let claims = apple.verify(&input.identity_token).await?;

    let mut user = match User::first_where(User::apple_sub.eq(&claims.sub)).await? {
        Some(user) => user,
        None => {
            create!(User {
                apple_sub: &claims.sub,
                name: input.name.clone().unwrap_or_default(),
                email: claims.email.clone(),
                password: laravel::str::password(48),
            })
            .await?
        }
    };

    if let Some(name) = input.name.filter(|name| user.name.is_empty() && !name.is_empty()) {
        update!(user { name }).await?;
    }

    let issued = AccessToken::issue(&user, TokenKind::Device, &input.device_name).await?;

    Ok(Created(Session {
        token: issued.plaintext,
        user,
    }))
}
