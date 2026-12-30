mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{ImageData, Region, Settings, ThumbnailFormat, SCHEMA_VERSION};
use flagged_thumbs::pipeline::{
    run_with, PhotoOutcome, PhotoStatus, Services, MAX_PARALLEL_MODEL_RUNS, STAGE_ORDER,
};
use flagged_thumbs::stages::ports::{FaceFinder, Tag, Tagger, TextReader, TextRegion, VisionError};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn settings() -> Settings {
    Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ..Settings::default()
    }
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

struct CountingTags {
    counts: Arc<Counts>,
    delay: Duration,
}

impl Tagger for CountingTags {
    fn tags(&self, _image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        self.counts.enter(self.delay);
        self.counts.leave();
        Ok(Vec::new())
    }
}

// photo-insights AC-17: all twelve stages run in the fixed source order
#[test]
fn all_stages_in_source_order() -> Result<()> {
    let names: Vec<&str> = STAGE_ORDER.iter().map(|stage| stage.as_str()).collect();
    assert_eq!(
        names,
        [
            "metadata",
            "image-convert",
            "reversegeo",
            "countryflag",
            "ai-tagging",
            "duplicate",
            "timeline",
            "weather-enrich",
            "ocr-text",
            "face-detection",
            "privacy-redact",
            "thumbnail",
        ]
    );
    Ok(())
}

// photo-insights AC-18: tagging shares the model run limit with text and face recognition
#[test]
fn tagging_shares_the_model_limit() -> Result<()> {
    let count = (MAX_PARALLEL_MODEL_RUNS * 2).max(8);
    let dir = tempdir()?;
    let root = dir.path();
    let image = image::RgbImage::from_pixel(16, 16, image::Rgb([40, 80, 120]));
    let bytes = encode_png(&image)?;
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
    let tags = CountingTags {
        counts: Arc::clone(&counts),
        delay,
    };
    let services = Services {
        text: &text,
        faces: &faces,
        tagger: &tags,
        weather: None,
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings(), &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, count);
    assert_eq!(report.failed, 0);
    assert_eq!(report.without_thumbnails, 0);
    assert!(report.notices.is_empty());
    let max_active = counts.max_active.load(Ordering::SeqCst);
    assert!(
        max_active <= MAX_PARALLEL_MODEL_RUNS,
        "too many concurrent model runs: {max_active}"
    );
    assert_eq!(counts.active.load(Ordering::SeqCst), 0);
    assert!(counts.calls.load(Ordering::SeqCst) >= count * 3);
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

struct SingleTag;

impl Tagger for SingleTag {
    fn tags(&self, _image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        Ok(vec![Tag {
            label: "a car".to_owned(),
            confidence: 0.62,
        }])
    }
}

// photo-insights AC-20: the JSON schema version stays one with tags, duplicates and weather
#[test]
fn schema_version_stays_one() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    let dir = tempdir()?;
    let root = dir.path();
    let image = image::RgbImage::from_pixel(16, 16, image::Rgb([10, 20, 30]));
    fs::write(root.join("photo.png"), encode_png(&image)?)?;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &SingleTag,
        weather: None,
        timezone: None,
        description: None,
    };
    let report = run_with(root, &settings(), &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);
    let value = read_json(&root.join("web/photo.png.json"))?;
    assert_eq!(value["schema_version"], 1);
    let duplicates = value["duplicates"]
        .as_object()
        .ok_or_else(|| anyhow!("duplicates is not an object"))?;
    assert!(duplicates.contains_key("status"));
    assert!(duplicates.contains_key("items"));
    let weather = value["weather"]
        .as_object()
        .ok_or_else(|| anyhow!("weather is not an object"))?;
    assert_eq!(
        weather.get("status").and_then(|value| value.as_str()),
        Some("disabled")
    );
    let tags = value["tags"]
        .as_object()
        .ok_or_else(|| anyhow!("tags is not an object"))?;
    assert_eq!(
        tags.get("status").and_then(|value| value.as_str()),
        Some("found")
    );
    assert_eq!(
        tags.get("model").and_then(|value| value.as_str()),
        Some("clip-vit-b32")
    );
    let items = tags
        .get("items")
        .and_then(|value| value.as_array())
        .ok_or_else(|| anyhow!("tags.items is not an array"))?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["label"], "a car");
    assert_eq!(items[0]["confidence"], serde_json::json!(0.62));
    Ok(())
}

