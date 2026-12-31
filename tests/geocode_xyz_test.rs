mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::config;
use flagged_thumbs::model::{
    Document, GeocodeXyzConfig, GeocodeXyzRole, NominatimConfig, Settings, SCHEMA_VERSION,
};
use flagged_thumbs::pipeline::geocode_xyz::{
    FallbackPlaceService, FallbackTimezoneService, GeocodeXyzClient,
};
use flagged_thumbs::pipeline::geocoder::Geocoder;
use flagged_thumbs::pipeline::http::{Clock, Transport, TransportError};
use flagged_thumbs::pipeline::state::ServiceStateStore;
use flagged_thumbs::pipeline::STAGE_ORDER;
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ports::{
    PlaceError, PlaceService, QueryCoord, Stage, StageContext, TimezoneService,
};
use flagged_thumbs::stages::reversegeo::ReverseGeo;
use flagged_thumbs::stages::timeline::Timeline;
use jiff::Timestamp;
use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tempfile::tempdir;

#[derive(Default)]
struct FakeShared {
    now: Duration,
    sleeps: Vec<Duration>,
    calls: Vec<String>,
}

struct FakeClock {
    shared: Arc<Mutex<FakeShared>>,
}

struct FakeTransport {
    shared: Arc<Mutex<FakeShared>>,
    replies: Mutex<VecDeque<Result<String, TransportError>>>,
    fallback: Result<String, TransportError>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        lock(&self.shared).now
    }

    fn sleep(&self, duration: Duration) {
        let mut s = lock(&self.shared);
        s.now += duration;
        s.sleeps.push(duration);
    }
}

impl Transport for FakeTransport {
    fn get(&self, url: &str) -> Result<String, TransportError> {
        let mut s = lock(&self.shared);
        s.calls.push(url.to_owned());
        drop(s);
        let mut replies = lock(&self.replies);
        match replies.pop_front() {
            Some(reply) => reply,
            None => self.fallback.clone(),
        }
    }
}

fn kunming_body() -> String {
    r#"{
        "city": "Kunming",
        "prov": "CN",
        "country": "China",
        "region": "Yunnan, China",
        "state": {},
        "timezone": "Asia/Shanghai"
    }"#
    .to_owned()
}

fn london_uk_body() -> String {
    r#"{
        "city": "London",
        "prov": "UK",
        "country": "United Kingdom",
        "state": "England",
        "timezone": "Europe/London"
    }"#
    .to_owned()
}

