use laravel::db;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Sometimes;
use serde::Serialize;

use crate::models::{Guides, Photo, Reminder, Role, Storage, Subject, Track, TrackMember, TrackPolicy, User};
use crate::trash;

#[laravel::input(fills = Track)]
#[validate(authenticated)]
pub struct NewTrack {
    /// Lets the app create tracks offline and sync later without duplicates...
    #[fill(skip)]
    pub id: Option<Uuid>,
    #[validate(required, max_length(100))]
    pub name: String,
    pub subject: Sometimes<Subject>,
    pub storage: Sometimes<Storage>,
    #[serde(default)]
    pub guides: Guides,
    #[validate(timezone)]
    pub timezone: Sometimes<String>,
    #[fill(skip)]
    #[serde(default)]
    pub reminder: Reminder,
    #[fill(skip)]
    #[serde(default)]
    pub position: i32,
    #[fill(skip)]
    #[serde(default = "alerts_on")]
    pub notify_new_photos: bool,
}

fn alerts_on() -> bool {
    true
}

/// Track settings (owner only) and personal settings (anyone on the track) share one endpoint, so
/// the app saves an edit screen in a single request.
#[laravel::input(fills = Track)]
#[validate(authenticated)]
pub struct EditTrack {
    #[validate(required, max_length(100))]
    pub name: Sometimes<String>,
    pub subject: Sometimes<Subject>,
    pub storage: Sometimes<Storage>,
    pub guides: Sometimes<Guides>,
    #[validate(timezone)]
    pub timezone: Sometimes<String>,
    #[fill(skip)]
    pub reminder: Sometimes<Reminder>,
    #[fill(skip)]
    pub position: Sometimes<i32>,
    #[fill(skip)]
    pub notify_new_photos: Sometimes<bool>,
}

impl EditTrack {
    fn changes_track_settings(&self) -> bool {
        !(self.name.is_missing()
            && self.subject.is_missing()
            && self.storage.is_missing()
            && self.guides.is_missing()
            && self.timezone.is_missing())
    }

    fn changes_personal_settings(&self) -> bool {
        !(self.reminder.is_missing() && self.position.is_missing() && self.notify_new_photos.is_missing())
    }
}

/// Never the full `User`: other members must not see each other's email addresses.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Person {
    pub id: u64,
    pub name: String,
}

impl From<&User> for Person {
    fn from(user: &User) -> Self {
        Person {
            id: user.id,
            name: user.name.clone(),
        }
    }
}

/// A track as one person sees it: the shared settings plus their own reminder, position and alerts.
#[derive(Serialize)]
pub struct TrackResource {
    #[serde(flatten)]
    pub track: Track,
    pub role: Role,
    pub owner: Person,
    pub members_count: usize,
    pub reminder: Reminder,
    pub position: i32,
    pub notify_new_photos: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<TrackResource>>> {
    let joined = TrackMember::query()
        .filter(TrackMember::user_id.eq(user.id))
        .pluck(TrackMember::track_id)
        .await?;
    let tracks = Track::query()
        .filter((Track::user_id.eq(user.id) | Track::id.is_in(&joined)) & Track::deleted_at.is_null())
        .order_by(Track::created_at)
        .get()
        .await?;

    let mut resources = resources(&user, tracks).await?;
    resources.sort_by_key(|resource| resource.position);
    Ok(Json(resources))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NewTrack>,
) -> laravel::Result<Created<TrackResource>> {
    if let Some(id) = input.id
        && let Some(existing) = Track::find(id).await?
    {
        laravel::abort_if(existing.user_id != user.id, 409)?;
        return Ok(Created(resource(&user, existing).await?));
    }

    let id = input.id.unwrap_or_else(laravel::str::uuid7);
    let (reminder, position, notify_new_photos) = (input.reminder.clone(), input.position, input.notify_new_photos);
    // One transaction, so a crash between the two inserts can't leave a track with no owner row...
    let created = db::transaction(async |_| {
        let track = create!(Track {
            id,
            user: &user,
            ..input
        })
        .await?;
        create!(TrackMember {
            track: &track,
            user: &user,
            reminder,
            position,
            notify_new_photos,
        })
        .await?;
        Ok(track)
    })
    .await;
    let track = match created {
        Ok(track) => track,
        // A retry that raced past the lookup above...
        Err(error) if db::is_unique_violation(&error) => {
            let existing = Track::find_or_fail(id).await?;
            laravel::abort_if(existing.user_id != user.id, 409)?;
            existing
        }
        Err(error) => return Err(error),
    };

    Ok(Created(resource(&user, track).await?))
}

pub async fn show(Authenticated(user): Authenticated<User>, track: Track) -> laravel::Result<Json<TrackResource>> {
    authorize(&user, &track).await?;
    Ok(Json(resource(&user, track).await?))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut track: Track,
    Valid(input): Valid<EditTrack>,
) -> laravel::Result<Json<TrackResource>> {
    let role = authorize(&user, &track).await?;

    if input.changes_track_settings() {
        laravel::abort_if(role != Role::Owner, 403)?;
        if let Some(storage) = input.storage.present() {
            ensure_storage_can_change(&track, *storage).await?;
        }
    }

    if input.changes_personal_settings() {
        let mut member = match TrackMember::of(&user, &track).await? {
            Some(member) => member,
            None => {
                create!(TrackMember {
                    track: &track,
                    user: &user,
                    reminder: Reminder::default(),
                })
                .await?
            }
        };
        let mut changes = member.update();
        if let Some(reminder) = input.reminder.present() {
            changes = changes.reminder(reminder.clone());
        }
        if let Some(position) = input.position.present() {
            changes = changes.position(*position);
        }
        if let Some(notify) = input.notify_new_photos.present() {
            changes = changes.notify_new_photos(*notify);
        }
        changes.await?;
    }

    if input.changes_track_settings() {
        update!(track { ..input }).await?;
    }

    Ok(Json(resource(&user, track).await?))
}

#[laravel::query]
pub struct Deletion {
    /// Skip Recently Deleted and erase now. Also how an item already in Recently Deleted is erased.
    #[default = false]
    pub permanently: bool,
}

/// Moves the track to Recently Deleted: it disappears for everyone on it, and comes back whole
/// (photos, members) if restored within 7 days. The row itself is never deleted.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mut track: Track,
    Query(deletion): Query<Deletion>,
) -> laravel::Result<NoContent> {
    // Not `authorize`: erasing must still work on a track that is already in Recently Deleted...
    laravel::abort_unless(TrackPolicy::manage(&user, &track), 404)?;

    if deletion.permanently {
        trash::purge_track(track).await?;
    } else {
        trash::trash_track(&mut track).await?;
    }
    Ok(NoContent)
}

