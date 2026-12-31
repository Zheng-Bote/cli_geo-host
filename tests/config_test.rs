mod common;

use anyhow::{anyhow, Result};
use clap::Parser;
use common::*;
use flagged_thumbs::cli::Cli;
use flagged_thumbs::config;
use flagged_thumbs::model::{Document, NominatimConfig, Settings, DEFAULT_QUERY_DECIMALS};
use flagged_thumbs::pipeline::geocoder::{
    Clock, Geocoder, HttpTransport, Transport, TransportError,
};
use flagged_thumbs::pipeline::state::ServiceStateStore;
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ports::{
    PlaceError, PlaceService, QueryCoord, ServicePlace, Stage, StageContext,
};
use flagged_thumbs::stages::reversegeo::ReverseGeo;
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

fn valid_nominatim_body() -> String {
    r#"{"address":{"country_code":"de","country":"Germany","state":"Bavaria","city":"Munich"}}"#
        .to_owned()
}

// online-services AC-1: --config loads TOML, missing default is allowed, invalid or missing explicit config exits 2
#[test]
fn loads_toml_and_rejects_invalid_or_missing_explicit() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("photo.png"))?;
    let photo = path_arg(&root.join("photo.png"))?;

    let missing_default = root.join("not-there.toml");
    let loaded_default = config::load_with_search(None, &[missing_default], None)
        .map_err(|err| anyhow!("unexpected default error: {err}"))?;
    assert!(loaded_default.loaded_from.is_none());
    assert!(!loaded_default.cache.enabled);
    assert_eq!(loaded_default.cache.query_decimals, DEFAULT_QUERY_DECIMALS);

    let cfg_path = root.join("flagged_thumbs.toml");
    fs::write(
        &cfg_path,
        r#"
[nominatim]
url = "https://nominatim.example.test/reverse"
user_agent = "my-gallery/2.0 (+https://example.test)"
user = "owner@example.test"
daily_limit = 250
delay_seconds = 1.5

[timezone]
enabled = true
url = "https://secure.geonames.org/timezoneJSON"
username = "demo_user"
daily_limit = 800
delay_seconds = 0.5

[cache]
enabled = true
path = ""
query_decimals = 4
"#,
    )?;
    let loaded = config::load_with_search(None, std::slice::from_ref(&cfg_path), None)
        .map_err(|err| anyhow!("config failed to load: {err}"))?;
    assert_eq!(loaded.loaded_from.as_deref(), Some(cfg_path.as_path()));
    assert_eq!(
        loaded.nominatim.url,
        "https://nominatim.example.test/reverse"
    );
    assert_eq!(
        loaded.nominatim.user_agent,
        "my-gallery/2.0 (+https://example.test)"
    );
    assert_eq!(loaded.nominatim.user.as_deref(), Some("owner@example.test"));
    assert_eq!(loaded.nominatim.daily_limit, 250);
    assert_eq!(loaded.nominatim.delay_ms, 1500);
    assert!(loaded.timezone_service.enabled);
    assert_eq!(
        loaded.timezone_service.username.as_deref(),
        Some("demo_user")
    );
    assert_eq!(loaded.timezone_service.daily_limit, 800);
    assert_eq!(loaded.timezone_service.delay_ms, 500);
    assert!(loaded.cache.enabled);
    assert_eq!(loaded.cache.query_decimals, 4);

    let ok_cli = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--config".to_owned(),
        path_arg(&cfg_path)?,
        photo.clone(),
    ])?;
    assert_eq!(
        ok_cli.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&ok_cli)
    );

    let missing_explicit = run_cli(&[
        "--offline".to_owned(),
        "--config".to_owned(),
        path_arg(&root.join("missing.toml"))?,
        photo.clone(),
    ])?;
    assert_eq!(missing_explicit.status.code(), Some(2));

    let bad_toml = root.join("bad.toml");
    fs::write(&bad_toml, "[nominatim]\nunknown_key = 42\n")?;
    let invalid_cli = run_cli(&[
        "--offline".to_owned(),
        "--config".to_owned(),
        path_arg(&bad_toml)?,
        photo,
    ])?;
    assert_eq!(invalid_cli.status.code(), Some(2));
    Ok(())
}