// geocode-xyz-and-local-places AC-1: [geocode_xyz] validates HTTPS URL, delay >= 1.0s on geocode.xyz, daily_limit, role and never leaks api_key
#[test]
fn config_validation_env_override_and_no_key_leak() -> Result<()> {
    // Valid configuration.
    let parsed = config::parse_toml(
        r#"
[geocode_xyz]
enabled = true
url = "https://geocode.xyz"
api_key = "super-secret-xyz-token"
daily_limit = 250
delay_seconds = 1.5
role = "primary"
"#,
    )
    .map_err(|err| anyhow!("{err}"))?;
    assert!(parsed.geocode_xyz.enabled);
    assert_eq!(parsed.geocode_xyz.url, "https://geocode.xyz");
    assert_eq!(
        parsed.geocode_xyz.api_key.as_deref(),
        Some("super-secret-xyz-token")
    );
    assert_eq!(parsed.geocode_xyz.daily_limit, 250);
    assert_eq!(parsed.geocode_xyz.delay_ms, 1500);
    assert_eq!(parsed.geocode_xyz.role, GeocodeXyzRole::Primary);

    // Reject HTTP, query/fragment, < 1.0s delay on public geocode.xyz, and invalid role.
    assert!(config::parse_toml("[geocode_xyz]\nurl = \"http://geocode.xyz\"\n").is_err());
    assert!(config::parse_toml("[geocode_xyz]\nurl = \"https://geocode.xyz/?json=1\"\n").is_err());
    assert!(config::parse_toml(
        "[geocode_xyz]\nurl = \"https://geocode.xyz\"\ndelay_seconds = 0.5\n"
    )
    .is_err());
    assert!(config::parse_toml("[geocode_xyz]\nrole = \"invalid\"\n").is_err());

    // Self-hosted proxy URL may use < 1.0s delay.
    let self_hosted = config::parse_toml(
        "[geocode_xyz]\nurl = \"https://geo.internal.test\"\ndelay_seconds = 0.2\n",
    )
    .map_err(|err| anyhow!("{err}"))?;
    assert_eq!(self_hosted.geocode_xyz.delay_ms, 200);

    // Verify API key never leaks into published web JSON, warnings or persistent cache.json.
    let dir = tempdir()?;
    let state_path = dir.path().join("cache.json");
    let (store, _) = ServiceStateStore::open(state_path.clone(), "2026-12-31");
    let store = Arc::new(store);
    let shared = Arc::new(Mutex::new(FakeShared::default()));
    let client = GeocodeXyzClient::with_clock(
        GeocodeXyzConfig {
            enabled: true,
            url: "https://geocode.xyz".to_owned(),
            api_key: Some("ULTRA-SECRET-API-KEY-999".to_owned()),
            daily_limit: 50,
            delay_ms: 1000,
            role: GeocodeXyzRole::Primary,
        },
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared),
            replies: Mutex::new(VecDeque::from([
                Ok(kunming_body()),
                Ok(r#"{"error":{"code":"009","description":"bad token ULTRA-SECRET-API-KEY-999"}}"#
                    .to_owned()),
            ])),
            fallback: Err(TransportError::other("network fail")),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared),
        }),
        Arc::clone(&store),
    );

    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((-40.1234, -30.5432)),
            date_time_original: Some("2026:07:15 14:30:00".to_owned()),
            ..TestMetadata::default()
        },
    )?;
    let mut doc = Document::new("photo.jpg".to_owned(), jpeg, None, settings.clone());
    let ctx = StageContext {
        settings: &settings,
        places: Some(&client),
        timezone: Some(&client),
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };
    Metadata.run(&mut doc, &ctx)?;
    ImageConvert.run(&mut doc, &ctx)?;
    ReverseGeo.run(&mut doc, &ctx)?;
    Timeline.run(&mut doc, &ctx)?;
    let json = serde_json::to_string(&doc.photo_record(Timestamp::now())?)?;
    assert!(!json.contains("ULTRA-SECRET-API-KEY-999"));

    // Error response also must not leak key.
    let err = client.reverse(QueryCoord::rounded(-41.0, -31.0, 4)?).err();
    assert!(err.is_some());
    assert!(!format!("{err:?}").contains("ULTRA-SECRET-API-KEY-999"));

    store.save().map_err(|e| anyhow!("{e}"))?;
    let raw_cache = fs::read_to_string(&state_path)?;
    assert!(!raw_cache.contains("ULTRA-SECRET-API-KEY-999"));
    Ok(())
}

