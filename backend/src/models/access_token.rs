use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::User;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    /// Full access, issued to the iOS app after Sign in with Apple...
    Device,
    /// Scoped, throttled key a user hands to their own agent for imports...
    ApiKey,
}

impl TokenKind {
    fn prefix(self) -> &'static str {
        match self {
            TokenKind::Device => "evd_",
            TokenKind::ApiKey => "evk_",
        }
    }
}

#[model]
pub struct AccessToken {
    pub id: u64,
    pub user_id: u64,
    pub kind: TokenKind,
    pub name: String,
    #[serde(skip)]
    pub token_hash: String,
    pub hint: String,
    pub last_used_at: Option<Timestamp>,
    #[serde(skip)]
    pub apns_token: Option<String>,
    #[serde(skip)]
    #[default]
    pub apns_sandbox: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

/// A freshly minted token: the plaintext exists only here and in the one response that returns it...
pub struct NewToken {
    pub token: AccessToken,
    pub plaintext: String,
}

impl AccessToken {
    pub async fn issue(user: &User, kind: TokenKind, name: &str) -> laravel::Result<NewToken> {
        let secret = laravel::str::random(40);
        let plaintext = format!("{}{secret}", kind.prefix());
        let hint = format!("{}…{}", kind.prefix(), &secret[secret.len() - 4..]);

        let token = laravel::model::create!(AccessToken {
            user,
            kind,
            name,
            token_hash: Self::hash(&plaintext),
            hint,
        })
        .await?;

        Ok(NewToken { token, plaintext })
    }

    pub async fn find_by_plaintext(plaintext: &str) -> laravel::Result<Option<AccessToken>> {
        AccessToken::first_where(AccessToken::token_hash.eq(Self::hash(plaintext))).await
    }

    pub fn hash(plaintext: &str) -> String {
        hex::encode(Sha256::digest(plaintext.as_bytes()))
    }
}
