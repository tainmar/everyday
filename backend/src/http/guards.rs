use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::context;
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{AccessToken, TokenKind, User};

/// Accepts only tokens issued to the iOS app: everything destructive or account-level sits behind it...
#[singleton]
pub struct DeviceTokens;

impl RequestGuard for DeviceTokens {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        authenticate(request, &[TokenKind::Device]).await
    }
}

/// Accepts device tokens and user-issued API keys (agents): read access plus photo imports...
#[singleton]
pub struct AnyToken;

impl RequestGuard for AnyToken {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        authenticate(request, &[TokenKind::Device, TokenKind::ApiKey]).await
    }
}

/// API keys only: the MCP server is for agents, and an export belongs to the key that asked for it...
#[singleton]
pub struct ApiKeys;

impl RequestGuard for ApiKeys {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        authenticate(request, &[TokenKind::ApiKey]).await
    }
}

pub fn current_token_kind() -> Option<TokenKind> {
    match context::get_hidden::<String>("token_kind")?.as_str() {
        "device" => Some(TokenKind::Device),
        "api_key" => Some(TokenKind::ApiKey),
        _ => None,
    }
}

/// The access token row the current request authenticated with.
pub fn current_token_id() -> Option<u64> {
    context::get_hidden::<String>("token_id")?.parse().ok()
}

async fn authenticate(request: &Request, allowed: &[TokenKind]) -> laravel::Result<Option<User>> {
    let Some(plaintext) = request.bearer_token() else {
        return Ok(None);
    };
    let Some(mut token) = AccessToken::find_by_plaintext(plaintext).await? else {
        return Ok(None);
    };
    if !allowed.contains(&token.kind) {
        return Ok(None);
    }

    context::add_hidden("token_id", token.id.to_string());
    context::add_hidden(
        "token_kind",
        match token.kind {
            TokenKind::Device => "device",
            TokenKind::ApiKey => "api_key",
        },
    );

    // One write per token per minute is plenty to show "last used" without a write on every request...
    let is_stale = token.last_used_at.is_none_or(|used| used.plus(1.minutes()).is_past());
    if is_stale {
        update!(token {
            last_used_at: laravel::now()
        })
        .await?;
    }

    User::find(token.user_id).await
}
