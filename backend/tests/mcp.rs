use std::io::Cursor;

use app::exports;
use app::models::{AccessToken, Alignment, Export, Photo, Point, TokenKind, Track, User};
use app::services::push::Push;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use laravel::http::client::Attachment;
use laravel::model::update;
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn agent_of(user: &User) -> laravel::Result<String> {
    Ok(AccessToken::issue(user, TokenKind::ApiKey, "Claude").await?.plaintext)
}

async fn send(app: &Application, key: &str, body: Value) -> TestResponse {
    app.post("/api/mcp")
        .token(key)
        .json(body)
        .header("accept", "application/json, text/event-stream")
        .await
}

async fn call(app: &Application, key: &str, tool: &str, arguments: Value) -> Value {
    let response = send(
        app,
        key,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } }),
    )
    .await;
    response.assert_ok();
    response.json()["result"].clone()
}

/// Every tool but `view_photos` answers with one JSON text.
async fn ask(app: &Application, key: &str, tool: &str, arguments: Value) -> Value {
    let result = call(app, key, tool, arguments).await;
    assert_ne!(result["isError"], true, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

async fn upload(app: &Application, track: &Track, user: &User, taken_on: &str) {
    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(user)
        .attach("photo", Attachment::fake_image("p.png", 640, 480))
        .form([("taken_on", taken_on)])
        .await
        .assert_created();
}

async fn record(app: &Application, track: &Track, user: &User, taken_on: &str) {
    app.post(format!("/api/v1/tracks/{}/photos", track.id))
        .acting_as(user)
        .json(json!({ "taken_on": taken_on, "device_ref": "icloud/x" }))
        .await
        .assert_created();
}

fn jpeg(width: u32, height: u32) -> Attachment {
    let mut bytes = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(width, height, image::Rgb([200, 120, 60]))
        .write_to(&mut bytes, image::ImageFormat::Jpeg)
        .unwrap();
    Attachment::from_data(bytes.into_inner(), "copy.jpg")
}

fn path_of(url: &Value) -> String {
    let url = url.as_str().expect("a link");
    url[url.find("/api/").unwrap()..].to_owned()
}

#[laravel::test]
async fn old_and_new_clients_can_connect(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let key = agent_of(&user).await?;

    // The handshake clients used until 2025-11-25...
    let response = send(
        &app,
        &key,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" }
        } }),
    )
    .await;
    response
        .assert_ok()
        .assert_json_path("result.protocolVersion", "2025-06-18")
        .assert_json_path("result.serverInfo.name", "everyday");
    send(
        &app,
        &key,
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await
    .assert_status(202);

    // ...and the stateless requests of 2026-07-28.
    let response = app
        .post("/api/mcp")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/list")
        .token(&key)
        .json(
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": { "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
            "io.modelcontextprotocol/clientCapabilities": {}
        } } }),
        )
        .header("accept", "application/json, text/event-stream")
        .await;
    response.assert_ok();
    let tools = response.json()["result"]["tools"].clone();
    assert_eq!(tools.as_array().unwrap().len(), 5);
    for tool in tools.as_array().unwrap() {
        assert!(tool["annotations"]["readOnlyHint"].is_boolean(), "{tool}");
        assert_eq!(tool["annotations"]["destructiveHint"], false);
        assert_eq!(tool["inputSchema"]["type"], "object");
    }

    Ok(())
}