// online-services AC-2: CLI options override configuration file values
#[test]
fn cli_flags_override_config_file() -> Result<()> {
    let dir = tempdir()?;
    let cfg_path = dir.path().join("custom.toml");
    fs::write(
        &cfg_path,
        r#"
[nominatim]
url = "https://from-config.example.test/reverse"
delay_seconds = 1.2

[timezone]
enabled = true
username = "from_config"
"#,
    )?;

    let cli = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_path)?,
        "--geocoder-url",
        "https://from-cli.example.test/reverse",
        "--gps-decimals",
        "3",
        "--timezone",
        "Europe/Berlin",
        "--offline",
        "photo.jpg",
    ])?;
    let settings = cli
        .settings_with_defaults(&[], Some("from_env"))
        .map_err(|err| anyhow!("settings failed: {err}"))?;
    assert_eq!(
        settings.geocoder_url,
        "https://from-cli.example.test/reverse"
    );
    assert_eq!(
        settings.nominatim.url,
        "https://from-cli.example.test/reverse"
    );
    assert_eq!(settings.gps_decimals, 3);
    assert_eq!(settings.timezone.as_deref(), Some("Europe/Berlin"));
    assert!(settings.offline);
    assert_eq!(
        settings.timezone_service.username.as_deref(),
        Some("from_env")
    );
    Ok(())
}

// online-services AC-3: Nominatim and timezone URLs require clean https addresses
#[test]
fn service_urls_require_clean_https() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("photo.png"))?;
    let photo = path_arg(&root.join("photo.png"))?;

    for bad_url in [
        "http://secure.geonames.org/timezoneJSON",
        "https://user:secret@secure.geonames.org/timezoneJSON",
        "https://secure.geonames.org/timezoneJSON?username=abc",
        "https://secure.geonames.org/timezoneJSON#frag",
    ] {
        let cfg = root.join("bad_tz.toml");
        fs::write(
            &cfg,
            format!("[timezone]\nenabled = true\nurl = \"{bad_url}\"\n"),
        )?;
        let out = run_cli(&[
            "--offline".to_owned(),
            "--config".to_owned(),
            path_arg(&cfg)?,
            photo.clone(),
        ])?;
        assert_eq!(out.status.code(), Some(2), "url {bad_url}");
    }

    for bad_url in [
        "http://nominatim.openstreetmap.org/reverse",
        "https://nominatim.openstreetmap.org/reverse?format=json",
    ] {
        let cfg = root.join("bad_nom.toml");
        fs::write(&cfg, format!("[nominatim]\nurl = \"{bad_url}\"\n"))?;
        let out = run_cli(&[
            "--offline".to_owned(),
            "--config".to_owned(),
            path_arg(&cfg)?,
            photo.clone(),
        ])?;
        assert_eq!(out.status.code(), Some(2), "url {bad_url}");
    }
    Ok(())
}

// online-services AC-4: configured User-Agent and Nominatim user (email) are sent and never leaked into web JSON
#[test]
fn nominatim_sends_user_agent_and_email_without_leaking() -> Result<()> {
    let transport = HttpTransport::with_user_agent("custom-app/1.2 (+https://example.test)");
    assert_eq!(
        transport.user_agent(),
        "custom-app/1.2 (+https://example.test)"
    );

    let shared = Arc::new(Mutex::new(FakeShared::default()));
    let clock = Arc::new(FakeClock {
        shared: Arc::clone(&shared),
    });
    let fake_transport = Arc::new(FakeTransport {
        shared: Arc::clone(&shared),
        replies: Mutex::new(VecDeque::new()),
        default_reply: Ok(valid_nominatim_body()),
    });
    let store = Arc::new(ServiceStateStore::in_memory("2026-12-30"));
    let cfg = NominatimConfig {
        url: "https://nominatim.example.test/reverse".to_owned(),
        user_agent: "custom-app/1.2 (+https://example.test)".to_owned(),
        user: Some("secret-contact+geo@example.test".to_owned()),
        daily_limit: 50,
        delay_ms: 1000,
        ..NominatimConfig::default()
    };
    let geocoder = Geocoder::with_config(cfg.clone(), fake_transport, clock, store);
    let coord = QueryCoord::rounded(-40.123_45, -30.543_21, 4)?;
    let found = geocoder.reverse(coord)?;
    assert!(found.is_some());
    {
        let shared = lock(&shared);
        assert_eq!(shared.calls.len(), 1);
        assert_eq!(
            shared.calls[0].0,
            "https://nominatim.example.test/reverse?format=jsonv2&lat=-40.1235&lon=-30.5432&zoom=13&accept-language=en&email=secret-contact%2Bgeo%40example.test"
        );
    }

    // Verify neither user nor user_agent appears in published web JSON.
    let settings = Settings {
        no_redact: true,
        nominatim: cfg,
        ..Settings::default()
    };
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((-40.123_45, -30.543_21)),
            ..TestMetadata::default()
        },
    )?;
    let mut doc = Document::new("photo.jpg".to_owned(), jpeg, None, settings.clone());
    let ctx = StageContext {
        settings: &settings,
        places: Some(&geocoder),
        timezone: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };
    Metadata.run(&mut doc, &ctx)?;
    ImageConvert.run(&mut doc, &ctx)?;
    ReverseGeo.run(&mut doc, &ctx)?;
    let record = doc.photo_record(jiff::Timestamp::now())?;
    let json = serde_json::to_string(&record)?;
    assert!(!json.contains("secret-contact"));
    assert!(!json.contains("custom-app/1.2"));
    Ok(())
}

