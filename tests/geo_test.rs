mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{Document, Settings};
use flagged_thumbs::pipeline::geocoder::Clock;
use flagged_thumbs::pipeline::geocoder::Geocoder;
use flagged_thumbs::pipeline::geocoder::Transport;
use flagged_thumbs::pipeline::geocoder::TransportError;
use flagged_thumbs::pipeline::geocoder::MAX_REQUESTS;
use flagged_thumbs::pipeline::geocoder::MAX_RESPONSE_BYTES;
use flagged_thumbs::stages::countryflag::CountryFlag;
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ports::PlaceError;
use flagged_thumbs::stages::ports::PlaceService;
use flagged_thumbs::stages::ports::QueryCoord;
use flagged_thumbs::stages::ports::ServicePlace;
use flagged_thumbs::stages::ports::Stage;
use flagged_thumbs::stages::ports::StageContext;
use flagged_thumbs::stages::reversegeo::ReverseGeo;
use serde::Serialize;
use std::collections::VecDeque;
use std::fs;
use std::io::ErrorKind;
use std::net::TcpListener;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tempfile::tempdir;

#[derive(Debug, Clone)]
enum Reply {
    Body(String),
    Status(u16),
    Other(String),
}

impl Reply {
    fn into_result(self) -> Result<String, TransportError> {
        match self {
            Reply::Body(body) => Ok(body),
            Reply::Status(code) => Err(TransportError::Status(code)),
            Reply::Other(message) => Err(TransportError::other(message)),
        }
    }
}

#[derive(Debug, Default)]
struct FakeShared {
    now: Duration,
    sleeps: Vec<Duration>,
    calls: Vec<(String, Duration)>,
}

#[derive(Serialize)]
struct OldRecord {
    schema_version: u32,
    location: OldLocation,
}

#[derive(Serialize)]
struct OldLocation {
    status: &'static str,
    latitude: f64,
    longitude: f64,
    place: OldPlace,
}

#[derive(Serialize)]
struct OldPlace {
    status: &'static str,
    source: &'static str,
    attribution: &'static str,
    license: &'static str,
    country_code: &'static str,
    country: &'static str,
    city: &'static str,
}

struct FakeClock {
    shared: Arc<Mutex<FakeShared>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        lock(&self.shared).now
    }

    fn sleep(&self, duration: Duration) {
        let mut shared = lock(&self.shared);
        shared.now += duration;
        shared.sleeps.push(duration);
    }
}

struct FakeTransport {
    shared: Arc<Mutex<FakeShared>>,
    replies: Mutex<VecDeque<Reply>>,
    default_reply: Reply,
}

impl Transport for FakeTransport {
    fn get(&self, url: &str) -> Result<String, TransportError> {
        let reply = {
            let mut shared = lock(&self.shared);
            let now = shared.now;
            shared.calls.push((url.to_owned(), now));
            let mut replies = lock(&self.replies);
            replies
                .pop_front()
                .unwrap_or_else(|| self.default_reply.clone())
        };
        reply.into_result()
    }
}

fn valid_body() -> String {
    let mut body = String::new();
    body += r#"{"address":{"country_code":"de","#;
    body += r#""country":"Germany","state":"Bavaria","#;
    body += r#""county":"Upper Bavaria","city":"Munich"}}"#;
    body
}

fn geocoder_with(
    endpoint: &str,
    replies: Vec<Reply>,
    default_reply: Reply,
) -> (Geocoder, Arc<Mutex<FakeShared>>) {
    let shared = Arc::new(Mutex::new(FakeShared::default()));
    let clock = Arc::new(FakeClock {
        shared: Arc::clone(&shared),
    });
    let transport = Arc::new(FakeTransport {
        shared: Arc::clone(&shared),
        replies: Mutex::new(VecDeque::from(replies)),
        default_reply,
    });
    let geocoder = Geocoder::with_clock(endpoint, transport, clock);
    (geocoder, shared)
}

fn far_photo(root: &std::path::Path) -> Result<std::path::PathBuf> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let metadata = TestMetadata {
        gps: Some((-40.0, -30.0)),
        ..TestMetadata::default()
    };
    let jpeg = jpeg_with_metadata(&base, &metadata)?;
    let path = root.join("photo.jpg");
    fs::write(&path, jpeg)?;
    Ok(path)
}

