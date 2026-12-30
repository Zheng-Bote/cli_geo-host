mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{Document, Settings, StageId, Status, TimePrecision};
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ports::{Stage, StageContext};
use flagged_thumbs::stages::timeline::Timeline;
use jiff::Timestamp;
use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn settings_with_timezone(timezone: Option<&str>) -> Settings {
    Settings {
        no_redact: true,
        timezone: timezone.map(str::to_owned),
        ..Settings::default()
    }
}

fn run_timeline(
    name: &str,
    metadata: Option<TestMetadata>,
    modified_at: Option<SystemTime>,
    settings: Settings,
) -> Result<Document> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let bytes = match metadata {
        Some(metadata) => jpeg_with_metadata(&base, &metadata)?,
        None => strip_jpeg_metadata(&base)?,
    };
    let mut doc = Document::new(name.to_owned(), bytes, modified_at, settings.clone());
    let context = StageContext {
        settings: &settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    Metadata.run(&mut doc, &context)?;
    Timeline.run(&mut doc, &context)?;
    Ok(doc)
}

fn xmp_with_create_date(value: &str) -> String {
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:CreateDate="{value}"/></rdf:RDF></x:xmpmeta>"#
    )
}

fn system_time(rfc3339: &str) -> Result<SystemTime> {
    let parsed = rfc3339.parse::<Timestamp>()?;
    let seconds = u64::try_from(parsed.as_second()).map_err(|_| anyhow!("negative timestamp"))?;
    Ok(UNIX_EPOCH + Duration::from_secs(seconds))
}

