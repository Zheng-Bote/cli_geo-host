mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{
    DisplayImageError, Document, ImageData, RedactionStatus, Region, Settings, ThumbnailFormat,
    SCHEMA_VERSION,
};
use flagged_thumbs::pipeline::{
    run_with, PhotoOutcome, PhotoStatus, RunReport, MAX_PARALLEL_MODEL_RUNS,
};
use flagged_thumbs::stages::face_detection::FaceDetection;
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::ocr_text::OcrText;
use flagged_thumbs::stages::ports::{
    FaceFinder, Stage, StageContext, TextReader, TextRegion, VisionError,
};
use flagged_thumbs::stages::privacy_redact::PrivacyRedact;
use flagged_thumbs::stages::vision::{PaddleOcrEngine, YuNetDetector};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn settings(no_redact: bool) -> Settings {
    Settings {
        offline: true,
        no_redact,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ..Settings::default()
    }
}

fn png_bytes(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 3]) -> Result<Vec<u8>> {
    let mut image = image::RgbImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            image.put_pixel(x, y, image::Rgb(pixel(x, y)));
        }
    }
    encode_png(&image)
}

fn gradient(x: u32, y: u32) -> [u8; 3] {
    let red = ((x * 5 + y * 3) % 240) as u8 + 5;
    let green = ((x * 2 + y * 7) % 240) as u8 + 5;
    let blue = ((x * 9 + y * 2) % 240) as u8 + 5;
    [red, green, blue]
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

struct FailingFaces;

impl FaceFinder for FailingFaces {
    fn find(&self, _image: &ImageData) -> Result<Vec<Region>, VisionError> {
        Err(VisionError::Inference("test failure".to_owned()))
    }
}

struct FailingText;

impl TextReader for FailingText {
    fn read(&self, _image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        Err(VisionError::Inference("test failure".to_owned()))
    }
}

fn reading(region: Region, text: &str) -> TextRegion {
    TextRegion {
        region,
        text: text.to_owned(),
        confidence: 1.0,
        clipped: false,
    }
}

fn document_from_bytes(bytes: Vec<u8>, settings: &Settings) -> Result<Document> {
    let mut doc = Document::new("photo.png".to_owned(), bytes, None, settings.clone());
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

fn apply_recognition_and_redaction(
    doc: &mut Document,
    settings: &Settings,
    text: &dyn TextReader,
    faces: &dyn FaceFinder,
) -> Result<()> {
    let context = StageContext {
        settings,
        places: None,
        text,
        faces,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    OcrText.run(doc, &context)?;
    FaceDetection.run(doc, &context)?;
    PrivacyRedact.run(doc, &context)?;
    Ok(())
}

fn record_value(doc: &Document) -> Result<serde_json::Value> {
    let record = doc.photo_record(jiff::Timestamp::now())?;
    Ok(serde_json::to_value(record)?)
}

fn expanded_bounds(region: Region, width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    if region.width == 0 || region.height == 0 {
        return None;
    }
    let shorter = region.width.min(region.height);
    let margin = ((u64::from(shorter) * 15).div_ceil(100)) as u32;
    let x0 = region.x.saturating_sub(margin).min(width);
    let y0 = region.y.saturating_sub(margin).min(height);
    let x1 = region.right().saturating_add(margin).min(width);
    let y1 = region.bottom().saturating_add(margin).min(height);
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some((x0, y0, x1, y1))
    }
}

fn pixelate(rgb: &mut [u8], width: u32, height: u32, region: Region, parts: u32) {
    let Some((x0, y0, x1, y1)) = expanded_bounds(region, width, height) else {
        return;
    };
    let block = (x1 - x0).min(y1 - y0).div_ceil(parts).max(1);
    let stride = width as usize;
    let mut y = y0;
    while y < y1 {
        let y_end = y.saturating_add(block).min(y1);
        let mut x = x0;
        while x < x1 {
            let x_end = x.saturating_add(block).min(x1);
            let mut sums = [0u64; 3];
            let mut count = 0u64;
            let mut py = y;
            while py < y_end {
                let row = py as usize * stride;
                let mut px = x;
                while px < x_end {
                    let index = (row + px as usize) * 3;
                    sums[0] += u64::from(rgb[index]);
                    sums[1] += u64::from(rgb[index + 1]);
                    sums[2] += u64::from(rgb[index + 2]);
                    count += 1;
                    px += 1;
                }
                py += 1;
            }
            let mean = |sum: u64| (sum / count) as u8;
            let color = [mean(sums[0]), mean(sums[1]), mean(sums[2])];
            let mut py = y;
            while py < y_end {
                let row = py as usize * stride;
                let mut px = x;
                while px < x_end {
                    let index = (row + px as usize) * 3;
                    rgb[index] = color[0];
                    rgb[index + 1] = color[1];
                    rgb[index + 2] = color[2];
                    px += 1;
                }
                py += 1;
            }
            x = x_end;
        }
        y = y_end;
    }
}

fn expected_redaction(original: &ImageData, faces: &[Region], plates: &[Region]) -> Vec<u8> {
    let mut rgb = original.as_rgb().to_vec();
    for region in faces {
        pixelate(&mut rgb, original.width(), original.height(), *region, 6);
    }
    for region in plates {
        pixelate(&mut rgb, original.width(), original.height(), *region, 2);
    }
    rgb
}

fn assert_outside_unchanged(original: &ImageData, actual: &ImageData, regions: &[Region]) {
    let width = original.width();
    let height = original.height();
    let mut mask = vec![false; (width as usize) * (height as usize)];
    for region in regions {
        let Some((x0, y0, x1, y1)) = expanded_bounds(*region, width, height) else {
            continue;
        };
        let mut y = y0;
        while y < y1 {
            let mut x = x0;
            while x < x1 {
                mask[y as usize * width as usize + x as usize] = true;
                x += 1;
            }
            y += 1;
        }
    }
    let mut y = 0;
    while y < height {
        let mut x = 0;
        while x < width {
            if !mask[y as usize * width as usize + x as usize] {
                assert_eq!(
                    original.pixel(x, y),
                    actual.pixel(x, y),
                    "pixel {x},{y} outside redaction changed"
                );
            }
            x += 1;
        }
        y += 1;
    }
}

fn assert_region_blocks(image: &ImageData, region: Region, parts: u32) -> Result<()> {
    let (x0, y0, x1, y1) = expanded_bounds(region, image.width(), image.height())
        .ok_or_else(|| anyhow!("region has no area"))?;
    let shorter = (x1 - x0).min(y1 - y0);
    let block = shorter.div_ceil(parts).max(1);
    let blocks = shorter.div_ceil(block).max(1);
    assert!(blocks <= parts, "{blocks} blocks for {parts} parts");
    let mut y = y0;
    while y < y1 {
        let y_end = y.saturating_add(block).min(y1);
        let mut x = x0;
        while x < x1 {
            let x_end = x.saturating_add(block).min(x1);
            let first = image
                .pixel(x, y)
                .ok_or_else(|| anyhow!("block start outside image"))?;
            let mut py = y;
            while py < y_end {
                let mut px = x;
                while px < x_end {
                    let pixel = image
                        .pixel(px, py)
                        .ok_or_else(|| anyhow!("block pixel outside image"))?;
                    assert_eq!(pixel, first, "block is not uniform at {px},{py}");
                    px += 1;
                }
                py += 1;
            }
            x = x_end;
        }
        y = y_end;
    }
    Ok(())
}

fn thumbnail_file(value: &serde_json::Value) -> Result<String> {
    let items = value["thumbnails"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("thumbnails.items is not an array"))?;
    let item = items
        .first()
        .ok_or_else(|| anyhow!("no thumbnail in record"))?;
    let file = item["file"]
        .as_str()
        .ok_or_else(|| anyhow!("thumbnail file is not a string"))?;
    Ok(file.to_owned())
}

// privacy-redaction AC-1: without --no-redact thumbnails come from the redacted image
#[test]
fn default_run_writes_thumbnails() -> Result<()> {
    let bytes = png_bytes(32, 24, gradient)?;
    let settings = settings(false);
    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("face.png"), &bytes)?;
    let faces = FixedFaces(vec![Region::new(4, 4, 8, 8)]);
    let report = run_with(
        root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &faces),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);
    assert_eq!(report.without_thumbnails, 0);
    let value = read_json(&root.join("web/face.png.json"))?;
    assert_eq!(value["redaction"]["status"], "applied");
    assert_eq!(value["faces"]["status"], "found");
    assert_eq!(value["thumbnails"]["status"], "found");
    let file = thumbnail_file(&value)?;
    assert!(root.join("web").join(file).is_file());

    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("plain.png"), &bytes)?;
    let report = run_with(
        root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.without_thumbnails, 0);
    let value = read_json(&root.join("web/plain.png.json"))?;
    assert_eq!(value["redaction"]["status"], "not_needed");
    assert_eq!(value["thumbnails"]["status"], "found");
    assert!(root.join("web").join(thumbnail_file(&value)?).is_file());

    let original = image_data_from_bytes(bytes.clone())?;
    let mut doc = document_from_bytes(bytes, &settings)?;
    let context = StageContext {
        settings: &settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    OcrText.run(&mut doc, &context)?;
    FaceDetection.run(&mut doc, &context)?;
    PrivacyRedact.run(&mut doc, &context)?;
    assert_eq!(doc.display_image()?.as_rgb(), original.as_rgb());
    let value = record_value(&doc)?;
    assert_eq!(value["redaction"]["status"], "not_needed");
    Ok(())
}

