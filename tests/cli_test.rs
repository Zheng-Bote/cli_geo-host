mod common;

use anyhow::Result;
use common::*;
use std::fs;
use tempfile::tempdir;

// core-pipeline AC-5: summary on stdout and exit codes 0, 1 and 2
#[test]
fn summary_and_exit_codes() -> Result<()> {
    let ok_dir = tempdir()?;
    let ok_root = ok_dir.path();
    copy_fixture("formats/apollo11.png", &ok_root.join("a.png"))?;
    copy_fixture("formats/apollo11.png", &ok_root.join("b.png"))?;
    fs::write(ok_root.join("notes.txt"), b"not a photo")?;
    copy_fixture("formats/apollo11.gif", &ok_root.join("red.gif"))?;
    let ok = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(ok_root)?,
    ])?;
    assert_eq!(ok.status.code(), Some(0), "stderr: {}", stderr_text(&ok));
    let ok_stdout = stdout_text(&ok);
    assert!(ok_stdout.contains("processed: 2"), "{ok_stdout}");
    assert!(ok_stdout.contains("skipped: 2"), "{ok_stdout}");
    assert!(ok_stdout.contains("failed: 0"), "{ok_stdout}");
    let ok_stderr = stderr_text(&ok);
    assert!(
        ok_stderr.is_empty()
            || (ok_stderr.lines().count() == 1
                && ok_stderr.contains("tag model unavailable")
                && ok_stderr.contains("tools/fetch-tag-model.sh")),
        "{ok_stderr}"
    );

    let fail_dir = tempdir()?;
    let fail_root = fail_dir.path();
    copy_fixture("formats/apollo11.png", &fail_root.join("good.png"))?;
    fs::write(fail_root.join("bad.png"), b"\x89PNG\r\n\x1a\nbroken")?;
    let fail = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(fail_root)?,
    ])?;
    assert_eq!(fail.status.code(), Some(1));
    let fail_stdout = stdout_text(&fail);
    assert!(fail_stdout.contains("processed: 1"), "{fail_stdout}");
    assert!(fail_stdout.contains("failed: 1"), "{fail_stdout}");
    assert!(stderr_text(&fail).contains("bad.png"));

    let missing = ok_root.join("does-not-exist.png");
    let invalid_input = run_cli(&["--offline".to_owned(), path_arg(&missing)?])?;
    assert_eq!(invalid_input.status.code(), Some(2));
    assert!(!stderr_text(&invalid_input).is_empty());

    let unsupported = ok_root.join("red.gif");
    let single_gif = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        path_arg(&unsupported)?,
    ])?;
    assert_eq!(single_gif.status.code(), Some(2));

    let bad_sizes = run_cli(&[
        "--sizes".to_owned(),
        "512,8".to_owned(),
        path_arg(&ok_root.join("a.png"))?,
    ])?;
    assert_eq!(bad_sizes.status.code(), Some(2));
    assert!(!stderr_text(&bad_sizes).is_empty());

    assert_eq!(
        flagged_thumbs::cli::parse_sizes("512,128,512"),
        Ok(vec![128, 512])
    );

    let no_args = run_cli(&[])?;
    assert_eq!(no_args.status.code(), Some(2));
    Ok(())
}

// core-pipeline AC-28: geocoder URL must use https and be a clean address
#[test]
fn geocoder_url_requires_https() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("photo.png"))?;
    let photo = path_arg(&root.join("photo.png"))?;
    for url in [
        "http://example.test/reverse",
        "https://user:pass@example.test/reverse",
        "https://example.test/reverse?format=json",
        "https://example.test/reverse#fragment",
        "https://",
    ] {
        let out = run_cli(&[
            "--offline".to_owned(),
            "--no-redact".to_owned(),
            "--geocoder-url".to_owned(),
            url.to_owned(),
            photo.clone(),
        ])?;
        assert_eq!(
            out.status.code(),
            Some(2),
            "url {url} stderr: {}",
            stderr_text(&out)
        );
        assert!(!root.join("web").exists());
    }
    let valid = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--geocoder-url".to_owned(),
        "https://example.test/reverse".to_owned(),
        photo,
    ])?;
    assert_eq!(
        valid.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&valid)
    );
    assert!(root.join("web/photo.png.json").is_file());
    Ok(())
}

