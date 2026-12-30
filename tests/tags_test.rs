mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{Document, ImageData, Settings, ThumbnailFormat, SCHEMA_VERSION};
use flagged_thumbs::pipeline::tag_model::{
    MODEL_FILE_NAME, MODEL_NAME, MODEL_SHA256, MODEL_SIZE_BYTES,
};
use flagged_thumbs::pipeline::{run, PhotoOutcome};
use flagged_thumbs::stages::ai_tagging::AiTagging;
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::ports::{Stage, StageContext, Tag, Tagger, VisionError};
use flagged_thumbs::stages::vision;
use std::fmt::Write as _;
use std::fs::{self, File};
use tempfile::tempdir;

struct FixedTags(Vec<Tag>);

impl Tagger for FixedTags {
    fn tags(&self, _image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        Ok(self.0.clone())
    }
}

struct FailingTags(VisionError);

impl Tagger for FailingTags {
    fn tags(&self, _image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        Err(self.0.clone())
    }
}

fn tag(label: &str, confidence: f32) -> Tag {
    Tag {
        label: label.to_owned(),
        confidence,
    }
}

fn stage_settings() -> Settings {
    Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ..Settings::default()
    }
}

fn run_tagging(tagger: &dyn Tagger, settings: &Settings) -> Result<serde_json::Value> {
    let image = image::RgbImage::from_pixel(8, 8, image::Rgb([12, 34, 56]));
    let bytes = encode_png(&image)?;
    let mut doc = Document::new("photo.png".to_owned(), bytes, None, settings.clone());
    let convert = StageContext {
        settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    ImageConvert.run(&mut doc, &convert)?;
    let context = StageContext {
        settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger,
        weather: None,
        timezone: None,
    };
    AiTagging.run(&mut doc, &context)?;
    let record = doc.photo_record(jiff::Timestamp::now())?;
    Ok(serde_json::to_value(record)?)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn assert_confidence(actual: Option<f64>, expected: f64) -> Result<()> {
    let actual = actual.ok_or_else(|| anyhow!("confidence is not a number"))?;
    assert!(
        (actual - expected).abs() < 1e-9,
        "confidence {actual}, expected {expected}"
    );
    Ok(())
}

// photo-insights AC-1: expected labels appear on the licensed test photos
// clip-fp16-model AC-2: expected labels appear reliably with the saturation-free FP16 CLIP model
#[ignore = "needs the tag model"]
#[test]
fn expected_labels_on_test_photos() -> Result<()> {
    let model = std::env::var("FLAGGED_THUMBS_TAG_MODEL")
        .map_err(|_| anyhow!("FLAGGED_THUMBS_TAG_MODEL is not set"))?;
    let model_path = std::path::PathBuf::from(model);
    let dir = tempdir()?;
    let root = dir.path();
    let cases = [
        ("photos/apollo11.jpg", "apollo11.jpg", "a space suit"),
        (
            "photos/expedition64.jpg",
            "expedition64.jpg",
            "a spacecraft",
        ),
        (
            "photos/georgia_embassy_001d46.jpg",
            "georgia_embassy_001d46.jpg",
            "a car",
        ),
        (
            "photos/liechtenstein_fl9.jpg",
            "liechtenstein_fl9.jpg",
            "a car",
        ),
        (
            "photos/st_gallen_sg346753.jpg",
            "st_gallen_sg346753.jpg",
            "a car",
        ),
        ("photos/strass.jpg", "strass.jpg", "a road sign"),
    ];
    for (fixture, name, _) in cases {
        copy_fixture(fixture, &root.join(name))?;
    }
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--tag-model".to_owned(),
        path_arg(&model_path)?,
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    for (_, name, expected) in cases {
        let value = read_json(&root.join("web").join(format!("{name}.json")))?;
        let items = value["tags"]["items"]
            .as_array()
            .ok_or_else(|| anyhow!("tags.items is not an array for {name}"))?;
        let labels: Vec<&str> = items
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(
            labels.contains(&expected),
            "{name}: expected {expected:?} in {labels:?} (tags={}, warnings={})",
            value["tags"],
            value["warnings"]
        );
    }
    Ok(())
}

// photo-insights AC-2: at most five known labels, ordered by confidence and rounded
#[test]
fn at_most_five_known_labels() -> Result<()> {
    let settings = stage_settings();
    let many = FixedTags(vec![
        tag("a space suit", 0.987_65),
        tag("a car", 0.875),
        tag("a road sign", 0.749),
        tag("a mountain landscape", 0.62),
        tag("a church", 0.511),
        tag("a mosque", 0.3333),
        tag("a castle", 0.2),
    ]);
    let value = run_tagging(&many, &settings)?;
    assert_eq!(value["tags"]["status"], "found");
    assert_eq!(value["tags"]["model"], "clip-vit-b32");
    let items = value["tags"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("tags.items is not an array"))?;
    let labels: Vec<&str> = items
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "a space suit",
            "a car",
            "a road sign",
            "a mountain landscape",
            "a church",
        ]
    );
    let expected = [0.99, 0.88, 0.75, 0.62, 0.51];
    for (item, expected) in items.iter().zip(expected) {
        assert_confidence(item["confidence"].as_f64(), expected)?;
    }
    let serialized = serde_json::to_string(&value)?;
    assert!(serialized.contains("\"confidence\":0.62"), "{serialized}");
    assert!(!serialized.contains("0.6200000047"), "{serialized}");

    let near = FixedTags(vec![
        tag("a cat", 0.8),
        tag("a dog", 0.5),
        tag("a bird", 0.3),
        tag("a fish", 0.10),
        tag("a bee", 0.099),
    ]);
    let value = run_tagging(&near, &settings)?;
    let items = value["tags"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("tags.items is not an array"))?;
    let labels: Vec<&str> = items
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert_eq!(labels, ["a cat", "a dog", "a bird", "a fish"]);
    let expected = [0.8, 0.5, 0.3, 0.1];
    for (item, expected) in items.iter().zip(expected) {
        assert_confidence(item["confidence"].as_f64(), expected)?;
    }

    let labels = vision::clip::Labels::parse(vision::clip::LABELS)?;
    let text_names: Vec<String> = vision::clip::LABELS_TEXT
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    assert_eq!(labels.names, text_names);
    assert_eq!(
        labels.vectors.len(),
        labels.names.len() * vision::clip::EMBEDDING_DIM
    );
    assert_eq!(
        hex_encode(&labels.labels_sha256),
        sha256_hex(vision::clip::LABELS_TEXT.as_bytes())
    );
    Ok(())
}