// privacy-redaction AC-2: regions are pixelated with a margin while the rest stays unchanged
#[test]
fn regions_pixelated_rest_unchanged() -> Result<()> {
    let bytes = png_bytes(64, 48, gradient)?;
    let original = image_data_from_bytes(bytes.clone())?;
    let settings = settings(false);
    let faces = vec![
        Region::new(0, 0, 10, 8),
        Region::new(8, 6, 12, 10),
        Region::new(50, 30, 1, 1),
        Region::new(58, 42, 6, 6),
    ];
    let plates = vec![Region::new(18, 14, 20, 8), Region::new(35, 35, 2, 3)];
    let text = FixedText(
        plates
            .iter()
            .map(|&region| reading(region, "OD AL 1509"))
            .collect(),
    );
    let face_finder = FixedFaces(faces.clone());
    let mut doc = document_from_bytes(bytes, &settings)?;
    apply_recognition_and_redaction(&mut doc, &settings, &text, &face_finder)?;
    let value = record_value(&doc)?;
    assert_eq!(value["redaction"]["status"], "applied");
    let image = doc.display_image()?;
    let expected = expected_redaction(&original, &faces, &plates);
    assert_eq!(image.as_rgb(), expected.as_slice());
    assert_ne!(image.as_rgb(), original.as_rgb());
    let mut all_regions = faces.clone();
    all_regions.extend(plates.iter().copied());
    assert_outside_unchanged(&original, image, &all_regions);
    assert_region_blocks(image, Region::new(50, 30, 1, 1), 6)?;
    assert_region_blocks(image, Region::new(58, 42, 6, 6), 6)?;
    assert_region_blocks(image, Region::new(35, 35, 2, 3), 2)?;

    // The written thumbnails of every size are those of the redacted image.
    let redacted = image::RgbImage::from_raw(original.width(), original.height(), expected)
        .ok_or_else(|| anyhow!("invalid image size"))?;
    let thumbnails = |bytes: Vec<u8>, no_redact: bool| -> Result<Vec<Vec<u8>>> {
        let dir = tempdir()?;
        fs::write(dir.path().join("photo.png"), bytes)?;
        let settings = Settings {
            sizes: vec![16, 32, 64],
            ..self::settings(no_redact)
        };
        let mut ignore = |_: &PhotoOutcome| {};
        run_with(
            dir.path(),
            &settings,
            &mut ignore,
            &services(&text, &face_finder),
        )?;
        [16, 32, 64]
            .iter()
            .map(|size| {
                Ok(fs::read(
                    dir.path().join(format!("web/photo.png.{size}.jpg")),
                )?)
            })
            .collect()
    };
    let source = png_bytes(64, 48, gradient)?;
    let written = thumbnails(source.clone(), false)?;
    assert_eq!(written, thumbnails(encode_png(&redacted)?, true)?);
    for (redacted, plain) in written.iter().zip(thumbnails(source, true)?) {
        assert_ne!(*redacted, plain);
    }
    Ok(())
}

