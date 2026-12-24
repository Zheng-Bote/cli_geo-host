mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{ImageData, Region, Settings, ThumbnailFormat, SCHEMA_VERSION};
use flagged_thumbs::pipeline::{run_with, PhotoOutcome, Services, MAX_PARALLEL_MODEL_RUNS};
use flagged_thumbs::stages::ports::{FaceFinder, Tag, Tagger, TextReader, TextRegion, VisionError};
use std::fs;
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

// photo-insights AC-20: the JSON schema version stays one when tags are added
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
    };
    let report = run_with(root, &settings(), &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);
    let value = read_json(&root.join("web/photo.png.json"))?;
    assert_eq!(value["schema_version"], 1);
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
