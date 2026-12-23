use laravel::axum::extract::Request;
use laravel::axum::response::Response;
use laravel::prelude::*;

use crate::http::guards::current_token_id;
use crate::mcp;
use crate::models::{AccessToken, User};

/// The MCP server: what an agent such as Claude connects to with an API key.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let id = current_token_id().or_abort(401)?;
    let key = AccessToken::find_or_fail(id).await?;
    Ok(mcp::serve(mcp::Agent { user, key }, request).await)
}
