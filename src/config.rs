//! TOML configuration file loader and validator (ADR 0011, ADR 0012).

use crate::model::{
    default_user_agent, AiTaggingConfig, CacheConfig, CopyrightConfig, DescriptionBackend,
    DescriptionConfig, GeocodeXyzConfig, GeocodeXyzRole, ModelsConfig, NominatimConfig,
    PrivacyRedactConfig, RedactionStyle, TimezoneServiceConfig, WeatherConfig, WritebackConfig,
    DEFAULT_AI_TAG_MAX_TAGS, DEFAULT_AI_TAG_MIN_CONFIDENCE_BP, DEFAULT_DESCRIPTION_MAX_DIMENSION,
    DEFAULT_DESCRIPTION_TIMEOUT_SECS, DEFAULT_GEOCODER_URL, DEFAULT_GEOCODE_XYZ_DAILY_LIMIT,
    DEFAULT_GEOCODE_XYZ_DELAY_MS, DEFAULT_GEOCODE_XYZ_URL, DEFAULT_NOMINATIM_DAILY_LIMIT,
    DEFAULT_NOMINATIM_DELAY_MS, DEFAULT_QUERY_DECIMALS, DEFAULT_REDACT_BLOCK_SIZE,
    DEFAULT_REDACT_BLUR_SIGMA_TENTHS, DEFAULT_TIMEZONE_DAILY_LIMIT, DEFAULT_TIMEZONE_DELAY_MS,
    DEFAULT_TIMEZONE_URL, DEFAULT_WEATHER_DAILY_LIMIT, DEFAULT_WEATHER_DELAY_MS, MAX_AI_TAG_COUNT,
    MAX_DAILY_LIMIT, MAX_DELAY_MS, MAX_DESCRIPTION_MAX_DIMENSION, MAX_DESCRIPTION_TIMEOUT_SECS,
    MAX_REDACT_BLOCK_SIZE, MAX_REDACT_BLUR_SIGMA_TENTHS, MIN_DESCRIPTION_MAX_DIMENSION,
    MIN_DESCRIPTION_TIMEOUT_SECS, MIN_REDACT_BLOCK_SIZE, MIN_REDACT_BLUR_SIGMA_TENTHS,
};
use serde::Deserialize;
use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Maximum configuration file size (1 MiB).
pub const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Environment variable overriding `[timezone].username`.
pub const ENV_TIMEZONE_USER: &str = "FLAGGED_THUMBS_TIMEZONE_USER";

/// Environment variable overriding `[description].api_key`.
pub const ENV_DESCRIPTION_API_KEY: &str = "FLAGGED_THUMBS_DESCRIPTION_API_KEY";

/// Environment variable overriding `[geocode_xyz].api_key`.
pub const ENV_GEOCODE_XYZ_KEY: &str = "FLAGGED_THUMBS_GEOCODE_XYZ_KEY";

/// Public Nominatim host that enforces at least 1.0 s delay between requests.
pub const PUBLIC_NOMINATIM_HOST: &str = "nominatim.openstreetmap.org";

/// Public geocode.xyz host that enforces at least 1.0 s delay between requests.
pub const PUBLIC_GEOCODE_XYZ_HOST: &str = "geocode.xyz";

/// Public GeoNames HTTPS host requiring a username.
pub const GEONAMES_HOST: &str = "secure.geonames.org";

const MAX_HEADER_VALUE_CHARS: usize = 200;
const MAX_COPYRIGHT_CHARS: usize = 500;

