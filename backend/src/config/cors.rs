use laravel::config;
use laravel::config::cors::Cors;
use laravel::time::ToSpan;

#[config::section]
fn cors() -> Cors {
    Cors {
        max_age: Some(0.seconds().into()),
        ..Cors::default()
    }
}