fn spawn_accept_one(listener: TcpListener) -> JoinHandle<bool> {
    std::thread::spawn(move || {
        let _ = listener.set_nonblocking(true);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    drop(stream);
                    return true;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return false,
            }
        }
    })
}

// core-pipeline AC-18: a nearby embedded place is used offline with all names from that place
#[test]
fn offline_place_without_service() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let metadata = TestMetadata {
        make: Some("ExampleCam".to_owned()),
        gps: Some((48.137_43, 11.575_49)),
        altitude_m: Some(519.4),
        ..TestMetadata::default()
    };
    let jpeg = jpeg_with_metadata(&base, &metadata)?;
    fs::write(root.join("photo.jpg"), jpeg)?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let value = read_json(&root.join("web/photo.jpg.json"))?;
    assert_eq!(value["location"]["status"], "found");
    let latitude = value["location"]["latitude"]
        .as_f64()
        .ok_or_else(|| anyhow!("latitude is not a number"))?;
    let longitude = value["location"]["longitude"]
        .as_f64()
        .ok_or_else(|| anyhow!("longitude is not a number"))?;
    let altitude = value["location"]["altitude_m"]
        .as_f64()
        .ok_or_else(|| anyhow!("altitude is not a number"))?;
    assert!((latitude - 48.14).abs() < 1e-9);
    assert!((longitude - 11.58).abs() < 1e-9);
    assert!((altitude - 519.0).abs() < 1e-9);
    let place = &value["location"]["place"];
    assert_eq!(place["status"], "found");
    assert_eq!(place["source"], "geonames");
    assert_eq!(place["attribution"], "GeoNames");
    assert_eq!(place["license"], "CC BY 4.0");
    assert_eq!(place["country_code"], "DE");
    assert_eq!(place["country"], "Germany");
    assert_eq!(place["region"], "Bavaria");
    assert_eq!(place["county"], "Upper Bavaria");
    assert_eq!(place["city"], "Munich");
    assert_eq!(place["local_country"], "Deutschland");
    assert_eq!(place["local_region"], "Bayern");
    assert_eq!(place["local_city"], "München");
    assert_eq!(place["local_language"], "de");
    let text = serde_json::to_string(&value)?;
    assert!(!text.contains("distance"));
    Ok(())
}

// core-pipeline AC-19: the request uses rounded coordinates and only the fixed query fields
#[test]
fn request_is_rounded_and_minimal() -> Result<()> {
    let (geocoder, shared) = geocoder_with(
        "https://example.test/reverse",
        Vec::new(),
        Reply::Body(valid_body()),
    );
    let coord = QueryCoord::new(48.137_29, 11.575_49)?;
    let place = geocoder.reverse(coord)?;
    let place = place.ok_or_else(|| anyhow!("expected a place"))?;
    assert_eq!(place.country_code.as_deref(), Some("DE"));
    assert_eq!(place.country.as_deref(), Some("Germany"));
    assert_eq!(place.region.as_deref(), Some("Bavaria"));
    assert_eq!(place.city.as_deref(), Some("Munich"));
    assert_eq!(place.county.as_deref(), Some("Upper Bavaria"));
    let shared = lock(&shared);
    assert_eq!(shared.calls.len(), 1);
    assert_eq!(
        shared.calls[0].0,
        "https://example.test/reverse?format=jsonv2&lat=48.14&lon=11.58&zoom=13&accept-language=en"
    );
    Ok(())
}

