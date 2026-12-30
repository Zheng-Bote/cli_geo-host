---
feature: photo-description
status: draft
archive-after:
touches:
  - constitution.md
  - src/**
  - tests/**
  - flagged_thumbs.toml.example
---

# Tech Spec — Generierung fehlender Bildbeschreibungen per oMLX und Ollama (`photo-description`)

Setzt das PRD [`docs/prd/photo-description.md`](../prd/photo-description.md) um. Es gilt [ADR 0015](../adr/0015-local-vlm-photo-description.md). „AC“ ohne Zusatz meint die Kriterien dieses Features.

## Architektur

| Pfad | Aufgabe |
| :--- | :--- |
| `src/model/settings.rs` | `DescriptionBackend` (`Auto`, `Omlx`, `Ollama`), `DescriptionConfig` und `WritebackConfig.description` (Default `true`) |
| `src/model/record.rs` | `DescriptionRecord` (`status`, `text`, `source`, `model`) als optionales additives Feld in `PhotoRecord` (Schemaversion bleibt `1`) |
| `src/model/document.rs` | Speichert `description: DescriptionRecord` und `existing_description: Option<String>` |
| `src/config.rs` | Parsing & Validierung von `[description]` und `[writeback].description`, Loopback-HTTP-Regel (`validate_vlm_url`), `FLAGGED_THUMBS_DESCRIPTION_API_KEY` |
| `src/cli.rs` | Option `--describe` (überschreibt `[description].enabled = false`) |
| `src/stages/metadata.rs` | Liest vorhandene Beschreibung aus EXIF `ImageDescription`, IPTC `Caption-Abstract` oder XMP `dc:description` (bereinigt über `Cleanup`) |
| `src/stages/ports.rs` | Trait `DescriptionService` (`describe(&self, image: &ImageData) -> Result<GeneratedDescription, DescriptionError>`) |
| `src/pipeline/http.rs` | `VlmTransport` (`get_json` + `post_json` mit optionalem `Authorization: Bearer` und konfigurierbarem Timeout, Loopback-HTTP oder HTTPS) |
| `src/pipeline/description.rs` | `VlmDescriptionClient` (oMLX `/v1/models` + `/v1/chat/completions`, Ollama `/api/tags` + `/api/generate`), Pure-Rust Base64-Encoder, Bildskalierung (`max_dimension`, Lanczos3), `photo_desc`-Prompt & resilienter JSON-Parser |
| `src/pipeline/writeback.rs` | Befüllt `MetadataPatch.description` aus einer generierten Beschreibung, wenn `writeback.description == true` |
| `src/pipeline/run.rs` | Führt `DescriptionService` nur aus, wenn `doc.description()` noch nicht aus Metadaten stammt, Dienst aktiv und `!settings.offline`, geschützt über `ModelSlots` und vor `PrivacyRedact` |

`STAGE_ORDER` bleibt unverändert (alle 12 Stufen).

## Datenmodell (`src/model/settings.rs` & `src/model/record.rs`)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DescriptionBackend {
    #[default]
    Auto,
    Omlx,
    Ollama,
}

impl DescriptionBackend {
    /// Resolves `Auto` to `Omlx` on macOS and `Ollama` on all other platforms.
    pub const fn resolve(self) -> ResolvedDescriptionBackend {
        match self {
            Self::Omlx => ResolvedDescriptionBackend::Omlx,
            Self::Ollama => ResolvedDescriptionBackend::Ollama,
            Self::Auto => {
                if cfg!(target_os = "macos") {
                    ResolvedDescriptionBackend::Omlx
                } else {
                    ResolvedDescriptionBackend::Ollama
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescriptionConfig {
    pub enabled: bool,          // default: false
    pub backend: DescriptionBackend, // default: Auto
    pub url: Option<String>,    // None => backend default
    pub model: Option<String>,  // None => auto-discover via /v1/models or /api/tags
    pub api_key: Option<String>,
    pub max_dimension: u32,     // 256..=2048, default: 1280
    pub timeout_seconds: u64,   // 5..=600, default: 120
}
```

In `PhotoRecord`:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescriptionRecord {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}
```

- `PhotoRecord.description`: `#[serde(skip_serializing_if = "Option::is_none")]` oder stets vorhanden als `DescriptionRecord` (mit `#[serde(default)]` beim Deserialisieren alter JSON-Dateien, sodass `read_previous` und `duplicates` alte Version-1-Dateien problemlos lesen!).

## Protokoll-Details (`src/pipeline/description.rs`)

### Bildaufbereitung

1. Nimmt `image: &ImageData` (aufrechtes Arbeitsbild, reine RGB-Bytes — keine Metadaten, kein Dateiname).
2. Ist `width.max(height) > max_dimension`: skaliert proportional mit `image::imageops::FilterType::Lanczos3` herunter (wie in `photo_desc`).
3. Kodiert als JPEG (Qualität 85) im Speicher und kodiert die Bytes mit reinem Rust Base64 (RFC 4648).

### Prompt & Antwort-Parsing (nach `photo_desc`)

- Verwendet denselben strukturierten deutschen Prompt wie `photo_desc` (`description`, `detected_people`, `detected_animals`, `location`, `landmarks`, `architecture`, `vegetation`, `weather`, `time_of_day`, `detected_text`, `keywords`).
- Beim Parsen der VLM-Antwort:
  1. Entfernt optionale Markdown-Codeblöcke (` ```json ... ``` `).
  2. Versucht JSON zu parsen und das Feld `description` (als String oder Liste von Strings, resilient wie `photo_desc`) zu extrahieren.
  3. Ist die Antwort kein JSON, aber sauberer nicht-leerer Klartext (ohne Fehlermeldungs-Objekt), wird der bereinigte Text (max. 2000 Zeichen) verwendet.
  4. Leere Antworten führen zu `DescriptionError::Response`.

### Modellauswahl (wenn `[description].model` leer ist)

- Bekannte Vision-Familien in Präferenzordnung (angelehnt an `photo_desc`): `qwen3`, `qwen2.5vl`, `qwen2-vl`, `qwen-vl`, `gemma4`, `gemma3`, `llama3.2-vision`, `minicpm-v`, `llava`, `moondream`, `vl`.
- **oMLX (`GET <url>/v1/models`):** liest `data[].id`, bevorzugt bekannte Vision-Familien, fällt sonst auf das erste gelistete Modell zurück (oMLX liefert oft direkt das geladene MLX-VLM).
- **Ollama (`GET <url>/api/tags`):** liest `models[]` (`name` + `capabilities`), bevorzugt Einträge mit `"vision"` in `capabilities` oder bekannten Vision-Familien; ohne passendes Vision-Modell `DescriptionError::NoModel`.
- Das einmal ermittelte Modell wird pro Lauf im `OnceLock` zwischengespeichert, sodass `/v1/models` bzw. `/api/tags` höchstens einmal pro Lauf gefragt wird.

### URL-Validierung (`validate_vlm_url`)

- Keine Whitespace-/Steuerzeichen, keine Zugangsdaten (`@`), kein `?`, kein `#`.
- `https://` für beliebige gültige Hosts zulässig.
- `http://` **nur** zulässig, wenn der Host exakt `127.0.0.1`, `localhost` oder `::1` (`[::1]`) ist; für alle anderen Hosts (z. B. `http://192.168.1.50:11434` oder `http://example.com`) führt `http://` zu Exit-Code `2`.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `config`, `cli`, `model::settings` | `description_test::config_defaults_platform_backend_and_cli_overrides` |
| AC-2 | `config::validate_vlm_url` | `description_test::url_allows_loopback_http_and_requires_https_elsewhere` |
| AC-3 | `stages::metadata`, `pipeline::run` | `description_test::existing_metadata_description_skips_vlm` |
| AC-4 | `pipeline::description` (oMLX) | `description_test::omlx_client_discovers_model_and_parses_chat_completion` |
| AC-5 | `pipeline::description` (Ollama) | `description_test::ollama_client_discovers_vlm_and_parses_resilient_json` |
| AC-6 | `pipeline::writeback`, `pipeline::run` | `description_test::generated_description_writes_back_and_skips_vlm_on_rerun` |
| AC-7 | `pipeline::description`, `pipeline::run` | `description_test::vlm_errors_warn_without_failing_or_leaking_key` |
| AC-8 | `model::record`, `pipeline::order`, `flagged_thumbs.toml.example` | `description_test::schema_v1_stage_order_and_example_config` |

Alle Tests laufen vollständig ohne echten oMLX-/Ollama-Server über ein austauschbares `VlmTransport`-Trait.