// privacy-redaction AC-3: failed redaction yields JSON without thumbnails and no fallback image
#[test]
fn failure_yields_json_without_thumbnails() -> Result<()> {
    let bytes = png_bytes(32, 24, gradient)?;
    let settings = settings(false);
    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.png"), &bytes)?;
    let mut outcomes = Vec::new();
    let report = run_with(
        root,
        &settings,
        &mut |outcome| outcomes.push(outcome.clone()),
        &services(&NO_TEXT, &FailingFaces),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);
    assert_eq!(report.without_thumbnails, 1);
    assert_eq!(outcomes.len(), 1);
    let outcome = outcomes
        .first()
        .ok_or_else(|| anyhow!("missing photo outcome"))?;
    assert_eq!(outcome.status, PhotoStatus::Processed);
    let message = outcome
        .message
        .as_deref()
        .ok_or_else(|| anyhow!("missing photo message"))?;
    assert!(message.contains("photo.png"), "{message}");
    assert!(
        message.contains("face detection was undetermined"),
        "{message}"
    );

    let web = root.join("web");
    assert_eq!(list_names(&web)?, ["photo.png.json"]);
    let value = read_json(&web.join("photo.png.json"))?;
    assert_eq!(value["redaction"]["status"], "unavailable");
    assert_eq!(value["thumbnails"]["status"], "undetermined");
    let items = value["thumbnails"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("thumbnails.items is not an array"))?;
    assert!(items.is_empty());
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    let warning = warnings
        .iter()
        .find(|warning| warning["stage"] == "privacy-redact")
        .ok_or_else(|| anyhow!("missing privacy-redact warning"))?;
    let warning_message = warning["message"]
        .as_str()
        .ok_or_else(|| anyhow!("warning message is not a string"))?;
    assert!(warning_message.contains("face detection was undetermined"));
    assert!(!warning_message.contains(&root.display().to_string()));
    assert!(warnings.iter().any(|warning| {
        warning["stage"] == "thumbnail" && warning["code"] == "redaction_unavailable"
    }));

    let report_text = RunReport {
        processed: 1,
        skipped: 0,
        failed: 0,
        without_thumbnails: 1,
        notices: Vec::new(),
    };
    assert_eq!(report, report_text);
    assert_eq!(
        report.to_string(),
        "processed: 1, skipped: 0, failed: 0, without thumbnails: 1"
    );

    let mut messages = Vec::new();
    run_with(
        root,
        &settings,
        &mut |outcome| messages.extend(outcome.message.clone()),
        &services(&FailingText, &NO_FACES),
    )?;
    assert_eq!(messages.len(), 1);
    assert!(messages[0].contains("text recognition was undetermined"));
    assert_eq!(list_names(&web)?, ["photo.png.json"]);

    let mut doc = document_from_bytes(bytes, &settings)?;
    let failing = FailingFaces;
    let context = StageContext {
        settings: &settings,
        places: None,
        text: &NO_TEXT,
        faces: &failing,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    FaceDetection.run(&mut doc, &context)?;
    assert!(matches!(
        doc.display_image(),
        Err(DisplayImageError::RedactionUnavailable)
    ));
    PrivacyRedact.run(&mut doc, &context)?;
    assert!(matches!(
        doc.display_image(),
        Err(DisplayImageError::RedactionUnavailable)
    ));
    let value = record_value(&doc)?;
    assert_eq!(value["redaction"]["status"], "unavailable");
    Ok(())
}

// privacy-redaction AC-4: every region has at most 6 face or 2 plate blocks on its shorter side
#[test]
fn few_blocks_for_any_size() -> Result<()> {
    let sizes = [
        (1u32, 1u32),
        (2, 5),
        (5, 2),
        (7, 7),
        (12, 12),
        (16, 9),
        (30, 20),
        (43, 31),
    ];
    let bytes = png_bytes(64, 48, gradient)?;
    let original = image_data_from_bytes(bytes.clone())?;
    let settings = settings(false);
    for (width, height) in sizes {
        let region = Region::new((64 - width) / 2, (48 - height) / 2, width, height);
        let faces = FixedFaces(vec![region]);
        let mut face_doc = document_from_bytes(bytes.clone(), &settings)?;
        apply_recognition_and_redaction(&mut face_doc, &settings, &NO_TEXT, &faces)?;
        let image = face_doc.display_image()?;
        let expected = expected_redaction(&original, &[region], &[]);
        assert_eq!(image.as_rgb(), expected.as_slice(), "face {width}x{height}");
        assert_region_blocks(image, region, 6)?;

        let text = FixedText(vec![reading(region, "OD AL 1509")]);
        let mut plate_doc = document_from_bytes(bytes.clone(), &settings)?;
        apply_recognition_and_redaction(&mut plate_doc, &settings, &text, &NO_FACES)?;
        let image = plate_doc.display_image()?;
        let expected = expected_redaction(&original, &[], &[region]);
        assert_eq!(
            image.as_rgb(),
            expected.as_slice(),
            "plate {width}x{height}"
        );
        assert_region_blocks(image, region, 2)?;
    }
    Ok(())
}

// privacy-redaction AC-5: --no-redact creates thumbnails without changing the image
#[test]
fn no_redact_keeps_image() -> Result<()> {
    let bytes = png_bytes(32, 24, gradient)?;
    let original = image_data_from_bytes(bytes.clone())?;
    let settings = settings(true);
    let face = Region::new(4, 4, 8, 8);
    let faces = FixedFaces(vec![face]);
    let mut doc = document_from_bytes(bytes.clone(), &settings)?;
    let context = StageContext {
        settings: &settings,
        places: None,
        text: &NO_TEXT,
        faces: &faces,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    FaceDetection.run(&mut doc, &context)?;
    PrivacyRedact.run(&mut doc, &context)?;
    assert_eq!(doc.display_image()?.as_rgb(), original.as_rgb());
    let value = record_value(&doc)?;
    assert_eq!(value["redaction"]["status"], "disabled");
    assert_eq!(value["faces"]["status"], "found");

    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.png"), &bytes)?;
    let report = run_with(
        root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &FixedFaces(vec![face])),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.without_thumbnails, 0);
    let value = read_json(&root.join("web/photo.png.json"))?;
    assert_eq!(value["redaction"]["status"], "disabled");
    assert_eq!(value["thumbnails"]["status"], "found");
    assert!(root.join("web").join(thumbnail_file(&value)?).is_file());
    Ok(())
}

// privacy-redaction AC-6: no unredacted image file is written while redaction is required
#[test]
fn no_unredacted_file_is_written() -> Result<()> {
    let bytes = png_bytes(32, 24, gradient)?;
    let settings = settings(false);
    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.png"), &bytes)?;
    let faces = FixedFaces(vec![Region::new(4, 4, 8, 8)]);
    let report = run_with(
        root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &faces),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);

    let web = root.join("web");
    let value = read_json(&web.join("photo.png.json"))?;
    assert_eq!(value["redaction"]["status"], "applied");
    let file = thumbnail_file(&value)?;
    let mut expected = vec!["photo.png.json".to_owned(), file];
    expected.sort();
    assert_eq!(list_names(&web)?, expected);
    for name in list_names(&web)? {
        assert!(!name.starts_with(".flagged_thumbs-"), "{name}");
        assert_ne!(name, "photo.png");
    }
    assert_eq!(list_names(root)?, ["photo.png", "web"]);

    let original = image_data_from_bytes(bytes.clone())?;
    let mut doc = document_from_bytes(bytes, &settings)?;
    apply_recognition_and_redaction(&mut doc, &settings, &NO_TEXT, &faces)?;
    assert_ne!(doc.display_image()?.as_rgb(), original.as_rgb());
    Ok(())
}

