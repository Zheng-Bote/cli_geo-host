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

/// Default daily request limit for Open-Meteo historical weather (ADR 0009, ADR 0020).
pub const DEFAULT_WEATHER_DAILY_LIMIT: u32 = 2000;

/// Default and minimum delay between Open-Meteo requests in milliseconds (ADR 0009, ADR 0020).
pub const DEFAULT_WEATHER_DELAY_MS: u64 = 200;

/// Default HTTPS endpoint for the optional geocode.xyz service (ADR 0021).
pub const DEFAULT_GEOCODE_XYZ_URL: &str = "https://geocode.xyz";

/// Default daily request limit for geocode.xyz (ADR 0021).
pub const DEFAULT_GEOCODE_XYZ_DAILY_LIMIT: u32 = 500;

/// Default and public minimum delay between geocode.xyz requests in milliseconds (ADR 0021).
pub const DEFAULT_GEOCODE_XYZ_DELAY_MS: u64 = 1000;

/// Default decimal places used for online queries and cache keys (ADR 0012).
pub const DEFAULT_QUERY_DECIMALS: u8 = 4;

/// Maximum permitted daily request limit in configuration.
pub const MAX_DAILY_LIMIT: u32 = 100_000;

/// Maximum permitted delay between requests in milliseconds (one hour).
pub const MAX_DELAY_MS: u64 = 3_600_000;

/// Default minimum AI tag probability in basis points (1000 = 0.10, ADR 0008, ADR 0013).
pub const DEFAULT_AI_TAG_MIN_CONFIDENCE_BP: u16 = 1_000;

/// Default maximum number of AI tags written per photo (ADR 0008, ADR 0013).
pub const DEFAULT_AI_TAG_MAX_TAGS: usize = 5;

/// Maximum permitted number of AI tags in configuration.
pub const MAX_AI_TAG_COUNT: usize = 20;

/// Default pixelation block size in pixels (ADR 0013).
pub const DEFAULT_REDACT_BLOCK_SIZE: u32 = 16;

/// Minimum and maximum pixelation block size in pixels (ADR 0013).
pub const MIN_REDACT_BLOCK_SIZE: u32 = 2;
pub const MAX_REDACT_BLOCK_SIZE: u32 = 128;

/// Default Gaussian blur sigma in tenths (240 = 24.0, ADR 0013).
pub const DEFAULT_REDACT_BLUR_SIGMA_TENTHS: u16 = 240;

/// Minimum and maximum Gaussian blur sigma in tenths (1.0..=100.0, ADR 0013).
pub const MIN_REDACT_BLUR_SIGMA_TENTHS: u16 = 10;
pub const MAX_REDACT_BLUR_SIGMA_TENTHS: u16 = 1000;

/// Default oMLX loopback base URL (macOS default, ADR 0015).
pub const DEFAULT_OMLX_URL: &str = "http://127.0.0.1:8000";

/// Default Ollama loopback base URL (non-macOS default, ADR 0015).
pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";

/// Default maximum image edge length sent to the VLM (ADR 0015).
pub const DEFAULT_DESCRIPTION_MAX_DIMENSION: u32 = 1280;
pub const MIN_DESCRIPTION_MAX_DIMENSION: u32 = 256;
pub const MAX_DESCRIPTION_MAX_DIMENSION: u32 = 2048;

/// Default VLM HTTP timeout in seconds (ADR 0015).
pub const DEFAULT_DESCRIPTION_TIMEOUT_SECS: u64 = 120;
pub const MIN_DESCRIPTION_TIMEOUT_SECS: u64 = 5;
pub const MAX_DESCRIPTION_TIMEOUT_SECS: u64 = 600;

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

/// Visual redaction style applied to detected faces and licence plates (ADR 0013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RedactionStyle {
    #[default]
    Blur,
    Pixelate,
    Blackout,
}

/// Optional external model directory and file path overrides (ADR 0013).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelsConfig {
    pub dir: Option<PathBuf>,
    pub tag_model: Option<PathBuf>,
    pub face_model: Option<PathBuf>,
    pub ocr_det_model: Option<PathBuf>,
    pub ocr_rec_model: Option<PathBuf>,
    pub ocr_rec_config: Option<PathBuf>,
}

