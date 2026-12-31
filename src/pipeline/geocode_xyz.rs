//! Optional HTTPS reverse-geocoding and timezone client for geocode.xyz (ADR 0021).

use super::http::{
    encode_query_component, Clock, SystemClock, Transport, TransportError, MAX_RESPONSE_BYTES,
};
use super::state::ServiceStateStore;
use crate::model::GeocodeXyzConfig;
use crate::stages::countryflag::lookup_country;
use crate::stages::ports::{
    PlaceError, PlaceService, QueryCoord, ServicePlace, TimezoneError, TimezoneLookup,
    TimezoneService,
};
use jiff::tz::TimeZoneDatabase;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SERVICE_KEY: &str = "geocode_xyz";
const SOURCE_NAME: &str = "geocode_xyz";
const ATTRIBUTION: &str = "Geocode.xyz";
const MAX_NAME_CHARS: usize = 200;
const MAX_IANA_CHARS: usize = 100;

#[derive(Debug, Clone)]
struct ParsedResponse {
    place: Option<ServicePlace>,
    timezone: Option<String>,
}

#[derive(Debug, Clone)]
enum LookupFailure {
    Blocked(String),
    LimitReached,
    Request(String),
    Response(String),
    Unavailable(String),
}

impl LookupFailure {
    fn into_place_error(self) -> PlaceError {
        match self {
            Self::Blocked(reason) => PlaceError::Blocked(reason),
            Self::LimitReached => PlaceError::LimitReached,
            Self::Request(msg) => PlaceError::Request(msg),
            Self::Response(msg) => PlaceError::Response(msg),
            Self::Unavailable(msg) => PlaceError::Unavailable(msg),
        }
    }

    fn into_timezone_error(self) -> TimezoneError {
        match self {
            Self::Blocked(reason) => TimezoneError::Blocked(reason),
            Self::LimitReached => TimezoneError::LimitReached,
            Self::Request(msg) => TimezoneError::Request(msg),
            Self::Response(msg) => TimezoneError::Response(msg),
            Self::Unavailable(msg) => TimezoneError::Unavailable(msg),
        }
    }
}

struct State {
    place_cache: HashMap<String, Result<Option<ServicePlace>, PlaceError>>,
    timezone_cache: HashMap<String, Result<Option<TimezoneLookup>, TimezoneError>>,
    last_finished: Option<Duration>,
    blocked: Option<String>,
}

/// Caching, rate-limited HTTPS client for `geocode.xyz` (`moreinfo=1`), implementing both
/// [`PlaceService`] and [`TimezoneService`] from a single request per rounded coordinate.
pub struct GeocodeXyzClient {
    config: GeocodeXyzConfig,
    delay: Duration,
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    store: Arc<ServiceStateStore>,
    state: Mutex<State>,
}

impl GeocodeXyzClient {
    /// Creates a client using the system clock and shared persistent state store.
    pub fn new<T>(config: GeocodeXyzConfig, transport: T, store: Arc<ServiceStateStore>) -> Self
    where
        T: Transport + 'static,
    {
        Self::with_clock(config, transport, SystemClock::new(), store)
    }

    /// Creates a client with a custom clock for deterministic tests.
    pub fn with_clock<T, C>(
        config: GeocodeXyzConfig,
        transport: T,
        clock: C,
        store: Arc<ServiceStateStore>,
    ) -> Self
    where
        T: Transport + 'static,
        C: Clock + 'static,
    {
        let delay = Duration::from_millis(config.delay_ms);
        Self {
            config,
            delay,
            transport: Arc::new(transport),
            clock: Arc::new(clock),
            store,
            state: Mutex::new(State {
                place_cache: HashMap::new(),
                timezone_cache: HashMap::new(),
                last_finished: None,
                blocked: None,
            }),
        }
    }

