use super::{ImageFormat, Status, ThumbnailFormat, Warning};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version of the JSON schema written into every photo record.
pub const SCHEMA_VERSION: u32 = 1;

/// Name of the tagging model written into the JSON record.
pub const TAG_MODEL_NAME: &str = "clip-vit-b32";

/// Source identifier for weather data from Open-Meteo.
pub const WEATHER_SOURCE: &str = "open-meteo";
/// Attribution written for Open-Meteo weather data.
pub const WEATHER_ATTRIBUTION: &str = "Weather data by Open-Meteo.com";
/// Link written for Open-Meteo weather data.
pub const WEATHER_URL: &str = "https://open-meteo.com/";
/// Licence written for Open-Meteo weather data.
pub const WEATHER_LICENSE: &str = "CC BY 4.0";

/// Publishable representation of one processed photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoRecord {
    pub schema_version: u32,
    pub generator: GeneratorRecord,
    pub processed_at: String,
    pub file: FileRecord,
    pub metadata: MetadataRecord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyright: Option<CopyrightRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<DescriptionRecord>,
    pub location: LocationRecord,
    pub country: CountryRecord,
    pub tags: TagsRecord,
    pub duplicates: DuplicatesRecord,
    pub timeline: TimelineRecord,
    pub weather: WeatherRecord,
    pub text: TextRecord,
    pub faces: CountRecord,
    pub plates: CountRecord,
    pub redaction: RedactionRecord,
    pub thumbnails: ThumbnailsRecord,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratorRecord {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    pub name: String,
    pub format: ImageFormat,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyrightRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl CopyrightRecord {
    /// Empty copyright section with the given status.
    pub fn empty(status: Status) -> Self {
        Self {
            status,
            text: None,
            source: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescriptionRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl DescriptionRecord {
    /// Empty description section with the given status.
    pub fn empty(status: Status) -> Self {
        Self {
            status,
            text: None,
            source: None,
            model: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetadataRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_make: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_model: Option<String>,
    pub raw: RawMetadataRecord,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RawMetadataRecord {
    #[serde(default)]
    pub exif: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub iptc: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub xmp: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocationRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub altitude_m: Option<f64>,
    pub place: PlaceRecord,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaceRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub county: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address_english: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address_local: Option<String>,
}

impl PlaceRecord {
    /// Empty place with the given status.
    pub fn empty(status: Status) -> Self {
        Self {
            status,
            source: None,
            attribution: None,
            license: None,
            country_code: None,
            country: None,
            region: None,
            city: None,
            county: None,
            local_country: None,
            local_region: None,
            local_city: None,
            local_language: None,
            address_english: None,
            address_local: None,
        }
    }
}

/// Joins non-empty trimmed address components with `", "`.
pub fn join_address_parts(parts: &[Option<&str>]) -> Option<String> {
    let mut non_empty = Vec::new();
    for part in parts.iter().flatten() {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            non_empty.push(trimmed);
        }
    }
    if non_empty.is_empty() {
        None
    } else {
        Some(non_empty.join(", "))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountryRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flag_emoji: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cca3: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capital: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency_code: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
}

impl CountryRecord {
    /// Empty country section with the given status.
    pub fn empty(status: Status) -> Self {
        Self {
            status,
            code: None,
            name: None,
            flag_emoji: None,
            continent: None,
            region: None,
            cca3: None,
            capital: None,
            currency_code: None,
            languages: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagsRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub items: Vec<TagItem>,
}

impl TagsRecord {
    /// Tags section without values and model, for a given status.
    pub fn empty(status: Status) -> Self {
        Self {
            status,
            model: None,
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagItem {
    pub label: String,
    pub confidence: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicatesRecord {
    pub status: Status,
    pub items: Vec<DuplicateItem>,
}

impl DuplicatesRecord {
    /// Duplicates section without items, for a given status.
    pub fn empty(status: Status) -> Self {
        Self {
            status,
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateItem {
    pub file: String,
    pub kind: DuplicateKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DuplicateKind {
    Identical,
    Similar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimePrecision {
    Second,
    Date,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision: Option<TimePrecision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utc_offset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone_attribution: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone_license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl TimelineRecord {
    /// Empty timeline section with the given status.
    pub fn empty(status: Status) -> Self {
        Self {
            status,
            taken_at: None,
            precision: None,
            utc_offset: None,
            timezone: None,
            timezone_source: None,
            timezone_attribution: None,
            timezone_license: None,
            source: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeatherStatus {
    Found,
    Undetermined,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeatherRecord {
    pub status: WeatherStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hour: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature_c: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wmo_code: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub humidity_percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precipitation_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

impl WeatherRecord {
    /// Weather section without values, for a given status.
    pub fn empty(status: WeatherStatus) -> Self {
        Self {
            status,
            hour: None,
            temperature_c: None,
            condition: None,
            wmo_code: None,
            emoji: None,
            humidity_percent: None,
            precipitation_mm: None,
            source: None,
            attribution: None,
            url: None,
            license: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRecord {
    pub status: Status,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedactionStatus {
    Applied,
    NotNeeded,
    Disabled,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionRecord {
    pub status: RedactionStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThumbnailsRecord {
    pub status: Status,
    pub items: Vec<ThumbnailItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThumbnailItem {
    pub label: String,
    pub file: String,
    pub format: ThumbnailFormat,
    pub width: u32,
    pub height: u32,
}
