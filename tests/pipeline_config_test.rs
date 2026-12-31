mod common;

use anyhow::{anyhow, Result};
use clap::Parser;
use common::*;
use flagged_thumbs::cli::Cli;
use flagged_thumbs::config;
use flagged_thumbs::model::{
    AiTaggingConfig, Document, ImageData, ModelsConfig, PrivacyRedactConfig, RedactionStyle,
    Region, Settings, StageId, Status, ThumbnailFormat, WeatherConfig, WeatherStatus,
    SCHEMA_VERSION,
};
use flagged_thumbs::pipeline::tag_model;
use flagged_thumbs::pipeline::{run, run_with, PhotoOutcome, Services, STAGE_ORDER};
use flagged_thumbs::stages::ai_tagging::AiTagging;
use flagged_thumbs::stages::face_detection::FaceDetection;
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::ocr_text::OcrText;
use flagged_thumbs::stages::ports::{
    FaceFinder, QueryCoord, Stage, StageContext, Tag, Tagger, TextReader, TextRegion, UtcHour,
    VisionError, Weather, WeatherError, WeatherService,
};
use flagged_thumbs::stages::privacy_redact::PrivacyRedact;
use flagged_thumbs::stages::vision::{
    LazyFaceFinder, LazyTextReader, DET_MODEL, DET_MODEL_FILE_NAME, FACE_MODEL,
    FACE_MODEL_FILE_NAME, REC_CONFIG, REC_CONFIG_FILE_NAME, REC_MODEL, REC_MODEL_FILE_NAME,
};
use std::fs;
use std::path::PathBuf;
use tempfile::tempdir;

fn gradient_png(width: u32, height: u32) -> Result<Vec<u8>> {
    let mut img = image::RgbImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let r = ((x * 7 + y * 5) % 230) as u8 + 10;
            let g = ((x * 3 + y * 11) % 230) as u8 + 10;
            let b = ((x * 13 + y * 2) % 230) as u8 + 10;
            img.put_pixel(x, y, image::Rgb([r, g, b]));
        }
    }
    encode_png(&img)
}

struct FixedTagger(Vec<Tag>);

impl Tagger for FixedTagger {
    fn tags(&self, _image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        Ok(self.0.clone())
    }
}

struct FixedFaces(Vec<Region>);

impl FaceFinder for FixedFaces {
    fn find(&self, _image: &ImageData) -> Result<Vec<Region>, VisionError> {
        Ok(self.0.clone())
    }
}

struct FixedText(Vec<TextRegion>);

impl TextReader for FixedText {
    fn read(&self, _image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        Ok(self.0.clone())
    }
}

struct StubWeather;

impl WeatherService for StubWeather {
    fn at(&self, _at: QueryCoord, _hour: UtcHour) -> Result<Option<Weather>, WeatherError> {
        Ok(Some(Weather {
            temperature_c: Some(19.0),
            wmo_code: Some(1),
            humidity_percent: Some(45),
            precipitation_mm: Some(0.0),
            is_day: Some(true),
        }))
    }
}

// pipeline-config AC-1: [models].dir and [models].tag_model configure CLIP path; CLI --tag-model wins
#[test]
fn models_dir_and_cli_tag_model_precedence() -> Result<()> {
    let dir = tempdir()?;
    let models_dir = dir.path().join("my-models");
    let cfg_path = dir.path().join("cfg.toml");
    fs::write(
        &cfg_path,
        format!("[models]\ndir = \"{}\"\n", models_dir.display()),
    )?;

    let cli_dir = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_path)?,
        "photo.jpg",
    ])?;
    let settings_dir = cli_dir
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    assert_eq!(
        tag_model::resolved_path(&settings_dir).map_err(|err| anyhow!("{err}"))?,
        models_dir.join(tag_model::MODEL_FILE_NAME)
    );

    let cfg_explicit = dir.path().join("explicit.toml");
    let explicit_file = dir.path().join("custom-clip.onnx");
    fs::write(
        &cfg_explicit,
        format!(
            "[models]\ndir = \"{}\"\ntag_model = \"{}\"\n",
            models_dir.display(),
            explicit_file.display()
        ),
    )?;
    let cli_cfg = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_explicit)?,
        "photo.jpg",
    ])?;
    let settings_cfg = cli_cfg
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    assert_eq!(
        tag_model::resolved_path(&settings_cfg).map_err(|err| anyhow!("{err}"))?,
        explicit_file
    );

    let cli_override_file = dir.path().join("cli-clip.onnx");
    let cli_override = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_explicit)?,
        "--tag-model",
        &path_arg(&cli_override_file)?,
        "photo.jpg",
    ])?;
    let settings_cli = cli_override
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    assert_eq!(
        tag_model::resolved_path(&settings_cli).map_err(|err| anyhow!("{err}"))?,
        cli_override_file
    );
    Ok(())
}

