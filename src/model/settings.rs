use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Default online geocoder address (ADR 0003).
pub const DEFAULT_GEOCODER_URL: &str = "https://nominatim.openstreetmap.org/reverse";

/// Default thumbnail sizes in pixels along the longest side.
pub const DEFAULT_SIZES: [u32; 3] = [128, 512, 1024];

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
        }
    }
}
