mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{DuplicateKind, Fingerprint, ImageData, Settings, ThumbnailFormat};
use flagged_thumbs::pipeline::duplicates::{find, Entry, Matches, MAX_MATCHES};
use flagged_thumbs::pipeline::{run_with, PhotoOutcome, Services};
use flagged_thumbs::stages::ports::{Tag, Tagger, VisionError};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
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

fn pattern(seed: u8, horizontal: bool) -> image::RgbImage {
    image::RgbImage::from_fn(48, 36, |x, y| {
        let across = (x * 255 / 47) as u16;
        let down = (y * 255 / 35) as u16;
        let seed = u16::from(seed);
        let (first, second) = if horizontal {
            (across, down)
        } else {
            (down, across)
        };
        let red = ((first * 3 / 4 + seed * 17) % 256) as u8;
        let green = ((second * 3 / 4 + seed * 29) % 256) as u8;
        let blue = ((255 - first / 2 + seed * 7) % 256) as u8;
        image::Rgb([red, green, blue])
    })
}

fn duplicate_items(value: &Value) -> Result<Vec<(String, String)>> {
    let items = value["duplicates"]["items"]
        .as_array()
        .ok_or_else(|| anyhow!("duplicates.items is not an array"))?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let file = item["file"]
            .as_str()
            .ok_or_else(|| anyhow!("item.file is not a string"))?;
        let kind = item["kind"]
            .as_str()
            .ok_or_else(|| anyhow!("item.kind is not a string"))?;
        out.push((file.to_owned(), kind.to_owned()));
    }
    Ok(out)
}

fn warnings(value: &Value) -> Result<&[Value]> {
    value["warnings"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| anyhow!("warnings is not an array"))
}

fn assert_undetermined_with_warning(value: &Value) -> Result<()> {
    assert_eq!(value["duplicates"]["status"], "undetermined");
    assert_eq!(value["duplicates"]["items"], serde_json::json!([]));
    let list = warnings(value)?;
    assert!(list.iter().any(|warning| {
        warning["stage"] == "duplicate" && warning["code"] == "duplicates_not_compared"
    }));
    Ok(())
}

fn collect_json(root: &Path) -> Result<BTreeMap<String, Value>> {
    let mut values = BTreeMap::new();
    for name in list_names(&root.join("web"))? {
        if !name.ends_with(".json") {
            continue;
        }
        let mut value = read_json(&root.join("web").join(&name))?;
        if let Some(object) = value.as_object_mut() {
            object.remove("processed_at");
        }
        values.insert(name, value);
    }
    Ok(values)
}

fn collect_json_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_json_files(&path, out)?;
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("json") {
            out.push(path);
        }
    }
    Ok(())
}

fn collect_originals(
    dir: &Path,
    relative: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow!("file name is not valid UTF-8"))?;
        if name == "web" {
            continue;
        }
        let path = entry.path();
        let child = relative.join(&name);
        if path.is_dir() {
            collect_originals(&path, &child, out)?;
        } else if path.is_file() {
            let key = child.to_string_lossy().replace('\\', "/");
            out.insert(key, fs::read(&path)?);
        }
    }
    Ok(())
}

fn snapshot_originals(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut out = BTreeMap::new();
    collect_originals(root, Path::new(""), &mut out)?;
    Ok(out)
}

