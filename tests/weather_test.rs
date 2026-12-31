mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{Document, Settings, ThumbnailFormat};
use flagged_thumbs::pipeline::http::{Clock, Transport, TransportError, MAX_RESPONSE_BYTES};
use flagged_thumbs::pipeline::weather::{OpenMeteo, MAX_REQUESTS, MIN_REQUEST_INTERVAL};
use flagged_thumbs::pipeline::{run_with, PhotoOutcome, Services};
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ports::{
    QueryCoord, Stage, StageContext, UtcHour, Weather, WeatherError, WeatherService,
};
use flagged_thumbs::stages::timeline::Timeline;
use flagged_thumbs::stages::weather_enrich::WeatherEnrich;
use jiff::civil::Date;
use jiff::Timestamp;
use serde_json::Value;
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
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

type Fallback = Box<dyn Fn(&str) -> Reply + Send + Sync>;

struct FakeTransport {
    shared: Arc<Mutex<FakeShared>>,
    replies: Mutex<VecDeque<Reply>>,
    fallback: Fallback,
}

impl Transport for FakeTransport {
    fn get(&self, url: &str) -> Result<String, TransportError> {
        let reply = {
            let mut shared = lock(&self.shared);
            let now = shared.now;
            shared.calls.push((url.to_owned(), now));
            let mut replies = lock(&self.replies);
            match replies.pop_front() {
                Some(reply) => reply,
                None => (self.fallback)(url),
            }
        };
        reply.into_result()
    }
}

fn open_meteo_with(
    replies: Vec<Reply>,
    fallback: impl Fn(&str) -> Reply + Send + Sync + 'static,
    today: Date,
) -> (OpenMeteo, Arc<Mutex<FakeShared>>) {
    let shared = Arc::new(Mutex::new(FakeShared::default()));
    let clock = Arc::new(FakeClock {
        shared: Arc::clone(&shared),
    });
    let transport = Arc::new(FakeTransport {
        shared: Arc::clone(&shared),
        replies: Mutex::new(VecDeque::from(replies)),
        fallback: Box::new(fallback),
    });
    let client = OpenMeteo::with_clock(transport, clock, move || today);
    (client, shared)
}

fn date(year: i16, month: i8, day: i8) -> Result<Date> {
    Ok(Date::new(year, month, day)?)
}

fn hour(text: &str) -> Result<UtcHour> {
    Ok(UtcHour::new(text.parse::<Timestamp>()?))
}

fn url_day(url: &str) -> String {
    url.split("start_date=")
        .nth(1)
        .and_then(|rest| rest.split('&').next())
        .unwrap_or("2026-05-02")
        .to_owned()
}

fn hourly_body(
    times: &[String],
    temperatures: &[String],
    codes: &[String],
    humidities: &[String],
    precipitations: &[String],
    day_flags: &[String],
) -> String {
    format!(
        "{{\"hourly\":{{\"time\":[{}],\"temperature_2m\":[{}],\"weather_code\":[{}],\"relative_humidity_2m\":[{}],\"precipitation\":[{}],\"is_day\":[{}]}}}}",
        times.join(","),
        temperatures.join(","),
        codes.join(","),
        humidities.join(","),
        precipitations.join(","),
        day_flags.join(","),
    )
}

fn valid_body_for_day(day: &str) -> String {
    let mut times = Vec::new();
    let mut temperatures = Vec::new();
    let mut codes = Vec::new();
    let mut humidities = Vec::new();
    let mut precipitations = Vec::new();
    let mut day_flags = Vec::new();
    for hour in 0..24u32 {
        times.push(format!("\"{day}T{hour:02}:00\""));
        temperatures.push(format!("{:.1}", 10.0 + f64::from(hour) * 0.5));
        codes.push("2".to_owned());
        humidities.push("55".to_owned());
        precipitations.push("0.0".to_owned());
        day_flags.push(if (6..18).contains(&hour) { "1" } else { "0" }.to_owned());
    }
    hourly_body(
        &times,
        &temperatures,
        &codes,
        &humidities,
        &precipitations,
        &day_flags,
    )
}

fn scalar(value: &str) -> String {
    if value.is_empty() {
        "null".to_owned()
    } else {
        value.to_owned()
    }
}

