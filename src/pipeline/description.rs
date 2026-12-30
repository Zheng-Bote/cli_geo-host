//! Local VLM photo description client supporting oMLX (macOS default) and Ollama (ADR 0015).

use super::http::{HttpVlmTransport, TransportError, VlmTransport, MAX_RESPONSE_BYTES};
use crate::model::{DescriptionConfig, ImageData, ResolvedDescriptionBackend};
use crate::stages::ports::{DescriptionError, DescriptionService, GeneratedDescription};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::RgbImage;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

const MAX_DESCRIPTION_CHARS: usize = 2000;
const JPEG_QUALITY: u8 = 85;
const OMLX_MAX_TOKENS: u32 = 512;

/// Vision model families ordered by preference for auto-selection (inspired by `photo_desc`).
const VISION_MODEL_HINTS: &[&str] = &[
    "qwen3",
    "qwen2.5vl",
    "qwen2-vl",
    "qwen-vl",
    "gemma4",
    "gemma3",
    "llama3.2-vision",
    "minicpm-v",
    "llava",
    "moondream",
    "vl",
    "vision",
];

/// Client implementing [`DescriptionService`] for oMLX (`/v1/chat/completions`) and Ollama
/// (`/api/generate`).
pub struct VlmDescriptionClient {
    backend: ResolvedDescriptionBackend,
    base_url: String,
    configured_model: Option<String>,
    api_key: Option<String>,
    max_dimension: u32,
    transport: Arc<dyn VlmTransport>,
    discovered_model: OnceLock<Result<String, DescriptionError>>,
}

impl VlmDescriptionClient {
    /// Creates a client backed by `ureq` with the configured timeout and loopback-HTTP rule.
    pub fn from_config(config: DescriptionConfig, user_agent: &str) -> Self {
        let base_url = config.effective_url();
        let allow_loopback_http = base_url.to_ascii_lowercase().starts_with("http://");
        let transport =
            HttpVlmTransport::new(config.timeout_seconds, allow_loopback_http, user_agent);
        Self::with_transport(config, transport)
    }

    /// Creates a client with a custom [`VlmTransport`] (for offline tests).
    pub fn with_transport<T>(config: DescriptionConfig, transport: T) -> Self
    where
        T: VlmTransport + 'static,
    {
        let backend = config.backend.resolve();
        let base_url = config.effective_url();
        Self {
            backend,
            base_url,
            configured_model: config.model,
            api_key: config.api_key,
            max_dimension: config.max_dimension,
            transport: Arc::new(transport),
            discovered_model: OnceLock::new(),
        }
    }

    fn resolve_model(&self) -> Result<String, DescriptionError> {
        if let Some(model) = &self.configured_model {
            return Ok(model.clone());
        }
        let discovered = self.discovered_model.get_or_init(|| match self.backend {
            ResolvedDescriptionBackend::Omlx => self.discover_omlx_model(),
            ResolvedDescriptionBackend::Ollama => self.discover_ollama_model(),
        });
        discovered.clone()
    }

    fn discover_omlx_model(&self) -> Result<String, DescriptionError> {
        let url = format!("{}/v1/models", self.base_url);
        let body = self
            .transport
            .get_json(&url, self.api_key.as_deref())
            .map_err(map_transport_error)?;
        select_omlx_model(&body)
    }

    fn discover_ollama_model(&self) -> Result<String, DescriptionError> {
        let url = format!("{}/api/tags", self.base_url);
        let body = self
            .transport
            .get_json(&url, self.api_key.as_deref())
            .map_err(map_transport_error)?;
        select_ollama_model(&body)
    }

    fn describe_omlx(&self, model: &str, base64_jpeg: &str) -> Result<String, DescriptionError> {
        let url = format!("{}/v1/chat/completions", self.base_url);
        let data_uri = format!("data:image/jpeg;base64,{base64_jpeg}");
        let payload = json!({
            "model": model,
            "messages": [
                {
                    "role": "user",
                    "content": [
                        {
                            "type": "image_url",
                            "image_url": { "url": data_uri }
                        },
                        {
                            "type": "text",
                            "text": build_analysis_prompt()
                        }
                    ]
                }
            ],
            "max_tokens": OMLX_MAX_TOKENS,
            "stream": false
        });
        let request_body = serde_json::to_string(&payload)
            .map_err(|_| DescriptionError::Request("cannot serialize request".to_owned()))?;
        let response_body = self
            .transport
            .post_json(&url, &request_body, self.api_key.as_deref())
            .map_err(map_transport_error)?;
        parse_omlx_response(&response_body)
    }