#[laravel::test]
async fn only_api_keys_get_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let key = agent_of(&user).await?;
    let phone = AccessToken::issue(&user, TokenKind::Device, "iPhone").await?;
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });

    app.get("/api/mcp").token(&key).await.assert_status(405);
    send(&app, "evk_wrong", list.clone()).await.assert_unauthorized();
    send(&app, &phone.plaintext, list.clone()).await.assert_unauthorized();
    // A page in someone's browser must not be able to use the server...
    app.post("/api/mcp")
        .header("origin", "https://evil.example")
        .token(&key)
        .json(list)
        .header("accept", "application/json, text/event-stream")
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn an_agent_sees_its_own_persons_tracks_and_pictures(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let key = agent_of(&user).await?;
    let stranger = Track::factory().on_server().create().await?;
    upload(&app, &track, &user, "2025-03-14").await;
    upload(&app, &track, &user, "2025-03-16").await;

    let tracks = ask(&app, &key, "list_tracks", json!({})).await;
    assert_eq!(tracks["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(tracks["tracks"][0]["photos"], 2);
    assert_eq!(tracks["tracks"][0]["first_day"], "2025-03-14");
    assert_eq!(tracks["tracks"][0]["pictures"], "available now");

    let first = ask(&app, &key, "list_photos", json!({ "track_id": track.id, "limit": 1 })).await;
    assert_eq!(first["photos"][0]["taken_on"], "2025-03-14");
    let second = ask(
        &app,
        &key,
        "list_photos",
        json!({ "track_id": track.id, "limit": 1, "cursor": first["next_cursor"] }),
    )
    .await;
    assert_eq!(second["photos"][0]["taken_on"], "2025-03-16");
    assert!(second["next_cursor"].is_null());

    let viewed = call(
        &app,
        &key,
        "view_photos",
        json!({ "track_id": track.id, "photo_ids": [first["photos"][0]["photo_id"], second["photos"][0]["photo_id"]] }),
    )
    .await;
    let picture = &viewed["content"][1];
    assert_eq!(picture["type"], "image");
    assert_eq!(picture["mimeType"], "image/jpeg");
    let bytes = BASE64_STANDARD.decode(picture["data"].as_str().unwrap()).unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (640, 480));

    let denied = call(&app, &key, "list_photos", json!({ "track_id": stranger.id })).await;
    assert_eq!(denied["isError"], true);

    Ok(())
}

#[laravel::test]
async fn a_cloud_track_exports_at_once(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let key = agent_of(&user).await?;
    for day in ["2025-03-14", "2025-03-14", "2025-03-15", "2025-04-01"] {
        upload(&app, &track, &user, day).await;
    }
    // The second photo of the 14th is the one with a usable face...
    let mut photos = track
        .photos()
        .order_by(Photo::captured_at)
        .order_by(Photo::id)
        .get()
        .await?;
    let aligned = &mut photos[1];
    update!(aligned {
        alignment: Some(Alignment {
            left_eye: Point { x: 0.4, y: 0.4 },
            right_eye: Point { x: 0.6, y: 0.4 },
            mouth: Some(Point { x: 0.5, y: 0.6 }),
            confidence: 0.9,
            detector: "vision".into(),
            manual: false,
        })
    })
    .await?;
    let best = photos[1].blob_path.as_deref().unwrap().rsplit('/').next().unwrap();

    let export = ask(
        &app,
        &key,
        "export_photos",
        json!({ "track_id": track.id, "to": "2025-03-31" }),
    )
    .await;
    assert_eq!(export["status"], "ready");
    assert_eq!(export["pictures"], 2);

    // No key: the link itself is the credential.
    let manifest = app.get(path_of(&export["manifest_url"])).await;
    manifest
        .assert_ok()
        .assert_json_count_at("frames", 2)
        .assert_json_path("frames.0.file", "00001_2025-03-14.png")
        .assert_json_path("frames.0.alignment.confidence", 0.9)
        .assert_json_path("track.guides.center_x", 0.5);
    assert!(manifest.json()["frames"][0]["url"].as_str().unwrap().contains(best));
    app.get(format!(
        "/api/v1/exports/{}/manifest",
        export["export_id"].as_str().unwrap()
    ))
    .await
    .assert_forbidden();

    let all = ask(
        &app,
        &key,
        "export_photos",
        json!({ "track_id": track.id, "pictures": "every_photo" }),
    )
    .await;
    assert_eq!(all["pictures"], 4);

    let nothing = call(
        &app,
        &key,
        "export_photos",
        json!({ "track_id": track.id, "from": "2030-01-01" }),
    )
    .await;
    assert_eq!(nothing["isError"], true);

    Ok(())
}

#[laravel::test]
async fn pictures_on_a_phone_leave_only_once_approved(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    app.swap(Push::fake());
    let track = Track::factory().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let key = agent_of(&user).await?;
    let mut phone = AccessToken::issue(&user, TokenKind::Device, "iPhone").await?.token;
    update!(phone {
        apns_token: Some("0a".repeat(32))
    })
    .await?;
    record(&app, &track, &user, "2025-03-14").await;
    record(&app, &track, &user, "2025-03-15").await;

    let export = ask(&app, &key, "export_photos", json!({ "track_id": track.id })).await;
    assert_eq!(export["status"], "waiting_for_approval");
    assert!(export["manifest_url"].is_null());
    let sent = app.resolve::<Push>().await.sent();
    assert_eq!(sent[0].data["type"], "export.requested");
    assert_eq!(sent[0].alert.as_ref().unwrap().title, "Claude is asking for photos");

    // Asking again replaces the request instead of piling them up on the phone, and stays silent...
    let export = ask(&app, &key, "export_photos", json!({ "track_id": track.id })).await;
    assert!(app.resolve::<Push>().await.sent()[1].alert.is_none());
    let id = export["export_id"].as_str().unwrap();
    let requests = app.get("/api/v1/exports").acting_as(&user).await;
    requests
        .assert_json_count(1)
        .assert_json_path("0.requested_by", "Claude")
        .assert_json_path("0.status", "waiting_for_approval")
        .assert_json_count_at("0.waiting_photo_ids", 2);
    let waiting = requests.json()[0]["waiting_photo_ids"].clone();
    let copy = |index: usize| format!("/api/v1/exports/{id}/photos/{}", waiting[index].as_str().unwrap());

    app.put(copy(0))
        .acting_as(&user)
        .attach("photo", jpeg(90, 120))
        .await
        .assert_conflict();
    // The agent can't approve its own request...
    app.post(format!("/api/v1/exports/{id}/approval"))
        .token(&key)
        .await
        .assert_unauthorized();
    app.post(format!("/api/v1/exports/{id}/approval"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("status", "copying");

    app.put(copy(0))
        .acting_as(&user)
        .attach("photo", jpeg(90, 120))
        .await
        .assert_no_content();
    assert_eq!(
        ask(&app, &key, "get_export", json!({ "export_id": id })).await["status"],
        "copying"
    );
    // The phone could not find the second one...
    app.put(copy(1))
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_no_content();

    let ready = ask(&app, &key, "get_export", json!({ "export_id": id })).await;
    assert_eq!(ready["status"], "ready");
    assert_eq!(ready["pictures_ready"], 1);
    assert_eq!(ready["pictures_not_found_on_phone"], 1);
    let manifest = path_of(&ready["manifest_url"]);
    app.get(&manifest).await.assert_ok().assert_json_count_at("frames", 1);
    // Still listed on the phone, where the owner can stop it for as long as the copy exists...
    app.get("/api/v1/exports")
        .acting_as(&user)
        .await
        .assert_json_count(1)
        .assert_json_path("0.status", "ready");

    let viewed = call(
        &app,
        &key,
        "view_photos",
        json!({ "track_id": track.id, "photo_ids": [waiting[0]] }),
    )
    .await;
    assert_eq!(viewed["content"][1]["type"], "image");

    // Another key of the same person has no claim on it.
    let other = agent_of(&user).await?;
    let denied = call(&app, &other, "get_export", json!({ "export_id": id })).await;
    assert_eq!(denied["isError"], true);

    let file = format!("exports/{}/{id}/{}.jpg", user.id, waiting[0].as_str().unwrap());
    disk.assert_exists(&file).await;
    app.travel(25.hours());
    exports::purge_expired().await?;
    disk.assert_missing(&file).await;
    app.get(&manifest).await.assert_forbidden();
    assert_eq!(
        ask(&app, &key, "get_export", json!({ "export_id": id })).await["status"],
        "expired"
    );

    Ok(())
}

#[laravel::test]
async fn stopping_an_export_erases_the_copies(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    app.swap(Push::fake());
    let track = Track::factory().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let issued = AccessToken::issue(&user, TokenKind::ApiKey, "Claude").await?;
    let key = issued.plaintext;
    record(&app, &track, &user, "2025-03-14").await;
    record(&app, &track, &user, "2025-03-15").await;
    let photos = track.photos().order_by(Photo::taken_on).get().await?;

    let mut files = Vec::new();
    let mut ids = Vec::new();
    for _ in 0..3 {
        let export = ask(&app, &key, "export_photos", json!({ "track_id": track.id })).await;
        let id = export["export_id"].as_str().unwrap().to_owned();
        app.post(format!("/api/v1/exports/{id}/approval"))
            .acting_as(&user)
            .await
            .assert_ok();
        app.put(format!("/api/v1/exports/{id}/photos/{}", photos[0].id))
            .acting_as(&user)
            .attach("photo", jpeg(30, 40))
            .await
            .assert_no_content();
        files.push(format!("exports/{}/{id}/{}.jpg", user.id, photos[0].id));
        ids.push(id);
    }

    // The person changes their mind...
    app.delete(format!("/api/v1/exports/{}", ids[0]))
        .acting_as(&user)
        .await
        .assert_no_content();
    disk.assert_missing(&files[0]).await;
    disk.assert_exists(&files[1]).await;
    assert_eq!(
        ask(&app, &key, "get_export", json!({ "export_id": ids[0] })).await["status"],
        "declined"
    );
    app.put(format!("/api/v1/exports/{}/photos/{}", ids[0], photos[1].id))
        .acting_as(&user)
        .attach("photo", jpeg(30, 40))
        .await
        .assert_status(410);

    // ...or erases the photo for good...
    app.delete(format!(
        "/api/v1/tracks/{}/photos/{}?permanently=true",
        track.id, photos[0].id
    ))
    .acting_as(&user)
    .await
    .assert_no_content();
    disk.assert_missing(&files[1]).await;
    disk.assert_missing(&files[2]).await;

    // ...or revokes the key.
    let file = format!("exports/{}/{}/{}.jpg", user.id, ids[2], photos[1].id);
    app.put(format!("/api/v1/exports/{}/photos/{}", ids[2], photos[1].id))
        .acting_as(&user)
        .attach("photo", jpeg(30, 40))
        .await
        .assert_no_content();
    disk.assert_exists(&file).await;
    app.delete(format!("/api/v1/api-keys/{}", issued.token.id))
        .acting_as(&user)
        .await
        .assert_no_content();
    disk.assert_missing(&file).await;
    assert_eq!(Export::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_export_ends_when_its_track_changes_storage(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    app.swap(Push::fake());
    let track = Track::factory().on_server().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let key = agent_of(&user).await?;
    upload(&app, &track, &user, "2025-03-14").await;

    // Ready without asking, because the server has the pictures. That is no approval for the phone's...
    let export = ask(&app, &key, "export_photos", json!({ "track_id": track.id })).await;
    assert_eq!(export["status"], "ready");
    app.patch(format!("/api/v1/tracks/{}", track.id))
        .acting_as(&user)
        .json(json!({ "storage": "icloud" }))
        .await
        .assert_ok();

    let export = ask(&app, &key, "get_export", json!({ "export_id": export["export_id"] })).await;
    assert_eq!(export["status"], "expired");
    app.get("/api/v1/exports").acting_as(&user).await.assert_json_count(0);

    Ok(())
}

#[laravel::test]
async fn one_agent_cannot_use_up_the_exports_of_another(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let track = Track::factory().on_server().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let (busy, other) = (agent_of(&user).await?, agent_of(&user).await?);
    upload(&app, &track, &user, "2025-03-14").await;

    for _ in 0..20 {
        ask(&app, &busy, "export_photos", json!({ "track_id": track.id })).await;
    }
    let refused = call(&app, &busy, "export_photos", json!({ "track_id": track.id })).await;
    assert_eq!(refused["isError"], true);
    ask(&app, &other, "export_photos", json!({ "track_id": track.id })).await;

    Ok(())
}

#[laravel::test]
async fn nobody_else_can_touch_an_export(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    app.swap(Push::fake());
    let track = Track::factory().create().await?;
    let user = User::find_or_fail(track.user_id).await?;
    let stranger = User::factory().create().await?;
    let key = agent_of(&user).await?;
    record(&app, &track, &user, "2025-03-14").await;
    let export = ask(&app, &key, "export_photos", json!({ "track_id": track.id })).await;
    let id = export["export_id"].as_str().unwrap();

    app.get("/api/v1/exports")
        .acting_as(&stranger)
        .await
        .assert_json_count(0);
    app.post(format!("/api/v1/exports/{id}/approval"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.delete(format!("/api/v1/exports/{id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    Ok(())
}