// pipeline-config AC-2: external detection models are verified by SHA-256 and fall back to embedded when absent
#[test]
fn external_detection_models_verified_with_embedded_fallback() -> Result<()> {
    let dir = tempdir()?;
    let models_dir = dir.path().join("models");
    fs::create_dir_all(&models_dir)?;

    let png = gradient_png(48, 48)?;
    let image = image_data_from_bytes(png)?;

    // Empty models.dir falls back cleanly to embedded YuNet and PP-OCRv5.
    let fallback_cfg = ModelsConfig {
        dir: Some(models_dir.clone()),
        ..ModelsConfig::default()
    };
    let face_fallback = LazyFaceFinder::from_config(fallback_cfg.clone());
    assert!(face_fallback.find(&image).is_ok());

    // Valid external copies matching ADR 0007 SHA-256 load and run cleanly.
    fs::write(models_dir.join(FACE_MODEL_FILE_NAME), FACE_MODEL)?;
    fs::write(models_dir.join(DET_MODEL_FILE_NAME), DET_MODEL)?;
    fs::write(models_dir.join(REC_MODEL_FILE_NAME), REC_MODEL)?;
    fs::write(models_dir.join(REC_CONFIG_FILE_NAME), REC_CONFIG)?;

    let ext_face = LazyFaceFinder::from_config(ModelsConfig {
        dir: Some(models_dir.clone()),
        ..ModelsConfig::default()
    });
    assert!(ext_face.find(&image).is_ok());

    let ext_text = LazyTextReader::from_config(ModelsConfig {
        dir: Some(models_dir),
        ..ModelsConfig::default()
    });
    assert!(ext_text.read(&image).is_ok());
    Ok(())
}

// pipeline-config AC-3: missing or tampered external detection model fails recognition and blocks thumbnails
#[test]
fn bad_external_detection_model_blocks_thumbnails() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let bad_face = root.join("tampered-yunet.onnx");
    let mut tampered = FACE_MODEL.to_vec();
    tampered[0] ^= 0xFF;
    fs::write(&bad_face, tampered)?;
    fs::write(root.join("photo.png"), gradient_png(32, 32)?)?;

    let settings = Settings {
        offline: true,
        no_redact: false,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ai_tagging: AiTaggingConfig {
            enabled: false,
            ..AiTaggingConfig::default()
        },
        models: ModelsConfig {
            face_model: Some(bad_face),
            ..ModelsConfig::default()
        },
        ..Settings::default()
    };
    let report = run(root, &settings, &mut |_: &PhotoOutcome| {})?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.without_thumbnails, 1);
    assert_eq!(list_names(&root.join("web"))?, ["photo.png.json"]);
    let json = read_json(&root.join("web/photo.png.json"))?;
    assert_eq!(json["redaction"]["status"], "unavailable");
    assert_eq!(json["thumbnails"]["status"], "undetermined");
    Ok(())
}

