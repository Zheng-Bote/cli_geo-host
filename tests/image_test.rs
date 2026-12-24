mod common;

use anyhow::Result;
use common::*;
use flagged_thumbs::model::{Document, ImageFormat, Settings};
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::ports::{Stage, StageContext};
use std::fs;
use std::io::Cursor;
use tempfile::tempdir;

// core-pipeline AC-13: JPEG, PNG, TIFF, BMP, WebP, HEIC and AVIF are detected by content
#[test]
fn formats_detected_by_content() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let cases = [
        ("jp.png", "photos/apollo11.jpg", "jpeg"),
        ("picture.heic", "formats/apollo11.png", "png"),
        ("tif.jpg", "formats/apollo11.tiff", "tiff"),
        ("bmp.png", "formats/apollo11.bmp", "bmp"),
        ("webp.jpg", "formats/apollo11.webp", "webp"),
        ("heic.bin", "formats/apollo11.heic", "heic"),
        ("avif.png", "formats/apollo11.avif", "avif"),
        ("tenbit.heic", "formats/apollo11-10bit.avif", "avif"),
    ];
    for (name, fixture, _) in cases {
        copy_fixture(fixture, &root.join(name))?;
    }
    copy_fixture("formats/apollo11.gif", &root.join("red.jpg"))?;

    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let stdout = stdout_text(&out);
    assert!(stdout.contains("processed: 8"), "{stdout}");
    assert!(stdout.contains("skipped: 1"), "{stdout}");
    assert!(stdout.contains("failed: 0"), "{stdout}");
    for (name, _, expected_format) in cases {
        let value = read_json(&root.join("web").join(format!("{name}.json")))?;
        assert_eq!(value["file"]["format"], expected_format, "{name}");
    }
    assert!(!root.join("web/red.jpg.json").exists());

    let single = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        path_arg(&root.join("red.jpg"))?,
    ])?;
    assert_eq!(single.status.code(), Some(2));
    Ok(())
}

// core-pipeline AC-14: EXIF and container rotation are applied exactly once
#[test]
fn orientation_applied_once() -> Result<()> {
    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let context = StageContext {
        settings: &settings,
        places: None,
    };
    for (relative, expected_format) in [
        ("formats/apollo11-rot90.jpg", ImageFormat::Jpeg),
        ("formats/apollo11-rot90.heic", ImageFormat::Heic),
        ("formats/apollo11-rot90.avif", ImageFormat::Avif),
    ] {
        let bytes = fs::read(fixture_path(relative))?;
        let name = relative
            .rsplit('/')
            .next()
            .ok_or_else(|| anyhow::anyhow!("bad fixture path"))?;
        let mut doc = Document::new(name.to_owned(), bytes, None, settings.clone());
        ImageConvert.run(&mut doc, &context)?;
        assert_eq!(
            (doc.width(), doc.height()),
            (Some(503), Some(640)),
            "{relative}"
        );
        let image = doc.display_image()?;
        assert_eq!((image.width(), image.height()), (503, 640), "{relative}");
        assert_eq!(doc.format(), Some(expected_format));

        // Same size would also fit a turn the wrong way round, so compare the pixels.
        let reference = image::open(fixture_path("formats/apollo11.png"))?.to_rgb8();
        let right = mean_difference(
            image.as_rgb(),
            image::imageops::rotate90(&reference).as_raw(),
        );
        let wrong = mean_difference(
            image.as_rgb(),
            image::imageops::rotate270(&reference).as_raw(),
        );
        assert!(right < 5.0, "{relative}: differs by {right}");
        assert!(
            wrong > 20.0,
            "{relative}: also fits the wrong turn ({wrong})"
        );
    }
    let bytes = fs::read(fixture_path("formats/apollo11.png"))?;
    let mut plain = Document::new("apollo11.png".to_owned(), bytes, None, settings.clone());
    ImageConvert.run(&mut plain, &context)?;
    assert_eq!((plain.width(), plain.height()), (Some(640), Some(503)));
    Ok(())
}

fn mean_difference(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    sum as f64 / a.len() as f64
}

// Phones append data after the end marker; an EXIF thumbnail has markers of its own.
#[test]
fn jpeg_end_marker_is_the_one_of_the_main_image() -> Result<()> {
    use flagged_thumbs::stages::image_convert::preflight;
    let jpeg = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let mut trailer = jpeg.clone();
    trailer.extend_from_slice(b"appended preview or video");
    assert!(preflight(&trailer).is_ok());

    // APP1 segment that contains a complete scan, in front of a truncated main image.
    let thumbnail = [0xFF, 0xDA, 0x00, 0x02, 0x11, 0xFF, 0xD9];
    let mut truncated = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 2 + thumbnail.len() as u8];
    truncated.extend_from_slice(&thumbnail);
    truncated.extend_from_slice(&jpeg[2..jpeg.len() / 2]);
    assert!(preflight(&truncated).is_err());
    Ok(())
}

