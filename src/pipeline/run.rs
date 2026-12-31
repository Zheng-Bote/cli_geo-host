use super::description::VlmDescriptionClient;
use super::discover::{self, DiscoverError, InputMode};
use super::duplicates;
use super::geocode_xyz::{FallbackPlaceService, FallbackTimezoneService, GeocodeXyzClient};
use super::geocoder::Geocoder;
use super::http::{HttpTransport, SystemClock};
use super::names::{self, NameError};
use super::order::STAGE_ORDER;
use super::output::{self, OutputError, WebState};
use super::state::{self, ServiceStateStore};
use super::tag_model;
use super::timezone::TimezoneClient;
use super::weather::{
    is_archived_day, parse_humidity, parse_precipitation, parse_temperature, parse_wmo_code,
    system_today, OpenMeteo,
};
use super::writeback;
use crate::config;
use crate::model::{
    DescriptionRecord, Document, Fingerprint, GeocodeXyzRole, ModelError, PlaceRecord, RecordError,
    Settings, StageId, Status, WeatherRecord, DEFAULT_GEOCODER_URL, SCHEMA_VERSION, WEATHER_SOURCE,
};
use crate::stages::ai_tagging::AiTagging;
use crate::stages::countryflag::CountryFlag;
use crate::stages::duplicate::Duplicate;
use crate::stages::face_detection::FaceDetection;
use crate::stages::image_convert::{self, ImageConvert, ImageConvertError};
use crate::stages::metadata::Metadata;
use crate::stages::ocr_text::OcrText;
use crate::stages::ports::{
    DescriptionService, FaceFinder, PlaceService, Stage, StageContext, StageError, Tagger,
    TextReader, TimezoneService, Weather, WeatherService,
};
use crate::stages::privacy_redact::PrivacyRedact;
use crate::stages::reversegeo::ReverseGeo;
use crate::stages::thumbnail::Thumbnail;
use crate::stages::timeline::Timeline;
use crate::stages::vision::{LazyFaceFinder, LazyTextReader};
use crate::stages::weather_enrich::{
    has_measurement, record_from_weather, WeatherEnrich, NIGHT_EMOJI,
};
use jiff::Timestamp;
use serde::Deserialize;
use std::any::Any;
use std::collections::{BTreeSet, VecDeque};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::SystemTime;
use thiserror::Error;

/// Maximum input file size (512 MiB).
pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
/// Maximum pixels being decoded or held at the same time.
pub const PIXEL_BUDGET: u64 = 150_000_000;
/// Maximum size of all original files held in memory at the same time.
const FILE_BUDGET: u64 = MAX_FILE_BYTES;
const MAX_OLD_JSON_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum number of photos running through the recognition models at once.
pub const MAX_PARALLEL_MODEL_RUNS: usize = 4;

#[derive(Debug, Deserialize)]
struct OldRecord {
    schema_version: u32,
    location: OldLocation,
    #[serde(default)]
    weather: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct OldLocation {
    latitude: Option<f64>,
    longitude: Option<f64>,
    place: PlaceRecord,
}

struct Previous {
    latitude: f64,
    longitude: f64,
    place: Option<PlaceRecord>,
    weather: Option<WeatherRecord>,
}

/// Final status of one discovered photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoStatus {
    Processed,
    Failed,
    Skipped,
}

/// Outcome of one photo, delivered in completion order.
#[derive(Debug, Clone)]
pub struct PhotoOutcome {
    pub path: PathBuf,
    pub status: PhotoStatus,
    pub message: Option<String>,
}

struct FinishedPhoto {
    outcome: PhotoOutcome,
    without_thumbnails: bool,
    fingerprint: Option<Fingerprint>,
}

enum PhotoAttempt {
    Processed {
        message: Option<String>,
        without_thumbnails: bool,
        fingerprint: Option<Fingerprint>,
    },
    Skipped,
}

#[derive(Debug, Deserialize)]
struct ExistingRecordHeader {
    schema_version: u32,
    #[serde(default)]
    redaction: Option<ExistingRedaction>,
}

#[derive(Debug, Deserialize)]
struct ExistingRedaction {
    status: String,
}

/// Counts of a completed run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunReport {
    pub processed: usize,
    pub skipped: usize,
    pub failed: usize,
    pub without_thumbnails: usize,
    pub notices: Vec<String>,
}

impl std::fmt::Display for RunReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "processed: {}, skipped: {}, failed: {}",
            self.processed, self.skipped, self.failed
        )?;
        if self.without_thumbnails > 0 {
            write!(f, ", without thumbnails: {}", self.without_thumbnails)?;
        }
        Ok(())
    }
}

