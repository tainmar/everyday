use laravel::foundation::ApplicationBuilder;
use laravel::{Application, model};

use crate::models::User;
use crate::routes;
use crate::trash;
use laravel::prelude::*;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        // Hourly inside the web server, so Railway needs no separate cron service...
        .with_ticks(|ticks, _| {
            ticks
                .every(1.hours(), trash::purge_expired)
                .name("purge-trash")
                .immediately()
                .jitter(5.minutes())
                .when(|host| host.is_server());
        })
        .with_middleware(|middleware, _| {
            // Railway's edge is the only thing that can reach the container, so trust whoever proxies...
            middleware.trust_proxies(["*"]);
        })
}

pub fn create() -> Application {
    configure().create()
}
