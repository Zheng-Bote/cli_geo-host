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
use flagged_thumbs::stages::ports::{
    QueryCoord, Stage, StageContext, Tag, Tagger, UtcHour, VisionError, Weather, WeatherError,
    WeatherService,
};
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
        ..MetadataPatch::default()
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
        copyright: false,
        weather: false,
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

struct FixedWeather(Weather);

impl WeatherService for FixedWeather {
    fn at(&self, _at: QueryCoord, _hour: UtcHour) -> Result<Option<Weather>, WeatherError> {
        Ok(Some(self.0.clone()))
    }
}

// metadata-writeback-extensions AC-1: --copyright and [copyright].notice populate JSON copyright and sanitize sensitive values
#[test]
fn copyright_cli_and_config_populate_json_and_sanitize() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = root.join("shot.jpg");
    fs::write(&photo, munich_jpeg(None)?)?;
    let cfg_path = root.join("flagged_thumbs.toml");
    fs::write(&cfg_path, "[copyright]\nnotice = \"© 2026 Config Owner\"\n")?;

    // Config-only copyright populates JSON with source = "config".
    let cli_cfg = Cli::try_parse_from([
        "flagged_thumbs",
        "--offline",
        "--no-redact",
        "--config",
        &path_arg(&cfg_path)?,
        "--sizes",
        "16",
        "--format",
        "jpeg",
        &path_arg(&photo)?,
    ])?;
    let settings_cfg = cli_cfg.settings().map_err(|err| anyhow!("{err}"))?;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: None,
    };
    run_with(root, &settings_cfg, &mut |_: &PhotoOutcome| {}, &services)?;
    let json = read_json(&root.join("web/shot.jpg.json"))?;
    assert_eq!(json["copyright"]["status"], "found");
    assert_eq!(json["copyright"]["text"], "© 2026 Config Owner");
    assert_eq!(json["copyright"]["source"], "config");

    // Explicit CLI --copyright overrides [copyright].notice with source = "cli".
    let cli_override = Cli::try_parse_from([
        "flagged_thumbs",
        "--offline",
        "--no-redact",
        "--config",
        &path_arg(&cfg_path)?,
        "--copyright",
        "© 2026 CLI Owner",
        "--sizes",
        "16",
        "--format",
        "jpeg",
        &path_arg(&photo)?,
    ])?;
    let settings_cli = cli_override.settings().map_err(|err| anyhow!("{err}"))?;
    run_with(root, &settings_cli, &mut |_: &PhotoOutcome| {}, &services)?;
    let json = read_json(&root.join("web/shot.jpg.json"))?;
    assert_eq!(json["copyright"]["status"], "found");
    assert_eq!(json["copyright"]["text"], "© 2026 CLI Owner");
    assert_eq!(json["copyright"]["source"], "cli");

    // Empty or control-character copyright is rejected by CLI validation.
    let bad_cli =
        Cli::try_parse_from(["flagged_thumbs", "--copyright", "   ", &path_arg(&photo)?])?;
    assert!(bad_cli.settings_with_defaults(&[], None).is_err());

    // Copyright leaking a camera serial number from the photo is sanitized out of JSON.
    let leaked_cli = Cli::try_parse_from([
        "flagged_thumbs",
        "--offline",
        "--no-redact",
        "--copyright",
        "Owner SN-99887766",
        "--sizes",
        "16",
        "--format",
        "jpeg",
        &path_arg(&photo)?,
    ])?;
    let settings_leaked = leaked_cli
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    run_with(
        root,
        &settings_leaked,
        &mut |_: &PhotoOutcome| {},
        &services,
    )?;
    let json = read_json(&root.join("web/shot.jpg.json"))?;
    assert_eq!(json["copyright"]["status"], "none");
    assert!(!serde_json::to_string(&json)?.contains("SN-99887766"));
    Ok(())
}

