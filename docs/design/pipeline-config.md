---
feature: pipeline-config
status: draft
archive-after:
touches:
  - src/**
  - tests/**
  - flagged_thumbs.toml.example
---

# Tech Spec — Konfigurierbare Modelle, Schlagwörter, Wetter und Schwärzung (`pipeline-config`)

Setzt das PRD [`docs/prd/pipeline-config.md`](../prd/pipeline-config.md) um und ergänzt die Tech Specs [`core-pipeline`](core-pipeline.md), [`privacy-redaction`](privacy-redaction.md), [`photo-insights`](photo-insights.md) und [`online-services`](online-services.md). Es gilt [ADR 0013](../adr/0013-pipeline-stage-configuration.md). „AC“ ohne Zusatz meint die Kriterien dieses Features.

## Architektur

| Pfad | Aufgabe |
| :--- | :--- |
| `src/model/settings.rs` | `ModelsConfig`, `AiTaggingConfig`, `WeatherConfig`, `PrivacyRedactConfig`, `RedactionStyle` im reinen Datenmodell `Settings` |
| `src/config.rs` | Parsing und Validierung von `[models]`, `[ai_tagging]`, `[weather]`, `[privacy_redact]` in `flagged_thumbs.toml` |
| `src/cli.rs` | CLI-Overrides (`--tag-model`, `--weather`, `--no-redact`) mit geladenen Konfigurationswerten zusammenführen |
| `src/pipeline/tag_model.rs` | CLIP-Pfadauflösung: `--tag-model` → `[models].tag_model` → `[models].dir/clip-vit-b32-vision-int8.onnx` → neben dem Binary |
| `src/pipeline/run.rs` | Lädt `LazyFaceFinder`/`LazyTextReader` mit `settings.models`, überspringt CLIP-Laden bei `!settings.ai_tagging.enabled` |
| `src/stages/vision/mod.rs` | `LazyFaceFinder::from_config(&ModelsConfig)` und `LazyTextReader::from_config(&ModelsConfig)` mit Größen- und SHA-256-Prüfung externer Dateien |
| `src/stages/vision/yunet.rs` | `YuNetDetector::from_bytes(Vec<u8>)` neben `YuNetDetector::new()` |
| `src/stages/vision/paddle.rs` | `PaddleOcrEngine::from_parts(Vec<u8>, Vec<u8>, String)` neben `PaddleOcrEngine::new()` |
| `src/stages/ai_tagging.rs` | Nutzt `settings.ai_tagging` (`enabled`, `min_confidence`, `max_tags`) |
| `src/stages/privacy_redact.rs` | Implementiert `RedactionStyle::Blur` (`image::imageops::blur`), `RedactionStyle::Pixelate` (`block_size`) und `RedactionStyle::Blackout`, plus `redact_faces` / `redact_plates` |
| `flagged_thumbs.toml.example` | Beispielkonfiguration um `[models]`, `[ai_tagging]`, `[weather]` und `[privacy_redact]` erweitern |

## Datenmodell (`src/model/settings.rs`)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RedactionStyle {
    #[default]
    Blur,
    Pixelate,
    Blackout,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelsConfig {
    pub dir: Option<PathBuf>,
    pub tag_model: Option<PathBuf>,
    pub face_model: Option<PathBuf>,
    pub ocr_det_model: Option<PathBuf>,
    pub ocr_rec_model: Option<PathBuf>,
    pub ocr_rec_config: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiTaggingConfig {
    pub enabled: bool,          // default: true
    pub min_confidence_bp: u16, // Basis-Punkte 0..=10_000 (default: 1000 => 0.10)
    pub max_tags: usize,        // 1..=20 (default: 5)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WeatherConfig {
    pub enabled: bool,          // default: false
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyRedactConfig {
    pub enabled: bool,          // default: true
    pub style: RedactionStyle,  // default: Blur
    pub block_size: u32,        // 2..=128 (default: 16)
    pub blur_sigma_tenths: u16, // 10..=1000 => 1.0..=100.0 (default: 240 => 24.0)
    pub redact_faces: bool,     // default: true
    pub redact_plates: bool,    // default: true
}
```

Ganzzahlige Speicherung (`min_confidence_bp`, `blur_sigma_tenths`) erhält `Eq` auf `Settings` und stellt deterministische Vergleiche sicher.

- `Settings.no_redact`: bleibt erhalten; `Cli::build_settings` setzt `no_redact = self.no_redact || !loaded.privacy_redact.enabled` (und synchronisiert `privacy_redact.enabled = !no_redact`).
- `Settings.weather`: `Cli::build_settings` setzt `weather = self.weather || loaded.weather.enabled` (und synchronisiert `weather_config.enabled = weather`).
- `Settings.tag_model`: `self.tag_model.clone().or_else(|| loaded.models.tag_model.clone())`.

## Externe Modell-Prüfung (`src/stages/vision/`)

Feste SHA-256-Prüfsummen aus ADR 0007 (als Konstanten neben den eingebetteten Bytes):

- `face_detection_yunet_2023mar.onnx`: `8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4`
- `PP-OCRv5_mobile_det.onnx`: `a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d`
- `latin_PP-OCRv5_mobile_rec.onnx`: `7888113072263cb471b93f66dd5e2ad70548dc526fa1ace760d0d973dd121498`
- `latin_PP-OCRv5_mobile_rec.yml`: `0bbe984570f597af3638e50bdf2e8276f3ab26a61966096538b3b0d1849f5c84`

Auflösungslogik je Modell:
1. Expliziter Einzelpfad (`models.face_model` usw.) gesetzt → Datei muss existieren, reguläre Datei sein, erwartete Größe & SHA-256 haben; sonst `VisionError::Unavailable(...)` (kein stiller Rückfall auf das eingebettete Modell, damit ein defekter konfigurierter Pfad sichtbar bleibt!).
2. Kein Einzelpfad, aber `models.dir` gesetzt → wenn `dir.join(<Standardname>)` existiert, diese Datei prüfen & laden (bei falscher SHA-256 ebenfalls `VisionError::Unavailable`); existiert sie dort nicht, eingebettete Bytes nutzen.
3. Weder Einzelpfad noch `models.dir` → eingebettete Bytes nutzen.

Für CLIP (`tag_model.rs`):
1. `--tag-model` (CLI)
2. `[models].tag_model`
3. `[models].dir/clip-vit-b32-vision-int8.onnx`
4. `<Binary-Ordner>/clip-vit-b32-vision-int8.onnx`

## Schwärzungsstile (`src/stages/privacy_redact.rs`)

Für jede zu schwärzende Region (Gesichter wenn `redact_faces`, Kennzeichen wenn `redact_plates`) wird wie bisher der 15-%-Rand an der kürzeren Seite addiert und auf die Bildgrenzen geklemmt (`(x0, y0, x1, y1)`).

- **`RedactionStyle::Blur`** (Vorgabe):
  - Kopiert genau das Rechteck `(x0, y0)..(x1, y1)` in ein `image::RgbImage`, wendet `image::imageops::blur(&sub, blur_sigma)` an und schreibt nur dieses Rechteck in `image.as_rgb_mut()` zurück. Pixel außerhalb bleiben bytegleich.
- **`RedactionStyle::Pixelate`**:
  - Nutzt `block = settings.privacy_redact.block_size.max(1)` (Vorgabe `16`) und mittelt jeden `block × block`-Ausschnitt innerhalb `(x0, y0)..(x1, y1)` wie in `wasm_geo-host`.
- **`RedactionStyle::Blackout`**:
  - Setzt alle RGB-Bytes innerhalb `(x0, y0)..(x1, y1)` auf `0`.

Hinweis zu `unavailable_reason`:
- Ist `redact_faces == false`, blockiert ein `faces_status == Undetermined` die Schwärzung nicht; entsprechend bei `redact_plates == false`. Sind beide `true` (Vorgabe), bleibt das strenge Verhalten unverändert.

## Beispiel-TOML (`flagged_thumbs.toml.example`)

```toml
[models]
# Optionales Verzeichnis für Modelldateien (CLIP, optional YuNet / PP-OCRv5).
dir = ""
# Optionaler Einzelpfad zu clip-vit-b32-vision-int8.onnx (überschreibbar per --tag-model).
tag_model = ""
# Optionale Einzelpfade für Gesichts- und Texterkennung (leer = eingebettete Modelle).
face_model = ""
ocr_det_model = ""
ocr_rec_model = ""
ocr_rec_config = ""

[ai_tagging]
enabled = true
min_confidence = 0.10
max_tags = 5

[weather]
# Open-Meteo (nur für nicht kommerzielle Nutzung; überschreibbar per --weather / --offline).
enabled = false

[privacy_redact]
enabled = true
# Stil: "blur" (Vorgabe), "pixelate" oder "blackout"
style = "blur"
# Blockgröße in Pixeln für style = "pixelate" (2 bis 128)
block_size = 16
# Weichzeichnungsstärke für style = "blur" (1.0 bis 100.0)
blur_sigma = 24.0
redact_faces = true
redact_plates = true
```

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `config`, `cli`, `pipeline::tag_model` | `pipeline_config_test::models_dir_and_cli_tag_model_precedence` |
| AC-2 | `stages::vision` | `pipeline_config_test::external_detection_models_verified_with_embedded_fallback` |
| AC-3 | `stages::vision`, `stages::privacy_redact` | `pipeline_config_test::bad_external_detection_model_blocks_thumbnails` |
| AC-4 | `config`, `stages::ai_tagging` | `pipeline_config_test::ai_tagging_thresholds_and_validation` |
| AC-5 | `pipeline::run`, `stages::ai_tagging` | `pipeline_config_test::ai_tagging_disabled_skips_model_load` |
| AC-6 | `config`, `cli`, `pipeline::run` | `pipeline_config_test::weather_enabled_in_config_and_cli_precedence` |
| AC-7 | `stages::privacy_redact` | `pipeline_config_test::default_blur_redacts_region_and_keeps_outside` |
| AC-8 | `config`, `stages::privacy_redact` | `pipeline_config_test::pixelate_blackout_and_invalid_redaction_settings` |
| AC-9 | `config`, `cli`, `stages::privacy_redact` | `pipeline_config_test::redaction_enable_and_face_plate_toggles` |
| AC-10 | `model::record`, `pipeline::order`, `flagged_thumbs.toml.example` | `pipeline_config_test::example_config_parses_and_schema_order_unchanged` |

Bestehende Tests in `tests/redaction_test.rs` (`regions_pixelated_rest_unchanged`, `few_blocks_for_any_size`) werden an den neuen Standardstil `blur` bzw. die explizite Auswahl von `style = Pixelate` angepasst.
