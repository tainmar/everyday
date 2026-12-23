use app::models::{Photo, Reminder, Track, TrackMember, User};
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;

async fn cloud_track_with_photo(app: &Application) -> laravel::Result<(Track, User, Photo)> {
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&owner)
        .attach("photo", Attachment::fake_image("p.png", 16, 16))
        .form([("taken_on", "2025-03-14")])
        .await
        .assert_created();
    let photo = Photo::first_where(Photo::track_id.eq(track.id)).await?.unwrap();
    Ok((track, owner, photo))
}

async fn age(days: i64, track: Option<&mut Track>, photo: Option<&mut Photo>) -> laravel::Result<()> {
    let when = Some(laravel::now().timestamp().minus(days.days()));
    if let Some(track) = track {
        update!(track { deleted_at: when }).await?;
    }
    if let Some(photo) = photo {
        update!(photo { deleted_at: when }).await?;
    }
    Ok(())
}

#[laravel::test]
async fn a_deleted_track_waits_seven_days_and_comes_back_whole(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (track, owner, photo) = cloud_track_with_photo(&app).await?;

    app.delete(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&owner)
        .await
        .assert_no_content();

    app.get("/api/v1/tracks").acting_as(&owner).await.assert_json_count(0);
    app.get(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&owner)
        .await
        .assert_not_found();
    disk.assert_exists(photo.blob_path.as_deref().unwrap()).await;

    let response = app.get("/api/v1/recently-deleted").acting_as(&owner).await;
    response
        .assert_ok()
        .assert_json_count_at("tracks", 1)
        .assert_json_path("tracks.0.photos_count", 1);
    let listed = &response.json()["tracks"][0];
    let deleted_at = listed["deleted_at"]
        .as_str()
        .unwrap()
        .parse::<laravel::time::Timestamp>()
        .unwrap();
    let purges_at = listed["purges_at"]
        .as_str()
        .unwrap()
        .parse::<laravel::time::Timestamp>()
        .unwrap();
    assert_eq!(purges_at, deleted_at.plus(7.days()));

    app.post(format!("/api/v1/tracks/{}/restore", track.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("deleted_at", serde_json::Value::Null);
    let response = app
        .get(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&owner)
        .await;
    response.assert_ok().assert_json_count_at("data", 1);

    Ok(())
}

#[laravel::test]
async fn a_deleted_cloud_photo_can_be_restored(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let (track, owner, photo) = cloud_track_with_photo(&app).await?;

    app.delete(format!("/api/v1/tracks/{}/photos/{}", track.id, photo.id))
        .acting_as(&owner)
        .await
        .assert_no_content();

    let response = app
        .get(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&owner)
        .await;
    response.assert_json_count_at("data", 0);
    app.get(format!("/api/v1/tracks/{}/photos/{}", track.id, photo.id))
        .acting_as(&owner)
        .await
        .assert_not_found();

    let response = app.get("/api/v1/recently-deleted").acting_as(&owner).await;
    response.assert_json_count_at("photos", 1);
    assert!(
        response.json()["photos"][0]["download_url"].is_string(),
        "thumbnails still load"
    );

    app.post(format!("/api/v1/tracks/{}/photos/{}/restore", track.id, photo.id))
        .acting_as(&owner)
        .await
        .assert_ok();
    let response = app
        .get(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&owner)
        .await;
    response.assert_json_count_at("data", 1);

    Ok(())
}

#[laravel::test]
async fn device_storage_photos_cannot_be_restored(app: Application) -> laravel::Result<()> {
    let track = Track::factory().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let photo = Photo::factory().for_(Photo::track, &track).create().await?;

    app.delete(format!("/api/v1/tracks/{}/photos/{}", track.id, photo.id))
        .acting_as(&owner)
        .await
        .assert_no_content();

    let photo = Photo::find_or_fail(photo.id).await?;
    assert!(photo.deleted_at.is_some() && photo.files_purged_at.is_some());
    app.post(format!("/api/v1/tracks/{}/photos/{}/restore", track.id, photo.id))
        .acting_as(&owner)
        .await
        .assert_status(410);

    Ok(())
}

#[laravel::test]
async fn the_hourly_purge_erases_only_the_images_older_than_seven_days(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (mut old_track, owner, old_photo) = cloud_track_with_photo(&app).await?;
    let (mut recent_track, _, _) = cloud_track_with_photo(&app).await?;
    let (_, _, mut old_loose_photo) = cloud_track_with_photo(&app).await?;
    let (_, _, mut recent_loose_photo) = cloud_track_with_photo(&app).await?;
    age(8, Some(&mut old_track), Some(&mut old_loose_photo)).await?;
    age(6, Some(&mut recent_track), Some(&mut recent_loose_photo)).await?;

    app.tick("purge-trash").await?;

    disk.assert_missing(old_photo.blob_path.as_deref().unwrap()).await;
    disk.assert_missing(old_loose_photo.blob_path.as_deref().unwrap()).await;
    // Rows are kept for good, soft-deleted, with no image left behind them...
    let track = Track::find_or_fail(old_track.id).await?;
    assert!(track.deleted_at.is_some() && track.files_purged_at.is_some());
    let photo = Photo::find_or_fail(old_photo.id).await?;
    assert!(photo.blob_path.is_none() && photo.files_purged_at.is_some());
    let loose = Photo::find_or_fail(old_loose_photo.id).await?;
    assert!(loose.deleted_at.is_some() && loose.blob_path.is_none() && loose.files_purged_at.is_some());
    // ...so they can no longer be restored, and leave Recently Deleted.
    app.post(format!("/api/v1/tracks/{}/restore", old_track.id))
        .acting_as(&owner)
        .await
        .assert_status(410);

    let track = Track::find_or_fail(recent_track.id).await?;
    assert!(track.files_purged_at.is_none());
    let photo = Photo::find_or_fail(recent_loose_photo.id).await?;
    assert!(photo.blob_path.is_some() && photo.files_purged_at.is_none());
    disk.assert_exists(recent_loose_photo.blob_path.as_deref().unwrap())
        .await;

    // A second run finds nothing left to do.
    app.tick("purge-trash").await?;

    Ok(())
}

#[laravel::test]
async fn items_can_be_erased_now_one_by_one_or_all_at_once(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (track, owner, photo) = cloud_track_with_photo(&app).await?;

    // Already in Recently Deleted, then erased for good...
    app.delete(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&owner)
        .await
        .assert_no_content();
    app.delete(format!("/api/v1/tracks/{}?permanently=true", track.id))
        .acting_as(&owner)
        .await
        .assert_no_content();
    assert!(Track::find_or_fail(track.id).await?.files_purged_at.is_some());
    disk.assert_missing(photo.blob_path.as_deref().unwrap()).await;

    let second = Track::factory().on_server().for_(Track::user, &owner).create().await?;
    app.post(format!("/api/v1/tracks/{}/photos", second.id))
        .acting_as(&owner)
        .attach("photo", Attachment::fake_image("p.png", 16, 16))
        .form([("taken_on", "2025-03-14")])
        .await
        .assert_created();
    let second_photo = Photo::first_where(Photo::track_id.eq(second.id)).await?.unwrap();
    app.delete(format!("/api/v1/tracks/{}/photos/{}", second.id, second_photo.id))
        .acting_as(&owner)
        .await
        .assert_no_content();
    app.delete(format!("/api/v1/tracks/{}", second.id))
        .acting_as(&owner)
        .await
        .assert_no_content();

    app.delete("/api/v1/recently-deleted")
        .acting_as(&owner)
        .await
        .assert_no_content();
    assert!(Track::find_or_fail(second.id).await?.files_purged_at.is_some());
    disk.assert_missing(second_photo.blob_path.as_deref().unwrap()).await;
    let response = app.get("/api/v1/recently-deleted").acting_as(&owner).await;
    response.assert_json_count_at("tracks", 0);
    response.assert_json_count_at("photos", 0);

    Ok(())
}

#[laravel::test]
async fn deleting_a_shared_track_hides_it_from_everyone_until_restored(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let (track, owner, _) = cloud_track_with_photo(&app).await?;
    let contributor = User::factory().create().await?;
    create!(TrackMember {
        track: &track,
        user: &contributor,
        reminder: Reminder::default(),
    })
    .await?;
    let code = {
        let response = app
            .post(format!("/api/v1/tracks/{}/invites", track.id))
            .acting_as(&owner)
            .json(json!({}))
            .await;
        response.json()["code"].as_str().unwrap().to_owned()
    };

    app.delete(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&owner)
        .await
        .assert_no_content();

    app.get("/api/v1/tracks")
        .acting_as(&contributor)
        .await
        .assert_json_count(0);
    app.get(format!("/api/v1/invites/{code}")).await.assert_not_found();
    // Only the owner can bring it back...
    app.post(format!("/api/v1/tracks/{}/restore", track.id))
        .acting_as(&contributor)
        .await
        .assert_not_found();

    app.post(format!("/api/v1/tracks/{}/restore", track.id))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.get("/api/v1/tracks")
        .acting_as(&contributor)
        .await
        .assert_json_count(1)
        .assert_json_path("0.role", "contributor");

    Ok(())
}

#[laravel::test]
async fn contributors_see_and_restore_only_photos_they_deleted(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let (track, owner, owners_photo) = cloud_track_with_photo(&app).await?;
    let contributor = User::factory().create().await?;
    create!(TrackMember {
        track: &track,
        user: &contributor,
        reminder: Reminder::default(),
    })
    .await?;
    let response = app
        .post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&contributor)
        .attach("photo", Attachment::fake_image("c.png", 16, 16))
        .form([("taken_on", "2025-03-15")])
        .await;
    let theirs = response.json()["id"].as_str().unwrap().to_owned();

    app.delete(format!("/api/v1/tracks/{}/photos/{theirs}", track.id))
        .acting_as(&contributor)
        .await
        .assert_no_content();
    app.delete(format!("/api/v1/tracks/{}/photos/{}", track.id, owners_photo.id))
        .acting_as(&owner)
        .await
        .assert_no_content();

    let response = app.get("/api/v1/recently-deleted").acting_as(&contributor).await;
    response
        .assert_json_count_at("photos", 1)
        .assert_json_path("photos.0.id", theirs.as_str());
    app.post(format!(
        "/api/v1/tracks/{}/photos/{}/restore",
        track.id, owners_photo.id
    ))
    .acting_as(&contributor)
    .await
    .assert_forbidden();

    // The owner sees both...
    let response = app.get("/api/v1/recently-deleted").acting_as(&owner).await;
    response.assert_json_count_at("photos", 2);

    Ok(())
}

#[laravel::test]
async fn erasing_images_also_clears_the_personal_details_on_the_rows(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let (mut track, owner, mut photo) = cloud_track_with_photo(&app).await?;
    let (_, _, mut loose) = cloud_track_with_photo(&app).await?;
    update!(photo {
        note: Some("Leo, first day of school".to_owned()),
        device_ref: Some("asset-1".to_owned())
    })
    .await?;
    update!(loose {
        note: Some("at grandma's".to_owned())
    })
    .await?;
    age(8, Some(&mut track), Some(&mut loose)).await?;

    app.tick("purge-trash").await?;

    let track = Track::find_or_fail(track.id).await?;
    assert_eq!(track.name, app::trash::PURGED_TRACK_NAME);
    assert_eq!(track.user_id, owner.id);
    for photo in [
        Photo::find_or_fail(photo.id).await?,
        Photo::find_or_fail(loose.id).await?,
    ] {
        assert!(photo.note.is_none() && photo.device_ref.is_none() && photo.alignment.is_none());
        assert!(photo.files_purged_at.is_some());
    }

    Ok(())
}
