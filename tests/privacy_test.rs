mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{
    DisplayImageError, Document, ImageData, Region, Settings, ThumbnailFormat,
};
use flagged_thumbs::pipeline::{run_with, PhotoOutcome, PhotoStatus};
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::metadata::Metadata;
use flagged_thumbs::stages::ports::{FaceFinder, Stage, StageContext, VisionError};
use std::fs;
use tempfile::tempdir;

struct FailingFaces;

impl FaceFinder for FailingFaces {
    fn find(&self, _image: &ImageData) -> Result<Vec<Region>, VisionError> {
        Err(VisionError::Unavailable("test failure".to_owned()))
    }
}

// core-pipeline AC-16: without a redacted image no thumbnails are created and photo and reason are reported
#[test]
fn no_thumbnail_without_no_redact() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("a.png"))?;
    copy_fixture("formats/apollo11.png", &root.join("b.png"))?;
    let settings = Settings {
        offline: true,
        no_redact: false,
        sizes: vec![16],
        thumbnail_format: ThumbnailFormat::Jpeg,
        ..Settings::default()
    };
    let mut outcomes: Vec<PhotoOutcome> = Vec::new();
    let report = run_with(
        root,
        &settings,
        &mut |outcome| outcomes.push(outcome.clone()),
        &services(&NO_TEXT, &FailingFaces),
    )?;
    assert_eq!(report.processed, 2);
    assert_eq!(report.failed, 0);
    assert_eq!(report.without_thumbnails, 2);
    assert_eq!(outcomes.len(), 2);
    for outcome in &outcomes {
        assert_eq!(outcome.status, PhotoStatus::Processed);
        let message = outcome
            .message
            .as_deref()
            .ok_or_else(|| anyhow!("missing failure message"))?;
        assert!(
            message.contains(&outcome.path.display().to_string()),
            "{message}"
        );
        assert!(
            message.contains("face detection was undetermined"),
            "{message}"
        );
    }

    let web = root.join("web");
    assert_eq!(list_names(&web)?, ["a.png.json", "b.png.json"]);
    for name in ["a.png.json", "b.png.json"] {
        let value = read_json(&web.join(name))?;
        assert_eq!(value["redaction"]["status"], "unavailable");
        assert_eq!(value["thumbnails"]["status"], "undetermined");
        let items = value["thumbnails"]["items"]
            .as_array()
            .ok_or_else(|| anyhow!("thumbnails.items is not an array"))?;
        assert!(items.is_empty());
        let warnings = value["warnings"]
            .as_array()
            .ok_or_else(|| anyhow!("warnings is not an array"))?;
        assert_eq!(
            warnings
                .iter()
                .filter(|warning| warning["code"] == "redaction_unavailable")
                .count(),
            1
        );
        assert!(warnings
            .iter()
            .any(|warning| warning["stage"] == "thumbnail"));
        assert!(warnings
            .iter()
            .any(|warning| warning["stage"] == "privacy-redact"));
    }

    let doc_settings = Settings::default();
    let context = StageContext {
        settings: &doc_settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    let bytes = fs::read(fixture_path("formats/apollo11.png"))?;
    let mut doc = Document::new("a.png".to_owned(), bytes, None, doc_settings.clone());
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
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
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
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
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
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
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
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    let jpeg = jpeg_with_metadata(&base, &metadata)?;
    let mut doc = Document::new("photo.jpg".to_owned(), jpeg, None, settings.clone());
    Metadata.run(&mut doc, &context)?;
    ImageConvert.run(&mut doc, &context)?;
    let value = serde_json::to_value(doc.photo_record(jiff::Timestamp::now())?)?;
    assert_eq!(value["location"]["status"], "none");
    let exif = &value["metadata"]["raw"]["exif"];
    assert!(exif["DateTimeOriginal"].is_string(), "{exif}");
    assert!(exif.get("GPSDateStamp").is_none(), "{exif}");
    Ok(())
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack.len() >= needle.len()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

fn assert_no_jpeg_app_segments(bytes: &[u8], file: &str) -> Result<()> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err(anyhow::anyhow!("{file} is not a JPEG"));
    }
    let mut pos = 2usize;
    while pos < bytes.len() {
        if bytes.get(pos) != Some(&0xFF) {
            return Err(anyhow::anyhow!("{file} has a malformed JPEG marker"));
        }
        while bytes.get(pos) == Some(&0xFF) {
            pos += 1;
        }
        let marker = *bytes
            .get(pos)
            .ok_or_else(|| anyhow::anyhow!("{file} has a truncated JPEG marker"))?;
        pos += 1;
        match marker {
            0xD8 => continue,
            0xD9 => break,
            0x01 | 0xD0..=0xD7 => continue,
            0xDA => break,
            _ => {
                let length_bytes = bytes
                    .get(pos..pos + 2)
                    .ok_or_else(|| anyhow::anyhow!("{file} has a truncated JPEG segment"))?;
                let length = usize::from(u16::from_be_bytes([length_bytes[0], length_bytes[1]]));
                if length < 2 {
                    return Err(anyhow::anyhow!("{file} has an invalid JPEG segment"));
                }
                let end = pos
                    .checked_add(length)
                    .ok_or_else(|| anyhow::anyhow!("{file} has an oversized JPEG segment"))?;
                if end > bytes.len() {
                    return Err(anyhow::anyhow!("{file} has a truncated JPEG segment"));
                }
                assert!(
                    !(0xE1..=0xEF).contains(&marker),
                    "{file} contains APP{} segment",
                    marker - 0xE0
                );
                pos = end;
            }
        }
    }
    Ok(())
}