// core-pipeline AC-20: requests are spaced by one second, cached per coordinate and reused from old JSON
#[test]
fn rate_and_reuse() -> Result<()> {
    let (geocoder, shared) = geocoder_with(
        "https://example.test/reverse",
        Vec::new(),
        Reply::Body(valid_body()),
    );
    let first = QueryCoord::new(48.137, 11.575)?;
    let second = QueryCoord::new(52.52, 13.405)?;
    assert!(geocoder.reverse(first)?.is_some());
    assert!(geocoder.reverse(first)?.is_some());
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), 1);
        assert!(shared.sleeps.is_empty());
    }
    assert!(geocoder.reverse(second)?.is_some());
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), 2);
        assert_eq!(shared.sleeps, vec![Duration::from_secs(1)]);
        assert_eq!(shared.calls[0].1, Duration::ZERO);
        assert_eq!(shared.calls[1].1, Duration::from_secs(1));
    }

    let dir = tempdir()?;
    let root = dir.path();
    far_photo(root)?;
    let web = root.join("web");
    fs::create_dir_all(&web)?;
    let old = OldRecord {
        schema_version: 1,
        location: OldLocation {
            status: "found",
            latitude: -40.0,
            longitude: -30.0,
            place: OldPlace {
                status: "found",
                source: "openstreetmap",
                attribution: "© OpenStreetMap contributors",
                license: "ODbL",
                country_code: "XX",
                country: "Old Country",
                city: "Old City",
            },
        },
    };
    fs::write(web.join("photo.jpg.json"), serde_json::to_vec(&old)?)?;

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    listener.set_nonblocking(true)?;
    let url = format!("https://127.0.0.1:{port}");
    let out = run_cli(&[
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--geocoder-url".to_owned(),
        url,
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    assert!(matches!(
        listener.accept(),
        Err(ref error) if error.kind() == ErrorKind::WouldBlock
    ));
    let value = read_json(&web.join("photo.jpg.json"))?;
    assert_eq!(value["location"]["place"]["status"], "found");
    assert_eq!(value["location"]["place"]["source"], "openstreetmap");
    assert_eq!(value["location"]["place"]["country"], "Old Country");
    assert_eq!(value["location"]["place"]["city"], "Old City");
    // XX is no assigned code, so the country stays unknown although the place is known.
    assert_eq!(value["country"]["status"], "undetermined");

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let accept = spawn_accept_one(listener);
    let out = run_cli(&[
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--gps-decimals".to_owned(),
        "1".to_owned(),
        "--geocoder-url".to_owned(),
        format!("https://127.0.0.1:{port}"),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    assert!(accept.join().unwrap_or(false));
    Ok(())
}

// core-pipeline AC-21: --offline opens no network connection at all
#[test]
fn offline_opens_no_connection() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = far_photo(root)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    listener.set_nonblocking(true)?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--geocoder-url".to_owned(),
        format!("https://127.0.0.1:{port}"),
        path_arg(&photo)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    assert!(matches!(
        listener.accept(),
        Err(ref error) if error.kind() == ErrorKind::WouldBlock
    ));
    let value = read_json(&root.join("web/photo.jpg.json"))?;
    assert_eq!(value["location"]["place"]["status"], "undetermined");
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(warnings
        .iter()
        .any(|warning| warning["stage"] == "reversegeo"));
    Ok(())
}

// core-pipeline AC-22: service errors leave the place undetermined without failing the photo
#[test]
fn service_errors_leave_place_undetermined() -> Result<()> {
    let (geocoder, shared) = geocoder_with(
        "https://example.test/reverse",
        vec![Reply::Body("not json".to_owned())],
        Reply::Body("not json".to_owned()),
    );
    let coord = QueryCoord::new(-40.0, -30.0)?;
    assert!(matches!(
        geocoder.reverse(coord),
        Err(PlaceError::Response(_))
    ));
    assert!(matches!(
        geocoder.reverse(coord),
        Err(PlaceError::Response(_))
    ));
    assert_eq!(lock(&shared).calls.len(), 1);

    for (body, nothing_found) in [
        (r#"{"error":"Unable to geocode"}"#, true),
        (r#"{"error":{"code":500,"message":"broken"}}"#, false),
        ("{}", false),
    ] {
        let (geocoder, _) = geocoder_with(
            "https://example.test/reverse",
            Vec::new(),
            Reply::Body(body.to_owned()),
        );
        let result = geocoder.reverse(coord);
        assert_eq!(matches!(result, Ok(None)), nothing_found, "{body}");
        assert_eq!(result.is_err(), !nothing_found, "{body}");
    }

    let too_long = "x".repeat(MAX_RESPONSE_BYTES + 1);
    let (geocoder, _) = geocoder_with(
        "https://example.test/reverse",
        Vec::new(),
        Reply::Body(too_long),
    );
    assert!(matches!(
        geocoder.reverse(coord),
        Err(PlaceError::Response(_))
    ));
    let (geocoder, _) = geocoder_with(
        "https://example.test/reverse",
        Vec::new(),
        Reply::Status(500),
    );
    assert!(matches!(
        geocoder.reverse(coord),
        Err(PlaceError::Request(_))
    ));
    let (geocoder, _) = geocoder_with(
        "https://example.test/reverse",
        Vec::new(),
        Reply::Other("secret address and coordinates".to_owned()),
    );
    let error = geocoder.reverse(coord);
    let error = error.err();
    let error = error.ok_or_else(|| anyhow!("expected an error"))?;
    assert!(matches!(error, PlaceError::Unavailable(_)));
    assert!(!error.to_string().contains("secret"));

    let dir = tempdir()?;
    let root = dir.path();
    far_photo(root)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let accept = spawn_accept_one(listener);
    let out = run_cli(&[
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--geocoder-url".to_owned(),
        format!("https://127.0.0.1:{port}"),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    assert!(accept.join().unwrap_or(false), "no connection arrived");
    let value = read_json(&root.join("web/photo.jpg.json"))?;
    assert_eq!(value["location"]["place"]["status"], "undetermined");
    assert_eq!(value["location"]["status"], "found");
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(warnings
        .iter()
        .any(|warning| warning["stage"] == "reversegeo"));
    Ok(())
}

// core-pipeline AC-29: after HTTP 403/429 or 500 requests no further requests are sent
#[test]
fn stops_after_block_or_limit() -> Result<()> {
    for status in [403u16, 429] {
        let (geocoder, shared) = geocoder_with(
            "https://example.test/reverse",
            Vec::new(),
            Reply::Status(status),
        );
        let first = geocoder.reverse(QueryCoord::new(-40.0, -30.0)?);
        let second = geocoder.reverse(QueryCoord::new(-41.0, -31.0)?);
        assert!(matches!(first, Err(PlaceError::Blocked(_))));
        assert!(matches!(second, Err(PlaceError::Blocked(_))));
        assert_eq!(lock(&shared).calls.len(), 1);
    }

    let (geocoder, shared) = geocoder_with(
        "https://example.test/reverse",
        Vec::new(),
        Reply::Body(valid_body()),
    );
    for index in 0..MAX_REQUESTS {
        let latitude = -80.0 + index as f64 * 0.1;
        let result = geocoder.reverse(QueryCoord::new(latitude, 0.5)?);
        assert!(result.is_ok(), "request {index} failed: {result:?}");
    }
    let over = geocoder.reverse(QueryCoord::new(10.0, 10.0)?);
    assert!(matches!(over, Err(PlaceError::LimitReached)));
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), MAX_REQUESTS);
        assert_eq!(shared.sleeps.len(), MAX_REQUESTS - 1);
    }
    let cached = geocoder.reverse(QueryCoord::new(-80.0, 0.5)?)?;
    assert!(cached.is_some());
    assert_eq!(lock(&shared).calls.len(), MAX_REQUESTS);
    Ok(())
}

struct FixedPlace;

impl PlaceService for FixedPlace {
    fn reverse(&self, _at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError> {
        Ok(Some(ServicePlace {
            country_code: Some("DE".to_owned()),
            country: Some("Germany".to_owned()),
            region: Some("Bavaria".to_owned()),
            city: Some("Munich".to_owned()),
            county: Some("Upper Bavaria".to_owned()),
            ..ServicePlace::default()
        }))
    }
}

// core-pipeline AC-30: JSON names source, attribution and licence for service places
#[test]
fn attribution_in_json() -> Result<()> {
    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let metadata = TestMetadata {
        gps: Some((-40.0, -30.0)),
        ..TestMetadata::default()
    };
    let jpeg = jpeg_with_metadata(&base, &metadata)?;
    let mut doc = Document::new("photo.jpg".to_owned(), jpeg, None, settings.clone());
    let service = FixedPlace;
    let context = StageContext {
        settings: &settings,
        places: Some(&service),
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    Metadata.run(&mut doc, &context)?;
    ImageConvert.run(&mut doc, &context)?;
    ReverseGeo.run(&mut doc, &context)?;
    CountryFlag.run(&mut doc, &context)?;
    let record = doc.photo_record(jiff::Timestamp::now())?;
    let value = serde_json::to_value(&record)?;
    let place = &value["location"]["place"];
    assert_eq!(place["status"], "found");
    assert_eq!(place["source"], "openstreetmap");
    assert_eq!(place["attribution"], "© OpenStreetMap contributors");
    assert_eq!(place["license"], "ODbL");
    assert_eq!(place["country_code"], "DE");
    assert_eq!(place["city"], "Munich");
    assert_eq!(value["country"]["flag_emoji"], "🇩🇪");
    Ok(())
}