// online-services AC-5: Nominatim enforces configured delay and rejects < 1.0s for nominatim.openstreetmap.org
#[test]
fn nominatim_enforces_delay_and_public_minimum() -> Result<()> {
    let too_fast_public = config::parse_toml(
        r#"
[nominatim]
url = "https://nominatim.openstreetmap.org/reverse"
delay_seconds = 0.5
"#,
    );
    assert!(too_fast_public.is_err());

    // A self-hosted instance may use a shorter delay.
    let self_hosted = config::parse_toml(
        r#"
[nominatim]
url = "https://nominatim.internal.test/reverse"
delay_seconds = 0.25
"#,
    )
    .map_err(|err| anyhow!("unexpected error: {err}"))?;
    assert_eq!(self_hosted.nominatim.delay_ms, 250);

    // CLI override pointing back to public Nominatim with < 1.0s delay is rejected.
    let dir = tempdir()?;
    let cfg_path = dir.path().join("fast.toml");
    fs::write(
        &cfg_path,
        "[nominatim]\nurl = \"https://nominatim.internal.test/reverse\"\ndelay_seconds = 0.25\n",
    )?;
    let cli = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_path)?,
        "--geocoder-url",
        "https://nominatim.openstreetmap.org/reverse",
        "photo.jpg",
    ])?;
    assert!(cli.settings_with_defaults(&[], None).is_err());

    let shared = Arc::new(Mutex::new(FakeShared::default()));
    let clock = Arc::new(FakeClock {
        shared: Arc::clone(&shared),
    });
    let transport = Arc::new(FakeTransport {
        shared: Arc::clone(&shared),
        replies: Mutex::new(VecDeque::new()),
        default_reply: Ok(valid_nominatim_body()),
    });
    let store = Arc::new(ServiceStateStore::in_memory("2026-12-30"));
    let cfg = NominatimConfig {
        url: "https://nominatim.internal.test/reverse".to_owned(),
        delay_ms: 2500,
        ..NominatimConfig::default()
    };
    let geocoder = Geocoder::with_config(cfg, transport, clock, store);
    assert!(geocoder
        .reverse(QueryCoord::rounded(-40.1, -30.1, 4)?)?
        .is_some());
    assert!(geocoder
        .reverse(QueryCoord::rounded(-40.2, -30.2, 4)?)?
        .is_some());
    let shared = lock(&shared);
    assert_eq!(shared.sleeps, vec![Duration::from_millis(2500)]);
    Ok(())
}

// online-services AC-6: daily_limit persists across runs for the same UTC day and resets on the next day
#[test]
fn daily_limit_persists_across_runs() -> Result<()> {
    let dir = tempdir()?;
    let state_path = dir.path().join("cache.json");

    // Run 1: consumes 2 of 2 daily requests.
    let (store1, notice1) = ServiceStateStore::open(state_path.clone(), "2026-12-30");
    assert!(notice1.is_none());
    let store1 = Arc::new(store1);
    let shared1 = Arc::new(Mutex::new(FakeShared::default()));
    let cfg = NominatimConfig {
        url: "https://nominatim.example.test/reverse".to_owned(),
        daily_limit: 2,
        delay_ms: 0,
        ..NominatimConfig::default()
    };
    let geocoder1 = Geocoder::with_config(
        cfg.clone(),
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared1),
            replies: Mutex::new(VecDeque::new()),
            default_reply: Ok(valid_nominatim_body()),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared1),
        }),
        Arc::clone(&store1),
    );
    assert!(geocoder1
        .reverse(QueryCoord::rounded(-40.1, -30.1, 4)?)?
        .is_some());
    assert!(geocoder1
        .reverse(QueryCoord::rounded(-40.2, -30.2, 4)?)?
        .is_some());
    store1.save().map_err(|err| anyhow!("save failed: {err}"))?;

    // Run 2 on the same UTC day: limit already reached for a new coordinate.
    let (store2, notice2) = ServiceStateStore::open(state_path.clone(), "2026-12-30");
    assert!(notice2.is_none());
    let store2 = Arc::new(store2);
    let shared2 = Arc::new(Mutex::new(FakeShared::default()));
    let geocoder2 = Geocoder::with_config(
        cfg.clone(),
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared2),
            replies: Mutex::new(VecDeque::new()),
            default_reply: Ok(valid_nominatim_body()),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared2),
        }),
        Arc::clone(&store2),
    );
    assert!(matches!(
        geocoder2.reverse(QueryCoord::rounded(-40.3, -30.3, 4)?),
        Err(PlaceError::LimitReached)
    ));
    assert_eq!(lock(&shared2).calls.len(), 0);

    // Run 3 on the next UTC day: counter resets.
    let (store3, _) = ServiceStateStore::open(state_path, "2026-12-31");
    let store3 = Arc::new(store3);
    let shared3 = Arc::new(Mutex::new(FakeShared::default()));
    let geocoder3 = Geocoder::with_config(
        cfg,
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared3),
            replies: Mutex::new(VecDeque::new()),
            default_reply: Ok(valid_nominatim_body()),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared3),
        }),
        store3,
    );
    assert!(geocoder3
        .reverse(QueryCoord::rounded(-40.3, -30.3, 4)?)?
        .is_some());
    assert_eq!(lock(&shared3).calls.len(), 1);
    Ok(())
}

