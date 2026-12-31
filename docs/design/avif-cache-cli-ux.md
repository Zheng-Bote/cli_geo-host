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
---

# Tech Spec — AVIF-Writeback, persistenter Open-Meteo-Cache und CLI-UX (`avif-cache-cli-ux`)

Setzt [`docs/prd/avif-cache-cli-ux.md`](../prd/avif-cache-cli-ux.md) um. Es gilt [ADR 0020](../adr/0020-avif-weather-cache-cli-ux.md).

## Architektur & geänderte Module

| Pfad | Aufgabe |
| :--- | :--- |
| `src/stages/metadata.rs` | `scan_isobmff_xmp` (umbenannt aus `scan_heif_xmp`) für HEIF/HEIC und AVIF |
| `src/pipeline/writeback.rs` | `inject_isobmff` für `ImageFormat::Heic \| ImageFormat::Avif`, zusätzlich `would_apply(doc)` für schreibfreie `--dry-run`-Prüfung |
| `src/pipeline/state.rs` | `CachedWeatherHour`/`CachedWeatherDay` in `StateFile.weather` (`#[serde(default)]`, `schema_version = 1`), `get_weather_day`/`put_weather_day` |
| `src/pipeline/weather.rs` | `OpenMeteo::with_config(config, transport, clock, store, today)` mit persistentem Cache (`<lat:.2>,<lon:.2>:<YYYY-MM-DD>`) und Tageszähler `open_meteo` |
| `src/model/settings.rs`, `src/config.rs` | `WeatherConfig` um `daily_limit` (Vorgabe `2000`) und `delay_ms` (Vorgabe `200`, mind. `200` ms) erweitert; `Settings` um `dry_run`, `skip_existing`, `progress` |
| `src/cli.rs`, `src/main.rs`, `src/pipeline/run.rs`, `src/pipeline/mod.rs` | CLI-Flags `--dry-run`, `--skip-existing`, `--progress`; `run_with_progress` für `[done/total]`-Fortschritt auf `stderr` ohne Änderung bestehender `run`/`run_with`-Signaturen |

`SCHEMA_VERSION` (`1`), `STAGE_ORDER` und die Schichtenabhängigkeiten bleiben unverändert.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `stages::metadata::scan_isobmff_xmp`, `pipeline::writeback::inject_isobmff` | `writeback_test::avif_writes_xmp_and_exif_copyright_losslessly_and_reads_back` |
| AC-2 | `pipeline::state`, `pipeline::weather::OpenMeteo::with_config`, `config` | `weather_test::persistent_weather_cache_and_daily_quota_across_runs`, `config_test::weather_limits_and_delay_validation` |
| AC-3 | `pipeline::run` (`settings.dry_run`), `pipeline::writeback::would_apply` | `cli_test::dry_run_writes_nothing_to_web_cache_or_original` |
| AC-4 | `pipeline::run` (`settings.skip_existing`) | `cli_test::skip_existing_skips_up_to_date_and_reprocesses_stale_or_missing_thumbs` |
| AC-5 | `cli`, `main`, `pipeline::run_with_progress` | `cli_test::progress_prints_counter_to_stderr_and_summary_to_stdout` |