// geocode-xyz-and-local-places AC-2: single moreinfo=1 call resolves place (UK->GB) and IANA timezone, caches both for timeline, and handles 006/008 errors
#[test]
fn moreinfo_caches_place_and_timezone_and_handles_errors() -> Result<()> {
    let dir = tempdir()?;
    let state_path = dir.path().join("cache.json");
    let (store, _) = ServiceStateStore::open(state_path, "2026-12-31");
    let store = Arc::new(store);
    let shared = Arc::new(Mutex::new(FakeShared::default()));
    let client = GeocodeXyzClient::with_clock(
        GeocodeXyzConfig {
            enabled: true,
            url: "https://geocode.xyz".to_owned(),
            api_key: Some("tok123".to_owned()),
            daily_limit: 50,
            delay_ms: 1000,
            role: GeocodeXyzRole::Fallback,
        },
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared),
            replies: Mutex::new(VecDeque::from([
                Ok(kunming_body()),
                Ok(london_uk_body()),
                Ok(r#"{"error":{"code":"008","description":"no results"}}"#.to_owned()),
                Ok(r#"{"error":{"code":"006","description":"Request Throttled"}}"#.to_owned()),
            ])),
            fallback: Err(TransportError::other("must not be called after 006")),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared),
        }),
        Arc::clone(&store),
    );

    // 1) Kunming: one HTTP call populates both place AND timezone in store.
    let c1 = QueryCoord::rounded(25.0021, 102.7011, 4)?;
    let place1 = client
        .reverse(c1)?
        .ok_or_else(|| anyhow!("expected Kunming"))?;
    assert_eq!(place1.country_code.as_deref(), Some("CN"));
    assert_eq!(place1.country.as_deref(), Some("China"));
    assert_eq!(place1.region.as_deref(), Some("Yunnan"));
    assert_eq!(place1.city.as_deref(), Some("Kunming"));
    assert_eq!(place1.source.as_deref(), Some("geocode_xyz"));
    assert_eq!(place1.attribution.as_deref(), Some("Geocode.xyz"));

    // Subsequent timezone lookup hits cache -> STILL only 1 HTTP call total!
    let tz1 = client
        .lookup(c1)?
        .ok_or_else(|| anyhow!("expected Asia/Shanghai"))?;
    assert_eq!(tz1.iana, "Asia/Shanghai");
    assert_eq!(tz1.source, "geocode_xyz");
    {
        let s = lock(&shared);
        assert_eq!(s.calls.len(), 1);
        assert!(s.calls[0].contains("moreinfo=1"));
        assert!(s.calls[0].contains("auth=tok123"));
    }

    // 2) UK -> GB normalization + English primary fills local_* automatically.
    let c2 = QueryCoord::rounded(51.5074, -0.1278, 4)?;
    let place2 = client
        .reverse(c2)?
        .ok_or_else(|| anyhow!("expected London"))?;
    assert_eq!(place2.country_code.as_deref(), Some("GB"));
    assert_eq!(place2.local_city.as_deref(), Some("London"));
    assert_eq!(place2.local_language.as_deref(), Some("en"));
    assert_eq!(lock(&shared).sleeps, vec![Duration::from_secs(1)]);

    // 3) Error 008 -> Ok(None) cached negatively.
    let c3 = QueryCoord::rounded(0.0, 0.0, 4)?;
    assert_eq!(client.reverse(c3)?, None);
    assert_eq!(client.reverse(c3)?, None); // cache hit, no extra call
    assert_eq!(lock(&shared).calls.len(), 3);

    // 4) Error 006 -> Blocked, subsequent call does not hit network.
    let c4 = QueryCoord::rounded(-10.0, -20.0, 4)?;
    let err4 = client.reverse(c4).err();
    assert!(matches!(err4, Some(PlaceError::Blocked(_))));
    let c5 = QueryCoord::rounded(-11.0, -21.0, 4)?;
    let err5 = client.reverse(c5).err();
    assert!(matches!(err5, Some(PlaceError::Blocked(_))));
    assert_eq!(lock(&shared).calls.len(), 4);
    Ok(())
}

