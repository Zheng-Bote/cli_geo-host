mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::StageId;
use flagged_thumbs::pipeline::STAGE_ORDER;
use flagged_thumbs::stages::ports::{PlaceError, QueryCoord};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

// core-pipeline AC-26: the pipeline executes its stages in a fixed order unchanged by options
#[test]
fn stage_order_is_fixed() -> Result<()> {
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
    copy_fixture("formats/apollo11.png", &root.join("photo.png"))?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--recursive".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16,32".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--gps-decimals".to_owned(),
        "3".to_owned(),
        "--timezone".to_owned(),
        "UTC".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let value = read_json(&root.join("web/photo.png.json"))?;
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings is not an array"))?;
    assert!(warnings
        .iter()
        .all(|warning| warning["code"] != "not_implemented"));
    assert_eq!(value["timeline"]["status"], "found");
    assert!(value["timeline"]["source"].is_string());
    assert_eq!(value["thumbnails"]["status"], "found");
    let items = value["thumbnails"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("thumbnails.items is not an array"))?;
    assert_eq!(items.len(), 2);
    let labels: Vec<&str> = items
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert_eq!(labels, ["16", "32"]);
    assert!(items.iter().all(|item| item["format"] == "jpeg"));
    Ok(())
}

// ADR 0002: data/places.bin is pinned by its SHA-256
#[test]
fn places_bin_sha256_matches_adr() -> Result<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/places.bin");
    let bytes = fs::read(&path)?;
    assert_eq!(
        sha256_hex(&bytes),
        "b8fa22a4e9464ca519fce626b640799cae99641a0b4547fff8be8a8445f93fc0"
    );
    Ok(())
}

#[test]
fn query_coord_rounds_to_two_decimals() -> Result<()> {
    let coord = QueryCoord::new(48.137_29, 11.575_49)?;
    assert!((coord.latitude() - 48.14).abs() < 1e-9);
    assert!((coord.longitude() - 11.58).abs() < 1e-9);
    assert!(matches!(
        QueryCoord::new(91.0, 0.0),
        Err(PlaceError::InvalidCoordinates)
    ));
    Ok(())
}
