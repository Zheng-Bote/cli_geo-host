//! Configurable HTTPS timezone service client (ADR 0012).

use super::http::{
    encode_query_component, Clock, SystemClock, Transport, TransportError, MAX_RESPONSE_BYTES,
};
use super::state::ServiceStateStore;
use crate::config::{validate_https_url, GEONAMES_HOST};
use crate::model::TimezoneServiceConfig;
use crate::stages::ports::{QueryCoord, TimezoneError, TimezoneLookup, TimezoneService};
use jiff::tz::TimeZoneDatabase;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SERVICE_KEY: &str = "timezone";
const MAX_IANA_CHARS: usize = 100;
const GEONAMES_SOURCE: &str = "geonames";
const GEONAMES_ATTRIBUTION: &str = "GeoNames";
const GEONAMES_LICENSE: &str = "CC BY 4.0";
const CUSTOM_SOURCE: &str = "service";

type CacheValue = Result<Option<TimezoneLookup>, TimezoneError>;

struct State {
    cache: HashMap<String, CacheValue>,
    last_finished: Option<Duration>,
    blocked: Option<String>,
}

/// Caching, rate-limited HTTPS timezone lookup client implementing [`TimezoneService`].
pub struct TimezoneClient {
    config: TimezoneServiceConfig,
    is_geonames: bool,
    delay: Duration,
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    store: Arc<ServiceStateStore>,
    state: Mutex<State>,
}

impl TimezoneClient {
    /// Creates a timezone client using the system clock.
    pub fn new<T>(
        config: TimezoneServiceConfig,
        transport: T,
        store: Arc<ServiceStateStore>,
    ) -> Self
    where
        T: Transport + 'static,
    {
        Self::with_clock(config, transport, SystemClock::new(), store)
    }

    /// Creates a timezone client with a custom clock for deterministic tests.
    pub fn with_clock<T, C>(
        config: TimezoneServiceConfig,
        transport: T,
        clock: C,
        store: Arc<ServiceStateStore>,
    ) -> Self
    where
        T: Transport + 'static,
        C: Clock + 'static,
    {
        let is_geonames = validate_https_url(&config.url, "timezone.url")
            .is_ok_and(|host| host.eq_ignore_ascii_case(GEONAMES_HOST));
        let delay = Duration::from_millis(config.delay_ms);
        Self {
            config,
            is_geonames,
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

    fn lookup_record(&self, iana: String) -> TimezoneLookup {
        if self.is_geonames {
            TimezoneLookup {
                iana,
                source: GEONAMES_SOURCE.to_owned(),
                attribution: Some(GEONAMES_ATTRIBUTION.to_owned()),
                license: Some(GEONAMES_LICENSE.to_owned()),
            }
        } else {
            TimezoneLookup {
                iana,
                source: CUSTOM_SOURCE.to_owned(),
                attribution: None,
                license: None,
            }
        }
    }
}

impl TimezoneService for TimezoneClient {
    fn lookup(&self, at: QueryCoord) -> Result<Option<TimezoneLookup>, TimezoneError> {
        let key = at.cache_key();
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(cached) = state.cache.get(&key) {
            return cached.clone();
        }
        if let Some(persisted) = self.store.get_timezone(&key) {
            let outcome = match persisted {
                Some(iana) if is_valid_iana(&iana) => Ok(Some(self.lookup_record(iana))),
                Some(_) => Err(TimezoneError::Response(
                    "cached timezone is not a known IANA name".to_owned(),
                )),
                None => Ok(None),
            };
            if outcome.is_ok() {
                state.cache.insert(key, outcome.clone());
                return outcome;
            }
        }
        if let Some(reason) = &state.blocked {
            return Err(TimezoneError::Blocked(reason.clone()));
        }
        if self.is_geonames && self.config.username.is_none() {
            let error = TimezoneError::Unconfigured(
                "GeoNames timezone service requires a username".to_owned(),
            );
            state.cache.insert(key, Err(error.clone()));
            return Err(error);
        }
        if self.store.quota_used(SERVICE_KEY) >= self.config.daily_limit {
            let error = TimezoneError::LimitReached;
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
            let error = TimezoneError::LimitReached;
            state.cache.insert(key, Err(error.clone()));
            return Err(error);
        }
        let url = build_url(&self.config, at);
        let result = self.transport.get(&url);
        state.last_finished = Some(self.clock.now());
        let outcome = match result {
            Ok(body) => {
                parse_response(&body).map(|maybe| maybe.map(|iana| self.lookup_record(iana)))
            }
            Err(TransportError::Status(code)) if code == 403 || code == 429 => {
                let reason = format!("HTTP status {code}");
                state.blocked = Some(reason.clone());
                Err(TimezoneError::Blocked(reason))
            }
            Err(TransportError::Status(code)) => {
                Err(TimezoneError::Request(format!("HTTP status {code}")))
            }
            Err(TransportError::Other(_)) => {
                Err(TimezoneError::Unavailable("request failed".to_owned()))
            }
        };
        if let Ok(found) = &outcome {
            self.store
                .put_timezone(key.clone(), found.as_ref().map(|item| item.iana.as_str()));
        }
        state.cache.insert(key, outcome.clone());
        outcome
    }
}

fn build_url(config: &TimezoneServiceConfig, at: QueryCoord) -> String {
    let endpoint = config.url.as_str();
    let lat = at.format_lat();
    let lon = at.format_lon();
    let mut url = format!("{endpoint}?lat={lat}&lng={lon}");
    if let Some(username) = &config.username {
        url.push_str("&username=");
        url.push_str(&encode_query_component(username));
    }
    url
}

fn parse_response(body: &str) -> Result<Option<String>, TimezoneError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(TimezoneError::Response("response is too long".to_owned()));
    }
    let value: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return Err(TimezoneError::Response("invalid JSON".to_owned())),
    };
    let Some(object) = value.as_object() else {
        return Err(TimezoneError::Response("not an object".to_owned()));
    };
    // GeoNames reports API/quota/authentication errors via a `status` object.
    if object.contains_key("status") {
        return Err(TimezoneError::Response(
            "timezone service returned an error".to_owned(),
        ));
    }
    let raw_id = object.get("timezoneId").or_else(|| object.get("timezone"));
    let Some(raw_id) = raw_id else {
        return Ok(None);
    };
    if raw_id.is_null() {
        return Ok(None);
    }
    let Some(text) = raw_id.as_str() else {
        return Err(TimezoneError::Response(
            "timezone identifier is not a string".to_owned(),
        ));
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !is_valid_iana(trimmed) {
        return Err(TimezoneError::Response("unknown IANA timezone".to_owned()));
    }
    Ok(Some(trimmed.to_owned()))
}

fn is_valid_iana(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_IANA_CHARS
        && !value.chars().any(char::is_control)
        && TimeZoneDatabase::bundled().get(value).is_ok()
}
