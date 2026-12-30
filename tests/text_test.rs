mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{Document, ImageData, Settings};
use flagged_thumbs::stages::face_detection::FaceDetection;
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ocr_text::{is_plate, OcrText};
use flagged_thumbs::stages::ports::{
    Region, Stage, StageContext, TextReader, TextRegion, VisionError,
};
use flagged_thumbs::stages::privacy_redact::PrivacyRedact;
use flagged_thumbs::stages::vision::{self, PaddleOcrEngine};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

struct FixedText {
    readings: Vec<TextRegion>,
}

impl TextReader for FixedText {
    fn read(&self, _image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        Ok(self.readings.clone())
    }
}

struct FailingText;

impl TextReader for FailingText {
    fn read(&self, _image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        Err(VisionError::Unavailable("test failure".to_owned()))
    }
}

fn reading(x: u32, y: u32, text: &str, confidence: f32, clipped: bool) -> TextRegion {
    TextRegion {
        region: Region::new(x, y, 200, 20),
        text: text.to_owned(),
        confidence,
        clipped,
    }
}

fn default_settings() -> Settings {
    Settings {
        no_redact: true,
        ..Settings::default()
    }
}

fn document_with_image(bytes: Vec<u8>, settings: &Settings) -> Result<Document> {
    let mut doc = Document::new("photo.jpg".to_owned(), bytes, None, settings.clone());
    let context = StageContext {
        settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    ImageConvert.run(&mut doc, &context)?;
    Ok(doc)
}

fn document_with_metadata(bytes: Vec<u8>, settings: &Settings) -> Result<Document> {
    let mut doc = Document::new("photo.jpg".to_owned(), bytes, None, settings.clone());
    let context = StageContext {
        settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    Metadata.run(&mut doc, &context)?;
    ImageConvert.run(&mut doc, &context)?;
    Ok(doc)
}

fn run_ocr(doc: &mut Document, settings: &Settings, reader: &dyn TextReader) -> Result<()> {
    let context = StageContext {
        settings,
        places: None,
        text: reader,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    OcrText.run(doc, &context)?;
    Ok(())
}

/// Runs text recognition and redaction and returns the redacted image.
fn redacted_image(bytes: Vec<u8>, reader: &dyn TextReader) -> Result<ImageData> {
    let settings = Settings::default();
    let mut doc = document_with_image(bytes, &settings)?;
    let context = StageContext {
        settings: &settings,
        places: None,
        text: reader,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    OcrText.run(&mut doc, &context)?;
    FaceDetection.run(&mut doc, &context)?;
    PrivacyRedact.run(&mut doc, &context)?;
    Ok(doc.display_image()?.clone())
}

fn ocr_record(
    bytes: Vec<u8>,
    settings: &Settings,
    reader: &dyn TextReader,
) -> Result<serde_json::Value> {
    let mut doc = document_with_image(bytes, settings)?;
    run_ocr(&mut doc, settings, reader)?;
    let record = doc.photo_record(jiff::Timestamp::now())?;
    Ok(serde_json::to_value(record)?)
}

// privacy-redaction AC-11: all readable plates are found, also in large tiled photos
#[test]
fn plates_found_also_in_large_photos() -> Result<()> {
    let engine = PaddleOcrEngine::new()?;
    let settings = default_settings();
    for fixture in [
        "photos/liechtenstein_fl9.jpg",
        "photos/st_gallen_sg346753.jpg",
        "photos/georgia_embassy_001d46.jpg",
        "photos/germany_od_al_1509.jpg",
    ] {
        for (label, bytes) in [
            ("original", fs::read(fixture_path(fixture))?),
            ("large", large_photo_bytes(fixture)?),
        ] {
            let value = ocr_record(bytes.clone(), &settings, &engine)?;
            assert_eq!(
                value["plates"]["status"], "found",
                "{fixture} {label}: {value}"
            );
            assert_eq!(value["plates"]["count"], 1, "{fixture} {label}: {value}");
            // The same recognition must not find a plate in the redacted image any more.
            for reading in engine.read(&redacted_image(bytes, &engine)?)? {
                assert!(
                    !is_plate(&reading.text),
                    "{fixture} {label}: plate still readable at {:?}",
                    reading.region
                );
            }
        }
    }
    Ok(())
}

// privacy-redaction AC-12: a plate inside a longer line is still found
#[test]
fn plate_inside_longer_line() -> Result<()> {
    assert!(is_plate("OD AL 1509"));
    assert!(is_plate("Parkplatz OD AL 1509 frei"));
    assert!(!is_plate(
        "\u{d6}ffnungszeiten: Mo\u{2013}Fr 8\u{2013}18 Uhr"
    ));

    let settings = default_settings();
    let bytes = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let mut doc = document_with_image(bytes.clone(), &settings)?;
    let reader = FixedText {
        readings: vec![
            reading(10, 10, "Parkplatz OD AL 1509 frei", 0.9, false),
            reading(
                10,
                50,
                "\u{d6}ffnungszeiten: Mo\u{2013}Fr 8\u{2013}18 Uhr",
                0.9,
                false,
            ),
        ],
    };
    run_ocr(&mut doc, &settings, &reader)?;
    let value = serde_json::to_value(doc.photo_record(jiff::Timestamp::now())?)?;
    assert_eq!(value["plates"]["status"], "found", "{value}");
    assert_eq!(value["plates"]["count"], 1, "{value}");
    let items = value["text"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("text.items is not an array"))?;
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0],
        "\u{d6}ffnungszeiten: Mo\u{2013}Fr 8\u{2013}18 Uhr"
    );

    // The whole line of 200 x 20 pixels at 10,10 is redacted (with 3 px margin: 7..213, 7..33),
    // while the non-plate line at 10,50 stays unchanged.
    let original = document_with_image(bytes.clone(), &settings)?;
    let original_image = original
        .display_image()
        .map_err(|err| anyhow!("original image unavailable: {err}"))?;
    let image = redacted_image(bytes, &reader)?;
    let mut changed_inside = 0usize;
    for y in 7..33 {
        for x in 7..213 {
            if image.pixel(x, y) != original_image.pixel(x, y) {
                changed_inside += 1;
            }
        }
    }
    assert!(
        changed_inside > 0,
        "expected pixels inside plate line to change"
    );
    for y in 50..70 {
        for x in 10..210 {
            assert_eq!(
                image.pixel(x, y),
                original_image.pixel(x, y),
                "non-plate pixel {x},{y} changed"
            );
        }
    }
    Ok(())
}

// privacy-redaction AC-13: plate text and partial readings never reach JSON, warnings or console
#[test]
fn plate_text_never_leaves_the_program() -> Result<()> {
    let settings = default_settings();
    let bytes = fs::read(fixture_path("photos/germany_od_al_1509.jpg"))?;
    let mut doc = document_with_image(bytes, &settings)?;
    let mut readings = vec![
        reading(10, 10, "OD AL 1509", 0.9, false),
        reading(10, 10, "OD AL", 0.95, true),
        reading(10, 50, "Rathaus", 0.9, false),
    ];
    for index in 0..201u32 {
        readings.push(reading(10, 100 + index * 30, "Rathaus", 0.8, false));
    }
    let reader = FixedText { readings };
    run_ocr(&mut doc, &settings, &reader)?;
    let value = serde_json::to_value(doc.photo_record(jiff::Timestamp::now())?)?;
    let serialized = serde_json::to_string(&value)?;
    assert!(serialized.contains("Rathaus"));
    for forbidden in ["OD AL 1509", "ODAL1509", "AL 1509", "OD AL", "ODAL"] {
        assert!(
            !serialized.contains(forbidden),
            "JSON contains {forbidden}: {serialized}"
        );
    }
    assert_eq!(value["plates"]["count"], 1);
    let items = value["text"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("text.items is not an array"))?;
    assert_eq!(items.len(), 200);
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(warnings
        .iter()
        .any(|warning| warning["stage"] == "ocr-text" && warning["code"] == "text_limit"));

    let dir = tempdir()?;
    let root = dir.path();
    let original = fs::read(fixture_path("photos/germany_od_al_1509.jpg"))?;
    fs::write(root.join("car.jpg"), strip_jpeg_metadata(&original)?)?;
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
    let value = read_json(&root.join("web/car.jpg.json"))?;
    let serialized = serde_json::to_string(&value)?;
    let console = format!("{}{}", stdout_text(&out), stderr_text(&out));
    for forbidden in ["OD AL 1509", "ODAL1509", "ODAL"] {
        assert!(
            !serialized.contains(forbidden),
            "JSON contains {forbidden}: {serialized}"
        );
        assert!(
            !console.contains(forbidden),
            "console contains {forbidden}: {console}"
        );
    }
    Ok(())
}

// privacy-redaction AC-14: recognized texts obey the metadata cleanup rules and output limits
#[test]
fn texts_are_cleaned_and_limited() -> Result<()> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let metadata = TestMetadata {
        serial_number: Some("SN-SECRET-123456".to_owned()),
        gps: Some((48.137_29, 11.575_49)),
        ..TestMetadata::default()
    };
    let jpeg = jpeg_with_metadata(&base, &metadata)?;
    let settings = default_settings();
    let mut doc = document_with_metadata(jpeg, &settings)?;
    let long = "a".repeat(250);
    let huge = "b".repeat(1100);
    let mut readings = vec![
        reading(0, 0, "/Users/alice/secret/photo.jpg", 0.9, false),
        reading(0, 30, "Serial SN-SECRET-123456", 0.9, false),
        reading(0, 60, "48.13729, 11.57549", 0.9, false),
        reading(0, 90, "48.14", 0.9, false),
        reading(0, 120, &huge, 0.9, false),
        reading(0, 150, &long, 0.9, false),
    ];
    for index in 0..205u32 {
        readings.push(reading(0, 200 + index * 30, "Rathaus", 0.8, false));
    }
    let reader = FixedText { readings };
    run_ocr(&mut doc, &settings, &reader)?;
    let value = serde_json::to_value(doc.photo_record(jiff::Timestamp::now())?)?;
    assert_eq!(value["text"]["status"], "found");
    let items = value["text"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("text.items is not an array"))?;
    assert_eq!(items.len(), 200);
    assert_eq!(items[0], "48.14");
    let long_out = items[1]
        .as_str()
        .ok_or_else(|| anyhow!("long text is not a string"))?;
    assert_eq!(long_out.chars().count(), 200);
    assert!(long_out.chars().all(|character| character == 'a'));
    let serialized = serde_json::to_string(&value)?;
    for forbidden in [
        "/Users/alice",
        "SN-SECRET-123456",
        "48.13729",
        "11.57549",
        "bbbbbbbbbbbbbbbbbbbb",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "JSON contains {forbidden}: {serialized}"
        );
    }
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(warnings
        .iter()
        .any(|warning| warning["stage"] == "ocr-text" && warning["code"] == "text_limit"));
    Ok(())
}

