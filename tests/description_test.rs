mod common;

use anyhow::{anyhow, Result};
use clap::Parser;
use common::{
    encode_jpeg, jpeg_with_metadata, path_arg, read_json, run_cli, TestMetadata, NO_FACES, NO_TAGS,
    NO_TEXT,
};
use flagged_thumbs::cli::Cli;
use flagged_thumbs::config::{self, parse_toml, validate_vlm_url};
use flagged_thumbs::model::{
    DescriptionBackend, DescriptionConfig, ResolvedDescriptionBackend, Settings, StageId,
    DEFAULT_DESCRIPTION_MAX_DIMENSION, DEFAULT_DESCRIPTION_TIMEOUT_SECS, DEFAULT_OLLAMA_URL,
    DEFAULT_OMLX_URL, SCHEMA_VERSION,
};
use flagged_thumbs::pipeline::description::VlmDescriptionClient;
use flagged_thumbs::pipeline::http::{TransportError, VlmTransport};
use flagged_thumbs::pipeline::{run_with, PhotoOutcome, Services, STAGE_ORDER};
use flagged_thumbs::stages::ports::{
    DescriptionError, DescriptionService, GeneratedDescription, ImageData,
};
use image::{Rgb, RgbImage};
use serde_json::Value;
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::tempdir;

fn sample_jpeg(width: u32, height: u32) -> Result<Vec<u8>> {
    let mut img = RgbImage::new(width, height);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8]);
    }
    encode_jpeg(&img, 85)
}

fn base_settings() -> Settings {
    Settings {
        offline: false,
        no_redact: true,
        sizes: vec![64],
        ..Settings::default()
    }
}

struct CountingDescriptionService {
    calls: Arc<AtomicUsize>,
    result: Result<GeneratedDescription, DescriptionError>,
}

impl CountingDescriptionService {
    fn ok(text: &str, source: &str, model: &str) -> (Self, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let service = Self {
            calls: Arc::clone(&calls),
            result: Ok(GeneratedDescription {
                text: text.to_owned(),
                source: source.to_owned(),
                model: model.to_owned(),
            }),
        };
        (service, calls)
    }
}

impl DescriptionService for CountingDescriptionService {
    fn describe(&self, _image: &ImageData) -> Result<GeneratedDescription, DescriptionError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.result.clone()
    }
}

#[derive(Debug, Clone)]
struct RecordedCall {
    method: &'static str,
    url: String,
    body: Option<String>,
    bearer: Option<String>,
}

#[derive(Clone)]
struct MockVlmTransport {
    calls: Arc<Mutex<Vec<RecordedCall>>>,
    get_responses: Arc<Mutex<VecDeque<Result<String, TransportError>>>>,
    post_responses: Arc<Mutex<VecDeque<Result<String, TransportError>>>>,
}

