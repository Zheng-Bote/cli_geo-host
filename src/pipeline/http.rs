use crate::model::default_user_agent;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use thiserror::Error;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

/// Maximum response body size (1 MiB).
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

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
    user_agent: String,
}

impl HttpTransport {
    /// Creates the HTTPS-only client with platform certificates and the default User-Agent.
    pub fn new() -> Self {
        Self::with_user_agent(&default_user_agent())
    }

    /// Creates the HTTPS-only client with platform certificates and a custom User-Agent.
    pub fn with_user_agent(user_agent: &str) -> Self {
        let agent = Agent::config_builder()
            .https_only(true)
            .max_redirects(3)
            .timeout_global(Some(Duration::from_secs(5)))
            .user_agent(user_agent)
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::Rustls)
                    .root_certs(RootCerts::PlatformVerifier)
                    .unversioned_rustls_crypto_provider(Arc::new(crypto_provider()))
                    .build(),
            )
            .build()
            .new_agent();
        Self {
            agent,
            user_agent: user_agent.to_owned(),
        }
    }

    /// Configured `User-Agent` header value sent by this transport.
    pub fn user_agent(&self) -> &str {
        &self.user_agent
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

/// JSON HTTP transport for local/configured VLM servers (oMLX / Ollama, ADR 0015).
pub trait VlmTransport: Send + Sync {
    /// Performs a GET request and returns the response body as UTF-8 text.
    fn get_json(&self, url: &str, bearer: Option<&str>) -> Result<String, TransportError>;
    /// Performs a POST request with a JSON body and returns the response body as UTF-8 text.
    fn post_json(
        &self,
        url: &str,
        body: &str,
        bearer: Option<&str>,
    ) -> Result<String, TransportError>;
}

impl<T: VlmTransport + ?Sized> VlmTransport for Arc<T> {
    fn get_json(&self, url: &str, bearer: Option<&str>) -> Result<String, TransportError> {
        self.as_ref().get_json(url, bearer)
    }

    fn post_json(
        &self,
        url: &str,
        body: &str,
        bearer: Option<&str>,
    ) -> Result<String, TransportError> {
        self.as_ref().post_json(url, body, bearer)
    }
}

/// `ureq`-backed VLM transport supporting loopback HTTP and remote HTTPS (ADR 0015).
pub struct HttpVlmTransport {
    agent: Agent,
}

impl HttpVlmTransport {
    /// Builds a VLM transport with the given timeout; `https_only` is disabled only for verified
    /// loopback URLs.
    pub fn new(timeout_seconds: u64, allow_loopback_http: bool, user_agent: &str) -> Self {
        let agent = Agent::config_builder()
            .https_only(!allow_loopback_http)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(timeout_seconds)))
            .user_agent(user_agent)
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

impl VlmTransport for HttpVlmTransport {
    fn get_json(&self, url: &str, bearer: Option<&str>) -> Result<String, TransportError> {
        let mut req = self.agent.get(url);
        if let Some(token) = bearer {
            req = req.header("Authorization", &format!("Bearer {token}"));
        }
        let mut response = match req.call() {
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

    fn post_json(
        &self,
        url: &str,
        body: &str,
        bearer: Option<&str>,
    ) -> Result<String, TransportError> {
        let mut req = self
            .agent
            .post(url)
            .header("Content-Type", "application/json");
        if let Some(token) = bearer {
            req = req.header("Authorization", &format!("Bearer {token}"));
        }
        let mut response = match req.send(body) {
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

/// Percent-encodes a query parameter value according to RFC 3986 unreserved characters.
pub(crate) fn encode_query_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(*byte));
        } else {
            use std::fmt::Write;
            let _ = write!(&mut encoded, "%{byte:02X}");
        }
    }
    encoded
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
