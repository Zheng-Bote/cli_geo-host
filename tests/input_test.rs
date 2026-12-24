mod common;

use anyhow::Result;
use common::*;
use serde_json::Value;
use std::fs;
use tempfile::tempdir;

// core-pipeline AC-1: a single photo writes only its own output into the sibling web folder
#[test]
fn single_photo_only() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("a.png"))?;
    copy_fixture("photos/apollo11.jpg", &root.join("b.jpg"))?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(&root.join("a.png"))?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    assert!(root.join("web/a.png.json").is_file());
    assert!(!root.join("web/b.jpg.json").exists());
    assert_eq!(
        list_names(&root.join("web"))?,
        ["a.png.16.jpg", "a.png.json"]
    );
    Ok(())
}

// core-pipeline AC-2: folders recurse only with --recursive and skip web, hidden and linked directories
#[test]
fn folder_and_recursive() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("top.png"))?;
    copy_fixture("formats/apollo11.png", &root.join("sub/nested.png"))?;
    copy_fixture("formats/apollo11.png", &root.join(".hidden.png"))?;
    copy_fixture("formats/apollo11.png", &root.join(".hidden_dir/photo.png"))?;
    copy_fixture("formats/apollo11.png", &root.join("web/inside.png"))?;

    #[cfg(unix)]
    let external = {
        let external_dir = tempdir()?;
        let external_path = external_dir.path().to_path_buf();
        copy_fixture("formats/apollo11.png", &external_path.join("linked.png"))?;
        std::os::unix::fs::symlink(&external_path, root.join("linked"))?;
        Some((external_dir, external_path))
    };

    let flat = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(
        flat.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&flat)
    );
    assert!(root.join("web/top.png.json").is_file());
    assert!(!root.join("sub/web/nested.png.json").exists());
    assert!(!root.join("web/inside.png.json").exists());
    let flat_stdout = stdout_text(&flat);
    assert!(flat_stdout.contains("processed: 1"), "{flat_stdout}");
    assert!(flat_stdout.contains("failed: 0"), "{flat_stdout}");

    let recursive = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--recursive".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(
        recursive.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&recursive)
    );
    assert!(root.join("web/top.png.json").is_file());
    assert!(root.join("sub/web/nested.png.json").is_file());
    assert!(!root.join(".hidden_dir/web/photo.png.json").exists());
    assert!(!root.join("web/.hidden.png.json").exists());
    assert!(!root.join("web/inside.png.json").exists());
    let recursive_stdout = stdout_text(&recursive);
    assert!(
        recursive_stdout.contains("processed: 2"),
        "{recursive_stdout}"
    );
    assert!(recursive_stdout.contains("failed: 0"), "{recursive_stdout}");
    #[cfg(unix)]
    if let Some((_guard, external_path)) = external {
        assert!(!external_path.join("web").exists());
    }
    Ok(())
}

fn strip_processed_at(mut value: Value) -> Value {
    if let Some(map) = value.as_object_mut() {
        map.remove("processed_at");
    }
    value
}

fn strip_single_folder_differences(mut value: Value) -> Value {
    value = strip_processed_at(value);
    if let Some(map) = value.as_object_mut() {
        map.remove("duplicates");
    }
    if let Some(warnings) = value.get_mut("warnings").and_then(Value::as_array_mut) {
        warnings.retain(|warning| {
            !(warning["stage"] == "duplicate" && warning["code"] == "duplicates_not_compared")
        });
    }
    value
}

// core-pipeline AC-3: single and folder runs agree and repeated runs differ at most in processed_at
#[test]
fn single_equals_folder_and_repeat() -> Result<()> {
    let single_dir = tempdir()?;
    let single_root = single_dir.path();
    fs::create_dir_all(single_root)?;
    let single_photo = single_root.join("apollo11.png");
    copy_fixture("formats/apollo11.png", &single_photo)?;
    let modified = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(&single_photo)?
        .set_modified(modified)?;
    let single = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(&single_root.join("apollo11.png"))?,
    ])?;
    assert_eq!(
        single.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&single)
    );
    let single_json = read_json(&single_root.join("web/apollo11.png.json"))?;

    let folder_dir = tempdir()?;
    let folder_root = folder_dir.path();
    fs::create_dir_all(folder_root)?;
    let folder_photo = folder_root.join("apollo11.png");
    copy_fixture("formats/apollo11.png", &folder_photo)?;
    fs::OpenOptions::new()
        .write(true)
        .open(&folder_photo)?
        .set_modified(modified)?;
    let folder = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(folder_root)?,
    ])?;
    assert_eq!(
        folder.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&folder)
    );
    let folder_json = read_json(&folder_root.join("web/apollo11.png.json"))?;
    assert_eq!(
        strip_single_folder_differences(single_json),
        strip_single_folder_differences(folder_json.clone())
    );

    let repeat = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(folder_root)?,
    ])?;
    assert_eq!(
        repeat.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&repeat)
    );
    let repeat_json = read_json(&folder_root.join("web/apollo11.png.json"))?;
    assert_eq!(
        strip_processed_at(folder_json),
        strip_processed_at(repeat_json)
    );
    Ok(())
}

// core-pipeline AC-2: only a folder named web itself is refused, and linked photos are read
#[test]
fn web_in_path_and_linked_photo() -> Result<()> {
    let dir = tempdir()?;
    let photos = dir.path().join("web/album");
    copy_fixture("formats/apollo11.png", &photos.join("a.png"))?;
    for input in [photos.clone(), photos.join("a.png")] {
        let out = run_cli(&["--offline".to_owned(), path_arg(&input)?])?;
        assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    }
    assert!(photos.join("web/a.png.json").is_file());

    copy_fixture("formats/apollo11.png", &photos.join("web/b.png"))?;
    for input in [photos.join("web"), photos.join("web/b.png")] {
        let out = run_cli(&["--offline".to_owned(), path_arg(&input)?])?;
        assert_eq!(out.status.code(), Some(2), "{}", input.display());
    }

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(photos.join("a.png"), photos.join("link.png"))?;
        let out = run_cli(&["--offline".to_owned(), path_arg(&photos)?])?;
        assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
        assert!(photos.join("web/link.png.json").is_file());
    }
    Ok(())
}

// core-pipeline AC-13: videos and raw files in the container of HEIC are skipped, not failed
#[test]
fn videos_are_skipped() -> Result<()> {
    let dir = tempdir()?;
    for (name, brand) in [("a.mp4", b"mp42"), ("b.mov", b"qt  "), ("c.cr3", b"crx ")] {
        let mut bytes = vec![0, 0, 0, 20];
        bytes.extend_from_slice(b"ftyp");
        bytes.extend_from_slice(brand);
        bytes.extend_from_slice(b"\0\0\0\0isom");
        fs::write(dir.path().join(name), bytes)?;
    }
    let out = run_cli(&["--offline".to_owned(), path_arg(dir.path())?])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let single = run_cli(&["--offline".to_owned(), path_arg(&dir.path().join("a.mp4"))?])?;
    assert_eq!(single.status.code(), Some(2));
    Ok(())
}