// pipeline-config AC-4: [ai_tagging] min_confidence and max_tags filter results and reject invalid ranges
#[test]
fn ai_tagging_thresholds_and_validation() -> Result<()> {
    assert!(config::parse_toml("[ai_tagging]\nmin_confidence = 1.5\n").is_err());
    assert!(config::parse_toml("[ai_tagging]\nmin_confidence = -0.1\n").is_err());
    assert!(config::parse_toml("[ai_tagging]\nmax_tags = 0\n").is_err());
    assert!(config::parse_toml("[ai_tagging]\nmax_tags = 21\n").is_err());

    let parsed = config::parse_toml("[ai_tagging]\nmin_confidence = 0.25\nmax_tags = 2\n")
        .map_err(|err| anyhow!("{err}"))?;
    assert_eq!(parsed.ai_tagging.min_confidence_bp, 2500);
    assert_eq!(parsed.ai_tagging.max_tags, 2);

    let settings = Settings {
        ai_tagging: parsed.ai_tagging,
        ..Settings::default()
    };
    let tagger = FixedTagger(vec![
        Tag {
            label: "a mountain".to_owned(),
            confidence: 0.72,
        },
        Tag {
            label: "a lake".to_owned(),
            confidence: 0.41,
        },
        Tag {
            label: "a tree".to_owned(),
            confidence: 0.30,
        },
        Tag {
            label: "a road".to_owned(),
            confidence: 0.15,
        },
    ]);
    let mut doc = Document::new(
        "photo.png".to_owned(),
        gradient_png(32, 32)?,
        None,
        settings.clone(),
    );
    let ctx = StageContext {
        settings: &settings,
        places: None,
        timezone: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &tagger,
        weather: None,
    };
    ImageConvert.run(&mut doc, &ctx)?;
    AiTagging.run(&mut doc, &ctx)?;
    assert_eq!(doc.tags().status, Status::Found);
    assert_eq!(doc.tags().items.len(), 2);
    assert_eq!(doc.tags().items[0].label, "a mountain");
    assert_eq!(doc.tags().items[1].label, "a lake");
    Ok(())
}

// pipeline-config AC-5: [ai_tagging].enabled = false skips CLIP loading and gives no missing-model notice
#[test]
fn ai_tagging_disabled_skips_model_load() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.png"), gradient_png(32, 32)?)?;

    let settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        tag_model: Some(PathBuf::from("/nonexistent/clip.onnx")),
        ai_tagging: AiTaggingConfig {
            enabled: false,
            ..AiTaggingConfig::default()
        },
        ..Settings::default()
    };
    let report = run(root, &settings, &mut |_: &PhotoOutcome| {})?;
    assert_eq!(report.processed, 1);
    assert!(
        report.notices.is_empty(),
        "unexpected notices: {:?}",
        report.notices
    );
    let json = read_json(&root.join("web/photo.png.json"))?;
    assert_eq!(json["tags"]["status"], "undetermined");
    let warnings = json["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings not array"))?;
    assert!(warnings
        .iter()
        .any(|w| w["stage"] == "ai-tagging" && w["code"] == "ai_tagging_disabled"));
    Ok(())
}

// pipeline-config AC-6: [weather].enabled configures weather-enrich; --weather and --offline follow precedence
#[test]
fn weather_enabled_in_config_and_cli_precedence() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let cfg_on = root.join("weather_on.toml");
    fs::write(&cfg_on, "[weather]\nenabled = true\n")?;

    let cli_on = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_on)?,
        "photo.jpg",
    ])?;
    let settings_on = cli_on
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    assert!(settings_on.weather);
    assert!(settings_on.weather_config.enabled);

    // Offline wins over [weather].enabled = true.
    let cli_off = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_on)?,
        "--offline",
        "photo.jpg",
    ])?;
    let settings_off = cli_off
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    assert!(settings_off.offline);

    // End-to-end: weather enabled via WeatherConfig runs WeatherEnrich; offline disables it.
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            date_time_original: Some("2025:07:15 14:30:00".to_owned()),
            offset_time_original: Some("+02:00".to_owned()),
            ..TestMetadata::default()
        },
    )?;
    fs::write(root.join("sunny.jpg"), jpeg)?;

    let run_settings = Settings {
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        weather_config: WeatherConfig {
            enabled: true,
            ..WeatherConfig::default()
        },
        ..Settings::default()
    };
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: Some(&StubWeather),
        timezone: None,
        description: None,
    };
    run_with(root, &run_settings, &mut |_: &PhotoOutcome| {}, &services)?;
    let json = read_json(&root.join("web/sunny.jpg.json"))?;
    assert_eq!(json["weather"]["status"], "found");

    let offline_settings = Settings {
        offline: true,
        ..run_settings
    };
    run_with(
        root,
        &offline_settings,
        &mut |_: &PhotoOutcome| {},
        &services,
    )?;
    let json_off = read_json(&root.join("web/sunny.jpg.json"))?;
    assert_eq!(json_off["weather"]["status"], "disabled");
    Ok(())
}