// avif-cache-cli-ux AC-3: --dry-run writes nothing to web/, cache.json or originals and reports planned actions
#[test]
fn dry_run_writes_nothing_to_web_cache_or_original() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let photo = root.join("sample.jpg");
    copy_fixture("photos/apollo11.jpg", &photo)?;
    let orig_bytes = fs::read(&photo)?;
    let cache_path = root.join("state.json");
    let cfg_path = root.join("dry.toml");
    fs::write(
        &cfg_path,
        format!(
            "[cache]\nenabled = true\npath = \"{}\"\n[ai_tagging]\nenabled = false\n",
            cache_path.display()
        ),
    )?;

    let out = run_cli(&[
        "--dry-run".to_owned(),
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--write-original".to_owned(),
        "--copyright".to_owned(),
        "© 2026 DryRun".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--config".to_owned(),
        path_arg(&cfg_path)?,
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    assert!(!root.join("web").exists(), "dry-run must not create web/");
    assert!(!cache_path.exists(), "dry-run must not write cache.json");
    assert_eq!(
        fs::read(&photo)?,
        orig_bytes,
        "dry-run must not modify original"
    );
    let stderr = stderr_text(&out);
    assert!(stderr.contains("dry-run:"), "{stderr}");
    assert!(stderr.contains("would write original"), "{stderr}");
    let stdout = stdout_text(&out);
    assert!(stdout.contains("processed: 1"), "{stdout}");
    assert!(!stdout.contains("without thumbnails"), "{stdout}");
    Ok(())
}

// avif-cache-cli-ux AC-4: --skip-existing skips up-to-date outputs and reprocesses when stale or thumbnail missing
#[test]
fn skip_existing_skips_up_to_date_and_reprocesses_stale_or_missing_thumbs() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("photos");
    fs::create_dir_all(&root)?;
    let photo = root.join("photo.png");
    copy_fixture("formats/apollo11.png", &photo)?;
    let cfg_path = dir.path().join("cfg.toml");
    fs::write(&cfg_path, "[ai_tagging]\nenabled = false\n")?;

    let base_args = |extra: &[&str]| -> Result<Vec<String>> {
        let mut args: Vec<String> = extra.iter().map(|s| (*s).to_owned()).collect();
        args.extend([
            "--offline".to_owned(),
            "--no-redact".to_owned(),
            "--sizes".to_owned(),
            "16".to_owned(),
            "--format".to_owned(),
            "jpeg".to_owned(),
            "--config".to_owned(),
            path_arg(&cfg_path)?,
            path_arg(&root)?,
        ]);
        Ok(args)
    };

    // Initial run creates web/photo.png.json and web/photo.png.16.jpg.
    let first = run_cli(&base_args(&[])?)?;
    assert_eq!(
        first.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&first)
    );
    assert!(stdout_text(&first).contains("processed: 1"));
    let json_path = root.join("web/photo.png.json");
    let thumb_path = root.join("web/photo.png.16.jpg");
    let first_json = fs::read_to_string(&json_path)?;

    // Second run with --skip-existing skips the photo cleanly.
    let second = run_cli(&base_args(&["--skip-existing"])?)?;
    assert_eq!(
        second.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&second)
    );
    let second_stdout = stdout_text(&second);
    assert!(second_stdout.contains("processed: 0"), "{second_stdout}");
    assert!(second_stdout.contains("skipped: 1"), "{second_stdout}");
    assert_eq!(fs::read_to_string(&json_path)?, first_json);

    // Deleting a requested thumbnail triggers reprocessing even with --skip-existing.
    fs::remove_file(&thumb_path)?;
    let third = run_cli(&base_args(&["--skip-existing"])?)?;
    assert_eq!(
        third.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&third)
    );
    let third_stdout = stdout_text(&third);
    assert!(third_stdout.contains("processed: 1"), "{third_stdout}");
    assert!(thumb_path.is_file());

    // Updating the original file's mtime triggers reprocessing.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let bytes = fs::read(&photo)?;
    fs::write(&photo, bytes)?;
    let fourth = run_cli(&base_args(&["--skip-existing"])?)?;
    assert_eq!(
        fourth.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&fourth)
    );
    assert!(stdout_text(&fourth).contains("processed: 1"));
    Ok(())
}

// avif-cache-cli-ux AC-5: --progress prints [done/total] lines to stderr while stdout keeps only the summary
#[test]
fn progress_prints_counter_to_stderr_and_summary_to_stdout() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("photos");
    fs::create_dir_all(&root)?;
    copy_fixture("formats/apollo11.png", &root.join("a.png"))?;
    copy_fixture("formats/apollo11.png", &root.join("b.png"))?;
    let cfg_path = dir.path().join("cfg.toml");
    fs::write(&cfg_path, "[ai_tagging]\nenabled = false\n")?;

    let out = run_cli(&[
        "--progress".to_owned(),
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        "--config".to_owned(),
        path_arg(&cfg_path)?,
        path_arg(&root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let stderr = stderr_text(&out);
    assert!(stderr.contains("[1/2] ok "), "{stderr}");
    assert!(stderr.contains("[2/2] ok "), "{stderr}");
    let stdout = stdout_text(&out);
    assert_eq!(stdout.trim(), "processed: 2, skipped: 0, failed: 0");
    Ok(())
}
