use std::time::Duration;

pub struct Settings {
    pub telegram_bot_token: String,
    pub supabase_url: String,
    pub supabase_key: String,
    pub monitor_interval: Duration,
    pub max_posts_per_check: usize,
    pub alert_only_recent_posts: bool,
    pub log_level: String,
    pub tiktok_request_delay: Duration,
    pub tiktok_max_retries: usize,
}

impl Settings {
    pub fn from_env() -> Result<Self, String> {
        dotenvy::dotenv().ok();
        let read = |name: &str| std::env::var(name).ok();
        let integer = |name, default: &str| -> Result<u64, String> {
            read(name)
                .as_deref()
                .unwrap_or(default)
                .trim()
                .parse()
                .map_err(|_| format!("Invalid nonnegative integer for {name}"))
        };
        let telegram_bot_token = read("TELEGRAM_BOT_TOKEN").unwrap_or_default();
        let supabase_url = read("SUPABASE_URL").unwrap_or_default();
        let supabase_key = read("SUPABASE_KEY").unwrap_or_default();
        let missing: Vec<_> = [
            ("TELEGRAM_BOT_TOKEN", &telegram_bot_token),
            ("SUPABASE_URL", &supabase_url),
            ("SUPABASE_KEY", &supabase_key),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.is_empty().then_some(name))
        .collect();
        if !missing.is_empty() {
            return Err(format!(
                "Missing required environment variables: {}",
                missing.join(", ")
            ));
        }
        let monitor_seconds = integer("MONITOR_INTERVAL_MINUTES", "10")?
            .checked_mul(60)
            .ok_or("MONITOR_INTERVAL_MINUTES exceeds supported range")?;
        let count = |name, default| {
            usize::try_from(integer(name, default)?)
                .map_err(|_| format!("{name} exceeds supported range"))
        };
        Ok(Self {
            telegram_bot_token,
            supabase_url,
            supabase_key,
            monitor_interval: Duration::from_secs(monitor_seconds),
            max_posts_per_check: count("MAX_POSTS_PER_CHECK", "5")?,
            alert_only_recent_posts: read("ALERT_ONLY_RECENT_POSTS")
                .unwrap_or_else(|| "true".into())
                .eq_ignore_ascii_case("true"),
            log_level: read("LOG_LEVEL").unwrap_or_else(|| "INFO".into()),
            tiktok_request_delay: Duration::from_secs(integer("TIKTOK_REQUEST_DELAY", "2")?),
            tiktok_max_retries: count("TIKTOK_MAX_RETRIES", "3")?,
        })
    }
}
