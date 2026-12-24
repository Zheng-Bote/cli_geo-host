mod common;

use anyhow::Result;
use common::*;
use flagged_thumbs::model::{Status, ThumbnailFormat};
use flagged_thumbs::pipeline::names;
use std::fs::{self, OpenOptions};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};
use tempfile::tempdir;

// core-pipeline AC-6: every processed photo gets one complete JSON file with schema version and file data
#[test]
fn record_is_complete() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("apollo11.png"))?;
    let original_size = fs::metadata(root.join("apollo11.png"))?.len();
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16,32".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let web = root.join("web");
    let value = read_json(&web.join("apollo11.png.json"))?;
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["generator"]["name"], "flagged_thumbs");
    assert_eq!(value["generator"]["version"], env!("CARGO_PKG_VERSION"));
    let processed = value["processed_at"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("processed_at is not a string"))?;
    assert!(processed.ends_with('Z'), "processed_at: {processed}");
    assert_eq!(value["file"]["name"], "apollo11.png");
    assert_eq!(value["file"]["format"], "png");
    assert_eq!(value["file"]["size_bytes"], original_size);
    assert_eq!(value["file"]["width"], 640);
    assert_eq!(value["file"]["height"], 503);
    for status in [
        &value["metadata"]["status"],
        &value["location"]["status"],
        &value["location"]["place"]["status"],
        &value["country"]["status"],
    ] {
        assert!(
            matches!(status.as_str(), Some("found" | "none" | "undetermined")),
            "unexpected status {status}"
        );
    }
    assert!(value["metadata"]["raw"]["exif"].is_object());
    assert!(value["metadata"]["raw"]["iptc"].is_object());
    assert!(value["metadata"]["raw"]["xmp"].is_object());
    assert_eq!(value["timeline"]["status"], "found");
    assert!(value["timeline"]["source"].is_string());
    assert!(value["timeline"]["taken_at"].is_string());
    assert!(matches!(
        value["timeline"]["precision"].as_str(),
        Some("second" | "date")
    ));
    assert_eq!(value["redaction"]["status"], "disabled");
    assert_eq!(value["thumbnails"]["status"], "found");
    let items = value["thumbnails"]["items"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("thumbnails.items is not an array"))?;
    assert_eq!(items.len(), 2);
    let labels: Vec<&str> = items
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert_eq!(labels, ["16", "32"]);
    let mut expected_names = vec!["apollo11.png.json".to_owned()];
    for item in items {
        assert_eq!(item["format"], "avif");
        let file = item["file"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("thumbnail file is not a string"))?;
        assert!(web.join(file).is_file(), "{file} is missing");
        let width = item["width"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("thumbnail width is not a number"))?;
        let height = item["height"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("thumbnail height is not a number"))?;
        assert!(width >= 1 && height >= 1);
        expected_names.push(file.to_owned());
    }
    expected_names.sort();
    assert_eq!(list_names(&web)?, expected_names);
    let warnings = value["warnings"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("warnings is not an array"))?;
    for warning in warnings {
        assert!(warning["stage"].is_string());
        assert!(warning["code"].is_string());
        assert!(warning["message"].is_string());
    }
    assert!(!warnings
        .iter()
        .any(|warning| warning["code"] == "not_implemented"));
    Ok(())
}

// core-pipeline AC-12: found, none and undetermined are distinct values in JSON
#[test]
fn status_values_are_distinct() -> Result<()> {
    let found = serde_json::to_string(&Status::Found)?;
    let none = serde_json::to_string(&Status::None)?;
    let undetermined = serde_json::to_string(&Status::Undetermined)?;
    assert_eq!(found, "\"found\"");
    assert_eq!(none, "\"none\"");
    assert_eq!(undetermined, "\"undetermined\"");
    assert_ne!(found, none);
    assert_ne!(found, undetermined);
    assert_ne!(none, undetermined);

    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("none.png"))?;
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let nearby = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            ..TestMetadata::default()
        },
    )?;
    fs::write(root.join("found.jpg"), nearby)?;
    let far = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((-40.0, -30.0)),
            ..TestMetadata::default()
        },
    )?;
    fs::write(root.join("undetermined.jpg"), far)?;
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
    let web = root.join("web");
    let none_json = read_json(&web.join("none.png.json"))?;
    let found_json = read_json(&web.join("found.jpg.json"))?;
    let undetermined_json = read_json(&web.join("undetermined.jpg.json"))?;
    assert_eq!(none_json["location"]["place"]["status"], "none");
    assert_eq!(none_json["country"]["status"], "none");
    assert_eq!(found_json["location"]["place"]["status"], "found");
    assert_eq!(found_json["country"]["status"], "found");
    assert_eq!(
        undetermined_json["location"]["place"]["status"],
        "undetermined"
    );
    assert_eq!(undetermined_json["country"]["status"], "undetermined");
    let warnings = undetermined_json["warnings"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("warnings is not an array"))?;
    assert!(warnings
        .iter()
        .any(|warning| warning["stage"] == "reversegeo"));
    Ok(())
}