fn daily_body(
    day: &str,
    at_hour: u32,
    temperature: &str,
    code: &str,
    humidity: &str,
    precipitation: &str,
    is_day: &str,
) -> String {
    let mut times = Vec::new();
    let mut temperatures = Vec::new();
    let mut codes = Vec::new();
    let mut humidities = Vec::new();
    let mut precipitations = Vec::new();
    let mut day_flags = Vec::new();
    for hour in 0..24u32 {
        times.push(format!("\"{day}T{hour:02}:00\""));
        if hour == at_hour {
            temperatures.push(scalar(temperature));
            codes.push(scalar(code));
            humidities.push(scalar(humidity));
            precipitations.push(scalar(precipitation));
            day_flags.push(scalar(is_day));
        } else {
            temperatures.push(format!("{:.1}", 10.0 + f64::from(hour) * 0.5));
            codes.push("2".to_owned());
            humidities.push("55".to_owned());
            precipitations.push("0.0".to_owned());
            day_flags.push(if (6..18).contains(&hour) { "1" } else { "0" }.to_owned());
        }
    }
    hourly_body(
        &times,
        &temperatures,
        &codes,
        &humidities,
        &precipitations,
        &day_flags,
    )
}

fn weather_settings(weather: bool, offline: bool) -> Settings {
    Settings {
        weather,
        offline,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ..Settings::default()
    }
}

fn run_weather_stage(
    name: &str,
    metadata: Option<TestMetadata>,
    modified_at: Option<SystemTime>,
    settings: &Settings,
    service: Option<&dyn WeatherService>,
) -> Result<Value> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let bytes = match metadata {
        Some(metadata) => jpeg_with_metadata(&base, &metadata)?,
        None => strip_jpeg_metadata(&base)?,
    };
    let mut doc = Document::new(name.to_owned(), bytes, modified_at, settings.clone());
    let context = StageContext {
        settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: service,
        timezone: None,
    };
    Metadata.run(&mut doc, &context)?;
    ImageConvert.run(&mut doc, &context)?;
    Timeline.run(&mut doc, &context)?;
    WeatherEnrich.run(&mut doc, &context)?;
    let processed_at = "2026-05-04T00:00:00Z".parse::<Timestamp>()?;
    let record = doc.photo_record(processed_at)?;
    Ok(serde_json::to_value(record)?)
}

fn photo_with_metadata(root: &Path) -> Result<std::path::PathBuf> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let metadata = TestMetadata {
        gps: Some((48.137_43, 11.575_49)),
        date_time_original: Some("2026:05:03 00:30:00".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        ..TestMetadata::default()
    };
    let jpeg = jpeg_with_metadata(&base, &metadata)?;
    let path = root.join("photo.jpg");
    fs::write(&path, jpeg)?;
    Ok(path)
}

fn assert_number(actual: &Value, expected: f64) -> Result<()> {
    let number = actual
        .as_f64()
        .ok_or_else(|| anyhow!("expected a number, got {actual}"))?;
    assert!(
        (number - expected).abs() < 1e-9,
        "expected {expected}, got {number}"
    );
    Ok(())
}

fn assert_undetermined_weather(value: &Value, code: &str) -> Result<()> {
    let weather = value["weather"]
        .as_object()
        .ok_or_else(|| anyhow!("weather is not an object"))?;
    assert_eq!(weather.len(), 1);
    assert_eq!(
        weather.get("status").and_then(Value::as_str),
        Some("undetermined")
    );
    for field in [
        "hour",
        "temperature_c",
        "condition",
        "wmo_code",
        "emoji",
        "humidity_percent",
        "precipitation_mm",
        "source",
        "attribution",
        "url",
        "license",
    ] {
        assert!(
            value["weather"][field].is_null(),
            "unexpected weather field {field}: {value}"
        );
    }
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(
        warnings
            .iter()
            .any(|warning| warning["stage"] == "weather-enrich" && warning["code"] == code),
        "missing warning {code}: {value}"
    );
    Ok(())
}

