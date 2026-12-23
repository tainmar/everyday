use laravel::db;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};

use crate::models::Track;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Camera,
    Library,
    Api,
}

#[laravel::input]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Point {
    #[validate(between(0.0, 1.0))]
    pub x: f64,
    #[validate(between(0.0, 1.0))]
    pub y: f64,
}

/// Landmarks found on-device (Vision), normalized to the original image with a top-left origin.
/// `left_eye` is the eye on the image's left side, whichever eye of the subject that is.
/// Playback derives a similarity transform from them, so the original pixels are never rewritten...
#[laravel::input]
#[derive(Clone, Debug, PartialEq, Serialize, db::Json)]
pub struct Alignment {
    pub left_eye: Point,
    pub right_eye: Point,
    pub mouth: Option<Point>,
    #[validate(between(0.0, 1.0))]
    pub confidence: f64,
    #[validate(max_length(32))]
    pub detector: String,
    /// Set when the user nudged the result by hand, so re-detection never overwrites it...
    #[serde(default)]
    pub manual: bool,
}

impl Alignment {
    /// The same rule as the app's `AlignmentMath.isPlausible`: eyes almost touching, or tilted past
    /// 60°, would make the frame jump instead of steadying it.
    pub fn is_plausible(&self) -> bool {
        let dx = self.right_eye.x - self.left_eye.x;
        let dy = self.right_eye.y - self.left_eye.y;
        self.confidence >= 0.3 && dx.hypot(dy) >= 0.02 && dy.atan2(dx).abs() <= std::f64::consts::FRAC_PI_3
    }
}

#[model]
pub struct Photo {
    pub id: Uuid,
    pub track_id: Uuid,
    pub taken_on: Date,
    pub captured_at: Timestamp,
    pub source: Source,
    pub uploaded_by: Option<u64>,
    #[serde(skip)]
    pub blob_path: Option<String>,
    pub content_type: Option<String>,
    pub byte_size: Option<i64>,
    pub device_ref: Option<String>,
    pub alignment: Option<Alignment>,
    pub note: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// Soft delete: the row is kept for good once set; only the stored image is erased.
    pub deleted_at: Option<Timestamp>,
    /// When the image went (7 days after `deleted_at`, or at once when erased). No restore after.
    #[serde(skip)]
    pub files_purged_at: Option<Timestamp>,

    #[belongs_to]
    pub track: BelongsTo<Track>,
}

impl Photo {
    /// Eyes found well enough to hold the frame steady.
    pub fn has_usable_face(&self) -> bool {
        self.alignment.as_ref().is_some_and(Alignment::is_plausible)
    }
}

#[factory(Photo)]
pub struct PhotoFactory;

impl PhotoFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Photo> {
        create!(Photo {
            track: Track::factory(),
            taken_on: fake.past_date(8.years()),
            captured_at: laravel::now(),
            source: Source::Camera,
        })
    }
}