// photo-insights AC-3: labels contain no personal attributes, while buildings stay allowed
#[test]
fn no_personal_attributes_in_labels() -> Result<()> {
    let labels = vision::clip::Labels::parse(vision::clip::LABELS)?;
    let forbidden = [
        "man",
        "woman",
        "boy",
        "girl",
        "child",
        "baby",
        "kid",
        "toddler",
        "infant",
        "old",
        "young",
        "elderly",
        "teenager",
        "adult",
        "male",
        "female",
        "gay",
        "lesbian",
        "transgender",
        "queer",
        "asian",
        "african",
        "european",
        "american",
        "indian",
        "chinese",
        "japanese",
        "arab",
        "latino",
        "hispanic",
        "native",
        "immigrant",
        "black person",
        "white person",
        "dark skin",
        "light skin",
        "brown skin",
        "skin colour",
        "skin color",
        "muslim",
        "christian",
        "jewish",
        "hindu",
        "buddhist",
        "sikh",
        "catholic",
        "beautiful",
        "ugly",
        "pretty",
        "handsome",
        "attractive",
        "fat",
        "thin",
        "slim",
        "overweight",
        "obese",
        "tall",
        "short",
        "disabled",
        "sick",
        "ill",
        "injured",
        "blind",
        "deaf",
        "wheelchair",
        "doctor",
        "nurse",
        "soldier",
        "police",
        "officer",
        "teacher",
        "student",
        "worker",
        "farmer",
        "chef",
        "lawyer",
        "engineer",
        "firefighter",
        "pilot",
        "driver",
    ];
    for label in &labels.names {
        let normalized = label.to_lowercase();
        let words: Vec<&str> = normalized
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        for term in forbidden {
            let term_words: Vec<&str> = term.split_whitespace().collect();
            let found = words
                .windows(term_words.len())
                .any(|window| window == term_words.as_slice());
            assert!(!found, "label {label:?} contains forbidden term {term:?}");
        }
    }
    assert!(labels.names.iter().any(|name| name == "a church"));
    assert!(labels.names.iter().any(|name| name == "a mosque"));
    Ok(())
}