/// Invalid invocation or unreadable input before processing starts.
#[derive(Debug, Error)]
pub enum RunError {
    #[error(transparent)]
    Discover(#[from] DiscoverError),
}

#[derive(Debug, Error)]
enum PhotoError {
    #[error(transparent)]
    Name(#[from] NameError),
    #[error(transparent)]
    Output(#[from] OutputError),
    #[error(transparent)]
    ImageConvert(#[from] ImageConvertError),
    #[error(transparent)]
    Stage(#[from] StageError),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Record(#[from] RecordError),
    #[error(transparent)]
    Budget(#[from] BudgetError),
    #[error("file name is not valid UTF-8: {}", path.display())]
    InvalidFileName { path: PathBuf },
    #[error("cannot read input file: {source}")]
    Read {
        #[source]
        source: io::Error,
    },
    #[error("file is {len} bytes, more than the limit of {limit}")]
    FileTooLarge { len: u64, limit: u64 },
    #[error("cannot serialize JSON: {0}")]
    Json(String),
}

#[derive(Debug, Error)]
enum BudgetError {
    #[error("photo needs {amount} pixels or bytes, more than the budget of {limit}")]
    TooLarge { amount: u64, limit: u64 },
}

/// Limits what all threads hold together. A thread takes from the file budget first and from the
/// pixel budget second; whoever has both never waits, so the threads cannot block each other.
struct Budget {
    limit: u64,
    used: Mutex<u64>,
    ready: Condvar,
}

impl Budget {
    fn new(limit: u64) -> Self {
        Self {
            limit,
            used: Mutex::new(0),
            ready: Condvar::new(),
        }
    }

    fn acquire(&self, amount: u64) -> Result<BudgetGuard<'_>, BudgetError> {
        if amount > self.limit {
            return Err(BudgetError::TooLarge {
                amount,
                limit: self.limit,
            });
        }
        let mut used = self
            .used
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            let next = used.saturating_add(amount);
            if next <= self.limit {
                *used = next;
                return Ok(BudgetGuard {
                    budget: self,
                    amount,
                });
            }
            used = self
                .ready
                .wait(used)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

struct BudgetGuard<'a> {
    budget: &'a Budget,
    amount: u64,
}

impl Drop for BudgetGuard<'_> {
    fn drop(&mut self) {
        let mut used = self
            .budget
            .used
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *used = used.saturating_sub(self.amount);
        self.budget.ready.notify_all();
    }
}

struct Budgets {
    files: Budget,
    pixels: Budget,
}

struct ModelSlots {
    limit: usize,
    active: Mutex<usize>,
    ready: Condvar,
}

impl ModelSlots {
    fn new() -> Self {
        Self {
            limit: MAX_PARALLEL_MODEL_RUNS,
            active: Mutex::new(0),
            ready: Condvar::new(),
        }
    }

    fn acquire(&self) -> ModelSlotGuard<'_> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *active >= self.limit {
            active = self
                .ready
                .wait(active)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *active += 1;
        ModelSlotGuard { slots: self }
    }
}

struct ModelSlotGuard<'a> {
    slots: &'a ModelSlots,
}

impl Drop for ModelSlotGuard<'_> {
    fn drop(&mut self) {
        let mut active = self
            .slots
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *active = active.saturating_sub(1);
        self.slots.ready.notify_one();
    }
}

struct PhotoTarget {
    web: PathBuf,
    name: String,
}

/// Caller-supplied recognition implementations for one run.
pub struct Services<'a> {
    pub text: &'a dyn TextReader,
    pub faces: &'a dyn FaceFinder,
    pub tagger: &'a dyn Tagger,
    pub weather: Option<&'a dyn WeatherService>,
    pub timezone: Option<&'a dyn TimezoneService>,
    pub description: Option<&'a dyn DescriptionService>,
}

/// Runs the pipeline on one input path, reporting each finished photo to `on_photo`.
pub fn run<F>(input: &Path, settings: &Settings, on_photo: &mut F) -> Result<RunReport, RunError>
where
    F: FnMut(&PhotoOutcome),
{
    run_with_progress(input, settings, &mut |_, _, outcome| on_photo(outcome))
}

/// Runs the pipeline on one input path, reporting `(done, total, outcome)` after each photo.
pub fn run_with_progress<F>(
    input: &Path,
    settings: &Settings,
    on_progress: &mut F,
) -> Result<RunReport, RunError>
where
    F: FnMut(usize, usize, &PhotoOutcome),
{
    let discovery = discover::discover(input, settings.recursive)?;
    let text = LazyTextReader::from_config(settings.models.clone());
    let faces = LazyFaceFinder::from_config(settings.models.clone());
    let (tagger, notice) = if discovery.photos.is_empty() || !settings.ai_tagging.enabled {
        (tag_model::unavailable("tag model was not loaded"), None)
    } else {
        tag_model::load(settings)
    };
    let services = Services {
        text: &text,
        faces: &faces,
        tagger: &*tagger,
        weather: None,
        timezone: None,
        description: None,
    };
    let mut report = run_discovered(input, discovery, settings, on_progress, &services)?;
    if let Some(notice) = notice {
        report.notices.push(notice);
    }
    Ok(report)
}

/// Runs the pipeline like [`run`] with caller-supplied recognition implementations.
pub fn run_with<F>(
    input: &Path,
    settings: &Settings,
    on_photo: &mut F,
    services: &Services<'_>,
) -> Result<RunReport, RunError>
where
    F: FnMut(&PhotoOutcome),
{
    let discovery = discover::discover(input, settings.recursive)?;
    run_discovered(
        input,
        discovery,
        settings,
        &mut |_, _, outcome| on_photo(outcome),
        services,
    )
}

fn run_discovered<F>(
    input: &Path,
    discovery: discover::Discovery,
    settings: &Settings,
    on_progress: &mut F,
    services: &Services<'_>,
) -> Result<RunReport, RunError>
where
    F: FnMut(usize, usize, &PhotoOutcome),
{
    let root = match discovery.mode {
        InputMode::Folder => input,
        InputMode::Single => names::folder_of(input),
    };
    let mut skipped = discovery.skipped;
    let photos = discovery.photos;
    let total = photos.len() + discovery.unreadable.len();
    let mut completed = 0usize;
    let mut processed = 0usize;
    let mut failed = 0usize;
    for (path, reason) in discovery.unreadable {
        failed += 1;
        completed += 1;
        on_progress(
            completed,
            total,
            &PhotoOutcome {
                message: Some(format!("{}: cannot read: {reason}", path.display())),
                path,
                status: PhotoStatus::Failed,
            },
        );
    }
    // Once per folder and before any thread writes, so that no thread sees files of another one.
    let webs: BTreeSet<PathBuf> = photos.iter().map(|path| names::output_dir(path)).collect();
    let redact_enabled = !settings.no_redact && settings.privacy_redact.enabled;
    if !settings.dry_run {
        for web in &webs {
            if let Ok(WebState::Directory) = output::check_web_dir(web) {
                // Not fatal: a photo reports its own error if the folder is unusable.
                let _ = output::cleanup_stale_temps(web, SystemTime::now(), redact_enabled);
            }
        }
    }
    if photos.is_empty() {
        return Ok(RunReport {
            processed,
            skipped,
            failed,
            without_thumbnails: 0,
            notices: Vec::new(),
        });
    }
    let photo_count = photos.len();
    let workers = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1)
        .min(photo_count);
    let mut state_notices = Vec::new();
    let state_store = if !settings.offline && settings.cache.enabled {
        let state_path = settings
            .cache
            .path
            .clone()
            .or_else(config::default_cache_path);
        match state_path {
            Some(path) => {
                let (store, notice) = ServiceStateStore::open(path, state::current_utc_day());
                if let Some(notice) = notice {
                    state_notices.push(notice);
                }
                Arc::new(store)
            }
            None => Arc::new(ServiceStateStore::in_memory(state::current_utc_day())),
        }
    } else {
        Arc::new(ServiceStateStore::in_memory(state::current_utc_day()))
    };
    let geocoder = if settings.offline {
        None
    } else {
        let mut nominatim = settings.nominatim.clone();
        if settings.geocoder_url != DEFAULT_GEOCODER_URL && settings.geocoder_url != nominatim.url {
            nominatim.url = settings.geocoder_url.clone();
        }
        let transport = HttpTransport::with_user_agent(&nominatim.user_agent);
        Some(Geocoder::with_config(
            nominatim,
            transport,
            SystemClock::new(),
            Arc::clone(&state_store),
        ))
    };
    let geocode_xyz_client = if !settings.offline && settings.geocode_xyz.enabled {
        let transport = HttpTransport::with_user_agent(&settings.nominatim.user_agent);
        Some(GeocodeXyzClient::new(
            settings.geocode_xyz.clone(),
            transport,
            Arc::clone(&state_store),
        ))
    } else {
        None
    };
    let composite_places = match (geocoder.as_ref(), geocode_xyz_client.as_ref()) {
        (Some(nom), Some(gxyz)) => Some(match settings.geocode_xyz.role {
            GeocodeXyzRole::Fallback => FallbackPlaceService::new(nom, gxyz),
            GeocodeXyzRole::Primary => FallbackPlaceService::new(gxyz, nom),
        }),
        _ => None,
    };
    let timezone_client =
        if !settings.offline && settings.timezone_service.enabled && services.timezone.is_none() {
            let transport = HttpTransport::with_user_agent(&settings.nominatim.user_agent);
            Some(TimezoneClient::new(
                settings.timezone_service.clone(),
                transport,
                Arc::clone(&state_store),
            ))
        } else {
            None
        };
    let composite_timezone = match (timezone_client.as_ref(), geocode_xyz_client.as_ref()) {
        (Some(tz), Some(gxyz)) => Some(match settings.geocode_xyz.role {
            GeocodeXyzRole::Fallback => FallbackTimezoneService::new(tz, gxyz),
            GeocodeXyzRole::Primary => FallbackTimezoneService::new(gxyz, tz),
        }),
        _ => None,
    };
    let timezone: Option<&dyn TimezoneService> = if !settings.offline {
        services.timezone.or_else(|| {
            if let Some(composite) = composite_timezone.as_ref() {
                Some(composite as &dyn TimezoneService)
            } else if let Some(service) = timezone_client.as_ref() {
                Some(service as &dyn TimezoneService)
            } else {
                geocode_xyz_client
                    .as_ref()
                    .map(|service| service as &dyn TimezoneService)
            }
        })
    } else {
        None
    };
    let weather_enabled = settings.weather || settings.weather_config.enabled;
    let open_meteo = if weather_enabled && !settings.offline && services.weather.is_none() {
        Some(OpenMeteo::with_config(
            settings.weather_config.clone(),
            HttpTransport::new(),
            SystemClock::new(),
            Arc::clone(&state_store),
            system_today,
        ))
    } else {
        None
    };
    let weather: Option<&dyn WeatherService> = if weather_enabled && !settings.offline {
        services.weather.or_else(|| {
            open_meteo
                .as_ref()
                .map(|service| service as &dyn WeatherService)
        })
    } else {
        None
    };
    let vlm_client =
        if !settings.offline && settings.description.enabled && services.description.is_none() {
            Some(VlmDescriptionClient::from_config(
                settings.description.clone(),
                &settings.nominatim.user_agent,
            ))
        } else {
            None
        };
    let description_service: Option<&dyn DescriptionService> =
        if settings.description.enabled && !settings.offline {
            services.description.or_else(|| {
                vlm_client
                    .as_ref()
                    .map(|service| service as &dyn DescriptionService)
            })
        } else {
            None
        };
    let queue = Mutex::new(VecDeque::from(photos));
    let budgets = Budgets {
        files: Budget::new(FILE_BUDGET),
        pixels: Budget::new(PIXEL_BUDGET),
    };
    let model_slots = ModelSlots::new();
    let (sender, receiver) = mpsc::channel();