// photo-insights AC-11: weather values belong to the capture hour in UTC with night emoji and unknown codes
#[test]
fn values_of_the_capture_hour() -> Result<()> {
    let settings = weather_settings(true, false);
    let metadata = TestMetadata {
        gps: Some((48.137_43, 11.575_49)),
        date_time_original: Some("2026:05:03 00:30:00".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        ..TestMetadata::default()
    };
    let body = daily_body("2026-05-02", 22, "18.44", "2", "55", "0.4", "1");
    let (client, shared) = open_meteo_with(
        Vec::new(),
        move |_| Reply::Body(body.clone()),
        date(2026, 5, 3)?,
    );
    let value = run_weather_stage(
        "photo.jpg",
        Some(metadata.clone()),
        None,
        &settings,
        Some(&client),
    )?;
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), 1);
        assert_eq!(
            shared.calls[0].0,
            "https://archive-api.open-meteo.com/v1/archive?latitude=48.14&longitude=11.58&start_date=2026-05-02&end_date=2026-05-02&timezone=GMT&hourly=temperature_2m,weather_code,relative_humidity_2m,precipitation,is_day"
        );
    }
    let weather = &value["weather"];
    assert_eq!(weather["status"], "found");
    assert_eq!(weather["hour"], "2026-05-02T22:00:00Z");
    assert_number(&weather["temperature_c"], 18.4)?;
    assert_eq!(weather["condition"], "Partly cloudy");
    assert_eq!(weather["wmo_code"], 2);
    assert_eq!(weather["emoji"], "⛅");
    assert_eq!(weather["humidity_percent"], 55);
    assert_number(&weather["precipitation_mm"], 0.4)?;
    assert_eq!(weather["source"], "open-meteo");
    assert_eq!(weather["attribution"], "Weather data by Open-Meteo.com");
    assert_eq!(weather["url"], "https://open-meteo.com/");
    assert_eq!(weather["license"], "CC BY 4.0");

    let night_body = daily_body("2026-05-02", 22, "12.0", "0", "70", "0.0", "0");
    let (night_client, _) = open_meteo_with(
        Vec::new(),
        move |_| Reply::Body(night_body.clone()),
        date(2026, 5, 3)?,
    );
    let night_value = run_weather_stage(
        "photo.jpg",
        Some(metadata.clone()),
        None,
        &settings,
        Some(&night_client),
    )?;
    assert_eq!(night_value["weather"]["condition"], "Clear sky");
    assert_eq!(night_value["weather"]["emoji"], "🌙");

    let unknown_body = daily_body("2026-05-02", 22, "9.0", "42", "80", "1.0", "1");
    let (unknown_client, _) = open_meteo_with(
        Vec::new(),
        move |_| Reply::Body(unknown_body.clone()),
        date(2026, 5, 3)?,
    );
    let unknown_value = run_weather_stage(
        "photo.jpg",
        Some(metadata),
        None,
        &settings,
        Some(&unknown_client),
    )?;
    let unknown_weather = unknown_value["weather"]
        .as_object()
        .ok_or_else(|| anyhow!("weather is not an object"))?;
    assert_eq!(
        unknown_weather.get("status").and_then(Value::as_str),
        Some("found")
    );
    assert_eq!(
        unknown_weather.get("wmo_code").and_then(Value::as_u64),
        Some(42)
    );
    assert!(!unknown_weather.contains_key("condition"));
    assert!(!unknown_weather.contains_key("emoji"));
    Ok(())
}

type ServiceResult = Result<Option<Weather>, WeatherError>;

struct CountingWeather {
    calls: AtomicUsize,
    reply: ServiceResult,
}

impl CountingWeather {
    fn new(reply: ServiceResult) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            reply,
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl WeatherService for CountingWeather {
    fn at(&self, _at: QueryCoord, _hour: UtcHour) -> ServiceResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.reply.clone()
    }
}

fn sample_weather() -> Weather {
    Weather {
        temperature_c: Some(18.4),
        wmo_code: Some(2),
        humidity_percent: Some(55),
        precipitation_mm: Some(0.0),
        is_day: Some(true),
    }
}