// photo-insights AC-19: records are complete before comparison and keep their data afterwards
#[test]
fn record_is_complete_before_comparison() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let pattern = image::RgbImage::from_fn(48, 36, |x, y| {
        image::Rgb([
            (x * 255 / 47) as u8,
            (y * 255 / 35) as u8,
            ((x + y) * 3 % 256) as u8,
        ])
    });
    let similar = encode_png(&pattern)?;
    let other = encode_png(&image::RgbImage::from_pixel(
        32,
        24,
        image::Rgb([90, 160, 210]),
    ))?;
    fs::write(root.join("a.png"), &similar)?;
    fs::write(root.join("b.png"), &similar)?;
    fs::write(root.join("c.png"), &other)?;

    let mut early: Vec<(PathBuf, Value)> = Vec::new();
    let mut early_error: Option<String> = None;
    let report = run_with(
        root,
        &settings(),
        &mut |outcome: &PhotoOutcome| {
            if outcome.status != PhotoStatus::Processed {
                return;
            }
            let Some(name) = outcome.path.file_name().and_then(|name| name.to_str()) else {
                early_error = Some("file name is not valid UTF-8".to_owned());
                return;
            };
            let Some(parent) = outcome.path.parent() else {
                early_error = Some("photo has no parent folder".to_owned());
                return;
            };
            let web = parent.join("web");
            let path = web.join(format!("{name}.json"));
            let value = match fs::read(&path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    serde_json::from_slice::<Value>(&bytes).map_err(|error| error.to_string())
                }) {
                Ok(value) => value,
                Err(error) => {
                    early_error = Some(error);
                    return;
                }
            };
            if value["duplicates"]["status"] != "undetermined" {
                early_error = Some(format!("{name}: duplicates is not undetermined"));
                return;
            }
            let Some(items) = value["thumbnails"]["items"].as_array() else {
                early_error = Some(format!("{name}: thumbnails.items is not an array"));
                return;
            };
            if items.is_empty() {
                early_error = Some(format!("{name}: no thumbnails present"));
                return;
            }
            for item in items {
                let Some(file) = item["file"].as_str() else {
                    early_error = Some(format!("{name}: thumbnail file is not a string"));
                    return;
                };
                if !web.join(file).is_file() {
                    early_error = Some(format!("{name}: thumbnail {file} is missing"));
                    return;
                }
            }
            let Some(list) = value["warnings"].as_array() else {
                early_error = Some(format!("{name}: warnings is not an array"));
                return;
            };
            if !list.iter().any(|warning| {
                warning["stage"] == "duplicate" && warning["code"] == "duplicates_not_compared"
            }) {
                early_error = Some(format!("{name}: comparison warning is missing"));
                return;
            }
            early.push((path, value));
        },
        &services(&NO_TEXT, &NO_FACES),
    )?;
    if let Some(error) = early_error {
        return Err(anyhow!(error));
    }
    assert_eq!(report.processed, 3);
    assert_eq!(report.failed, 0);
    assert!(report.notices.is_empty());
    assert_eq!(early.len(), 3);

    let mut found_count = 0usize;
    let mut none_count = 0usize;
    for (path, initial) in early {
        let final_value = read_json(&path)?;
        assert_eq!(initial["processed_at"], final_value["processed_at"]);
        let duplicates = final_value["duplicates"]["items"]
            .as_array()
            .ok_or_else(|| anyhow!("duplicates.items is not an array"))?;
        match final_value["duplicates"]["status"].as_str() {
            Some("found") => {
                found_count += 1;
                assert!(!duplicates.is_empty());
            }
            Some("none") => {
                none_count += 1;
                assert!(duplicates.is_empty());
            }
            other => return Err(anyhow!("unexpected duplicates status {other:?}")),
        }
        let initial_warnings = initial["warnings"]
            .as_array()
            .ok_or_else(|| anyhow!("initial warnings is not an array"))?;
        let final_warnings = final_value["warnings"]
            .as_array()
            .ok_or_else(|| anyhow!("final warnings is not an array"))?;
        let expected_warnings: Vec<Value> = initial_warnings
            .iter()
            .filter(|warning| {
                !(warning["stage"] == "duplicate" && warning["code"] == "duplicates_not_compared")
            })
            .cloned()
            .collect();
        assert_eq!(final_warnings, &expected_warnings);
        let mut before = initial.clone();
        let mut after = final_value.clone();
        for value in [&mut before, &mut after] {
            let object = value
                .as_object_mut()
                .ok_or_else(|| anyhow!("record is not an object"))?;
            object.remove("duplicates");
            object.remove("warnings");
        }
        assert_eq!(before, after);
    }
    assert_eq!(found_count, 2);
    assert_eq!(none_count, 1);
    let names = list_names(&root.join("web"))?;
    assert!(names
        .iter()
        .all(|name| !name.starts_with(".flagged_thumbs-")));

    let deleted_dir = tempdir()?;
    let deleted_root = deleted_dir.path();
    fs::write(deleted_root.join("a.png"), &similar)?;
    fs::write(deleted_root.join("b.png"), &similar)?;
    let target = deleted_root.join("web/a.png.json");
    let mut calls = 0usize;
    let mut delete_error: Option<String> = None;
    let report = run_with(
        deleted_root,
        &settings(),
        &mut |outcome: &PhotoOutcome| {
            if outcome.status != PhotoStatus::Processed {
                return;
            }
            calls += 1;
            if calls == 2 {
                let error = fs::remove_file(&target).err();
                delete_error = error.map(|error| error.to_string());
            }
        },
        &services(&NO_TEXT, &NO_FACES),
    )?;
    if let Some(error) = delete_error {
        return Err(anyhow!(error));
    }
    assert_eq!(calls, 2);
    assert_eq!(report.processed, 2);
    assert_eq!(report.failed, 0);
    assert_eq!(report.notices.len(), 1);
    assert!(report.notices[0].contains('1'), "{}", report.notices[0]);
    assert!(!target.exists());
    let remaining = read_json(&deleted_root.join("web/b.png.json"))?;
    assert_eq!(remaining["duplicates"]["status"], "found");
    Ok(())
}
