mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{
    Document, Settings, StageId, Status, TimePrecision, TimezoneServiceConfig, WeatherStatus,
    SCHEMA_VERSION,
};
use flagged_thumbs::pipeline::http::{Clock, Transport, TransportError};
use flagged_thumbs::pipeline::state::ServiceStateStore;
use flagged_thumbs::pipeline::timezone::TimezoneClient;
use flagged_thumbs::pipeline::{run_with, PhotoOutcome, Services, STAGE_ORDER};
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ports::{
    QueryCoord, Stage, StageContext, TimezoneError, TimezoneLookup, TimezoneService, UtcHour,
    Weather, WeatherError, WeatherService,
};
use flagged_thumbs::stages::reversegeo::ReverseGeo;
use flagged_thumbs::stages::timeline::Timeline;
use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tempfile::tempdir;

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

struct FakeTransport {
    shared: Arc<Mutex<FakeShared>>,
    replies: Mutex<VecDeque<Result<String, TransportError>>>,
    default_reply: Result<String, TransportError>,
}

impl Transport for FakeTransport {
    fn get(&self, url: &str) -> Result<String, TransportError> {
        let mut shared = lock(&self.shared);
        let now = shared.now;
        shared.calls.push((url.to_owned(), now));
        drop(shared);
        let mut replies = lock(&self.replies);
        replies
            .pop_front()
            .unwrap_or_else(|| self.default_reply.clone())
    }
}

fn tz_client_with(
    config: TimezoneServiceConfig,
    replies: Vec<Result<String, TransportError>>,
    default_reply: Result<String, TransportError>,
    store: Arc<ServiceStateStore>,
) -> (TimezoneClient, Arc<Mutex<FakeShared>>) {
    let shared = Arc::new(Mutex::new(FakeShared::default()));
    let clock = Arc::new(FakeClock {
        shared: Arc::clone(&shared),
    });
    let transport = Arc::new(FakeTransport {
        shared: Arc::clone(&shared),
        replies: Mutex::new(VecDeque::from(replies)),
        default_reply,
    });
    let client = TimezoneClient::with_clock(config, transport, clock, store);
    (client, shared)
}

fn run_timeline_with(
    metadata: TestMetadata,
    settings: Settings,
    tz: Option<&dyn TimezoneService>,
) -> Result<Document> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let jpeg = jpeg_with_metadata(&base, &metadata)?;
    let mut doc = Document::new("photo.jpg".to_owned(), jpeg, None, settings.clone());
    let ctx = StageContext {
        settings: &settings,
        places: None,
        timezone: tz,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };
    Metadata.run(&mut doc, &ctx)?;
    Timeline.run(&mut doc, &ctx)?;
    Ok(doc)
}

// online-services AC-11: GPS timezone service resolves IANA zone and computes historical DST offset locally via jiff
#[test]
fn resolves_iana_and_historical_dst_offset() -> Result<()> {
    let store = Arc::new(ServiceStateStore::in_memory("2026-12-30"));
    let cfg = TimezoneServiceConfig {
        enabled: true,
        url: "https://secure.geonames.org/timezoneJSON".to_owned(),
        username: Some("demo_user".to_owned()),
        daily_limit: 100,
        delay_ms: 0,
    };
    // Note: gmtOffset is intentionally 1.0 (winter); jiff must compute +02:00 for summer and +01:00 for winter.
    let body = r#"{"countryCode":"DE","timezoneId":"Europe/Berlin","gmtOffset":1.0}"#.to_owned();
    let (client, shared) = tz_client_with(cfg, Vec::new(), Ok(body), store);

    let summer = run_timeline_with(
        TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            date_time_original: Some("2026:07:15 14:05:09".to_owned()),
            ..TestMetadata::default()
        },
        Settings::default(),
        Some(&client),
    )?;
    let timeline = summer.timeline();
    assert_eq!(timeline.status, Status::Found);
    assert_eq!(timeline.precision, Some(TimePrecision::Second));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-07-15T14:05:09"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+02:00"));
    assert_eq!(timeline.timezone.as_deref(), Some("Europe/Berlin"));
    assert_eq!(timeline.timezone_source.as_deref(), Some("geonames"));
    assert_eq!(timeline.timezone_attribution.as_deref(), Some("GeoNames"));
    assert_eq!(timeline.timezone_license.as_deref(), Some("CC BY 4.0"));

    // Verify request used 4 decimals and username parameter.
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), 1);
        assert_eq!(
            shared.calls[0].0,
            "https://secure.geonames.org/timezoneJSON?lat=48.1374&lng=11.5755&username=demo_user"
        );
    }

    // Winter photo at same rounded coordinate reuses cache and gets +01:00 via jiff.
    let winter = run_timeline_with(
        TestMetadata {
            gps: Some((48.137_42, 11.575_51)),
            date_time_original: Some("2026:01:15 14:05:09".to_owned()),
            ..TestMetadata::default()
        },
        Settings::default(),
        Some(&client),
    )?;
    assert_eq!(winter.timeline().utc_offset.as_deref(), Some("+01:00"));
    assert_eq!(winter.timeline().timezone.as_deref(), Some("Europe/Berlin"));
    assert_eq!(lock(&shared).calls.len(), 1);
    Ok(())
}

