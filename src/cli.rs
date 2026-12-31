use crate::config::{
    self, validate_copyright, validate_https_url, validate_public_nominatim_delay,
};
use crate::model::{Settings, ThumbnailFormat};
use clap::Parser;
use std::path::PathBuf;

/// Prepare photos for the web: write one JSON file per photo and redacted thumbnails.
#[derive(Debug, Parser)]
#[command(name = "flagged_thumbs", version, about)]
pub struct Cli {
    /// Photo file or folder to process.
    #[arg(value_name = "PHOTO_OR_FOLDER")]
    pub input: PathBuf,
    /// Optional TOML configuration file (default: flagged_thumbs.toml if present).
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// Also process photos in subfolders; each subfolder gets its own web folder.
    #[arg(long)]
    pub recursive: bool,
    /// Disable every network access.
    #[arg(long)]
    pub offline: bool,
    /// Online reverse geocoder URL (https only; overrides config file).
    #[arg(long)]
    pub geocoder_url: Option<String>,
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
    /// Opt-in: losslessly write resolved metadata (address, timezone, country flag, keywords,
    /// description, copyright, weather) back into supported original files (JPEG, PNG, WebP,
    /// HEIC/HEIF, AVIF).
    #[arg(long)]
    pub write_original: bool,
    /// Overwrite existing managed tags during original metadata writeback (overrides
    /// `[writeback].overwrite = false`).
    #[arg(long)]
    pub write_overwrite: bool,
    /// Copyright notice written to JSON and (with `--write-original` / `[writeback]`) to EXIF,
    /// IPTC and XMP (overrides `[copyright].notice`).
    #[arg(long, value_name = "TEXT")]
    pub copyright: Option<String>,
    /// Opt-in: generate a photo description via local oMLX (macOS default) or Ollama when the
    /// photo metadata has no description.
    #[arg(long)]
    pub describe: bool,
    /// Analyze photos without writing anything to `web/`, the cache state file or originals.
    #[arg(long)]
    pub dry_run: bool,
    /// Skip photos whose `web/<name>.json` and requested thumbnails are already up to date.
    #[arg(long)]
    pub skip_existing: bool,
    /// Print compact `[done/total]` progress lines to stderr while processing.
    #[arg(long)]
    pub progress: bool,
}

impl Cli {
    /// Validates the arguments, loads the optional configuration file and builds pipeline settings.
    pub fn settings(&self) -> Result<Settings, String> {
        let loaded = config::load_for_cli(self.config.as_deref())?;
        self.build_settings(loaded)
    }

    /// Like [`Cli::settings`], using custom default config search paths and env override (for tests).
    pub fn settings_with_defaults(
        &self,
        default_paths: &[PathBuf],
        env_timezone_user: Option<&str>,
    ) -> Result<Settings, String> {
        let loaded =
            config::load_with_search(self.config.as_deref(), default_paths, env_timezone_user)?;
        self.build_settings(loaded)
    }

    fn build_settings(&self, mut loaded: config::LoadedConfig) -> Result<Settings, String> {
        if let Some(url) = &self.geocoder_url {
            let host = validate_https_url(url, "geocoder URL")?;
            validate_public_nominatim_delay(&host, loaded.nominatim.delay_ms)?;
            loaded.nominatim.url.clone_from(url);
        }
        let sizes = parse_sizes(&self.sizes)?;
        let thumbnail_format = parse_format(&self.format)?;
        if self.gps_decimals > 6 {
            return Err("--gps-decimals must be between 0 and 6".to_owned());
        }
        if let Some(timezone) = &self.timezone {
            validate_timezone(timezone)?;
        }
        let geocoder_url = loaded.nominatim.url.clone();
        let no_redact = self.no_redact || !loaded.privacy_redact.enabled;
        loaded.privacy_redact.enabled = !no_redact;
        let weather = self.weather || loaded.weather.enabled;
        loaded.weather.enabled = weather;
        let tag_model = self
            .tag_model
            .clone()
            .or_else(|| loaded.models.tag_model.clone());
        if self.write_original {
            loaded.writeback.enabled = true;
        }
        if self.write_overwrite {
            loaded.writeback.overwrite = true;
        }
        let copyright_cli = match &self.copyright {
            Some(text) => {
                validate_copyright(text, "--copyright")?;
                Some(text.trim().to_owned())
            }
            None => None,
        };
        if self.describe {
            loaded.description.enabled = true;
        }
        Ok(Settings {
            recursive: self.recursive,
            offline: self.offline,
            geocoder_url,
            no_redact,
            sizes,
            thumbnail_format,
            gps_decimals: self.gps_decimals,
            timezone: self.timezone.clone(),
            tag_model,
            weather,
            nominatim: loaded.nominatim,
            geocode_xyz: loaded.geocode_xyz,
            timezone_service: loaded.timezone_service,
            cache: loaded.cache,
            models: loaded.models,
            ai_tagging: loaded.ai_tagging,
            weather_config: loaded.weather,
            privacy_redact: loaded.privacy_redact,
            writeback: loaded.writeback,
            description: loaded.description,
            copyright: loaded.copyright,
            copyright_cli,
            dry_run: self.dry_run,
            skip_existing: self.skip_existing,
            progress: self.progress,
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
    validate_https_url(url, "geocoder URL").map(|_| ())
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