// photo-insights AC-6: byte-identical photos name each other as identical
#[test]
fn identical_files_name_each_other() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let identical = encode_png(&pattern(1, true))?;
    let different = encode_png(&image::RgbImage::from_pixel(
        32,
        24,
        image::Rgb([180, 40, 70]),
    ))?;
    fs::write(root.join("a.png"), &identical)?;
    fs::write(root.join("b.png"), &identical)?;
    fs::write(root.join("c.png"), &different)?;
    let report = run_with(
        root,
        &settings(),
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 3);
    assert_eq!(report.failed, 0);
    assert!(report.notices.is_empty());
    for (name, other) in [("a.png", "b.png"), ("b.png", "a.png")] {
        let value = read_json(&root.join("web").join(format!("{name}.json")))?;
        assert_eq!(value["duplicates"]["status"], "found");
        assert_eq!(
            duplicate_items(&value)?,
            vec![(other.to_owned(), "identical".to_owned())]
        );
    }
    let other = read_json(&root.join("web/c.png.json"))?;
    assert_eq!(other["duplicates"]["status"], "none");
    assert_eq!(other["duplicates"]["items"], serde_json::json!([]));

    let three_dir = tempdir()?;
    let three_root = three_dir.path();
    for name in ["x.png", "y.png", "z.png"] {
        fs::write(three_root.join(name), &identical)?;
    }
    let report = run_with(
        three_root,
        &settings(),
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 3);
    assert_eq!(report.failed, 0);
    for (name, expected) in [
        ("x.png", ["y.png", "z.png"]),
        ("y.png", ["x.png", "z.png"]),
        ("z.png", ["x.png", "y.png"]),
    ] {
        let value = read_json(&three_root.join("web").join(format!("{name}.json")))?;
        let items = duplicate_items(&value)?;
        assert_eq!(items.len(), 2);
        let files: Vec<&str> = items.iter().map(|(file, _)| file.as_str()).collect();
        assert_eq!(files, expected);
        assert!(items.iter().all(|(_, kind)| kind == "identical"));
    }
    Ok(())
}

const FIXTURE_PHOTOS: [&str; 8] = [
    "apollo11.jpg",
    "expedition64.jpg",
    "georgia_embassy_001d46.jpg",
    "germany_od_al_1509.jpg",
    "german-text.png",
    "liechtenstein_fl9.jpg",
    "st_gallen_sg346753.jpg",
    "strass.jpg",
];