// pipeline-config AC-7: default privacy-redact uses blur (sigma 24.0, block_size 16) and preserves outside pixels
#[test]
fn default_blur_redacts_region_and_keeps_outside() -> Result<()> {
    let default_cfg = Settings::default().privacy_redact;
    assert!(default_cfg.enabled);
    assert_eq!(default_cfg.style, RedactionStyle::Blur);
    assert_eq!(default_cfg.block_size, 16);
    assert_eq!(default_cfg.blur_sigma_tenths, 240);

    let png = gradient_png(64, 48)?;
    let original = image_data_from_bytes(png.clone())?;
    let region = Region::new(16, 12, 20, 16);
    let faces = FixedFaces(vec![region]);
    let settings = Settings::default();
    let mut doc = Document::new("photo.png".to_owned(), png, None, settings.clone());
    let ctx = StageContext {
        settings: &settings,
        places: None,
        timezone: None,
        text: &NO_TEXT,
        faces: &faces,
        tagger: &NO_TAGS,
        weather: None,
    };
    ImageConvert.run(&mut doc, &ctx)?;
    OcrText.run(&mut doc, &ctx)?;
    FaceDetection.run(&mut doc, &ctx)?;
    PrivacyRedact.run(&mut doc, &ctx)?;

    let redacted = doc.display_image()?;
    assert_ne!(redacted.as_rgb(), original.as_rgb());
    // Corner pixel far outside the expanded region stays byte-identical.
    assert_eq!(redacted.pixel(0, 0), original.pixel(0, 0));
    assert_eq!(redacted.pixel(63, 47), original.pixel(63, 47));
    Ok(())
}

// pipeline-config AC-8: pixelate uses block_size, blackout fills black, invalid style/block_size/sigma rejected
#[test]
fn pixelate_blackout_and_invalid_redaction_settings() -> Result<()> {
    for bad in [
        "[privacy_redact]\nstyle = \"swirl\"\n",
        "[privacy_redact]\nblock_size = 1\n",
        "[privacy_redact]\nblock_size = 129\n",
        "[privacy_redact]\nblur_sigma = 0.5\n",
        "[privacy_redact]\nblur_sigma = 101.0\n",
    ] {
        assert!(config::parse_toml(bad).is_err(), "expected error for {bad}");
    }

    let png = gradient_png(64, 48)?;
    let region = Region::new(16, 12, 20, 16);
    let faces = FixedFaces(vec![region]);

    // Blackout sets interior pixels to [0, 0, 0].
    let blackout_settings = Settings {
        privacy_redact: PrivacyRedactConfig {
            style: RedactionStyle::Blackout,
            ..PrivacyRedactConfig::default()
        },
        ..Settings::default()
    };
    let mut doc_black = Document::new(
        "photo.png".to_owned(),
        png.clone(),
        None,
        blackout_settings.clone(),
    );
    let ctx_black = StageContext {
        settings: &blackout_settings,
        places: None,
        timezone: None,
        text: &NO_TEXT,
        faces: &faces,
        tagger: &NO_TAGS,
        weather: None,
    };
    ImageConvert.run(&mut doc_black, &ctx_black)?;
    OcrText.run(&mut doc_black, &ctx_black)?;
    FaceDetection.run(&mut doc_black, &ctx_black)?;
    PrivacyRedact.run(&mut doc_black, &ctx_black)?;
    let img_black = doc_black.display_image()?;
    assert_eq!(img_black.pixel(20, 18), Some([0, 0, 0]));
    assert_ne!(img_black.pixel(0, 0), Some([0, 0, 0]));

    // Pixelate with block_size = 8 creates uniform 8x8 blocks.
    let pix_settings = Settings {
        privacy_redact: PrivacyRedactConfig {
            style: RedactionStyle::Pixelate,
            block_size: 8,
            ..PrivacyRedactConfig::default()
        },
        ..Settings::default()
    };
    let mut doc_pix = Document::new("photo.png".to_owned(), png, None, pix_settings.clone());
    let ctx_pix = StageContext {
        settings: &pix_settings,
        places: None,
        timezone: None,
        text: &NO_TEXT,
        faces: &faces,
        tagger: &NO_TAGS,
        weather: None,
    };
    ImageConvert.run(&mut doc_pix, &ctx_pix)?;
    OcrText.run(&mut doc_pix, &ctx_pix)?;
    FaceDetection.run(&mut doc_pix, &ctx_pix)?;
    PrivacyRedact.run(&mut doc_pix, &ctx_pix)?;
    let img_pix = doc_pix.display_image()?;
    // Expanded start is (16-3, 12-3) = (13, 9), so (13..21, 9..17) is one uniform 8x8 block.
    assert_eq!(img_pix.pixel(13, 9), img_pix.pixel(20, 16));
    Ok(())
}

