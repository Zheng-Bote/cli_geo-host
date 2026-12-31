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
    join_address_parts, CopyrightRecord, CountRecord, CountryRecord, DescriptionRecord,
    DuplicateItem, DuplicateKind, DuplicatesRecord, FileRecord, GeneratorRecord, LocationRecord,
    MetadataRecord, PhotoRecord, PlaceRecord, RawMetadataRecord, RedactionRecord, RedactionStatus,
    TagItem, TagsRecord, TextRecord, ThumbnailItem, ThumbnailsRecord, TimePrecision,
    TimelineRecord, WeatherRecord, WeatherStatus, SCHEMA_VERSION, TAG_MODEL_NAME,
    WEATHER_ATTRIBUTION, WEATHER_LICENSE, WEATHER_SOURCE, WEATHER_URL,
};
pub use settings::{
    default_user_agent, AiTaggingConfig, CacheConfig, CopyrightConfig, DescriptionBackend,
    DescriptionConfig, GeocodeXyzConfig, GeocodeXyzRole, ModelsConfig, NominatimConfig,
    PrivacyRedactConfig, RedactionStyle, ResolvedDescriptionBackend, Settings, ThumbnailFormat,
    TimezoneServiceConfig, WeatherConfig, WritebackConfig, DEFAULT_AI_TAG_MAX_TAGS,
    DEFAULT_AI_TAG_MIN_CONFIDENCE_BP, DEFAULT_DESCRIPTION_MAX_DIMENSION,
    DEFAULT_DESCRIPTION_TIMEOUT_SECS, DEFAULT_GEOCODER_URL, DEFAULT_GEOCODE_XYZ_DAILY_LIMIT,
    DEFAULT_GEOCODE_XYZ_DELAY_MS, DEFAULT_GEOCODE_XYZ_URL, DEFAULT_NOMINATIM_DAILY_LIMIT,
    DEFAULT_NOMINATIM_DELAY_MS, DEFAULT_OLLAMA_URL, DEFAULT_OMLX_URL, DEFAULT_QUERY_DECIMALS,
    DEFAULT_REDACT_BLOCK_SIZE, DEFAULT_REDACT_BLUR_SIGMA_TENTHS, DEFAULT_SIZES,
    DEFAULT_TIMEZONE_DAILY_LIMIT, DEFAULT_TIMEZONE_DELAY_MS, DEFAULT_TIMEZONE_URL,
    DEFAULT_WEATHER_DAILY_LIMIT, DEFAULT_WEATHER_DELAY_MS, MAX_AI_TAG_COUNT, MAX_DAILY_LIMIT,
    MAX_DELAY_MS, MAX_DESCRIPTION_MAX_DIMENSION, MAX_DESCRIPTION_TIMEOUT_SECS,
    MAX_REDACT_BLOCK_SIZE, MAX_REDACT_BLUR_SIGMA_TENTHS, MIN_DESCRIPTION_MAX_DIMENSION,
    MIN_DESCRIPTION_TIMEOUT_SECS, MIN_REDACT_BLOCK_SIZE, MIN_REDACT_BLUR_SIGMA_TENTHS,
};
pub use stage_id::StageId;
pub use status::Status;
pub use warning::Warning;
