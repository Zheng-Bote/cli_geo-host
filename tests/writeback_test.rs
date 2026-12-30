mod common;

use anyhow::{anyhow, Result};
use clap::Parser;
use common::*;
use flagged_thumbs::cli::Cli;
use flagged_thumbs::config;
use flagged_thumbs::model::{
    ImageData, ImageFormat, Settings, StageId, ThumbnailFormat, WritebackConfig, SCHEMA_VERSION,
};
use flagged_thumbs::pipeline::writeback::{self, MetadataPatch, WritebackError};
use flagged_thumbs::pipeline::{run_with, PhotoOutcome, Services, STAGE_ORDER};
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ports::{Stage, StageContext, Tag, Tagger, VisionError};
use std::fs;
use tempfile::tempdir;

struct FixedTags(Vec<Tag>);

impl Tagger for FixedTags {
    fn tags(&self, _image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        Ok(self.0.clone())
    }
}

fn find_jpeg_sos(bytes: &[u8]) -> Option<usize> {
    let mut pos = 2usize;
    while pos + 1 < bytes.len() {
        if bytes[pos] != 0xFF {
            return None;
        }
        let marker_start = pos;
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        let marker = *bytes.get(pos)?;
        pos += 1;
        if marker == 0xDA {
            return Some(marker_start);
        }
        if matches!(marker, 0x01 | 0xD0..=0xD7 | 0xD8 | 0xD9) {
            continue;
        }
        let len = usize::from(u16::from_be_bytes([*bytes.get(pos)?, *bytes.get(pos + 1)?]));
        pos += len;
    }
    None
}

fn munich_jpeg(xmp: Option<&str>) -> Result<Vec<u8>> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    jpeg_with_metadata(
        &base,
        &TestMetadata {
            make: Some("TestCam".to_owned()),
            model: Some("M1".to_owned()),
            serial_number: Some("SN-99887766".to_owned()),
            gps: Some((48.137_43, 11.575_49)),
            date_time_original: Some("2026:07:15 14:05:09".to_owned()),
            xmp: xmp.map(str::to_owned),
            ..TestMetadata::default()
        },
    )
}

// metadata-writeback AC-1: without opt-in, originals stay byte-identical
#[test]
fn originals_unchanged_by_default() -> Result<()> {
    assert!(!Settings::default().writeback.enabled);
    let parsed = config::parse_toml("").map_err(|err| anyhow!("{err}"))?;
    assert!(!parsed.writeback.enabled);

    let dir = tempdir()?;
    let root = dir.path();
    let original = munich_jpeg(None)?;
    let photo = root.join("munich.jpg");
    fs::write(&photo, &original)?;

    let settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        timezone: Some("Europe/Berlin".to_owned()),
        ..Settings::default()
    };
    let tagger = FixedTags(vec![Tag {
        label: "a city".to_owned(),
        confidence: 0.85,
    }]);
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &tagger,
        weather: None,
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(fs::read(&photo)?, original);
    Ok(())
}