    let outcomes = std::thread::scope(|scope| {
        let places: Option<&dyn PlaceService> = if let Some(composite) = composite_places.as_ref() {
            Some(composite as &dyn PlaceService)
        } else {
            geocoder
                .as_ref()
                .map(|service| service as &dyn PlaceService)
        };
        for _ in 0..workers {
            let sender = sender.clone();
            let queue = &queue;
            let budgets = &budgets;
            let slots = &model_slots;
            scope.spawn(move || loop {
                let next = {
                    let mut queue = queue
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    queue.pop_front()
                };
                let Some(path) = next else {
                    break;
                };
                let finished = process_photo(
                    &path,
                    settings,
                    budgets,
                    places,
                    timezone,
                    weather,
                    description_service,
                    slots,
                    services,
                );
                if sender.send(finished).is_err() {
                    break;
                }
            });
        }
        drop(sender);
        let mut finished = Vec::with_capacity(photo_count);
        while let Ok(photo) = receiver.recv() {
            completed += 1;
            on_progress(completed, total, &photo.outcome);
            finished.push(photo);
        }
        finished
    });

    if !settings.offline && !settings.dry_run {
        if let Err(error) = state_store.save() {
            state_notices.push(format!("cannot save cache state: {error}"));
        }
    }

    let mut without_thumbnails = 0usize;
    let mut participants = Vec::new();
    for finished in &outcomes {
        match finished.outcome.status {
            PhotoStatus::Processed => {
                processed += 1;
                if finished.without_thumbnails {
                    without_thumbnails += 1;
                }
            }
            PhotoStatus::Failed => failed += 1,
            PhotoStatus::Skipped => skipped += 1,
        }
        let participant = if finished.outcome.status == PhotoStatus::Processed {
            finished.fingerprint.as_ref().and_then(|fingerprint| {
                duplicates::relative_path(root, &finished.outcome.path)
                    .map(|relative| (finished.outcome.path.clone(), relative, *fingerprint))
            })
        } else {
            None
        };
        if let Some(participant) = participant {
            participants.push(participant);
        }
    }
    let mut notices = state_notices;
    if !settings.dry_run && participants.len() >= 2 {
        participants.sort_by(|left, right| left.1.cmp(&right.1));
        let entries: Vec<duplicates::Entry> = participants
            .iter()
            .map(|(_, relative, fingerprint)| duplicates::Entry {
                path: relative.clone(),
                fingerprint: *fingerprint,
            })
            .collect();
        let matches = duplicates::find(&entries);
        let mut failed_patches = 0usize;
        let mut first_cause: Option<String> = None;
        for ((photo, _, _), photo_matches) in participants.iter().zip(&matches) {
            if let Err(cause) = patch_photo(photo, photo_matches) {
                failed_patches += 1;
                first_cause = first_cause.or(Some(cause));
            }
        }
        if failed_patches > 0 {
            let cause = first_cause.unwrap_or_else(|| "unknown error".to_owned());
            notices.push(format!(
                "duplicate results were not updated for {failed_patches} photos: {cause}"
            ));
        }
    }
    Ok(RunReport {
        processed,
        skipped,
        failed,
        without_thumbnails,
        notices,
    })
}