/// Validated configuration loaded from a TOML file (or defaults if no file exists).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoadedConfig {
    pub nominatim: NominatimConfig,
    pub geocode_xyz: GeocodeXyzConfig,
    pub timezone_service: TimezoneServiceConfig,
    pub cache: CacheConfig,
    pub models: ModelsConfig,
    pub ai_tagging: AiTaggingConfig,
    pub weather: WeatherConfig,
    pub privacy_redact: PrivacyRedactConfig,
    pub writeback: WritebackConfig,
    pub description: DescriptionConfig,
    pub copyright: CopyrightConfig,
    pub loaded_from: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    nominatim: Option<RawNominatim>,
    geocode_xyz: Option<RawGeocodeXyz>,
    timezone: Option<RawTimezone>,
    cache: Option<RawCache>,
    models: Option<RawModels>,
    ai_tagging: Option<RawAiTagging>,
    weather: Option<RawWeather>,
    privacy_redact: Option<RawPrivacyRedact>,
    writeback: Option<RawWriteback>,
    description: Option<RawDescription>,
    copyright: Option<RawCopyright>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNominatim {
    url: Option<String>,
    user_agent: Option<String>,
    user: Option<String>,
    daily_limit: Option<u32>,
    delay_seconds: Option<f64>,
    fetch_local_names: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGeocodeXyz {
    enabled: Option<bool>,
    url: Option<String>,
    api_key: Option<String>,
    daily_limit: Option<u32>,
    delay_seconds: Option<f64>,
    role: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTimezone {
    enabled: Option<bool>,
    url: Option<String>,
    username: Option<String>,
    daily_limit: Option<u32>,
    delay_seconds: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCache {
    enabled: Option<bool>,
    path: Option<String>,
    query_decimals: Option<u8>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawModels {
    dir: Option<String>,
    tag_model: Option<String>,
    face_model: Option<String>,
    ocr_det_model: Option<String>,
    ocr_rec_model: Option<String>,
    ocr_rec_config: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAiTagging {
    enabled: Option<bool>,
    min_confidence: Option<f64>,
    max_tags: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWeather {
    enabled: Option<bool>,
    daily_limit: Option<u32>,
    delay_seconds: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPrivacyRedact {
    enabled: Option<bool>,
    style: Option<String>,
    block_size: Option<u32>,
    blur_sigma: Option<f64>,
    redact_faces: Option<bool>,
    redact_plates: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWriteback {
    enabled: Option<bool>,
    address: Option<bool>,
    timezone: Option<bool>,
    country_flag: Option<bool>,
    keywords: Option<bool>,
    description: Option<bool>,
    copyright: Option<bool>,
    weather: Option<bool>,
    overwrite: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCopyright {
    notice: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDescription {
    enabled: Option<bool>,
    backend: Option<String>,
    url: Option<String>,
    model: Option<String>,
    api_key: Option<String>,
    max_dimension: Option<u32>,
    timeout_seconds: Option<u64>,
}

/// Loads configuration from `explicit` (mandatory if provided) or from default search paths.
pub fn load_for_cli(explicit: Option<&Path>) -> Result<LoadedConfig, String> {
    let env_tz_user = env_non_empty(ENV_TIMEZONE_USER);
    let env_desc_key = env_non_empty(ENV_DESCRIPTION_API_KEY);
    let env_gxyz_key = env_non_empty(ENV_GEOCODE_XYZ_KEY);
    let mut loaded = load_with_search(explicit, &default_config_paths(), env_tz_user.as_deref())?;
    if let Some(key) = env_desc_key {
        validate_header_or_param(&key, "description.api_key")?;
        loaded.description.api_key = Some(key);
    }
    if let Some(key) = env_gxyz_key {
        validate_header_or_param(&key, "geocode_xyz.api_key")?;
        loaded.geocode_xyz.api_key = Some(key);
    }
    Ok(loaded)
}

/// Loads configuration using caller-supplied default search paths and optional env override.
pub fn load_with_search(
    explicit: Option<&Path>,
    default_paths: &[PathBuf],
    env_timezone_user: Option<&str>,
) -> Result<LoadedConfig, String> {
    let selected = match explicit {
        Some(path) => Some((path.to_path_buf(), true)),
        None => default_paths
            .iter()
            .find(|path| path.exists())
            .map(|path| (path.clone(), false)),
    };
    let mut loaded = match selected {
        Some((path, is_explicit)) => {
            let text = read_config_file(&path, is_explicit)?;
            let mut parsed = parse_toml(&text)?;
            parsed.loaded_from = Some(path);
            parsed
        }
        None => LoadedConfig::default(),
    };
    if let Some(user) = env_timezone_user.map(str::trim).filter(|s| !s.is_empty()) {
        validate_header_or_param(user, "timezone username")?;
        loaded.timezone_service.username = Some(user.to_owned());
    }
    Ok(loaded)
}

/// Parses and validates TOML configuration text.
pub fn parse_toml(text: &str) -> Result<LoadedConfig, String> {
    let raw: RawConfig =
        toml::from_str(text).map_err(|error| format!("invalid TOML configuration: {error}"))?;

    let nominatim = build_nominatim(raw.nominatim)?;
    let geocode_xyz = build_geocode_xyz(raw.geocode_xyz)?;
    let timezone_service = build_timezone(raw.timezone)?;
    let cache = build_cache(raw.cache)?;
    let models = build_models(raw.models)?;
    let ai_tagging = build_ai_tagging(raw.ai_tagging)?;
    let weather = build_weather(raw.weather)?;
    let privacy_redact = build_privacy_redact(raw.privacy_redact)?;
    let writeback = build_writeback(raw.writeback);
    let description = build_description(raw.description)?;
    let copyright = build_copyright(raw.copyright)?;

    Ok(LoadedConfig {
        nominatim,
        geocode_xyz,
        timezone_service,
        cache,
        models,
        ai_tagging,
        weather,
        privacy_redact,
        writeback,
        description,
        copyright,
        loaded_from: None,
    })
}

fn build_nominatim(raw: Option<RawNominatim>) -> Result<NominatimConfig, String> {
    let Some(raw) = raw else {
        return Ok(NominatimConfig::default());
    };
    let url = raw.url.unwrap_or_else(|| DEFAULT_GEOCODER_URL.to_owned());
    let host = validate_https_url(&url, "nominatim.url")?;

    let user_agent = raw.user_agent.unwrap_or_else(default_user_agent);
    validate_user_agent(&user_agent)?;

    let user = match raw.user {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_header_or_param(trimmed, "nominatim.user")?;
                Some(trimmed.to_owned())
            }
        }
        None => None,
    };

    let daily_limit = raw.daily_limit.unwrap_or(DEFAULT_NOMINATIM_DAILY_LIMIT);
    validate_daily_limit(daily_limit, "nominatim.daily_limit")?;

    let delay_ms = match raw.delay_seconds {
        Some(seconds) => validate_delay_seconds(seconds, "nominatim.delay_seconds", 0.0)?,
        None => DEFAULT_NOMINATIM_DELAY_MS,
    };
    validate_public_nominatim_delay(&host, delay_ms)?;
    let fetch_local_names = raw.fetch_local_names.unwrap_or(false);

    Ok(NominatimConfig {
        url,
        user_agent,
        user,
        daily_limit,
        delay_ms,
        fetch_local_names,
    })
}

fn build_geocode_xyz(raw: Option<RawGeocodeXyz>) -> Result<GeocodeXyzConfig, String> {
    let Some(raw) = raw else {
        return Ok(GeocodeXyzConfig::default());
    };
    let enabled = raw.enabled.unwrap_or(false);
    let url = raw
        .url
        .unwrap_or_else(|| DEFAULT_GEOCODE_XYZ_URL.to_owned())
        .trim_end_matches('/')
        .to_owned();
    let host = validate_https_url(&url, "geocode_xyz.url")?;

    let api_key = match raw.api_key {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_header_or_param(trimmed, "geocode_xyz.api_key")?;
                Some(trimmed.to_owned())
            }
        }
        None => None,
    };

    let daily_limit = raw.daily_limit.unwrap_or(DEFAULT_GEOCODE_XYZ_DAILY_LIMIT);
    validate_daily_limit(daily_limit, "geocode_xyz.daily_limit")?;

    let delay_ms = match raw.delay_seconds {
        Some(seconds) => validate_delay_seconds(seconds, "geocode_xyz.delay_seconds", 0.0)?,
        None => DEFAULT_GEOCODE_XYZ_DELAY_MS,
    };
    if host.eq_ignore_ascii_case(PUBLIC_GEOCODE_XYZ_HOST) && delay_ms < DEFAULT_GEOCODE_XYZ_DELAY_MS
    {
        return Err(format!(
            "geocode_xyz.delay_seconds must be at least 1.0 for {PUBLIC_GEOCODE_XYZ_HOST}"
        ));
    }

    let role = match raw.role.as_deref() {
        None => GeocodeXyzRole::Fallback,
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "fallback" => GeocodeXyzRole::Fallback,
            "primary" => GeocodeXyzRole::Primary,
            other => {
                return Err(format!(
                    "invalid geocode_xyz.role '{other}'; expected fallback or primary"
                ));
            }
        },
    };

    Ok(GeocodeXyzConfig {
        enabled,
        url,
        api_key,
        daily_limit,
        delay_ms,
        role,
    })
}

fn build_timezone(raw: Option<RawTimezone>) -> Result<TimezoneServiceConfig, String> {
    let Some(raw) = raw else {
        return Ok(TimezoneServiceConfig::default());
    };
    let enabled = raw.enabled.unwrap_or(true);
    let url = raw.url.unwrap_or_else(|| DEFAULT_TIMEZONE_URL.to_owned());
    validate_https_url(&url, "timezone.url")?;

    let username = match raw.username {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_header_or_param(trimmed, "timezone.username")?;
                Some(trimmed.to_owned())
            }
        }
        None => None,
    };

    let daily_limit = raw.daily_limit.unwrap_or(DEFAULT_TIMEZONE_DAILY_LIMIT);
    validate_daily_limit(daily_limit, "timezone.daily_limit")?;

    let delay_ms = match raw.delay_seconds {
        Some(seconds) => validate_delay_seconds(seconds, "timezone.delay_seconds", 0.0)?,
        None => DEFAULT_TIMEZONE_DELAY_MS,
    };

    Ok(TimezoneServiceConfig {
        enabled,
        url,
        username,
        daily_limit,
        delay_ms,
    })
}

fn build_cache(raw: Option<RawCache>) -> Result<CacheConfig, String> {
    // When a configuration file is loaded, persistent caching defaults to enabled
    // unless explicitly disabled via `[cache] enabled = false`.
    let Some(raw) = raw else {
        return Ok(CacheConfig {
            enabled: true,
            path: None,
            query_decimals: DEFAULT_QUERY_DECIMALS,
        });
    };
    let enabled = raw.enabled.unwrap_or(true);
    let path = match raw.path {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().any(char::is_control) {
                return Err("cache.path must not contain control characters".to_owned());
            } else {
                Some(PathBuf::from(trimmed))
            }
        }
        None => None,
    };
    let query_decimals = raw.query_decimals.unwrap_or(DEFAULT_QUERY_DECIMALS);
    validate_query_decimals(query_decimals)?;
    Ok(CacheConfig {
        enabled,
        path,
        query_decimals,
    })
}

fn optional_path(value: Option<String>, label: &str) -> Result<Option<PathBuf>, String> {
    match value {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if trimmed.chars().any(char::is_control) {
                Err(format!("{label} must not contain control characters"))
            } else {
                Ok(Some(PathBuf::from(trimmed)))
            }
        }
        None => Ok(None),
    }
}

fn build_models(raw: Option<RawModels>) -> Result<ModelsConfig, String> {
    let Some(raw) = raw else {
        return Ok(ModelsConfig::default());
    };
    Ok(ModelsConfig {
        dir: optional_path(raw.dir, "models.dir")?,
        tag_model: optional_path(raw.tag_model, "models.tag_model")?,
        face_model: optional_path(raw.face_model, "models.face_model")?,
        ocr_det_model: optional_path(raw.ocr_det_model, "models.ocr_det_model")?,
        ocr_rec_model: optional_path(raw.ocr_rec_model, "models.ocr_rec_model")?,
        ocr_rec_config: optional_path(raw.ocr_rec_config, "models.ocr_rec_config")?,
    })
}

fn build_ai_tagging(raw: Option<RawAiTagging>) -> Result<AiTaggingConfig, String> {
    let Some(raw) = raw else {
        return Ok(AiTaggingConfig::default());
    };
    let enabled = raw.enabled.unwrap_or(true);
    let min_confidence_bp = match raw.min_confidence {
        Some(value) => {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err("ai_tagging.min_confidence must be between 0.0 and 1.0".to_owned());
            }
            (value * 10_000.0).round() as u16
        }
        None => DEFAULT_AI_TAG_MIN_CONFIDENCE_BP,
    };
    let max_tags = raw.max_tags.unwrap_or(DEFAULT_AI_TAG_MAX_TAGS);
    if max_tags == 0 || max_tags > MAX_AI_TAG_COUNT {
        return Err(format!(
            "ai_tagging.max_tags must be between 1 and {MAX_AI_TAG_COUNT}"
        ));
    }
    Ok(AiTaggingConfig {
        enabled,
        min_confidence_bp,
        max_tags,
    })
}