// online-services AC-7: query_decimals defaults to 4 and validates range 0..=6
#[test]
fn query_decimals_defaults_to_four_and_validates_range() -> Result<()> {
    assert_eq!(Settings::default().cache.query_decimals, 4);
    let parsed =
        config::parse_toml("[cache]\n").map_err(|err| anyhow!("unexpected error: {err}"))?;
    assert_eq!(parsed.cache.query_decimals, 4);

    assert!(config::parse_toml("[cache]\nquery_decimals = 7\n").is_err());

    let coord = QueryCoord::rounded(48.137_291, 11.575_499, 4)?;
    assert_eq!(coord.format_lat(), "48.1373");
    assert_eq!(coord.format_lon(), "11.5755");
    assert_eq!(coord.cache_key(), "48.1373,11.5755");
    assert!(QueryCoord::rounded(48.1, 11.5, 7).is_err());
    Ok(())
}

struct RecordingPlace {
    seen: Mutex<Vec<QueryCoord>>,
}

impl PlaceService for RecordingPlace {
    fn reverse(&self, at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError> {
        lock(&self.seen).push(at);
        Ok(Some(ServicePlace {
            country_code: Some("XX".to_owned()),
            country: Some("Ocean".to_owned()),
            ..ServicePlace::default()
        }))
    }
}

// online-services AC-8: web JSON keeps --gps-decimals (default 2) separate from query_decimals (default 4)
#[test]
fn published_json_keeps_gps_decimals_separate() -> Result<()> {
    let settings = Settings {
        no_redact: true,
        gps_decimals: 2,
        ..Settings::default()
    };
    assert_eq!(settings.cache.query_decimals, 4);

    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((-40.123_456, -30.654_321)),
            ..TestMetadata::default()
        },
    )?;
    let mut doc = Document::new("photo.jpg".to_owned(), jpeg, None, settings.clone());
    let recorder = RecordingPlace {
        seen: Mutex::new(Vec::new()),
    };
    let ctx = StageContext {
        settings: &settings,
        places: Some(&recorder),
        timezone: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };
    Metadata.run(&mut doc, &ctx)?;
    ImageConvert.run(&mut doc, &ctx)?;
    ReverseGeo.run(&mut doc, &ctx)?;

    let seen = lock(&recorder.seen);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].format_lat(), "-40.1235");
    assert_eq!(seen[0].format_lon(), "-30.6543");

    let record = doc.photo_record(jiff::Timestamp::now())?;
    assert_eq!(record.location.latitude, Some(-40.12));
    assert_eq!(record.location.longitude, Some(-30.65));
    Ok(())
}

