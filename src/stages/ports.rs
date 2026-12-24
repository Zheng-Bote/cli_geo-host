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

/// Coordinates rounded to two decimal places before leaving the pipeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueryCoord {
    latitude: f64,
    longitude: f64,
}

impl QueryCoord {
    /// Rounds valid latitude and longitude to two decimal places.
    pub fn new(latitude: f64, longitude: f64) -> Result<Self, PlaceError> {
        if !latitude.is_finite()
            || !longitude.is_finite()
            || !(-90.0..=90.0).contains(&latitude)
            || !(-180.0..=180.0).contains(&longitude)
        {
            return Err(PlaceError::InvalidCoordinates);
        }
        Ok(Self {
            latitude: round_two(latitude),
            longitude: round_two(longitude),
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
}

fn round_two(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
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
