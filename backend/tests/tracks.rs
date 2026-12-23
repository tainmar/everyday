use app::models::{Storage, Track, User};
use laravel::testing::prelude::*;

#[laravel::test]
async fn guests_cannot_list_tracks(app: Application) {
    app.get("/api/v1/tracks").json(json!({})).await.assert_unauthorized();
}

#[laravel::test]
async fn users_create_a_track_with_guides_and_a_random_reminder(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/api/v1/tracks")
        .acting_as(&user)
        .json(json!({
            "name": "Rex",
            "subject": "pet",
            "storage": "icloud",
            "guides": { "center_x": 0.5, "eyes_y": 0.35, "mouth_y": 0.6, "visible": true },
            "reminder": { "mode": "random", "from": "08:30", "until": "20:00", "weekdays": [1, 2, 3, 4, 5] },
            "timezone": "Europe/Paris",
        }))
        .await
        .assert_created()
        .assert_json_path("name", "Rex")
        .assert_json_path("storage", "icloud")
        .assert_json_path("reminder.mode", "random")
        .assert_json_path("guides.eyes_y", 0.35)
        .assert_json_path("notify_new_photos", true);

    assert_eq!(user.tracks().count().await?, 1);

    app.post("/api/v1/tracks")
        .acting_as(&user)
        .json(json!({ "name": "Quiet", "notify_new_photos": false }))
        .await
        .assert_created()
        .assert_json_path("notify_new_photos", false);

    Ok(())
}

#[laravel::test]
async fn reminder_and_guides_are_validated(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/api/v1/tracks")
        .acting_as(&user)
        .json(json!({
            "name": "Me",
            "guides": { "center_x": 1.5, "eyes_y": 0.7, "mouth_y": 0.4, "visible": true },
            "reminder": { "mode": "random", "from": "25:00" },
        }))
        .await
        .assert_invalid(&["guides.center_x", "guides.mouth_y", "reminder.from", "reminder.until"]);

    Ok(())
}

#[laravel::test]
async fn creating_with_a_client_id_is_idempotent(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let id = laravel::str::uuid7();

    for _ in 0..2 {
        app.post("/api/v1/tracks")
            .acting_as(&user)
            .json(json!({ "id": id, "name": "Me" }))
            .await
            .assert_created()
            .assert_json_path("id", id.to_string());
    }

    assert_eq!(user.tracks().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn users_update_only_the_fields_they_send(app: Application) -> laravel::Result<()> {
    let track = Track::factory().create().await?;
    let user = User::find_or_fail(track.user_id).await?;

    app.patch(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&user)
        .json(json!({ "storage": "everyday_cloud" }))
        .await
        .assert_ok()
        .assert_json_path("storage", "everyday_cloud")
        .assert_json_path("name", track.name.as_str());

    assert_eq!(Track::find_or_fail(track.id).await?.storage, Storage::EverydayCloud);

    Ok(())
}

#[laravel::test]
async fn other_users_tracks_are_invisible(app: Application) -> laravel::Result<()> {
    let track = Track::factory().create().await?;
    let stranger = User::factory().create().await?;

    app.get(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&stranger)
        .json(json!({}))
        .await
        .assert_not_found();
    app.delete(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&stranger)
        .json(json!({}))
        .await
        .assert_not_found();

    app.assert_model_exists(&track).await;

    Ok(())
}