// metadata-writeback-extensions AC-2: copyright writes and overwrites EXIF (0x8298), IPTC (2:116) and XMP (dc:rights + plus:CopyrightOwner) losslessly
#[test]
fn copyright_writes_and_overwrites_exif_iptc_and_xmp() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let old_xmp = concat!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">"#,
        r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#,
        r#"<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:plus="http://ns.useplus.org/ldf/xmp/1.0/">"#,
        r#"<dc:rights><rdf:Alt><rdf:li xml:lang="x-default">Old XMP Owner</rdf:li></rdf:Alt></dc:rights>"#,
        r#"<plus:CopyrightOwner><rdf:Seq><rdf:li rdf:parseType="Resource"><plus:CopyrightOwnerName>Old PLUS Owner</plus:CopyrightOwnerName></rdf:li></rdf:Seq></plus:CopyrightOwner>"#,
        r#"</rdf:Description></rdf:RDF></x:xmpmeta>"#
    );
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let orig = jpeg_with_metadata(
        &base,
        &TestMetadata {
            make: Some("TestCam".to_owned()),
            model: Some("M1".to_owned()),
            gps: Some((48.137_43, 11.575_49)),
            date_time_original: Some("2026:07:15 14:05:09".to_owned()),
            iptc: vec![(2, 116, b"Old IPTC Owner".to_vec())],
            xmp: Some(old_xmp.to_owned()),
            ..TestMetadata::default()
        },
    )?;
    let orig_sos = find_jpeg_sos(&orig).ok_or_else(|| anyhow!("missing SOS"))?;
    let photo = root.join("copy.jpg");
    fs::write(&photo, &orig)?;

    let cli = Cli::try_parse_from([
        "flagged_thumbs",
        "--offline",
        "--no-redact",
        "--write-original",
        "--write-overwrite",
        "--copyright",
        "© 2026 New Rights Holder",
        "--sizes",
        "16",
        "--format",
        "jpeg",
        &path_arg(root)?,
    ])?;
    let settings = cli
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: None,
    };
    run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;

    let updated = fs::read(&photo)?;
    let updated_sos = find_jpeg_sos(&updated).ok_or_else(|| anyhow!("missing updated SOS"))?;
    assert_eq!(&updated[updated_sos..], &orig[orig_sos..]);

    // Verify EXIF Copyright (0x8298) + preserved existing EXIF fields using kamadak-exif directly.
    let exif_copyright_text = |bytes: &[u8]| -> Result<String> {
        let mut cursor = std::io::Cursor::new(bytes);
        let exif = exif::Reader::new().read_from_container(&mut cursor)?;
        let field = exif
            .get_field(exif::Tag::Copyright, exif::In::PRIMARY)
            .ok_or_else(|| anyhow!("missing EXIF Copyright"))?;
        match &field.value {
            exif::Value::Ascii(vals) => {
                let raw = vals
                    .first()
                    .ok_or_else(|| anyhow!("empty EXIF Copyright"))?;
                Ok(String::from_utf8_lossy(raw)
                    .trim_end_matches('\0')
                    .to_owned())
            }
            other => Err(anyhow!("unexpected EXIF Copyright value: {other:?}")),
        }
    };
    assert_eq!(exif_copyright_text(&updated)?, "© 2026 New Rights Holder");
    let mut cursor = std::io::Cursor::new(&updated);
    let exif = exif::Reader::new().read_from_container(&mut cursor)?;
    assert!(exif.get_field(exif::Tag::Make, exif::In::PRIMARY).is_some());
    assert!(exif
        .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        .is_some());
    assert!(exif
        .get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY)
        .is_some());

    // Run a read-only second pass to verify EXIF, IPTC and XMP were all updated cleanly.
    let read_settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ..Settings::default()
    };
    run_with(root, &read_settings, &mut |_: &PhotoOutcome| {}, &services)?;
    let json = read_json(&root.join("web/copy.jpg.json"))?;
    assert_eq!(json["copyright"]["status"], "found");
    assert_eq!(json["copyright"]["text"], "© 2026 New Rights Holder");
    assert_eq!(json["copyright"]["source"], "metadata");
    assert_eq!(
        json["metadata"]["raw"]["exif"]["Copyright"],
        "© 2026 New Rights Holder"
    );
    assert_eq!(
        json["metadata"]["raw"]["iptc"]["CopyrightNotice"],
        "© 2026 New Rights Holder"
    );
    let xmp_str = serde_json::to_string(&json["metadata"]["raw"]["xmp"])?;
    assert!(xmp_str.contains("© 2026 New Rights Holder"), "{xmp_str}");
    assert!(!xmp_str.contains("Old XMP Owner"), "{xmp_str}");
    assert!(!xmp_str.contains("Old PLUS Owner"), "{xmp_str}");

    // Second overwrite on an already-present EXIF 0x8298 tag updates it cleanly in-place/append.
    let patch2 = MetadataPatch {
        copyright: Some("© 2027 Updated Longer Copyright Notice".to_owned()),
        copyright_overwrite: true,
        ..MetadataPatch::default()
    };
    let updated2 = writeback::inject_bytes(ImageFormat::Jpeg, &updated, 64, 64, &patch2, true)?;
    assert_eq!(
        exif_copyright_text(&updated2)?,
        "© 2027 Updated Longer Copyright Notice"
    );

    // PNG and WebP also receive EXIF eXIf/EXIF + XMP copyright losslessly.
    for (fixture, fmt) in [
        ("formats/apollo11.png", ImageFormat::Png),
        ("formats/apollo11.webp", ImageFormat::Webp),
    ] {
        let bytes = fs::read(fixture_path(fixture))?;
        let before = image::load_from_memory(&bytes)?.to_rgb8();
        let patched =
            writeback::inject_bytes(fmt, &bytes, before.width(), before.height(), &patch2, true)?;
        let after = image::load_from_memory(&patched)?.to_rgb8();
        assert_eq!(before.as_raw(), after.as_raw());
        assert_eq!(
            exif_copyright_text(&patched)?,
            "© 2027 Updated Longer Copyright Notice"
        );
    }
    Ok(())
}