// privacy-redaction AC-7: earlier thumbnails are removed, also when redaction fails
#[test]
fn earlier_thumbnails_are_removed() -> Result<()> {
    let bytes = png_bytes(32, 24, gradient)?;
    let no_redact_settings = settings(true);
    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.png"), &bytes)?;
    run_with(
        root,
        &no_redact_settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    let web = root.join("web");
    assert!(web.join("photo.png.16.jpg").is_file());

    let mut redacted_settings = settings(false);
    redacted_settings.sizes = vec![32];
    let faces = FixedFaces(vec![Region::new(4, 4, 8, 8)]);
    let report = run_with(
        root,
        &redacted_settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &faces),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.without_thumbnails, 0);
    assert!(!web.join("photo.png.16.jpg").exists());
    assert!(web.join("photo.png.32.jpg").is_file());
    let value = read_json(&web.join("photo.png.json"))?;
    assert_eq!(value["redaction"]["status"], "applied");
    assert_eq!(value["thumbnails"]["status"], "found");

    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.png"), &bytes)?;
    run_with(
        root,
        &no_redact_settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    let web = root.join("web");
    assert!(web.join("photo.png.16.jpg").is_file());
    let report = run_with(
        root,
        &settings(false),
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &FailingFaces),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.without_thumbnails, 1);
    assert!(!web.join("photo.png.16.jpg").exists());
    assert_eq!(list_names(&web)?, ["photo.png.json"]);
    let value = read_json(&web.join("photo.png.json"))?;
    assert_eq!(value["redaction"]["status"], "unavailable");
    assert_eq!(value["thumbnails"]["status"], "undetermined");

    // An interrupted run with --no-redact can leave an unredacted temporary file behind.
    let remnant = web.join(".flagged_thumbs-unredacted-x1.tmp");
    let other = web.join(".flagged_thumbs-x2.tmp");
    fs::write(&remnant, b"image")?;
    fs::write(&other, b"json")?;
    let mut ignore = |_: &PhotoOutcome| {};
    run_with(
        root,
        &no_redact_settings,
        &mut ignore,
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert!(remnant.exists() && other.exists());
    run_with(
        root,
        &settings(false),
        &mut ignore,
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert!(!remnant.exists() && other.exists());
    Ok(())
}

// privacy-redaction AC-17: a model failure on one photo does not stop the run
#[test]
fn model_failure_does_not_stop_run() -> Result<()> {
    struct FailOnWidth {
        width: u32,
    }

    impl FaceFinder for FailOnWidth {
        fn find(&self, image: &ImageData) -> Result<Vec<Region>, VisionError> {
            if image.width() == self.width {
                Err(VisionError::Inference("test failure".to_owned()))
            } else {
                Ok(Vec::new())
            }
        }
    }

    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("failed.png"), png_bytes(16, 16, gradient)?)?;
    fs::write(root.join("ok.png"), png_bytes(20, 16, gradient)?)?;
    let report = run_with(
        root,
        &settings(false),
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &FailOnWidth { width: 16 }),
    )?;
    assert_eq!(report.processed, 2);
    assert_eq!(report.failed, 0);
    assert_eq!(report.without_thumbnails, 1);

    let web = root.join("web");
    assert!(web.join("ok.png.json").is_file());
    assert!(web.join("failed.png.json").is_file());
    let failed = read_json(&web.join("failed.png.json"))?;
    assert_eq!(failed["redaction"]["status"], "unavailable");
    assert_eq!(failed["thumbnails"]["status"], "undetermined");
    let ok = read_json(&web.join("ok.png.json"))?;
    assert_eq!(ok["redaction"]["status"], "not_needed");
    assert_eq!(ok["thumbnails"]["status"], "found");
    assert!(web.join(thumbnail_file(&ok)?).is_file());
    Ok(())
}