    fn fetch_both(
        &self,
        at: QueryCoord,
        state: &mut State,
    ) -> Result<ParsedResponse, LookupFailure> {
        if let Some(reason) = &state.blocked {
            return Err(LookupFailure::Blocked(reason.clone()));
        }
        if self.store.quota_used(SERVICE_KEY) >= self.config.daily_limit {
            return Err(LookupFailure::LimitReached);
        }
        if let Some(finished) = state.last_finished {
            let elapsed = self.clock.now().saturating_sub(finished);
            if elapsed < self.delay {
                self.clock.sleep(self.delay - elapsed);
            }
        }
        if !self
            .store
            .try_consume_quota(SERVICE_KEY, self.config.daily_limit)
        {
            return Err(LookupFailure::LimitReached);
        }
        let url = build_url(&self.config, at);
        let result = self.transport.get(&url);
        state.last_finished = Some(self.clock.now());
        match result {
            Ok(body) => match parse_response(&body) {
                Ok(parsed) => {
                    let key = at.cache_key();
                    self.store.put_place(key.clone(), parsed.place.as_ref());
                    if let Some(tz) = parsed.timezone.as_deref() {
                        self.store.put_timezone(key, Some(tz));
                    }
                    Ok(parsed)
                }
                Err(LookupFailure::Blocked(reason)) => {
                    state.blocked = Some(reason.clone());
                    Err(LookupFailure::Blocked(reason))
                }
                Err(other) => Err(other),
            },
            Err(TransportError::Status(code)) if code == 403 || code == 429 => {
                let reason = format!("HTTP status {code}");
                state.blocked = Some(reason.clone());
                Err(LookupFailure::Blocked(reason))
            }
            Err(TransportError::Status(code)) => {
                Err(LookupFailure::Request(format!("HTTP status {code}")))
            }
            Err(TransportError::Other(_)) => {
                Err(LookupFailure::Unavailable("request failed".to_owned()))
            }
        }
    }
}

fn tz_record(iana: String) -> TimezoneLookup {
    TimezoneLookup {
        iana,
        source: SOURCE_NAME.to_owned(),
        attribution: Some(ATTRIBUTION.to_owned()),
        license: None,
    }
}

impl PlaceService for GeocodeXyzClient {
    fn reverse(&self, at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError> {
        let key = at.cache_key();
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(cached) = state.place_cache.get(&key) {
            return cached.clone();
        }
        if let Some(persisted) = self.store.get_place(&key) {
            state.place_cache.insert(key, Ok(persisted.clone()));
            return Ok(persisted);
        }
        match self.fetch_both(at, &mut state) {
            Ok(parsed) => {
                if let Some(tz) = parsed.timezone {
                    state
                        .timezone_cache
                        .insert(key.clone(), Ok(Some(tz_record(tz))));
                }
                let place = parsed.place;
                state.place_cache.insert(key, Ok(place.clone()));
                Ok(place)
            }
            Err(failure) => {
                let error = failure.into_place_error();
                state.place_cache.insert(key, Err(error.clone()));
                Err(error)
            }
        }
    }
}

impl TimezoneService for GeocodeXyzClient {
    fn lookup(&self, at: QueryCoord) -> Result<Option<TimezoneLookup>, TimezoneError> {
        let key = at.cache_key();
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(cached) = state.timezone_cache.get(&key) {
            return cached.clone();
        }
        if let Some(persisted) = self.store.get_timezone(&key) {
            let outcome = match persisted {
                Some(iana) if is_valid_iana(&iana) => Ok(Some(tz_record(iana))),
                Some(_) => Err(TimezoneError::Response(
                    "cached timezone is not a known IANA name".to_owned(),
                )),
                None => Ok(None),
            };
            if outcome.is_ok() {
                state.timezone_cache.insert(key, outcome.clone());
                return outcome;
            }
        }
        match self.fetch_both(at, &mut state) {
            Ok(parsed) => {
                state.place_cache.insert(key.clone(), Ok(parsed.place));
                let result = Ok(parsed.timezone.map(tz_record));
                state.timezone_cache.insert(key, result.clone());
                result
            }
            Err(failure) => {
                let error = failure.into_timezone_error();
                state.timezone_cache.insert(key, Err(error.clone()));
                Err(error)
            }
        }
    }
}

/// Composite [`PlaceService`] trying `primary` first and falling back to `fallback` when
/// `primary` returns no place or fails.
pub struct FallbackPlaceService<'a> {
    primary: &'a dyn PlaceService,
    fallback: &'a dyn PlaceService,
}

impl<'a> FallbackPlaceService<'a> {
    /// Creates a composite place service with `primary` tried before `fallback`.
    pub fn new(primary: &'a dyn PlaceService, fallback: &'a dyn PlaceService) -> Self {
        Self { primary, fallback }
    }
}

impl PlaceService for FallbackPlaceService<'_> {
    fn reverse(&self, at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError> {
        match self.primary.reverse(at) {
            Ok(Some(place)) => Ok(Some(place)),
            Ok(None) => self.fallback.reverse(at),
            Err(primary_err) => match self.fallback.reverse(at) {
                Ok(found) => Ok(found),
                Err(_) => Err(primary_err),
            },
        }
    }
}

/// Composite [`TimezoneService`] trying `primary` first and falling back to `fallback` when
/// `primary` returns no timezone or fails.
pub struct FallbackTimezoneService<'a> {
    primary: &'a dyn TimezoneService,
    fallback: &'a dyn TimezoneService,
}

