# feat: Generierung fehlender Bildbeschreibungen per oMLX und Ollama

## Intent

Wenn die Metadaten eines Fotos (EXIF `ImageDescription`, IPTC `Caption-Abstract`, XMP `dc:description`) keine Beschreibung enthalten, generiert `flagged_thumbs` auf ausdrücklichen Opt-in (`--describe` oder `[description].enabled = true`) lokal eine Bildbeschreibung über **oMLX** (Vorgabe unter macOS) oder **Ollama** (Vorgabe sonst) nach Vorbild von `photo_desc` und schreibt sie bei aktivem `[writeback]` verlustfrei ins Original zurück. Dies ist Teil 3 von 3 der Pipeline-Erweiterungen.

## Feature slug

`photo-description`

## Scope

`constitution.md` (nach Freigabe von ADR 0015), `src/model/`, `src/config.rs`, `src/cli.rs`, `src/stages/metadata.rs`, `src/stages/ports.rs`, `src/pipeline/http.rs`, `src/pipeline/description.rs`, `src/pipeline/writeback.rs`, `src/pipeline/run.rs`, `tests/description_test.rs`, `flagged_thumbs.toml.example`, `README.md`, `CHANGELOG.md`.

## Extension point

Neuer `DescriptionService`-Trait in `src/stages/ports.rs` und Client `src/pipeline/description.rs` (oMLX + Ollama hinter austauschbarem `VlmTransport`). `STAGE_ORDER` bleibt unverändert.

## Constitution check (`constitution.md`)

- [x] **Architecture:** Schichtung und `STAGE_ORDER` bleiben unverändert.
- [x] **Security:** Strenges Opt-in (Standard `false`), `--offline` schaltet den Dienst ab, `http://` nur auf Loopback (`127.0.0.1`, `localhost`, `[::1]`), sonst zwingend `https://`, nur verkleinertes Bild ohne Metadaten; ADR 0015 präzisiert _Security_ 5 und 6.
- [x] **No data loss:** Bestehende Beschreibungen in Metadaten werden nie überschrieben.
- [x] **Standards:** `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` und `sdd gate pre-merge` ohne Fehler.
- [x] **Dependencies:** Keine neue Abhängigkeit (nutzt bestehendes `ureq` und `image` + reinen Rust Base64-Encoder).
- [x] **ADR:** ADR 0015 (`docs/adr/0015-local-vlm-photo-description.md`) vor der Umsetzung entschieden.

## Acceptance criteria

- [x] AC-1: `description_test::config_defaults_platform_backend_and_cli_overrides`
- [x] AC-2: `description_test::url_allows_loopback_http_and_requires_https_elsewhere`
- [x] AC-3: `description_test::existing_metadata_description_skips_vlm`
- [x] AC-4: `description_test::omlx_client_discovers_model_and_parses_chat_completion`
- [x] AC-5: `description_test::ollama_client_discovers_vlm_and_parses_resilient_json`
- [x] AC-6: `description_test::generated_description_writes_back_and_skips_vlm_on_rerun`
- [x] AC-7: `description_test::vlm_errors_warn_without_failing_or_leaking_key`
- [x] AC-8: `description_test::schema_v1_stage_order_and_example_config`

## Out of scope

Proprietäre Cloud-VLM-SDKs, Überschreiben vorhandener Beschreibungen, unverschlüsseltes HTTP zu Nicht-Loopback-Hosts, eingebettete VLM-Gewichte.

## Definition of done

- [x] ADR 0015 ist akzeptiert (inkl. `.sdd/adr-lock.json` und Aktualisierung von `constitution.md`).
- [x] Alle Tests, `cargo fmt`, `cargo clippy` und `sdd gate pre-merge` laufen ohne Fehler.
- [x] `flagged_thumbs.toml.example`, `README.md` und `CHANGELOG.md` sind aktualisiert.
