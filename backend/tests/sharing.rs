use app::models::{Photo, Reminder, ReminderMode, Storage, Track, TrackInvite, TrackMember, User};
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;

struct Shared {
    track: Track,
    owner: User,
    contributor: User,
}

async fn shared_track() -> laravel::Result<Shared> {
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let contributor = User::factory().create().await?;
    create!(TrackMember {
        track: &track,
        user: &contributor,
        reminder: Reminder::default(),
    })
    .await?;
    Ok(Shared {
        track,
        owner,
        contributor,
    })
}

async fn invite_code(app: &Application, track: &Track, owner: &User, body: serde_json::Value) -> String {
    let response = app
        .post(format!("/api/v1/tracks/{}/invites", track.id))
        .acting_as(owner)
        .json(body)
        .await;
    response.assert_created();
    response.json()["code"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn owners_invite_by_link_to_cloud_tracks_only(app: Application) -> laravel::Result<()> {
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;

    let response = app
        .post(format!("/api/v1/tracks/{}/invites", track.id))
        .acting_as(&owner)
        .json(json!({}))
        .await;
    response.assert_created().assert_json_missing_path("code_hash");
    let code = response.json()["code"].as_str().unwrap().to_owned();
    assert_eq!(code.len(), 9, "ABCD-EFGH");
    assert!(
        response.json()["url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/join/{code}"))
    );

    let device_track = Track::factory().create().await?;
    let device_owner = User::find_or_fail(device_track.user_id).await?;
    app.post(format!("/api/v1/tracks/{}/invites", device_track.id))
        .acting_as(&device_owner)
        .json(json!({}))
        .await
        .assert_unprocessable();

    Ok(())
}

#[laravel::test]
async fn anyone_with_the_code_sees_a_minimal_preview(app: Application) -> laravel::Result<()> {
    let shared = shared_track().await?;
    let code = invite_code(&app, &shared.track, &shared.owner, json!({})).await;

    let response = app.get(format!("/api/v1/invites/{}", code.to_lowercase())).await;
    response
        .assert_ok()
        .assert_json_path("track_name", shared.track.name.as_str())
        .assert_json_path("owner.name", shared.owner.name.as_str())
        .assert_json_path("members_count", 2)
        .assert_json_missing_path("owner.email")
        .assert_json_missing_path("track_id");

    app.get("/api/v1/invites/ZZZZ-ZZZZ").await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn accepting_joins_the_track_with_the_owners_reminder(app: Application) -> laravel::Result<()> {
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let owner_reminder = Reminder {
        mode: ReminderMode::Random,
        at: None,
        from: Some("08:00".into()),
        until: Some("20:00".into()),
        ..Default::default()
    };
    create!(TrackMember {
        track: &track,
        user: &owner,
        reminder: owner_reminder,
    })
    .await?;
    let code = invite_code(&app, &track, &owner, json!({ "max_uses": 2 })).await;
    let grandma = User::factory().create().await?;

    let response = app
        .post(format!("/api/v1/invites/{code}/accept"))
        .acting_as(&grandma)
        .await;
    response
        .assert_ok()
        .assert_json_path("role", "contributor")
        .assert_json_path("members_count", 2)
        .assert_json_path("reminder.mode", "random")
        .assert_json_path("notify_new_photos", true);

    // Accepting again is harmless and spends no use...
    app.post(format!("/api/v1/invites/{code}/accept"))
        .acting_as(&grandma)
        .await
        .assert_ok();
    let invite = TrackInvite::first_where(TrackInvite::track_id.eq(track.id))
        .await?
        .unwrap();
    assert_eq!(invite.uses, 1);

    let response = app.get("/api/v1/tracks").acting_as(&grandma).await;
    response
        .assert_ok()
        .assert_json_count(1)
        .assert_json_path("0.owner.name", owner.name.as_str());

    Ok(())
}

#[laravel::test]
async fn used_up_revoked_and_expired_invites_stop_working(app: Application) -> laravel::Result<()> {
    let shared = shared_track().await?;
    let single = invite_code(&app, &shared.track, &shared.owner, json!({ "max_uses": 1 })).await;
    let first = User::factory().create().await?;
    let second = User::factory().create().await?;

    app.post(format!("/api/v1/invites/{single}/accept"))
        .acting_as(&first)
        .await
        .assert_ok();
    app.post(format!("/api/v1/invites/{single}/accept"))
        .acting_as(&second)
        .await
        .assert_not_found();

    let revoked = invite_code(&app, &shared.track, &shared.owner, json!({})).await;
    let invite = TrackInvite::query().latest(TrackInvite::id).first().await?.unwrap();
    app.delete(format!("/api/v1/tracks/{}/invites/{}", shared.track.id, invite.id))
        .acting_as(&shared.owner)
        .await
        .assert_no_content();
    app.get(format!("/api/v1/invites/{revoked}")).await.assert_not_found();

    let expired = invite_code(&app, &shared.track, &shared.owner, json!({})).await;
    let mut invite = TrackInvite::query().latest(TrackInvite::id).first().await?.unwrap();
    update!(invite {
        expires_at: laravel::now().timestamp().minus(1.minutes())
    })
    .await?;
    app.get(format!("/api/v1/invites/{expired}")).await.assert_not_found();

    // Contributors can't hand out invites...
    app.post(format!("/api/v1/tracks/{}/invites", shared.track.id))
        .acting_as(&shared.contributor)
        .json(json!({}))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn contributors_add_photos_and_take_back_only_their_own(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let shared = shared_track().await?;
    let owners_photo = Photo::factory().for_(Photo::track, &shared.track).create().await?;

    let response = app
        .post(format!("/api/v1/tracks/{}/photos", shared.track.id))
        .acting_as(&shared.contributor)
        .attach("photo", Attachment::fake_image("leo.png", 32, 32))
        .form([("taken_on", "2025-03-14")])
        .await;
    response
        .assert_created()
        .assert_json_path("uploaded_by", shared.contributor.id);
    let theirs = response.json()["id"].as_str().unwrap().to_owned();

    // Editing follows the same rule as deleting...
    app.patch(format!("/api/v1/tracks/{}/photos/{}", shared.track.id, owners_photo.id))
        .acting_as(&shared.contributor)
        .json(serde_json::json!({ "note": "mine now" }))
        .await
        .assert_forbidden();
    app.patch(format!("/api/v1/tracks/{}/photos/{theirs}", shared.track.id))
        .acting_as(&shared.contributor)
        .json(serde_json::json!({ "note": "first day of school" }))
        .await
        .assert_ok()
        .assert_json_path("note", "first day of school");
    app.patch(format!("/api/v1/tracks/{}/photos/{theirs}", shared.track.id))
        .acting_as(&shared.owner)
        .json(serde_json::json!({ "note": "first day of school!" }))
        .await
        .assert_ok();

    app.delete(format!("/api/v1/tracks/{}/photos/{}", shared.track.id, owners_photo.id))
        .acting_as(&shared.contributor)
        .await
        .assert_forbidden();
    app.delete(format!("/api/v1/tracks/{}/photos/{theirs}", shared.track.id))
        .acting_as(&shared.contributor)
        .await
        .assert_no_content();

    Ok(())
}

#[laravel::test]
async fn contributors_change_their_own_settings_but_not_the_tracks(app: Application) -> laravel::Result<()> {
    let shared = shared_track().await?;

    app.patch(format!("/api/v1/tracks/{}", shared.track.id))
        .acting_as(&shared.contributor)
        .json(json!({ "name": "Mine now" }))
        .await
        .assert_forbidden();

    let response = app
        .patch(format!("/api/v1/tracks/{}", shared.track.id))
        .acting_as(&shared.contributor)
        .json(json!({ "reminder": { "mode": "off" }, "notify_new_photos": false, "position": 3 }))
        .await;
    response
        .assert_ok()
        .assert_json_path("reminder.mode", "off")
        .assert_json_path("notify_new_photos", false)
        .assert_json_path("position", 3);

    // The owner's view is untouched...
    let response = app
        .get(format!("/api/v1/tracks/{}", shared.track.id))
        .acting_as(&shared.owner)
        .await;
    response
        .assert_ok()
        .assert_json_path("reminder.mode", "fixed")
        .assert_json_path("role", "owner");

    Ok(())
}

#[laravel::test]
async fn shared_tracks_stay_on_everyday_cloud(app: Application) -> laravel::Result<()> {
    let shared = shared_track().await?;

    app.patch(format!("/api/v1/tracks/{}", shared.track.id))
        .acting_as(&shared.owner)
        .json(json!({ "storage": "photos" }))
        .await
        .assert_unprocessable();

    Ok(())
}

#[laravel::test]
async fn a_track_moves_to_the_cloud_once_every_photo_is_uploaded(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let track = Track::factory().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let photo = create!(Photo {
        track: &track,
        taken_on: laravel::time::today(),
        captured_at: laravel::now(),
        source: app::models::Source::Camera,
        device_ref: "PHAsset/1",
    })
    .await?;

    app.patch(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&owner)
        .json(json!({ "storage": "everyday_cloud" }))
        .await
        .assert_unprocessable();

    app.put(format!("/api/v1/tracks/{}/photos/{}/blob", track.id, photo.id))
        .acting_as(&owner)
        .attach("photo", Attachment::fake_image("1.png", 32, 32))
        .await
        .assert_ok()
        .assert_json_path("has_blob", true);

    // Mid-move, the uploaded copy must not bounce back through the inbox...
    app.get("/api/v1/inbox")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("remaining", 0);

    app.patch(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&owner)
        .json(json!({ "storage": "everyday_cloud" }))
        .await
        .assert_ok();
    assert_eq!(Track::find_or_fail(track.id).await?.storage, Storage::EverydayCloud);

    // And on to another storage: the app finds the photos in the inbox and saves them there...
    app.patch(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&owner)
        .json(json!({ "storage": "icloud" }))
        .await
        .assert_ok();
    assert_eq!(Photo::find_or_fail(photo.id).await?.device_ref, None);
    app.get("/api/v1/inbox")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);

    Ok(())
}

#[laravel::test]
async fn a_track_cannot_leave_its_photos_in_the_old_storage(app: Application) -> laravel::Result<()> {
    let track = Track::factory().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let edit = async |storage: &str| {
        app.patch(format!("/api/v1/tracks/{}", track.id))
            .acting_as(&owner)
            .json(json!({ "storage": storage }))
            .await
    };

    edit("google_drive").await.assert_ok();
    create!(Photo {
        track: &track,
        taken_on: laravel::time::today(),
        captured_at: laravel::now(),
        source: app::models::Source::Camera,
        device_ref: "drive/1",
    })
    .await?;
    edit("google_drive").await.assert_ok();
    edit("icloud").await.assert_unprocessable();

    Ok(())
}

#[laravel::test]
async fn members_see_each_other_without_emails(app: Application) -> laravel::Result<()> {
    let shared = shared_track().await?;

    let response = app
        .get(format!("/api/v1/tracks/{}/members", shared.track.id))
        .acting_as(&shared.contributor)
        .await;
    response
        .assert_ok()
        .assert_json_count(2)
        .assert_json_path("0.role", "owner")
        .assert_json_path("1.role", "contributor")
        .assert_json_path("1.user.id", shared.contributor.id)
        .assert_json_missing_path("1.user.email");

    Ok(())
}

#[laravel::test]
async fn leaving_or_being_removed_keeps_the_photos(app: Application) -> laravel::Result<()> {
    let shared = shared_track().await?;
    let mut photo = Photo::factory().for_(Photo::track, &shared.track).create().await?;
    update!(photo {
        uploaded_by: Some(shared.contributor.id)
    })
    .await?;
    let other = User::factory().create().await?;
    let other_member = create!(TrackMember {
        track: &shared.track,
        user: &other,
        reminder: Reminder::default(),
    })
    .await?;
    let membership = TrackMember::of(&shared.contributor, &shared.track).await?.unwrap();

    // A contributor can't remove someone else...
    app.delete(format!(
        "/api/v1/tracks/{}/members/{}",
        shared.track.id, other_member.id
    ))
    .acting_as(&shared.contributor)
    .await
    .assert_forbidden();

    app.delete(format!("/api/v1/tracks/{}/members/{}", shared.track.id, membership.id))
        .acting_as(&shared.owner)
        .await
        .assert_no_content();
    app.get(format!("/api/v1/tracks/{}", shared.track.id))
        .acting_as(&shared.contributor)
        .await
        .assert_not_found();
    assert_eq!(
        Photo::find_or_fail(photo.id).await?.uploaded_by,
        Some(shared.contributor.id)
    );

    // Leaving works the same way...
    app.delete(format!(
        "/api/v1/tracks/{}/members/{}",
        shared.track.id, other_member.id
    ))
    .acting_as(&other)
    .await
    .assert_no_content();

    Ok(())
}

#[laravel::test]
async fn the_owner_cannot_leave_their_own_track(app: Application) -> laravel::Result<()> {
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let own_row = create!(TrackMember {
        track: &track,
        user: &owner,
        reminder: Reminder::default(),
    })
    .await?;

    app.delete(format!("/api/v1/tracks/{}/members/{}", track.id, own_row.id))
        .acting_as(&owner)
        .await
        .assert_unprocessable();

    Ok(())
}

#[laravel::test]
async fn deleting_a_contributor_account_keeps_their_photos(app: Application) -> laravel::Result<()> {
    let shared = shared_track().await?;
    let mut photo = Photo::factory().for_(Photo::track, &shared.track).create().await?;
    update!(photo {
        uploaded_by: Some(shared.contributor.id)
    })
    .await?;

    app.delete("/api/v1/me")
        .acting_as(&shared.contributor)
        .await
        .assert_no_content();

    let photo = Photo::find_or_fail(photo.id).await?;
    assert_eq!(photo.uploaded_by, None);

    Ok(())
}