// metadata-writeback AC-2: JPEG writeback injects address (en+local), timezone, flag and keywords losslessly into XMP+IPTC
#[test]
fn jpeg_writes_address_timezone_flag_and_keywords_losslessly() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let original = munich_jpeg(None)?;
    let original_sos = find_jpeg_sos(&original).ok_or_else(|| anyhow!("missing SOS"))?;
    let photo = root.join("munich.jpg");
    fs::write(&photo, &original)?;

    let cli = Cli::try_parse_from([
        "flagged_thumbs",
        "--offline",
        "--no-redact",
        "--write-original",
        "--timezone",
        "Europe/Berlin",
        "--sizes",
        "16",
        "--format",
        "jpeg",
        &path_arg(root)?,
    ])?;
    let settings = cli
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    assert!(settings.writeback.enabled);

    let tagger = FixedTags(vec![
        Tag {
            label: "a city".to_owned(),
            confidence: 0.82,
        },
        Tag {
            label: "a square".to_owned(),
            confidence: 0.44,
        },
    ]);
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &tagger,
        weather: None,
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);

    let updated = fs::read(&photo)?;
    assert_ne!(updated, original);

    // Lossless guarantee: compressed scan data from SOS to EOF is byte-identical.
    let updated_sos = find_jpeg_sos(&updated).ok_or_else(|| anyhow!("missing updated SOS"))?;
    assert_eq!(&updated[updated_sos..], &original[original_sos..]);

    // Re-reading through our own Metadata stage finds all XMP + IPTC fields and preserves EXIF.
    let mut reread = flagged_thumbs::model::Document::new(
        "munich.jpg".to_owned(),
        updated,
        None,
        Settings::default(),
    );
    let ctx = StageContext {
        settings: &Settings::default(),
        places: None,
        timezone: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };
    Metadata.run(&mut reread, &ctx)?;
    assert_eq!(reread.camera_make(), Some("TestCam"));
    assert_eq!(
        reread.exif_date_time_original(),
        Some("2026:07:15 14:05:09")
    );

    // Check serialized metadata raw XMP and IPTC.
    let record_json = serde_json::to_value(reread.photo_record(jiff::Timestamp::now()).ok());
    let _ = record_json;
    // Run a second pass without writeback to read the parsed raw XMP/IPTC via web JSON.
    let read_settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ..Settings::default()
    };
    run_with(root, &read_settings, &mut |_: &PhotoOutcome| {}, &services)?;
    let json = read_json(&root.join("web/munich.jpg.json"))?;
    let xmp_str = serde_json::to_string(&json["metadata"]["raw"]["xmp"])?;
    assert!(xmp_str.contains("Munich"), "{xmp_str}");
    assert!(xmp_str.contains("München"), "{xmp_str}");
    assert!(xmp_str.contains("Germany"), "{xmp_str}");
    assert!(xmp_str.contains("Deutschland"), "{xmp_str}");
    assert!(xmp_str.contains("Europe/Berlin"), "{xmp_str}");
    assert!(xmp_str.contains("🇩🇪"), "{xmp_str}");
    assert!(xmp_str.contains("a city"), "{xmp_str}");
    assert!(xmp_str.contains("a square"), "{xmp_str}");

    let iptc = &json["metadata"]["raw"]["iptc"];
    assert_eq!(iptc["City"], "Munich");
    assert_eq!(iptc["Province-State"], "Bavaria");
    assert_eq!(iptc["Country-PrimaryLocationCode"], "DE");
    assert_eq!(iptc["Country-PrimaryLocationName"], "Germany");
    let iptc_str = serde_json::to_string(iptc)?;
    assert!(iptc_str.contains("a city"), "{iptc_str}");
    assert!(iptc_str.contains("a square"), "{iptc_str}");
    Ok(())
}

// metadata-writeback AC-3: PNG and WebP store XMP losslessly without changing decoded pixels
#[test]
fn png_and_webp_write_xmp_losslessly() -> Result<()> {
    let patch = MetadataPatch {
        country_code: Some("DE".to_owned()),
        country: Some("Germany".to_owned()),
        state: Some("Bavaria".to_owned()),
        city: Some("Munich".to_owned()),
        country_local: Some("Deutschland".to_owned()),
        state_local: Some("Bayern".to_owned()),
        city_local: Some("München".to_owned()),
        address_english: Some("Munich, Bavaria, Germany".to_owned()),
        address_local: Some("München, Bayern, Deutschland".to_owned()),
        continent: Some("Europe".to_owned()),
        flag_unicode: Some("🇩🇪".to_owned()),
        timezone: Some("Europe/Berlin".to_owned()),
        keywords: vec!["a city".to_owned()],
        description: None,
    };

    // PNG roundtrip
    let png_orig = fs::read(fixture_path("formats/apollo11.png"))?;
    let png_before = image::load_from_memory(&png_orig)?.to_rgb8();
    let png_updated = writeback::inject_bytes(
        ImageFormat::Png,
        &png_orig,
        png_before.width(),
        png_before.height(),
        &patch,
        false,
    )?;
    let png_after = image::load_from_memory(&png_updated)?.to_rgb8();
    assert_eq!(png_before.as_raw(), png_after.as_raw());
    let png_text = String::from_utf8_lossy(&png_updated);
    assert!(png_text.contains("XML:com.adobe.xmp"));
    assert!(png_text.contains("Europe/Berlin"));
    assert!(png_text.contains("München, Bayern, Deutschland"));
    assert!(png_text.contains("🇩🇪"));

    // WebP roundtrip
    let webp_orig = fs::read(fixture_path("formats/apollo11.webp"))?;
    let webp_before = image::load_from_memory(&webp_orig)?.to_rgb8();
    let webp_updated = writeback::inject_bytes(
        ImageFormat::Webp,
        &webp_orig,
        webp_before.width(),
        webp_before.height(),
        &patch,
        false,
    )?;
    let webp_after = image::load_from_memory(&webp_updated)?.to_rgb8();
    assert_eq!(webp_before.as_raw(), webp_after.as_raw());
    let webp_text = String::from_utf8_lossy(&webp_updated);
    assert!(webp_text.contains("XMP "));
    assert!(webp_text.contains("Europe/Berlin"));
    assert!(webp_text.contains("Munich, Bavaria, Germany"));
    assert!(webp_text.contains("a city"));
    Ok(())
}