/// Settings for the `ai-tagging` stage (ADR 0013).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiTaggingConfig {
    pub enabled: bool,
    /// Minimum probability in basis points (`0..=10_000`, where `1_000` is `0.10`).
    pub min_confidence_bp: u16,
    /// Maximum number of tags kept per photo (`1..=20`).
    pub max_tags: usize,
}

impl AiTaggingConfig {
    /// Minimum probability as `f32` (`0.0..=1.0`).
    pub fn min_confidence(&self) -> f32 {
        f32::from(self.min_confidence_bp) / 10_000.0
    }
}

impl Default for AiTaggingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_confidence_bp: DEFAULT_AI_TAG_MIN_CONFIDENCE_BP,
            max_tags: DEFAULT_AI_TAG_MAX_TAGS,
        }
    }
}

/// Settings for the `weather-enrich` stage (ADR 0009, ADR 0013, ADR 0020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeatherConfig {
    pub enabled: bool,
    pub daily_limit: u32,
    pub delay_ms: u64,
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            daily_limit: DEFAULT_WEATHER_DAILY_LIMIT,
            delay_ms: DEFAULT_WEATHER_DELAY_MS,
        }
    }
}

/// Settings for the `privacy-redact` stage (ADR 0013).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyRedactConfig {
    pub enabled: bool,
    pub style: RedactionStyle,
    pub block_size: u32,
    /// Gaussian blur sigma in tenths (`10..=1000`, where `240` is `24.0`).
    pub blur_sigma_tenths: u16,
    pub redact_faces: bool,
    pub redact_plates: bool,
}

impl PrivacyRedactConfig {
    /// Gaussian blur sigma as `f32`.
    pub fn blur_sigma(&self) -> f32 {
        f32::from(self.blur_sigma_tenths) / 10.0
    }
}

impl Default for PrivacyRedactConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            style: RedactionStyle::Blur,
            block_size: DEFAULT_REDACT_BLOCK_SIZE,
            blur_sigma_tenths: DEFAULT_REDACT_BLUR_SIGMA_TENTHS,
            redact_faces: true,
            redact_plates: true,
        }
    }
}

/// Settings for copyright attribution in JSON and optional original writeback (ADR 0017).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CopyrightConfig {
    pub notice: Option<String>,
}

/// Settings for optional lossless metadata writeback into original files (ADR 0014, ADR 0017).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WritebackConfig {
    pub enabled: bool,
    pub address: bool,
    pub timezone: bool,
    pub country_flag: bool,
    pub keywords: bool,
    pub description: bool,
    pub copyright: bool,
    pub weather: bool,
    pub overwrite: bool,
}

impl Default for WritebackConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            address: true,
            timezone: true,
            country_flag: true,
            keywords: true,
            description: true,
            copyright: true,
            weather: true,
            overwrite: false,
        }
    }
}

/// Configured VLM backend choice for generating missing photo descriptions (ADR 0015).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DescriptionBackend {
    #[default]
    Auto,
    Omlx,
    Ollama,
}

/// Concrete VLM backend after platform resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResolvedDescriptionBackend {
    Omlx,
    Ollama,
}

impl ResolvedDescriptionBackend {
    /// Source identifier written into the JSON record.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Omlx => "omlx",
            Self::Ollama => "ollama",
        }
    }

    /// Default loopback base URL of this backend.
    pub const fn default_url(self) -> &'static str {
        match self {
            Self::Omlx => DEFAULT_OMLX_URL,
            Self::Ollama => DEFAULT_OLLAMA_URL,
        }
    }
}

impl DescriptionBackend {
    /// Resolves `Auto` to `Omlx` on macOS and `Ollama` on all other platforms.
    pub const fn resolve(self) -> ResolvedDescriptionBackend {
        match self {
            Self::Omlx => ResolvedDescriptionBackend::Omlx,
            Self::Ollama => ResolvedDescriptionBackend::Ollama,
            Self::Auto => {
                if cfg!(target_os = "macos") {
                    ResolvedDescriptionBackend::Omlx
                } else {
                    ResolvedDescriptionBackend::Ollama
                }
            }
        }
    }
}

