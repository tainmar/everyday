use app::models::{AccessToken, Photo, Source, Storage, TokenKind, Track, User};
use laravel::http::client::Attachment;
use laravel::rate_limit::TooManyAttempts;
use laravel::storage;
use laravel::testing::prelude::*;

async fn api_key(user: &User) -> laravel::Result<String> {
    Ok(AccessToken::issue(user, TokenKind::ApiKey, "my agent").await?.plaintext)
}

#[laravel::test]
async fn users_mint_an_api_key_shown_once(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = app
        .post("/api/v1/api-keys")
        .acting_as(&user)
        .json(json!({ "name": "Claude import" }))
        .await;
    response
        .assert_created()
        .assert_json_path("name", "Claude import")
        .assert_json_path("kind", "api_key")
        .assert_json_missing_path("token_hash");
    let token = response.json()["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("evk_"));

    app.get("/api/v1/api-keys")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count(1)
        .assert_json_missing_path("0.token");

    Ok(())
}

#[laravel::test]
async fn an_agent_imports_historical_photos(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let key = api_key(&user).await?;

    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .token(&key)
        .attach("photo", Attachment::fake_image("2016-05-01.png", 64, 64))
        .form([("taken_on", "2016-05-01"), ("source", "camera")])
        .await
        .assert_created()
        .assert_json_path("source", "api");

    let photo = Photo::first_where(Photo::track_id.eq(track.id)).await?.unwrap();
    assert_eq!(photo.source, Source::Api);
    disk.assert_exists(photo.blob_path.as_deref().unwrap()).await;

    Ok(())
}

#[laravel::test]
async fn agents_must_send_pixels(app: Application) -> laravel::Result<()> {
    let track = Track::factory().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let key = api_key(&user).await?;

    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .token(&key)
        .json(json!({ "taken_on": "2016-05-01" }))
        .await
        .assert_unprocessable();

    Ok(())
}

#[laravel::test]
async fn api_keys_cannot_reach_destructive_or_account_routes(app: Application) -> laravel::Result<()> {
    let track = Track::factory().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let key = api_key(&user).await?;

    app.delete(format!("/api/v1/tracks/{}", track.id))
        .token(&key)
        .json(json!({}))
        .await
        .assert_unauthorized();
    app.post("/api/v1/api-keys")
        .token(&key)
        .json(json!({ "name": "x" }))
        .await
        .assert_unauthorized();
    app.delete("/api/v1/me")
        .token(&key)
        .json(json!({}))
        .await
        .assert_unauthorized();

    app.get("/api/v1/tracks")
        .token(&key)
        .await
        .assert_ok()
        .assert_json_count(1);

    Ok(())
}

#[laravel::test]
async fn api_keys_are_throttled_per_user(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = api_key(&user).await?;
    let second = api_key(&user).await?;

    for _ in 0..120 {
        app.get("/api/v1/me").token(&first).await.assert_ok();
    }

    app.get("/api/v1/me")
        .token(&second)
        .await
        .assert_status(429)
        .assert_error::<TooManyAttempts>();

    app.travel(1.minutes());
    app.get("/api/v1/me").token(&second).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn revoked_keys_stop_working(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let issued = AccessToken::issue(&user, TokenKind::ApiKey, "agent").await?;

    app.delete(format!("/api/v1/api-keys/{}", issued.token.id))
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_no_content();

    app.get("/api/v1/me")
        .token(&issued.plaintext)
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn agent_imports_into_device_tracks_wait_in_the_inbox(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let track = Track::factory().create().await?;
    assert_eq!(track.storage, Storage::Photos);
    let user = User::find_or_fail(track.user_id).await?;
    let key = api_key(&user).await?;

    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .token(&key)
        .attach("photo", Attachment::fake_image("old.png", 64, 64))
        .form([("taken_on", "2016-05-01")])
        .await
        .assert_created();
    let photo = Photo::first_where(Photo::track_id.eq(track.id)).await?.unwrap();
    let path = photo.blob_path.clone().unwrap();

    app.get("/api/v1/inbox")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("remaining", 1)
        .assert_json_path("data.0.id", photo.id.to_string());

    app.delete(format!("/api/v1/tracks/{}/photos/{}/blob", track.id, photo.id))
        .acting_as(&user)
        .json(json!({ "device_ref": "PHAsset/XYZ" }))
        .await
        .assert_ok()
        .assert_json_path("has_blob", false)
        .assert_json_path("device_ref", "PHAsset/XYZ");

    disk.assert_missing(&path).await;
    app.get("/api/v1/inbox")
        .acting_as(&user)
        .await
        .assert_json_path("remaining", 0);

    Ok(())
}

#[laravel::test]
async fn deleting_the_account_removes_everything(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = User::find_or_fail(track.user_id).await?;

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

    app.delete("/api/v1/me")
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_no_content();

    disk.assert_missing(&path).await;
    app.assert_model_missing(&user).await;
    assert_eq!(Track::query().count().await?, 0);

    Ok(())
}