impl MockVlmTransport {
    fn new(
        gets: Vec<Result<String, TransportError>>,
        posts: Vec<Result<String, TransportError>>,
    ) -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            get_responses: Arc::new(Mutex::new(VecDeque::from(gets))),
            post_responses: Arc::new(Mutex::new(VecDeque::from(posts))),
        }
    }

    fn recorded(&self) -> Vec<RecordedCall> {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl VlmTransport for MockVlmTransport {
    fn get_json(&self, url: &str, bearer: Option<&str>) -> Result<String, TransportError> {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(RecordedCall {
                method: "GET",
                url: url.to_owned(),
                body: None,
                bearer: bearer.map(str::to_owned),
            });
        self.get_responses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
            .unwrap_or_else(|| Err(TransportError::other("unexpected GET")))
    }

    fn post_json(
        &self,
        url: &str,
        body: &str,
        bearer: Option<&str>,
    ) -> Result<String, TransportError> {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(RecordedCall {
                method: "POST",
                url: url.to_owned(),
                body: Some(body.to_owned()),
                bearer: bearer.map(str::to_owned),
            });
        self.post_responses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
            .unwrap_or_else(|| Err(TransportError::other("unexpected POST")))
    }
}

fn decode_base64_for_test(input: &str) -> Result<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(anyhow!("invalid base64 length"));
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = val(chunk[0]).ok_or_else(|| anyhow!("invalid base64 char"))?;
        let b = val(chunk[1]).ok_or_else(|| anyhow!("invalid base64 char"))?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or_else(|| anyhow!("invalid base64 char"))?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or_else(|| anyhow!("invalid base64 char"))?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

// photo-description AC-1: [description] configuration defaults, platform auto-backend, and --describe/--offline overrides
#[test]
fn config_defaults_platform_backend_and_cli_overrides() -> Result<()> {
    let defaults = DescriptionConfig::default();
    assert!(!defaults.enabled);
    assert_eq!(defaults.backend, DescriptionBackend::Auto);
    assert_eq!(defaults.url, None);
    assert_eq!(defaults.model, None);
    assert_eq!(defaults.api_key, None);
    assert_eq!(defaults.max_dimension, DEFAULT_DESCRIPTION_MAX_DIMENSION);
    assert_eq!(defaults.timeout_seconds, DEFAULT_DESCRIPTION_TIMEOUT_SECS);

    if cfg!(target_os = "macos") {
        assert_eq!(
            DescriptionBackend::Auto.resolve(),
            ResolvedDescriptionBackend::Omlx
        );
        assert_eq!(defaults.effective_url(), DEFAULT_OMLX_URL);
    } else {
        assert_eq!(
            DescriptionBackend::Auto.resolve(),
            ResolvedDescriptionBackend::Ollama
        );
        assert_eq!(defaults.effective_url(), DEFAULT_OLLAMA_URL);
    }

    let parsed = parse_toml(
        r#"
[writeback]
description = false

[description]
enabled = false
backend = "ollama"
url = "http://localhost:11434/"
model = "qwen2.5vl:7b"
api_key = "local-token"
max_dimension = 1024
timeout_seconds = 90
"#,
    )
    .map_err(|err| anyhow!(err))?;

    assert!(!parsed.writeback.description);
    assert!(!parsed.description.enabled);
    assert_eq!(parsed.description.backend, DescriptionBackend::Ollama);
    assert_eq!(
        parsed.description.url.as_deref(),
        Some("http://localhost:11434")
    );
    assert_eq!(parsed.description.model.as_deref(), Some("qwen2.5vl:7b"));
    assert_eq!(parsed.description.api_key.as_deref(), Some("local-token"));
    assert_eq!(parsed.description.max_dimension, 1024);
    assert_eq!(parsed.description.timeout_seconds, 90);

    // CLI `--describe` overrides `[description].enabled = false`.
    let dir = tempdir()?;
    let cfg_path = dir.path().join("flagged_thumbs.toml");
    fs::write(&cfg_path, "[description]\nenabled = false\n")?;
    let photo = dir.path().join("shot.jpg");
    fs::write(&photo, sample_jpeg(64, 48)?)?;

    let cli = Cli::try_parse_from([
        "flagged_thumbs",
        "--config",
        &path_arg(&cfg_path)?,
        "--describe",
        &path_arg(&photo)?,
    ])?;
    let cli_settings = cli.settings().map_err(|err| anyhow!(err))?;
    assert!(cli_settings.description.enabled);

    // `--offline` disables VLM calls even when `description.enabled = true`.
    let (mock_desc, calls) = CountingDescriptionService::ok("Should not run", "omlx", "m");
    let mut offline_settings = base_settings();
    offline_settings.offline = true;
    offline_settings.description.enabled = true;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: Some(&mock_desc),
    };
    let report = run_with(
        dir.path(),
        &offline_settings,
        &mut |_: &PhotoOutcome| {},
        &services,
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let json = read_json(&dir.path().join("web/shot.jpg.json"))?;
    assert_eq!(json["description"]["status"], "none");

    // Disabled (`description.enabled = false`) also skips the VLM.
    let mut disabled_settings = base_settings();
    disabled_settings.description.enabled = false;
    let report = run_with(
        dir.path(),
        &disabled_settings,
        &mut |_: &PhotoOutcome| {},
        &services,
    )?;
    assert_eq!(report.processed, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let json = read_json(&dir.path().join("web/shot.jpg.json"))?;
    assert_eq!(json["description"]["status"], "none");

    Ok(())
}

// photo-description AC-2: URL validation allows http only on loopback and enforces https elsewhere; invalid bounds return exit code 2
#[test]
fn url_allows_loopback_http_and_requires_https_elsewhere() -> Result<()> {
    for valid in [
        "http://127.0.0.1:8000",
        "http://localhost:11434",
        "http://[::1]:8000",
        "https://vlm.example.test:8443/v1",
        "https://192.168.1.20:8443",
    ] {
        assert!(
            validate_vlm_url(valid, "description.url").is_ok(),
            "expected valid URL: {valid}"
        );
    }

    for invalid in [
        "http://192.168.1.20:11434",
        "http://example.com",
        "http://127.0.0.2:8000",
        "https://user:secret@example.com",
        "https://example.com?token=1",
        "https://example.com#frag",
        "ftp://127.0.0.1:8000",
        "127.0.0.1:8000",
    ] {
        assert!(
            validate_vlm_url(invalid, "description.url").is_err(),
            "expected invalid URL: {invalid}"
        );
    }

    assert!(parse_toml("[description]\nmax_dimension = 100\n").is_err());
    assert!(parse_toml("[description]\nmax_dimension = 4096\n").is_err());
    assert!(parse_toml("[description]\ntimeout_seconds = 1\n").is_err());
    assert!(parse_toml("[description]\ntimeout_seconds = 900\n").is_err());
    assert!(parse_toml("[description]\nbackend = \"cloud\"\n").is_err());

    let dir = tempdir()?;
    let bad_cfg = dir.path().join("bad.toml");
    fs::write(
        &bad_cfg,
        "[description]\nenabled = true\nurl = \"http://192.168.1.50:11434\"\n",
    )?;
    let photo = dir.path().join("a.jpg");
    fs::write(&photo, sample_jpeg(64, 48)?)?;
    let output = run_cli(&[
        "--config".to_owned(),
        path_arg(&bad_cfg)?,
        path_arg(&photo)?,
    ])?;
    assert_eq!(output.status.code(), Some(2));
    Ok(())
}

// photo-description AC-3: Existing EXIF, IPTC, or XMP description is preserved with source "metadata" and skips VLM
#[test]
fn existing_metadata_description_skips_vlm() -> Result<()> {
    let dir = tempdir()?;
    let base = sample_jpeg(80, 60)?;

    let exif_jpg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            description: Some("Sonnenaufgang am Bodensee".to_owned()),
            ..TestMetadata::default()
        },
    )?;
    fs::write(dir.path().join("exif.jpg"), exif_jpg)?;

    let iptc_jpg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            iptc: vec![(2, 120, b"Altstadt von Bamberg".to_vec())],
            ..TestMetadata::default()
        },
    )?;
    fs::write(dir.path().join("iptc.jpg"), iptc_jpg)?;

    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/">
      <dc:description><rdf:Alt><rdf:li xml:lang="x-default">Spaziergang im Herbstwald</rdf:li></rdf:Alt></dc:description>
    </rdf:Description>
  </rdf:RDF>
