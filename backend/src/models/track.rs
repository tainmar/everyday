use laravel::auth::policy;
use laravel::db::{self, Builder};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use crate::models::{Photo, TrackInvite, TrackMember, User};

/// What the track follows; the iOS app picks a face or animal landmark detector from it...
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    Person,
    Pet,
    Other,
}

/// Where the image bytes live. Only `everyday_cloud` keeps them on this server; the others keep
/// metadata here and the pixels in the user's own storage...
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Storage {
    EverydayCloud,
    Photos,
    Icloud,
    GoogleDrive,
}

impl Storage {
    pub fn is_on_server(self) -> bool {
        self == Storage::EverydayCloud
    }
}

/// Alignment guides drawn over the camera, as fractions of the frame (0 = top/left, 1 = bottom/right)...
#[laravel::input]
#[derive(Clone, Debug, PartialEq, Serialize, db::Json)]
pub struct Guides {
    #[validate(between(0.0, 1.0))]
    pub center_x: f64,
    #[validate(between(0.0, 1.0))]
    pub eyes_y: f64,
    #[validate(between(0.0, 1.0), gt(eyes_y))]
    pub mouth_y: f64,
    pub visible: bool,
}

impl Default for Guides {
    fn default() -> Self {
        Guides {
            center_x: 0.5,
            eyes_y: 0.42,
            mouth_y: 0.64,
            visible: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ReminderMode {
    Off,
    Fixed,
    Random,
}

/// Reminders are scheduled on-device as local notifications; the server only keeps the settings so
/// they follow the user across devices and reinstalls. Times are "HH:mm" in the track's timezone...
#[laravel::input]
#[derive(Clone, Debug, PartialEq, Serialize, db::Json)]
pub struct Reminder {
    pub mode: ReminderMode,
    #[validate(required_if(mode, "fixed"), regex(r"\A([01]\d|2[0-3]):[0-5]\d\z"))]
    pub at: Option<String>,
    #[validate(required_if(mode, "random"), regex(r"\A([01]\d|2[0-3]):[0-5]\d\z"))]
    pub from: Option<String>,
    #[validate(required_if(mode, "random"), regex(r"\A([01]\d|2[0-3]):[0-5]\d\z"))]
    pub until: Option<String>,
    /// ISO weekdays, 1 = Monday ... 7 = Sunday. Empty means every day...
    #[serde(default)]
    #[validate(max_items(7), each(between(1, 7)), distinct)]
    pub weekdays: Vec<u8>,
}

impl Default for Reminder {
    fn default() -> Self {
        Reminder {
            mode: ReminderMode::Fixed,
            at: Some("09:00".into()),
            from: None,
            until: None,
            weekdays: Vec::new(),
        }
    }
}

#[model]
pub struct Track {
    pub id: Uuid,
    pub user_id: u64,
    pub name: String,
    #[default]
    pub subject: Subject,
    #[default]
    pub storage: Storage,
    pub guides: Guides,
    #[default]
    pub timezone: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// Soft delete: the row is kept for good once set; only the stored images are erased.
    pub deleted_at: Option<Timestamp>,
    /// When the images went (7 days after `deleted_at`, or at once when erased). No restore after.
    #[serde(skip)]
    pub files_purged_at: Option<Timestamp>,

    /// The owner. Everyone else who can add photos has a row in `members`.
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many]
    pub photos: HasMany<Photo>,
    /// Without Recently Deleted.
    #[has_many(filter = Photo::deleted_at.is_null())]
    pub live_photos: HasMany<Photo>,
    #[has_many]
    pub members: HasMany<TrackMember>,
    #[has_many]
    pub invites: HasMany<TrackInvite>,
}

impl Track {
    pub fn blob_directory(&self) -> String {
        format!("users/{}/tracks/{}", self.user_id, self.id)
    }

    /// The order of the player: a day can hold any number of photos, so (day, moment, id).
    pub fn playback(&self, from: Option<Date>, to: Option<Date>) -> Builder<Photo> {
        self.live_photos()
            .filter(from.map(|day| Photo::taken_on.ge(day)))
            .filter(to.map(|day| Photo::taken_on.le(day)))
            .order_by(Photo::taken_on)
            .order_by(Photo::captured_at)
            .order_by(Photo::id)
    }

    /// Their own tracks and the ones they joined, oldest first, without Recently Deleted.
    pub async fn visible_to(user: &User) -> laravel::Result<Vec<Track>> {
        let joined = TrackMember::query()
            .filter(TrackMember::user_id.eq(user.id))
            .pluck(TrackMember::track_id)
            .await?;
        Track::query()
            .filter((Track::user_id.eq(user.id) | Track::id.is_in(&joined)) & Track::deleted_at.is_null())
            .order_by(Track::created_at)
            .get()
            .await
    }
}

pub struct TrackPolicy;

#[policy]
impl TrackPolicy {
    /// Settings, guides, invites, members and deletion belong to the owner alone.
    pub fn manage(user: &User, track: &Track) -> bool {
        user.id == track.user_id
    }
}

#[factory(Track)]
pub struct TrackFactory;

impl TrackFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Track> {
        create!(Track {
            user: User::factory(),
            name: fake.first_name(),
            guides: Guides::default(),
        })
    }

    pub fn on_server(self) -> Self {
        self.state(|track, _| track.storage(Storage::EverydayCloud))
    }
}