// privacy-redaction AC-18: two runs with the same photo and options give the same result
#[test]
fn repeat_gives_same_result() -> Result<()> {
    let bytes = png_bytes(32, 24, gradient)?;
    let settings = settings(false);
    let faces = FixedFaces(vec![Region::new(4, 4, 12, 10)]);
    let text = FixedText(vec![reading(Region::new(18, 12, 8, 5), "OD AL 1509")]);
    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.png"), &bytes)?;
    let first_report = run_with(
        root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&text, &faces),
    )?;
    assert_eq!(first_report.processed, 1);
    let mut first_value = read_json(&root.join("web/photo.png.json"))?;
    let first_thumb = thumbnail_file(&first_value)?;
    let first_bytes = fs::read(root.join("web").join(&first_thumb))?;
    let second_report = run_with(
        root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&text, &faces),
    )?;
    assert_eq!(second_report, first_report);
    let mut second_value = read_json(&root.join("web/photo.png.json"))?;
    assert_eq!(thumbnail_file(&second_value)?, first_thumb);
    assert_eq!(fs::read(root.join("web").join(&first_thumb))?, first_bytes);
    for value in [&mut first_value, &mut second_value] {
        let object = value
            .as_object_mut()
            .ok_or_else(|| anyhow!("record is not an object"))?;
        object.remove("processed_at");
    }
    assert_eq!(first_value, second_value);

    let photo = image_data_from_fixture("formats/apollo11.png")?;
    let (faces, texts) = (YuNetDetector::new()?, PaddleOcrEngine::new()?);
    let first = (faces.find(&photo)?, texts.read(&photo)?);
    assert!(!first.0.is_empty() && !first.1.is_empty());
    assert_eq!(first, (faces.find(&photo)?, texts.read(&photo)?));
    Ok(())
}