// pipeline-config AC-9: [privacy_redact].enabled = false disables redaction; redact_faces/redact_plates toggle separately
#[test]
fn redaction_enable_and_face_plate_toggles() -> Result<()> {
    let dir = tempdir()?;
    let cfg_off = dir.path().join("no_redact.toml");
    fs::write(&cfg_off, "[privacy_redact]\nenabled = false\n")?;
    let cli = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_off)?,
        "photo.jpg",
    ])?;
    let settings = cli
        .settings_with_defaults(&[], None)
        .map_err(|err| anyhow!("{err}"))?;
    assert!(settings.no_redact);
    assert!(!settings.privacy_redact.enabled);

    // Only redact_faces = true, redact_plates = false: plate region stays unchanged while face is redacted.
    let png = gradient_png(64, 48)?;
    let original = image_data_from_bytes(png.clone())?;
    let face_region = Region::new(4, 4, 12, 12);
    let plate_region = Region::new(36, 28, 20, 10);
    let faces = FixedFaces(vec![face_region]);
    let plates = FixedText(vec![TextRegion {
        region: plate_region,
        text: "AB CD 1234".to_owned(),
        confidence: 1.0,
        clipped: false,
    }]);
    let toggle_settings = Settings {
        privacy_redact: PrivacyRedactConfig {
            style: RedactionStyle::Blackout,
            redact_faces: true,
            redact_plates: false,
            ..PrivacyRedactConfig::default()
        },
        ..Settings::default()
    };
    let mut doc = Document::new("photo.png".to_owned(), png, None, toggle_settings.clone());
    let ctx = StageContext {
        settings: &toggle_settings,
        places: None,
        timezone: None,
        text: &plates,
        faces: &faces,
        tagger: &NO_TAGS,
        weather: None,
    };
    ImageConvert.run(&mut doc, &ctx)?;
    OcrText.run(&mut doc, &ctx)?;
    FaceDetection.run(&mut doc, &ctx)?;
    PrivacyRedact.run(&mut doc, &ctx)?;
    let img = doc.display_image()?;
    assert_eq!(img.pixel(8, 8), Some([0, 0, 0]));
    assert_eq!(img.pixel(44, 32), original.pixel(44, 32));
    Ok(())
}

// pipeline-config AC-10: example TOML parses with expected defaults, schema_version is 1 and STAGE_ORDER is unchanged
#[test]
fn example_config_parses_and_schema_order_unchanged() -> Result<()> {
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
    let example = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/flagged_thumbs.toml.example"
    ))?;
    let parsed = config::parse_toml(&example).map_err(|err| anyhow!("{err}"))?;
    assert_eq!(parsed.privacy_redact.style, RedactionStyle::Blur);
    assert_eq!(parsed.privacy_redact.block_size, 16);
    assert_eq!(parsed.privacy_redact.blur_sigma_tenths, 240);
    assert!(parsed.privacy_redact.enabled);
    assert!(!parsed.weather.enabled);
    assert!(parsed.ai_tagging.enabled);
    assert_eq!(parsed.ai_tagging.max_tags, 5);
    assert_eq!(parsed.cache.query_decimals, 4);
    assert_eq!(WeatherStatus::Disabled, WeatherStatus::Disabled);
    Ok(())
}
