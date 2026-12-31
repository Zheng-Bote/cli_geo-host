//! Persistent cache and daily quota state store for online services (ADR 0011).

use crate::stages::ports::ServicePlace;
use jiff::tz::Offset;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use tempfile::Builder;

/// Schema version of the persistent online-service state file.
pub const STATE_SCHEMA_VERSION: u32 = 1;

/// Maximum state file size accepted when reading (16 MiB).
pub const MAX_STATE_BYTES: u64 = 16 * 1024 * 1024;

/// Maximum cached entries per service table to bound disk and memory usage.
pub const MAX_CACHE_ENTRIES: usize = 50_000;

const STATE_TEMP_PREFIX: &str = ".flagged_thumbs-state-";
const STATE_TEMP_SUFFIX: &str = ".tmp";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StateFile {
    schema_version: u32,
    #[serde(default)]
    quotas: BTreeMap<String, DailyQuota>,
    #[serde(default)]
    places: BTreeMap<String, CachedPlace>,
    #[serde(default)]
    timezones: BTreeMap<String, CachedTimezone>,
    #[serde(default)]
    weather: BTreeMap<String, CachedWeatherDay>,
}

impl Default for StateFile {
    fn default() -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            quotas: BTreeMap::new(),
            places: BTreeMap::new(),
            timezones: BTreeMap::new(),
            weather: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DailyQuota {
    utc_day: String,
    count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedPlace {
    found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    place: Option<CachedPlaceData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedPlaceData {
    #[serde(skip_serializing_if = "Option::is_none")]
    country_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    county: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    license: Option<String>,
}

impl From<&ServicePlace> for CachedPlaceData {
    fn from(place: &ServicePlace) -> Self {
        Self {
            country_code: place.country_code.clone(),
            country: place.country.clone(),
            region: place.region.clone(),
            city: place.city.clone(),
            county: place.county.clone(),
            local_country: place.local_country.clone(),
            local_region: place.local_region.clone(),
            local_city: place.local_city.clone(),
            local_language: place.local_language.clone(),
            source: place.source.clone(),
            attribution: place.attribution.clone(),
            license: place.license.clone(),
        }
    }
}

impl From<CachedPlaceData> for ServicePlace {
    fn from(place: CachedPlaceData) -> Self {
        Self {
            country_code: place.country_code,
            country: place.country,
            region: place.region,
            city: place.city,
            county: place.county,
            local_country: place.local_country,
            local_region: place.local_region,
            local_city: place.local_city,
            local_language: place.local_language,
            source: place.source,
            attribution: place.attribution,
            license: place.license,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedTimezone {
    found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    iana: Option<String>,
}

/// One cached UTC hour of historical weather data (ADR 0009, ADR 0020).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedWeatherHour {
    pub time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature_c: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wmo_code: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub humidity_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precipitation_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_day: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedWeatherDay {
    hours: Vec<CachedWeatherHour>,
}

struct InnerState {
    file: StateFile,
    dirty: bool,
}

/// Thread-safe store holding cached online responses and daily UTC request counters.
pub struct ServiceStateStore {
    path: Option<PathBuf>,
    writable: bool,
    utc_day: String,
    inner: Mutex<InnerState>,
}

impl ServiceStateStore {
    /// Creates an in-memory store that never touches the filesystem.
    pub fn in_memory(utc_day: impl Into<String>) -> Self {
        Self {
            path: None,
            writable: false,
            utc_day: utc_day.into(),
            inner: Mutex::new(InnerState {
                file: StateFile::default(),
                dirty: false,
            }),
        }
    }

    /// Opens or initializes a persistent state file. Non-fatal problems (corrupt JSON, wrong
    /// schema, symlink) fall back to an empty in-memory state and return a human-readable notice.
    pub fn open(path: PathBuf, utc_day: impl Into<String>) -> (Self, Option<String>) {
        let utc_day = utc_day.into();
        match load_state_file(&path) {
            LoadOutcome::Loaded(file) => (
                Self {
                    path: Some(path),
                    writable: true,
                    utc_day,
                    inner: Mutex::new(InnerState { file, dirty: false }),
                },
                None,
            ),
            LoadOutcome::Missing => (
                Self {
                    path: Some(path),
                    writable: true,
                    utc_day,
                    inner: Mutex::new(InnerState {
                        file: StateFile::default(),
                        dirty: false,
                    }),
                },
                None,
            ),
            LoadOutcome::Corrupt(reason) => (
                Self {
                    path: Some(path),
                    writable: true,
                    utc_day,
                    inner: Mutex::new(InnerState {
                        file: StateFile::default(),
                        dirty: false,
                    }),
                },
                Some(reason),
            ),
            LoadOutcome::Blocked(reason) => (
                Self {
                    path: None,
                    writable: false,
                    utc_day,
                    inner: Mutex::new(InnerState {
                        file: StateFile::default(),
                        dirty: false,
                    }),
                },
                Some(reason),
            ),
        }
    }

    /// Returns whether this store is backed by a writable state file.
    pub fn is_writable(&self) -> bool {
        self.writable
    }

    /// Returns a cached reverse-geocoding result for a rounded coordinate key.
    pub fn get_place(&self, key: &str) -> Option<Option<ServicePlace>> {
        let inner = self.lock();
        let entry = inner.file.places.get(key)?;
        if entry.found {
            entry
                .place
                .clone()
                .map(|data| Some(ServicePlace::from(data)))
        } else {
            Some(None)
        }
    }

    /// Stores a reverse-geocoding result for a rounded coordinate key.
    pub fn put_place(&self, key: String, value: Option<&ServicePlace>) {
        let mut inner = self.lock();
        if !inner.file.places.contains_key(&key) && inner.file.places.len() >= MAX_CACHE_ENTRIES {
            if let Some(first) = inner.file.places.keys().next().cloned() {
                inner.file.places.remove(&first);
            }
        }
        let entry = match value {
            Some(place) => CachedPlace {
                found: true,
                place: Some(CachedPlaceData::from(place)),
            },
            None => CachedPlace {
                found: false,
                place: None,
            },
        };
        inner.file.places.insert(key, entry);
        inner.dirty = true;
    }

    /// Returns a cached timezone lookup result (`Some(Some(iana))` or `Some(None)`).
    pub fn get_timezone(&self, key: &str) -> Option<Option<String>> {
        let inner = self.lock();
        let entry = inner.file.timezones.get(key)?;
        if entry.found {
            entry.iana.clone().map(Some)
        } else {
            Some(None)
        }
    }

    /// Stores a timezone lookup result for a rounded coordinate key.
    pub fn put_timezone(&self, key: String, iana: Option<&str>) {
        let mut inner = self.lock();
        if !inner.file.timezones.contains_key(&key)
            && inner.file.timezones.len() >= MAX_CACHE_ENTRIES
        {
            if let Some(first) = inner.file.timezones.keys().next().cloned() {
                inner.file.timezones.remove(&first);
            }
        }
        let entry = match iana {
            Some(name) => CachedTimezone {
                found: true,
                iana: Some(name.to_owned()),
            },
            None => CachedTimezone {
                found: false,
                iana: None,
            },
        };
        inner.file.timezones.insert(key, entry);
        inner.dirty = true;
    }

    /// Returns cached hourly weather data for a rounded `(lat, lon, day)` key.
    pub fn get_weather_day(&self, key: &str) -> Option<Vec<CachedWeatherHour>> {
        let inner = self.lock();
        inner.file.weather.get(key).map(|entry| entry.hours.clone())
    }

    /// Stores hourly weather data for a rounded `(lat, lon, day)` key.
    pub fn put_weather_day(&self, key: String, hours: Vec<CachedWeatherHour>) {
        let mut inner = self.lock();
        if !inner.file.weather.contains_key(&key) && inner.file.weather.len() >= MAX_CACHE_ENTRIES {
            if let Some(first) = inner.file.weather.keys().next().cloned() {
                inner.file.weather.remove(&first);
            }
        }
        inner.file.weather.insert(key, CachedWeatherDay { hours });
        inner.dirty = true;
    }

    /// Number of requests already recorded for `service` on the store's UTC day.
    pub fn quota_used(&self, service: &str) -> u32 {
        let inner = self.lock();
        inner
            .file
            .quotas
            .get(service)
            .filter(|entry| entry.utc_day == self.utc_day)
            .map_or(0, |entry| entry.count)
    }

    /// Attempts to reserve one request slot for `service` against `daily_limit`.
    pub fn try_consume_quota(&self, service: &str, daily_limit: u32) -> bool {
        let mut inner = self.lock();
        let entry = inner
            .file
            .quotas
            .entry(service.to_owned())
            .or_insert_with(|| DailyQuota {
                utc_day: self.utc_day.clone(),
                count: 0,
            });
        if entry.utc_day != self.utc_day {
            entry.utc_day.clone_from(&self.utc_day);
            entry.count = 0;
        }
        if entry.count >= daily_limit {
            return false;
        }
        entry.count = entry.count.saturating_add(1);
        inner.dirty = true;
        true
    }

    /// Atomically persists the state file if modified and backed by a writable path.
    pub fn save(&self) -> Result<(), String> {
        let Some(path) = self.path.as_deref() else {
            return Ok(());
        };
        if !self.writable {
            return Ok(());
        }
        let bytes = {
            let inner = self.lock();
            if !inner.dirty {
                return Ok(());
            }
            let mut bytes = serde_json::to_vec_pretty(&inner.file)
                .map_err(|error| format!("cannot serialize cache state: {error}"))?;
            bytes.push(b'\n');
            bytes
        };
        write_state_atomic(path, &bytes)?;
        self.lock().dirty = false;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, InnerState> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Current calendar day in UTC as `YYYY-MM-DD`.
pub fn current_utc_day() -> String {
    let dt = Offset::UTC.to_datetime(Timestamp::now());
    format!("{:04}-{:02}-{:02}", dt.year(), dt.month(), dt.day())
}

enum LoadOutcome {
    Loaded(StateFile),
    Missing,
    Corrupt(String),
    Blocked(String),
}

fn load_state_file(path: &Path) -> LoadOutcome {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Err(reason) = reject_symlink_dir(parent) {
            return LoadOutcome::Blocked(reason);
        }
    }
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return LoadOutcome::Missing,
        Err(error) => {
            return LoadOutcome::Blocked(format!(
                "cache state file cannot be accessed ({error}); persistent cache disabled"
            ))
        }
    };
    if metadata.file_type().is_symlink() {
        return LoadOutcome::Blocked(
            "cache state path is a symbolic link; persistent cache disabled".to_owned(),
        );
    }
    if !metadata.is_file() {
        return LoadOutcome::Blocked(
            "cache state path is not a regular file; persistent cache disabled".to_owned(),
        );
    }
    if metadata.len() > MAX_STATE_BYTES {
        return LoadOutcome::Corrupt(format!(
            "cache state file exceeds {} bytes; starting with an empty cache",
            MAX_STATE_BYTES
        ));
    }
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) => {
            return LoadOutcome::Corrupt(format!(
                "cannot read cache state file ({error}); starting with an empty cache"
            ))
        }
    };
    let mut bytes = Vec::new();
    if let Err(error) = file.take(MAX_STATE_BYTES + 1).read_to_end(&mut bytes) {
        return LoadOutcome::Corrupt(format!(
            "cannot read cache state file ({error}); starting with an empty cache"
        ));
    }
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return LoadOutcome::Corrupt(format!(
            "cache state file exceeds {} bytes; starting with an empty cache",
            MAX_STATE_BYTES
        ));
    }
    let parsed: StateFile = match serde_json::from_slice(&bytes) {
        Ok(parsed) => parsed,
        Err(_) => {
            return LoadOutcome::Corrupt(
                "cache state file is corrupt; starting with an empty cache".to_owned(),
            )
        }
    };
    if parsed.schema_version != STATE_SCHEMA_VERSION {
        return LoadOutcome::Corrupt(format!(
            "cache state file has unsupported schema version {}; starting with an empty cache",
            parsed.schema_version
        ));
    }
    LoadOutcome::Loaded(parsed)
}

fn reject_symlink_dir(dir: &Path) -> Result<(), String> {
    match fs::symlink_metadata(dir) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(
            "cache state parent directory is a symbolic link; persistent cache disabled".to_owned(),
        ),
        Ok(metadata) if !metadata.is_dir() => {
            Err("cache state parent path is not a directory; persistent cache disabled".to_owned())
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "cache state parent directory cannot be accessed ({error}); persistent cache disabled"
        )),
    }
}

fn write_state_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    reject_symlink_dir(parent)?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create cache directory: {error}"))?;
    reject_symlink_dir(parent)?;

    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err("cache state path is a symbolic link".to_owned());
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err("cache state path is not a regular file".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot check cache state file: {error}")),
    }

    let mut temp = Builder::new()
        .prefix(STATE_TEMP_PREFIX)
        .suffix(STATE_TEMP_SUFFIX)
        .tempfile_in(parent)
        .map_err(|error| format!("cannot create temporary cache file: {error}"))?;
    temp.write_all(bytes)
        .map_err(|error| format!("cannot write temporary cache file: {error}"))?;
    temp.as_file()
        .sync_all()
        .map_err(|error| format!("cannot sync temporary cache file: {error}"))?;
    temp.persist(path)
        .map_err(|error| format!("cannot persist cache state file: {}", error.error))?;
    Ok(())
}
