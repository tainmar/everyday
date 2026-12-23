use laravel::config::filesystems::{DiskConfig, Filesystems};
use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, model};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::LevelFilter;

use crate::config::services::Apple;
use crate::exports;
use crate::models::User;
use crate::routes;
use crate::trash;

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
            ticks
                .every(1.hours(), exports::purge_expired)
                .name("purge-exports")
                .immediately()
                .jitter(5.minutes())
                .when(|host| host.is_server());
        })
        .with_middleware(|middleware, _| {
            // Railway's edge is the only thing that can reach the container, so trust whoever proxies...
            middleware.trust_proxies(["*"]);
        })
        // Errors (every 5xx, failed ticks, rejected pushes) go to Sentry when SENTRY_DSN is set...
        .with_logging(|logging, _| {
            logging.layer(sentry::integrations::tracing::ErrorLayer::new().with_filter(LevelFilter::ERROR));
        })
        .with_services(|app| {
            app.singleton(|_| async {
                let mut options = sentry::ClientOptions::new()
                    .environment(laravel::config().app.env.to_string())
                    .send_default_pii(false);
                if let Some(release) = sentry::release_name!() {
                    options = options.release(release);
                }
                Ok(sentry::init(options))
            });
        })
        .booted(async |app| {
            app.resolve::<sentry::ClientInitGuard>().await?;
            refuse_unsafe_production_config()
        })
}

/// A production server misconfigured this way doesn't fail loudly: it writes photos to a disk that
/// vanishes at the next deploy, or rejects every sign-in. Better to not start at all.
fn refuse_unsafe_production_config() -> laravel::Result<()> {
    let config = laravel::config();
    if !config.app.env.is_production() {
        return Ok(());
    }
    let disks = config.section::<Filesystems>();
    let problems = production_problems(&ProductionConfig {
        disk_is_local: !matches!(disks.disks.get(&disks.default), Some(DiskConfig::S3(_))),
        app_key: config.app.key.as_deref(),
        app_url: &config.app.url,
        apple_audiences: &config.section::<Apple>().audiences,
    });
    if problems.is_empty() {
        return Ok(());
    }
    Err(laravel::Error::msg(format!(
        "Refusing to start in production: {}",
        problems.join("; ")
    )))
}

pub struct ProductionConfig<'a> {
    pub disk_is_local: bool,
    pub app_key: Option<&'a str>,
    pub app_url: &'a str,
    pub apple_audiences: &'a [String],
}

pub fn production_problems(config: &ProductionConfig) -> Vec<&'static str> {
    let mut problems = Vec::new();
    if config.disk_is_local {
        problems.push("FILESYSTEM_DISK must name the S3 disk (a local disk loses every photo at the next deploy)");
    }
    if config.app_key.is_none_or(str::is_empty) {
        problems.push("APP_KEY is not set");
    }
    if !config.app_url.starts_with("https://") {
        problems.push("APP_URL must be the public https URL (production answers only that host)");
    }
    if config.apple_audiences.iter().all(|audience| audience.trim().is_empty()) {
        problems.push("APPLE_AUDIENCES is empty, so nobody can sign in");
    }
    problems
}

pub fn create() -> Application {
    configure().create()
}
