//! Data model shared by pipeline and stages. It depends on no other layer.

pub(crate) mod cleanup;
mod document;
mod fingerprint;
mod format;
mod record;
mod settings;
mod stage_id;
mod status;
mod warning;

pub use document::{
    CropView, DisplayImageError, Document, ImageData, ModelError, RecordError, Region,
};
pub(crate) use document::{EncodedThumbnail, RawTimeData};
pub use fingerprint::Fingerprint;
pub use format::ImageFormat;
pub use record::{
    CountRecord, CountryRecord, DuplicateItem, DuplicateKind, DuplicatesRecord, FileRecord,
    GeneratorRecord, LocationRecord, MetadataRecord, PhotoRecord, PlaceRecord, RawMetadataRecord,
    RedactionRecord, RedactionStatus, TagItem, TagsRecord, TextRecord, ThumbnailItem,
    ThumbnailsRecord, TimePrecision, TimelineRecord, WeatherRecord, WeatherStatus, SCHEMA_VERSION,
    TAG_MODEL_NAME, WEATHER_ATTRIBUTION, WEATHER_LICENSE, WEATHER_SOURCE, WEATHER_URL,
};
pub use settings::{Settings, ThumbnailFormat, DEFAULT_GEOCODER_URL, DEFAULT_SIZES};
pub use stage_id::StageId;
pub use status::Status;
pub use warning::Warning;