</x:xmpmeta>"#;
    let xmp_jpg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            xmp: Some(xmp.to_owned()),
            ..TestMetadata::default()
        },
    )?;
    fs::write(dir.path().join("xmp.jpg"), xmp_jpg)?;

    let (mock_desc, calls) = CountingDescriptionService::ok("Generiert", "omlx", "vlm");
    let mut settings = base_settings();
    settings.description.enabled = true;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: Some(&mock_desc),
    };
    let report = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 3);
    assert_eq!(report.failed, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    for (file, expected) in [
        ("exif.jpg.json", "Sonnenaufgang am Bodensee"),
        ("iptc.jpg.json", "Altstadt von Bamberg"),
        ("xmp.jpg.json", "Spaziergang im Herbstwald"),
    ] {
        let json = read_json(&dir.path().join("web").join(file))?;
        assert_eq!(json["description"]["status"], "found");
        assert_eq!(json["description"]["source"], "metadata");
        assert_eq!(json["description"]["text"], expected);
        assert!(json["description"].get("model").is_none());
    }
    Ok(())
}

// photo-description AC-4: oMLX client auto-discovers model via /v1/models, downscales JPEG, sends Bearer token, and parses chat completion
#[test]
fn omlx_client_discovers_model_and_parses_chat_completion() -> Result<()> {
    let dir = tempdir()?;
    // Two photos to verify model discovery is cached via OnceLock (only one GET /v1/models).
    fs::write(dir.path().join("one.jpg"), sample_jpeg(600, 400)?)?;
    fs::write(dir.path().join("two.jpg"), sample_jpeg(600, 400)?)?;

    let models_json = r#"{
        "object": "list",
        "data": [
            { "id": "mlx-community/Mistral-7B-Text" },
            { "id": "mlx-community/Qwen2.5-VL-7B-Instruct-4bit" }
        ]
    }"#;
    let completion_one = serde_json::json!({
        "choices": [{
            "message": {
                "content": r#"{"description": "Ein ruhiger See vor schneebedeckten Bergen."}"#
            }
        }]
    })
    .to_string();
    let completion_two = serde_json::json!({
        "choices": [{
            "message": {
                "content": r#"{"description": "Zweites Foto bei klarem Himmel."}"#
            }
        }]
    })
    .to_string();

    let transport = MockVlmTransport::new(
        vec![Ok(models_json.to_owned())],
        vec![Ok(completion_one), Ok(completion_two)],
    );
    let desc_cfg = DescriptionConfig {
        enabled: true,
        backend: DescriptionBackend::Omlx,
        url: Some("http://127.0.0.1:8000".to_owned()),
        model: None,
        api_key: Some("omlx-secret-token".to_owned()),
        max_dimension: 256,
        timeout_seconds: 60,
    };
    let client = VlmDescriptionClient::with_transport(desc_cfg.clone(), transport.clone());

    let mut settings = base_settings();
    settings.description = desc_cfg;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: Some(&client),
    };
    let report = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 2);
    assert_eq!(report.failed, 0);

    let calls = transport.recorded();
    let gets: Vec<_> = calls.iter().filter(|c| c.method == "GET").collect();
    let posts: Vec<_> = calls.iter().filter(|c| c.method == "POST").collect();
    assert_eq!(gets.len(), 1);
    assert_eq!(gets[0].url, "http://127.0.0.1:8000/v1/models");
    assert_eq!(gets[0].bearer.as_deref(), Some("omlx-secret-token"));
    assert_eq!(posts.len(), 2);

    for post in &posts {
        assert_eq!(post.url, "http://127.0.0.1:8000/v1/chat/completions");
        assert_eq!(post.bearer.as_deref(), Some("omlx-secret-token"));
        let body_str = post
            .body
            .as_deref()
            .ok_or_else(|| anyhow!("missing POST body"))?;
        let payload: Value = serde_json::from_str(body_str)?;
        assert_eq!(
            payload["model"],
            "mlx-community/Qwen2.5-VL-7B-Instruct-4bit"
        );
        let data_uri = payload["messages"][0]["content"][0]["image_url"]["url"]
            .as_str()
            .ok_or_else(|| anyhow!("missing image_url"))?;
        let b64 = data_uri
            .strip_prefix("data:image/jpeg;base64,")
            .ok_or_else(|| anyhow!("unexpected data URI prefix"))?;
        let jpeg_bytes = decode_base64_for_test(b64)?;
        let decoded = image::load_from_memory(&jpeg_bytes)?;
        assert!(decoded.width().max(decoded.height()) <= 256);
    }

    let one_json = read_json(&dir.path().join("web/one.jpg.json"))?;
    let two_json = read_json(&dir.path().join("web/two.jpg.json"))?;
    for json in [&one_json, &two_json] {
        assert_eq!(json["description"]["status"], "found");
        assert_eq!(json["description"]["source"], "omlx");
        assert_eq!(
            json["description"]["model"],
            "mlx-community/Qwen2.5-VL-7B-Instruct-4bit"
        );
        assert!(json["description"]["text"]
            .as_str()
            .is_some_and(|s| !s.is_empty()));
    }
    Ok(())
}

