# feat: Verlustfreies Opt-in-Zurückschreiben von Metadaten ins Original

## Intent

Auf ausdrücklichen Opt-in (`--write-original` oder `[writeback].enabled = true`) schreibt `flagged_thumbs` Adressdaten (englisch + lokal), Zeitzone, Kontinent/Ländercode/Flagge und Schlagwörter (Keywords) verlustfrei und atomar in reines Rust zurück in Originaldateien (JPEG XMP+IPTC, PNG XMP, WebP XMP). Dies ist Teil 2 von 3 der Pipeline-Erweiterungen.

## Feature slug

`metadata-writeback`

## Scope

`constitution.md` (nach Freigabe von ADR 0014), `src/model/settings.rs`, `src/config.rs`, `src/cli.rs`, `src/pipeline/writeback.rs`, `src/pipeline/mod.rs`, `src/pipeline/run.rs`, `tests/writeback_test.rs`, `flagged_thumbs.toml.example`, `README.md`, `CHANGELOG.md`.

## Extension point

Neues Pipeline-Modul `src/pipeline/writeback.rs` (Pipeline-Schicht, keine Stage greift auf das Dateisystem zu). Keine neuen Crates, kein C-Code, kein `unsafe`.

## Constitution check (`constitution.md`)

- [x] **Architecture:** Schichtung und `STAGE_ORDER` bleiben unverändert; Dateizugriffe bleiben in `src/pipeline/`.
- [ ] **Security:** Strenges Opt-in (Standard `false`), Symlink-Schutz, atomares Schreiben; ADR 0014 passt _Security_ 1 und 2 an.
- [x] **No data loss:** Verlustfreie Container-Injektion (Bilddaten bytegleich), atomares `tempfile` + `sync_all` + `persist`.
- [ ] **Standards:** `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` und `sdd gate pre-merge` ohne Fehler.
- [x] **Dependencies:** Keine neue Abhängigkeit (nutzt bestehendes `quick-xml` und `tempfile`).
- [ ] **ADR:** ADR 0014 (`docs/adr/0014-original-metadata-writeback.md`) vor der Umsetzung entschieden.

## Acceptance criteria

- [x] AC-1: `writeback_test::originals_unchanged_by_default`
- [x] AC-2: `writeback_test::jpeg_writes_address_timezone_flag_and_keywords_losslessly`
- [x] AC-3: `writeback_test::png_and_webp_write_xmp_losslessly`
- [x] AC-4: `writeback_test::overwrite_false_preserves_existing_and_merges_keywords`
- [x] AC-5: `writeback_test::category_toggles_and_unknown_timezone_skipped`
- [x] AC-6: `writeback_test::unsupported_format_warns_without_modifying_or_failing`
- [x] AC-7: `writeback_test::symlink_rejected_and_permissions_preserved`
- [x] AC-8: `writeback_test::web_json_stays_sanitized_and_schema_v1`

## Out of scope

HEIC/HEIF/AVIF/TIFF/BMP-Writeback, `gexiv2`/GPL-Bibliotheken, externes `exiftool`, Generieren fehlender Beschreibungen (`photo-description`, Teil 3).

## Definition of done

- [ ] ADR 0014 ist akzeptiert (inkl. `.sdd/adr-lock.json` und Aktualisierung von `constitution.md`).
- [ ] Alle Tests, `cargo fmt`, `cargo clippy` und `sdd gate pre-merge` laufen ohne Fehler.
- [ ] `flagged_thumbs.toml.example`, `README.md` und `CHANGELOG.md` sind aktualisiert.
