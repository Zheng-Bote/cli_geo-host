mod common;

use anyhow::Result;
use common::*;
use flagged_thumbs::model::{DisplayImageError, Document, Settings};
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::ports::{Stage, StageContext};
use std::fs;
use tempfile::tempdir;

// core-pipeline AC-16: without --no-redact no thumbnails are created, the JSON names the reason and the hint appears once
#[test]
fn no_thumbnail_without_no_redact() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("a.png"))?;
    copy_fixture("formats/apollo11.png", &root.join("b.png"))?;
    let out = run_cli(&["--offline".to_owned(), path_arg(root)?])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let web = root.join("web");
    assert_eq!(list_names(&web)?, ["a.png.json", "b.png.json"]);
    for name in ["a.png.json", "b.png.json"] {
        let value = read_json(&web.join(name))?;
        assert_eq!(value["redaction"]["status"], "unavailable");
        assert_eq!(value["thumbnails"]["status"], "undetermined");
        let items = value["thumbnails"]["items"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("thumbnails.items is not an array"))?;
        assert!(items.is_empty());
        let warnings = value["warnings"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("warnings is not an array"))?;
        assert!(warnings
            .iter()
            .any(|warning| warning["code"] == "redaction_unavailable"));
    }
    let stderr = stderr_text(&out);
    assert_eq!(
        stderr.matches("redaction is not available yet").count(),
        1,
        "stderr: {stderr}"
    );
    assert!(stdout_text(&out).contains("failed: 0"));

    let settings = Settings::default();
    let context = StageContext {
        settings: &settings,
        places: None,
    };
    let bytes = fs::read(fixture_path("formats/apollo11.png"))?;
    let mut doc = Document::new("a.png".to_owned(), bytes, None, settings.clone());
    ImageConvert.run(&mut doc, &context)?;
    assert!(matches!(
        doc.display_image(),
        Err(DisplayImageError::RedactionUnavailable)
    ));
    Ok(())
}