// metadata-writeback AC-4: overwrite=false preserves existing tags and merges keywords; overwrite=true updates them
#[test]
fn overwrite_false_preserves_existing_and_merges_keywords() -> Result<()> {
    let existing_xmp = concat!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">"#,
        r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#,
        r#"<rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" xmp:CreateDate="2025-05-01T10:00:00+02:00">"#,
        r#"<photoshop:City>ExistingCity</photoshop:City>"#,
        r#"<dc:subject><rdf:Bag><rdf:li>vacation</rdf:li><rdf:li>a city</rdf:li></rdf:Bag></dc:subject>"#,
        r#"</rdf:Description></rdf:RDF></x:xmpmeta>"#
    );
    let orig = munich_jpeg(Some(existing_xmp))?;
    let patch = MetadataPatch {
        city: Some("NewCity".to_owned()),
        timezone: Some("Europe/Berlin".to_owned()),
        keywords: vec!["a city".to_owned(), "a tower".to_owned()],
        ..MetadataPatch::default()
    };

    // overwrite = false keeps ExistingCity, keeps xmp:CreateDate, adds Timezone, deduplicates keywords.
    let preserved = writeback::inject_bytes(ImageFormat::Jpeg, &orig, 64, 64, &patch, false)?;
    let text_preserved = String::from_utf8_lossy(&preserved);
    assert!(text_preserved.contains("ExistingCity"));
    assert!(!text_preserved.contains("NewCity"));
    assert!(text_preserved.contains("2025-05-01T10:00:00+02:00"));
    assert!(text_preserved.contains("Europe/Berlin"));
    assert!(text_preserved.contains("vacation"));
    assert!(text_preserved.contains("a tower"));
    assert_eq!(text_preserved.matches("<rdf:li>a city</rdf:li>").count(), 1);

    // overwrite = true replaces ExistingCity with NewCity and replaces keywords while keeping foreign xmp:CreateDate.
    let overwritten = writeback::inject_bytes(ImageFormat::Jpeg, &orig, 64, 64, &patch, true)?;
    let text_over = String::from_utf8_lossy(&overwritten);
    assert!(!text_over.contains("ExistingCity"));
    assert!(text_over.contains("NewCity"));
    assert!(text_over.contains("2025-05-01T10:00:00+02:00"));
    assert!(!text_over.contains("<rdf:li>vacation</rdf:li>"));
    assert!(text_over.contains("<rdf:li>a tower</rdf:li>"));
    Ok(())
}

// metadata-writeback AC-5: category toggles control which groups are written and unknown timezone is never written
#[test]
fn category_toggles_and_unknown_timezone_skipped() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let original = munich_jpeg(None)?;
    let photo = root.join("munich.jpg");
    fs::write(&photo, &original)?;

    let cfg = WritebackConfig {
        enabled: true,
        address: false,
        timezone: true,
        country_flag: true,
        keywords: false,
        description: false,
        overwrite: false,
    };
    // No --timezone and no EXIF offset => timeline.timezone is "unknown" => must NOT be written.
    let settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        writeback: cfg,
        ..Settings::default()
    };
    let tagger = FixedTags(vec![Tag {
        label: "a car".to_owned(),
        confidence: 0.9,
    }]);
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &tagger,
        weather: None,
        timezone: None,
        description: None,
    };
    run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    let updated = fs::read(&photo)?;
    let text = String::from_utf8_lossy(&updated);
    assert!(text.contains("🇩🇪"));
    assert!(text.contains("Europe"));
    assert!(!text.contains("photoshop:Timezone"));
    assert!(!text.contains("unknown"));
    assert!(!text.contains("dc:AddressEnglish"));
    assert!(!text.contains("a car"));
    Ok(())
}

