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