    fn describe_ollama(&self, model: &str, base64_jpeg: &str) -> Result<String, DescriptionError> {
        let url = format!("{}/api/generate", self.base_url);
        let payload = json!({
            "model": model,
            "prompt": build_analysis_prompt(),
            "images": [base64_jpeg],
            "format": "json",
            "stream": false
        });
        let request_body = serde_json::to_string(&payload)
            .map_err(|_| DescriptionError::Request("cannot serialize request".to_owned()))?;
        let response_body = self
            .transport
            .post_json(&url, &request_body, self.api_key.as_deref())
            .map_err(map_transport_error)?;
        parse_ollama_response(&response_body)
    }
}

impl DescriptionService for VlmDescriptionClient {
    fn describe(&self, image: &ImageData) -> Result<GeneratedDescription, DescriptionError> {
        let model = self.resolve_model()?;
        let jpeg = encode_downscaled_jpeg(image, self.max_dimension)?;
        let base64_jpeg = encode_base64(&jpeg);
        let raw_text = match self.backend {
            ResolvedDescriptionBackend::Omlx => self.describe_omlx(&model, &base64_jpeg)?,
            ResolvedDescriptionBackend::Ollama => self.describe_ollama(&model, &base64_jpeg)?,
        };
        let cleaned = sanitize_description(&raw_text)
            .ok_or_else(|| DescriptionError::Response("empty description".to_owned()))?;
        Ok(GeneratedDescription {
            text: cleaned,
            source: self.backend.as_str().to_owned(),
            model,
        })
    }
}

fn map_transport_error(error: TransportError) -> DescriptionError {
    match error {
        TransportError::Status(code) => DescriptionError::Request(format!("HTTP status {code}")),
        TransportError::Other(_) => DescriptionError::Unavailable,
    }
}

/// Structured German photo-analysis prompt aligned with `photo_desc`.
pub fn build_analysis_prompt() -> &'static str {
    "Beschreibe dieses Foto präzise und sachlich auf Deutsch.\n\
Erkenne dabei Personen, Tiere, Ort/Umgebung, Sehenswürdigkeiten, Architektur, Vegetation, Wetter, Tageszeit und sichtbare Texte.\n\
Antworte AUSSCHLIESSLICH als valides JSON-Objekt mit dem Feld \"description\":\n\
{\n\
  \"description\": \"Detaillierte Beschreibung des Fotos in 1-3 Sätzen\"\n\
}"
}

fn encode_downscaled_jpeg(
    image: &ImageData,
    max_dimension: u32,
) -> Result<Vec<u8>, DescriptionError> {
    let rgb = RgbImage::from_raw(image.width(), image.height(), image.as_rgb().to_vec())
        .ok_or_else(|| DescriptionError::Request("invalid working image".to_owned()))?;
    let (w, h) = (rgb.width(), rgb.height());
    let longest = w.max(h);
    let resized = if longest > max_dimension && max_dimension > 0 {
        let scale = f64::from(max_dimension) / f64::from(longest);
        let new_w = ((f64::from(w) * scale).round() as u32).max(1);
        let new_h = ((f64::from(h) * scale).round() as u32).max(1);
        image::imageops::resize(&rgb, new_w, new_h, FilterType::Lanczos3)
    } else {
        rgb
    };
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&resized)
        .map_err(|_| DescriptionError::Request("cannot encode JPEG for VLM".to_owned()))?;
    Ok(out)
}

/// Pure-Rust RFC 4648 standard Base64 encoder (no external dependency).
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map_or(0, u32::from);
        let b2 = chunk.get(2).copied().map_or(0, u32::from);
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((triple >> 18) & 0x3F) as usize]));
        out.push(char::from(TABLE[((triple >> 12) & 0x3F) as usize]));
        if chunk.len() > 1 {
            out.push(char::from(TABLE[((triple >> 6) & 0x3F) as usize]));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(TABLE[(triple & 0x3F) as usize]));
        } else {
            out.push('=');
        }
    }
    out
}

fn select_omlx_model(body: &str) -> Result<String, DescriptionError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(DescriptionError::Response(
            "model list is too long".to_owned(),
        ));
    }
    let value: Value = serde_json::from_str(body)
        .map_err(|_| DescriptionError::Response("invalid model list JSON".to_owned()))?;
    let models: Vec<String> = value
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("id").and_then(Value::as_str))
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect();
    if models.is_empty() {
        return Err(DescriptionError::NoModel);
    }
    for hint in VISION_MODEL_HINTS {
        if let Some(found) = models
            .iter()
            .find(|id| id.to_ascii_lowercase().contains(hint))
        {
            return Ok(found.clone());
        }
    }
    Ok(models[0].clone())
}