fn build_weather(raw: Option<RawWeather>) -> Result<WeatherConfig, String> {
    let Some(raw) = raw else {
        return Ok(WeatherConfig::default());
    };
    let enabled = raw.enabled.unwrap_or(false);
    let daily_limit = raw.daily_limit.unwrap_or(DEFAULT_WEATHER_DAILY_LIMIT);
    validate_daily_limit(daily_limit, "weather.daily_limit")?;
    let delay_ms = match raw.delay_seconds {
        Some(seconds) => validate_delay_seconds(seconds, "weather.delay_seconds", 0.2)?,
        None => DEFAULT_WEATHER_DELAY_MS,
    };
    Ok(WeatherConfig {
        enabled,
        daily_limit,
        delay_ms,
    })
}

fn build_privacy_redact(raw: Option<RawPrivacyRedact>) -> Result<PrivacyRedactConfig, String> {
    let Some(raw) = raw else {
        return Ok(PrivacyRedactConfig::default());
    };
    let enabled = raw.enabled.unwrap_or(true);
    let style = match raw.style.as_deref() {
        None => RedactionStyle::Blur,
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "blur" | "gaussian" => RedactionStyle::Blur,
            "pixelate" | "mosaic" => RedactionStyle::Pixelate,
            "blackout" | "solid" => RedactionStyle::Blackout,
            other => {
                return Err(format!(
                    "invalid privacy_redact.style '{other}'; expected blur, pixelate or blackout"
                ));
            }
        },
    };
    let block_size = raw.block_size.unwrap_or(DEFAULT_REDACT_BLOCK_SIZE);
    if !(MIN_REDACT_BLOCK_SIZE..=MAX_REDACT_BLOCK_SIZE).contains(&block_size) {
        return Err(format!(
            "privacy_redact.block_size must be between {MIN_REDACT_BLOCK_SIZE} and {MAX_REDACT_BLOCK_SIZE}"
        ));
    }
    let blur_sigma_tenths = match raw.blur_sigma {
        Some(value) => {
            let min = f64::from(MIN_REDACT_BLUR_SIGMA_TENTHS) / 10.0;
            let max = f64::from(MAX_REDACT_BLUR_SIGMA_TENTHS) / 10.0;
            if !value.is_finite() || !(min..=max).contains(&value) {
                return Err(format!(
                    "privacy_redact.blur_sigma must be between {min:.1} and {max:.1}"
                ));
            }
            (value * 10.0).round() as u16
        }
        None => DEFAULT_REDACT_BLUR_SIGMA_TENTHS,
    };
    let redact_faces = raw.redact_faces.unwrap_or(true);
    let redact_plates = raw.redact_plates.unwrap_or(true);
    Ok(PrivacyRedactConfig {
        enabled,
        style,
        block_size,
        blur_sigma_tenths,
        redact_faces,
        redact_plates,
    })
}