// metadata-writeback-extensions AC-3: address_english and address_local appear in JSON and match XMP writeback
#[test]
fn address_english_and_local_match_between_json_and_xmp() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = root.join("munich.jpg");
    fs::write(&photo, munich_jpeg(None)?)?;

    let settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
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
    assert_eq!(
        json["location"]["place"]["address_english"],
        "Munich, Bavaria, Germany"
    );
    assert_eq!(
        json["location"]["place"]["address_local"],
        "München, Bayern, Deutschland"
    );

    let updated = String::from_utf8_lossy(&fs::read(&photo)?).into_owned();
    assert!(updated.contains("<dc:AddressEnglish>Munich, Bavaria, Germany</dc:AddressEnglish>"));
    assert!(updated.contains("<dc:AddressLocal>München, Bayern, Deutschland</dc:AddressLocal>"));
    Ok(())
}

// metadata-writeback-extensions AC-4: namespace-aware XMP merging protects foreign namespaces and overwrite=true replaces non-English photoshop places
#[test]
fn namespace_aware_xmp_and_overwrite_fixes_non_english_places() -> Result<()> {
    let foreign_and_german_xmp = concat!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">"#,
        r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#,
        r#"<rdf:Description rdf:about="" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/" xmlns:Iptc4xmpCore="http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/">"#,
        r#"<Iptc4xmpExt:City>FremdStadt</Iptc4xmpExt:City>"#,
        r#"<Iptc4xmpCore:CountryCode>XX</Iptc4xmpCore:CountryCode>"#,
        r#"</rdf:Description></rdf:RDF></x:xmpmeta>"#
    );
    let orig_foreign = munich_jpeg(Some(foreign_and_german_xmp))?;
    let patch = MetadataPatch {
        country_code: Some("DE".to_owned()),
        country: Some("Germany".to_owned()),
        state: Some("Bavaria".to_owned()),
        city: Some("Munich".to_owned()),
        country_local: Some("Deutschland".to_owned()),
        state_local: Some("Bayern".to_owned()),
        city_local: Some("München".to_owned()),
        ..MetadataPatch::default()
    };

    // Even with overwrite = false, Iptc4xmpExt:City and Iptc4xmpCore:CountryCode must NOT block photoshop:City or dc:CountryCode.
    let merged_no_overwrite =
        writeback::inject_bytes(ImageFormat::Jpeg, &orig_foreign, 64, 64, &patch, false)?;
    let text_no_over = String::from_utf8_lossy(&merged_no_overwrite);
    assert!(text_no_over.contains("<photoshop:City>Munich</photoshop:City>"));
    assert!(text_no_over.contains("<dc:CountryCode>DE</dc:CountryCode>"));
    assert!(text_no_over.contains("<Iptc4xmpExt:City>FremdStadt</Iptc4xmpExt:City>"));
    assert!(text_no_over.contains("<Iptc4xmpCore:CountryCode>XX</Iptc4xmpCore:CountryCode>"));

    // Existing German photoshop:City/State/Country plus foreign Iptc4xmpExt:City: overwrite=true replaces only photoshop:*, keeping Iptc4xmpExt:City intact.
    let german_ps_xmp = concat!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">"#,
        r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#,
        r#"<rdf:Description rdf:about="" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/" photoshop:City="München" photoshop:State="Bayern" photoshop:Country="Deutschland">"#,
        r#"<Iptc4xmpExt:City>FremdStadt</Iptc4xmpExt:City>"#,
        r#"</rdf:Description></rdf:RDF></x:xmpmeta>"#
    );
    let orig_german = munich_jpeg(Some(german_ps_xmp))?;
    let overwritten =
        writeback::inject_bytes(ImageFormat::Jpeg, &orig_german, 64, 64, &patch, true)?;
    let text_over = String::from_utf8_lossy(&overwritten);
    assert!(text_over.contains("<photoshop:City>Munich</photoshop:City>"));
    assert!(text_over.contains("<photoshop:State>Bavaria</photoshop:State>"));
    assert!(text_over.contains("<photoshop:Country>Germany</photoshop:Country>"));
    assert!(text_over.contains("<photoshop:CityLocal>München</photoshop:CityLocal>"));
    assert!(text_over.contains("<photoshop:StateLocal>Bayern</photoshop:StateLocal>"));
    assert!(text_over.contains("<photoshop:CountryLocal>Deutschland</photoshop:CountryLocal>"));
    assert!(!text_over.contains(r#"photoshop:City="München""#));
    assert!(!text_over.contains(r#"photoshop:Country="Deutschland""#));
    assert!(text_over.contains("<Iptc4xmpExt:City>FremdStadt</Iptc4xmpExt:City>"));
    Ok(())
}

// metadata-writeback-extensions AC-5: weather=true writes Xmp.weather.* into JPEG, PNG and WebP when writeback.weather is enabled
#[test]
fn weather_writeback_writes_xmp_when_enabled() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = root.join("sunny.jpg");
    fs::write(&photo, munich_jpeg(None)?)?;

    let weather_service = FixedWeather(Weather {
        temperature_c: Some(23.4),
        wmo_code: Some(2),
        humidity_percent: Some(62),
        precipitation_mm: Some(0.0),
        is_day: Some(true),
    });
    let settings = Settings {
        offline: false,
        no_redact: true,
        weather: true,
        timezone: Some("Europe/Berlin".to_owned()),
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        writeback: WritebackConfig {
            enabled: true,
            weather: true,
            ..WritebackConfig::default()
        },
        ..Settings::default()
    };
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&weather_service),
        timezone: None,
        description: None,
    };
    run_with(root, &settings, &mut |_: &PhotoOutcome| {}, &services)?;

    let updated = String::from_utf8_lossy(&fs::read(&photo)?).into_owned();
    assert!(updated.contains("xmlns:weather=\"https://flagged-thumbs.local/ns/weather/1.0/\""));
    assert!(updated.contains("<weather:TemperatureC>23.4</weather:TemperatureC>"));
    assert!(updated.contains("<weather:Condition>Partly cloudy</weather:Condition>"));
    assert!(updated.contains("<weather:WmoCode>2</weather:WmoCode>"));
    assert!(updated.contains("<weather:Emoji>⛅</weather:Emoji>"));
    assert!(updated.contains("<weather:HumidityPercent>62</weather:HumidityPercent>"));
    assert!(updated.contains("<weather:PrecipitationMm>0.0</weather:PrecipitationMm>"));
    assert!(updated.contains("<weather:Source>open-meteo</weather:Source>"));
    assert!(updated.contains("<weather:License>CC BY 4.0</weather:License>"));

    // With writeback.weather = false, no weather:* tags are written.
    let dir_off = tempdir()?;
    let photo_off = dir_off.path().join("off.jpg");
    fs::write(&photo_off, munich_jpeg(None)?)?;
    let mut settings_off = settings.clone();
    settings_off.writeback.weather = false;
    run_with(
        dir_off.path(),
        &settings_off,
        &mut |_: &PhotoOutcome| {},
        &services,
    )?;
    let off_text = String::from_utf8_lossy(&fs::read(&photo_off)?).into_owned();
    assert!(!off_text.contains("weather:TemperatureC"));
    Ok(())
}

