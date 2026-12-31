pub use crate::model::{Document, ImageData, Region, Settings, StageId};
use jiff::tz::Offset;
use jiff::Timestamp;
use thiserror::Error;

/// One pipeline stage; reads and extends only the shared document.
pub trait Stage {
    /// Stage identifier.
    fn id(&self) -> StageId;

    /// Runs the stage on `doc`.
    fn run(&self, doc: &mut Document, ctx: &StageContext) -> Result<(), StageError>;
}

/// Services and settings supplied to every stage by the pipeline.
pub struct StageContext<'a> {
    /// Effective run settings.
    pub settings: &'a Settings,
    /// `None` with `--offline` or when no online service is available.
    pub places: Option<&'a dyn PlaceService>,
    /// `None` when the HTTPS timezone service is disabled or `--offline` is set.
    pub timezone: Option<&'a dyn TimezoneService>,
    /// Text recognition for this run.
    pub text: &'a dyn TextReader,
    /// Face detection for this run.
    pub faces: &'a dyn FaceFinder,
    /// Tag recognition for this run.
    pub tagger: &'a dyn Tagger,
    /// `None` without `--weather` or with `--offline`: Then there is no request.
    pub weather: Option<&'a dyn WeatherService>,
}

/// One label returned by a tagger with its probability.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub label: String,
    pub confidence: f32,
}

/// Returns all labels by descending probability; ties keep label list order.
pub trait Tagger: Sync {
    fn tags(&self, image: &ImageData) -> Result<Vec<Tag>, VisionError>;
}

/// One text line read from the working image, in full-image pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRegion {
    pub region: Region,
    pub text: String,
    pub confidence: f32,
    /// True if a tile edge cuts off this reading.
    pub clipped: bool,
}

/// Failure while finding faces or reading text.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum VisionError {
    #[error("vision model is unavailable: {0}")]
    Unavailable(String),
    #[error("vision inference failed: {0}")]
    Inference(String),
    #[error("image is empty")]
    EmptyImage,
    #[error("more than {limit} text lines found")]
    TooManyLines { limit: usize },
}

/// Reads all text lines, including overlapping readings from tiles.
pub trait TextReader: Sync {
    fn read(&self, image: &ImageData) -> Result<Vec<TextRegion>, VisionError>;
}

/// Finds face rectangles in pixels of the upright working image.
pub trait FaceFinder: Sync {
    fn find(&self, image: &ImageData) -> Result<Vec<Region>, VisionError>;
}

/// Online reverse geocoder abstraction.
pub trait PlaceService: Sync {
    /// Looks up a place for rounded coordinates.
    fn reverse(&self, at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError>;
}

/// IANA timezone returned by a configured HTTPS timezone service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimezoneLookup {
    pub iana: String,
    pub source: String,
    pub attribution: Option<String>,
    pub license: Option<String>,
}

/// Online HTTPS timezone lookup abstraction.
pub trait TimezoneService: Sync {
    /// Looks up the IANA timezone for rounded coordinates.
    fn lookup(&self, at: QueryCoord) -> Result<Option<TimezoneLookup>, TimezoneError>;
}

/// Non-fatal failure while querying the online timezone service.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum TimezoneError {
    #[error("invalid coordinates")]
    InvalidCoordinates,
    #[error("timezone service is not configured: {0}")]
    Unconfigured(String),
    #[error("timezone request failed: {0}")]
    Request(String),
    #[error("timezone response is invalid: {0}")]
    Response(String),
    #[error("timezone service is unavailable: {0}")]
    Unavailable(String),
    #[error("timezone daily limit reached")]
    LimitReached,
    #[error("timezone service refused further requests: {0}")]
    Blocked(String),
}

/// Coordinates rounded before leaving the pipeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueryCoord {
    latitude: f64,
    longitude: f64,
    decimals: u8,
}

impl QueryCoord {
    /// Rounds valid latitude and longitude to two decimal places (e.g. for Open-Meteo, ADR 0009).
    pub fn new(latitude: f64, longitude: f64) -> Result<Self, PlaceError> {
        Self::rounded(latitude, longitude, 2)
    }

    /// Rounds valid latitude and longitude to `decimals` decimal places (`0..=6`, ADR 0012).
    pub fn rounded(latitude: f64, longitude: f64, decimals: u8) -> Result<Self, PlaceError> {
        if !latitude.is_finite()
            || !longitude.is_finite()
            || !(-90.0..=90.0).contains(&latitude)
            || !(-180.0..=180.0).contains(&longitude)
            || decimals > 6
        {
            return Err(PlaceError::InvalidCoordinates);
        }
        Ok(Self {
            latitude: round_decimals(latitude, decimals),
            longitude: round_decimals(longitude, decimals),
            decimals,
        })
    }

    /// Rounded latitude in degrees.
    pub fn latitude(&self) -> f64 {
        self.latitude
    }

    /// Rounded longitude in degrees.
    pub fn longitude(&self) -> f64 {
        self.longitude
    }

    /// Number of decimal places this coordinate was rounded to.
    pub fn decimals(&self) -> u8 {
        self.decimals
    }