// photo-insights AC-12: missing requirements stay undetermined without a request
#[test]
fn undetermined_without_requirements() -> Result<()> {
    let settings = weather_settings(true, false);
    let with_time_and_offset = TestMetadata {
        gps: Some((48.137_43, 11.575_49)),
        date_time_original: Some("2026:05:03 00:30:00".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        ..TestMetadata::default()
    };
    let with_time_only = TestMetadata {
        gps: Some((48.137_43, 11.575_49)),
        date_time_original: Some("2026:05:03 00:30:00".to_owned()),
        ..TestMetadata::default()
    };
    let gps_only = TestMetadata {
        gps: Some((48.137_43, 11.575_49)),
        ..TestMetadata::default()
    };
    let no_position = TestMetadata {
        date_time_original: Some("2026:05:03 00:30:00".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        ..TestMetadata::default()
    };

    let service = CountingWeather::new(Ok(Some(sample_weather())));
    let value = run_weather_stage(
        "photo.jpg",
        Some(no_position),
        None,
        &settings,
        Some(&service),
    )?;
    assert_undetermined_weather(&value, "weather_no_position")?;
    assert_eq!(service.calls(), 0);

    let service = CountingWeather::new(Ok(Some(sample_weather())));
    let value = run_weather_stage(
        "photo.jpg",
        Some(gps_only.clone()),
        None,
        &settings,
        Some(&service),
    )?;
    assert_undetermined_weather(&value, "weather_no_capture_time")?;
    assert_eq!(service.calls(), 0);

    let service = CountingWeather::new(Ok(Some(sample_weather())));
    let value = run_weather_stage(
        "2026-05-03_003000.jpg",
        Some(gps_only.clone()),
        None,
        &settings,
        Some(&service),
    )?;
    assert_undetermined_weather(&value, "weather_no_capture_time")?;
    assert_eq!(service.calls(), 0);

    let modified = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let service = CountingWeather::new(Ok(Some(sample_weather())));
    let value = run_weather_stage(
        "photo.jpg",
        Some(gps_only.clone()),
        Some(modified),
        &settings,
        Some(&service),
    )?;
    assert_undetermined_weather(&value, "weather_no_capture_time")?;
    assert_eq!(service.calls(), 0);

    let service = CountingWeather::new(Ok(Some(sample_weather())));
    let value = run_weather_stage(
        "photo.jpg",
        Some(with_time_only.clone()),
        None,
        &settings,
        Some(&service),
    )?;
    assert_undetermined_weather(&value, "weather_no_timezone")?;
    assert_eq!(service.calls(), 0);

    let with_timezone = Settings {
        timezone: Some("UTC".to_owned()),
        ..weather_settings(true, false)
    };
    let service = CountingWeather::new(Ok(Some(sample_weather())));
    let value = run_weather_stage(
        "photo.jpg",
        Some(with_time_only),
        None,
        &with_timezone,
        Some(&service),
    )?;
    assert_eq!(value["weather"]["status"], "found");
    assert_eq!(service.calls(), 1);

    let missing_hour_body = daily_body("2026-05-02", 21, "18.4", "2", "55", "0.4", "1")
        .replace("\"2026-05-02T22:00\"", "\"2026-05-02T23:00\"");
    let (client, shared) = open_meteo_with(
        Vec::new(),
        move |_| Reply::Body(missing_hour_body.clone()),
        date(2026, 5, 3)?,
    );
    let value = run_weather_stage(
        "photo.jpg",
        Some(with_time_and_offset),
        None,
        &settings,
        Some(&client),
    )?;
    assert_undetermined_weather(&value, "weather_unavailable")?;
    assert_eq!(lock(&shared).calls.len(), 1);
    Ok(())
}

// photo-insights AC-13: a request contains only the rounded place and day
#[test]
fn request_holds_only_rounded_place_and_day() -> Result<()> {
    let (client, shared) = open_meteo_with(
        Vec::new(),
        |url| Reply::Body(valid_body_for_day(&url_day(url))),
        date(2026, 5, 3)?,
    );
    let coord = QueryCoord::new(-33.868_8, 151.209_3)?;
    let result = client.at(coord, hour("2026-05-02T22:34:56Z")?)?;
    assert!(result.is_some());
    let shared = lock(&shared);
    assert_eq!(shared.calls.len(), 1);
    let url = &shared.calls[0].0;
    assert_eq!(
        url,
        "https://archive-api.open-meteo.com/v1/archive?latitude=-33.87&longitude=151.21&start_date=2026-05-02&end_date=2026-05-02&timezone=GMT&hourly=temperature_2m,weather_code,relative_humidity_2m,precipitation,is_day"
    );
    for secret in [
        "33.8688", "151.2093", "22:34", "34:56", "photo", "IMG_", ".jpg",
    ] {
        assert!(!url.contains(secret), "URL contains {secret}: {url}");
    }
    Ok(())
}

// photo-insights AC-14: weather is disabled without the option or offline and offline wins with a hint
#[test]
fn disabled_without_option_or_offline() -> Result<()> {
    let metadata = TestMetadata {
        gps: Some((48.137_43, 11.575_49)),
        date_time_original: Some("2026:05:03 00:30:00".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        ..TestMetadata::default()
    };
    for (weather, offline) in [(false, false), (true, true)] {
        let settings = weather_settings(weather, offline);
        let service = CountingWeather::new(Ok(Some(sample_weather())));
        let value = run_weather_stage(
            "photo.jpg",
            Some(metadata.clone()),
            None,
            &settings,
            Some(&service),
        )?;
        assert_eq!(value["weather"], serde_json::json!({"status": "disabled"}));
        let warnings = value["warnings"]
            .as_array()
            .ok_or_else(|| anyhow!("warnings is not an array"))?;
        assert!(!warnings
            .iter()
            .any(|warning| warning["stage"] == "weather-enrich"));
        assert_eq!(service.calls(), 0);
    }

    for (weather, offline) in [(false, false), (false, true), (true, true)] {
        let dir = tempdir()?;
        let root = dir.path();
        copy_fixture("formats/apollo11.png", &root.join("photo.png"))?;
        let settings = weather_settings(weather, offline);
        let service = CountingWeather::new(Ok(Some(sample_weather())));
        let services = Services {
            text: &NO_TEXT,
            faces: &NO_FACES,
            tagger: &NO_TAGS,
            weather: Some(&service),
            timezone: None,
            description: None,
        };
        let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
        assert_eq!(report.processed, 1);
        assert_eq!(service.calls(), 0);
        let value = read_json(&root.join("web/photo.png.json"))?;
        assert_eq!(value["weather"], serde_json::json!({"status": "disabled"}));
    }

    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("photo.png"))?;
    let out = run_cli(&[
        "--weather".to_owned(),
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let stderr = stderr_text(&out);
    assert_eq!(
        stderr
            .matches("--offline takes precedence over --weather")
            .count(),
        1,
        "{stderr}"
    );
    let value = read_json(&root.join("web/photo.png.json"))?;
    assert_eq!(value["weather"], serde_json::json!({"status": "disabled"}));
    Ok(())
}

// photo-insights AC-15: cache, rate, limits, date range and reuse from old JSON
#[test]
fn one_request_per_place_and_day_and_limits() -> Result<()> {
    let today = date(2026, 5, 3)?;
    let (client, shared) = open_meteo_with(
        Vec::new(),
        |url| Reply::Body(valid_body_for_day(&url_day(url))),
        today,
    );
    let coord = QueryCoord::new(48.137, 11.575)?;
    assert!(client.at(coord, hour("2026-05-02T22:00:00Z")?)?.is_some());
    assert!(client.at(coord, hour("2026-05-02T05:00:00Z")?)?.is_some());
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), 1);
        assert!(shared.sleeps.is_empty());
    }
    assert!(client.at(coord, hour("2026-05-01T22:00:00Z")?)?.is_some());
    let other_coord = QueryCoord::new(52.52, 13.405)?;
    assert!(client
        .at(other_coord, hour("2026-05-02T22:00:00Z")?)?
        .is_some());
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), 3);
        assert_eq!(
            shared.sleeps,
            vec![MIN_REQUEST_INTERVAL, MIN_REQUEST_INTERVAL]
        );
        assert_eq!(shared.calls[0].1, Duration::ZERO);
        assert_eq!(shared.calls[1].1, MIN_REQUEST_INTERVAL);
        assert_eq!(shared.calls[2].1, MIN_REQUEST_INTERVAL * 2);
    }

    let (limited, limited_shared) = open_meteo_with(
        Vec::new(),
        |url| Reply::Body(valid_body_for_day(&url_day(url))),
        today,
    );
    let limit_hour = hour("2026-05-02T12:00:00Z")?;
    for index in 0..MAX_REQUESTS {
        let latitude = -80.0 + index as f64 * 0.08;
        let coord = QueryCoord::new(latitude, 0.5)?;
        let result = limited.at(coord, limit_hour.clone());
        assert!(result.is_ok(), "request {index} failed: {result:?}");
    }
    let over = limited.at(QueryCoord::new(10.0, 10.0)?, limit_hour);
    assert!(matches!(over, Err(WeatherError::LimitReached)));
    {
        let shared = lock(&limited_shared);
        assert_eq!(shared.calls.len(), MAX_REQUESTS);
        assert_eq!(shared.sleeps.len(), MAX_REQUESTS - 1);
    }

    for status in [403u16, 429] {
        let (blocked, blocked_shared) = open_meteo_with(
            vec![Reply::Status(status)],
            move |_| Reply::Status(status),
            today,
        );
        let first = blocked.at(coord, hour("2026-05-02T22:00:00Z")?);
        assert!(matches!(first, Err(WeatherError::Blocked(_))));
        let second = blocked.at(other_coord, hour("2026-05-02T22:00:00Z")?);
        assert!(matches!(second, Err(WeatherError::Blocked(_))));
        assert_eq!(lock(&blocked_shared).calls.len(), 1);
    }

    let (ranged, ranged_shared) = open_meteo_with(
        Vec::new(),
        |url| Reply::Body(valid_body_for_day(&url_day(url))),
        today,
    );
    let before = ranged.at(coord, hour("1939-12-31T23:00:00Z")?);
    assert!(matches!(before, Err(WeatherError::OutOfRange)));
    assert_eq!(lock(&ranged_shared).calls.len(), 0);
    let first_day = ranged.at(coord, hour("1940-01-01T00:00:00Z")?);
    assert!(first_day.is_ok());
    let current = ranged.at(coord, hour("2026-05-03T00:00:00Z")?);
    assert!(matches!(current, Err(WeatherError::OutOfRange)));
    assert_eq!(lock(&ranged_shared).calls.len(), 1);
    let yesterday = ranged.at(coord, hour("2026-05-02T23:00:00Z")?);
    assert!(yesterday.is_ok());
    assert_eq!(lock(&ranged_shared).calls.len(), 2);

    let dir = tempdir()?;
    let root = dir.path();
    photo_with_metadata(root)?;
    let settings = weather_settings(true, false);
    let cold = CountingWeather::new(Ok(Some(Weather {
        temperature_c: Some(18.4),
        wmo_code: Some(2),
        humidity_percent: Some(55),
        precipitation_mm: Some(0.4),
        is_day: Some(true),
    })));
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&cold),
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);
    assert_eq!(cold.calls(), 1);
    let json_path = root.join("web/photo.jpg.json");
    let baseline = read_json(&json_path)?;
    assert_eq!(baseline["weather"]["status"], "found");
    assert_eq!(baseline["weather"]["hour"], "2026-05-02T22:00:00Z");
    assert_number(&baseline["weather"]["temperature_c"], 18.4)?;
    assert_eq!(baseline["weather"]["condition"], "Partly cloudy");
    assert_eq!(baseline["weather"]["emoji"], "⛅");
    assert_eq!(baseline["weather"]["source"], "open-meteo");
    assert_eq!(
        baseline["weather"]["attribution"],
        "Weather data by Open-Meteo.com"
    );
    assert_eq!(baseline["weather"]["url"], "https://open-meteo.com/");
    assert_eq!(baseline["weather"]["license"], "CC BY 4.0");

    let warm_service = || {
        CountingWeather::new(Ok(Some(Weather {
            temperature_c: Some(21.0),
            wmo_code: Some(3),
            humidity_percent: Some(60),
            precipitation_mm: Some(1.5),
            is_day: Some(true),
        })))
    };

    let mut tampered_text = baseline.clone();
    tampered_text["weather"]["condition"] = Value::from("Wrong text");
    tampered_text["weather"]["emoji"] = Value::from("X");
    tampered_text["weather"]["attribution"] = Value::from("evil");
    tampered_text["weather"]["url"] = Value::from("evil");
    tampered_text["weather"]["license"] = Value::from("evil");
    fs::write(&json_path, serde_json::to_vec(&tampered_text)?)?;
    let warm = warm_service();
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&warm),
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(warm.calls(), 0);
    let reused = read_json(&json_path)?;
    assert_number(&reused["weather"]["temperature_c"], 18.4)?;
    assert_eq!(reused["weather"]["condition"], "Partly cloudy");
    assert_eq!(reused["weather"]["emoji"], "⛅");
    assert_eq!(
        reused["weather"]["attribution"],
        "Weather data by Open-Meteo.com"
    );
    assert_eq!(reused["weather"]["url"], "https://open-meteo.com/");
    assert_eq!(reused["weather"]["license"], "CC BY 4.0");

    // A clear night stays a night when its weather is reused.
    fs::remove_file(&json_path)?;
    let night = CountingWeather::new(Ok(Some(Weather {
        temperature_c: Some(9.0),
        wmo_code: Some(0),
        humidity_percent: Some(70),
        precipitation_mm: Some(0.0),
        is_day: Some(false),
    })));
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&night),
        timezone: None,
        description: None,
    };
    run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    let first = read_json(&json_path)?;
    run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    let second = read_json(&json_path)?;
    assert_eq!(night.calls(), 1);
    assert_eq!(first["weather"]["emoji"], "🌙");
    assert_eq!(first["weather"], second["weather"]);

    let mut wrong_hour = baseline.clone();
    wrong_hour["weather"]["hour"] = Value::from("2026-05-02T21:00:00Z");
    fs::write(&json_path, serde_json::to_vec(&wrong_hour)?)?;
    let warm = warm_service();
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&warm),
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(warm.calls(), 1);
    let refreshed = read_json(&json_path)?;
    assert_number(&refreshed["weather"]["temperature_c"], 21.0)?;

    let mut wrong_place = baseline.clone();
    wrong_place["location"]["latitude"] = Value::from(-40.0);
    wrong_place["location"]["longitude"] = Value::from(-30.0);
    fs::write(&json_path, serde_json::to_vec(&wrong_place)?)?;
    let warm = warm_service();
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&warm),
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(warm.calls(), 1);
    let refreshed = read_json(&json_path)?;
    assert_number(&refreshed["weather"]["temperature_c"], 21.0)?;

    let mut out_of_bounds = baseline.clone();
    out_of_bounds["weather"]["temperature_c"] = Value::from(999.0);
    out_of_bounds["weather"]["wmo_code"] = Value::from(200);
    out_of_bounds["weather"]["humidity_percent"] = Value::from(300);
    out_of_bounds["weather"]["precipitation_mm"] = Value::from(-5.0);
    fs::write(&json_path, serde_json::to_vec(&out_of_bounds)?)?;
    let warm = warm_service();
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&warm),
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(warm.calls(), 1);
    let refreshed = read_json(&json_path)?;
    assert_number(&refreshed["weather"]["temperature_c"], 21.0)?;
    Ok(())
}

