//! Data model shared by pipeline and stages. It depends on no other layer.

pub(crate) mod cleanup;
mod document;
mod format;
mod record;
mod settings;
mod stage_id;
mod status;
mod warning;

pub use document::{DisplayImageError, Document, ImageData, ModelError, RecordError, Region};
pub(crate) use document::{EncodedThumbnail, RawTimeData};
pub use format::ImageFormat;
pub use record::{
    CountRecord, CountryRecord, FileRecord, GeneratorRecord, LocationRecord, MetadataRecord,
    PhotoRecord, PlaceRecord, RawMetadataRecord, RedactionRecord, RedactionStatus, TextRecord,
    ThumbnailItem, ThumbnailsRecord, TimePrecision, TimelineRecord, SCHEMA_VERSION,
};
pub use settings::{Settings, ThumbnailFormat, DEFAULT_GEOCODER_URL, DEFAULT_SIZES};
pub use stage_id::StageId;
pub use status::Status;
pub use warning::Warning;
