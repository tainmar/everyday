use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Apple {
    /// Bundle IDs allowed as the `aud` of a Sign in with Apple identity token...
    #[env("APPLE_AUDIENCES", separator = ",")]
    pub audiences: Vec<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Limits {
    #[env("THROTTLE_API_KEY_PER_MINUTE", default = 120)]
    pub api_key_per_minute: u32,
    #[env("THROTTLE_API_KEY_PER_DAY", default = 10000)]
    pub api_key_per_day: u32,
    #[env("THROTTLE_DEVICE_PER_MINUTE", default = 600)]
    pub device_per_minute: u32,
    #[env("MAX_API_KEYS_PER_USER", default = 10)]
    pub max_api_keys: u64,
}
