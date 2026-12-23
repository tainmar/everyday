use laravel::db::Condition;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{AccessToken, Photo, Track, User};

/// Pictures an agent asked for, to look at or turn into a video. Everyday Cloud tracks are ready at
/// once. Otherwise the pictures are on the person's phone: they approve the request there, and the
/// phone sends temporary copies that are erased when the export expires.
#[model]
pub struct Export {
    pub id: Uuid,
    pub track_id: Uuid,
    pub user_id: u64,
    pub access_token_id: u64,
    pub approved_at: Option<Timestamp>,
    pub declined_at: Option<Timestamp>,
    pub expires_at: Timestamp,
    pub files_purged_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub track: BelongsTo<Track>,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub access_token: BelongsTo<AccessToken>,
    #[has_many]
    pub frames: HasMany<ExportPhoto>,
}

impl Export {
    pub fn directory(&self) -> String {
        format!("exports/{}/{}", self.user_id, self.id)
    }

    /// Its copies can still be used. The same rule as `is_open`, for queries.
    pub fn open() -> Condition {
        Export::declined_at.is_null()
            & Export::files_purged_at.is_null()
            & Export::expires_at.gt(laravel::now().timestamp())
    }

    pub fn is_open(&self) -> bool {
        self.declined_at.is_none() && self.files_purged_at.is_none() && !self.expires_at.is_past()
    }
}

#[model]
pub struct ExportPhoto {
    pub id: u64,
    pub export_id: Uuid,
    pub photo_id: Uuid,
    pub path: Option<String>,
    pub byte_size: Option<i64>,
    #[default]
    pub is_missing: bool,

    #[belongs_to]
    pub export: BelongsTo<Export>,
    #[belongs_to]
    pub photo: BelongsTo<Photo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportStatus {
    WaitingForApproval,
    Copying,
    Ready,
    Declined,
    Expired,
}
