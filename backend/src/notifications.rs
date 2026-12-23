use laravel::cache;
use laravel::prelude::*;
use serde_json::json;

use crate::models::{AccessToken, Photo, TokenKind, Track, TrackMember, User};
use crate::services::push::{Alert, Delivery, Push};

/// Tells everyone else on a shared track that a photo arrived. Everyone gets a silent push, so
/// their phone drops today's reminder ("whoever is with them" took it already); people who keep
/// alerts on also see "Ada added a photo", at most once per track every 10 minutes.
/// Backfilled photos (older than yesterday) notify no one: an agent importing 3,000 old photos
/// must not light up the family's phones.
pub async fn photo_added(track: &Track, photo: &Photo, by: &User) -> laravel::Result<()> {
    let today = laravel::time::today();
    if photo.taken_on < today.minus(1.days()) || photo.taken_on > today.plus(1.days()) {
        return Ok(());
    }

    let members = track.members().filter(TrackMember::user_id.ne(by.id)).get().await?;
    let mut recipients: Vec<(u64, bool)> = members
        .iter()
        .map(|member| (member.user_id, member.notify_new_photos))
        .collect();
    if track.user_id != by.id && !recipients.iter().any(|(id, _)| *id == track.user_id) {
        recipients.push((track.user_id, true));
    }
    if recipients.is_empty() {
        return Ok(());
    }

    let body = format!("{} added a photo to {}.", display_name(by), track.name);
    let data = json!({
        "type": "photo.added",
        "track_id": track.id,
        "photo_id": photo.id,
        "taken_on": photo.taken_on,
    });

    let mut deliveries = Vec::new();
    for (user_id, wants_alerts) in recipients {
        let alert =
            wants_alerts && cache::add(&format!("push:photo:{}:{user_id}", track.id), true, 10.minutes()).await?;
        let alert = alert.then(|| Alert {
            title: track.name.clone(),
            body: body.clone(),
        });
        deliveries.extend(deliveries_for(user_id, alert, track, &data).await?);
    }
    laravel::resolve::<Push>().await?.send(deliveries)
}

pub async fn member_joined(track: &Track, member: &User) -> laravel::Result<()> {
    let alert = Alert {
        title: track.name.clone(),
        body: format!("{} joined {}.", display_name(member), track.name),
    };
    let data = json!({ "type": "member.joined", "track_id": track.id });
    let deliveries = deliveries_for(track.user_id, Some(alert), track, &data).await?;
    laravel::resolve::<Push>().await?.send(deliveries)
}

/// An agent asked for pictures that live on this person's phone; nothing is sent until they say yes.
/// At most one alert every 10 minutes, so a looping agent can't light up the phone.
pub async fn export_requested(user: &User, track: &Track, key: &AccessToken, photos: i64) -> laravel::Result<()> {
    let alert = cache::add(&format!("push:export:{}", user.id), true, 10.minutes())
        .await?
        .then(|| Alert {
            title: format!("{} is asking for photos", key.name),
            body: format!(
                "{photos} photos of {}. Open Everyday to send them or decline.",
                track.name
            ),
        });
    let data = json!({ "type": "export.requested", "track_id": track.id });
    let deliveries = deliveries_for(user.id, alert, track, &data).await?;
    laravel::resolve::<Push>().await?.send(deliveries)
}

async fn deliveries_for(
    user_id: u64,
    alert: Option<Alert>,
    track: &Track,
    data: &serde_json::Value,
) -> laravel::Result<Vec<Delivery>> {
    let devices = AccessToken::query()
        .filter(
            AccessToken::user_id.eq(user_id)
                & AccessToken::kind.eq(TokenKind::Device)
                & AccessToken::apns_token.is_not_null(),
        )
        .get()
        .await?;
    Ok(devices
        .into_iter()
        .filter_map(|device| {
            Some(Delivery {
                access_token_id: device.id,
                user_id,
                device_token: device.apns_token?,
                sandbox: device.apns_sandbox,
                alert: alert.clone(),
                thread: track.id.to_string(),
                data: data.clone(),
            })
        })
        .collect())
}

fn display_name(user: &User) -> &str {
    if user.name.is_empty() { "Someone" } else { &user.name }
}