// metadata-writeback AC-6: unsupported formats stay byte-identical and warn without failing the photo
#[test]
fn unsupported_format_warns_without_modifying_or_failing() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let tiff_path = root.join("photo.tiff");
    copy_fixture("formats/apollo11.tiff", &tiff_path)?;
    let orig = fs::read(&tiff_path)?;

    let settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        timezone: Some("Europe/Berlin".to_owned()),
        writeback: WritebackConfig {
            enabled: true,
            ..WritebackConfig::default()
        },
        ..Settings::default()
    };
    let tagger = FixedTags(vec![Tag {
        label: "a rocket".to_owned(),
        confidence: 0.9,
    }]);
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &tagger,
        weather: None,
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);
    assert_eq!(fs::read(&tiff_path)?, orig);

    let json = read_json(&root.join("web/photo.tiff.json"))?;
    let warnings = json["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings not array"))?;
    assert!(warnings
        .iter()
        .any(|w| w["code"] == "writeback_unsupported_format"));
    Ok(())
}

// metadata-writeback AC-7: symlinks are rejected without touching target and file permissions are preserved
#[test]
fn symlink_rejected_and_permissions_preserved() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let real_photo = root.join("real.jpg");
    let orig = munich_jpeg(None)?;
    fs::write(&real_photo, &orig)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&real_photo, fs::Permissions::from_mode(0o640))?;

        let link = root.join("link.jpg");
        std::os::unix::fs::symlink(&real_photo, &link)?;

        let settings = Settings {
            offline: true,
            no_redact: true,
            sizes: vec![16],
            thumbnail_format: ThumbnailFormat::Jpeg,
            timezone: Some("Europe/Berlin".to_owned()),
            writeback: WritebackConfig {
                enabled: true,
                ..WritebackConfig::default()
            },
            ..Settings::default()
        };
        let mut doc = flagged_thumbs::model::Document::new(
            "link.jpg".to_owned(),
            orig.clone(),
            None,
            settings.clone(),
        );
        let ctx = StageContext {
            settings: &settings,
            places: None,
            timezone: None,
            text: &NO_TEXT,
            faces: &NO_FACES,
            tagger: &NO_TAGS,
            weather: None,
        };
        flagged_thumbs::stages::metadata::Metadata.run(&mut doc, &ctx)?;
        flagged_thumbs::stages::image_convert::ImageConvert.run(&mut doc, &ctx)?;
        flagged_thumbs::stages::reversegeo::ReverseGeo.run(&mut doc, &ctx)?;
        flagged_thumbs::stages::countryflag::CountryFlag.run(&mut doc, &ctx)?;
        flagged_thumbs::stages::timeline::Timeline.run(&mut doc, &ctx)?;

        let err = writeback::apply(&link, &doc).err();
        assert_eq!(err, Some(WritebackError::Symlink));
        assert_eq!(fs::read(&real_photo)?, orig);

        // Applying directly to real_photo succeeds and preserves mode 0640.
        let wrote = writeback::apply(&real_photo, &doc)?;
        assert!(wrote);
        let mode = fs::metadata(&real_photo)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
    }
    Ok(())
}

// metadata-writeback AC-8: web JSON remains sanitized (no serials/paths) and keeps schema_version 1 and STAGE_ORDER
#[test]
fn web_json_stays_sanitized_and_schema_v1() -> Result<()> {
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

    let dir = tempdir()?;
    let root = dir.path();
    let photo = root.join("munich.jpg");
    fs::write(&photo, munich_jpeg(None)?)?;

    let settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        timezone: Some("Europe/Berlin".to_owned()),
        writeback: WritebackConfig {
            enabled: true,
            ..WritebackConfig::default()
        },
        ..Settings::default()
    };
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: None,
    };
    run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;

    let json = read_json(&root.join("web/munich.jpg.json"))?;
    assert_eq!(json["schema_version"], 1);
    let raw_json = serde_json::to_string(&json)?;
    assert!(!raw_json.contains("SN-99887766"));
    assert!(!raw_json.contains(&root.display().to_string()));
    assert_eq!(json["location"]["latitude"], 48.14);
    assert_eq!(json["location"]["longitude"], 11.58);
    Ok(())
}
