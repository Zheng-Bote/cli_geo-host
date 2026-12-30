//! TOML configuration file loader and validator (ADR 0011, ADR 0012).

use crate::model::{
    default_user_agent, CacheConfig, NominatimConfig, TimezoneServiceConfig, DEFAULT_GEOCODER_URL,
    DEFAULT_NOMINATIM_DAILY_LIMIT, DEFAULT_NOMINATIM_DELAY_MS, DEFAULT_QUERY_DECIMALS,
    DEFAULT_TIMEZONE_DAILY_LIMIT, DEFAULT_TIMEZONE_DELAY_MS, DEFAULT_TIMEZONE_URL, MAX_DAILY_LIMIT,
    MAX_DELAY_MS,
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

/// Public Nominatim host that enforces at least 1.0 s delay between requests.
pub const PUBLIC_NOMINATIM_HOST: &str = "nominatim.openstreetmap.org";

/// Public GeoNames HTTPS host requiring a username.
pub const GEONAMES_HOST: &str = "secure.geonames.org";

const MAX_HEADER_VALUE_CHARS: usize = 200;

/// Validated configuration loaded from a TOML file (or defaults if no file exists).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoadedConfig {
    pub nominatim: NominatimConfig,
    pub timezone_service: TimezoneServiceConfig,
    pub cache: CacheConfig,
    pub loaded_from: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    nominatim: Option<RawNominatim>,
    timezone: Option<RawTimezone>,
    cache: Option<RawCache>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNominatim {
    url: Option<String>,
    user_agent: Option<String>,
    user: Option<String>,
    daily_limit: Option<u32>,
    delay_seconds: Option<f64>,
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

/// Loads configuration from `explicit` (mandatory if provided) or from default search paths.
pub fn load_for_cli(explicit: Option<&Path>) -> Result<LoadedConfig, String> {
    let env_tz_user = env_non_empty(ENV_TIMEZONE_USER);
    load_with_search(explicit, &default_config_paths(), env_tz_user.as_deref())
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
    let timezone_service = build_timezone(raw.timezone)?;
    let cache = build_cache(raw.cache)?;

    Ok(LoadedConfig {
        nominatim,
        timezone_service,
        cache,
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

    Ok(NominatimConfig {
        url,
        user_agent,
        user,
        daily_limit,
        delay_ms,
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
