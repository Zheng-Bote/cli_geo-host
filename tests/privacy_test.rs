mod common;

use anyhow::Result;
use common::*;
use flagged_thumbs::model::{DisplayImageError, Document, Settings};
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::metadata::Metadata;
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

fn sensitive_xmp() -> String {
    let mut xml = String::new();
    xml += r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">"#;
    xml += r#"<rdf:RDF "#;
    xml += r#"xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#;
    xml += r#"<rdf:Description rdf:about="" "#;
    xml += r#"xmlns:dc="http://purl.org/dc/elements/1.1/" "#;
    xml += r#"xmlns:xmp="http://ns.adobe.com/xap/1.0/" "#;
    xml += r#"xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" "#;
    xml += r#"xmlns:exif="http://ns.adobe.com/exif/1.0/" "#;
    xml += r#"xmp:CreateDate="2026-05-03T14:05:09+02:00" "#;
    xml += r#"photoshop:Headline="Harmless Headline">"#;
    xml += r#"<dc:title><rdf:Alt><rdf:li xml:lang="x-default">"#;
    xml += r#"Harmless Title</rdf:li></rdf:Alt></dc:title>"#;
    xml += r#"<dc:description>Serial SN-SECRET-123456 at "#;
    xml += r#"/Users/alice/secret/photo.jpg 48.13729, 11.57549</dc:description>"#;
    xml += r#"<photoshop:Source>48.13729, 11.57549</photoshop:Source>"#;
    xml += r#"<photoshop:Instructions>"#;
    xml += r#"/home/bob/secret/photo.jpg</photoshop:Instructions>"#;
    xml += r#"<photoshop:Credit>file:///secret/photo.jpg</photoshop:Credit>"#;
    xml += r#"<exif:GPSLatitude>48,8.2374N</exif:GPSLatitude>"#;
    xml += r#"<xmp:SerialNumber>SN-SECRET-123456</xmp:SerialNumber>"#;
    xml += r#"</rdf:Description></rdf:RDF></x:xmpmeta>"#;
    xml
}

// core-pipeline AC-11: no paths, serials or exact coordinates reach the JSON; harmless values remain
#[test]
fn no_paths_serials_or_exact_coordinates() -> Result<()> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let metadata = TestMetadata {
        make: Some("ExampleCam".to_owned()),
        model: Some("Model 1".to_owned()),
        description: Some(
            "Serial SN-SECRET-123456 at /Users/alice/secret/photo.jpg 48.13729, 11.57549"
                .to_owned(),
        ),
        software: Some("C:\\Users\\alice\\secret\\photo.jpg".to_owned()),
        artist: Some("file:///secret/photo.jpg".to_owned()),
        serial_number: Some("SN-SECRET-123456".to_owned()),
        maker_note: Some(b"MAKER-SECRET-998877".to_vec()),
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        gps: Some((48.137_29, 11.575_49)),
        altitude_m: Some(519.4),
        xmp: Some(sensitive_xmp()),
        iptc: vec![
            (2, 5, b"Harmless IPTC Title".to_vec()),
            (2, 105, b"Harmless Headline".to_vec()),
            (
                2,
                120,
                b"Serial SN-SECRET-123456 at /var/secret/photo.jpg 48.13729, 11.57549".to_vec(),
            ),
            (2, 103, b"C:\\Users\\alice\\secret\\photo.jpg".to_vec()),
        ],
        ..TestMetadata::default()
    };
    let jpeg = jpeg_with_metadata(&base, &metadata)?;

    let settings = Settings::default();
    let context = StageContext {
        settings: &settings,
        places: None,
    };
    let mut doc = Document::new("photo.jpg".to_owned(), jpeg.clone(), None, settings.clone());
    Metadata.run(&mut doc, &context)?;
    assert_eq!(doc.exif_date_time_original(), Some("2026:05:03 14:05:09"));
    assert_eq!(doc.exif_offset_time_original(), Some("+02:00"));
    assert_eq!(doc.xmp_create_date(), Some("2026-05-03T14:05:09+02:00"));
    assert_eq!(doc.altitude_m(), Some(519.0));
    assert!(doc.exact_coordinates().is_some());

    let dir = tempdir()?;
    let root = dir.path();
    fs::write(root.join("photo.jpg"), jpeg)?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let value = read_json(&root.join("web/photo.jpg.json"))?;
    let text = serde_json::to_string(&value)?;
    for forbidden in [
        "SN-SECRET-123456",
        "MAKER-SECRET-998877",
        "alice",
        "secret",
        "file:///",
        "48.13729",
        "11.57549",
        "48,8.2374N",
    ] {
        assert!(
            !text.contains(forbidden),
            "JSON contains {forbidden}: {text}"
        );
    }
    assert!(text.contains("ExampleCam"));
    assert!(text.contains("Model 1"));
    assert!(text.contains("Harmless Title"));
    assert!(text.contains("Harmless Headline"));
    assert!(text.contains("Harmless IPTC Title"));
    assert_eq!(value["location"]["status"], "found");
    let latitude = value["location"]["latitude"]
        .as_f64()
        .ok_or_else(|| anyhow::anyhow!("latitude is not a number"))?;
    let longitude = value["location"]["longitude"]
        .as_f64()
        .ok_or_else(|| anyhow::anyhow!("longitude is not a number"))?;
    assert!((latitude - 48.14).abs() < 1e-9, "{latitude}");
    assert!((longitude - 11.58).abs() < 1e-9, "{longitude}");
    Ok(())
}