fn build_writeback(raw: Option<RawWriteback>) -> WritebackConfig {
    let Some(raw) = raw else {
        return WritebackConfig::default();
    };
    WritebackConfig {
        enabled: raw.enabled.unwrap_or(false),
        address: raw.address.unwrap_or(true),
        timezone: raw.timezone.unwrap_or(true),
        country_flag: raw.country_flag.unwrap_or(true),
        keywords: raw.keywords.unwrap_or(true),
        description: raw.description.unwrap_or(true),
        copyright: raw.copyright.unwrap_or(true),
        weather: raw.weather.unwrap_or(true),
        overwrite: raw.overwrite.unwrap_or(false),
    }
}

fn build_copyright(raw: Option<RawCopyright>) -> Result<CopyrightConfig, String> {
    let Some(raw) = raw else {
        return Ok(CopyrightConfig::default());
    };
    let notice = match raw.notice {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_copyright(trimmed, "copyright.notice")?;
                Some(trimmed.to_owned())
            }
        }
        None => None,
    };
    Ok(CopyrightConfig { notice })
}

/// Validates a copyright notice string (non-empty when checked by CLI, no control characters, bounded length).
pub fn validate_copyright(value: &str, label: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} must not be empty"));
    }
    if trimmed.chars().count() > MAX_COPYRIGHT_CHARS {
        return Err(format!(
            "{label} must be at most {MAX_COPYRIGHT_CHARS} characters"
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(format!("{label} must not contain control characters"));
    }
    Ok(())
}

fn build_description(raw: Option<RawDescription>) -> Result<DescriptionConfig, String> {
    let Some(raw) = raw else {
        return Ok(DescriptionConfig::default());
    };
    let enabled = raw.enabled.unwrap_or(false);
    let backend = match raw.backend.as_deref() {
        None => DescriptionBackend::Auto,
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "auto" => DescriptionBackend::Auto,
            "omlx" => DescriptionBackend::Omlx,
            "ollama" => DescriptionBackend::Ollama,
            other => {
                return Err(format!(
                    "invalid description.backend '{other}'; expected auto, omlx or ollama"
                ));
            }
        },
    };
    let url = match raw.url {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_vlm_url(trimmed, "description.url")?;
                Some(trimmed.trim_end_matches('/').to_owned())
            }
        }
        None => None,
    };
    let model = match raw.model {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_header_or_param(trimmed, "description.model")?;
                Some(trimmed.to_owned())
            }
        }
        None => None,
    };
    let api_key = match raw.api_key {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_header_or_param(trimmed, "description.api_key")?;
                Some(trimmed.to_owned())
            }
        }
        None => None,
    };
    let max_dimension = raw
        .max_dimension
        .unwrap_or(DEFAULT_DESCRIPTION_MAX_DIMENSION);
    if !(MIN_DESCRIPTION_MAX_DIMENSION..=MAX_DESCRIPTION_MAX_DIMENSION).contains(&max_dimension) {
        return Err(format!(
            "description.max_dimension must be between {MIN_DESCRIPTION_MAX_DIMENSION} and {MAX_DESCRIPTION_MAX_DIMENSION}"
        ));
    }
    let timeout_seconds = raw
        .timeout_seconds
        .unwrap_or(DEFAULT_DESCRIPTION_TIMEOUT_SECS);
    if !(MIN_DESCRIPTION_TIMEOUT_SECS..=MAX_DESCRIPTION_TIMEOUT_SECS).contains(&timeout_seconds) {
        return Err(format!(
            "description.timeout_seconds must be between {MIN_DESCRIPTION_TIMEOUT_SECS} and {MAX_DESCRIPTION_TIMEOUT_SECS}"
        ));
    }
    Ok(DescriptionConfig {
        enabled,
        backend,
        url,
        model,
        api_key,
        max_dimension,
        timeout_seconds,
    })
}

