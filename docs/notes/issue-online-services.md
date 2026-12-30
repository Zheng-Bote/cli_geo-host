# feat: Konfigurierbare Online-Dienste, persistenter Cache und GPS-Zeitzone

## Intent

`flagged_thumbs` erhält eine optionale TOML-Konfigurationsdatei für Nominatim und einen konfigurierbaren HTTPS-Zeitzonendienst: eigene Kennung/Benutzer, Tages-Rate-Limit, einstellbare Pause zwischen Aufrufen, persistentes Caching mit 4 Nachkommastellen als Abfrage-Rundung (getrennt von `--gps-decimals` im veröffentlichten JSON) sowie automatische Zeitzonenermittlung aus GPS-Koordinaten.

## Feature slug

`online-services`

## Scope

`constitution.md` (nach Freigabe von ADR 0011), `Cargo.toml`, `Cargo.lock`, `deny.toml`, `src/config.rs`, `src/cli.rs`, `src/model/`, `src/pipeline/`, `src/stages/`, `tests/config_test.rs`, `tests/timezone_test.rs`, `flagged_thumbs.toml.example`, `NOTICE`, `README.md`, `CHANGELOG.md`.

## Extension point

Konfiguration in `src/config.rs`, persistenter Dienstzustand in `src/pipeline/state.rs`, neuer Zeitzonendienst hinter dem Trait `TimezoneService` in `src/stages/ports.rs` (analog zu `PlaceService` und `WeatherService`). `STAGE_ORDER` bleibt unverändert.

## Constitution check (`constitution.md`)

- [ ] **Architecture:** Schichtung bleibt strikt gewahrt; für die persistente Cache-/Zustandsdatei außerhalb von `web/` ändert ADR 0011 _Architektur/Layering_ 7.
- [ ] **Security:** Nur HTTPS, `--offline` schaltet alle Netzzugriffe und Cache-Schreibvorgänge ab, keine Zugangsdaten/exakten Koordinaten in `web/` oder der Cache-Datei, atomares Schreiben mit Symlink-Schutz (ADR 0011 ändert _Security_ 2).
- [ ] **No data loss:** Originale bleiben unverändert; `web/` und Zustandsdatei werden atomar geschrieben.
- [ ] **Standards:** `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` und `sdd gate pre-merge` ohne Fehler.
- [ ] **Dependencies:** `toml` 1.2 (MIT oder Apache-2.0, reines Rust) per ADR 0011.
- [ ] **ADR:** ADR 0011 (`docs/adr/0011-config-and-state-storage.md`) und ADR 0012 (`docs/adr/0012-geocoding-and-timezone-services.md`) vor der Umsetzung entschieden.

## Acceptance criteria

- [x] AC-1: `config_test::loads_toml_and_rejects_invalid_or_missing_explicit`
- [x] AC-2: `config_test::cli_flags_override_config_file`
- [x] AC-3: `config_test::service_urls_require_clean_https`
- [x] AC-4: `config_test::nominatim_sends_user_agent_and_email_without_leaking`
- [x] AC-5: `config_test::nominatim_enforces_delay_and_public_minimum`
- [x] AC-6: `config_test::daily_limit_persists_across_runs`
- [x] AC-7: `config_test::query_decimals_defaults_to_four_and_validates_range`
- [x] AC-8: `config_test::published_json_keeps_gps_decimals_separate`
- [x] AC-9: `config_test::persistent_cache_reuses_entries_without_sensitive_data`
- [x] AC-10: `config_test::corrupt_or_symlink_state_and_offline_mode`
- [x] AC-11: `timezone_test::resolves_iana_and_historical_dst_offset`
- [x] AC-12: `timezone_test::exif_offset_and_cli_timezone_take_precedence`
- [x] AC-13: `timezone_test::timezone_service_enforces_delay_limit_cache_and_block`
- [x] AC-14: `timezone_test::timezone_errors_warn_and_keep_unknown`
- [x] AC-15: `timezone_test::gps_timezone_enables_weather_enrichment`
- [x] AC-16: `timezone_test::schema_version_gazetteer_priority_and_stage_order`

## Out of scope

Offline-Zeitzonenpolygone (`tzf-rs`), zweisprachige/parallele Nominatim-Requests, SQLite-Datenbank, `http://`-Verbindungen, Änderung der 2-Stellen-Rundung von Open-Meteo (ADR 0009).

## Definition of done

- [ ] ADR 0011 und ADR 0012 sind akzeptiert (inkl. `.sdd/adr-lock.json` und Aktualisierung von `constitution.md`).
- [ ] PRD, Tech Spec und Plan liegen vor.
- [ ] Alle Tests, `cargo fmt`, `cargo clippy` und `sdd gate pre-merge` laufen ohne Fehler.
- [ ] `flagged_thumbs.toml.example`, `README.md`, `CHANGELOG.md` und `NOTICE` sind aktualisiert.