impl<'a> FallbackTimezoneService<'a> {
    /// Creates a composite timezone service with `primary` tried before `fallback`.
    pub fn new(primary: &'a dyn TimezoneService, fallback: &'a dyn TimezoneService) -> Self {
        Self { primary, fallback }
    }
}

impl TimezoneService for FallbackTimezoneService<'_> {
    fn lookup(&self, at: QueryCoord) -> Result<Option<TimezoneLookup>, TimezoneError> {
        match self.primary.lookup(at) {
            Ok(Some(tz)) => Ok(Some(tz)),
            Ok(None) => self.fallback.lookup(at),
            Err(primary_err) => match self.fallback.lookup(at) {
                Ok(found) => Ok(found),
                Err(_) => Err(primary_err),
            },
        }
    }
}

fn build_url(config: &GeocodeXyzConfig, at: QueryCoord) -> String {
    let base = config.url.trim_end_matches('/');
    let lat = at.format_lat();
    let lon = at.format_lon();
    let mut url = format!("{base}/?locate={lat},{lon}&geoit=json&moreinfo=1");
    if let Some(key) = &config.api_key {
        url.push_str("&auth=");
        url.push_str(&encode_query_component(key));
    }
    url
}

fn parse_response(body: &str) -> Result<ParsedResponse, LookupFailure> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(LookupFailure::Response("response is too long".to_owned()));
    }
    let value: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return Err(LookupFailure::Response("invalid JSON".to_owned())),
    };
    let Some(object) = value.as_object() else {
        return Err(LookupFailure::Response("not an object".to_owned()));
    };

    if let Some(error_obj) = object.get("error").and_then(Value::as_object) {
        let code = error_obj
            .get("code")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        return match code {
            "006" => Err(LookupFailure::Blocked(
                "geocode.xyz throttled requests (code 006)".to_owned(),
            )),
            "008" => Ok(ParsedResponse {
                place: None,
                timezone: None,
            }),
            _ => Err(LookupFailure::Response(
                "geocode.xyz returned an error".to_owned(),
            )),
        };
    }

    let country_code = string_field(object, "prov").map(|raw| {
        let upper = raw.to_ascii_uppercase();
        if upper == "UK" {
            "GB".to_owned()
        } else {
            upper
        }
    });
    let country = string_field(object, "country");
    let raw_region = string_field(object, "state").or_else(|| string_field(object, "region"));
    let region = raw_region.map(|reg| strip_trailing_country(&reg, country.as_deref()));
    let city = first_field(object, &["city", "town", "village"]);
    let county = string_field(object, "county");

    let (local_country, local_region, local_city, local_language) =
        if is_english_primary(country_code.as_deref()) {
            (
                country.clone(),
                region.clone(),
                city.clone(),
                Some("en".to_owned()),
            )
        } else {
            (None, None, None, None)
        };

    let has_any = country_code.is_some()
        || country.is_some()
        || region.is_some()
        || city.is_some()
        || county.is_some();

    let place = has_any.then(|| ServicePlace {
        country_code,
        country,
        region,
        city,
        county,
        local_country,
        local_region,
        local_city,
        local_language,
        source: Some(SOURCE_NAME.to_owned()),
        attribution: Some(ATTRIBUTION.to_owned()),
        license: None,
    });

    let timezone = string_field(object, "timezone").filter(|tz| is_valid_iana(tz));

    Ok(ParsedResponse { place, timezone })
}

fn strip_trailing_country(region: &str, country: Option<&str>) -> String {
    if let Some(country_name) = country {
        let suffix = format!(", {country_name}");
        if let Some(stripped) = region.strip_suffix(&suffix) {
            let trimmed = stripped.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    region.to_owned()
}

fn is_english_primary(country_code: Option<&str>) -> bool {
    let Some(code) = country_code else {
        return false;
    };
    let Some(info) = lookup_country(code) else {
        return false;
    };
    info.language_list()
        .first()
        .and_then(|tag| tag.split(['-', '_']).next())
        .is_some_and(|lang| lang.eq_ignore_ascii_case("en"))
}

fn string_field(map: &Map<String, Value>, key: &str) -> Option<String> {
    let value = map.get(key)?;
    let text = value.as_str()?.trim();
    if text.is_empty()
        || text.chars().count() > MAX_NAME_CHARS
        || text.chars().any(char::is_control)
    {
        None
    } else {
        Some(text.to_owned())
    }
}

fn first_field(map: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| string_field(map, key))
}

fn is_valid_iana(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_IANA_CHARS
        && !value.chars().any(char::is_control)
        && TimeZoneDatabase::bundled().get(value).is_ok()
}
