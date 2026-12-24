use super::{ImageFormat, Status, ThumbnailFormat, Warning};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version of the JSON schema written into every photo record.
pub const SCHEMA_VERSION: u32 = 1;

/// Name of the tagging model written into the JSON record.
pub const TAG_MODEL_NAME: &str = "clip-vit-b32";

/// Publishable representation of one processed photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoRecord {
    pub schema_version: u32,
    pub generator: GeneratorRecord,
    pub processed_at: String,
    pub file: FileRecord,
    pub metadata: MetadataRecord,
    pub location: LocationRecord,
    pub country: CountryRecord,
    pub tags: TagsRecord,
    pub duplicates: DuplicatesRecord,
    pub timeline: TimelineRecord,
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
        }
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
            source: None,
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