// core-pipeline AC-7: same stem with different extensions gives separate JSON and thumbnail names
#[test]
fn same_stem_does_not_collide() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("photos/apollo11.jpg", &root.join("IMG.jpg"))?;
    copy_fixture("formats/apollo11.heic", &root.join("IMG.heic"))?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16,32".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let web = root.join("web");
    assert!(web.join("IMG.jpg.json").is_file());
    assert!(web.join("IMG.heic.json").is_file());
    for original in ["IMG.jpg", "IMG.heic"] {
        let value = read_json(&web.join(format!("{original}.json")))?;
        assert_eq!(value["file"]["name"], original);
        assert_eq!(value["thumbnails"]["status"], "found");
        let items = value["thumbnails"]["items"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("thumbnails.items is not an array"))?;
        assert_eq!(items.len(), 2);
        for item in items {
            let file = item["file"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("thumbnail file is not a string"))?;
            assert!(file.starts_with(&format!("{original}.")), "{file}");
            assert!(web.join(file).is_file(), "{file} is missing");
        }
        for size in [16u32, 32] {
            let thumb = names::thumbnail_file_name(original, size, ThumbnailFormat::Avif)?;
            assert!(web.join(&thumb).is_file(), "{thumb} is missing");
        }
    }
    assert_eq!(names::json_file_name("IMG.jpg")?, "IMG.jpg.json");
    assert_eq!(names::json_file_name("IMG.heic")?, "IMG.heic.json");
    let thumb_jpg = names::thumbnail_file_name("IMG.jpg", 512, ThumbnailFormat::Avif)?;
    let thumb_heic = names::thumbnail_file_name("IMG.heic", 512, ThumbnailFormat::Avif)?;
    assert_eq!(thumb_jpg, "IMG.jpg.512.avif");
    assert_eq!(thumb_heic, "IMG.heic.512.avif");
    assert_ne!(thumb_jpg, thumb_heic);
    Ok(())
}

// core-pipeline AC-8: originals stay byte-identical and a symlinked web folder fails without writes outside
#[test]
fn originals_unchanged_and_symlink_rejected() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = root.join("apollo11.png");
    copy_fixture("formats/apollo11.png", &photo)?;
    let original = fs::read(&photo)?;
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
    assert_eq!(fs::read(&photo)?, original);
    assert_eq!(list_names(root)?, ["apollo11.png", "web"]);

    let file_dir = tempdir()?;
    let file_root = file_dir.path();
    copy_fixture("formats/apollo11.png", &file_root.join("apollo11.png"))?;
    fs::write(file_root.join("web"), b"not a folder")?;
    let file_web = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(file_root)?,
    ])?;
    assert_eq!(file_web.status.code(), Some(1));
    assert!(stderr_text(&file_web).contains("web"));
    assert_eq!(fs::read(file_root.join("apollo11.png"))?, original);

    #[cfg(unix)]
    {
        let link_dir = tempdir()?;
        let link_root = link_dir.path();
        copy_fixture("formats/apollo11.png", &link_root.join("apollo11.png"))?;
        let target_dir = tempdir()?;
        let target = target_dir.path().join("outside");
        fs::create_dir(&target)?;
        std::os::unix::fs::symlink(&target, link_root.join("web"))?;
        let linked = run_cli(&[
            "--offline".to_owned(),
            "--no-redact".to_owned(),
            "--sizes".to_owned(),
            "16".to_owned(),
            "--format".to_owned(),
            "jpeg".to_owned(),
            path_arg(link_root)?,
        ])?;
        assert_eq!(linked.status.code(), Some(1));
        assert!(stderr_text(&linked).contains("symbolic link"));
        assert!(list_names(&target)?.is_empty());
        assert_eq!(fs::read(link_root.join("apollo11.png"))?, original);
    }
    Ok(())
}

