use super::http::encode_query_component;
pub use super::http::MAX_RESPONSE_BYTES;
pub use super::http::{Clock, HttpTransport, SystemClock, Transport, TransportError};
use super::state::{current_utc_day, ServiceStateStore};
use crate::model::{NominatimConfig, DEFAULT_NOMINATIM_DAILY_LIMIT};
use crate::stages::countryflag::lookup_country;
use crate::stages::ports::{PlaceError, PlaceService, QueryCoord, ServicePlace};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Default minimum time between the end of one request and the start of the next.
pub const MIN_REQUEST_INTERVAL: Duration = Duration::from_secs(1);
/// Default maximum number of HTTP requests per day/run.
pub const MAX_REQUESTS: usize = DEFAULT_NOMINATIM_DAILY_LIMIT as usize;
const MAX_NAME_CHARS: usize = 200;
const SERVICE_KEY: &str = "nominatim";

type CacheValue = Result<Option<ServicePlace>, PlaceError>;

struct State {
    cache: HashMap<String, CacheValue>,
    last_finished: Option<Duration>,
    blocked: Option<String>,
}

/// Caching, rate-limited reverse geocoder implementing [`PlaceService`].
pub struct Geocoder {
    config: NominatimConfig,
    delay: Duration,
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    store: Arc<ServiceStateStore>,
    state: Mutex<State>,
}

impl Geocoder {
    /// Creates a geocoder with default limits and an in-memory store using the system clock.
    pub fn new<T>(endpoint: impl Into<String>, transport: T) -> Self
    where
        T: Transport + 'static,
    {
        Self::with_clock(endpoint, transport, SystemClock::new())
    }

    /// Creates a geocoder with default limits, an in-memory store and a custom clock.
    pub fn with_clock<T, C>(endpoint: impl Into<String>, transport: T, clock: C) -> Self
    where
        T: Transport + 'static,
        C: Clock + 'static,
    {
        let config = NominatimConfig {
            url: endpoint.into(),
            ..NominatimConfig::default()
        };
        let store = Arc::new(ServiceStateStore::in_memory(current_utc_day()));
        Self::with_config(config, transport, clock, store)
    }

    /// Creates a geocoder from explicit configuration, clock and persistent state store.
    pub fn with_config<T, C>(
        config: NominatimConfig,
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
                cache: HashMap::new(),
                last_finished: None,
                blocked: None,
            }),
        }
    }
}