/// Validates a VLM service URL (ADR 0015): `http://` is permitted exclusively for loopback hosts
/// (`127.0.0.1`, `localhost`, `[::1]`); all other hosts require `https://`.
pub fn validate_vlm_url(url: &str, label: &str) -> Result<String, String> {
    if url
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(format!(
            "{label} must not contain whitespace or control characters"
        ));
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(format!("{label} must include http:// or https://"));
    };
    let is_http = scheme.eq_ignore_ascii_case("http");
    let is_https = scheme.eq_ignore_ascii_case("https");
    if !is_http && !is_https {
        return Err(format!("{label} must use https (or http on loopback)"));
    }
    if rest.is_empty() {
        return Err(format!("{label} has no host"));
    }
    if rest.contains('?') || rest.contains('#') {
        return Err(format!("{label} must not contain a query or fragment"));
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(format!("{label} has no host"));
    }
    if authority.contains('@') {
        return Err(format!("{label} must not contain credentials"));
    }
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        let Some((host, after)) = stripped.split_once(']') else {
            return Err(format!("{label} has an invalid IPv6 host"));
        };
        if host.is_empty() {
            return Err(format!("{label} has no host"));
        }
        if !after.is_empty() {
            let Some(port) = after.strip_prefix(':') else {
                return Err(format!("{label} has an invalid port"));
            };
            validate_port(port, label)?;
        }
        host
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.is_empty() || host.contains(':') {
            return Err(format!("{label} has an invalid host"));
        }
        validate_port(port, label)?;
        host
    } else if authority.contains('[') || authority.contains(']') {
        return Err(format!("{label} has an invalid host"));
    } else {
        authority
    };
    let lower = host.to_ascii_lowercase();
    if is_http && !matches!(lower.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Err(format!(
            "{label} may use http only for loopback (127.0.0.1, localhost, [::1]); use https for '{lower}'"
        ));
    }
    Ok(lower)
}

