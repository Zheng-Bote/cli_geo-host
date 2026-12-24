pub use super::http::MAX_RESPONSE_BYTES;
pub use super::http::{Clock, HttpTransport, SystemClock, Transport, TransportError};
use crate::stages::ports::{PlaceError, PlaceService, QueryCoord, ServicePlace};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Minimum time between the end of one request and the start of the next.
pub const MIN_REQUEST_INTERVAL: Duration = Duration::from_secs(1);
/// Maximum number of HTTP requests per run.
pub const MAX_REQUESTS: usize = 500;
const MAX_NAME_CHARS: usize = 200;

type CacheKey = (u64, u64);
type CacheValue = Result<Option<ServicePlace>, PlaceError>;

struct State {
    cache: HashMap<CacheKey, CacheValue>,
    last_finished: Option<Duration>,
    requests: usize,
    blocked: Option<String>,
}

/// Caching, rate-limited reverse geocoder implementing [`PlaceService`].
pub struct Geocoder {
    endpoint: String,
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
}

impl Geocoder {
    /// Creates a geocoder using the system clock.
    pub fn new<T>(endpoint: impl Into<String>, transport: T) -> Self
    where
        T: Transport + 'static,
    {
        Self::with_clock(endpoint, transport, SystemClock::new())
    }

    /// Creates a geocoder with a custom clock and sleep function.
    pub fn with_clock<T, C>(endpoint: impl Into<String>, transport: T, clock: C) -> Self
    where
        T: Transport + 'static,
        C: Clock + 'static,
    {
        Self {
            endpoint: endpoint.into(),
            transport: Arc::new(transport),
            clock: Arc::new(clock),
            state: Mutex::new(State {
                cache: HashMap::new(),
                last_finished: None,
                requests: 0,
                blocked: None,
            }),
        }
    }
}

impl PlaceService for Geocoder {
    fn reverse(&self, at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError> {
        let key = (at.latitude().to_bits(), at.longitude().to_bits());
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(cached) = state.cache.get(&key) {
            return cached.clone();
        }
        if let Some(reason) = &state.blocked {
            return Err(PlaceError::Blocked(reason.clone()));
        }
        if state.requests >= MAX_REQUESTS {
            let error = PlaceError::LimitReached;
            state.cache.insert(key, Err(error.clone()));
            return Err(error);
        }
        if let Some(finished) = state.last_finished {
            let elapsed = self.clock.now().saturating_sub(finished);
            if elapsed < MIN_REQUEST_INTERVAL {
                self.clock.sleep(MIN_REQUEST_INTERVAL - elapsed);
            }
        }
        state.requests += 1;
        let endpoint = self.endpoint.as_str();
        let latitude = at.latitude();
        let longitude = at.longitude();
        let url = format!(
            "{endpoint}?format=jsonv2&lat={latitude:.2}&lon={longitude:.2}&zoom=13&accept-language=en"
        );
        let result = self.transport.get(&url);
        state.last_finished = Some(self.clock.now());
        let outcome = match result {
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
        state.cache.insert(key, outcome.clone());
        outcome
    }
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
