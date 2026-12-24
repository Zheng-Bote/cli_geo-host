use crate::stages::ports::{PlaceError, PlaceService, QueryCoord, ServicePlace};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use thiserror::Error;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

/// Minimum time between the end of one request and the start of the next.
pub const MIN_REQUEST_INTERVAL: Duration = Duration::from_secs(1);
/// Maximum number of HTTP requests per run.
pub const MAX_REQUESTS: usize = 500;
/// Maximum response body size (1 MiB).
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_NAME_CHARS: usize = 200;

/// Failure of one HTTP transport call.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TransportError {
    /// The server answered with an HTTP status code.
    #[error("HTTP status {0}")]
    Status(u16),
    /// Any other transport failure.
    #[error("{0}")]
    Other(String),
}

impl TransportError {
    /// Creates a non-status transport error.
    pub fn other(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }
}

/// HTTP access behind a replaceable interface.
pub trait Transport: Send + Sync {
    /// Performs a GET request and returns the response body as text.
    fn get(&self, url: &str) -> Result<String, TransportError>;
}

impl<T: Transport + ?Sized> Transport for Arc<T> {
    fn get(&self, url: &str) -> Result<String, TransportError> {
        self.as_ref().get(url)
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn get(&self, url: &str) -> Result<String, TransportError> {
        self.as_ref().get(url)
    }
}

/// HTTPS transport with the fixed client settings from ADR 0003.
pub struct HttpTransport {
    agent: Agent,
}

impl HttpTransport {
    /// Creates the HTTPS-only client with platform certificates.
    pub fn new() -> Self {
        let agent = Agent::config_builder()
            .https_only(true)
            .max_redirects(3)
            .timeout_global(Some(Duration::from_secs(5)))
            .user_agent(concat!("flagged_thumbs/", env!("CARGO_PKG_VERSION")))
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::Rustls)
                    .root_certs(RootCerts::PlatformVerifier)
                    .unversioned_rustls_crypto_provider(Arc::new(crypto_provider()))
                    .build(),
            )
            .build()
            .new_agent();
        Self { agent }
    }
}

#[expect(
    deprecated,
    reason = "ADR 0003 allows only ring; the missing post-quantum algorithms are acceptable for \
              rounded coordinates"
)]
fn crypto_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for HttpTransport {
    fn get(&self, url: &str) -> Result<String, TransportError> {
        let call = self.agent.get(url).call();
        let mut response = match call {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(code)) => return Err(TransportError::Status(code)),
            Err(_) => return Err(TransportError::Other("request failed".to_owned())),
        };
        response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES as u64)
            .read_to_string()
            .map_err(|_| TransportError::Other("response unreadable".to_owned()))
    }
}

/// Monotonic time source and sleep function.
pub trait Clock: Send + Sync {
    /// Monotonic time since the clock was created.
    fn now(&self) -> Duration;
    /// Waits for the given duration.
    fn sleep(&self, duration: Duration);
}

impl<C: Clock + ?Sized> Clock for Arc<C> {
    fn now(&self) -> Duration {
        self.as_ref().now()
    }

    fn sleep(&self, duration: Duration) {
        self.as_ref().sleep(duration);
    }
}

impl<C: Clock + ?Sized> Clock for Box<C> {
    fn now(&self) -> Duration {
        self.as_ref().now()
    }

    fn sleep(&self, duration: Duration) {
        self.as_ref().sleep(duration);
    }
}

/// Clock backed by the system monotonic clock.
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    /// Creates a clock starting at the current instant.
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.start.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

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