// photo-insights AC-4: a missing or changed model yields one notice and complete output
#[test]
fn missing_or_changed_model_gives_one_notice() -> Result<()> {
    enum ModelFile {
        Missing,
        Small,
        RightSize,
    }

    let photo = fs::read(fixture_path("formats/apollo11.png"))?;
    for (label, state) in [
        ("missing", ModelFile::Missing),
        ("small", ModelFile::Small),
        ("right size", ModelFile::RightSize),
    ] {
        let dir = tempdir()?;
        let root = dir.path();
        fs::write(root.join("a.png"), &photo)?;
        fs::write(root.join("b.png"), &photo)?;
        let model_dir = tempdir()?;
        let model_path = model_dir.path().join("model.onnx");
        match state {
            ModelFile::Missing => {}
            ModelFile::Small => fs::write(&model_path, b"wrong model")?,
            ModelFile::RightSize => {
                let file = File::create(&model_path)?;
                file.set_len(MODEL_SIZE_BYTES)?;
            }
        }
        let settings = Settings {
            offline: true,
            no_redact: true,
            sizes: vec![16],
            thumbnail_format: ThumbnailFormat::Jpeg,
            tag_model: Some(model_path.clone()),
            ..Settings::default()
        };
        let report = run(root, &settings, &mut |_: &PhotoOutcome| {})?;
        assert_eq!(report.processed, 2, "{label}");
        assert_eq!(report.failed, 0, "{label}");
        assert_eq!(report.notices.len(), 1, "{label}");
        let notice = &report.notices[0];
        assert!(notice.contains("tag model unavailable"), "{notice}");
        assert!(
            notice.contains(&model_path.display().to_string()),
            "{notice}"
        );
        assert!(notice.contains("tools/fetch-tag-model.sh"), "{notice}");

        for name in ["a.png", "b.png"] {
            let value = read_json(&root.join("web").join(format!("{name}.json")))?;
            assert_eq!(value["schema_version"], 1, "{label} {name}");
            assert_eq!(value["tags"]["status"], "undetermined", "{label} {name}");
            assert!(value["tags"].get("model").is_none(), "{label} {name}");
            assert_eq!(value["tags"]["items"], serde_json::json!([]));
            let warnings = value["warnings"]
                .as_array()
                .ok_or_else(|| anyhow!("warnings is not an array"))?;
            assert!(
                warnings.iter().any(|warning| {
                    warning["stage"] == "ai-tagging" && warning["code"] == "tag_model_unavailable"
                }),
                "{label} {name}: {value}"
            );
            let items = value["thumbnails"]["items"]
                .as_array()
                .ok_or_else(|| anyhow!("thumbnails.items is not an array"))?;
            let file = items
                .first()
                .and_then(|item| item["file"].as_str())
                .ok_or_else(|| anyhow!("missing thumbnail for {name}"))?;
            assert!(root.join("web").join(file).is_file(), "{label} {name}");
            let serialized = serde_json::to_string(&value)?;
            assert!(
                !serialized.contains(&root.display().to_string()),
                "{label} {name} contains the folder path"
            );
            assert!(
                !serialized.contains(&model_path.display().to_string()),
                "{label} {name} contains the model path"
            );
        }

        let out = run_cli(&[
            "--offline".to_owned(),
            "--no-redact".to_owned(),
            "--sizes".to_owned(),
            "16".to_owned(),
            "--format".to_owned(),
            "jpeg".to_owned(),
            "--tag-model".to_owned(),
            path_arg(&model_path)?,
            path_arg(root)?,
        ])?;
        assert_eq!(
            out.status.code(),
            Some(0),
            "{label}: stderr: {}",
            stderr_text(&out)
        );
        let stdout = stdout_text(&out);
        assert!(stdout.contains("processed: 2"), "{label}: {stdout}");
        assert!(stdout.contains("failed: 0"), "{label}: {stdout}");
        let stderr = stderr_text(&out);
        let mut lines = stderr.lines();
        let line = lines
            .next()
            .ok_or_else(|| anyhow!("{label}: missing notice: {stderr}"))?;
        assert!(lines.next().is_none(), "{label}: {stderr}");
        assert!(line.contains("tag model unavailable"), "{label}: {stderr}");
    }
    Ok(())
}

