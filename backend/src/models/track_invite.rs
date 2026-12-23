use laravel::model::{BelongsTo, create, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{Track, User};

/// No 0/O, 1/I/L or U: codes get read aloud and typed from a screenshot.
const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTVWXYZ23456789";
const CODE_LENGTH: usize = 8;

#[model]
pub struct TrackInvite {
    pub id: u64,
    pub track_id: Uuid,
    pub created_by: u64,
    #[serde(skip)]
    pub code_hash: String,
    pub hint: String,
    pub expires_at: Timestamp,
    pub max_uses: Option<i32>,
    #[default]
    pub uses: i32,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub track: BelongsTo<Track>,
}

pub struct NewInvite {
    pub invite: TrackInvite,
    /// `ABCD-EFGH`; exists only in the response that creates the invite.
    pub code: String,
}

impl TrackInvite {
    pub async fn issue(track: &Track, by: &User, days: i64, max_uses: Option<i32>) -> laravel::Result<NewInvite> {
        let code = generate_code();
        let invite = create!(TrackInvite {
            track,
            created_by: by.id,
            code_hash: hash(&code),
            hint: format!("…{}", &code[CODE_LENGTH - 3..]),
            expires_at: laravel::now().timestamp().plus(days.days()),
            max_uses,
        })
        .await?;
        Ok(NewInvite {
            invite,
            code: format!("{}-{}", &code[..4], &code[4..]),
        })
    }

    /// Finds an invite that can still be accepted: not revoked, not expired, not used up.
    pub async fn usable(code: &str) -> laravel::Result<Option<TrackInvite>> {
        let normalized = normalize(code);
        if normalized.len() != CODE_LENGTH {
            return Ok(None);
        }
        let invite = TrackInvite::first_where(TrackInvite::code_hash.eq(hash(&normalized))).await?;
        Ok(invite.filter(TrackInvite::is_usable))
    }

    pub fn is_usable(&self) -> bool {
        self.revoked_at.is_none() && !self.expires_at.is_past() && self.max_uses.is_none_or(|max| self.uses < max)
    }
}

fn generate_code() -> String {
    // Hash fresh randomness into uniform bytes, then reject the top of the range to avoid modulo bias.
    let limit = (256 / ALPHABET.len() * ALPHABET.len()) as u8;
    let mut code = String::with_capacity(CODE_LENGTH);
    while code.len() < CODE_LENGTH {
        for byte in Sha256::digest(laravel::str::random(32).as_bytes()) {
            if byte < limit && code.len() < CODE_LENGTH {
                code.push(ALPHABET[byte as usize % ALPHABET.len()] as char);
            }
        }
    }
    code
}

fn normalize(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn hash(code: &str) -> String {
    hex::encode(Sha256::digest(code.as_bytes()))
}
