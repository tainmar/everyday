use laravel::prelude::*;

pub fn routes(route: &mut Router) {
    route.get("/", async || "Everyday API. Agents: see /api/agents.md");

    route.fallback(async || laravel::abort(404));
}
