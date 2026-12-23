use app::models::User;
use app::services::apple::{AppleClaims, AppleIdentity};
use laravel::testing::prelude::*;

fn claims(sub: &str) -> AppleClaims {
    AppleClaims {
        sub: sub.to_owned(),
        email: Some("relay@privaterelay.appleid.com".to_owned()),
    }
}

#[laravel::test]
async fn signing_in_with_apple_creates_the_user_and_a_device_token(app: Application) -> laravel::Result<()> {
    app.swap(AppleIdentity::fake([("good-token", claims("apple-123"))]));

    let response = app
        .post("/api/v1/auth/apple")
        .json(json!({ "identity_token": "good-token", "name": "Ada", "device_name": "iPhone" }))
        .await;
    response
        .assert_created()
        .assert_json_path("user.name", "Ada")
        .assert_json_missing_path("user.apple_sub");
    let token = response.json()["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("evd_"));

    app.get("/api/v1/me")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("name", "Ada");

    Ok(())
}

#[laravel::test]
async fn signing_in_again_reuses_the_account_and_keeps_the_name(app: Application) -> laravel::Result<()> {
    app.swap(AppleIdentity::fake([("good-token", claims("apple-123"))]));

    for name in [json!("Ada"), json!(null)] {
        app.post("/api/v1/auth/apple")
            .json(json!({ "identity_token": "good-token", "name": name, "device_name": "iPhone" }))
            .await
            .assert_created()
            .assert_json_path("user.name", "Ada");
    }

    assert_eq!(User::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn an_invalid_identity_token_is_rejected(app: Application) {
    app.swap(AppleIdentity::fake([]));

    app.post("/api/v1/auth/apple")
        .json(json!({ "identity_token": "forged", "device_name": "iPhone" }))
        .await
        .assert_status(401);
}

#[laravel::test]
async fn devices_can_sign_out_their_own_token(app: Application) -> laravel::Result<()> {
    app.swap(AppleIdentity::fake([("good-token", claims("apple-123"))]));
    let response = app
        .post("/api/v1/auth/apple")
        .json(json!({ "identity_token": "good-token", "device_name": "iPhone" }))
        .await;
    let token = response.json()["token"].as_str().unwrap().to_owned();

    app.delete("/api/v1/auth/token").token(&token).await.assert_no_content();

    app.get("/api/v1/me").token(&token).await.assert_unauthorized();

    Ok(())
}