// photo-insights AC-7: copies are similar while distinct photos are not
#[test]
fn copies_are_similar_other_photos_are_not() -> Result<()> {
    let fixtures_dir = tempdir()?;
    let fixtures_root = fixtures_dir.path();
    for name in FIXTURE_PHOTOS {
        copy_fixture(&format!("photos/{name}"), &fixtures_root.join(name))?;
    }
    let report = run_with(
        fixtures_root,
        &settings(),
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 8);
    assert_eq!(report.failed, 0);
    for name in FIXTURE_PHOTOS {
        let value = read_json(&fixtures_root.join("web").join(format!("{name}.json")))?;
        assert_eq!(value["duplicates"]["status"], "none", "{name}: {value}");
        assert!(duplicate_items(&value)?.is_empty(), "{name}");
    }

    let copies_dir = tempdir()?;
    let copies_root = copies_dir.path();
    let sources = [
        ("apollo11.jpg", "apollo"),
        ("expedition64.jpg", "expedition"),
    ];
    let mut groups: Vec<Vec<String>> = Vec::new();
    for (fixture, tag) in sources {
        let data = image_data_from_fixture(&format!("photos/{fixture}"))?;
        let (data_width, data_height) = (data.width(), data.height());
        let upright = image::RgbImage::from_raw(data_width, data_height, data.as_rgb().to_vec())
            .ok_or_else(|| anyhow!("invalid upright fixture size"))?;
        let original_name = format!("{tag}_original.jpg");
        let small_name = format!("{tag}_small.jpg");
        let png_name = format!("{tag}_copy.png");
        let rotated_name = format!("{tag}_rotated.jpg");
        fs::write(
            copies_root.join(&original_name),
            fs::read(fixture_path(&format!("photos/{fixture}")))?,
        )?;
        let width = (upright.width() / 2).max(16);
        let height = (upright.height() / 2).max(1);
        let small = image::imageops::resize(
            &upright,
            width,
            height,
            image::imageops::FilterType::Lanczos3,
        );
        fs::write(copies_root.join(&small_name), encode_jpeg(&small, 85)?)?;
        fs::write(copies_root.join(&png_name), encode_png(&upright)?)?;
        fs::write(
            copies_root.join(&rotated_name),
            exif_rotated_photo_bytes(&format!("photos/{fixture}"))?,
        )?;
        groups.push(vec![original_name, small_name, png_name, rotated_name]);
    }
    let report = run_with(
        copies_root,
        &settings(),
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 8);
    assert_eq!(report.failed, 0);
    for names in &groups {
        for name in names {
            let value = read_json(&copies_root.join("web").join(format!("{name}.json")))?;
            assert_eq!(value["duplicates"]["status"], "found", "{name}: {value}");
            let items = duplicate_items(&value)?;
            let mut expected: Vec<String> = names
                .iter()
                .filter(|other| *other != name)
                .cloned()
                .collect();
            expected.sort();
            let mut actual: Vec<String> = items.iter().map(|(file, _)| file.clone()).collect();
            actual.sort();
            assert_eq!(actual, expected, "{name}: {value}");
            assert!(items.iter().all(|(_, kind)| kind == "similar"), "{name}");
        }
    }

    // Plain areas have no usable hash, and a stretched picture is a different picture.
    let plain_dir = tempdir()?;
    let plain_root = plain_dir.path();
    let picture = pattern(3, true);
    let stretched =
        image::imageops::resize(&picture, 96, 36, image::imageops::FilterType::Triangle);
    let blue = image::RgbImage::from_pixel(48, 36, image::Rgb([20, 40, 200]));
    let green = image::RgbImage::from_pixel(48, 36, image::Rgb([30, 180, 60]));
    for (name, image) in [
        ("blue.png", &blue),
        ("green.png", &green),
        ("picture.png", &picture),
        ("stretched.png", &stretched),
    ] {
        fs::write(plain_root.join(name), encode_png(image)?)?;
    }
    let report = run_with(
        plain_root,
        &settings(),
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 4);
    for name in ["blue.png", "green.png", "picture.png", "stretched.png"] {
        let value = read_json(&plain_root.join("web").join(format!("{name}.json")))?;
        assert_eq!(value["duplicates"]["status"], "none", "{name}: {value}");
    }
    Ok(())
}

struct OrderedTagger {
    first_slow: bool,
}

impl Tagger for OrderedTagger {
    fn tags(&self, image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        let Some(pixel) = image.pixel(0, 0) else {
            return Ok(Vec::new());
        };
        let first = pixel[0] > pixel[1];
        let slow = (first && self.first_slow) || (!first && !self.first_slow);
        if slow {
            std::thread::sleep(Duration::from_millis(80));
        }
        Ok(Vec::new())
    }
}

fn delayed_image(first: [u8; 3], horizontal: bool) -> image::RgbImage {
    image::RgbImage::from_fn(48, 36, |x, y| {
        let level = if horizontal {
            (x * 200 / 47) as u8
        } else {
            (y * 200 / 35) as u8
        };
        if horizontal {
            image::Rgb([
                first[0].saturating_add(level / 8),
                first[1],
                first[2].saturating_add(level / 4),
            ])
        } else {
            image::Rgb([
                first[0],
                first[1].saturating_add(level / 8),
                first[2].saturating_add(level / 4),
            ])
        }
    })
}