/// Settings for optional local VLM photo description generation (ADR 0015).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescriptionConfig {
    pub enabled: bool,
    pub backend: DescriptionBackend,
    pub url: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub max_dimension: u32,
    pub timeout_seconds: u64,
}

impl DescriptionConfig {
    /// Effective base URL (configured URL or default URL of the resolved backend).
    pub fn effective_url(&self) -> String {
        let raw = self
            .url
            .as_deref()
            .unwrap_or_else(|| self.backend.resolve().default_url());
        raw.trim_end_matches('/').to_owned()
    }
}

impl Default for DescriptionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: DescriptionBackend::Auto,
            url: None,
            model: None,
            api_key: None,
            max_dimension: DEFAULT_DESCRIPTION_MAX_DIMENSION,
            timeout_seconds: DEFAULT_DESCRIPTION_TIMEOUT_SECS,
        }
    }
}

/// Settings for the online Nominatim reverse geocoder (ADR 0012, ADR 0021).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NominatimConfig {
    pub url: String,
    pub user_agent: String,
    pub user: Option<String>,
    pub daily_limit: u32,
    pub delay_ms: u64,
    /// When true, performs a second rate-limited request with the country's primary language
    /// for non-English countries to populate `local_*` / `address_local`.
    pub fetch_local_names: bool,
}

impl Default for NominatimConfig {
    fn default() -> Self {
        Self {
            url: DEFAULT_GEOCODER_URL.to_owned(),
            user_agent: default_user_agent(),
            user: None,
            daily_limit: DEFAULT_NOMINATIM_DAILY_LIMIT,
            delay_ms: DEFAULT_NOMINATIM_DELAY_MS,
            fetch_local_names: false,
        }
    }
}

/// Ordering role for the optional geocode.xyz online service (ADR 0021).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GeocodeXyzRole {
    /// Queried after embedded `places.bin` and Nominatim (or GeoNames Timezone).
    #[default]
    Fallback,
    /// Queried directly after embedded `places.bin`, with Nominatim (or GeoNames Timezone) as fallback.
    Primary,
}

/// Settings for the optional HTTPS geocode.xyz service (ADR 0021).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeocodeXyzConfig {
    pub enabled: bool,
    pub url: String,
    pub api_key: Option<String>,
    pub daily_limit: u32,
    pub delay_ms: u64,
    pub role: GeocodeXyzRole,
}

impl Default for GeocodeXyzConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: DEFAULT_GEOCODE_XYZ_URL.to_owned(),
            api_key: None,
            daily_limit: DEFAULT_GEOCODE_XYZ_DAILY_LIMIT,
            delay_ms: DEFAULT_GEOCODE_XYZ_DELAY_MS,
            role: GeocodeXyzRole::Fallback,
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
    pub geocode_xyz: GeocodeXyzConfig,
    pub timezone_service: TimezoneServiceConfig,
    pub cache: CacheConfig,
    pub models: ModelsConfig,
    pub ai_tagging: AiTaggingConfig,
    pub weather_config: WeatherConfig,
    pub privacy_redact: PrivacyRedactConfig,
    pub writeback: WritebackConfig,
    pub description: DescriptionConfig,
    pub copyright: CopyrightConfig,
    pub copyright_cli: Option<String>,
    pub dry_run: bool,
    pub skip_existing: bool,
    pub progress: bool,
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
            geocode_xyz: GeocodeXyzConfig::default(),
            timezone_service: TimezoneServiceConfig::default(),
            cache: CacheConfig::default(),
            models: ModelsConfig::default(),
            ai_tagging: AiTaggingConfig::default(),
            weather_config: WeatherConfig::default(),
            privacy_redact: PrivacyRedactConfig::default(),
            writeback: WritebackConfig::default(),
            description: DescriptionConfig::default(),
            copyright: CopyrightConfig::default(),
            copyright_cli: None,
            dry_run: false,
            skip_existing: false,
            progress: false,
        }
    }
}
