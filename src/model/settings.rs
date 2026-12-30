use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Default online geocoder address (ADR 0003, ADR 0012).
pub const DEFAULT_GEOCODER_URL: &str = "https://nominatim.openstreetmap.org/reverse";

/// Default daily request limit for Nominatim (ADR 0012).
pub const DEFAULT_NOMINATIM_DAILY_LIMIT: u32 = 500;

/// Default minimum delay between Nominatim requests in milliseconds (ADR 0012).
pub const DEFAULT_NOMINATIM_DELAY_MS: u64 = 1000;

/// Default HTTPS timezone service address (ADR 0012).
pub const DEFAULT_TIMEZONE_URL: &str = "https://secure.geonames.org/timezoneJSON";

/// Default daily request limit for the timezone service (ADR 0012).
pub const DEFAULT_TIMEZONE_DAILY_LIMIT: u32 = 1000;

/// Default minimum delay between timezone service requests in milliseconds (ADR 0012).
pub const DEFAULT_TIMEZONE_DELAY_MS: u64 = 200;

/// Default decimal places used for online queries and cache keys (ADR 0012).
pub const DEFAULT_QUERY_DECIMALS: u8 = 4;

/// Maximum permitted daily request limit in configuration.
pub const MAX_DAILY_LIMIT: u32 = 100_000;

/// Maximum permitted delay between requests in milliseconds (one hour).
pub const MAX_DELAY_MS: u64 = 3_600_000;

/// Default thumbnail sizes in pixels along the longest side.
pub const DEFAULT_SIZES: [u32; 3] = [128, 512, 1024];

/// Default HTTP `User-Agent` header value.
pub fn default_user_agent() -> String {
    concat!("flagged_thumbs/", env!("CARGO_PKG_VERSION")).to_owned()
}

/// Output format of thumbnails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThumbnailFormat {
    Avif,
    Jpeg,
}

impl ThumbnailFormat {
    /// File extension in `web`.
    pub const fn extension(self) -> &'static str {
        match self {
            ThumbnailFormat::Avif => "avif",
            ThumbnailFormat::Jpeg => "jpg",
        }
    }

    /// Name in JSON and on the command line.
    pub const fn as_str(self) -> &'static str {
        match self {
            ThumbnailFormat::Avif => "avif",
            ThumbnailFormat::Jpeg => "jpeg",
        }
    }
}

/// Settings for the online Nominatim reverse geocoder (ADR 0012).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NominatimConfig {
    pub url: String,
    pub user_agent: String,
    pub user: Option<String>,
    pub daily_limit: u32,
    pub delay_ms: u64,
}

impl Default for NominatimConfig {
    fn default() -> Self {
        Self {
            url: DEFAULT_GEOCODER_URL.to_owned(),
            user_agent: default_user_agent(),
            user: None,
            daily_limit: DEFAULT_NOMINATIM_DAILY_LIMIT,
            delay_ms: DEFAULT_NOMINATIM_DELAY_MS,
        }
    }
}

/// Settings for the optional HTTPS timezone service (ADR 0012).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimezoneServiceConfig {
    pub enabled: bool,
    pub url: String,
    pub username: Option<String>,
    pub daily_limit: u32,
    pub delay_ms: u64,
}

impl Default for TimezoneServiceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: DEFAULT_TIMEZONE_URL.to_owned(),
            username: None,
            daily_limit: DEFAULT_TIMEZONE_DAILY_LIMIT,
            delay_ms: DEFAULT_TIMEZONE_DELAY_MS,
        }
    }
}

/// Settings for persistent online-service caching and coordinate rounding (ADR 0011, ADR 0012).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheConfig {
    /// Persistent state file is only used when enabled via configuration.
    pub enabled: bool,
    /// Explicit state file path; `None` selects the platform user cache directory when enabled.
    pub path: Option<PathBuf>,
    /// Decimal places for online queries and cache keys (0 to 6, default 4).
    pub query_decimals: u8,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            path: None,
            query_decimals: DEFAULT_QUERY_DECIMALS,
        }
    }
}

/// Options of one run, fixed before the pipeline starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub recursive: bool,
    pub offline: bool,
    pub geocoder_url: String,
    pub no_redact: bool,
    pub sizes: Vec<u32>,
    pub thumbnail_format: ThumbnailFormat,
    pub gps_decimals: u8,
    pub timezone: Option<String>,
    pub tag_model: Option<PathBuf>,
    pub weather: bool,
    pub nominatim: NominatimConfig,
    pub timezone_service: TimezoneServiceConfig,
    pub cache: CacheConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recursive: false,
            offline: false,
            geocoder_url: DEFAULT_GEOCODER_URL.to_owned(),
            no_redact: false,
            sizes: DEFAULT_SIZES.to_vec(),
            thumbnail_format: ThumbnailFormat::Avif,
            gps_decimals: 2,
            timezone: None,
            tag_model: None,
            weather: false,
            nominatim: NominatimConfig::default(),
            timezone_service: TimezoneServiceConfig::default(),
            cache: CacheConfig::default(),
        }
    }
}