fn read_config_file(path: &Path, is_explicit: bool) -> Result<String, String> {
    let metadata = fs::metadata(path).map_err(|error| {
        if is_explicit {
            format!("cannot read config file {}: {error}", path.display())
        } else {
            format!(
                "cannot read default config file {}: {error}",
                path.display()
            )
        }
    })?;
    if !metadata.is_file() {
        return Err(format!("config path is not a file: {}", path.display()));
    }
    if metadata.len() > MAX_CONFIG_BYTES {
        return Err(format!(
            "config file {} exceeds {} bytes",
            path.display(),
            MAX_CONFIG_BYTES
        ));
    }
    let file = File::open(path)
        .map_err(|error| format!("cannot open config file {}: {error}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read config file {}: {error}", path.display()))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(format!(
            "config file {} exceeds {} bytes",
            path.display(),
            MAX_CONFIG_BYTES
        ));
    }
    String::from_utf8(bytes)
        .map_err(|_| format!("config file {} is not valid UTF-8", path.display()))
}

/// Validates a service URL (https only, no credentials, query or fragment) and returns the
/// lowercase host name.
pub fn validate_https_url(url: &str, label: &str) -> Result<String, String> {
    if url
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(format!(
            "{label} must not contain whitespace or control characters"
        ));
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(format!("{label} must use https"));
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(format!("{label} must use https"));
    }
    if rest.is_empty() {
        return Err(format!("{label} has no host"));
    }
    if rest.contains('?') || rest.contains('#') {
        return Err(format!("{label} must not contain a query or fragment"));
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(format!("{label} has no host"));
    }
    if authority.contains('@') {
        return Err(format!("{label} must not contain credentials"));
    }
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        let Some((host, after)) = stripped.split_once(']') else {
            return Err(format!("{label} has an invalid IPv6 host"));
        };
        if host.is_empty() {
            return Err(format!("{label} has no host"));
        }
        if !after.is_empty() {
            let Some(port) = after.strip_prefix(':') else {
                return Err(format!("{label} has an invalid port"));
            };
            validate_port(port, label)?;
        }
        host
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.is_empty() || host.contains(':') {
            return Err(format!("{label} has an invalid host"));
        }
        validate_port(port, label)?;
        host
    } else if authority.contains('[') || authority.contains(']') {
        return Err(format!("{label} has an invalid host"));
    } else {
        authority
    };
    Ok(host.to_ascii_lowercase())
}