fn select_ollama_model(body: &str) -> Result<String, DescriptionError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(DescriptionError::Response(
            "model list is too long".to_owned(),
        ));
    }
    let value: Value = serde_json::from_str(body)
        .map_err(|_| DescriptionError::Response("invalid Ollama tags JSON".to_owned()))?;
    let items = value
        .get("models")
        .and_then(Value::as_array)
        .ok_or(DescriptionError::NoModel)?;

    let mut vision_by_cap: Vec<String> = Vec::new();
    let mut all_names: Vec<String> = Vec::new();
    for item in items {
        let Some(name) = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| !n.is_empty())
        else {
            continue;
        };
        let has_vision_cap = item
            .get("capabilities")
            .and_then(Value::as_array)
            .is_some_and(|caps| {
                caps.iter()
                    .any(|c| c.as_str().is_some_and(|s| s.eq_ignore_ascii_case("vision")))
            });
        if has_vision_cap {
            vision_by_cap.push(name.to_owned());
        }
        all_names.push(name.to_owned());
    }

    for hint in VISION_MODEL_HINTS {
        if let Some(found) = vision_by_cap
            .iter()
            .find(|id| id.to_ascii_lowercase().contains(hint))
        {
            return Ok(found.clone());
        }
    }
    if let Some(first_cap) = vision_by_cap.first() {
        return Ok(first_cap.clone());
    }
    for hint in VISION_MODEL_HINTS {
        if let Some(found) = all_names
            .iter()
            .find(|id| id.to_ascii_lowercase().contains(hint))
        {
            return Ok(found.clone());
        }
    }
    Err(DescriptionError::NoModel)
}

fn parse_omlx_response(body: &str) -> Result<String, DescriptionError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(DescriptionError::Response(
            "response is too long".to_owned(),
        ));
    }
    let value: Value = serde_json::from_str(body)
        .map_err(|_| DescriptionError::Response("invalid JSON response".to_owned()))?;
    let content = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|msg| msg.get("content"))
        .and_then(extract_message_content)
        .ok_or_else(|| {
            DescriptionError::Response("missing choices[0].message.content".to_owned())
        })?;
    extract_description_from_vlm_text(&content)
}

fn extract_message_content(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => {
            let texts: Vec<&str> = parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect();
            if texts.is_empty() {
                None
            } else {
                Some(texts.join(" "))
            }
        }
        _ => None,
    }
}

fn parse_ollama_response(body: &str) -> Result<String, DescriptionError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(DescriptionError::Response(
            "response is too long".to_owned(),
        ));
    }
    let value: Value = serde_json::from_str(body)
        .map_err(|_| DescriptionError::Response("invalid JSON response".to_owned()))?;
    if value.get("error").is_some() {
        return Err(DescriptionError::Response(
            "Ollama returned an error".to_owned(),
        ));
    }
    let raw = value
        .get("response")
        .and_then(Value::as_str)
        .ok_or_else(|| DescriptionError::Response("missing response field".to_owned()))?;
    extract_description_from_vlm_text(raw)
}

/// Extracts `description` from structured JSON (stripping optional Markdown fences) or falls back
/// to cleaned plain text.
pub fn extract_description_from_vlm_text(raw: &str) -> Result<String, DescriptionError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DescriptionError::Response("empty response".to_owned()));
    }
    let cleaned = strip_code_fences(trimmed);
    if let Ok(parsed) = serde_json::from_str::<Value>(cleaned) {
        if let Some(desc_val) = parsed.get("description") {
            let text = flatten_value_strings(desc_val).join(" ");
            let text = text.trim();
            if !text.is_empty() {
                return Ok(text.to_owned());
            }
            return Err(DescriptionError::Response(
                "description field is empty".to_owned(),
            ));
        }
        return Err(DescriptionError::Response(
            "JSON response has no description field".to_owned(),
        ));
    }
    Ok(cleaned.to_owned())
}

fn strip_code_fences(text: &str) -> &str {
    let stripped = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```JSON"))
        .or_else(|| text.strip_prefix("```"))
        .unwrap_or(text);
    stripped.strip_suffix("```").unwrap_or(stripped).trim()
}

fn flatten_value_strings(value: &Value) -> Vec<String> {
    match value {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                Vec::new()
            } else {
                vec![t.to_owned()]
            }
        }
        Value::Array(arr) => arr.iter().flat_map(flatten_value_strings).collect(),
        _ => Vec::new(),
    }
}

fn sanitize_description(text: &str) -> Option<String> {
    let collapsed: String = text
        .chars()
        .map(|ch| {
            if ch == '\n' || ch == '\r' || ch == '\t' {
                ' '
            } else {
                ch
            }
        })
        .filter(|ch| !ch.is_control())
        .collect();
    let trimmed = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(MAX_DESCRIPTION_CHARS).collect();
    Some(truncated)
}