// metadata-writeback-extensions AC-8: schema_version remains 1, STAGE_ORDER unchanged, and flagged_thumbs.toml.example documents copyright & weather writeback
#[test]
fn extensions_keep_schema_v1_and_example_config() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(STAGE_ORDER.len(), 12);
    let example = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/flagged_thumbs.toml.example"
    ))?;
    assert!(example.contains("[copyright]"));
    assert!(example.contains("copyright = true"));
    assert!(example.contains("weather = true"));
    let parsed = config::parse_toml(&example).map_err(|err| anyhow!("{err}"))?;
    assert_eq!(parsed.copyright.notice, None);
    assert!(parsed.writeback.copyright);
    assert!(parsed.writeback.weather);
    Ok(())
}

// country-details-offline AC-3: country_flag writeback writes Xmp.photoshop.Cca3 and Xmp.photoshop.Capital losslessly across JPEG, PNG and WebP
#[test]
fn country_flag_writeback_writes_cca3_and_capital() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = root.join("munich.jpg");
    fs::write(&photo, munich_jpeg(None)?)?;

    let settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        writeback: WritebackConfig {
            enabled: true,
            country_flag: true,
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

    let text = String::from_utf8_lossy(&fs::read(&photo)?).into_owned();
    assert!(text.contains("<photoshop:Cca3>DEU</photoshop:Cca3>"));
    assert!(text.contains("<photoshop:Capital>Berlin</photoshop:Capital>"));

    // PNG and WebP receive Cca3 + Capital, and absent Capital (e.g. AQ) emits no empty tag.
    let patch_aq = MetadataPatch {
        country_code: Some("AQ".to_owned()),
        cca3: Some("ATA".to_owned()),
        capital: None,
        ..MetadataPatch::default()
    };
    for (fixture, fmt) in [
        ("formats/apollo11.png", ImageFormat::Png),
        ("formats/apollo11.webp", ImageFormat::Webp),
    ] {
        let orig = fs::read(fixture_path(fixture))?;
        let before = image::load_from_memory(&orig)?.to_rgb8();
        let patched = writeback::inject_bytes(
            fmt,
            &orig,
            before.width(),
            before.height(),
            &patch_aq,
            false,
        )?;
        let after = image::load_from_memory(&patched)?.to_rgb8();
        assert_eq!(before.as_raw(), after.as_raw());
        let raw = String::from_utf8_lossy(&patched);
        assert!(raw.contains("<photoshop:Cca3>ATA</photoshop:Cca3>"));
        assert!(!raw.contains("photoshop:Capital"));
    }

    // With country_flag = false, neither Cca3 nor Capital is written.
    let dir_off = tempdir()?;
    let photo_off = dir_off.path().join("off.jpg");
    fs::write(&photo_off, munich_jpeg(None)?)?;
    let mut settings_off = settings.clone();
    settings_off.writeback.country_flag = false;
    run_with(
        dir_off.path(),
        &settings_off,
        &mut |_: &PhotoOutcome| {},
        &services,
    )?;
    let raw_off = String::from_utf8_lossy(&fs::read(&photo_off)?).into_owned();
    assert!(!raw_off.contains("photoshop:Cca3"));
    assert!(!raw_off.contains("photoshop:Capital"));
    Ok(())
}

