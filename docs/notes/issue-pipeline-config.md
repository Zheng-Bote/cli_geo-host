# feat: Konfigurierbare Modelle, Schlagwörter, Wetter und Schwärzung

## Intent

Erweitert `flagged_thumbs.toml` um die Abschnitte `[models]`, `[ai_tagging]`, `[weather]` und `[privacy_redact]` (Vorgabe: `style = "blur"`, `block_size = 16`, `blur_sigma = 24.0`). Dies ist Schritt 1 von 3 der Pipeline-Erweiterungen (gefolgt von `metadata-writeback` und `photo-description`).

## Feature slug

`pipeline-config`

## Scope

`src/model/settings.rs`, `src/config.rs`, `src/cli.rs`, `src/pipeline/tag_model.rs`, `src/pipeline/run.rs`, `src/stages/vision/`, `src/stages/ai_tagging.rs`, `src/stages/privacy_redact.rs`, `tests/pipeline_config_test.rs`, `tests/redaction_test.rs`, `flagged_thumbs.toml.example`, `README.md`, `CHANGELOG.md`.

## Extension point

Konfigurationserweiterung in `src/config.rs` und `src/model/settings.rs`, Modell-Loader in `src/stages/vision/` und `src/pipeline/tag_model.rs`, Schwärzungsstile in `src/stages/privacy_redact.rs`.

## Constitution check (`constitution.md`)

- [x] **Architecture:** Schichtung und `STAGE_ORDER` bleiben unverändert.
- [x] **Security:** Keine neuen Netzzugriffe, Originale bleiben unverändert, externe Modelle werden auf SHA-256 geprüft, Schwärzung bleibt standardmäßig an.
- [x] **No data loss:** Originale werden nicht verändert.
- [ ] **Standards:** `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` und `sdd gate pre-merge` ohne Fehler.
- [x] **Dependencies:** Keine neue Abhängigkeit (`image::imageops::blur` bereits vorhanden).
- [ ] **ADR:** ADR 0013 (`docs/adr/0013-pipeline-stage-configuration.md`) vor der Umsetzung entschieden.

## Acceptance criteria

- [x] AC-1: `pipeline_config_test::models_dir_and_cli_tag_model_precedence`
- [x] AC-2: `pipeline_config_test::external_detection_models_verified_with_embedded_fallback`
- [x] AC-3: `pipeline_config_test::bad_external_detection_model_blocks_thumbnails`
- [x] AC-4: `pipeline_config_test::ai_tagging_thresholds_and_validation`
- [x] AC-5: `pipeline_config_test::ai_tagging_disabled_skips_model_load`
- [x] AC-6: `pipeline_config_test::weather_enabled_in_config_and_cli_precedence`
- [x] AC-7: `pipeline_config_test::default_blur_redacts_region_and_keeps_outside`
- [x] AC-8: `pipeline_config_test::pixelate_blackout_and_invalid_redaction_settings`
- [x] AC-9: `pipeline_config_test::redaction_enable_and_face_plate_toggles`
- [x] AC-10: `pipeline_config_test::example_config_parses_and_schema_order_unchanged`

## Out of scope

Schreiben von Metadaten ins Original (`metadata-writeback`), Generieren von Beschreibungen per Ollama/oMLX (`photo-description`), neue Modellgewichte.

## Definition of done

- [ ] ADR 0013 ist akzeptiert und in `.sdd/adr-lock.json` gesperrt.
- [ ] Alle Tests, `cargo fmt`, `cargo clippy` und `sdd gate pre-merge` laufen ohne Fehler.
- [ ] `flagged_thumbs.toml.example`, `README.md` und `CHANGELOG.md` sind aktualisiert.
