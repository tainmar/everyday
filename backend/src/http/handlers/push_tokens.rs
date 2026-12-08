use laravel::http::NoContent;
use laravel::model::update;
use laravel::prelude::*;

use crate::http::guards::current_token_id;
use crate::models::AccessToken;

#[laravel::input]
#[validate(authenticated)]
pub struct PushToken {
    #[validate(required, regex(r"\A[0-9a-fA-F]{32,200}\z"))]
    pub token: String,
    /// Debug builds get tokens for Apple's sandbox gateway.
    #[serde(default)]
    pub sandbox: bool,
}

/// Attaches the phone's APNs token to the session it is signed in with, so signing out stops pushes.
pub async fn update(Valid(input): Valid<PushToken>) -> laravel::Result<NoContent> {
    let id = current_token_id().or_abort(401)?;
    let token = input.token.to_ascii_lowercase();

    // A reinstall or a second account on the same phone reuses the token: only one session keeps it...
    let stale = AccessToken::query()
        .filter(AccessToken::apns_token.eq(&token) & AccessToken::id.ne(id))
        .get()
        .await?;
    for mut session in stale {
        update!(session {
            apns_token: None::<String>
        })
        .await?;
    }

    let mut session = AccessToken::find_or_fail(id).await?;
    update!(session {
        apns_token: Some(token),
        apns_sandbox: input.sandbox,
    })
    .await?;
    Ok(NoContent)
}

pub async fn destroy() -> laravel::Result<NoContent> {
    let id = current_token_id().or_abort(401)?;
    let mut session = AccessToken::find_or_fail(id).await?;
    update!(session {
        apns_token: None::<String>
    })
    .await?;
    Ok(NoContent)
}