// heif-xmp-writeback AC-1: metadata extracts XMP from HEIF/HEIC ISOBMFF mime item and applies privacy cleanup
#[test]
fn heic_reads_xmp_and_applies_cleanup() -> Result<()> {
    let orig = fs::read(fixture_path("formats/apollo11.heic"))?;
    let patch = MetadataPatch {
        city: Some("Munich".to_owned()),
        country: Some("Germany".to_owned()),
        address_english: Some("Munich, Bavaria, Germany".to_owned()),
        description: Some("Historische Aufnahme".to_owned()),
        copyright: Some("© 2026 HEIC Rights".to_owned()),
        ..MetadataPatch::default()
    };
    let with_xmp = writeback::inject_bytes(ImageFormat::Heic, &orig, 640, 503, &patch, true)?;

    let mut doc = flagged_thumbs::model::Document::new(
        "apollo11.heic".to_owned(),
        with_xmp,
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
    Metadata.run(&mut doc, &ctx)?;
    assert_eq!(
        doc.description().text.as_deref(),
        Some("Historische Aufnahme")
    );
    assert_eq!(doc.description().source.as_deref(), Some("metadata"));
    assert_eq!(doc.copyright().text.as_deref(), Some("© 2026 HEIC Rights"));
    assert_eq!(doc.copyright().source.as_deref(), Some("metadata"));

    // Verify cleanup drops absolute paths embedded in HEIC XMP.
    let leaky = MetadataPatch {
        description: Some("/Users/secret/private.heic".to_owned()),
        ..MetadataPatch::default()
    };
    let with_leaky = writeback::inject_bytes(ImageFormat::Heic, &orig, 640, 503, &leaky, true)?;
    let mut doc_leaky = flagged_thumbs::model::Document::new(
        "apollo11.heic".to_owned(),
        with_leaky,
        None,
        Settings::default(),
    );
    Metadata.run(&mut doc_leaky, &ctx)?;
    assert_eq!(doc_leaky.description().text, None);
    Ok(())
}

// heif-xmp-writeback AC-2: HEIC writeback injects XMP (address, flag/cca3/capital, timezone, keywords, description, weather) and EXIF Copyright losslessly with identical decoded HEVC pixels
#[test]
fn heic_writes_xmp_and_exif_copyright_losslessly() -> Result<()> {
    for fixture in ["formats/apollo11.heic", "formats/apollo11-icc.heic"] {
        let orig = fs::read(fixture_path(fixture))?;
        let decode_opts = heic_rs::DecodeOptions::default()
            .with_layout(heic_rs::PixelLayout::Rgb8)
            .with_transforms(true)
            .with_threads(Some(1));
        let before = heic_rs::decode(&orig, &decode_opts)
            .map_err(|e| anyhow!("decode before {fixture}: {e}"))?;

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
            cca3: Some("DEU".to_owned()),
            capital: Some("Berlin".to_owned()),
            flag_unicode: Some("🇩🇪".to_owned()),
            timezone: Some("Europe/Berlin".to_owned()),
            keywords: vec!["a city".to_owned(), "a rocket".to_owned()],
            description: Some("HEIC Testbeschreibung".to_owned()),
            copyright: Some("© 2026 HEIC Owner".to_owned()),
            copyright_overwrite: true,
            weather_hour: Some("2026-07-15T12:00:00Z".to_owned()),
            weather_temperature_c: Some("22.5".to_owned()),
            weather_condition: Some("Clear sky".to_owned()),
            weather_wmo_code: Some("0".to_owned()),
            weather_emoji: Some("☀️".to_owned()),
            weather_source: Some("open-meteo".to_owned()),
            weather_license: Some("CC BY 4.0".to_owned()),
            ..MetadataPatch::default()
        };

        let updated = writeback::inject_bytes(
            ImageFormat::Heic,
            &orig,
            before.width,
            before.height,
            &patch,
            true,
        )?;
        assert_ne!(updated, orig);

        // Decoded HEVC pixels remain bit-identical.
        let after = heic_rs::decode(&updated, &decode_opts)
            .map_err(|e| anyhow!("decode after {fixture}: {e}"))?;
        assert_eq!(before.width, after.width);
        assert_eq!(before.height, after.height);
        assert_eq!(before.data, after.data);

        // EXIF Copyright (0x8298) AND existing EXIF Software/DateTime are readable via kamadak-exif.
        let mut cur = std::io::Cursor::new(&updated);
        let exif = exif::Reader::new().read_from_container(&mut cur)?;
        let copyright_field = exif
            .get_field(exif::Tag::Copyright, exif::In::PRIMARY)
            .ok_or_else(|| anyhow!("missing EXIF Copyright in {fixture}"))?;
        match &copyright_field.value {
            exif::Value::Ascii(vals) => {
                let raw = vals
                    .first()
                    .ok_or_else(|| anyhow!("empty EXIF Copyright"))?;
                assert_eq!(
                    String::from_utf8_lossy(raw).trim_end_matches('\0'),
                    "© 2026 HEIC Owner"
                );
            }
            other => return Err(anyhow!("unexpected EXIF Copyright value: {other:?}")),
        }
        assert!(exif
            .get_field(exif::Tag::Software, exif::In::PRIMARY)
            .is_some());

        // All XMP fields present in container.
        let raw_text = String::from_utf8_lossy(&updated);
        for needle in [
            "<photoshop:City>Munich</photoshop:City>",
            "<photoshop:Cca3>DEU</photoshop:Cca3>",
            "<photoshop:Capital>Berlin</photoshop:Capital>",
            "<photoshop:Timezone>Europe/Berlin</photoshop:Timezone>",
            "<dc:AddressEnglish>Munich, Bavaria, Germany</dc:AddressEnglish>",
            "<dc:AddressLocal>München, Bayern, Deutschland</dc:AddressLocal>",
            "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">HEIC Testbeschreibung</rdf:li></rdf:Alt></dc:description>",
            "<dc:rights><rdf:Alt><rdf:li xml:lang=\"x-default\">© 2026 HEIC Owner</rdf:li></rdf:Alt></dc:rights>",
            "<weather:TemperatureC>22.5</weather:TemperatureC>",
        ] {
            assert!(raw_text.contains(needle), "missing {needle} in {fixture}");
        }
    }
    Ok(())
}

