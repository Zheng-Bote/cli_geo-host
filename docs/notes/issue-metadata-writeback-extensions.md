# feat: Copyright (EXIF/IPTC/XMP), Wetter-Writeback, Adressen im JSON, Namespace-XMP & Description-Fix

## Intent

Behebt fünf im Praxiseinsatz festgestellte Unstimmigkeiten bei Metadaten-Ausgabe (`web/*.json`) und verlustfreiem Original-Writeback:

1. `copyright` als CLI-Parameter (`--copyright`) und in `flagged_thumbs.toml` (`[copyright].notice`, `[writeback].copyright`) ergänzen — Ausgabe im JSON sowie verlustfreies Schreiben (inkl. `overwrite = true`) nach EXIF (`0x8298`), IPTC (`2:116`) und XMP (`dc:rights`, `plus:CopyrightOwner`).
2. `address_english` und `address_local` (`Xmp.dc.AddressEnglish` / `Xmp.dc.AddressLocal`) sowohl ins JSON (`location.place`) als auch ins Original schreiben.
3. Namespace-blindes XMP-Merging in `writeback.rs` beheben und mit `overwrite = true` / `--write-overwrite` sicherstellen, dass bestehende nicht-englische `Xmp.photoshop.City/Country/State` durch englische Namen überschrieben werden, ohne fremde Namespaces zu zerstören.
4. Ermittelte Wetterdaten (`--weather` / `[weather].enabled = true`) bei aktivem Writeback (`[writeback].weather = true`) im eigenen XMP-Namespace `Xmp.weather.*` ins Original schreiben.
5. Kritischen Bug in `metadata::is_xmp_description_key` beheben (matchte fälschlich auf `rdf:Description`), EXIF/IPTC-Beschreibungen bei Writeback nach `Xmp.dc.description` übernehmen und XMP auch aus PNG/WebP einlesen.

## Feature slug

`metadata-writeback-extensions`

## Scope

`src/cli.rs`, `src/config.rs`, `src/model/settings.rs`, `src/model/record.rs`, `src/model/document.rs`, `src/model/mod.rs`, `src/stages/metadata.rs`, `src/stages/reversegeo.rs`, `src/pipeline/writeback.rs`, `tests/writeback_test.rs`, `tests/description_test.rs`, `flagged_thumbs.toml.example`, `README.md`, `CHANGELOG.md`, `docs/adr/0017-metadata-writeback-extensions.md`, `docs/prd/metadata-writeback-extensions.md`, `docs/design/metadata-writeback-extensions.md`.

## Extension point

Erweitert das bestehende Pipeline-Writeback (`src/pipeline/writeback.rs`) und das Datenmodell (`src/model/record.rs`, `src/model/settings.rs`) ohne neue Stufen und ohne Änderung von `STAGE_ORDER`.

## Constitution check (`constitution.md`)

- [x] **Architecture:** Schichtung und `STAGE_ORDER` bleiben unverändert; alle Original-Schreibzugriffe bleiben in `src/pipeline/writeback.rs`.
- [x] **Security:** Strenges Opt-in für Original-Writeback (ADR 0014), Bereinigung aller JSON-Felder (inkl. `copyright`) über `Cleanup`, keine neuen Netz- oder Dateisystemfähigkeiten.
- [x] **No data loss:** Append-only-EXIF-TIFF-Updater lässt alle bestehenden Offsets (SubIFDs, MakerNotes) unverändert; atomares Schreiben über Temp-Datei + `sync_all` + `persist`.
- [x] **Standards:** Sicheres Rust ohne `unsafe`, kein `.unwrap()`/`.expect()`/`panic!`, `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` und `sdd gate pre-merge`.
- [x] **Dependencies:** Keine neue Abhängigkeit.
- [x] **ADR:** ADR 0017 (`docs/adr/0017-metadata-writeback-extensions.md`).

## Acceptance criteria

- [x] AC-1: `writeback_test::copyright_cli_and_config_populate_json_and_sanitize`
- [x] AC-2: `writeback_test::copyright_writes_and_overwrites_exif_iptc_and_xmp`
- [x] AC-3: `writeback_test::address_english_and_local_match_between_json_and_xmp`
- [x] AC-4: `writeback_test::namespace_aware_xmp_and_overwrite_fixes_non_english_places`
- [x] AC-5: `writeback_test::weather_writeback_writes_xmp_when_enabled`
- [x] AC-6: `description_test::existing_other_xmp_does_not_block_vlm_or_dc_description_writeback`
- [x] AC-7: `description_test::exif_description_syncs_to_xmp_and_png_webp_reread_xmp`
- [x] AC-8: `writeback_test::extensions_keep_schema_v1_and_example_config`

## Out of scope

Writeback für HEIC/HEIF, AVIF, TIFF, BMP; Erhöhung der JSON-Schemaversion; externe C/C++-Bibliotheken (`gexiv2`/`exiv2`).

## Definition of done

- [x] ADR 0017 ist akzeptiert und in `.sdd/adr-lock.json` gelockt.
- [x] Alle Tests, `cargo fmt`, `cargo clippy` und `sdd gate pre-merge` laufen ohne Fehler.
- [x] `flagged_thumbs.toml.example`, `README.md` und `CHANGELOG.md` sind aktualisiert.