// photo-insights AC-8: duplicate results do not depend on finish order
#[test]
fn result_is_independent_of_finish_order() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let a = encode_png(&delayed_image([220, 20, 40], true))?;
    let b = encode_png(&delayed_image([20, 220, 40], false))?;
    fs::write(root.join("a.png"), &a)?;
    fs::write(root.join("a_copy.png"), &a)?;
    fs::write(root.join("b.png"), &b)?;

    let first_tagger = OrderedTagger { first_slow: true };
    let first_services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &first_tagger,
        weather: None,
        timezone: None,
        description: None,
    };
    let first_report = run_with(
        root,
        &settings(),
        &mut |_: &PhotoOutcome| {},
        &first_services,
    )?;
    assert_eq!(first_report.processed, 3);
    assert_eq!(first_report.failed, 0);
    let first_values = collect_json(root)?;
    let a_value = first_values
        .get("a.png.json")
        .ok_or_else(|| anyhow!("missing a.png.json"))?;
    assert_eq!(a_value["duplicates"]["status"], "found");

    let second_tagger = OrderedTagger { first_slow: false };
    let second_services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &second_tagger,
        weather: None,
        timezone: None,
        description: None,
    };
    let second_report = run_with(
        root,
        &settings(),
        &mut |_: &PhotoOutcome| {},
        &second_services,
    )?;
    assert_eq!(second_report.processed, 3);
    assert_eq!(second_report.failed, 0);
    let second_values = collect_json(root)?;
    assert_eq!(first_values, second_values);
    Ok(())
}

// photo-insights AC-9: only relative paths are written and originals stay untouched
#[test]
fn relative_paths_and_untouched_originals() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let bytes = encode_png(&pattern(4, true))?;
    fs::create_dir_all(root.join("sub"))?;
    fs::write(root.join("a.png"), &bytes)?;
    fs::write(root.join("sub/b.png"), &bytes)?;
    let before = snapshot_originals(root)?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--recursive".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let root_value = read_json(&root.join("web/a.png.json"))?;
    assert_eq!(
        duplicate_items(&root_value)?,
        vec![("sub/b.png".to_owned(), "identical".to_owned())]
    );
    let sub_value = read_json(&root.join("sub/web/b.png.json"))?;
    assert_eq!(
        duplicate_items(&sub_value)?,
        vec![("a.png".to_owned(), "identical".to_owned())]
    );
    let root_text = path_arg(root)?;
    let mut json_files = Vec::new();
    collect_json_files(root, &mut json_files)?;
    assert_eq!(json_files.len(), 2);
    for path in &json_files {
        let text = fs::read_to_string(path)?;
        assert!(
            !text.contains(&root_text),
            "{} contains the temporary folder path",
            path.display()
        );
    }
    let after = snapshot_originals(root)?;
    assert_eq!(before, after);

    let fingerprint = Fingerprint {
        sha256: [7; 32],
        dhash: Some(0x1234_5678_9abc_def0),
        width: 100,
        height: 80,
    };
    let mut entries = Vec::new();
    for index in (0..120u32).rev() {
        entries.push(Entry {
            path: format!("{index:03}.jpg"),
            fingerprint,
        });
    }
    let matches: Vec<Matches> = find(&entries);
    assert_eq!(matches.len(), 120);
    let paths: Vec<String> = (0..120u32).map(|index| format!("{index:03}.jpg")).collect();
    for (index, photo) in matches.iter().enumerate() {
        assert_eq!(photo.path, paths[index]);
        assert_eq!(photo.items.len(), MAX_MATCHES);
        assert!(photo.truncated);
        let expected: Vec<&str> = paths
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .take(MAX_MATCHES)
            .map(|(_, path)| path.as_str())
            .collect();
        let actual: Vec<&str> = photo.items.iter().map(|item| item.file.as_str()).collect();
        assert_eq!(actual, expected);
        assert!(photo
            .items
            .iter()
            .all(|item| item.kind == DuplicateKind::Identical));
    }
    Ok(())
}

