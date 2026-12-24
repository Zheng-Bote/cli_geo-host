use crate::model::{Settings, ThumbnailFormat, DEFAULT_GEOCODER_URL};
use clap::Parser;
use std::path::PathBuf;

/// Prepare photos for the web: write one JSON file per photo and redacted thumbnails.
#[derive(Debug, Parser)]
#[command(name = "flagged_thumbs", version, about)]
pub struct Cli {
    /// Photo file or folder to process.
    #[arg(value_name = "PHOTO_OR_FOLDER")]
    pub input: PathBuf,
    /// Also process photos in subfolders; each subfolder gets its own web folder.
    #[arg(long)]
    pub recursive: bool,
    /// Disable every network access.
    #[arg(long)]
    pub offline: bool,
    /// Online reverse geocoder URL (https only).
    #[arg(long, default_value = DEFAULT_GEOCODER_URL)]
    pub geocoder_url: String,
    /// Explicitly skip redaction and create unredacted thumbnails.
    #[arg(long)]
    pub no_redact: bool,
    /// Comma-separated thumbnail sizes along the longest side (1 to 8 values from 16 to 8192).
    #[arg(long, default_value = "128,512,1024")]
    pub sizes: String,
    /// Thumbnail format: avif or jpeg.
    #[arg(long, default_value = "avif")]
    pub format: String,
    /// Decimal places of coordinates in JSON (0 to 6).
    #[arg(long, default_value_t = 2)]
    pub gps_decimals: u8,
    /// Timezone for local times without their own offset (IANA name, UTC or offset).
    #[arg(long)]
    pub timezone: Option<String>,
    /// Path to the CLIP tag model file (default: next to the program).
    #[arg(long, value_name = "FILE")]
    pub tag_model: Option<PathBuf>,
    /// Ask Open-Meteo for the weather at the capture time; sends the rounded position and the date.
    /// The free access is for non-commercial use only.
    #[arg(long)]
    pub weather: bool,
}

impl Cli {
    /// Validates the arguments and builds pipeline settings.
    pub fn settings(&self) -> Result<Settings, String> {
        validate_geocoder_url(&self.geocoder_url)?;
        let sizes = parse_sizes(&self.sizes)?;
        let thumbnail_format = parse_format(&self.format)?;
        if self.gps_decimals > 6 {
            return Err("--gps-decimals must be between 0 and 6".to_owned());
        }
        if let Some(timezone) = &self.timezone {
            validate_timezone(timezone)?;
        }
        Ok(Settings {
            recursive: self.recursive,
            offline: self.offline,
            geocoder_url: self.geocoder_url.clone(),
            no_redact: self.no_redact,
            sizes,
            thumbnail_format,
            gps_decimals: self.gps_decimals,
            timezone: self.timezone.clone(),
            tag_model: self.tag_model.clone(),
            weather: self.weather,
        })
    }
}

/// Parses the comma-separated size list; the result is sorted and without duplicates.
pub fn parse_sizes(value: &str) -> Result<Vec<u32>, String> {
    if value.is_empty() {
        return Err("--sizes must not be empty".to_owned());
    }
    let parts: Vec<&str> = value.split(',').collect();
    if parts.is_empty() || parts.len() > 8 {
        return Err("--sizes allows one to eight values".to_owned());
    }
    let mut sizes = Vec::with_capacity(parts.len());
    for part in parts {
        if part.is_empty() {
            return Err("--sizes contains an empty value".to_owned());
        }
        let size: u32 = part
            .parse()
            .map_err(|_| format!("invalid size in --sizes: {part}"))?;
        if !(16..=8192).contains(&size) {
            return Err(format!("size {size} is outside 16 to 8192"));
        }
        sizes.push(size);
    }
    sizes.sort_unstable();
    sizes.dedup();
    Ok(sizes)
}

fn parse_format(value: &str) -> Result<ThumbnailFormat, String> {
    match value {
        "avif" => Ok(ThumbnailFormat::Avif),
        "jpeg" => Ok(ThumbnailFormat::Jpeg),
        other => Err(format!("invalid --format {other}; expected avif or jpeg")),
    }
}

/// Validates the geocoder URL: https only, no credentials, query or fragment.
pub fn validate_geocoder_url(url: &str) -> Result<(), String> {
    if url
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err("geocoder URL must not contain whitespace or control characters".to_owned());
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("geocoder URL must use https".to_owned());
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return Err("geocoder URL must use https".to_owned());
    }
    if rest.is_empty() {
        return Err("geocoder URL has no host".to_owned());
    }
    if rest.contains('?') || rest.contains('#') {
        return Err("geocoder URL must not contain a query or fragment".to_owned());
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err("geocoder URL has no host".to_owned());
    }
    if authority.contains('@') {
        return Err("geocoder URL must not contain credentials".to_owned());
    }
    if let Some(stripped) = authority.strip_prefix('[') {
        let Some((host, after)) = stripped.split_once(']') else {
            return Err("geocoder URL has an invalid IPv6 host".to_owned());
        };
        if host.is_empty() {
            return Err("geocoder URL has no host".to_owned());
        }
        if !after.is_empty() {
            let Some(port) = after.strip_prefix(':') else {
                return Err("geocoder URL has an invalid port".to_owned());
            };
            validate_port(port)?;
        }
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.is_empty() || host.contains(':') {
            return Err("geocoder URL has an invalid host".to_owned());
        }
        validate_port(port)?;
    } else if authority.is_empty() || authority.contains('[') || authority.contains(']') {
        return Err("geocoder URL has an invalid host".to_owned());
    }
    Ok(())
}

fn validate_port(port: &str) -> Result<(), String> {
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("geocoder URL has an invalid port".to_owned());
    }
    port.parse::<u16>()
        .map_err(|_| "geocoder URL has an invalid port".to_owned())?;
    Ok(())
}

/// Validates an IANA name, `UTC` or a numeric UTC offset like `+02:00`.
pub fn validate_timezone(zone: &str) -> Result<(), String> {
    if zone.is_empty() {
        return Err("--timezone must not be empty".to_owned());
    }
    if jiff::tz::TimeZoneDatabase::bundled().get(zone).is_ok() {
        return Ok(());
    }
    let bytes = zone.as_bytes();
    if bytes.len() == 6
        && (bytes[0] == b'+' || bytes[0] == b'-')
        && bytes[3] == b':'
        && bytes[1..3].iter().all(u8::is_ascii_digit)
        && bytes[4..6].iter().all(u8::is_ascii_digit)
    {
        let hours = (bytes[1] - b'0') * 10 + (bytes[2] - b'0');
        let minutes = (bytes[4] - b'0') * 10 + (bytes[5] - b'0');
        if hours <= 23 && minutes < 60 {
            return Ok(());
        }
    }
    Err(format!("invalid --timezone: {zone}"))
}
