use laravel::http::middleware::Throttle;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use laravel::rate_limit::Limit;

use crate::http::guards::current_token_kind;
use crate::models::TokenKind;

/// API keys get a tighter, separate budget than the app so a runaway agent import can't lock the
/// owner out of their own phone. Counters are per user, so minting more keys doesn't buy more quota...
#[middleware]
pub async fn throttle_tokens(request: Request, next: Next) -> laravel::Result<Response> {
    let app_config = laravel::config();
    let config = app_config.section::<crate::config::services::Limits>();

    match current_token_kind() {
        Some(TokenKind::ApiKey) => {
            Throttle::per_minute(config.api_key_per_minute)
                .and(Limit::per_day(config.api_key_per_day))
                .bucket("api_key")
                .handle(request, next)
                .await
        }
        _ => {
            Throttle::per_minute(config.device_per_minute)
                .bucket("device")
                .handle(request, next)
                .await
        }
    }
}