struct PanicIfCalledTimezone;

impl TimezoneService for PanicIfCalledTimezone {
    fn lookup(&self, _at: QueryCoord) -> Result<Option<TimezoneLookup>, TimezoneError> {
        Err(TimezoneError::Unavailable(
            "should not have been called".to_owned(),
        ))
    }
}

// online-services AC-12: EXIF/XMP offset and --timezone take precedence without calling the service
#[test]
fn exif_offset_and_cli_timezone_take_precedence() -> Result<()> {
    let tz = PanicIfCalledTimezone;

    let with_exif_offset = run_timeline_with(
        TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            date_time_original: Some("2026:07:15 14:05:09".to_owned()),
            offset_time_original: Some("+03:00".to_owned()),
            ..TestMetadata::default()
        },
        Settings::default(),
        Some(&tz),
    )?;
    assert_eq!(
        with_exif_offset.timeline().utc_offset.as_deref(),
        Some("+03:00")
    );
    assert!(with_exif_offset.timeline().timezone.is_none());
    assert!(with_exif_offset.warnings().is_empty());

    let with_cli_tz = run_timeline_with(
        TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            date_time_original: Some("2026:07:15 14:05:09".to_owned()),
            ..TestMetadata::default()
        },
        Settings {
            timezone: Some("America/New_York".to_owned()),
            ..Settings::default()
        },
        Some(&tz),
    )?;
    assert_eq!(with_cli_tz.timeline().utc_offset.as_deref(), Some("-04:00"));
    assert_eq!(
        with_cli_tz.timeline().timezone.as_deref(),
        Some("America/New_York")
    );
    assert_eq!(
        with_cli_tz.timeline().timezone_source.as_deref(),
        Some("cli")
    );
    assert!(with_cli_tz.warnings().is_empty());
    Ok(())
}

// online-services AC-13: timezone service enforces own delay, daily limit, persistent cache and 403/429 block
#[test]
fn timezone_service_enforces_delay_limit_cache_and_block() -> Result<()> {
    let dir = tempdir()?;
    let state_path = dir.path().join("tz-cache.json");
    let (store, _) = ServiceStateStore::open(state_path.clone(), "2026-12-30");
    let store = Arc::new(store);

    let cfg = TimezoneServiceConfig {
        enabled: true,
        url: "https://tz.example.test/lookup".to_owned(),
        username: None,
        daily_limit: 2,
        delay_ms: 300,
    };
    let (client, shared) = tz_client_with(
        cfg.clone(),
        Vec::new(),
        Ok(r#"{"timezoneId":"Europe/Berlin"}"#.to_owned()),
        Arc::clone(&store),
    );
    let first = client.lookup(QueryCoord::rounded(48.1, 11.5, 4)?)?;
    assert_eq!(
        first.as_ref().map(|item| item.source.as_str()),
        Some("service")
    );
    let second = client.lookup(QueryCoord::rounded(52.5, 13.4, 4)?)?;
    assert!(second.is_some());
    assert!(matches!(
        client.lookup(QueryCoord::rounded(50.1, 8.6, 4)?),
        Err(TimezoneError::LimitReached)
    ));
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), 2);
        assert_eq!(shared.sleeps, vec![Duration::from_millis(300)]);
    }
    store.save().map_err(|err| anyhow!("save failed: {err}"))?;

    // Reopen state file: cached coordinate succeeds without HTTP call.
    let (store2, _) = ServiceStateStore::open(state_path, "2026-12-30");
    let (client2, shared2) = tz_client_with(
        cfg.clone(),
        Vec::new(),
        Err(TransportError::other("must not be called")),
        Arc::new(store2),
    );
    let reused = client2.lookup(QueryCoord::rounded(48.1, 11.5, 4)?)?;
    assert_eq!(
        reused.as_ref().map(|item| item.iana.as_str()),
        Some("Europe/Berlin")
    );
    assert_eq!(lock(&shared2).calls.len(), 0);

    // HTTP 403 and 429 block further requests immediately.
    for status in [403u16, 429] {
        let store_b = Arc::new(ServiceStateStore::in_memory("2026-12-30"));
        let (blocked_client, shared_b) = tz_client_with(
            cfg.clone(),
            Vec::new(),
            Err(TransportError::Status(status)),
            store_b,
        );
        assert!(matches!(
            blocked_client.lookup(QueryCoord::rounded(48.1, 11.5, 4)?),
            Err(TimezoneError::Blocked(_))
        ));
        assert!(matches!(
            blocked_client.lookup(QueryCoord::rounded(48.2, 11.6, 4)?),
            Err(TimezoneError::Blocked(_))
        ));
        assert_eq!(lock(&shared_b).calls.len(), 1);
    }
    Ok(())
}