fn patch_photo(photo: &Path, matches: &duplicates::Matches) -> Result<(), String> {
    let name = photo
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| "file name is not valid UTF-8".to_owned())?;
    let json_name = names::json_file_name(name).map_err(|error| error.to_string())?;
    let web = names::output_dir(photo);
    duplicates::apply_matches(&web, name, &json_name, matches)
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal worker entry passes run-scoped services directly"
)]
fn process_photo(
    path: &Path,
    settings: &Settings,
    budgets: &Budgets,
    places: Option<&dyn PlaceService>,
    timezone: Option<&dyn TimezoneService>,
    weather: Option<&dyn WeatherService>,
    description: Option<&dyn DescriptionService>,
    slots: &ModelSlots,
    services: &Services<'_>,
) -> FinishedPhoto {
    let result = catch_unwind(AssertUnwindSafe(|| {
        process_photo_attempt(
            path,
            settings,
            budgets,
            places,
            timezone,
            weather,
            description,
            slots,
            services,
        )
    }));
    match result {
        Ok(Ok(PhotoAttempt::Processed {
            message,
            without_thumbnails,
            fingerprint,
        })) => FinishedPhoto {
            outcome: PhotoOutcome {
                path: path.to_path_buf(),
                status: PhotoStatus::Processed,
                message,
            },
            without_thumbnails,
            fingerprint,
        },
        Ok(Ok(PhotoAttempt::Skipped)) => FinishedPhoto {
            outcome: PhotoOutcome {
                path: path.to_path_buf(),
                status: PhotoStatus::Skipped,
                message: None,
            },
            without_thumbnails: false,
            fingerprint: None,
        },
        Ok(Err(error)) => {
            if !settings.dry_run {
                cleanup_failed_outputs(path);
            }
            FinishedPhoto {
                outcome: PhotoOutcome {
                    path: path.to_path_buf(),
                    status: PhotoStatus::Failed,
                    message: Some(format!("{}: {error}", path.display())),
                },
                without_thumbnails: false,
                fingerprint: None,
            }
        }
        Err(payload) => {
            if !settings.dry_run {
                cleanup_failed_outputs(path);
            }
            FinishedPhoto {
                outcome: PhotoOutcome {
                    path: path.to_path_buf(),
                    status: PhotoStatus::Failed,
                    message: Some(format!(
                        "{}: processing panicked: {}",
                        path.display(),
                        panic_message(payload)
                    )),
                },
                without_thumbnails: false,
                fingerprint: None,
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal photo runner receives run-scoped budgets and services"
)]
fn process_photo_attempt(
    path: &Path,
    settings: &Settings,
    budgets: &Budgets,
    places: Option<&dyn PlaceService>,
    timezone: Option<&dyn TimezoneService>,
    weather: Option<&dyn WeatherService>,
    description: Option<&dyn DescriptionService>,
    slots: &ModelSlots,
    services: &Services<'_>,
) -> Result<PhotoAttempt, PhotoError> {
    let target = photo_target(path, settings)?;
    output::check_web_dir(&target.web)?;
    if settings.skip_existing && is_existing_up_to_date(path, &target, settings) {
        return Ok(PhotoAttempt::Skipped);
    }
    let len = fs::metadata(path)
        .map_err(|source| PhotoError::Read { source })?
        .len();
    let _file_guard = budgets.files.acquire(len.min(MAX_FILE_BYTES))?;
    let bytes = read_limited(path)?;
    let preflight = image_convert::preflight(&bytes)?;
    let _budget_guard = budgets.pixels.acquire(preflight.pixels())?;
    let modified_at = fs::metadata(path)
        .ok()
        .and_then(|metadata| metadata.modified().ok());
    let mut doc = Document::new(target.name.clone(), bytes, modified_at, settings.clone());
    let previous = read_previous(&target.web, &target.name, settings);
    let context = StageContext {
        settings,
        places,
        timezone,
        text: services.text,
        faces: services.faces,
        tagger: services.tagger,
        weather,
    };
    for stage_id in STAGE_ORDER {
        match stage_id {
            StageId::Metadata => {
                Metadata.run(&mut doc, &context)?;
                apply_previous(&mut doc, previous.as_ref());
            }
            StageId::ImageConvert => ImageConvert.run(&mut doc, &context)?,
            StageId::ReverseGeo => ReverseGeo.run(&mut doc, &context)?,
            StageId::CountryFlag => CountryFlag.run(&mut doc, &context)?,
            StageId::AiTagging => {
                let _slot = slots.acquire();
                AiTagging.run(&mut doc, &context)?;
                if doc.description().status != Status::Found {
                    if let (Some(service), Some(image)) = (description, doc.working_image()) {
                        match service.describe(image) {
                            Ok(generated) => {
                                doc.set_description(DescriptionRecord {
                                    status: Status::Found,
                                    text: Some(generated.text),
                                    source: Some(generated.source),
                                    model: Some(generated.model),
                                });
                            }
                            Err(error) => {
                                doc.set_description(DescriptionRecord::empty(Status::Undetermined));
                                doc.add_warning(
                                    StageId::AiTagging,
                                    error.warning_code(),
                                    error.to_string(),
                                );
                            }
                        }
                    }
                }
            }
            StageId::Duplicate => Duplicate.run(&mut doc, &context)?,
            StageId::Timeline => Timeline.run(&mut doc, &context)?,
            StageId::WeatherEnrich => WeatherEnrich.run(&mut doc, &context)?,
            StageId::OcrText => {
                let _slot = slots.acquire();
                OcrText.run(&mut doc, &context)?;
            }
            StageId::FaceDetection => {
                let _slot = slots.acquire();
                FaceDetection.run(&mut doc, &context)?;
            }
            StageId::PrivacyRedact => PrivacyRedact.run(&mut doc, &context)?,
            StageId::Thumbnail => Thumbnail.run(&mut doc, &context)?,
        }
    }
    let redact_disabled = settings.no_redact || !settings.privacy_redact.enabled;
    let without_thumbnails_msg = if !redact_disabled && doc.display_image().is_err() {
        let reason = doc
            .warnings()
            .iter()
            .rev()
            .find(|warning| warning.stage == StageId::PrivacyRedact)
            .map(|warning| warning.message.clone())
            .unwrap_or_else(|| "redaction is unavailable".to_owned());
        Some(format!("{}: {reason}", path.display()))
    } else {
        None
    };
    let without_thumbnails = without_thumbnails_msg.is_some();
    for thumbnail in doc.thumbnails_mut() {
        thumbnail.file_name = Some(names::thumbnail_file_name(
            &target.name,
            thumbnail.size,
            thumbnail.format,
        )?);
    }
    let json_name = names::json_file_name(&target.name)?;
    if settings.dry_run {
        let would_writeback = writeback::would_apply(&doc);
        let record = doc.photo_record(Timestamp::now())?;
        serde_json::to_vec(&record).map_err(|error| PhotoError::Json(error.to_string()))?;
        let wb_note = if would_writeback {
            ", would write original"
        } else {
            ""
        };
        let dry_msg = format!(
            "dry-run: {} -> web/{json_name} ({} thumbnail(s){wb_note})",
            path.display(),
            doc.thumbnails().len(),
        );
        let message = match without_thumbnails_msg {
            Some(warn) => Some(format!("{warn}\n{dry_msg}")),
            None => Some(dry_msg),
        };
        let fingerprint = doc.fingerprint().copied();
        return Ok(PhotoAttempt::Processed {
            message,
            without_thumbnails,
            fingerprint,
        });
    }
    if settings.writeback.enabled {
        if let Err(error) = writeback::apply(path, &doc) {
            doc.add_warning(StageId::Metadata, error.warning_code(), error.to_string());
        }
    }
    let record = doc.photo_record(Timestamp::now())?;
    let mut json =
        serde_json::to_vec_pretty(&record).map_err(|error| PhotoError::Json(error.to_string()))?;
    json.push(b'\n');

    output::ensure_web_dir(&target.web)?;
    output::remove_old_outputs(&target.web, &target.name)?;
    for thumbnail in doc.thumbnails() {
        let file_name = thumbnail.file_name.as_deref().ok_or_else(|| {
            RecordError::MissingThumbnailFileName {
                label: thumbnail.label.clone(),
            }
        })?;
        output::write_atomic(&target.web, file_name, &thumbnail.bytes, redact_disabled)?;
    }
    output::write_atomic(&target.web, &json_name, &json, false)?;
    let fingerprint = doc.fingerprint().copied();
    Ok(PhotoAttempt::Processed {
        message: without_thumbnails_msg,
        without_thumbnails,
        fingerprint,
    })
}

fn is_existing_up_to_date(path: &Path, target: &PhotoTarget, settings: &Settings) -> bool {
    let Ok(json_name) = names::json_file_name(&target.name) else {
        return false;
    };
    let json_path = target.web.join(&json_name);
    let Ok(json_meta) = fs::symlink_metadata(&json_path) else {
        return false;
    };
    if !json_meta.is_file() || json_meta.len() > MAX_OLD_JSON_BYTES {
        return false;
    }
    let Ok(orig_mtime) = fs::metadata(path).and_then(|meta| meta.modified()) else {
        return false;
    };
    let Ok(json_mtime) = json_meta.modified() else {
        return false;
    };
    if json_mtime < orig_mtime {
        return false;
    }
    let Ok(file) = File::open(&json_path) else {
        return false;
    };
    let mut bytes = Vec::new();
    if file
        .take(MAX_OLD_JSON_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_OLD_JSON_BYTES
    {
        return false;
    }
    let Ok(header) = serde_json::from_slice::<ExistingRecordHeader>(&bytes) else {
        return false;
    };
    if header.schema_version != SCHEMA_VERSION {
        return false;
    }
    let redaction_unavailable = header
        .redaction
        .as_ref()
        .is_some_and(|r| r.status == "unavailable");
    if !redaction_unavailable {
        for &size in &settings.sizes {
            let Ok(thumb_name) =
                names::thumbnail_file_name(&target.name, size, settings.thumbnail_format)
            else {
                return false;
            };
            let thumb_path = target.web.join(thumb_name);
            let Ok(thumb_meta) = fs::symlink_metadata(&thumb_path) else {
                return false;
            };
            if !thumb_meta.is_file() {
                return false;
            }
        }
    }
    true
}

fn photo_target(path: &Path, settings: &Settings) -> Result<PhotoTarget, PhotoError> {
    let name = path
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| PhotoError::InvalidFileName {
            path: path.to_path_buf(),
        })?
        .to_owned();
    names::validate_photo_names(&name, settings)?;
    Ok(PhotoTarget {
        web: names::output_dir(path),
        name,
    })
}

fn read_limited(path: &Path) -> Result<Vec<u8>, PhotoError> {
    let read = |source| PhotoError::Read { source };
    let file = File::open(path).map_err(read)?;
    let len = file.metadata().map_err(read)?.len();
    let too_large = |len| PhotoError::FileTooLarge {
        len,
        limit: MAX_FILE_BYTES,
    };
    if len > MAX_FILE_BYTES {
        return Err(too_large(len));
    }
    // The file may grow while it is read, so the limit applies to the read itself.
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(read)?;
    let len = bytes.len() as u64;
    if len > MAX_FILE_BYTES {
        return Err(too_large(len));
    }
    Ok(bytes)
}

fn read_previous(web: &Path, name: &str, settings: &Settings) -> Option<Previous> {
    if settings.gps_decimals < 2 {
        return None;
    }
    let json_name = names::json_file_name(name).ok()?;
    let path = web.join(json_name);
    let metadata = fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_OLD_JSON_BYTES {
        return None;
    }
    let file = File::open(&path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_OLD_JSON_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_OLD_JSON_BYTES {
        return None;
    }
    let record: OldRecord = serde_json::from_slice(&bytes).ok()?;
    if record.schema_version != SCHEMA_VERSION {
        return None;
    }
    let latitude = record.location.latitude?;
    let longitude = record.location.longitude?;
    if !latitude.is_finite()
        || !longitude.is_finite()
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
    {
        return None;
    }
    let place = if matches!(
        record.location.place.source.as_deref(),
        Some("openstreetmap" | "geocode_xyz")
    ) {
        Some(record.location.place)
    } else {
        None
    };
    let weather = if (settings.weather || settings.weather_config.enabled) && !settings.offline {
        record.weather.as_ref().and_then(parse_previous_weather)
    } else {
        None
    };
    if place.is_none() && weather.is_none() {
        return None;
    }
    Some(Previous {
        latitude,
        longitude,
        place,
        weather,
    })
}

fn parse_previous_weather(value: &serde_json::Value) -> Option<WeatherRecord> {
    let object = value.as_object()?;
    if object.get("status").and_then(serde_json::Value::as_str) != Some("found") {
        return None;
    }
    if object.get("source").and_then(serde_json::Value::as_str) != Some(WEATHER_SOURCE) {
        return None;
    }
    let hour = object.get("hour").and_then(serde_json::Value::as_str)?;
    if !is_archived_day(hour.get(..10)?, system_today()) {
        return None;
    }
    // The record does not name day or night, but a clear night is the only one with a moon.
    let is_night = object.get("emoji").and_then(serde_json::Value::as_str) == Some(NIGHT_EMOJI);
    let weather = Weather {
        temperature_c: object.get("temperature_c").and_then(parse_temperature),
        wmo_code: object.get("wmo_code").and_then(parse_wmo_code),
        humidity_percent: object.get("humidity_percent").and_then(parse_humidity),
        precipitation_mm: object.get("precipitation_mm").and_then(parse_precipitation),
        is_day: is_night.then_some(false),
    };
    has_measurement(&weather).then(|| record_from_weather(hour, weather))
}

fn apply_previous(doc: &mut Document, previous: Option<&Previous>) {
    let Some(previous) = previous else {
        return;
    };
    let Some((latitude, longitude)) = doc.exact_coordinates() else {
        return;
    };
    if is_rounded_from(previous.latitude, latitude)
        && is_rounded_from(previous.longitude, longitude)
    {
        if let Some(place) = &previous.place {
            doc.set_previous_place(place.clone());
        }
        if let Some(weather) = &previous.weather {
            doc.set_previous_weather(weather.clone());
        }
    }
}

/// Whether `published` is `exact` rounded to two or more decimal places. Rounding the published
/// value once more could end in the neighbouring hundredth.
fn is_rounded_from(published: f64, exact: f64) -> bool {
    (2..=6).any(|decimals| {
        let factor = 10f64.powi(decimals);
        ((exact * factor).round() / factor - published).abs() < 1e-9
    })
}

fn cleanup_failed_outputs(path: &Path) {
    let Some(name) = path.file_name().and_then(OsStr::to_str) else {
        return;
    };
    let web = names::output_dir(path);
    if let Ok(WebState::Directory) = output::check_web_dir(&web) {
        let _ = output::remove_old_outputs(&web, name);
    }
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earlier_place_is_found_for_any_number_of_decimals() {
        for published in [48.13, 48.135, 48.1349] {
            assert!(is_rounded_from(published, 48.1349), "{published}");
        }
        assert!(!is_rounded_from(48.14, 48.1349));
        assert!(!is_rounded_from(48.1, 48.1349));
    }

    // photo-insights AC-15: only weather of a day the service covers is reused
    #[test]
    fn earlier_weather_outside_the_archive_is_not_reused() {
        let reused = |day: &str| {
            parse_previous_weather(&serde_json::json!({
                "status": "found",
                "source": WEATHER_SOURCE,
                "hour": format!("{day}T12:00:00Z"),
                "temperature_c": 20.0,
            }))
            .is_some()
        };
        assert!(reused("2010-08-01"));
        assert!(!reused("1939-12-31"));
        assert!(!reused(&system_today().to_string()));
    }

    #[test]
    fn budget_is_returned_and_waits() {
        let budget = Budget::new(10);
        assert!(budget.acquire(11).is_err());
        let first = budget.acquire(8);
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| budget.acquire(5).is_ok());
            std::thread::sleep(std::time::Duration::from_millis(20));
            assert!(!waiting.is_finished());
            drop(first);
            assert!(waiting.join().unwrap_or(false));
        });
    }
}
