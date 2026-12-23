use app::{ProductionConfig, production_problems};

fn healthy(audiences: &[String]) -> ProductionConfig<'_> {
    ProductionConfig {
        disk_is_local: false,
        app_key: Some("base64:key"),
        app_url: "https://everyday.procrastination.land",
        apple_audiences: audiences,
    }
}

#[test]
fn a_correctly_configured_production_server_starts() {
    let audiences = vec!["land.procrastination.everyday".to_owned()];
    assert!(production_problems(&healthy(&audiences)).is_empty());
}

#[test]
fn settings_that_would_lose_photos_or_block_sign_in_stop_the_server() {
    let audiences = vec!["land.procrastination.everyday".to_owned()];
    let no_audiences: Vec<String> = vec![];
    let cases = [
        (
            ProductionConfig {
                disk_is_local: true,
                ..healthy(&audiences)
            },
            "FILESYSTEM_DISK",
        ),
        (
            ProductionConfig {
                app_key: None,
                ..healthy(&audiences)
            },
            "APP_KEY",
        ),
        (
            ProductionConfig {
                app_key: Some(""),
                ..healthy(&audiences)
            },
            "APP_KEY",
        ),
        (
            ProductionConfig {
                app_url: "http://localhost:8000",
                ..healthy(&audiences)
            },
            "APP_URL",
        ),
        (healthy(&no_audiences), "APPLE_AUDIENCES"),
    ];
    for (config, setting) in cases {
        let problems = production_problems(&config);
        assert_eq!(problems.len(), 1, "{setting}: {problems:?}");
        assert!(problems[0].starts_with(setting), "{problems:?}");
    }
}