// core-pipeline AC-24: the timeline uses the first valid source and names it in the JSON
#[test]
fn source_priority() -> Result<()> {
    let metadata = TestMetadata {
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG_1.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.status, Status::Found);
    assert_eq!(timeline.source.as_deref(), Some("exif_datetime_original"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:05:09"));
    assert_eq!(timeline.precision, Some(TimePrecision::Second));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+02:00"));

    let metadata = TestMetadata {
        date_time_digitized: Some("2025:04:02 13:04:05".to_owned()),
        offset_time_digitized: Some("-05:30".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG_2.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("exif_datetime_digitized"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2025-04-02T13:04:05"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("-05:30"));

    let metadata = TestMetadata {
        date_time: Some("2024:03:01 12:03:04".to_owned()),
        offset_time: Some("+00:00".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG_3.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("exif_datetime"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2024-03-01T12:03:04"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+00:00"));

    let metadata = TestMetadata {
        xmp: Some(xmp_with_create_date("2023-02-01T11:02:03.987+01:00")),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG_4.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("xmp_create_date"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2023-02-01T11:02:03"));
    assert_eq!(timeline.precision, Some(TimePrecision::Second));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+01:00"));

    let doc = run_timeline(
        "IMG_2022-01-02_030405.jpg",
        None,
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("file_name"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2022-01-02T03:04:05"));
    assert_eq!(timeline.precision, Some(TimePrecision::Second));
    assert_eq!(timeline.utc_offset, None);
    assert_eq!(timeline.timezone.as_deref(), Some("unknown"));

    let doc = run_timeline(
        "IMG_2022-01-02.jpg",
        None,
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("file_name"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2022-01-02"));
    assert_eq!(timeline.precision, Some(TimePrecision::Date));
    assert_eq!(timeline.utc_offset, None);
    assert_eq!(timeline.timezone.as_deref(), Some("unknown"));

    let doc = run_timeline(
        "IMG_1000000000000.jpg",
        None,
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("file_name"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2001-09-09T01:46:40"));
    assert_eq!(timeline.precision, Some(TimePrecision::Second));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+00:00"));

    for name in ["IMG_4102444800000.jpg", "IMG_19466848000000.jpg"] {
        let doc = run_timeline(name, None, None, settings_with_timezone(None))?;
        assert_eq!(doc.timeline().status, Status::Undetermined, "{name}");
    }

    let modified = system_time("2026-05-03T12:00:00Z")?;
    let doc = run_timeline(
        "IMG.jpg",
        None,
        Some(modified),
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("file_modified"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T12:00:00"));
    assert_eq!(timeline.precision, Some(TimePrecision::Second));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+00:00"));

    let metadata = TestMetadata {
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        date_time_digitized: Some("2025:04:02 13:04:05".to_owned()),
        date_time: Some("2024:03:01 12:03:04".to_owned()),
        xmp: Some(xmp_with_create_date("2023-02-01T11:02:03Z")),
        ..TestMetadata::default()
    };
    let modified = system_time("2021-01-01T00:00:00Z")?;
    let doc = run_timeline(
        "IMG_2022-01-02_030405.jpg",
        Some(metadata),
        Some(modified),
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("exif_datetime_original"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:05:09"));

    let metadata = TestMetadata {
        date_time_original: Some("0000:00:00 00:00:00".to_owned()),
        date_time_digitized: Some("2025:02:30 12:00:00".to_owned()),
        date_time: Some("2024:03:01 12:03:04".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    assert_eq!(doc.timeline().source.as_deref(), Some("exif_datetime"));
    assert_eq!(
        doc.timeline().taken_at.as_deref(),
        Some("2024-03-01T12:03:04")
    );

    let metadata = TestMetadata {
        date_time_original: Some("   ".to_owned()),
        date_time_digitized: Some("2025:13:01 12:00:00".to_owned()),
        date_time: Some("  ".to_owned()),
        xmp: Some(xmp_with_create_date("2025-13-01T10:00:00Z")),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG_2022-01-02_030405.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    assert_eq!(doc.timeline().source.as_deref(), Some("file_name"));
    assert_eq!(
        doc.timeline().taken_at.as_deref(),
        Some("2022-01-02T03:04:05")
    );

    let metadata = TestMetadata {
        xmp: Some(xmp_with_create_date("2023-02-01")),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    assert_eq!(doc.timeline().source.as_deref(), Some("xmp_create_date"));
    assert_eq!(doc.timeline().taken_at.as_deref(), Some("2023-02-01"));
    assert_eq!(doc.timeline().precision, Some(TimePrecision::Date));
    assert_eq!(doc.timeline().timezone.as_deref(), Some("unknown"));

    let metadata = TestMetadata {
        xmp: Some(xmp_with_create_date("2023-02-01T11:02Z")),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    assert_eq!(doc.timeline().source.as_deref(), Some("xmp_create_date"));
    assert_eq!(
        doc.timeline().taken_at.as_deref(),
        Some("2023-02-01T11:02:00")
    );
    assert_eq!(doc.timeline().utc_offset.as_deref(), Some("+00:00"));

    for value in ["2023", "2023-02"] {
        let metadata = TestMetadata {
            xmp: Some(xmp_with_create_date(value)),
            ..TestMetadata::default()
        };
        let doc = run_timeline(
            "IMG.jpg",
            Some(metadata),
            None,
            settings_with_timezone(None),
        )?;
        assert_eq!(
            doc.timeline().status,
            Status::Undetermined,
            "XMP value {value}"
        );
    }

    let metadata = TestMetadata {
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        offset_time_original: Some("+15:00".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "IMG.jpg",
        Some(metadata),
        None,
        settings_with_timezone(Some("+02:00")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("exif_datetime_original"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:05:09"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+02:00"));

    let metadata = TestMetadata {
        date_time_original: Some("2026:99:99 99:99:99".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "no-date-secret.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.status, Status::Undetermined);
    assert_eq!(timeline.taken_at, None);
    assert_eq!(timeline.source, None);
    let warning_count = doc
        .warnings()
        .iter()
        .filter(|warning| warning.stage == StageId::Timeline)
        .count();
    assert_eq!(warning_count, 1);
    for warning in doc.warnings() {
        assert!(!warning.message.contains("no-date-secret"));
        assert!(!warning.message.contains("2026:99:99"));
        assert!(!warning.code.contains("2026:99:99"));
    }
    Ok(())
}

// core-pipeline AC-25: a timezone is only recorded when the source or --timezone supplies one
#[test]
fn timezone_only_if_known() -> Result<()> {
    let metadata = TestMetadata {
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "photo.jpg",
        Some(metadata),
        None,
        settings_with_timezone(Some("+09:00")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:05:09"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+02:00"));
    assert!(timeline.timezone.is_none());

    let metadata = TestMetadata {
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "photo.jpg",
        Some(metadata),
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:05:09"));
    assert_eq!(timeline.utc_offset, None);
    assert_eq!(timeline.timezone.as_deref(), Some("unknown"));

    let metadata = TestMetadata {
        date_time_original: Some("2026:10:25 02:30:00".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "photo.jpg",
        Some(metadata),
        None,
        settings_with_timezone(Some("Europe/Berlin")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.status, Status::Found);
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-10-25T02:30:00"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+02:00"));
    assert_eq!(timeline.timezone.as_deref(), Some("Europe/Berlin"));

    let metadata = TestMetadata {
        date_time_original: Some("2026:03:29 02:30:00".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "photo.jpg",
        Some(metadata),
        None,
        settings_with_timezone(Some("Europe/Berlin")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.status, Status::Found);
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-03-29T02:30:00"));
    assert_eq!(timeline.utc_offset, None);
    assert_eq!(timeline.timezone.as_deref(), Some("unknown"));
    let warning_count = doc
        .warnings()
        .iter()
        .filter(|warning| warning.stage == StageId::Timeline)
        .count();
    assert_eq!(warning_count, 1);
    for warning in doc.warnings() {
        assert!(!warning.message.contains("photo.jpg"));
        assert!(!warning.message.contains("2026-03-29"));
    }

    let doc = run_timeline(
        "IMG_2026-05-03.jpg",
        None,
        None,
        settings_with_timezone(Some("Europe/Berlin")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("file_name"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03"));
    assert_eq!(timeline.precision, Some(TimePrecision::Date));
    assert_eq!(timeline.utc_offset, None);
    assert_eq!(timeline.timezone.as_deref(), Some("unknown"));

    let metadata = TestMetadata {
        xmp: Some(xmp_with_create_date("2024-06-01")),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "photo.jpg",
        Some(metadata),
        None,
        settings_with_timezone(Some("Europe/Berlin")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("xmp_create_date"));
    assert_eq!(timeline.precision, Some(TimePrecision::Date));
    assert_eq!(timeline.utc_offset, None);
    assert_eq!(timeline.timezone.as_deref(), Some("unknown"));

    let metadata = TestMetadata {
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        offset_time_original: Some("+14:01".to_owned()),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "photo.jpg",
        Some(metadata.clone()),
        None,
        settings_with_timezone(None),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:05:09"));
    assert_eq!(timeline.utc_offset, None);
    assert_eq!(timeline.timezone.as_deref(), Some("unknown"));

    let doc = run_timeline(
        "photo.jpg",
        Some(metadata.clone()),
        None,
        settings_with_timezone(Some("+05:30")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:05:09"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+05:30"));
    assert_eq!(timeline.timezone.as_deref(), Some("+05:30"));

    let doc = run_timeline(
        "photo.jpg",
        Some(metadata),
        None,
        settings_with_timezone(Some("UTC")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.utc_offset.as_deref(), Some("+00:00"));
    assert_eq!(timeline.timezone.as_deref(), Some("UTC"));

    let metadata = TestMetadata {
        xmp: Some(xmp_with_create_date("2026-05-03T14:05:09-04:00")),
        ..TestMetadata::default()
    };
    let doc = run_timeline(
        "photo.jpg",
        Some(metadata),
        None,
        settings_with_timezone(Some("Europe/Berlin")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("xmp_create_date"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:05:09"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("-04:00"));
    assert!(timeline.timezone.is_none());

    let instant = "2026-05-03T12:00:00Z".parse::<Timestamp>()?;
    let millis = instant.as_millisecond();
    let name = format!("IMG_{millis}.jpg");
    let doc = run_timeline(
        &name,
        None,
        None,
        settings_with_timezone(Some("Europe/Berlin")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("file_name"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:00:00"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+02:00"));
    assert_eq!(timeline.timezone.as_deref(), Some("Europe/Berlin"));

    let modified = system_time("2026-05-03T12:00:00Z")?;
    let doc = run_timeline(
        "photo.jpg",
        None,
        Some(modified),
        settings_with_timezone(Some("Europe/Berlin")),
    )?;
    let timeline = doc.timeline();
    assert_eq!(timeline.source.as_deref(), Some("file_modified"));
    assert_eq!(timeline.taken_at.as_deref(), Some("2026-05-03T14:00:00"));
    assert_eq!(timeline.utc_offset.as_deref(), Some("+02:00"));
    assert_eq!(timeline.timezone.as_deref(), Some("Europe/Berlin"));
    Ok(())
}