// online-services AC-14: missing username, service errors and unknown IANA names warn without failing the photo
#[test]
fn timezone_errors_warn_and_keep_unknown() -> Result<()> {
    let base_meta = TestMetadata {
        gps: Some((48.137_43, 11.575_49)),
        date_time_original: Some("2026:07:15 14:05:09".to_owned()),
        ..TestMetadata::default()
    };

    // Missing GeoNames username triggers unconfigured warning without network call.
    let cfg_no_user = TimezoneServiceConfig {
        enabled: true,
        url: "https://secure.geonames.org/timezoneJSON".to_owned(),
        username: None,
        daily_limit: 100,
        delay_ms: 0,
    };
    let (client_no_user, shared_no_user) = tz_client_with(
        cfg_no_user,
        Vec::new(),
        Ok(r#"{"timezoneId":"Europe/Berlin"}"#.to_owned()),
        Arc::new(ServiceStateStore::in_memory("2026-12-30")),
    );
    let doc_no_user = run_timeline_with(
        base_meta.clone(),
        Settings::default(),
        Some(&client_no_user),
    )?;
    assert_eq!(lock(&shared_no_user).calls.len(), 0);
    assert_eq!(doc_no_user.timeline().timezone.as_deref(), Some("unknown"));
    assert!(doc_no_user.timeline().utc_offset.is_none());
    assert!(doc_no_user
        .warnings()
        .iter()
        .any(|w| w.stage == StageId::Timeline && w.code == "timezone_unconfigured"));

    // GeoNames status error and invalid IANA timezone both warn and keep "unknown".
    for body in [
        r#"{"status":{"message":"invalid username","value":10}}"#,
        r#"{"timezoneId":"Mars/Olympus_Mons"}"#,
    ] {
        let cfg = TimezoneServiceConfig {
            enabled: true,
            url: "https://secure.geonames.org/timezoneJSON".to_owned(),
            username: Some("demo".to_owned()),
            daily_limit: 100,
            delay_ms: 0,
        };
        let (client, _) = tz_client_with(
            cfg,
            Vec::new(),
            Ok(body.to_owned()),
            Arc::new(ServiceStateStore::in_memory("2026-12-30")),
        );
        let doc = run_timeline_with(base_meta.clone(), Settings::default(), Some(&client))?;
        assert_eq!(doc.timeline().status, Status::Found);
        assert_eq!(doc.timeline().timezone.as_deref(), Some("unknown"));
        assert!(doc.timeline().utc_offset.is_none());
        assert!(doc
            .warnings()
            .iter()
            .any(|w| w.stage == StageId::Timeline && w.code == "timezone_response"));
    }
    Ok(())
}

struct FixedBerlinTimezone;

impl TimezoneService for FixedBerlinTimezone {
    fn lookup(&self, _at: QueryCoord) -> Result<Option<TimezoneLookup>, TimezoneError> {
        Ok(Some(TimezoneLookup {
            iana: "Europe/Berlin".to_owned(),
            source: "geonames".to_owned(),
            attribution: Some("GeoNames".to_owned()),
            license: Some("CC BY 4.0".to_owned()),
        }))
    }
}

struct FixedWeather {
    seen_hours: Mutex<Vec<String>>,
}

impl WeatherService for FixedWeather {
    fn at(&self, _at: QueryCoord, hour: UtcHour) -> Result<Option<Weather>, WeatherError> {
        lock(&self.seen_hours).push(hour.json_hour());
        Ok(Some(Weather {
            temperature_c: Some(21.5),
            wmo_code: Some(1),
            humidity_percent: Some(50),
            precipitation_mm: Some(0.0),
            is_day: Some(true),
        }))
    }
}

// online-services AC-15: GPS timezone enables weather-enrich for photos without EXIF offset
#[test]
fn gps_timezone_enables_weather_enrichment() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    // Local EXIF time 14:30 in July in Berlin (+02:00) -> 12:00 UTC hour for weather.
    let jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            date_time_original: Some("2025:07:15 14:30:00".to_owned()),
            ..TestMetadata::default()
        },
    )?;
    fs::write(root.join("summer.jpg"), jpeg)?;

    let settings = Settings {
        no_redact: true,
        weather: true,
        sizes: vec![16],
        ..Settings::default()
    };
    let weather = FixedWeather {
        seen_hours: Mutex::new(Vec::new()),
    };
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&weather),
        timezone: Some(&FixedBerlinTimezone),
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);

    let json = read_json(&root.join("web/summer.jpg.json"))?;
    assert_eq!(json["timeline"]["timezone"], "Europe/Berlin");
    assert_eq!(json["timeline"]["utc_offset"], "+02:00");
    assert_eq!(json["weather"]["status"], "found");
    assert_eq!(json["weather"]["hour"], "2025-07-15T12:00:00Z");
    assert_eq!(
        lock(&weather.seen_hours).as_slice(),
        ["2025-07-15T12:00:00Z"]
    );
    Ok(())
}