// privacy-redaction AC-15: no text found and undetermined are distinguishable
#[test]
fn none_differs_from_undetermined() -> Result<()> {
    let settings = default_settings();
    let bytes = fs::read(fixture_path("photos/german-text.png"))?;

    let mut none_doc = document_with_image(bytes.clone(), &settings)?;
    let empty = FixedText {
        readings: Vec::new(),
    };
    run_ocr(&mut none_doc, &settings, &empty)?;
    let none_value = serde_json::to_value(none_doc.photo_record(jiff::Timestamp::now())?)?;
    assert_eq!(none_value["text"]["status"], "none");
    assert_eq!(none_value["text"]["items"], serde_json::json!([]));
    assert_eq!(none_value["plates"]["status"], "none");
    assert_eq!(none_value["plates"]["count"], 0);
    assert!(none_value["plates"].get("count").is_some());

    let mut undetermined_doc = document_with_image(bytes, &settings)?;
    let failing = FailingText;
    run_ocr(&mut undetermined_doc, &settings, &failing)?;
    let undetermined_value =
        serde_json::to_value(undetermined_doc.photo_record(jiff::Timestamp::now())?)?;
    assert_eq!(undetermined_value["text"]["status"], "undetermined");
    assert!(undetermined_value["text"]["items"]
        .as_array()
        .is_some_and(|items| items.is_empty()));
    assert_eq!(undetermined_value["plates"]["status"], "undetermined");
    assert!(undetermined_value["plates"].get("count").is_none());
    let warnings = undetermined_value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(warnings
        .iter()
        .any(|warning| warning["stage"] == "ocr-text"));
    assert_ne!(
        none_value["text"]["status"],
        undetermined_value["text"]["status"]
    );
    Ok(())
}