struct ScriptedWeather {
    result: ServiceResult,
}

impl WeatherService for ScriptedWeather {
    fn at(&self, _at: QueryCoord, _hour: UtcHour) -> ServiceResult {
        self.result.clone()
    }
}

fn raw_outcome(reply: Reply, today: Date) -> Result<ServiceResult> {
    let (client, _) = open_meteo_with(Vec::new(), move |_| reply.clone(), today);
    let coord = QueryCoord::new(48.14, 11.58)?;
    Ok(client.at(coord, hour("2026-05-02T22:00:00Z")?))
}

// photo-insights AC-16: bad answers only warn and never fail the photo
#[test]
fn bad_answers_only_warn() -> Result<()> {
    let today = date(2026, 5, 3)?;
    let too_long = "x".repeat(MAX_RESPONSE_BYTES + 1);
    let raw_cases = [
        ("http 500", Reply::Status(500)),
        (
            "timeout",
            Reply::Other("timeout at secret host 48.14 11.58".to_owned()),
        ),
        ("no json", Reply::Body("not json".to_owned())),
        (
            "wrong types",
            Reply::Body(r#"{"hourly":{"time":"not a list"}}"#.to_owned()),
        ),
        ("too long", Reply::Body(too_long)),
        (
            "implausible",
            Reply::Body(daily_body(
                "2026-05-02",
                22,
                "100.0",
                "200",
                "150",
                "-1.0",
                "2",
            )),
        ),
    ];
    let mut outcomes = Vec::new();
    for (label, reply) in raw_cases {
        let outcome = raw_outcome(reply, today)?;
        match label {
            "http 500" => assert!(matches!(&outcome, Err(WeatherError::Request(_)))),
            "timeout" => {
                assert!(matches!(&outcome, Err(WeatherError::Unavailable(_))));
                if let Err(error) = &outcome {
                    let text = error.to_string();
                    assert!(!text.contains("secret"), "{text}");
                    assert!(!text.contains("48.14"), "{text}");
                    assert!(!text.contains("11.58"), "{text}");
                }
            }
            "no json" | "wrong types" | "too long" => {
                assert!(
                    matches!(&outcome, Err(WeatherError::Response(_))),
                    "{label}"
                );
            }
            "implausible" => assert!(matches!(&outcome, Ok(None))),
            _ => return Err(anyhow!("unexpected case {label}")),
        }
        outcomes.push((label, outcome));
    }

    let partial = raw_outcome(
        Reply::Body(daily_body(
            "2026-05-02",
            22,
            "100.0",
            "2",
            "150",
            "-1.0",
            "1",
        )),
        today,
    )?;
    match partial {
        Ok(Some(weather)) => {
            assert!(weather.temperature_c.is_none());
            assert_eq!(weather.wmo_code, Some(2));
            assert!(weather.humidity_percent.is_none());
            assert!(weather.precipitation_mm.is_none());
            assert_eq!(weather.is_day, Some(true));
        }
        other => return Err(anyhow!("unexpected partial outcome: {other:?}")),
    }

    let settings = weather_settings(true, false);
    for (label, outcome) in outcomes {
        let dir = tempdir()?;
        let root = dir.path();
        photo_with_metadata(root)?;
        let service = ScriptedWeather {
            result: outcome.clone(),
        };
        let services = Services {
            text: &NO_TEXT,
            faces: &NO_FACES,
            tagger: &NO_TAGS,
            weather: Some(&service),
            timezone: None,
            description: None,
        };
        let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
        assert_eq!(report.processed, 1, "{label}");
        assert_eq!(report.failed, 0, "{label}");
        let value = read_json(&root.join("web/photo.jpg.json"))?;
        assert_eq!(value["weather"]["status"], "undetermined", "{label}");
        let warnings = value["warnings"]
            .as_array()
            .ok_or_else(|| anyhow!("{label}: warnings is not an array"))?;
        let warning = warnings
            .iter()
            .find(|warning| {
                warning["stage"] == "weather-enrich" && warning["code"] == "weather_unavailable"
            })
            .ok_or_else(|| anyhow!("{label}: missing weather warning"))?;
        let message = warning["message"]
            .as_str()
            .ok_or_else(|| anyhow!("{label}: warning message is not a string"))?;
        for secret in [
            "48.14",
            "11.58",
            "open-meteo",
            "archive-api",
            "2026-05-02",
            "photo.jpg",
            "secret",
        ] {
            assert!(
                !message.contains(secret),
                "{label}: warning contains {secret}: {message}"
            );
        }
        let items = value["thumbnails"]["items"]
            .as_array()
            .ok_or_else(|| anyhow!("{label}: thumbnails.items is not an array"))?;
        assert!(!items.is_empty(), "{label}: no thumbnails");
        for item in items {
            let file = item["file"]
                .as_str()
                .ok_or_else(|| anyhow!("{label}: thumbnail file is not a string"))?;
            assert!(
                root.join("web").join(file).is_file(),
                "{label}: thumbnail {file} is missing"
            );
        }
    }
    Ok(())
}

// photo-insights AC-15: distance and stop also hold when many threads ask at once
#[test]
fn limits_hold_for_many_threads() -> Result<()> {
    let today = date(2026, 5, 3)?;
    let at = hour("2026-05-02T12:00:00Z")?;
    let ask_all = |client: &OpenMeteo| {
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let at = &at;
                scope.spawn(move || {
                    for step in 0..5 {
                        if let Ok(coord) = QueryCoord::new(f64::from(thread), f64::from(step)) {
                            let _ = client.at(coord, at.clone());
                        }
                    }
                });
            }
        });
    };

    let (client, shared) = open_meteo_with(
        Vec::new(),
        |url| Reply::Body(valid_body_for_day(&url_day(url))),
        today,
    );
    ask_all(&client);
    let calls = lock(&shared).calls.clone();
    assert_eq!(calls.len(), 40);
    for pair in calls.windows(2) {
        assert!(pair[1].1 >= pair[0].1 + MIN_REQUEST_INTERVAL);
    }

    let (blocked, shared) = open_meteo_with(Vec::new(), |_| Reply::Status(429), today);
    ask_all(&blocked);
    assert_eq!(lock(&shared).calls.len(), 1);
    Ok(())
}