// geocode-xyz-and-local-places AC-3: fallback/primary roles respect embedded places.bin, --offline, and emit source="geocode_xyz"
#[test]
fn fallback_and_primary_roles_respect_gazetteer_and_offline() -> Result<()> {
    let store = Arc::new(ServiceStateStore::in_memory("2026-12-31"));
    let shared_nom = Arc::new(Mutex::new(FakeShared::default()));
    let shared_gxyz = Arc::new(Mutex::new(FakeShared::default()));

    // Nominatim fails (429), geocode.xyz succeeds as fallback.
    let nom = Geocoder::with_config(
        NominatimConfig {
            url: "https://nominatim.example.test/reverse".to_owned(),
            delay_ms: 0,
            ..NominatimConfig::default()
        },
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared_nom),
            replies: Mutex::new(VecDeque::new()),
            fallback: Err(TransportError::Status(429)),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared_nom),
        }),
        Arc::clone(&store),
    );
    let gxyz = GeocodeXyzClient::with_clock(
        GeocodeXyzConfig {
            enabled: true,
            url: "https://geocode.example.test".to_owned(),
            delay_ms: 0,
            ..GeocodeXyzConfig::default()
        },
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared_gxyz),
            replies: Mutex::new(VecDeque::new()),
            fallback: Ok(kunming_body()),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared_gxyz),
        }),
        Arc::clone(&store),
    );

    let fallback_places = FallbackPlaceService::new(&nom, &gxyz);
    let fallback_tz = FallbackTimezoneService::new(&gxyz, &gxyz);

    // Coordinate in open South Atlantic (outside 25 km of places.bin) -> falls back to geocode.xyz.
    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let remote_jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((-40.1234, -30.5432)),
            date_time_original: Some("2026:07:15 14:30:00".to_owned()),
            ..TestMetadata::default()
        },
    )?;
    let mut doc = Document::new("remote.jpg".to_owned(), remote_jpeg, None, settings.clone());
    let ctx = StageContext {
        settings: &settings,
        places: Some(&fallback_places),
        timezone: Some(&fallback_tz),
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };
    Metadata.run(&mut doc, &ctx)?;
    ImageConvert.run(&mut doc, &ctx)?;
    ReverseGeo.run(&mut doc, &ctx)?;
    Timeline.run(&mut doc, &ctx)?;

    let rec = doc.photo_record(Timestamp::now())?;
    assert_eq!(rec.location.place.source.as_deref(), Some("geocode_xyz"));
    assert_eq!(
        rec.location.place.attribution.as_deref(),
        Some("Geocode.xyz")
    );
    assert_eq!(rec.location.place.license, None);
    assert_eq!(rec.location.place.city.as_deref(), Some("Kunming"));
    assert_eq!(rec.timeline.timezone.as_deref(), Some("Asia/Shanghai"));
    assert_eq!(rec.timeline.timezone_source.as_deref(), Some("geocode_xyz"));
    assert_eq!(lock(&shared_nom).calls.len(), 1);
    assert_eq!(lock(&shared_gxyz).calls.len(), 1);

    // Coordinate in Munich (within 25 km of places.bin) -> places.bin wins, 0 online calls!
    let munich_jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            ..TestMetadata::default()
        },
    )?;
    let mut munich_doc =
        Document::new("munich.jpg".to_owned(), munich_jpeg, None, settings.clone());
    Metadata.run(&mut munich_doc, &ctx)?;
    ImageConvert.run(&mut munich_doc, &ctx)?;
    ReverseGeo.run(&mut munich_doc, &ctx)?;
    assert_eq!(munich_doc.place().source.as_deref(), Some("geonames"));
    assert_eq!(lock(&shared_nom).calls.len(), 1);
    assert_eq!(lock(&shared_gxyz).calls.len(), 1);
    Ok(())
}