// heif-xmp-writeback AC-3: overwrite=false preserves existing tags & merges keywords in HEIC; overwrite=true updates managed tags namespace-accurately
#[test]
fn heic_overwrite_false_and_true_preserve_foreign_tags() -> Result<()> {
    let orig = fs::read(fixture_path("formats/apollo11.heic"))?;
    let initial = MetadataPatch {
        city: Some("München".to_owned()),
        country: Some("Deutschland".to_owned()),
        keywords: vec!["vacation".to_owned(), "a city".to_owned()],
        copyright: Some("Old Owner".to_owned()),
        copyright_overwrite: true,
        ..MetadataPatch::default()
    };
    let seeded = writeback::inject_bytes(ImageFormat::Heic, &orig, 640, 503, &initial, true)?;

    let second = MetadataPatch {
        city: Some("Munich".to_owned()),
        country: Some("Germany".to_owned()),
        timezone: Some("Europe/Berlin".to_owned()),
        keywords: vec!["a city".to_owned(), "a tower".to_owned()],
        copyright: Some("New Owner".to_owned()),
        copyright_overwrite: false,
        ..MetadataPatch::default()
    };

    // overwrite = false preserves München, Deutschland, Old Owner, merges keywords deduplicated, adds Timezone.
    let kept = writeback::inject_bytes(ImageFormat::Heic, &seeded, 640, 503, &second, false)?;
    let kept_text = String::from_utf8_lossy(&kept);
    assert!(kept_text.contains("<photoshop:City>München</photoshop:City>"));
    assert!(kept_text.contains("<photoshop:Timezone>Europe/Berlin</photoshop:Timezone>"));
    assert!(kept_text.contains("<rdf:li>vacation</rdf:li>"));
    assert!(kept_text.contains("<rdf:li>a tower</rdf:li>"));

    // overwrite = true replaces City/Country/Copyright and keywords cleanly.
    let updated = writeback::inject_bytes(ImageFormat::Heic, &seeded, 640, 503, &second, true)?;
    let updated_text = String::from_utf8_lossy(&updated);
    assert!(updated_text.contains("<photoshop:City>Munich</photoshop:City>"));
    assert!(updated_text.contains("<photoshop:Country>Germany</photoshop:Country>"));
    assert!(updated_text.contains("New Owner"));
    // Decoded pixels still match original.
    let decode_opts = heic_rs::DecodeOptions::default()
        .with_layout(heic_rs::PixelLayout::Rgb8)
        .with_transforms(true)
        .with_threads(Some(1));
    assert_eq!(
        heic_rs::decode(&orig, &decode_opts)
            .map_err(|e| anyhow!("{e}"))?
            .data,
        heic_rs::decode(&updated, &decode_opts)
            .map_err(|e| anyhow!("{e}"))?
            .data
    );
    Ok(())
}

