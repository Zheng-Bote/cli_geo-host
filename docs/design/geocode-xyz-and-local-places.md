---
feature: geocode-xyz-and-local-places
status: draft
archive-after:
touches:
  - src/pipeline/geocode_xyz.rs
  - src/pipeline/geocoder.rs
  - src/pipeline/state.rs
  - src/pipeline/run.rs
  - src/pipeline/mod.rs
  - src/stages/ports.rs
  - src/stages/reversegeo.rs
  - src/model/mod.rs
  - src/model/settings.rs
  - src/config.rs
  - src/cli.rs
  - tests/geocode_xyz_test.rs
  - tests/config_test.rs
  - flagged_thumbs.toml.example
  - NOTICE
---

# Tech Spec — Optionaler `geocode.xyz`-Dienst und lokale Ortsnamen bei Nominatim (`geocode-xyz-and-local-places`)

Setzt [`docs/prd/geocode-xyz-and-local-places.md`](../prd/geocode-xyz-and-local-places.md) um. Es gilt [ADR 0021](../adr/0021-geocode-xyz-and-local-places.md).

## Architektur & geänderte Module

| Pfad | Aufgabe |
| :--- | :--- |
| `src/model/settings.rs`, `src/model/mod.rs` | `GeocodeXyzConfig`, `GeocodeXyzRole` (`Fallback`, `Primary`), `DEFAULT_GEOCODE_XYZ_*`; `NominatimConfig.fetch_local_names: bool` (Vorgabe `false`) |
| `src/config.rs`, `src/cli.rs` | `[geocode_xyz]`-Parsing & Validierung (`https://`, `delay_seconds >= 1.0` für `geocode.xyz`, `daily_limit`, `role`, Env `FLAGGED_THUMBS_GEOCODE_XYZ_KEY`); `[nominatim].fetch_local_names` |
| `src/stages/ports.rs`, `src/stages/reversegeo.rs` | Optionale `source`/`attribution`/`license`-Felder in `ServicePlace`, von `ReverseGeo` übernommen (Vorgabe weiterhin OpenStreetMap) |
| `src/pipeline/state.rs` | Optionale `source`/`attribution`/`license`-Felder in `CachedPlaceData` (`#[serde(default)]`, `schema_version = 1` abwärtskompatibel) |
| `src/pipeline/geocode_xyz.rs` | `GeocodeXyzClient` (`PlaceService` + `TimezoneService` über gemeinsamen `ServiceStateStore` mit `moreinfo=1`, `UK` → `GB`, Fehler `006`/`008`), `FallbackPlaceService`, `FallbackTimezoneService` |
| `src/pipeline/geocoder.rs` | Zero-Cost-Local-Namen für englischsprachige Länder (`countryflag::lookup_country`), opt-in Zweitabfrage `accept-language=<lang>` bei `fetch_local_names = true` |
| `src/pipeline/run.rs`, `src/pipeline/mod.rs` | Verdrahtung von `GeocodeXyzClient` als `fallback` oder `primary` für Orte und Zeitzonen; Wiederverwendung früherer `geocode_xyz`-Orte aus `web/*.json` |

`SCHEMA_VERSION` (`1`), `STAGE_ORDER` und Schichtenabhängigkeiten bleiben unverändert.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `config` (`[geocode_xyz]`, `ENV_GEOCODE_XYZ_KEY`) | `geocode_xyz_test::config_validation_env_override_and_no_key_leak` |
| AC-2 | `pipeline::geocode_xyz::GeocodeXyzClient` | `geocode_xyz_test::moreinfo_caches_place_and_timezone_and_handles_errors` |
| AC-3 | `pipeline::geocode_xyz` (`Fallback*`), `pipeline::run`, `stages::reversegeo` | `geocode_xyz_test::fallback_and_primary_roles_respect_gazetteer_and_offline` |
| AC-4 | `pipeline::geocoder` (`fetch_local_names`, `countryflag::lookup_country`) | `geocode_xyz_test::nominatim_fills_english_and_optional_non_english_local_names` |
| AC-5 | `model`, `state`, `NOTICE`, `flagged_thumbs.toml.example` | `geocode_xyz_test::schema_v1_backward_compat_and_docs_complete` |
