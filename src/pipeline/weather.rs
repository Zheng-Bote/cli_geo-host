pub use super::http::MAX_RESPONSE_BYTES;
use super::http::{Clock, SystemClock, Transport, TransportError};
use super::state::{current_utc_day, CachedWeatherHour, ServiceStateStore};
use crate::model::{WeatherConfig, DEFAULT_WEATHER_DAILY_LIMIT, DEFAULT_WEATHER_DELAY_MS};
use crate::stages::ports::{QueryCoord, UtcHour, Weather, WeatherError, WeatherService};
use jiff::civil::Date;
use jiff::tz::Offset;
use jiff::Timestamp;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Open-Meteo archive endpoint (ADR 0009); the address is not configurable.
pub const ENDPOINT: &str = "https://archive-api.open-meteo.com/v1/archive";
/// Default minimum time between the end of one request and the start of the next.
pub const MIN_REQUEST_INTERVAL: Duration = Duration::from_millis(DEFAULT_WEATHER_DELAY_MS);
/// Default maximum number of HTTP requests per UTC day/run.
pub const MAX_REQUESTS: usize = DEFAULT_WEATHER_DAILY_LIMIT as usize;
const SERVICE_KEY: &str = "open_meteo";
const MAX_HOURS: usize = 48;
const FIRST_DAY: &str = "1940-01-01";

type CacheKey = (u64, u64, String);
type CacheValue = Result<DayResponse, WeatherError>;

#[derive(Debug, Clone)]
struct HourValues {
    time: String,
    temperature_c: Option<f64>,
    wmo_code: Option<u8>,
    humidity_percent: Option<u8>,
    precipitation_mm: Option<f64>,
    is_day: Option<bool>,
}

#[derive(Debug, Clone)]
struct DayResponse {
    hours: Vec<HourValues>,
}

impl DayResponse {
    fn at(&self, target: &str) -> Option<Weather> {
        let entry = self
            .hours
            .iter()
            .find(|entry| entry.time.as_str() == target)?;
        if entry.temperature_c.is_none()
            && entry.wmo_code.is_none()
            && entry.humidity_percent.is_none()
            && entry.precipitation_mm.is_none()
        {
            return None;
        }
        Some(Weather {
            temperature_c: entry.temperature_c,
            wmo_code: entry.wmo_code,
            humidity_percent: entry.humidity_percent,
            precipitation_mm: entry.precipitation_mm,
            is_day: entry.is_day,
        })
    }
}

struct State {
    cache: HashMap<CacheKey, CacheValue>,
    last_finished: Option<Duration>,
    blocked: Option<String>,
}

/// Caching, rate-limited Open-Meteo client implementing [`WeatherService`].
pub struct OpenMeteo {
    daily_limit: u32,
    delay: Duration,
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    store: Arc<ServiceStateStore>,
    today: Arc<dyn Fn() -> Date + Send + Sync>,
    state: Mutex<State>,
}

impl OpenMeteo {
    /// Creates a client using default limits, an in-memory store, the system clock and UTC date.
    pub fn new<T>(transport: T) -> Self
    where
        T: Transport + 'static,
    {
        Self::with_clock(transport, SystemClock::new(), system_today)
    }

    /// Creates a client with default limits, an in-memory store, a custom clock and UTC date.
    pub fn with_clock<T, C, F>(transport: T, clock: C, today: F) -> Self
    where
        T: Transport + 'static,
        C: Clock + 'static,
        F: Fn() -> Date + Send + Sync + 'static,
    {
        let store = Arc::new(ServiceStateStore::in_memory(current_utc_day()));
        Self::with_config(WeatherConfig::default(), transport, clock, store, today)
    }

    /// Creates a client from explicit configuration, clock, persistent state store and UTC date.
    pub fn with_config<T, C, F>(
        config: WeatherConfig,
        transport: T,
        clock: C,
        store: Arc<ServiceStateStore>,
        today: F,
    ) -> Self
    where
        T: Transport + 'static,
        C: Clock + 'static,
        F: Fn() -> Date + Send + Sync + 'static,
    {
        let delay = Duration::from_millis(config.delay_ms.max(DEFAULT_WEATHER_DELAY_MS));
        Self {
            daily_limit: config.daily_limit,
            delay,
            transport: Arc::new(transport),
            clock: Arc::new(clock),
            store,
            today: Arc::new(today),
            state: Mutex::new(State {
                cache: HashMap::new(),
                last_finished: None,
                blocked: None,
            }),
        }
    }
}