/// Other users' tracks answer 404, not 403, so their IDs can't be probed...
/// Tracks in Recently Deleted are hidden from every route but restore and erase.
pub async fn authorize(user: &User, track: &Track) -> laravel::Result<Role> {
    laravel::abort_if(track.deleted_at.is_some(), 404)?;
    TrackMember::role_of(user, track).await?.or_abort(404)
}

/// Members learn the track exists, so owner-only actions answer 403 to them.
pub async fn authorize_owner(user: &User, track: &Track) -> laravel::Result<()> {
    authorize(user, track).await?;
    laravel::abort_unless(TrackPolicy::manage(user, track), 403)
}

/// Shared tracks must live on Everyday Cloud (contributors can't write to the owner's Photos,
/// iCloud or Drive), and a track only moves there once every photo's pixels have been uploaded.
async fn ensure_storage_can_change(track: &Track, to: Storage) -> laravel::Result<()> {
    if to == track.storage {
        return Ok(());
    }
    if to.is_on_server() {
        let missing = track
            .photos()
            .filter(Photo::blob_path.is_null() & Photo::deleted_at.is_null())
            .count()
            .await?;
        if missing > 0 {
            laravel::abort!(
                422,
                "{missing} photos still need uploading before this track can move to Everyday Cloud."
            );
        }
    } else if contributors(track).await? > 0 {
        laravel::abort!(
            422,
            "Shared tracks stay on Everyday Cloud. Remove the other members first."
        );
    }
    Ok(())
}

pub async fn contributors(track: &Track) -> laravel::Result<u64> {
    track
        .members()
        .filter(TrackMember::user_id.ne(track.user_id))
        .count()
        .await
}

pub async fn resource(user: &User, track: Track) -> laravel::Result<TrackResource> {
    let mut resources = resources(user, vec![track]).await?;
    Ok(resources.remove(0))
}

async fn resources(user: &User, tracks: Vec<Track>) -> laravel::Result<Vec<TrackResource>> {
    let ids: Vec<Uuid> = tracks.iter().map(|track| track.id).collect();
    let owner_ids: Vec<u64> = tracks.iter().map(|track| track.user_id).collect();
    let members = TrackMember::query()
        .filter(TrackMember::track_id.is_in(&ids))
        .get()
        .await?;
    let owners = User::query().filter(User::id.is_in(&owner_ids)).get().await?;

    Ok(tracks
        .into_iter()
        .map(|track| {
            let mine = members
                .iter()
                .find(|member| member.track_id == track.id && member.user_id == user.id);
            let contributors = members
                .iter()
                .filter(|member| member.track_id == track.id && member.user_id != track.user_id)
                .count();
            TrackResource {
                role: if track.user_id == user.id {
                    Role::Owner
                } else {
                    Role::Contributor
                },
                owner: owners
                    .iter()
                    .find(|owner| owner.id == track.user_id)
                    .map(Person::from)
                    .unwrap_or_default(),
                members_count: contributors + 1,
                reminder: mine.map(|member| member.reminder.clone()).unwrap_or_default(),
                position: mine.map_or(0, |member| member.position),
                notify_new_photos: mine.is_none_or(|member| member.notify_new_photos),
                track,
            }
        })
        .collect())
}