// photo-insights AC-10: single runs stay undetermined and failed photos are not compared
#[test]
fn single_and_failed_photos() -> Result<()> {
    let settings = settings();
    let good = encode_png(&pattern(5, true))?;
    let single_dir = tempdir()?;
    let single_root = single_dir.path();
    let single = single_root.join("one.png");
    fs::write(&single, &good)?;
    let report = run_with(
        &single,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);
    let value = read_json(&single_root.join("web/one.png.json"))?;
    assert_undetermined_with_warning(&value)?;

    let folder_dir = tempdir()?;
    let folder_root = folder_dir.path();
    fs::write(folder_root.join("one.png"), &good)?;
    let report = run_with(
        folder_root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);
    let value = read_json(&folder_root.join("web/one.png.json"))?;
    assert_undetermined_with_warning(&value)?;

    let mixed_dir = tempdir()?;
    let mixed_root = mixed_dir.path();
    fs::write(mixed_root.join("a.png"), &good)?;
    fs::write(mixed_root.join("b.png"), &good)?;
    fs::write(mixed_root.join("broken.png"), b"\x89PNG\r\n\x1a\nbroken")?;
    let report = run_with(
        mixed_root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 2);
    assert_eq!(report.failed, 1);
    for (name, other) in [("a.png", "b.png"), ("b.png", "a.png")] {
        let value = read_json(&mixed_root.join("web").join(format!("{name}.json")))?;
        let items = duplicate_items(&value)?;
        assert_eq!(
            items,
            vec![(other.to_owned(), "identical".to_owned())],
            "{name}"
        );
        assert!(items.iter().all(|(file, _)| file != "broken.png"));
    }
    assert!(!mixed_root.join("web/broken.png.json").exists());

    let failed_dir = tempdir()?;
    let failed_root = failed_dir.path();
    fs::write(failed_root.join("good.png"), &good)?;
    fs::write(failed_root.join("broken.png"), b"\x89PNG\r\n\x1a\nbroken")?;
    let report = run_with(
        failed_root,
        &settings,
        &mut |_: &PhotoOutcome| {},
        &services(&NO_TEXT, &NO_FACES),
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 1);
    let value = read_json(&failed_root.join("web/good.png.json"))?;
    assert_undetermined_with_warning(&value)?;
    Ok(())
}

// photo-insights AC-9: a replaced JSON file or `web` folder is left alone
#[cfg(unix)]
#[test]
fn replaced_outputs_are_not_changed() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = encode_png(&pattern(1, true))?;
    fs::write(root.join("a.png"), &photo)?;
    fs::write(root.join("b.png"), &photo)?;
    fs::create_dir(root.join("sub"))?;
    fs::write(root.join("sub/c.png"), &photo)?;
    let outside = tempdir()?;
    let moved = outside.path().join("moved");

    let mut failure: Option<String> = None;
    let mut settings = settings();
    settings.recursive = true;
    let report = run_with(
        root,
        &settings,
        &mut |outcome: &PhotoOutcome| {
            let replaced = if outcome.path.ends_with("a.png") {
                let path = root.join("web/a.png.json");
                fs::read_to_string(&path)
                    .and_then(|text| fs::write(&path, text.replace("a.png", "x.png")))
            } else if outcome.path.ends_with("c.png") {
                let web = root.join("sub/web");
                fs::rename(&web, &moved).and_then(|()| std::os::unix::fs::symlink(&moved, &web))
            } else {
                Ok(())
            };
            if let Err(error) = replaced {
                failure = Some(error.to_string());
            }
        },
        &Services {
            text: &NO_TEXT,
            faces: &NO_FACES,
            tagger: &NO_TAGS,
            weather: None,
            timezone: None,
            description: None,
        },
    )?;
    assert_eq!(failure, None);
    assert_eq!(report.processed, 3);
    assert_eq!(report.notices.len(), 1);
    assert!(
        report.notices[0].contains("2 photos"),
        "{:?}",
        report.notices
    );
    assert_undetermined_with_warning(&read_json(&root.join("web/a.png.json"))?)?;
    assert_undetermined_with_warning(&read_json(&moved.join("c.png.json"))?)?;
    assert_eq!(
        read_json(&root.join("web/b.png.json"))?["duplicates"]["status"],
        "found"
    );
    Ok(())
}