// heif-xmp-writeback AC-5: malformed HEIC and symlinks fail safely without modifying files, keeping schema_version 1 and STAGE_ORDER
#[test]
fn heic_malformed_and_symlink_warn_without_failing() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(STAGE_ORDER.len(), 12);

    let trunc = fs::read(fixture_path("formats/apollo11-trunc.heic"))?;
    let patch = MetadataPatch {
        city: Some("Munich".to_owned()),
        ..MetadataPatch::default()
    };
    let err = writeback::inject_bytes(ImageFormat::Heic, &trunc, 640, 503, &patch, true).err();
    assert!(matches!(err, Some(WritebackError::MalformedContainer(_))));

    // Malformed HEIC never panics in Metadata stage either.
    let mut doc = flagged_thumbs::model::Document::new(
        "trunc.heic".to_owned(),
        trunc,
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
    Metadata.run(&mut doc, &ctx)?;

    #[cfg(unix)]
    {
        let dir = tempdir()?;
        let real = dir.path().join("real.heic");
        copy_fixture("formats/apollo11.heic", &real)?;
        let orig = fs::read(&real)?;
        let link = dir.path().join("link.heic");
        std::os::unix::fs::symlink(&real, &link)?;

        let settings = Settings {
            offline: true,
            no_redact: true,
            writeback: WritebackConfig {
                enabled: true,
                ..WritebackConfig::default()
            },
            copyright_cli: Some("© 2026 Owner".to_owned()),
            ..Settings::default()
        };
        let mut link_doc = flagged_thumbs::model::Document::new(
            "link.heic".to_owned(),
            orig.clone(),
            None,
            settings.clone(),
        );
        let link_ctx = StageContext {
            settings: &settings,
            places: None,
            timezone: None,
            text: &NO_TEXT,
            faces: &NO_FACES,
            tagger: &NO_TAGS,
            weather: None,
        };
        Metadata.run(&mut link_doc, &link_ctx)?;
        flagged_thumbs::stages::image_convert::ImageConvert.run(&mut link_doc, &link_ctx)?;
        assert_eq!(
            writeback::apply(&link, &link_doc).err(),
            Some(WritebackError::Symlink)
        );
        assert_eq!(fs::read(&real)?, orig);
    }
    Ok(())
}

