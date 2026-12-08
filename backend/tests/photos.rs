use app::models::{Photo, Source, Track, User};
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;

async fn owner(track: &Track) -> laravel::Result<User> {
    User::find_or_fail(track.user_id).await
}

#[laravel::test]
async fn the_app_uploads_a_photo_to_a_cloud_track(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = owner(&track).await?;

    let response = app
        .post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&user)
        .attach("photo", Attachment::fake_image("me.png", 64, 64))
        .form([("taken_on", "2025-03-14"), ("source", "camera")])
        .await;
    response
        .assert_created()
        .assert_json_path("taken_on", "2025-03-14")
        .assert_json_path("has_blob", true)
        .assert_json_missing_path("blob_path");
    assert!(response.json()["download_url"].is_string());

    let photo = Photo::first_where(Photo::track_id.eq(track.id)).await?.unwrap();
    disk.assert_exists(photo.blob_path.as_deref().unwrap()).await;
    assert!(photo.blob_path.unwrap().starts_with(&track.blob_directory()));

    Ok(())
}

#[laravel::test]
async fn device_storage_tracks_record_metadata_only(app: Application) -> laravel::Result<()> {
    let track = Track::factory().create().await?;
    let user = owner(&track).await?;

    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&user)
        .json(json!({ "taken_on": "2025-03-14", "device_ref": "PHAsset/ABC" }))
        .await
        .assert_created()
        .assert_json_path("has_blob", false)
        .assert_json_path("device_ref", "PHAsset/ABC");

    Ok(())
}

#[laravel::test]
async fn a_day_can_hold_any_number_of_photos(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = owner(&track).await?;

    for _ in 0..5 {
        app.post(format!("/api/v1/tracks/{}/photos", track.id))
            .acting_as(&user)
            .attach("photo", Attachment::fake_image("me.png", 32, 32))
            .form([("taken_on", "2025-03-14")])
            .await
            .assert_created();
    }

    assert_eq!(track.photos().count().await?, 5);
    let paths: std::collections::HashSet<_> = track
        .photos()
        .get()
        .await?
        .into_iter()
        .map(|photo| photo.blob_path.unwrap())
        .collect();
    assert_eq!(paths.len(), 5, "each photo gets its own file");

    Ok(())
}

#[laravel::test]
async fn retrying_an_upload_with_the_same_id_does_not_duplicate_it(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = owner(&track).await?;
    let id = laravel::str::uuid7().to_string();

    for _ in 0..2 {
        app.post(format!("/api/v1/tracks/{}/photos", track.id))
            .acting_as(&user)
            .attach("photo", Attachment::fake_image("me.png", 32, 32))
            .form([("taken_on", "2025-03-14"), ("id", id.as_str())])
            .await
            .assert_created()
            .assert_json_path("id", id.as_str());
    }

    assert_eq!(track.photos().count().await?, 1);

    let other = Track::factory().for_(Track::user, &user).on_server().create().await?;
    app.post(format!("/api/v1/tracks/{}/photos", other.id))
        .acting_as(&user)
        .attach("photo", Attachment::fake_image("me.png", 32, 32))
        .form([("taken_on", "2025-03-14"), ("id", id.as_str())])
        .await
        .assert_status(409);

    Ok(())
}

#[laravel::test]
async fn non_images_are_rejected(app: Application) -> laravel::Result<()> {
    let track = Track::factory().on_server().create().await?;
    let user = owner(&track).await?;

    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&user)
        .attach("photo", Attachment::fake("evil.png", 10))
        .form([("taken_on", "2025-03-14")])
        .await
        .assert_invalid(&["photo"]);

    Ok(())
}