// photo-description AC-5: Ollama client auto-discovers vision model via /api/tags and parses fenced JSON resiliently
#[test]
fn ollama_client_discovers_vlm_and_parses_resilient_json() -> Result<()> {
    let dir = tempdir()?;
    fs::write(dir.path().join("park.jpg"), sample_jpeg(400, 300)?)?;

    let tags_json = r#"{
        "models": [
            { "name": "llama3.2:latest", "capabilities": ["completion"] },
            { "name": "qwen2.5vl:7b", "capabilities": ["completion", "vision"] }
        ]
    }"#;
    let ollama_resp = serde_json::json!({
        "model": "qwen2.5vl:7b",
        "response": "```json\n{\n  \"description\": [\"Ein sonniger Stadtpark\", \"mit alten Bäumen.\"]\n}\n```",
        "done": true
    })
    .to_string();

    let transport = MockVlmTransport::new(vec![Ok(tags_json.to_owned())], vec![Ok(ollama_resp)]);
    let desc_cfg = DescriptionConfig {
        enabled: true,
        backend: DescriptionBackend::Ollama,
        url: Some("http://127.0.0.1:11434".to_owned()),
        model: None,
        api_key: None,
        max_dimension: 512,
        timeout_seconds: 60,
    };
    let client = VlmDescriptionClient::with_transport(desc_cfg.clone(), transport.clone());

    let mut settings = base_settings();
    settings.description = desc_cfg;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: Some(&client),
    };
    let report = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(report.processed, 1);
    assert_eq!(report.failed, 0);

    let calls = transport.recorded();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, "http://127.0.0.1:11434/api/tags");
    assert_eq!(calls[1].method, "POST");
    assert_eq!(calls[1].url, "http://127.0.0.1:11434/api/generate");

    let body: Value = serde_json::from_str(
        calls[1]
            .body
            .as_deref()
            .ok_or_else(|| anyhow!("missing body"))?,
    )?;
    assert_eq!(body["model"], "qwen2.5vl:7b");
    assert_eq!(body["format"], "json");
    assert_eq!(body["stream"], false);
    let b64 = body["images"][0]
        .as_str()
        .ok_or_else(|| anyhow!("missing base64 image"))?;
    assert!(!b64.starts_with("data:"));
    let jpeg_bytes = decode_base64_for_test(b64)?;
    assert!(jpeg_bytes.starts_with(&[0xFF, 0xD8]));

    let json = read_json(&dir.path().join("web/park.jpg.json"))?;
    assert_eq!(json["description"]["status"], "found");
    assert_eq!(json["description"]["source"], "ollama");
    assert_eq!(json["description"]["model"], "qwen2.5vl:7b");
    assert_eq!(
        json["description"]["text"],
        "Ein sonniger Stadtpark mit alten Bäumen."
    );
    Ok(())
}