// core-pipeline AC-9: an interrupted run leaves no partial final files and a rerun completes the output
#[test]
fn killed_run_leaves_no_partial_files() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    for index in 0..60 {
        copy_fixture(
            "formats/apollo11-icc.png",
            &root.join(format!("{index}.png")),
        )?;
    }
    let web = root.join("web");
    let mut expected_thumbnails = std::collections::BTreeSet::new();
    for index in 0..60 {
        expected_thumbnails.insert(format!("{index}.png.16.jpg"));
    }
    let mut interrupted_while_writing = false;
    for delay in [0u64, 5, 20, 40, 80, 120, 200, 300, 450] {
        let mut child = Command::new(flagged_bin())
            .args([
                "--offline".to_owned(),
                "--no-redact".to_owned(),
                "--sizes".to_owned(),
                "16".to_owned(),
                "--format".to_owned(),
                "jpeg".to_owned(),
                path_arg(root)?,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // The first run is stopped as soon as it writes, however slow the machine is.
        while delay == 0 && child.try_wait()?.is_none() {
            if web.is_dir() && !list_names(&web)?.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(delay));
        let _ = child.kill();
        let finished = child.wait()?.success();
        if !web.is_dir() {
            continue;
        }
        let names = list_names(&web)?;
        interrupted_while_writing |= !finished && !names.is_empty();
        for name in names {
            if name.ends_with(".json") {
                let value = read_json(&web.join(&name))?;
                assert_eq!(value["schema_version"], 1);
                let items = value["thumbnails"]["items"]
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("thumbnails.items is not an array"))?;
                assert!(!items.is_empty(), "JSON {name} has no thumbnails");
                for item in items {
                    let file = item["file"]
                        .as_str()
                        .ok_or_else(|| anyhow::anyhow!("thumbnail file is not a string"))?;
                    assert!(
                        web.join(file).is_file(),
                        "JSON {name} exists without thumbnail {file}"
                    );
                }
            } else if !name.starts_with(".flagged_thumbs-") {
                assert!(
                    expected_thumbnails.contains(&name),
                    "unexpected final file {name}"
                );
            }
        }
    }
    assert!(interrupted_while_writing, "no run was interrupted in time");

    fs::create_dir_all(&web)?;
    let stale = web.join(".flagged_thumbs-old.tmp");
    fs::write(&stale, b"partial")?;
    let old_time = SystemTime::now()
        .checked_sub(Duration::from_secs(7200))
        .ok_or_else(|| anyhow::anyhow!("time subtraction failed"))?;
    let file = OpenOptions::new().write(true).open(&stale)?;
    file.set_modified(old_time)?;
    drop(file);
    let fresh = web.join(".flagged_thumbs-fresh.tmp");
    fs::write(&fresh, b"recent")?;

    let rerun = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(
        rerun.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&rerun)
    );
    assert!(!stale.exists());
    assert!(fresh.exists());
    for index in 0..60 {
        let value = read_json(&web.join(format!("{index}.png.json")))?;
        assert_eq!(value["schema_version"], 1);
        let items = value["thumbnails"]["items"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("thumbnails.items is not an array"))?;
        assert_eq!(items.len(), 1);
        let file = items[0]["file"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("thumbnail file is not a string"))?;
        assert_eq!(file, format!("{index}.png.16.jpg"));
        assert!(web.join(file).is_file());
    }
    Ok(())
}

// core-pipeline AC-10: previous outputs of a photo are removed even on failure while foreign files stay
#[test]
fn stale_outputs_removed_foreign_kept() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = root.join("apollo11.png");
    copy_fixture("formats/apollo11.png", &photo)?;
    let web = root.join("web");
    fs::create_dir_all(&web)?;
    fs::write(web.join("apollo11.png.json"), b"old json")?;
    fs::write(web.join("apollo11.png.512.avif"), b"old thumb")?;
    fs::write(web.join("apollo11.png.128.jpg"), b"old thumb")?;
    let foreign = [
        ("foreign.txt", b"stay".as_slice()),
        ("other.jpg.json", b"{}".as_slice()),
        ("apollo11.png.notes.avif", b"foreign thumb".as_slice()),
    ];
    for (name, bytes) in foreign {
        fs::write(web.join(name), bytes)?;
    }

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
    let value = read_json(&web.join("apollo11.png.json"))?;
    assert_eq!(value["schema_version"], 1);
    assert!(web.join("apollo11.png.16.jpg").is_file());
    assert!(!web.join("apollo11.png.512.avif").exists());
    assert!(!web.join("apollo11.png.128.jpg").exists());
    for (name, bytes) in foreign {
        assert_eq!(fs::read(web.join(name))?, bytes);
    }

    fs::write(&photo, b"\x89PNG\r\n\x1a\nbroken")?;
    let failed = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(failed.status.code(), Some(1));
    assert!(!web.join("apollo11.png.json").exists());
    assert!(!web.join("apollo11.png.16.jpg").exists());
    for (name, bytes) in foreign {
        assert_eq!(fs::read(web.join(name))?, bytes);
    }
    Ok(())
}

// core-pipeline AC-10: outputs get the same access rights as any other new file of the user
#[cfg(unix)]
#[test]
fn outputs_have_usual_permissions() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11-icc.png", &root.join("a.png"))?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let usual = root.join("usual");
    fs::write(&usual, b"")?;
    let usual = fs::metadata(usual)?.permissions().mode();
    for name in ["a.png.16.avif", "a.png.json"] {
        let mode = fs::metadata(root.join("web").join(name))?
            .permissions()
            .mode();
        assert_eq!(mode, usual, "{name}");
    }
    Ok(())
}