// avif-cache-cli-ux AC-1: AVIF lossless writeback injects XMP and EXIF Copyright with identical decoded AV1 pixels and reads back via Metadata
#[test]
fn avif_writes_xmp_and_exif_copyright_losslessly_and_reads_back() -> Result<()> {
    let ctx = StageContext {
        settings: &Settings::default(),
        places: None,
        timezone: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };

    for fixture in [
        "formats/apollo11.avif",
        "formats/apollo11-10bit.avif",
        "formats/apollo11-rot90.avif",
    ] {
        let orig = fs::read(fixture_path(fixture))?;
        let decode_opts = oxideav_avif::DecodeOptions::default().with_threads(Some(1));
        let before = oxideav_avif::decode_with(&orig, &decode_opts)
            .map_err(|e| anyhow!("decode AVIF before {fixture}: {e}"))?;
        let before_rgba = before
            .try_to_rgba8()
            .map_err(|e| anyhow!("rgba before {fixture}: {e}"))?;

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
            cca3: Some("DEU".to_owned()),
            capital: Some("Berlin".to_owned()),
            flag_unicode: Some("🇩🇪".to_owned()),
            timezone: Some("Europe/Berlin".to_owned()),
            keywords: vec!["a city".to_owned(), "a rocket".to_owned()],
            description: Some("AVIF Testbeschreibung".to_owned()),
            copyright: Some("© 2026 AVIF Owner".to_owned()),
            copyright_overwrite: true,
            weather_hour: Some("2026-07-15T12:00:00Z".to_owned()),
            weather_temperature_c: Some("21.0".to_owned()),
            weather_condition: Some("Clear sky".to_owned()),
            ..MetadataPatch::default()
        };

        let updated = writeback::inject_bytes(
            ImageFormat::Avif,
            &orig,
            before.width(),
            before.height(),
            &patch,
            true,
        )?;
        assert_ne!(updated, orig);

        // Decoded AV1 pixels remain bit-identical.
        let after = oxideav_avif::decode_with(&updated, &decode_opts)
            .map_err(|e| anyhow!("decode AVIF after {fixture}: {e}"))?;
        let after_rgba = after
            .try_to_rgba8()
            .map_err(|e| anyhow!("rgba after {fixture}: {e}"))?;
        assert_eq!(before.width(), after.width());
        assert_eq!(before.height(), after.height());
        assert_eq!(before_rgba, after_rgba);

        // Metadata stage reads back XMP description and copyright on follow-up run.
        let mut after_doc = flagged_thumbs::model::Document::new(
            "apollo11.avif".to_owned(),
            updated.clone(),
            None,
            Settings::default(),
        );
        Metadata.run(&mut after_doc, &ctx)?;
        assert_eq!(
            after_doc.description().text.as_deref(),
            Some("AVIF Testbeschreibung")
        );
        assert_eq!(after_doc.description().source.as_deref(), Some("metadata"));
        assert_eq!(
            after_doc.copyright().text.as_deref(),
            Some("© 2026 AVIF Owner")
        );

        // EXIF Copyright (0x8298) readable via kamadak-exif.
        let mut cur = std::io::Cursor::new(&updated);
        let exif = exif::Reader::new().read_from_container(&mut cur)?;
        let copyright_field = exif
            .get_field(exif::Tag::Copyright, exif::In::PRIMARY)
            .ok_or_else(|| anyhow!("missing EXIF Copyright in {fixture}"))?;
        match &copyright_field.value {
            exif::Value::Ascii(vals) => {
                let raw = vals
                    .first()
                    .ok_or_else(|| anyhow!("empty EXIF Copyright"))?;
                assert_eq!(
                    String::from_utf8_lossy(raw).trim_end_matches('\0'),
                    "© 2026 AVIF Owner"
                );
            }
            other => return Err(anyhow!("unexpected EXIF Copyright value: {other:?}")),
        }

        // overwrite = false preserves existing XMP values, overwrite = true updates them.
        let second_patch = MetadataPatch {
            city: Some("Berlin".to_owned()),
            keywords: vec!["a tree".to_owned()],
            ..MetadataPatch::default()
        };
        let preserved = writeback::inject_bytes(
            ImageFormat::Avif,
            &updated,
            before.width(),
            before.height(),
            &second_patch,
            false,
        )?;
        let preserved_text = String::from_utf8_lossy(&preserved);
        assert!(preserved_text.contains("<photoshop:City>Munich</photoshop:City>"));
        assert!(preserved_text.contains("<rdf:li>a tree</rdf:li>"));
        assert!(preserved_text.contains("<rdf:li>a city</rdf:li>"));

        let overwritten = writeback::inject_bytes(
            ImageFormat::Avif,
            &updated,
            before.width(),
            before.height(),
            &second_patch,
            true,
        )?;
        assert!(String::from_utf8_lossy(&overwritten)
            .contains("<photoshop:City>Berlin</photoshop:City>"));
    }

    // Truncated AVIF returns MalformedContainer without panicking.
    let trunc = fs::read(fixture_path("formats/apollo11-trunc.avif"))?;
    let patch = MetadataPatch {
        city: Some("Munich".to_owned()),
        ..MetadataPatch::default()
    };
    let err = writeback::inject_bytes(ImageFormat::Avif, &trunc, 640, 503, &patch, true).err();
    assert!(matches!(err, Some(WritebackError::MalformedContainer(_))));
    Ok(())
}
