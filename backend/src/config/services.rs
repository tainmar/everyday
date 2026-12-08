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

/// Apple Push Notification service, token-based auth. Push is off until all four are set.
#[derive(Debug, Clone, Section)]
pub struct Apns {
    #[env("APNS_KEY_ID")]
    pub key_id: Option<String>,
    #[env("APNS_TEAM_ID")]
    pub team_id: Option<String>,
    /// The `.p8` key's contents. Literal `\n` sequences are accepted, for single-line env editors.
    #[env("APNS_PRIVATE_KEY")]
    pub private_key: Option<String>,
    /// The app's bundle ID.
    #[env("APNS_TOPIC")]
    pub topic: Option<String>,
}

/// Universal Links: which apps may open `https://<host>/join/...` links.
#[derive(Debug, Clone, Section)]
pub struct AppLinks {
    /// `TEAMID.bundle.id` entries for apple-app-site-association.
    #[env("APPLE_APP_IDS", separator = ",")]
    pub app_ids: Vec<String>,
    #[env("APP_STORE_URL")]
    pub app_store_url: Option<String>,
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