    /// Formatted latitude with exactly `self.decimals` decimal places.
    pub fn format_lat(&self) -> String {
        format!("{:.*}", usize::from(self.decimals), self.latitude)
    }

    /// Formatted longitude with exactly `self.decimals` decimal places.
    pub fn format_lon(&self) -> String {
        format!("{:.*}", usize::from(self.decimals), self.longitude)
    }

    /// Canonical cache key for this rounded coordinate.
    pub fn cache_key(&self) -> String {
        format!("{},{}", self.format_lat(), self.format_lon())
    }
}

fn round_decimals(value: f64, decimals: u8) -> f64 {
    let factor = 10f64.powi(i32::from(decimals));
    let rounded = (value * factor).round() / factor;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// Place names returned by an online service.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServicePlace {
    pub country_code: Option<String>,
    pub country: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
    pub county: Option<String>,
    pub local_country: Option<String>,
    pub local_region: Option<String>,
    pub local_city: Option<String>,
    pub local_language: Option<String>,
    pub source: Option<String>,
    pub attribution: Option<String>,
    pub license: Option<String>,
}

/// Failure that makes the whole photo fail.
#[derive(Debug, Error)]
pub enum StageError {
    #[error("{stage} failed: {message}")]
    Failed { stage: StageId, message: String },
}

impl StageError {
    /// Creates a stage error with a stage identifier.
    pub fn new(stage: StageId, message: impl Into<String>) -> Self {
        Self::Failed {
            stage,
            message: message.into(),
        }
    }
}

/// Non-fatal failure while querying the online service.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PlaceError {
    #[error("invalid coordinates")]
    InvalidCoordinates,
    #[error("geocoder request failed: {0}")]
    Request(String),
    #[error("geocoder response is invalid: {0}")]
    Response(String),
    #[error("geocoder is unavailable: {0}")]
    Unavailable(String),
    #[error("geocoder limit reached")]
    LimitReached,
    #[error("geocoder refused further requests: {0}")]
    Blocked(String),
}

/// Time rounded down to a whole hour in UTC.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UtcHour {
    day: String,
    hour: String,
}

impl UtcHour {
    /// Rounds a timestamp down to its hour in UTC.
    pub fn new(timestamp: Timestamp) -> Self {
        let datetime = Offset::UTC.to_datetime(timestamp);
        Self {
            day: format!(
                "{:04}-{:02}-{:02}",
                datetime.year(),
                datetime.month(),
                datetime.day()
            ),
            hour: format!("{:02}", datetime.hour()),
        }
    }

    /// Day in UTC as `YYYY-MM-DD`.
    pub fn day(&self) -> &str {
        &self.day
    }

    /// Hour in the response and request format `YYYY-MM-DDTHH:00`.
    pub fn request_hour(&self) -> String {
        format!("{}T{}:00", self.day, self.hour)
    }

    /// Hour in JSON format `YYYY-MM-DDTHH:00:00Z`.
    pub fn json_hour(&self) -> String {
        format!("{}T{}:00:00Z", self.day, self.hour)
    }
}

/// Weather values for one hour; missing values are `None`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Weather {
    pub temperature_c: Option<f64>,
    pub wmo_code: Option<u8>,
    pub humidity_percent: Option<u8>,
    pub precipitation_mm: Option<f64>,
    pub is_day: Option<bool>,
}

/// Online historical weather abstraction.
pub trait WeatherService: Sync {
    /// Looks up the weather at rounded coordinates for a whole UTC hour.
    fn at(&self, at: QueryCoord, hour: UtcHour) -> Result<Option<Weather>, WeatherError>;
}

/// Non-fatal failure while querying the weather service.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WeatherError {
    #[error("weather request failed: {0}")]
    Request(String),
    #[error("weather response is invalid: {0}")]
    Response(String),
    #[error("weather service is unavailable: {0}")]
    Unavailable(String),
    #[error("weather limit reached")]
    LimitReached,
    #[error("weather service refused further requests: {0}")]
    Blocked(String),
    #[error("weather date is outside the available range")]
    OutOfRange,
}

/// Photo description generated by a local VLM backend (oMLX or Ollama, ADR 0015).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedDescription {
    pub text: String,
    pub source: String,
    pub model: String,
}

/// Non-fatal failure while generating a photo description.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DescriptionError {
    #[error("no suitable vision model available on the VLM server")]
    NoModel,
    #[error("description request failed: {0}")]
    Request(String),
    #[error("description response is invalid: {0}")]
    Response(String),
    #[error("description service is unavailable")]
    Unavailable,
}

impl DescriptionError {
    /// Stable warning code written into `web/*.json`.
    pub const fn warning_code(&self) -> &'static str {
        match self {
            Self::NoModel => "description_no_model",
            Self::Request(_) => "description_error",
            Self::Response(_) => "description_response",
            Self::Unavailable => "description_unavailable",
        }
    }
}

/// Abstraction over a local/configured VLM description generator (oMLX / Ollama).
pub trait DescriptionService: Sync {
    /// Generates a description from the upright working image (without metadata or file name).
    fn describe(&self, image: &ImageData) -> Result<GeneratedDescription, DescriptionError>;
}