// photo-description AC-6: Generated description writes back to XMP dc:description & IPTC Caption-Abstract and skips VLM on rerun
#[test]
fn generated_description_writes_back_and_skips_vlm_on_rerun() -> Result<()> {
    let dir = tempdir()?;
    let photo = dir.path().join("alps.jpg");
    fs::write(&photo, sample_jpeg(120, 90)?)?;

    let (mock_desc, calls) = CountingDescriptionService::ok(
        "Alpenpanorama bei Sonnenuntergang",
        "omlx",
        "Qwen3.5-9B-4bit",
    );
    let mut settings = base_settings();
    settings.description.enabled = true;
    settings.writeback.enabled = true;
    settings.writeback.description = true;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: Some(&mock_desc),
    };

    // Run 1: generates description and writes it back into the JPEG.
    let first = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(first.processed, 1);
    assert_eq!(first.failed, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let first_json = read_json(&dir.path().join("web/alps.jpg.json"))?;
    assert_eq!(first_json["description"]["status"], "found");
    assert_eq!(first_json["description"]["source"], "omlx");
    assert_eq!(first_json["description"]["model"], "Qwen3.5-9B-4bit");
    assert_eq!(
        first_json["description"]["text"],
        "Alpenpanorama bei Sonnenuntergang"
    );

    let raw_bytes = fs::read(&photo)?;
    let raw_lossy = String::from_utf8_lossy(&raw_bytes);
    assert!(raw_lossy.contains("<dc:description>"));
    assert!(raw_lossy.contains("Alpenpanorama bei Sonnenuntergang"));

    // Run 2: reads the written description from metadata and does NOT call the VLM again.
    let second = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(second.processed, 1);
    assert_eq!(second.failed, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let second_json = read_json(&dir.path().join("web/alps.jpg.json"))?;
    assert_eq!(second_json["description"]["status"], "found");
    assert_eq!(second_json["description"]["source"], "metadata");
    assert_eq!(
        second_json["description"]["text"],
        "Alpenpanorama bei Sonnenuntergang"
    );
    Ok(())
}

// photo-description AC-7: VLM errors never fail the photo, emit warnings, and never leak api_key or paths
#[test]
fn vlm_errors_warn_without_failing_or_leaking_key() -> Result<()> {
    let secret_key = "SUPER_SECRET_VLM_TOKEN_987654";
    let cases: Vec<(&str, MockVlmTransport, Option<&str>, &str)> = vec![
        (
            "unavailable",
            MockVlmTransport::new(
                vec![],
                vec![Err(TransportError::other("connection refused"))],
            ),
            Some("fixed-vlm"),
            "description_unavailable",
        ),
        (
            "http500",
            MockVlmTransport::new(vec![], vec![Err(TransportError::Status(500))]),
            Some("fixed-vlm"),
            "description_error",
        ),
        (
            "no_model",
            MockVlmTransport::new(vec![Ok(r#"{"data": []}"#.to_owned())], vec![]),
            None,
            "description_no_model",
        ),
        (
            "bad_json",
            MockVlmTransport::new(vec![], vec![Ok("not json at all {{{".to_owned())]),
            Some("fixed-vlm"),
            "description_response",
        ),
    ];

    for (label, transport, model, expected_code) in cases {
        let dir = tempdir()?;
        let photo = dir.path().join("sample.jpg");
        fs::write(&photo, sample_jpeg(64, 48)?)?;

        let desc_cfg = DescriptionConfig {
            enabled: true,
            backend: DescriptionBackend::Omlx,
            url: Some("http://127.0.0.1:8000".to_owned()),
            model: model.map(str::to_owned),
            api_key: Some(secret_key.to_owned()),
            max_dimension: 512,
            timeout_seconds: 30,
        };
        let client = VlmDescriptionClient::with_transport(desc_cfg.clone(), transport);
        let mut settings = base_settings();
        settings.description = desc_cfg;
        let services = Services {
            text: &NO_TEXT,
            faces: &NO_FACES,
            tagger: &NO_TAGS,
            weather: None,
            timezone: None,
            description: Some(&client),
        };

        let report = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
        assert_eq!(report.processed, 1, "{label}");
        assert_eq!(report.failed, 0, "{label}");

        let json_path = dir.path().join("web/sample.jpg.json");
        let raw_json = fs::read_to_string(&json_path)?;
        assert!(!raw_json.contains(secret_key), "leaked api_key in {label}");
        let temp_dir_str = path_arg(dir.path())?;
        assert!(
            !raw_json.contains(&temp_dir_str),
            "leaked absolute path in {label}"
        );

        let value: Value = serde_json::from_str(&raw_json)?;
        assert_eq!(value["description"]["status"], "undetermined", "{label}");
        let warnings = value["warnings"]
            .as_array()
            .ok_or_else(|| anyhow!("warnings is not an array"))?;
        assert!(
            warnings.iter().any(|w| w["code"] == expected_code),
            "expected warning code {expected_code} in {label}, got {warnings:?}"
        );
    }
    Ok(())
}

// photo-description AC-8: JSON schema version remains 1, STAGE_ORDER is unchanged, and example config documents [description]
#[test]
fn schema_v1_stage_order_and_example_config() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(
        STAGE_ORDER,
        [
            StageId::Metadata,
            StageId::ImageConvert,
            StageId::ReverseGeo,
            StageId::CountryFlag,
            StageId::AiTagging,
            StageId::Duplicate,
            StageId::Timeline,
            StageId::WeatherEnrich,
            StageId::OcrText,
            StageId::FaceDetection,
            StageId::PrivacyRedact,
            StageId::Thumbnail,
        ]
    );

    let example_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("flagged_thumbs.toml.example");
    let text = fs::read_to_string(&example_path)?;
    assert!(text.contains("[description]"));
    assert!(text.contains("description = true"));
    let parsed = config::parse_toml(&text).map_err(|err| anyhow!(err))?;
    assert!(!parsed.description.enabled);
    assert_eq!(parsed.description.backend, DescriptionBackend::Auto);
    assert_eq!(
        parsed.description.max_dimension,
        DEFAULT_DESCRIPTION_MAX_DIMENSION
    );
    assert_eq!(
        parsed.description.timeout_seconds,
        DEFAULT_DESCRIPTION_TIMEOUT_SECS
    );
    assert!(parsed.writeback.description);
    Ok(())
}

// metadata-writeback-extensions AC-6: existing non-description XMP under rdf:Description never blocks VLM or dc:description writeback
#[test]
fn existing_other_xmp_does_not_block_vlm_or_dc_description_writeback() -> Result<()> {
    let dir = tempdir()?;
    let other_xmp = concat!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">"#,
        r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#,
        r#"<rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/">"#,
        r#"<xmp:CreatorTool>Apple Photos</xmp:CreatorTool>"#,
        r#"<dc:format>image/jpeg</dc:format>"#,
        r#"<photoshop:Country>Germany</photoshop:Country>"#,
        r#"</rdf:Description></rdf:RDF></x:xmpmeta>"#
    );
    let jpg = jpeg_with_metadata(
        &sample_jpeg(120, 90)?,
        &TestMetadata {
            xmp: Some(other_xmp.to_owned()),
            ..TestMetadata::default()
        },
    )?;
    let photo = dir.path().join("with_xmp.jpg");
    fs::write(&photo, jpg)?;

    let (mock_desc, calls) = CountingDescriptionService::ok(
        "Historischer Marktplatz bei Sonnenschein",
        "omlx",
        "Qwen3.5-9B-4bit",
    );
    let mut settings = base_settings();
    settings.description.enabled = true;
    settings.writeback.enabled = true;
    settings.writeback.description = true;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: Some(&mock_desc),
    };

    // Run 1: must NOT mistake xmp:CreatorTool / photoshop:Country under rdf:Description for dc:description.
    let first = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(first.processed, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let json1 = read_json(&dir.path().join("web/with_xmp.jpg.json"))?;
    assert_eq!(json1["description"]["status"], "found");
    assert_eq!(json1["description"]["source"], "omlx");
    assert_eq!(
        json1["description"]["text"],
        "Historischer Marktplatz bei Sonnenschein"
    );

    let updated_raw = String::from_utf8_lossy(&fs::read(&photo)?).into_owned();
    assert!(updated_raw.contains("<dc:description>"));
    assert!(updated_raw.contains("Historischer Marktplatz bei Sonnenschein"));
    assert!(updated_raw.contains("Apple Photos"));

    // Run 2: now dc:description IS present, so VLM is skipped and metadata is read back cleanly.
    let second = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(second.processed, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let json2 = read_json(&dir.path().join("web/with_xmp.jpg.json"))?;
    assert_eq!(json2["description"]["status"], "found");
    assert_eq!(json2["description"]["source"], "metadata");
    assert_eq!(
        json2["description"]["text"],
        "Historischer Marktplatz bei Sonnenschein"
    );
    Ok(())
}

// metadata-writeback-extensions AC-7: EXIF-only description syncs to XMP dc:description on writeback and PNG/WebP reread written XMP
#[test]
fn exif_description_syncs_to_xmp_and_png_webp_reread_xmp() -> Result<()> {
    let dir = tempdir()?;
    let exif_only = jpeg_with_metadata(
        &sample_jpeg(100, 80)?,
        &TestMetadata {
            description: Some("Leuchtturm an der Nordsee".to_owned()),
            ..TestMetadata::default()
        },
    )?;
    let jpg_path = dir.path().join("lighthouse.jpg");
    fs::write(&jpg_path, exif_only)?;

    let mut settings = base_settings();
    settings.offline = true;
    settings.writeback.enabled = true;
    settings.writeback.description = true;
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: None,
    };
    run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    let raw = String::from_utf8_lossy(&fs::read(&jpg_path)?).into_owned();
    assert!(raw.contains("<dc:description>"));
    assert!(raw.contains("Leuchtturm an der Nordsee"));

    // PNG and WebP: generated description written to XMP is re-read by metadata on rerun, skipping VLM.
    for (name, fixture) in [
        ("sample.png", "formats/apollo11.png"),
        ("sample.webp", "formats/apollo11.webp"),
    ] {
        let sub = tempdir()?;
        let target = sub.path().join(name);
        common::copy_fixture(fixture, &target)?;

        let (mock_desc, calls) =
            CountingDescriptionService::ok("Raketenstart am Morgen", "omlx", "Qwen3.5-9B-4bit");
        let mut s = base_settings();
        s.description.enabled = true;
        s.writeback.enabled = true;
        s.writeback.description = true;
        let svc = Services {
            text: &NO_TEXT,
            faces: &NO_FACES,
            tagger: &NO_TAGS,
            weather: None,
            timezone: None,
            description: Some(&mock_desc),
        };
        run_with(sub.path(), &s, &mut |_: &PhotoOutcome| {}, &svc)?;
        assert_eq!(calls.load(Ordering::SeqCst), 1, "{name} run 1");

        run_with(sub.path(), &s, &mut |_: &PhotoOutcome| {}, &svc)?;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "{name} run 2 should reuse XMP"
        );
        let json = read_json(&sub.path().join(format!("web/{name}.json")))?;
        assert_eq!(json["description"]["status"], "found");
        assert_eq!(json["description"]["source"], "metadata");
        assert_eq!(json["description"]["text"], "Raketenstart am Morgen");
    }
    Ok(())
}

// heif-xmp-writeback AC-4: generated description written to HEIC ISOBMFF XMP is re-read on rerun, skipping VLM
#[test]
fn heic_description_writeback_skips_vlm_on_rerun() -> Result<()> {
    let dir = tempdir()?;
    let target = dir.path().join("apollo.heic");
    common::copy_fixture("formats/apollo11.heic", &target)?;

    let (mock_desc, calls) = CountingDescriptionService::ok(
        "Astronautenbesatzung vor der Mondmission",
        "omlx",
        "Qwen3.5-9B-4bit",
    );
    let mut settings = base_settings();
    settings.description.enabled = true;
    settings.writeback.enabled = true;
    settings.writeback.description = true;
    settings.copyright_cli = Some("© 2026 NASA Archive".to_owned());
    let services = Services {
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: Some(&mock_desc),
    };

    // Run 1: generates description via VLM and writes it + copyright into HEIC container.
    let first = run_with(dir.path(), &settings, &mut |_: &PhotoOutcome| {}, &services)?;
    assert_eq!(first.processed, 1);
    assert_eq!(first.failed, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let json1 = read_json(&dir.path().join("web/apollo.heic.json"))?;
    assert_eq!(json1["description"]["status"], "found");
    assert_eq!(json1["description"]["source"], "omlx");
    assert_eq!(
        json1["description"]["text"],
        "Astronautenbesatzung vor der Mondmission"
    );

    // Run 2: reads XMP dc:description and copyright back from HEIC without invoking VLM again.
    let mut rerun_settings = settings.clone();
    rerun_settings.copyright_cli = None;
    let second = run_with(
        dir.path(),
        &rerun_settings,
        &mut |_: &PhotoOutcome| {},
        &services,
    )?;
    assert_eq!(second.processed, 1);
    assert_eq!(second.failed, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let json2 = read_json(&dir.path().join("web/apollo.heic.json"))?;
    assert_eq!(json2["description"]["status"], "found");
    assert_eq!(json2["description"]["source"], "metadata");
    assert_eq!(
        json2["description"]["text"],
        "Astronautenbesatzung vor der Mondmission"
    );
    assert_eq!(json2["copyright"]["status"], "found");
    assert_eq!(json2["copyright"]["source"], "metadata");
    assert_eq!(json2["copyright"]["text"], "© 2026 NASA Archive");
    Ok(())
}