fn srgb_from_gamma22(value: u8) -> f64 {
    let linear = (f64::from(value) / 255.0).powf(2.2);
    let encoded = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    encoded.clamp(0.0, 1.0) * 255.0
}

// Transparency is composited onto white.
#[test]
fn transparent_png_is_flattened_on_white() -> Result<()> {
    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let context = StageContext {
        settings: &settings,
        places: None,
    };
    let bytes = fs::read(fixture_path("formats/apollo11-alpha.png"))?;
    let reader = image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png);
    let raw = image::DynamicImage::from_decoder(reader.into_decoder()?)?.to_rgba8();
    let transparent = raw.get_pixel(0, 0);
    assert_eq!(transparent[3], 0);
    let opaque = raw.get_pixel(159, 0);
    assert_eq!(opaque[3], 255);
    let mut doc = Document::new(
        "apollo11-alpha.png".to_owned(),
        bytes,
        None,
        settings.clone(),
    );
    ImageConvert.run(&mut doc, &context)?;
    let image = doc.display_image()?;
    assert_eq!(image.pixel(0, 0), Some([255, 255, 255]));
    assert_eq!(image.pixel(159, 0), Some([opaque[0], opaque[1], opaque[2]]));
    Ok(())
}

// core-pipeline AC-27: a readable ICC profile is converted to sRGB
#[test]
fn icc_converted_to_srgb() -> Result<()> {
    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let context = StageContext {
        settings: &settings,
        places: None,
    };
    let bytes = fs::read(fixture_path("formats/apollo11-icc.png"))?;
    let reader = image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png);
    let decoder = reader.into_decoder()?;
    let raw = image::DynamicImage::from_decoder(decoder)?.to_rgb8();
    let (raw_width, raw_height) = raw.dimensions();
    let raw_bytes = raw.into_raw();

    let mut doc = Document::new("apollo11-icc.png".to_owned(), bytes, None, settings.clone());
    ImageConvert.run(&mut doc, &context)?;
    let image = doc.display_image()?;
    assert_eq!((image.width(), image.height()), (raw_width, raw_height));
    assert_eq!(image.as_rgb().len(), raw_bytes.len());
    let mut max_expected_diff = 0i32;
    let mut max_raw_diff = 0i32;
    for (&raw_value, &out_value) in raw_bytes.iter().zip(image.as_rgb()) {
        let expected = srgb_from_gamma22(raw_value).round() as i32;
        max_expected_diff = max_expected_diff.max((i32::from(out_value) - expected).abs());
        max_raw_diff = max_raw_diff.max((i32::from(out_value) - i32::from(raw_value)).abs());
    }
    assert!(
        max_expected_diff <= 2,
        "converted image deviates from gamma 2.2 to sRGB by {max_expected_diff}"
    );
    assert!(
        max_raw_diff >= 2,
        "converted image did not change from raw bytes by at least 2 (max {max_raw_diff})"
    );

    let heic_bytes = fs::read(fixture_path("formats/apollo11-icc.heic"))?;
    let options = heic_rs::DecodeOptions::default()
        .with_layout(heic_rs::PixelLayout::Rgb8)
        .with_threads(Some(1));
    let raw_heic = heic_rs::decode(&heic_bytes, &options)?;
    let mut heic_doc = Document::new(
        "apollo11-icc.heic".to_owned(),
        heic_bytes,
        None,
        settings.clone(),
    );
    ImageConvert.run(&mut heic_doc, &context)?;
    let heic_image = heic_doc.display_image()?;
    assert_eq!(
        (heic_image.width(), heic_image.height()),
        (raw_heic.width, raw_heic.height)
    );
    assert_eq!(heic_image.as_rgb().len(), raw_heic.data.len());
    let max_heic_diff = raw_heic
        .data
        .iter()
        .zip(heic_image.as_rgb())
        .map(|(&raw_value, &out_value)| (i32::from(out_value) - i32::from(raw_value)).abs())
        .max()
        .unwrap_or(0);
    assert!(max_heic_diff >= 1, "HEIC ICC profile was not applied");
    assert!(!heic_doc
        .warnings()
        .iter()
        .any(|warning| warning.code == "icc_unreadable"));
    Ok(())
}
