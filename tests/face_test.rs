mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{ImageData, Region, Settings, ThumbnailFormat};
use flagged_thumbs::pipeline::{run_with, PhotoOutcome};
use flagged_thumbs::stages::ports::{FaceFinder, VisionError};
use flagged_thumbs::stages::vision::YuNetDetector;
use tempfile::tempdir;

struct FailingFaces;

impl FaceFinder for FailingFaces {
    fn find(&self, _image: &ImageData) -> Result<Vec<Region>, VisionError> {
        Err(VisionError::Unavailable("test failure".to_owned()))
    }
}

/// Centres of all clearly visible faces, in pixels of the upright fixture.
const APOLLO_FACES: [(f64, f64); 3] = [(780.0, 290.0), (400.0, 520.0), (1163.0, 542.0)];
const EXPEDITION_FACES: [(f64, f64); 7] = [
    (798.0, 445.0),
    (1025.0, 465.0),
    (379.0, 470.0),
    (570.0, 508.0),
    (1418.0, 503.0),
    (177.0, 538.0),
    (1204.0, 555.0),
];

/// Every face must be covered by exactly one region. One further region is allowed: YuNet takes a
/// round connector on a space suit for a face, which only redacts more than necessary.
fn assert_faces(regions: &[Region], centres: &[(f64, f64)], label: &str) {
    for &(x, y) in centres {
        let hits = regions
            .iter()
            .filter(|region| {
                (f64::from(region.x)..f64::from(region.right())).contains(&x)
                    && (f64::from(region.y)..f64::from(region.bottom())).contains(&y)
            })
            .count();
        assert_eq!(hits, 1, "{label}: face at {x},{y} in {regions:?}");
    }
    assert!(
        regions.len() <= centres.len() + 1,
        "{label}: too many false hits in {regions:?}"
    );
}

// privacy-redaction AC-8: all clearly visible faces are found in every rotation and in large photos
#[test]
fn faces_found_in_all_rotations() -> Result<()> {
    let detector = YuNetDetector::new()?;
    for (fixture, centres) in [
        ("photos/apollo11.jpg", &APOLLO_FACES[..]),
        ("photos/expedition64.jpg", &EXPEDITION_FACES[..]),
    ] {
        let (width, height) = image::image_dimensions(fixture_path(fixture))?;
        let (width, height) = (f64::from(width), f64::from(height));
        for turns in [0u32, 1, 2, 3] {
            let data = image_data_from_bytes(rotated_photo_bytes(fixture, turns)?)?;
            let faces = detector.find(&data)?;
            for region in &faces {
                assert!(region.width > 0 && region.height > 0);
                assert!(region.right() <= data.width(), "{fixture} {region:?}");
                assert!(region.bottom() <= data.height(), "{fixture} {region:?}");
            }
            let rotated: Vec<(f64, f64)> = centres
                .iter()
                .map(|&(x, y)| match turns {
                    0 => (x, y),
                    1 => (height - y, x),
                    2 => (width - x, height - y),
                    _ => (y, width - x),
                })
                .collect();
            assert_faces(&faces, &rotated, &format!("{fixture} rotation {turns}"));
        }
        // `large_photo_bytes` centres the photo at a third of the width of 4000 x 3000 pixels.
        let scale = f64::from(4000u32 / 3) / width;
        let large: Vec<(f64, f64)> = centres
            .iter()
            .map(|&(x, y)| {
                (
                    2000.0 + (x - width / 2.0) * scale,
                    1500.0 + (y - height / 2.0) * scale,
                )
            })
            .collect();
        let data = image_data_from_bytes(large_photo_bytes(fixture)?)?;
        assert_faces(&detector.find(&data)?, &large, &format!("{fixture} large"));
    }
    Ok(())
}

// privacy-redaction AC-9: photos without faces report none
#[test]
fn no_face_on_other_photos() -> Result<()> {
    let detector = YuNetDetector::new()?;
    for fixture in [
        "photos/liechtenstein_fl9.jpg",
        "photos/st_gallen_sg346753.jpg",
        "photos/georgia_embassy_001d46.jpg",
        "photos/germany_od_al_1509.jpg",
        "photos/german-text.png",
        "photos/strass.jpg",
    ] {
        let data = image_data_from_fixture(fixture)?;
        let faces = detector.find(&data)?;
        assert!(faces.is_empty(), "{fixture} reported {}", faces.len());
    }
    Ok(())
}

// privacy-redaction AC-10: JSON reports only the face count, never positions or scores
#[test]
fn json_holds_only_the_count() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("photos/expedition64.jpg", &root.join("faces.jpg"))?;
    copy_fixture("photos/strass.jpg", &root.join("nofaces.jpg"))?;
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

    let value = read_json(&root.join("web/faces.jpg.json"))?;
    let faces = value["faces"]
        .as_object()
        .ok_or_else(|| anyhow!("faces missing"))?;
    assert_eq!(faces.len(), 2, "{faces:?}");
    let status = faces.get("status").and_then(|value| value.as_str());
    let count = faces.get("count").and_then(|value| value.as_u64());
    assert_eq!(status, Some("found"));
    assert_eq!(count, Some(7));

    let value = read_json(&root.join("web/nofaces.jpg.json"))?;
    let faces = value["faces"]
        .as_object()
        .ok_or_else(|| anyhow!("faces missing"))?;
    assert_eq!(faces.len(), 2, "{faces:?}");
    let status = faces.get("status").and_then(|value| value.as_str());
    let count = faces.get("count").and_then(|value| value.as_u64());
    assert_eq!(status, Some("none"));
    assert_eq!(count, Some(0));

    let failed_dir = tempdir()?;
    let bad_root = failed_dir.path();
    copy_fixture("photos/apollo11.jpg", &bad_root.join("bad.jpg"))?;
    let settings = Settings {
        offline: true,
        no_redact: true,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ..Settings::default()
    };
    let report = run_with(
        bad_root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &FailingFaces),
    )?;
    assert_eq!(report.processed, 1);
    let value = read_json(&bad_root.join("web/bad.jpg.json"))?;
    let faces = value["faces"]
        .as_object()
        .ok_or_else(|| anyhow!("faces missing"))?;
    assert_eq!(faces.len(), 1, "{faces:?}");
    let status = faces.get("status").and_then(|value| value.as_str());
    assert_eq!(status, Some("undetermined"));
    assert!(faces.get("count").is_none());
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow!("warnings missing"))?;
    assert!(warnings
        .iter()
        .any(|warning| warning["stage"] == "face-detection"));
    Ok(())
}
