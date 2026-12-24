use crate::model::{Document, Settings, StageId};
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