fn day_to_cached(response: &DayResponse) -> Vec<CachedWeatherHour> {
    response
        .hours
        .iter()
        .map(|h| CachedWeatherHour {
            time: h.time.clone(),
            temperature_c: h.temperature_c,
            wmo_code: h.wmo_code,
            humidity_percent: h.humidity_percent,
            precipitation_mm: h.precipitation_mm,
            is_day: h.is_day,
        })
        .collect()
}

fn day_from_cached(hours: Vec<CachedWeatherHour>) -> DayResponse {
    DayResponse {
        hours: hours
            .into_iter()
            .take(MAX_HOURS)
            .map(|h| HourValues {
                time: h.time,
                temperature_c: h.temperature_c,
                wmo_code: h.wmo_code,
                humidity_percent: h.humidity_percent,
                precipitation_mm: h.precipitation_mm,
                is_day: h.is_day,
            })
            .collect(),
    }
}

/// Whether the archive covers `day` (`YYYY-MM-DD`): from 1940 to the day before `today`, in UTC.
pub(crate) fn is_archived_day(day: &str, today: Date) -> bool {
    day >= FIRST_DAY && day < today.to_string().as_str()
}

pub(crate) fn system_today() -> Date {
    Offset::UTC.to_datetime(Timestamp::now()).date()
}

impl WeatherService for OpenMeteo {
    fn at(&self, at: QueryCoord, hour: UtcHour) -> Result<Option<Weather>, WeatherError> {
        let day = hour.day().to_owned();
        if !is_archived_day(&day, (self.today)()) {
            return Err(WeatherError::OutOfRange);
        }
        let request_hour = hour.request_hour();
        let latitude = at.latitude();
        let longitude = at.longitude();
        let key = (latitude.to_bits(), longitude.to_bits(), day.clone());
        let store_key = format!("{latitude:.2},{longitude:.2}:{day}");
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(cached) = state.cache.get(&key) {
            return match cached {
                Ok(response) => Ok(response.at(&request_hour)),
                Err(error) => Err(error.clone()),
            };
        }
        if let Some(persisted) = self.store.get_weather_day(&store_key) {
            let response = day_from_cached(persisted);
            let answer = Ok(response.at(&request_hour));
            state.cache.insert(key, Ok(response));
            return answer;
        }
        if let Some(reason) = &state.blocked {
            return Err(WeatherError::Blocked(reason.clone()));
        }
        if self.store.quota_used(SERVICE_KEY) >= self.daily_limit {
            let error = WeatherError::LimitReached;
            state.cache.insert(key, Err(error.clone()));
            return Err(error);
        }
        if let Some(finished) = state.last_finished {
            let elapsed = self.clock.now().saturating_sub(finished);
            if elapsed < self.delay {
                self.clock.sleep(self.delay - elapsed);
            }
        }
        if !self.store.try_consume_quota(SERVICE_KEY, self.daily_limit) {
            let error = WeatherError::LimitReached;
            state.cache.insert(key, Err(error.clone()));
            return Err(error);
        }
        let url = format!(
            "{ENDPOINT}?latitude={latitude:.2}&longitude={longitude:.2}&start_date={day}&end_date={day}&timezone=GMT&hourly=temperature_2m,weather_code,relative_humidity_2m,precipitation,is_day"
        );
        let result = self.transport.get(&url);
        state.last_finished = Some(self.clock.now());
        let outcome = match result {
            Ok(body) => parse_response(&body),
            Err(TransportError::Status(code)) if code == 403 || code == 429 => {
                let reason = format!("HTTP status {code}");
                state.blocked = Some(reason.clone());
                Err(WeatherError::Blocked(reason))
            }
            Err(TransportError::Status(code)) => {
                Err(WeatherError::Request(format!("HTTP status {code}")))
            }
            Err(TransportError::Other(_)) => {
                Err(WeatherError::Unavailable("request failed".to_owned()))
            }
        };
        if let Ok(response) = &outcome {
            self.store
                .put_weather_day(store_key, day_to_cached(response));
        }
        let answer = match &outcome {
            Ok(response) => Ok(response.at(&request_hour)),
            Err(error) => Err(error.clone()),
        };
        state.cache.insert(key, outcome);
        answer
    }
}