// avif-cache-cli-ux AC-2: OpenMeteo persists day responses and daily UTC quota in ServiceStateStore across runs
#[test]
fn persistent_weather_cache_and_daily_quota_across_runs() -> Result<()> {
    use flagged_thumbs::model::WeatherConfig;
    use flagged_thumbs::pipeline::state::ServiceStateStore;

    let dir = tempdir()?;
    let state_path = dir.path().join("cache.json");
    let today = date(2026, 5, 3)?;

    // Run 1: fetch one day with daily_limit = 1, persist state to disk.
    let (store1, notice1) = ServiceStateStore::open(state_path.clone(), "2026-05-03");
    assert!(notice1.is_none());
    let store1 = Arc::new(store1);
    let shared1 = Arc::new(Mutex::new(FakeShared::default()));
    let cfg = WeatherConfig {
        enabled: true,
        daily_limit: 1,
        delay_ms: 250,
    };
    let client1 = OpenMeteo::with_config(
        cfg.clone(),
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared1),
            replies: Mutex::new(VecDeque::new()),
            fallback: Box::new(|url| Reply::Body(valid_body_for_day(&url_day(url)))),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared1),
        }),
        Arc::clone(&store1),
        move || today,
    );
    let munich = QueryCoord::new(48.137, 11.575)?;
    let w1 = client1.at(munich, hour("2026-05-02T14:00:00Z")?)?;
    assert!(w1.is_some());
    assert_eq!(lock(&shared1).calls.len(), 1);
    assert_eq!(store1.quota_used("open_meteo"), 1);
    store1.save().map_err(|err| anyhow!("{err}"))?;

    // Verify persisted state file contains rounded key only and schema_version 1.
    let state_json: Value = serde_json::from_slice(&fs::read(&state_path)?)?;
    assert_eq!(state_json["schema_version"], 1);
    assert!(state_json["weather"]["48.14,11.58:2026-05-02"].is_object());
    assert_eq!(state_json["quotas"]["open_meteo"]["count"], 1);

    // Run 2 (new process/store on the same UTC day):
    // - Same place & day (even different hour!) hits persistent cache with 0 HTTP calls.
    // - Different day hits persisted daily quota (1/1) without any HTTP call.
    let (store2, notice2) = ServiceStateStore::open(state_path.clone(), "2026-05-03");
    assert!(notice2.is_none());
    let store2 = Arc::new(store2);
    let shared2 = Arc::new(Mutex::new(FakeShared::default()));
    let client2 = OpenMeteo::with_config(
        cfg,
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared2),
            replies: Mutex::new(VecDeque::new()),
            fallback: Box::new(|_| Reply::Other("must not hit network".to_owned())),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared2),
        }),
        Arc::clone(&store2),
        move || today,
    );
    let cached_other_hour = client2.at(munich, hour("2026-05-02T08:00:00Z")?)?;
    assert!(cached_other_hour.is_some());
    assert_eq!(lock(&shared2).calls.len(), 0);

    let uncached_day = client2.at(munich, hour("2026-05-01T08:00:00Z")?);
    assert!(matches!(uncached_day, Err(WeatherError::LimitReached)));
    assert_eq!(lock(&shared2).calls.len(), 0);

    // Backward compatibility: loading an older schema v1 state file without `weather` key succeeds.
    let old_path = dir.path().join("old-v1.json");
    fs::write(
        &old_path,
        b"{\"schema_version\":1,\"quotas\":{},\"places\":{},\"timezones\":{}}\n",
    )?;
    let (old_store, old_notice) = ServiceStateStore::open(old_path, "2026-05-03");
    assert!(old_notice.is_none());
    assert!(old_store
        .get_weather_day("48.14,11.58:2026-05-02")
        .is_none());
    Ok(())
}