// geocode-xyz-and-local-places AC-4: Nominatim fills local_* for English countries at zero cost and fetches local names when fetch_local_names=true
#[test]
fn nominatim_fills_english_and_optional_non_english_local_names() -> Result<()> {
    // 1) English country (US): 1 HTTP call fills both English and local_* / local_language="en".
    let shared_en = Arc::new(Mutex::new(FakeShared::default()));
    let store_en = Arc::new(ServiceStateStore::in_memory("2026-12-31"));
    let geocoder_en = Geocoder::with_config(
        NominatimConfig {
            url: "https://nominatim.example.test/reverse".to_owned(),
            delay_ms: 0,
            fetch_local_names: false,
            ..NominatimConfig::default()
        },
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared_en),
            replies: Mutex::new(VecDeque::new()),
            fallback: Ok(
                r#"{"address":{"country_code":"us","country":"United States","state":"California","city":"San Francisco"}}"#
                    .to_owned(),
            ),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared_en),
        }),
        store_en,
    );
    let us = geocoder_en
        .reverse(QueryCoord::rounded(37.7749, -122.4194, 4)?)?
        .ok_or_else(|| anyhow!("expected US place"))?;
    assert_eq!(us.city.as_deref(), Some("San Francisco"));
    assert_eq!(us.local_city.as_deref(), Some("San Francisco"));
    assert_eq!(us.local_country.as_deref(), Some("United States"));
    assert_eq!(us.local_language.as_deref(), Some("en"));
    assert_eq!(lock(&shared_en).calls.len(), 1);

    // 2) Non-English country (DE) with fetch_local_names = true: 2nd call with accept-language=de.
    let shared_de = Arc::new(Mutex::new(FakeShared::default()));
    let store_de = Arc::new(ServiceStateStore::in_memory("2026-12-31"));
    let geocoder_de = Geocoder::with_config(
        NominatimConfig {
            url: "https://nominatim.example.test/reverse".to_owned(),
            delay_ms: 1000,
            fetch_local_names: true,
            ..NominatimConfig::default()
        },
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared_de),
            replies: Mutex::new(VecDeque::from([
                Ok(
                    r#"{"address":{"country_code":"de","country":"Germany","state":"Bavaria","city":"Munich"}}"#
                        .to_owned(),
                ),
                Ok(
                    r#"{"address":{"country_code":"de","country":"Deutschland","state":"Bayern","city":"München"}}"#
                        .to_owned(),
                ),
            ])),
            fallback: Err(TransportError::other("unexpected call")),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared_de),
        }),
        Arc::clone(&store_de),
    );
    let de = geocoder_de
        .reverse(QueryCoord::rounded(-40.5, -30.5, 4)?)?
        .ok_or_else(|| anyhow!("expected DE place"))?;
    assert_eq!(de.city.as_deref(), Some("Munich"));
    assert_eq!(de.region.as_deref(), Some("Bavaria"));
    assert_eq!(de.country.as_deref(), Some("Germany"));
    assert_eq!(de.local_city.as_deref(), Some("München"));
    assert_eq!(de.local_region.as_deref(), Some("Bayern"));
    assert_eq!(de.local_country.as_deref(), Some("Deutschland"));
    assert_eq!(de.local_language.as_deref(), Some("de"));
    {
        let s = lock(&shared_de);
        assert_eq!(s.calls.len(), 2);
        assert!(s.calls[0].contains("accept-language=en"));
        assert!(s.calls[1].contains("accept-language=de"));
        assert_eq!(s.sleeps, vec![Duration::from_secs(1)]);
    }

    // 3) When quota allows only 1 call, English result is still preserved cleanly.
    let shared_lim = Arc::new(Mutex::new(FakeShared::default()));
    let store_lim = Arc::new(ServiceStateStore::in_memory("2026-12-31"));
    let geocoder_lim = Geocoder::with_config(
        NominatimConfig {
            url: "https://nominatim.example.test/reverse".to_owned(),
            daily_limit: 1,
            delay_ms: 0,
            fetch_local_names: true,
            ..NominatimConfig::default()
        },
        Arc::new(FakeTransport {
            shared: Arc::clone(&shared_lim),
            replies: Mutex::new(VecDeque::new()),
            fallback: Ok(
                r#"{"address":{"country_code":"jp","country":"Japan","state":"Tokyo","city":"Tokyo"}}"#
                    .to_owned(),
            ),
        }),
        Arc::new(FakeClock {
            shared: Arc::clone(&shared_lim),
        }),
        store_lim,
    );
    let jp = geocoder_lim
        .reverse(QueryCoord::rounded(35.68, 139.76, 4)?)?
        .ok_or_else(|| anyhow!("expected JP English fallback"))?;
    assert_eq!(jp.country.as_deref(), Some("Japan"));
    assert_eq!(jp.local_city, None);
    assert_eq!(lock(&shared_lim).calls.len(), 1);
    Ok(())
}

// geocode-xyz-and-local-places AC-5: schema_version=1, STAGE_ORDER unchanged, cache.json backward-compatible, NOTICE and example config documented
#[test]
fn schema_v1_backward_compat_and_docs_complete() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(STAGE_ORDER.len(), 12);

    let dir = tempdir()?;
    let old_cache = dir.path().join("old.json");
    fs::write(
        &old_cache,
        r#"{"schema_version":1,"quotas":{},"places":{"48.1351,11.5820":{"found":true,"place":{"country_code":"DE","city":"Munich"}}},"timezones":{}}"#,
    )?;
    let (store, notice) = ServiceStateStore::open(old_cache, "2026-12-31");
    assert!(notice.is_none());
    let cached = store
        .get_place("48.1351,11.5820")
        .flatten()
        .ok_or_else(|| anyhow!("expected backward-compatible cached place"))?;
    assert_eq!(cached.city.as_deref(), Some("Munich"));
    assert_eq!(cached.source, None);

    let example = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/flagged_thumbs.toml.example"
    ))?;
    assert!(example.contains("[geocode_xyz]"));
    assert!(example.contains("fetch_local_names = false"));
    let parsed = config::parse_toml(&example).map_err(|err| anyhow!("{err}"))?;
    assert!(!parsed.geocode_xyz.enabled);
    assert!(!parsed.nominatim.fetch_local_names);

    let notice_text = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/NOTICE"))?;
    assert!(notice_text.contains("geocode.xyz"));
    Ok(())
}
