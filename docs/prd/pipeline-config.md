---
feature: pipeline-config
status: draft
archive-after:
touches:
  - src/**
  - tests/**
  - flagged_thumbs.toml.example
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — Konfigurierbare Modelle, Schlagwörter, Wetter und Schwärzung (`pipeline-config`)

## Problem

Die TOML-Konfigurationsdatei (`flagged_thumbs.toml`) deckt bisher nur Nominatim, Zeitzonendienst und Cache ab. Modellpfade, `ai-tagging`, `weather-enrich` und der Stil der Schwärzung (`privacy-redact`) lassen sich nicht über die Konfigurationsdatei steuern. Insbesondere soll die Schwärzung künftig standardmäßig weichzeichnen (`blur`), und `block_size` (Vorgabe `16`), `blur_sigma`, Modellpfade sowie `weather`/`ai-tagging` sollen zentral in der TOML-Datei konfigurierbar sein.

## Ziel

`flagged_thumbs.toml` steuert zusätzlich:

- `[models]`: optionales Modellverzeichnis und optionale Einzelpfade für CLIP, YuNet und PP-OCRv5 (Fallback auf eingebettete Modelle bzw. CLIP neben dem Programm),
- `[ai_tagging]`: Aktivierung, Mindestwahrscheinlichkeit und Höchstzahl der Schlagwörter,
- `[weather]`: Aktivierung (`enabled = true | false`, Vorgabe `false`),
- `[privacy_redact]`: Aktivierung, Stil (`blur`, `pixelate`, `blackout`; Vorgabe `blur`), `block_size` (Vorgabe `16`), `blur_sigma` (Vorgabe `24.0`), `redact_faces` und `redact_plates`.

Kommandozeilenoptionen (`--tag-model`, `--weather`, `--no-redact`, `--offline`) überschreiben weiterhin die entsprechenden Werte aus der Konfigurationsdatei.

## Nutzer

- Personen, die alle Erkennungsmodelle in einem eigenen Ordner ablegen möchten.
- Personen, die Wetterabfrage, Schlagwörter und Schwärzungsstil dauerhaft in `flagged_thumbs.toml` festlegen statt bei jedem Aufruf Flags mitzugeben.

## Umfang

### `[models]`

| Schlüssel | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `dir` | leer | optionaler Basisordner für Modelldateien |
| `tag_model` | leer | Pfad zu `clip-vit-b32-vision-int8.onnx` (überschreibbar per `--tag-model`) |
| `face_model` | leer | optionaler externer Pfad zu `face_detection_yunet_2023mar.onnx` |
| `ocr_det_model` | leer | optionaler externer Pfad zu `PP-OCRv5_mobile_det.onnx` |
| `ocr_rec_model` | leer | optionaler externer Pfad zu `latin_PP-OCRv5_mobile_rec.onnx` |
| `ocr_rec_config` | leer | optionaler externer Pfad zu `latin_PP-OCRv5_mobile_rec.yml` |

Ohne Angabe (und wenn in `dir` keine passende Datei liegt) nutzen YuNet und PP-OCRv5 weiter die eingebetteten Modelle aus ADR 0007 und CLIP den Pfad neben dem Programm. Externe Dateien werden vor dem Laden gegen Größe und SHA-256 (ADR 0007 / ADR 0008) geprüft.

### `[ai_tagging]`

| Schlüssel | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `enabled` | `true` | schaltet die Schlagwörter ein oder aus |
| `min_confidence` | `0.10` | Mindestwahrscheinlichkeit (`0.0..=1.0`) |
| `max_tags` | `5` | Höchstzahl an Schlagwörtern (`1..=20`) |

### `[weather]`

| Schlüssel | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `enabled` | `false` | aktiviert Open-Meteo (wie `--weather`; `--offline` hat Vorrang) |

### `[privacy_redact]`

| Schlüssel | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `enabled` | `true` | aktiviert die Schwärzung (`--no-redact` überschreibt auf `false`) |
| `style` | `"blur"` | `"blur"`, `"pixelate"` oder `"blackout"` |
| `block_size` | `16` | Blockgröße in Pixeln für `"pixelate"` (`2..=128`) |
| `blur_sigma` | `24.0` | Weichzeichnungsstärke für `"blur"` (`1.0..=100.0`) |
| `redact_faces` | `true` | erkannte Gesichter schwärzen |
| `redact_plates` | `true` | erkannte Kennzeichen schwärzen |

## Nicht-Ziele

- Schreiben von Metadaten in Originaldateien (eigenes Feature `metadata-writeback`).
- Generieren fehlender Bildbeschreibungen per Ollama/oMLX (eigenes Feature `photo-description`).
- Neue ONNX-Modelle oder andere Modellarchitekturen ohne eigenes ADR.
- Auslieferung des 89-MB-CLIP-Modells im Git-Repository.

## Akzeptanzkriterien

### Modelle (`[models]`)

- **AC-1** `[models].dir` und `[models].tag_model` steuern den Pfad des CLIP-Modells; `--tag-model` auf der Kommandozeile hat Vorrang vor der Konfigurationsdatei.
- **AC-2** Ohne Konfigurationsangabe (oder wenn in `[models].dir` keine entsprechende Datei liegt) nutzen YuNet und PP-OCRv5 die eingebetteten Modelle; sind externe Dateien über `[models]` angegeben, werden Größe und SHA-256 geprüft.
- **AC-3** Eine fehlende oder manipulierte externe Datei für YuNet oder PP-OCRv5 führt zu fehlgeschlagener Erkennung ohne Rückfall auf ungeschwärzte Thumbnails (Verfassung _Security_ 4).

### Schlagwörter (`[ai_tagging]`)

- **AC-4** `[ai_tagging].min_confidence` und `[ai_tagging].max_tags` steuern Auswahl und Anzahl der Schlagwörter; ungültige Bereiche führen zu Exit-Code `2`.
- **AC-5** Mit `[ai_tagging].enabled = false` wird das CLIP-Modell nicht geladen, es gibt keinen Hinweis auf ein fehlendes Modell, und `tags` meldet `undetermined` mit Warnung `ai_tagging_disabled`.

### Wetter (`[weather]`)

- **AC-6** `[weather].enabled = true` aktiviert `weather-enrich` analog zu `--weather` (Vorgabe `false`); `--weather` überschreibt `enabled = false`, und `--offline` hat Vorrang vor beiden.

### Schwärzung (`[privacy_redact]`)

- **AC-7** Die Vorgabe für `privacy-redact` ist `style = "blur"` (`blur_sigma = 24.0`, `block_size = 16`, `enabled = true`): Erkannte Gesichter und Kennzeichen werden samt 15-%-Rand weichgezeichnet, Pixel außerhalb bleiben unverändert.
- **AC-8** `style = "pixelate"` nutzt `block_size` (Vorgabe `16`, gültig `2..=128`) und `style = "blackout"` schwärzt die Fläche vollständig auf Schwarz (`#000000`); ungültige Werte für `style`, `block_size` oder `blur_sigma` führen zu Exit-Code `2`.
- **AC-9** `[privacy_redact].enabled = false` verhält sich wie `--no-redact` (`redaction.status: "disabled"`); `--no-redact` überschreibt `enabled = true`. `redact_faces` und `redact_plates` steuern getrennt, welche Regionstypen geschwärzt werden.

### Kompatibilität

- **AC-10** Das JSON behält Schemaversion `1`, `STAGE_ORDER` bleibt unverändert, und `flagged_thumbs.toml.example` dokumentiert alle neuen Abschnitte und Vorgaben.

## Entscheidungen zur Umsetzung

Vor der Umsetzung ist [ADR 0013](../adr/0013-pipeline-stage-configuration.md) zu entscheiden (`status: accepted`).