// online-services AC-16: schema_version remains 1, offline gazetteer takes priority over Nominatim and STAGE_ORDER is unchanged
#[test]
fn schema_version_gazetteer_priority_and_stage_order() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(
        STAGE_ORDER,
        [
            StageId::Metadata,
            StageId::ImageConvert,
            StageId::ReverseGeo,
            StageId::CountryFlag,
            StageId::AiTagging,
            StageId::Duplicate,
            StageId::Timeline,
            StageId::WeatherEnrich,
            StageId::OcrText,
            StageId::FaceDetection,
            StageId::PrivacyRedact,
            StageId::Thumbnail,
        ]
    );

    // Munich photo resolves from embedded GeoNames gazetteer even when online service is present.
    struct FailPlace;
    impl flagged_thumbs::stages::ports::PlaceService for FailPlace {
        fn reverse(
            &self,
            _at: QueryCoord,
        ) -> Result<
            Option<flagged_thumbs::stages::ports::ServicePlace>,
            flagged_thumbs::stages::ports::PlaceError,
        > {
            Err(flagged_thumbs::stages::ports::PlaceError::Unavailable(
                "must not call Nominatim when gazetteer matches".to_owned(),
            ))
        }
    }

    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            date_time_original: Some("2026:07:15 14:05:09".to_owned()),
            ..TestMetadata::default()
        },
    )?;
    let mut doc = Document::new("munich.jpg".to_owned(), jpeg, None, settings.clone());
    let ctx = StageContext {
        settings: &settings,
        places: Some(&FailPlace),
        timezone: Some(&FixedBerlinTimezone),
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };
    Metadata.run(&mut doc, &ctx)?;
    ImageConvert.run(&mut doc, &ctx)?;
    ReverseGeo.run(&mut doc, &ctx)?;
    Timeline.run(&mut doc, &ctx)?;

    let record = doc.photo_record(jiff::Timestamp::now())?;
    assert_eq!(record.schema_version, 1);
    assert_eq!(record.location.place.source.as_deref(), Some("geonames"));
    assert_eq!(record.timeline.timezone.as_deref(), Some("Europe/Berlin"));
    assert_eq!(record.weather.status, WeatherStatus::Undetermined);
    Ok(())
}
