use laravel::prelude::*;

use crate::http::handlers::app_links;

pub fn routes(route: &mut Router) {
    route.get("/", async || "Everyday API. Agents: see /api/agents.md");
    route.get("/.well-known/apple-app-site-association", app_links::association);
    route.get("/join/{code}", app_links::join);

    route.fallback(async || laravel::abort(404));
}