impl PlaceService for Geocoder {
    fn reverse(&self, at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError> {
        let key = at.cache_key();
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(cached) = state.cache.get(&key) {
            return cached.clone();
        }
        if let Some(persisted) = self.store.get_place(&key) {
            state.cache.insert(key, Ok(persisted.clone()));
            return Ok(persisted);
        }
        if let Some(reason) = &state.blocked {
            return Err(PlaceError::Blocked(reason.clone()));
        }
        if self.store.quota_used(SERVICE_KEY) >= self.config.daily_limit {
            let error = PlaceError::LimitReached;
            state.cache.insert(key, Err(error.clone()));
            return Err(error);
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
            let error = PlaceError::LimitReached;
            state.cache.insert(key, Err(error.clone()));
            return Err(error);
        }
        let url = build_url(&self.config, at, "en");
        let result = self.transport.get(&url);
        state.last_finished = Some(self.clock.now());
        let mut outcome = match result {
            Ok(body) => parse_response(&body),
            Err(TransportError::Status(code)) if code == 403 || code == 429 => {
                let reason = format!("HTTP status {code}");
                state.blocked = Some(reason.clone());
                Err(PlaceError::Blocked(reason))
            }
            Err(TransportError::Status(code)) => {
                Err(PlaceError::Request(format!("HTTP status {code}")))
            }
            Err(TransportError::Other(_)) => {
                Err(PlaceError::Unavailable("request failed".to_owned()))
            }
        };
        if let Ok(Some(ref mut place)) = outcome {
            self.populate_local_names(at, place, &mut state);
        }
        if let Ok(place) = &outcome {
            self.store.put_place(key.clone(), place.as_ref());
        }
        state.cache.insert(key, outcome.clone());
        outcome
    }
}

impl Geocoder {
    fn populate_local_names(&self, at: QueryCoord, place: &mut ServicePlace, state: &mut State) {
        let Some(lang) = place
            .country_code
            .as_deref()
            .and_then(primary_language_for_country)
        else {
            return;
        };
        if lang == "en" {
            place.local_country = place.country.clone();
            place.local_region = place.region.clone();
            place.local_city = place.city.clone();
            place.local_language = Some(lang);
            return;
        }
        if !self.config.fetch_local_names || state.blocked.is_some() {
            return;
        }
        if self.store.quota_used(SERVICE_KEY) >= self.config.daily_limit {
            return;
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
            return;
        }
        let local_url = build_url(&self.config, at, &lang);
        let local_result = self.transport.get(&local_url);
        state.last_finished = Some(self.clock.now());
        match local_result {
            Ok(body) => {
                if let Ok(Some(local_place)) = parse_response(&body) {
                    place.local_country = local_place.country;
                    place.local_region = local_place.region;
                    place.local_city = local_place.city;
                    place.local_language = Some(lang);
                }
            }
            Err(TransportError::Status(code)) if code == 403 || code == 429 => {
                state.blocked = Some(format!("HTTP status {code}"));
            }
            Err(_) => {}
        }
    }
}

fn primary_language_for_country(country_code: &str) -> Option<String> {
    let info = lookup_country(country_code)?;
    let first = info.language_list().into_iter().next()?;
    let primary = first.split(['-', '_']).next()?.trim();
    if (2..=3).contains(&primary.len()) && primary.bytes().all(|b| b.is_ascii_alphabetic()) {
        Some(primary.to_ascii_lowercase())
    } else {
        None
    }
}

fn build_url(config: &NominatimConfig, at: QueryCoord, accept_language: &str) -> String {
    let endpoint = config.url.as_str();
    let lat = at.format_lat();
    let lon = at.format_lon();
    let lang = encode_query_component(accept_language);
    let mut url =
        format!("{endpoint}?format=jsonv2&lat={lat}&lon={lon}&zoom=13&accept-language={lang}");
    if let Some(user) = &config.user {
        url.push_str("&email=");
        url.push_str(&encode_query_component(user));
    }
    url
}

fn parse_response(body: &str) -> Result<Option<ServicePlace>, PlaceError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(PlaceError::Response("response is too long".to_owned()));
    }
    let value: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return Err(PlaceError::Response("invalid JSON".to_owned())),
    };
    let Some(object) = value.as_object() else {
        return Err(PlaceError::Response("not an object".to_owned()));
    };
    let Some(address) = object.get("address").and_then(Value::as_object) else {
        // Nominatim reports a point without any place this way, for example on the open sea.
        return match object.get("error") {
            Some(Value::String(_)) => Ok(None),
            _ => Err(PlaceError::Response("no address".to_owned())),
        };
    };
    let country_code = string_field(address, "country_code");
    let country_code = country_code.map(|text| text.to_ascii_uppercase());
    let country = string_field(address, "country");
    let region = first_field(address, &["state", "region"]);
    let county = string_field(address, "county");
    let city = first_field(address, &["city", "town", "village", "municipality"]);
    let place = ServicePlace {
        country_code,
        country,
        region,
        city,
        county,
        local_country: None,
        local_region: None,
        local_city: None,
        local_language: None,
        source: None,
        attribution: None,
        license: None,
    };
    if place.country_code.is_none()
        && place.country.is_none()
        && place.region.is_none()
        && place.city.is_none()
        && place.county.is_none()
    {
        return Ok(None);
    }
    Ok(Some(place))
}

fn string_field(map: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    let value = map.get(key)?;
    let text = value.as_str()?.trim();
    // The answer is not trusted; no place has a name like this.
    if text.is_empty()
        || text.chars().count() > MAX_NAME_CHARS
        || text.chars().any(char::is_control)
    {
        None
    } else {
        Some(text.to_owned())
    }
}

fn first_field(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| string_field(map, key))
}
