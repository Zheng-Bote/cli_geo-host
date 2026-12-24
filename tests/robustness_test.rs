mod common;

use anyhow::Result;
use common::*;
use std::fs;
use tempfile::tempdir;

// core-pipeline AC-4: broken, truncated and oversized photos fail individually without stopping the run
#[test]
fn broken_photos_do_not_stop_run() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("good.png"))?;
    copy_fixture("formats/apollo11-trunc.heic", &root.join("trunc.heic"))?;
    copy_fixture("formats/apollo11-trunc.avif", &root.join("trunc.avif"))?;
    let jpeg = fs::read(fixture_path("photos/apollo11.jpg"))?;
    fs::write(root.join("trunc.jpg"), &jpeg[..jpeg.len() / 2])?;
    write_bmp_header_file(&root.join("huge.bmp"), 20_000, 20_000)?;
    fs::write(root.join("broken.png"), b"\x89PNG\r\n\x1a\nbroken")?;

    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(1));
    let stdout = stdout_text(&out);
    assert!(stdout.contains("processed: 1"), "{stdout}");
    assert!(stdout.contains("failed: 5"), "{stdout}");
    let stderr = stderr_text(&out);
    for name in [
        "trunc.heic",
        "trunc.avif",
        "trunc.jpg",
        "huge.bmp",
        "broken.png",
    ] {
        assert!(stderr.contains(name), "missing {name} in stderr: {stderr}");
    }
    assert!(root.join("web/good.png.json").is_file());
    let good = read_json(&root.join("web/good.png.json"))?;
    assert_eq!(good["file"]["width"], 640);
    assert_eq!(good["file"]["height"], 503);
    for failed in [
        "trunc.heic.json",
        "trunc.avif.json",
        "trunc.jpg.json",
        "huge.bmp.json",
        "broken.png.json",
    ] {
        assert!(!root.join("web").join(failed).exists(), "{failed} exists");
    }
    Ok(())
}

// core-pipeline AC-4: many photos at the same time do not disturb each other
#[test]
fn many_photos_in_parallel() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    for index in 0..150 {
        copy_fixture(
            "formats/apollo11-icc.png",
            &root.join(format!("{index}.png")),
        )?;
    }
    for _ in 0..3 {
        let out = run_cli(&["--offline".to_owned(), path_arg(root)?])?;
        assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
        let names = list_names(&root.join("web"))?;
        assert_eq!(
            names.iter().filter(|name| name.ends_with(".json")).count(),
            150
        );
        assert_eq!(names.len(), 150 * 4);
    }
    Ok(())
}

// core-pipeline AC-4: an unreadable subfolder is reported, the other photos are processed
#[cfg(unix)]
#[test]
fn unreadable_subfolder_does_not_stop_run() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("a.png"))?;
    let locked = root.join("locked");
    fs::create_dir(&locked)?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
    let as_root = fs::read_dir(&locked).is_ok();
    let out = run_cli(&[
        "--offline".to_owned(),
        "--recursive".to_owned(),
        path_arg(root)?,
    ]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700))?;
    let out = out?;
    if !as_root {
        assert_eq!(out.status.code(), Some(1));
        assert!(stderr_text(&out).contains("locked"));
    }
    assert!(root.join("web/a.png.json").is_file());
    Ok(())
}