fn parse_response(body: &str) -> Result<DayResponse, WeatherError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(WeatherError::Response("response is too long".to_owned()));
    }
    let value: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return Err(WeatherError::Response("invalid JSON".to_owned())),
    };
    let Some(object) = value.as_object() else {
        return Err(WeatherError::Response("not an object".to_owned()));
    };
    let Some(hourly) = object.get("hourly").and_then(Value::as_object) else {
        return Err(WeatherError::Response("no hourly data".to_owned()));
    };
    let Some(time_value) = hourly.get("time") else {
        return Err(WeatherError::Response("no hourly time".to_owned()));
    };
    let Some(time_list) = time_value.as_array() else {
        return Err(WeatherError::Response("invalid time list".to_owned()));
    };
    if time_list.len() > MAX_HOURS {
        return Err(WeatherError::Response("too many hours".to_owned()));
    }
    let mut times = Vec::with_capacity(time_list.len());
    for value in time_list {
        let Some(time) = value.as_str() else {
            return Err(WeatherError::Response("invalid time".to_owned()));
        };
        times.push(time.to_owned());
    }
    let temperatures = optional_list(hourly, "temperature_2m")?;
    let weather_codes = optional_list(hourly, "weather_code")?;
    let humidities = optional_list(hourly, "relative_humidity_2m")?;
    let precipitations = optional_list(hourly, "precipitation")?;
    let day_flags = optional_list(hourly, "is_day")?;
    let mut hours = Vec::with_capacity(times.len());
    for (index, time) in times.into_iter().enumerate() {
        hours.push(HourValues {
            time,
            temperature_c: value_at(temperatures, index).and_then(parse_temperature),
            wmo_code: value_at(weather_codes, index).and_then(parse_wmo_code),
            humidity_percent: value_at(humidities, index).and_then(parse_humidity),
            precipitation_mm: value_at(precipitations, index).and_then(parse_precipitation),
            is_day: value_at(day_flags, index).and_then(parse_is_day),
        });
    }
    Ok(DayResponse { hours })
}

fn value_at(list: Option<&[Value]>, index: usize) -> Option<&Value> {
    list.and_then(|items| items.get(index))
}

fn optional_list<'a>(
    hourly: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a [Value]>, WeatherError> {
    match hourly.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => Ok(Some(items.as_slice())),
        Some(_) => Err(WeatherError::Response(format!("{key} is not a list"))),
    }
}

pub(super) fn parse_temperature(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    (number.is_finite() && (-100.0..=70.0).contains(&number)).then_some(number)
}

pub(super) fn parse_precipitation(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    (number.is_finite() && (0.0..=500.0).contains(&number)).then_some(number)
}

fn parse_integer(value: &Value, min: i64, max: i64) -> Option<u8> {
    let number = if let Some(number) = value.as_i64() {
        number
    } else if let Some(number) = value.as_u64() {
        i64::try_from(number).ok()?
    } else {
        let number = value.as_f64()?;
        if !number.is_finite() || number.fract() != 0.0 {
            return None;
        }
        let minimum = min as f64;
        let maximum = max as f64;
        if !(minimum..=maximum).contains(&number) {
            return None;
        }
        number as i64
    };
    if !(min..=max).contains(&number) {
        return None;
    }
    u8::try_from(number).ok()
}

pub(super) fn parse_wmo_code(value: &Value) -> Option<u8> {
    parse_integer(value, 0, 99)
}

pub(super) fn parse_humidity(value: &Value) -> Option<u8> {
    parse_integer(value, 0, 100)
}

fn parse_is_day(value: &Value) -> Option<bool> {
    let number = parse_integer(value, 0, 1)?;
    Some(number == 1)
}