#[laravel::test]
async fn photos_page_in_capture_order_across_days(app: Application) -> laravel::Result<()> {
    let track = Track::factory().create().await?;
    let user = owner(&track).await?;
    for (day, moment) in [
        ("2025-01-02", "2025-01-02T18:00:00Z"),
        ("2025-01-01", "2025-01-01T09:00:00Z"),
        ("2025-01-02", "2025-01-02T07:00:00Z"),
        ("2025-01-02", "2025-01-02T12:00:00Z"),
    ] {
        laravel::model::create!(Photo {
            track: &track,
            taken_on: day.parse::<laravel::time::civil::Date>()?,
            captured_at: moment.parse::<laravel::time::Timestamp>()?,
            source: Source::Camera,
        })
        .await?;
    }

    let first = app
        .get(format!("/api/v1/tracks/{}/photos?limit=2", track.id))
        .acting_as(&user)
        .await;
    first
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.captured_at", "2025-01-01T09:00:00Z")
        .assert_json_path("data.1.captured_at", "2025-01-02T07:00:00Z");
    let cursor = first.json()["next_cursor"].as_str().unwrap().to_owned();

    app.get(format!("/api/v1/tracks/{}/photos?limit=2&cursor={cursor}", track.id))
        .acting_as(&user)
        .await
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.captured_at", "2025-01-02T12:00:00Z")
        .assert_json_path("data.1.captured_at", "2025-01-02T18:00:00Z")
        .assert_json_path("next_cursor", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_app_stores_alignment_landmarks(app: Application) -> laravel::Result<()> {
    let photo = Photo::factory().create().await?;
    let track = Track::find_or_fail(photo.track_id).await?;
    let user = owner(&track).await?;

    app.patch(format!("/api/v1/tracks/{}/photos/{}", track.id, photo.id))
        .acting_as(&user)
        .json(json!({ "alignment": {
            "left_eye": { "x": 0.4, "y": 0.4 },
            "right_eye": { "x": 0.6, "y": 0.41 },
            "mouth": { "x": 0.5, "y": 0.62 },
            "confidence": 0.93,
            "detector": "vision.face.v3",
        }}))
        .await
        .assert_ok()
        .assert_json_path("alignment.right_eye.y", 0.41)
        .assert_json_path("alignment.manual", false);

    Ok(())
}

#[laravel::test]
async fn photos_are_scoped_to_their_track(app: Application) -> laravel::Result<()> {
    let photo = Photo::factory().create().await?;
    let other_track = Track::factory().create().await?;
    let user = owner(&other_track).await?;

    app.get(format!("/api/v1/tracks/{}/photos/{}", other_track.id, photo.id))
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn erasing_a_track_permanently_removes_its_files(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = owner(&track).await?;

    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&user)
        .attach("photo", Attachment::fake_image("me.png", 32, 32))
        .form([("taken_on", "2025-03-14")])
        .await
        .assert_created();
    let path = Photo::first_where(Photo::track_id.eq(track.id))
        .await?
        .unwrap()
        .blob_path
        .unwrap();

    app.delete(format!("/api/v1/tracks/{}?permanently=true", track.id))
        .acting_as(&user)
        .await
        .assert_no_content();

    disk.assert_missing(&path).await;
    // The rows stay, soft-deleted; only the image is gone...
    let photo = Photo::first_where(Photo::track_id.eq(track.id)).await?.unwrap();
    assert!(photo.blob_path.is_none() && photo.files_purged_at.is_some());
    assert!(Track::find_or_fail(track.id).await?.deleted_at.is_some());

    Ok(())
}

#[laravel::test]
async fn heic_uploads_from_iphones_are_accepted(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = owner(&track).await?;
    let mut heic = vec![0, 0, 0, 24];
    heic.extend_from_slice(b"ftypheic\0\0\0\0mif1heic");
    heic.resize(2048, 0);

    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(&user)
        .attach("photo", Attachment::from_data(heic, "IMG_0001.HEIC"))
        .form([("taken_on", "2025-03-14")])
        .await
        .assert_created()
        .assert_json_path("content_type", "image/heif");

    Ok(())
}