fn avif_meta_bytes<'a>(bytes: &'a [u8], file: &str) -> Result<&'a [u8]> {
    let mut pos = 0usize;
    while pos + 8 <= bytes.len() {
        let header = bytes
            .get(pos..pos + 8)
            .ok_or_else(|| anyhow::anyhow!("{file} has a truncated box"))?;
        let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
        let kind = &header[4..8];
        let (header_len, total) = if size32 == 1 {
            let extra = bytes
                .get(pos + 8..pos + 16)
                .ok_or_else(|| anyhow::anyhow!("{file} has a truncated box"))?;
            let size64 = u64::from_be_bytes([
                extra[0], extra[1], extra[2], extra[3], extra[4], extra[5], extra[6], extra[7],
            ]);
            let total =
                usize::try_from(size64).map_err(|_| anyhow::anyhow!("{file} box too large"))?;
            (16usize, total)
        } else if size32 == 0 {
            (8usize, bytes.len() - pos)
        } else {
            (8usize, size32 as usize)
        };
        if total < header_len || pos + total > bytes.len() {
            return Err(anyhow::anyhow!("{file} has an invalid box size"));
        }
        if kind == b"meta" {
            return Ok(&bytes[pos + header_len..pos + total]);
        }
        pos += total;
    }
    Err(anyhow::anyhow!("{file} has no meta box"))
}

fn assert_no_avif_metadata_items(bytes: &[u8], file: &str) -> Result<()> {
    let meta = avif_meta_bytes(bytes, file)?;
    for forbidden in ["Exif", "mime", "rIcc", "prof"] {
        assert!(
            !contains_bytes(meta, forbidden.as_bytes()),
            "{file} meta contains {forbidden}"
        );
    }
    Ok(())
}

// core-pipeline AC-17: thumbnails carry no EXIF, IPTC, XMP, GPS, ICC or preview metadata
#[test]
fn thumbnails_carry_no_metadata() -> Result<()> {
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let metadata = TestMetadata {
        make: Some("SecretMake".to_owned()),
        model: Some("SecretModel".to_owned()),
        description: Some("SecretDescription".to_owned()),
        software: Some("SecretSoftware".to_owned()),
        artist: Some("SecretArtist".to_owned()),
        serial_number: Some("SN-SECRET-123456".to_owned()),
        maker_note: Some(b"MAKER-SECRET-998877".to_vec()),
        date_time_original: Some("2026:05:03 14:05:09".to_owned()),
        offset_time_original: Some("+02:00".to_owned()),
        gps: Some((48.137_29, 11.575_49)),
        altitude_m: Some(519.0),
        xmp: Some(sensitive_xmp()),
        iptc: vec![
            (2, 5, b"SecretIptcTitle".to_vec()),
            (2, 105, b"SecretIptcHeadline".to_vec()),
            (2, 120, b"SecretIptcCaption".to_vec()),
        ],
        ..TestMetadata::default()
    };
    let original = jpeg_with_metadata(&base, &metadata)?;
    let forbidden = [
        "Exif",
        "http://ns.adobe.com",
        "Photoshop",
        "SecretMake",
        "SecretModel",
        "SecretDescription",
        "SecretSoftware",
        "SecretArtist",
        "SN-SECRET-123456",
        "MAKER-SECRET-998877",
        "Harmless Title",
        "Harmless Headline",
        "SecretIptcTitle",
        "SecretIptcHeadline",
        "SecretIptcCaption",
        "48.13729",
        "11.57549",
    ];
    for format in ["jpeg", "avif"] {
        let dir = tempdir()?;
        let root = dir.path();
        fs::write(root.join("photo.jpg"), &original)?;
        let out = run_cli(&[
            "--offline".to_owned(),
            "--no-redact".to_owned(),
            "--sizes".to_owned(),
            "16,32".to_owned(),
            "--format".to_owned(),
            format.to_owned(),
            path_arg(root)?,
        ])?;
        assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
        let web = root.join("web");
        let value = read_json(&web.join("photo.jpg.json"))?;
        assert_eq!(value["thumbnails"]["status"], "found", "{format}");
        let items = value["thumbnails"]["items"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("thumbnails.items is not an array"))?;
        assert_eq!(items.len(), 2, "{format}");
        for item in items {
            let file = item["file"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("thumbnail file is not a string"))?;
            let bytes = fs::read(web.join(file))?;
            for value in forbidden {
                assert!(
                    !contains_bytes(&bytes, value.as_bytes()),
                    "{format} {file} contains {value}"
                );
            }
            match format {
                "jpeg" => assert_no_jpeg_app_segments(&bytes, file)?,
                _ => assert_no_avif_metadata_items(&bytes, file)?,
            }
        }
    }
    Ok(())
}