struct Counts {
    active: AtomicUsize,
    max_active: AtomicUsize,
    calls: AtomicUsize,
}

impl Counts {
    fn new() -> Self {
        Self {
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
        }
    }

    fn enter(&self, delay: Duration) {
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(now, Ordering::SeqCst);
        self.calls.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(delay);
    }

    fn leave(&self) {
        self.active.fetch_sub(1, Ordering::SeqCst);
    }
}

struct CountingText {
    counts: Arc<Counts>,
    delay: Duration,
}

impl TextReader for CountingText {
    fn read(&self, _image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        self.counts.enter(self.delay);
        self.counts.leave();
        Ok(Vec::new())
    }
}

struct CountingFaces {
    counts: Arc<Counts>,
    delay: Duration,
}

impl FaceFinder for CountingFaces {
    fn find(&self, _image: &ImageData) -> Result<Vec<Region>, VisionError> {
        self.counts.enter(self.delay);
        self.counts.leave();
        Ok(Vec::new())
    }
}

// privacy-redaction AC-19: concurrent model runs stay within MAX_PARALLEL_MODEL_RUNS
#[test]
fn parallel_model_runs_are_limited() -> Result<()> {
    let count = (MAX_PARALLEL_MODEL_RUNS * 2).max(8);
    let dir = tempdir()?;
    let root = dir.path();
    let bytes = png_bytes(16, 16, gradient)?;
    for index in 0..count {
        fs::write(root.join(format!("{index}.png")), &bytes)?;
    }
    let counts = Arc::new(Counts::new());
    let delay = Duration::from_millis(75);
    let text = CountingText {
        counts: Arc::clone(&counts),
        delay,
    };
    let faces = CountingFaces {
        counts: Arc::clone(&counts),
        delay,
    };
    let report = run_with(
        root,
        &settings(false),
        &mut |_: &PhotoOutcome| {},
        &services(&text, &faces),
    )?;
    assert_eq!(report.processed, count);
    assert_eq!(report.failed, 0);
    assert_eq!(report.without_thumbnails, 0);
    let max_active = counts.max_active.load(Ordering::SeqCst);
    assert!(
        max_active <= MAX_PARALLEL_MODEL_RUNS,
        "too many concurrent model runs: {max_active}"
    );
    assert_eq!(counts.active.load(Ordering::SeqCst), 0);
    assert!(counts.calls.load(Ordering::SeqCst) >= count * 2);
    let available = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1);
    if available >= MAX_PARALLEL_MODEL_RUNS {
        assert_eq!(
            max_active, MAX_PARALLEL_MODEL_RUNS,
            "model run limit was not reached"
        );
    }
    Ok(())
}

// privacy-redaction AC-20: the JSON schema version stays 1 and adds the redaction statuses
#[test]
fn schema_version_stays_one() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(
        serde_json::to_string(&RedactionStatus::Applied)?,
        "\"applied\""
    );
    assert_eq!(
        serde_json::to_string(&RedactionStatus::NotNeeded)?,
        "\"not_needed\""
    );
    assert_eq!(
        serde_json::to_string(&RedactionStatus::Disabled)?,
        "\"disabled\""
    );
    assert_eq!(
        serde_json::to_string(&RedactionStatus::Unavailable)?,
        "\"unavailable\""
    );
    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.png"), png_bytes(24, 16, gradient)?)?;
    run_with(
        root,
        &settings(false),
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    let value = read_json(&root.join("web/photo.png.json"))?;
    assert_eq!(value["schema_version"], 1);
    let redaction = value["redaction"]
        .as_object()
        .ok_or_else(|| anyhow!("redaction is not an object"))?;
    assert_eq!(redaction.len(), 1);
    assert_eq!(value["redaction"]["status"], "not_needed");
    Ok(())
}
