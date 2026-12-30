mod common;

use anyhow::Result;
use common::*;
use flagged_thumbs::model::{Document, ImageFormat, Settings};
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::ports::{Stage, StageContext};
use std::collections::BTreeSet;
use std::fs;
use std::io::Cursor;
use std::path::Path;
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
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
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
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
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
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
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
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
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
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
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

fn gradient_png(path: &Path, width: u32, height: u32) -> Result<()> {
    let mut buffer = image::RgbImage::new(width, height);
    for (x, y, pixel) in buffer.enumerate_pixels_mut() {
        let red = if width > 1 {
            (x * 255 / (width - 1)) as u8
        } else {
            40
        };
        let green = if height > 1 {
            (y * 255 / (height - 1)) as u8
        } else {
            180
        };
        let blue = ((x + y) % 256) as u8;
        *pixel = image::Rgb([red, green, blue]);
    }
    buffer.save(path)?;
    Ok(())
}

fn expected_dimensions(width: u32, height: u32, size: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= size {
        return (width, height);
    }
    let scaled = |other: u32| {
        let numerator = u64::from(other) * u64::from(size);
        let denominator = u64::from(longest);
        let rounded = (numerator + denominator / 2) / denominator;
        rounded.clamp(1, u64::from(other)) as u32
    };
    if width >= height {
        (size, scaled(height))
    } else {
        (scaled(width), size)
    }
}

fn mean_rgb(rgb: &[u8]) -> [f64; 3] {
    let mut sums = [0u64; 3];
    let mut count = 0u64;
    for &pixel in rgb.as_chunks::<3>().0 {
        for (sum, value) in sums.iter_mut().zip(pixel) {
            *sum += u64::from(value);
        }
        count += 1;
    }
    if count == 0 {
        return [0.0; 3];
    }
    let divisor = count as f64;
    [
        sums[0] as f64 / divisor,
        sums[1] as f64 / divisor,
        sums[2] as f64 / divisor,
    ]
}

fn decode_thumbnail(bytes: &[u8], format: &str) -> Result<(u32, u32, Vec<u8>)> {
    if format == "jpeg" {
        let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)?.to_rgb8();
        let (width, height) = image.dimensions();
        Ok((width, height, image.into_raw()))
    } else {
        let options = oxideav_avif::DecodeOptions::default().with_threads(Some(1));
        let decoded = oxideav_avif::decode_with(bytes, &options)
            .map_err(|error| anyhow::anyhow!("AVIF decode failed: {error}"))?;
        let width = decoded.width();
        let height = decoded.height();
        let rgba = decoded
            .try_to_rgba8()
            .map_err(|error| anyhow::anyhow!("AVIF decode failed: {error}"))?;
        let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
        for pixel in rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&pixel[..3]);
        }
        Ok((width, height, rgb))
    }
}

// core-pipeline AC-15: each configured size yields a thumbnail in the chosen format with bounded dimensions and matching content
#[test]
fn sizes_and_formats() -> Result<()> {
    let sizes = [16u32, 128, 512, 1024];
    let images = [
        ("wide.png", 200u32, 100u32),
        ("small.png", 12, 7),
        ("narrow.png", 200, 1),
    ];
    for (format, extension) in [("avif", "avif"), ("jpeg", "jpg")] {
        let dir = tempdir()?;
        let root = dir.path();
        for (name, width, height) in images {
            gradient_png(&root.join(name), width, height)?;
        }
        let out = run_cli(&[
            "--offline".to_owned(),
            "--no-redact".to_owned(),
            "--sizes".to_owned(),
            "16,128,512,1024".to_owned(),
            "--format".to_owned(),
            format.to_owned(),
            path_arg(root)?,
        ])?;
        assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
        let web = root.join("web");
        let mut expected_files = BTreeSet::new();
        for (name, original_width, original_height) in images {
            let json_name = format!("{name}.json");
            expected_files.insert(json_name.clone());
            let value = read_json(&web.join(&json_name))?;
            assert_eq!(value["thumbnails"]["status"], "found", "{format} {name}");
            let items = value["thumbnails"]["items"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("thumbnails.items is not an array"))?;
            assert_eq!(items.len(), sizes.len(), "{format} {name}");
            let original = image::open(root.join(name))?.to_rgb8();
            let original_mean = mean_rgb(original.as_raw());
            for (item, &size) in items.iter().zip(sizes.iter()) {
                let expected_label = match size {
                    128 => "small".to_owned(),
                    512 => "medium".to_owned(),
                    1024 => "large".to_owned(),
                    other => other.to_string(),
                };
                assert_eq!(
                    item["label"].as_str(),
                    Some(expected_label.as_str()),
                    "{format} {name}"
                );
                assert_eq!(item["format"], format, "{format} {name}");
                let file = item["file"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("thumbnail file is not a string"))?;
                assert_eq!(file, format!("{name}.{size}.{extension}"));
                assert!(web.join(file).is_file(), "{file} missing");
                expected_files.insert(file.to_owned());
                let bytes = fs::read(web.join(file))?;
                let (decoded_width, decoded_height, decoded_rgb) =
                    decode_thumbnail(&bytes, format)?;
                let (expected_width, expected_height) =
                    expected_dimensions(original_width, original_height, size);
                assert_eq!(
                    (decoded_width, decoded_height),
                    (expected_width, expected_height),
                    "{format} {name} size {size}"
                );
                assert_eq!(item["width"], decoded_width, "{format} {name}");
                assert_eq!(item["height"], decoded_height, "{format} {name}");
                assert!(decoded_width.max(decoded_height) <= size);
                assert!(decoded_width >= 1 && decoded_height >= 1);
                assert!(decoded_width <= original_width);
                assert!(decoded_height <= original_height);
                let thumbnail_mean = mean_rgb(&decoded_rgb);
                for (thumbnail, original) in thumbnail_mean.iter().zip(original_mean.iter()) {
                    let difference = (*thumbnail - *original).abs();
                    assert!(
                        difference <= 30.0,
                        "{format} {name} size {size} differs by {difference}"
                    );
                }
            }
        }
        let expected: Vec<String> = expected_files.into_iter().collect();
        assert_eq!(list_names(&web)?, expected, "{format}");
    }
    Ok(())
}