// privacy-redaction AC-13: uncertain readings are no text, but still count as a plate
#[test]
fn uncertain_readings_only_count_as_plates() -> Result<()> {
    let settings = default_settings();
    let bytes = fs::read(fixture_path("photos/german-text.png"))?;
    let noise = FixedText {
        readings: vec![reading(10, 10, "S", 0.49, false)],
    };
    let value = ocr_record(bytes.clone(), &settings, &noise)?;
    assert_eq!(value["text"]["status"], "none");
    assert_eq!(value["text"]["items"], serde_json::json!([]));
    assert_eq!(value["plates"]["status"], "none");

    let mixed = FixedText {
        readings: vec![
            reading(10, 10, "Rathaus", 0.5, false),
            reading(10, 50, "OD AL 1509", 0.1, false),
        ],
    };
    let value = ocr_record(bytes, &settings, &mixed)?;
    assert_eq!(value["text"]["items"], serde_json::json!(["Rathaus"]));
    assert_eq!(value["plates"]["count"], 1);
    Ok(())
}

// privacy-redaction AC-16: models and dictionary are embedded and match ADR 0007
#[test]
fn models_are_embedded_and_unchanged() -> Result<()> {
    let cases: [(&str, &[u8], &str); 4] = [
        (
            "face_detection_yunet_2023mar.onnx",
            vision::FACE_MODEL,
            "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4",
        ),
        (
            "PP-OCRv5_mobile_det.onnx",
            vision::DET_MODEL,
            "a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d",
        ),
        (
            "latin_PP-OCRv5_mobile_rec.onnx",
            vision::REC_MODEL,
            "7888113072263cb471b93f66dd5e2ad70548dc526fa1ace760d0d973dd121498",
        ),
        (
            "latin_PP-OCRv5_mobile_rec.yml",
            vision::REC_CONFIG.as_bytes(),
            "0bbe984570f597af3638e50bdf2e8276f3ab26a61966096538b3b0d1849f5c84",
        ),
    ];
    for (file, embedded, expected) in cases {
        assert_eq!(sha256_hex(embedded), expected, "{file}");
        let on_disk = fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("data/models")
                .join(file),
        )?;
        assert_eq!(embedded, on_disk.as_slice(), "{file}");
    }
    Ok(())
}
