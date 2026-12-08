use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Reminder, Track, User};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Contributor,
}

/// What is personal about a track: each person sets their own reminder, list position and alerts.
/// The owner has a row too; their ownership itself is `tracks.user_id`.
#[model]
pub struct TrackMember {
    pub id: u64,
    pub track_id: Uuid,
    pub user_id: u64,
    pub reminder: Reminder,
    #[default]
    pub position: i32,
    #[default]
    pub notify_new_photos: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub track: BelongsTo<Track>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl TrackMember {
    pub async fn of(user: &User, track: &Track) -> laravel::Result<Option<TrackMember>> {
        TrackMember::first_where(TrackMember::track_id.eq(track.id) & TrackMember::user_id.eq(user.id)).await
    }

    /// `None` means the track is not this user's to see.
    pub async fn role_of(user: &User, track: &Track) -> laravel::Result<Option<Role>> {
        if track.user_id == user.id {
            return Ok(Some(Role::Owner));
        }
        Ok(Self::of(user, track).await?.map(|_| Role::Contributor))
    }
}
