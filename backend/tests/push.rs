use app::models::{AccessToken, Reminder, TokenKind, Track, TrackMember, User};
use app::services::push::Push;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;

async fn phone(user: &User, apns: &str) -> laravel::Result<String> {
    let issued = AccessToken::issue(user, TokenKind::Device, "iPhone").await?;
    let mut token = issued.token;
    update!(token {
        apns_token: Some(apns.to_owned())
    })
    .await?;
    Ok(issued.plaintext)
}

async fn upload(app: &Application, track: &Track, by: &User, taken_on: &str) {
    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(by)
        .attach("photo", Attachment::fake_image("p.png", 16, 16))
        .form([("taken_on", taken_on)])
        .await
        .assert_created();
}

#[laravel::test]
async fn phones_register_their_push_token(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let old = AccessToken::issue(&user, TokenKind::Device, "old install").await?;
    let mut old_token = old.token;
    update!(old_token {
        apns_token: Some("ab".repeat(32))
    })
    .await?;
    let current = AccessToken::issue(&user, TokenKind::Device, "iPhone").await?;

    app.put("/api/v1/auth/token/push")
        .token(&current.plaintext)
        .json(json!({ "token": "AB".repeat(32), "sandbox": true }))
        .await
        .assert_no_content();

    let current = AccessToken::find_or_fail(current.token.id).await?;
    assert_eq!(current.apns_token.as_deref(), Some("ab".repeat(32).as_str()));
    assert!(current.apns_sandbox);
    // The reinstalled app's old session no longer receives the same pushes twice...
    assert_eq!(AccessToken::find_or_fail(old_token.id).await?.apns_token, None);

    let key = AccessToken::issue(&user, TokenKind::ApiKey, "agent").await?;
    app.put("/api/v1/auth/token/push")
        .token(&key.plaintext)
        .json(json!({ "token": "cd".repeat(32) }))
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn a_fresh_photo_alerts_the_rest_of_the_track_once(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    app.swap(Push::fake());
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let dad = User::factory().create().await?;
    create!(TrackMember {
        track: &track,
        user: &dad,
        reminder: Reminder::default(),
    })
    .await?;
    phone(&owner, &"0a".repeat(32)).await?;
    phone(&dad, &"0b".repeat(32)).await?;
    let today = laravel::time::today().to_string();

    upload(&app, &track, &dad, &today).await;
    upload(&app, &track, &dad, &today).await;

    let sent = app.resolve::<Push>().await.sent();
    assert_eq!(sent.len(), 2, "one push per upload, to the owner only");
    assert!(sent.iter().all(|push| push.user_id == owner.id));
    assert!(sent[0].alert.as_ref().unwrap().body.contains("added a photo"));
    assert_eq!(sent[0].data["type"], "photo.added");
    // Within 10 minutes the second one is silent: it still cancels today's reminder...
    assert!(sent[1].alert.is_none());

    Ok(())
}

#[laravel::test]
async fn backfilled_photos_notify_no_one(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    app.swap(Push::fake());
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let dad = User::factory().create().await?;
    create!(TrackMember {
        track: &track,
        user: &dad,
        reminder: Reminder::default(),
    })
    .await?;
    phone(&owner, &"0a".repeat(32)).await?;

    upload(&app, &track, &dad, "2019-06-02").await;

    assert!(app.resolve::<Push>().await.sent().is_empty());

    Ok(())
}

#[laravel::test]
async fn members_who_mute_alerts_still_get_the_silent_push(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    app.swap(Push::fake());
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    let grandma = User::factory().create().await?;
    let mut membership = create!(TrackMember {
        track: &track,
        user: &grandma,
        reminder: Reminder::default(),
    })
    .await?;
    update!(membership {
        notify_new_photos: false
    })
    .await?;
    phone(&grandma, &"0c".repeat(32)).await?;

    upload(&app, &track, &owner, &laravel::time::today().to_string()).await;

    let sent = app.resolve::<Push>().await.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].user_id, grandma.id);
    assert!(sent[0].alert.is_none());

    Ok(())
}

#[laravel::test]
async fn the_owner_hears_when_someone_joins(app: Application) -> laravel::Result<()> {
    app.swap(Push::fake());
    let track = Track::factory().on_server().create().await?;
    let owner = User::find_or_fail(track.user_id).await?;
    phone(&owner, &"0d".repeat(32)).await?;
    let code = {
        let response = app
            .post(format!("/api/v1/tracks/{}/invites", track.id))
            .acting_as(&owner)
            .json(json!({}))
            .await;
        response.json()["code"].as_str().unwrap().to_owned()
    };
    let grandma = User::factory().create().await?;

    app.post(format!("/api/v1/invites/{code}/accept"))
        .acting_as(&grandma)
        .await
        .assert_ok();

    let sent = app.resolve::<Push>().await.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].data["type"], "member.joined");
    assert!(sent[0].alert.as_ref().unwrap().body.contains("joined"));

    Ok(())
}

#[laravel::test]
async fn universal_links_are_declared_and_the_join_page_is_safe(app: Application) -> laravel::Result<()> {
    let response = app.get("/.well-known/apple-app-site-association").await;
    response
        .assert_ok()
        .assert_json_path("applinks.details.0.components.0./", "/join/*");

    let response = app.get("/join/ab12-cd34%3Cscript%3E").await;
    response
        .assert_ok()
        .assert_see("AB12-CD34SCR")
        .assert_dont_see("<script>");

    Ok(())
}