// core-pipeline AC-11: truncated or malformed EXIF, IPTC and XMP blocks only produce warnings
#[test]
fn corrupt_metadata_blocks_do_not_fail() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let raw_base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let base = strip_jpeg_metadata(&raw_base)?;

    let exif_payload = b"Exif\0\0II*\0\xff\xff".to_vec();
    let exif_segment = jpeg_segment(0xE1, &exif_payload)?;
    let exif_bytes = insert_jpeg_segments(&base, &[exif_segment])?;
    fs::write(root.join("corrupt-exif.jpg"), exif_bytes)?;

    let mut iptc_payload = b"Photoshop 3.0\0".to_vec();
    iptc_payload.extend_from_slice(b"8BIM");
    iptc_payload.extend_from_slice(&0x0404u16.to_be_bytes());
    iptc_payload.extend_from_slice(&[0, 0]);
    iptc_payload.extend_from_slice(&0x0000_FFFFu32.to_be_bytes());
    let iptc_segment = jpeg_segment(0xED, &iptc_payload)?;
    let iptc_bytes = insert_jpeg_segments(&base, &[iptc_segment])?;
    fs::write(root.join("corrupt-iptc.jpg"), iptc_bytes)?;

    let mut xmp_payload = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
    xmp_payload.extend_from_slice(
        b"<x:xmpmeta><rdf:RDF><rdf:Description>&unknown;</rdf:Description></rdf:RDF></x:xmpmeta>",
    );
    let xmp_segment = jpeg_segment(0xE1, &xmp_payload)?;
    let xmp_bytes = insert_jpeg_segments(&base, &[xmp_segment])?;
    fs::write(root.join("corrupt-xmp.jpg"), xmp_bytes)?;

    let mut doctype_payload = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
    doctype_payload.extend_from_slice(
        b"<!DOCTYPE x [<!ENTITY y \"z\">]><x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>",
    );
    let doctype_segment = jpeg_segment(0xE1, &doctype_payload)?;
    let doctype_bytes = insert_jpeg_segments(&base, &[doctype_segment])?;
    fs::write(root.join("corrupt-doctype.jpg"), doctype_bytes)?;

    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    for name in [
        "corrupt-exif.jpg",
        "corrupt-iptc.jpg",
        "corrupt-xmp.jpg",
        "corrupt-doctype.jpg",
    ] {
        let value = read_json(&root.join("web").join(format!("{name}.json")))?;
        assert_eq!(value["file"]["name"], name);
        let warnings = value["warnings"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("warnings is not an array"))?;
        let has_warning = warnings
            .iter()
            .any(|warning| warning["stage"] == "metadata");
        assert!(has_warning, "{name} has no metadata warning: {value}");
    }
    Ok(())
}

// core-pipeline AC-11: values that only share the date with a GPS tag are harmless and stay
#[test]
fn gps_block_without_position() -> Result<()> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let metadata = TestMetadata {
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        gps_date: Some("2026:05:03".to_owned()),
        ..TestMetadata::default()
    };
    let settings = Settings::default();
    let context = StageContext {
        settings: &settings,
        places: None,
    };
    let jpeg = jpeg_with_metadata(&base, &metadata)?;
    let mut doc = Document::new("photo.jpg".to_owned(), jpeg, None, settings.clone());
    Metadata.run(&mut doc, &context)?;
    ImageConvert.run(&mut doc, &context)?;
    let value = serde_json::to_value(doc.photo_record(chrono::Utc::now())?)?;
    assert_eq!(value["location"]["status"], "none");
    let exif = &value["metadata"]["raw"]["exif"];
    assert!(exif["DateTimeOriginal"].is_string(), "{exif}");
    assert!(exif.get("GPSDateStamp").is_none(), "{exif}");
    Ok(())
}
