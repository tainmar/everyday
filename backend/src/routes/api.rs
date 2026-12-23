use laravel::auth::Authenticate;
use laravel::http::middleware::{LimitUploads, Throttle, Timeout, ValidateSignature};
use laravel::prelude::*;

use crate::http::guards::{AnyToken, ApiKeys, DeviceTokens};
use crate::http::handlers::{
    api_keys, apple_sessions, device_tokens, export_approvals, export_manifests, export_photos, exports, inbox,
    invitation_acceptances, invitations, invites, mcp, me, members, photo_blobs, photo_restorations, photos,
    push_tokens, recently_deleted, track_restorations, tracks,
};
use crate::http::middleware::throttle_tokens;

const AGENTS_GUIDE: &str = include_str!("../../docs/agents.md");
const MAKE_VIDEO: &str = include_str!("../../docs/make-video.py");

/// The usual 30 seconds is too short to receive a photo over a slow connection, or to erase years of
/// them from the bucket one by one...
fn slow() -> Timeout {
    Timeout::after(10.minutes())
}

pub fn routes(route: &mut Router) {
    route.get("/agents.md", async || {
        ([("content-type", "text/markdown; charset=utf-8")], AGENTS_GUIDE)
    });

    route.get("/make-video.py", async || {
        ([("content-type", "text/x-python; charset=utf-8")], MAKE_VIDEO)
    });
    // One endpoint for every MCP client; the protocol negotiates its own version...
    route
        .any("/mcp", mcp::store)
        .middleware(Authenticate::via::<ApiKeys>())
        .middleware(throttle_tokens);

    route.prefix("/v1").group(|route| {
        route
            .post("/auth/apple", apple_sessions::store)
            .middleware(Throttle::per_minute(10).bucket("auth"));

        // Public so the app can show "Join Léo by Ada?" before anyone signs in; throttled against code guessing...
        route
            .get("/invites/{code}", invitations::show)
            .middleware(Throttle::per_minute(30).bucket("invites"));

        // The signature is the credential, so a video script never needs the API key...
        route
            .get("/exports/{export}/manifest", export_manifests::show)
            .middleware((Throttle::per_minute(60).bucket("manifests"), ValidateSignature));

        // Reachable with an API key: what an agent needs to import a backlog...
        route
            .middleware(Authenticate::via::<AnyToken>())
            .middleware(throttle_tokens)
            .scope_bindings()
            .group(|route| {
                route.get("/me", me::show);
                route.get("/tracks", tracks::index);
                route.post("/tracks", tracks::store);
                route.get("/tracks/{track}", tracks::show);
                route.get("/tracks/{track}/photos", photos::index);
                route
                    .post("/tracks/{track}/photos", photos::store)
                    .middleware((LimitUploads::megabytes(25), slow()));
                route.get("/tracks/{track}/photos/{photo}", photos::show);
                route.get("/tracks/{track}/members", members::index);
            });

        // App only: anything that deletes, re-configures, or mints credentials...
        route
            .middleware(Authenticate::via::<DeviceTokens>())
            .middleware(throttle_tokens)
            .scope_bindings()
            .group(|route| {
                route.delete("/me", me::destroy).middleware(slow());
                route.delete("/auth/token", device_tokens::destroy);
                route.put("/auth/token/push", push_tokens::update);
                route.delete("/auth/token/push", push_tokens::destroy);
                route.patch("/tracks/{track}", tracks::update).middleware(slow());
                route.delete("/tracks/{track}", tracks::destroy).middleware(slow());
                route.post("/tracks/{track}/restore", track_restorations::store);
                route.post("/tracks/{track}/photos/{photo}/restore", photo_restorations::store);
                route.get("/recently-deleted", recently_deleted::index);
                route
                    .delete("/recently-deleted", recently_deleted::destroy)
                    .middleware(slow());
                route.patch("/tracks/{track}/photos/{photo}", photos::update);
                route.delete("/tracks/{track}/photos/{photo}", photos::destroy);
                route
                    .put("/tracks/{track}/photos/{photo}/blob", photo_blobs::update)
                    .middleware((LimitUploads::megabytes(25), slow()));
                route.delete("/tracks/{track}/photos/{photo}/blob", photo_blobs::destroy);
                route.get("/tracks/{track}/invites", invites::index);
                route.post("/tracks/{track}/invites", invites::store);
                route.delete("/tracks/{track}/invites/{track_invite}", invites::destroy);
                route.delete("/tracks/{track}/members/{track_member}", members::destroy);
                route
                    .post("/invites/{code}/accept", invitation_acceptances::store)
                    .middleware(Throttle::per_minute(30).bucket("invites"));
                route.get("/inbox", inbox::index);
                route.get("/exports", exports::index);
                route.delete("/exports/{export}", exports::destroy).middleware(slow());
                route.post("/exports/{export}/approval", export_approvals::store);
                // The handler checks that the photo is part of the export...
                route
                    .put("/exports/{export}/photos/{photo}", export_photos::update)
                    .without_scoped_bindings()
                    .middleware((LimitUploads::megabytes(8), slow()));
                route.get("/api-keys", api_keys::index);
                route.post("/api-keys", api_keys::store);
                route
                    .delete("/api-keys/{access_token}", api_keys::destroy)
                    .middleware(slow());
            });
    });
}