fn validate_port(port: &str, label: &str) -> Result<(), String> {
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("{label} has an invalid port"));
    }
    port.parse::<u16>()
        .map_err(|_| format!("{label} has an invalid port"))?;
    Ok(())
}

/// Validates a Nominatim HTTP `User-Agent` header value.
pub fn validate_user_agent(value: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("nominatim.user_agent must not be empty".to_owned());
    }
    validate_header_or_param(trimmed, "nominatim.user_agent")
}

fn validate_header_or_param(value: &str, label: &str) -> Result<(), String> {
    if value.chars().count() > MAX_HEADER_VALUE_CHARS {
        return Err(format!(
            "{label} must be at most {MAX_HEADER_VALUE_CHARS} characters"
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(format!("{label} must not contain control characters"));
    }
    Ok(())
}

/// Validates a daily request limit.
pub fn validate_daily_limit(limit: u32, label: &str) -> Result<(), String> {
    if limit > MAX_DAILY_LIMIT {
        return Err(format!("{label} must be at most {MAX_DAILY_LIMIT}"));
    }
    Ok(())
}

/// Validates a delay in seconds and converts it to milliseconds.
pub fn validate_delay_seconds(seconds: f64, label: &str, min_seconds: f64) -> Result<u64, String> {
    if !seconds.is_finite() || seconds < min_seconds {
        return Err(format!("{label} must be at least {min_seconds} seconds"));
    }
    let ms = (seconds * 1000.0).round();
    if ms > MAX_DELAY_MS as f64 {
        return Err(format!(
            "{label} must be at most {} seconds",
            MAX_DELAY_MS / 1000
        ));
    }
    Ok(ms as u64)
}

/// Enforces Nominatim's 1-second minimum delay for the public host.
pub fn validate_public_nominatim_delay(host: &str, delay_ms: u64) -> Result<(), String> {
    if host.eq_ignore_ascii_case(PUBLIC_NOMINATIM_HOST) && delay_ms < DEFAULT_NOMINATIM_DELAY_MS {
        return Err(format!(
            "nominatim.delay_seconds must be at least 1.0 for {PUBLIC_NOMINATIM_HOST}"
        ));
    }
    Ok(())
}

/// Validates `cache.query_decimals` (0 to 6).
pub fn validate_query_decimals(decimals: u8) -> Result<(), String> {
    if decimals > 6 {
        return Err("cache.query_decimals must be between 0 and 6".to_owned());
    }
    Ok(())
}

/// Standard config file search order when `--config` is not specified.
pub fn default_config_paths() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from("flagged_thumbs.toml")];
    if let Some(xdg) = env_non_empty("XDG_CONFIG_HOME") {
        paths.push(
            PathBuf::from(xdg)
                .join("flagged_thumbs")
                .join("config.toml"),
        );
    } else if let Some(home) = env_non_empty("HOME") {
        #[cfg(target_os = "macos")]
        {
            paths.push(
                PathBuf::from(&home)
                    .join("Library")
                    .join("Application Support")
                    .join("flagged_thumbs")
                    .join("config.toml"),
            );
        }
        paths.push(
            PathBuf::from(home)
                .join(".config")
                .join("flagged_thumbs")
                .join("config.toml"),
        );
    }
    #[cfg(windows)]
    if let Some(appdata) = env_non_empty("APPDATA") {
        paths.push(
            PathBuf::from(appdata)
                .join("flagged_thumbs")
                .join("config.toml"),
        );
    }
    paths
}

/// Default persistent cache/state file path when `[cache].enabled = true` and `path` is omitted.
pub fn default_cache_path() -> Option<PathBuf> {
    if let Some(xdg) = env_non_empty("XDG_CACHE_HOME") {
        return Some(PathBuf::from(xdg).join("flagged_thumbs").join("cache.json"));
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = env_non_empty("HOME") {
        return Some(
            PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("flagged_thumbs")
                .join("cache.json"),
        );
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(home) = env_non_empty("HOME") {
        return Some(
            PathBuf::from(home)
                .join(".cache")
                .join("flagged_thumbs")
                .join("cache.json"),
        );
    }
    #[cfg(windows)]
    if let Some(local) = env_non_empty("LOCALAPPDATA") {
        return Some(
            PathBuf::from(local)
                .join("flagged_thumbs")
                .join("cache.json"),
        );
    }
    None
}

fn env_non_empty(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}