// photo-insights AC-5: no confident tag differs from an undetermined model
#[test]
fn none_differs_from_undetermined() -> Result<()> {
    let settings = stage_settings();
    let none_value = run_tagging(&NO_TAGS, &settings)?;
    assert_eq!(none_value["tags"]["status"], "none");
    assert_eq!(none_value["tags"]["model"], "clip-vit-b32");
    assert_eq!(none_value["tags"]["items"], serde_json::json!([]));
    let warnings = none_value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(!warnings
        .iter()
        .any(|warning| warning["stage"] == "ai-tagging"));

    let unavailable = FailingTags(VisionError::Unavailable("missing model".to_owned()));
    let unavailable_value = run_tagging(&unavailable, &settings)?;
    assert_eq!(unavailable_value["tags"]["status"], "undetermined");
    assert!(unavailable_value["tags"].get("model").is_none());
    assert_eq!(unavailable_value["tags"]["items"], serde_json::json!([]));
    let warnings = unavailable_value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(warnings.iter().any(|warning| {
        warning["stage"] == "ai-tagging"
            && warning["code"] == "tag_model_unavailable"
            && warning["message"] == "tag model is unavailable"
    }));

    let failed = FailingTags(VisionError::Inference("boom".to_owned()));
    let failed_value = run_tagging(&failed, &settings)?;
    assert_eq!(failed_value["tags"]["status"], "undetermined");
    assert!(failed_value["tags"].get("model").is_none());
    let warnings = failed_value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(warnings.iter().any(|warning| {
        warning["stage"] == "ai-tagging"
            && warning["code"] == "tagging_failed"
            && warning["message"] == "tagging failed"
    }));
    assert_ne!(
        none_value["tags"]["status"],
        unavailable_value["tags"]["status"]
    );
    Ok(())
}

// clip-fp16-model AC-1: tag_model constants and tools/fetch-tag-model.sh match FP16 model name, size, and SHA-256
#[test]
fn fp16_model_metadata_and_fetch_script_match() -> Result<()> {
    assert_eq!(MODEL_FILE_NAME, "clip-vit-b32-vision-fp16.onnx");
    assert_eq!(MODEL_SIZE_BYTES, 176_080_659);
    let expected_sha = "35c4e0fb0aeee527dcde1693520b214a34424a786babd530f35366bad5844efd";
    assert_eq!(hex_encode(&MODEL_SHA256), expected_sha);

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = fs::read_to_string(root.join("tools/fetch-tag-model.sh"))?;
    assert!(script.contains("name=\"clip-vit-b32-vision-fp16.onnx\""));
    assert!(script.contains("vision_model_fp16.onnx"));
    assert!(script.contains(&format!("sha256=\"{expected_sha}\"")));
    assert!(script.contains("size=176080659"));

    let workflow = fs::read_to_string(root.join(".github/workflows/rust.yml"))?;
    assert!(workflow.contains("clip-vit-b32-vision-fp16.onnx"));
    assert!(workflow.contains("ubuntu-latest"));
    assert!(workflow.contains("macos-latest"));
    Ok(())
}

// clip-fp16-model AC-3: docs and example config document FP16 model while keeping SCHEMA_VERSION 1 and tags.model
#[test]
fn fp16_docs_and_schema_consistent() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(MODEL_NAME, "clip-vit-b32");

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let readme = fs::read_to_string(root.join("README.md"))?;
    assert!(readme.contains("clip-vit-b32-vision-fp16.onnx"));
    assert!(readme.contains("176 MB"));
    let example = fs::read_to_string(root.join("flagged_thumbs.toml.example"))?;
    assert!(example.contains("clip-vit-b32-vision-fp16.onnx"));
    let changelog = fs::read_to_string(root.join("CHANGELOG.md"))?;
    assert!(changelog.contains("176 MB"));
    Ok(())
}
