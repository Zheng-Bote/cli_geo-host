# feat: Copyright (EXIF/IPTC/XMP), Wetter-Writeback, Adressen im JSON, Namespace-XMP & Description-Fix

Closes #24

## Zusammenfassung

Setzt [ADR 0017](../adr/0017-metadata-writeback-extensions.md), [PRD `metadata-writeback-extensions`](../prd/metadata-writeback-extensions.md) und [Tech Spec `metadata-writeback-extensions`](../design/metadata-writeback-extensions.md) um und behebt fünf Unstimmigkeiten bei Metadaten-Ausgabe und Original-Writeback:

- **Copyright (`--copyright`, `[copyright].notice`, `[writeback].copyright`):**
  - Strukturierte Ausgabe unter `copyright: { status, text, source }` im `web/*.json` (`source`: `"cli"`, `"config"`, `"metadata"`), bereinigt über `Cleanup`.
  - Verlustfreies Writeback in reinem Rust (ohne neue Abhängigkeit, ohne `unsafe`) nach **EXIF `0x8298`** (`Exif.Image.Copyright`, append-only TIFF-IFD0-Updater für JPEG APP1, PNG `eXIf` und WebP `EXIF` unter Erhalt aller bestehenden SubIFD-/MakerNote-Offsets), **JPEG IPTC `2:116`** (`CopyrightNotice`) sowie **XMP `dc:rights`** und **`plus:CopyrightOwner`**.
  - Mit `--write-overwrite` / `[writeback].overwrite = true` (sowie bei explizitem `--copyright`) werden bestehende Copyright-Tags in EXIF, IPTC und XMP überschrieben.
- **`AddressEnglish` & `AddressLocal` in JSON und Original:**
  - `location.place.address_english` und `location.place.address_local` werden in `reversegeo` erzeugt (inkl. Backfill bei `previous_place`) und identisch für `Xmp.dc.AddressEnglish` und `Xmp.dc.AddressLocal` ins Original übernommen.
- **Namespace-genaues XMP-Merging & englische `Xmp.photoshop.City/Country/State`:**
  - `inspect_xmp` und `splice_into_existing_xmp` arbeiten streng auf `(namespace_uri, local_name)`: fremde Namespaces (z. B. `Iptc4xmpExt:City`, `Iptc4xmpCore:CountryCode`) blockieren `photoshop:*`/`dc:*` nicht mehr und bleiben bei `overwrite = true` erhalten.
  - Mit `overwrite = true` / `--write-overwrite` werden bestehende nicht-englische `Xmp.photoshop.City`, `State`, `Country` und IPTC-Ortsfelder auf Englisch aktualisiert, während `CountryLocal`/`StateLocal`/`CityLocal` erhalten bleiben.
- **Wetter-Writeback (`Xmp.weather.*`):**
  - Neuer Schalter `[writeback].weather` (Vorgabe `true`); bei `weather.status == "found"` werden `Hour`, `TemperatureC`, `Condition`, `WmoCode`, `Emoji`, `HumidityPercent`, `PrecipitationMm`, `Source`, `Attribution` und `License` unter `xmlns:weather="https://flagged-thumbs.local/ns/weather/1.0/"` in JPEG, PNG und WebP geschrieben.
- **Bildbeschreibung (`Xmp.dc.description`) & PNG/WebP-XMP-Lesen:**
  - Behebt den kritischen Bug in `metadata::is_xmp_description_key`, der bisher fälschlich auf `rdf:Description` matchte und damit sowohl VLM-Aufrufe als auch `dc:description`-Writeback bei Fotos mit bestehenden XMP-Daten verhinderte.
  - Entfernt die `source != Some("metadata")`-Sperre im Writeback, sodass auch rein aus EXIF/IPTC stammende Beschreibungen nach `Xmp.dc.description` ergänzt werden.
  - Liest XMP in `metadata.rs` zusätzlich aus PNG (`iTXt`) und WebP (`RIFF XMP `).

## Hinweise fürs Review

- Keine Verfassungsänderung nötig (Opt-in-Writeback ist durch ADR 0014 geregelt); keine neuen Abhängigkeiten (`Cargo.toml` / `Cargo.lock` unverändert).
- Alle neuen JSON-Felder sind additiv und abwärtskompatibel (`SCHEMA_VERSION` bleibt `1`, `STAGE_ORDER` unverändert).
- Alle 8 Akzeptanzkriterien (`AC-1` bis `AC-8`) sind durch Tests in `tests/writeback_test.rs` und `tests/description_test.rs` abgedeckt und zusätzlich Ende-zu-Ende mit `exiv2 -pa` verifiziert.

## Prüfungen

| Prüfung | Ergebnis |
| :--- | :--- |
| `cargo fmt --all --check` | bestanden |
| `cargo clippy --workspace --all-targets -- -D warnings` | bestanden |
| `cargo test --workspace` | bestanden (inkl. neuer AC-1..AC-8 Tests) |
| `sdd gate pre-merge` | bestanden (0 Fehler, 0 Warnungen; ADR 0017 in `.sdd/adr-lock.json` gelockt) |
