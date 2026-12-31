---
feature: avif-cache-cli-ux
status: draft
archive-after:
touches:
  - src/stages/metadata.rs
  - src/pipeline/writeback.rs
  - src/pipeline/state.rs
  - src/pipeline/weather.rs
  - src/pipeline/run.rs
  - src/pipeline/mod.rs
  - src/model/mod.rs
  - src/model/settings.rs
  - src/config.rs
  - src/cli.rs
  - src/main.rs
  - tests/writeback_test.rs
  - tests/weather_test.rs
  - tests/cli_test.rs
  - tests/config_test.rs
  - tests/pipeline_config_test.rs
  - flagged_thumbs.toml.example
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — AVIF-Writeback, persistenter Open-Meteo-Cache und CLI-UX (`avif-cache-cli-ux`)

## Problem

1. AVIF-Dateien nutzen denselben ISOBMFF-Container wie HEIF/HEIC, werden beim Original-Writeback (`--write-original`) aber noch mit `writeback_unsupported_format` abgewiesen.
2. Open-Meteo-Wetterdaten und Request-Zähler liegen bisher nur im Arbeitsspeicher des laufenden Prozesses statt im persistenten `ServiceStateStore` (`cache.json`).
3. Für große Fotobestände fehlen inkrementelles Überspringen bereits aktueller Ausgaben (`--skip-existing`), ein schreibfreier Trockenlauf (`--dry-run`) und eine Fortschrittsanzeige (`--progress`).

## Ziel

AVIF erhält volle Writeback-Parität mit HEIC/JPEG/PNG/WebP, Open-Meteo nutzt den persistenten Cache und Tageszähler in `cache.json`, und die CLI bietet `--dry-run`, `--skip-existing` und `--progress`.

## Nutzer

- Personen mit gemischten Fotobeständen (inkl. AVIF), die Metadaten verlustfrei zurückschreiben, Open-Meteo-Abfragen über Läufe hinweg cachen und große Ordner inkrementell oder zunächst im Trockenlauf prüfen möchten.

## Umfang

- **AVIF-Writeback:** Freischaltung des ISOBMFF-Writers (`inject_isobmff`) für `ImageFormat::Avif` sowie XMP-Roundtrip-Tests mit pixelgenauer `oxideav_avif`-Prüfung.
- **Persistenter Open-Meteo-Cache:** `weather`-Tabelle und `open_meteo`-Tageszähler im `ServiceStateStore` (`cache.json`, `schema_version = 1` abwärtskompatibel); `[weather].daily_limit` und `[weather].delay_seconds` (mind. `0.2` s).
- **CLI-Optionen:** `--dry-run`, `--skip-existing`, `--progress`.
- **Dokumentation:** `flagged_thumbs.toml.example`, `README.md`, `CHANGELOG.md`.

## Nicht-Ziele

- Neue Cargo-Abhängigkeiten oder Verfassungsänderungen.
- Änderung von `SCHEMA_VERSION` (`1`) oder `STAGE_ORDER`.
- Writeback für TIFF oder BMP.

## Akzeptanzkriterien

- **AC-1** `writeback` schreibt Metadaten (XMP + EXIF `Copyright`) verlustfrei und atomar in AVIF-Dateien zurück; dekodierte AV1-Pixel bleiben bitgenau identisch, `overwrite = false`/`true` verhalten sich konsistent, und ein Folgelauf liest die geschriebenen XMP-Tags über `metadata` wieder ein.
- **AC-2** `OpenMeteo` nutzt den persistenten `ServiceStateStore` (`cache.json`, `schema_version = 1` abwärtskompatibel) für Tagesantworten (`<lat:.2>,<lon:.2>:<YYYY-MM-DD>`) und den UTC-Tageszähler `open_meteo`; `[weather].daily_limit` und `[weather].delay_seconds` (mind. `0.2` s) werden validiert und angewendet.
- **AC-3** `--dry-run` analysiert Fotos ohne jegliche Schreibzugriffe auf `web/`, `cache.json` oder Originale (`--write-original` verändert Originale nicht) und meldet geplante Aktionen auf `stderr`.
- **AC-4** `--skip-existing` überspringt Fotos als `PhotoStatus::Skipped`, wenn eine gültige `web/<name>.json` (`schema_version = 1`, `mtime >= Original`) und alle angeforderten Thumbnails (`--sizes`/`--format`) bereits existieren, und verarbeitet neu, sobald das Original neuer ist oder ein Thumbnail fehlt.
- **AC-5** `--progress` gibt während der Verarbeitung kompakten Fortschritt (`[done/total] ...`) auf `stderr` aus, während `stdout` ausschließlich die Abschluss-Zusammenfassung ausgibt.

## Entscheidungen zur Umsetzung

[ADR 0020](../adr/0020-avif-weather-cache-cli-ux.md) beschreibt die Architekturentscheidungen und ist vor dem Merge zu entscheiden (`status: accepted`).