// online-services AC-9: persistent cache reuses entries across runs without storing sensitive data
#[test]
fn persistent_cache_reuses_entries_without_sensitive_data() -> Result<()> {
    let dir = tempdir()?;
    let state_path = dir.path().join("state").join("cache.json");

    let (store1, _) = ServiceStateStore::open(state_path.clone(), "2026-12-30");
    let store1 = Arc::new(store1);
    let shared1 = Arc::new(Mutex::new(FakeShared::default()));
    let cfg = NominatimConfig {
        url: "https://nominatim.example.test/reverse".to_owned(),
        user_agent: "private-agent/9.9".to_owned(),
        user: Some("private-user@example.test".to_owned()),
        daily_limit: 50,
        delay_ms: 0,
        ..NominatimConfig::default()
    };
    let geocoder1 = Geocoder::with_config(
        cfg.clone(),
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared1),
            replies: Mutex::new(VecDeque::new()),
            default_reply: Ok(valid_nominatim_body()),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared1),
        }),
        Arc::clone(&store1),
    );
    let coord = QueryCoord::rounded(-40.123_44, -30.543_21, 4)?;
    let first = geocoder1.reverse(coord)?;
    assert_eq!(
        first.as_ref().and_then(|p| p.city.as_deref()),
        Some("Munich")
    );
    store1.save().map_err(|err| anyhow!("save failed: {err}"))?;

    let raw_state = fs::read_to_string(&state_path)?;
    assert!(raw_state.contains("-40.1234,-30.5432"));
    assert!(!raw_state.contains("-40.12344"));
    assert!(!raw_state.contains("private-user"));
    assert!(!raw_state.contains("private-agent"));
    assert!(!raw_state.contains("photo.jpg"));

    // Second run with a new store reads from disk without calling transport.
    let (store2, notice2) = ServiceStateStore::open(state_path, "2026-12-30");
    assert!(notice2.is_none());
    let store2 = Arc::new(store2);
    let shared2 = Arc::new(Mutex::new(FakeShared::default()));
    let geocoder2 = Geocoder::with_config(
        cfg,
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared2),
            replies: Mutex::new(VecDeque::new()),
            default_reply: Err(TransportError::other("must not be called")),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared2),
        }),
        store2,
    );
    let second = geocoder2.reverse(coord)?;
    assert_eq!(second, first);
    assert_eq!(lock(&shared2).calls.len(), 0);
    Ok(())
}

// online-services AC-10: corrupt state warns without failing, symlinks are rejected, --offline does not write state
#[test]
fn corrupt_or_symlink_state_and_offline_mode() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();

    // Corrupt state file produces a notice and falls back to empty state.
    let corrupt_path = root.join("corrupt.json");
    fs::write(&corrupt_path, b"{not valid json")?;
    let (store, notice) = ServiceStateStore::open(corrupt_path, "2026-12-30");
    assert!(notice.is_some());
    assert_eq!(store.quota_used("nominatim"), 0);

    // Symlink state path is rejected (neither read nor written).
    #[cfg(unix)]
    {
        let real_target = root.join("outside.json");
        fs::write(
            &real_target,
            b"{\"schema_version\":1,\"quotas\":{},\"places\":{},\"timezones\":{}}",
        )?;
        let link_path = root.join("link.json");
        std::os::unix::fs::symlink(&real_target, &link_path)?;
        let (sym_store, sym_notice) = ServiceStateStore::open(link_path, "2026-12-30");
        assert!(sym_notice.is_some());
        assert!(!sym_store.is_writable());
        sym_store.put_timezone("48.1351,11.5820".to_owned(), Some("Europe/Berlin"));
        sym_store
            .save()
            .map_err(|err| anyhow!("save should be no-op: {err}"))?;
        let untouched = fs::read_to_string(&real_target)?;
        assert!(!untouched.contains("Europe/Berlin"));
    }

    // --offline must not create or write the configured cache state file.
    copy_fixture("formats/apollo11.png", &root.join("photo.png"))?;
    let offline_cache = root.join("offline-cache.json");
    let cfg_path = root.join("offline.toml");
    fs::write(
        &cfg_path,
        format!(
            "[cache]\nenabled = true\npath = \"{}\"\n",
            offline_cache.display()
        ),
    )?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--config".to_owned(),
        path_arg(&cfg_path)?,
        path_arg(&root.join("photo.png"))?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    assert!(!offline_cache.exists());
    Ok(())
}

// avif-cache-cli-ux AC-2: [weather] validates daily_limit and delay_seconds (>= 0.2s)
#[test]
fn weather_limits_and_delay_validation() -> Result<()> {
    let valid = config::parse_toml(
        r#"
[weather]
enabled = true
daily_limit = 500
delay_seconds = 0.5
"#,
    )
    .map_err(|err| anyhow!("unexpected error: {err}"))?;
    assert!(valid.weather.enabled);
    assert_eq!(valid.weather.daily_limit, 500);
    assert_eq!(valid.weather.delay_ms, 500);

    // Delay below 0.2s for Open-Meteo is rejected.
    let too_fast = config::parse_toml("[weather]\nenabled = true\ndelay_seconds = 0.1\n");
    assert!(too_fast.is_err());

    // Daily limit above MAX_DAILY_LIMIT is rejected.
    let too_many = config::parse_toml("[weather]\ndaily_limit = 999999\n");
    assert!(too_many.is_err());
    Ok(())
}
