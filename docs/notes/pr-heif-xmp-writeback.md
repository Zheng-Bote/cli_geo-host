# feat: XMP aus HEIF/HEIC lesen und verlustfreies Metadaten-Writeback für HEIF/HEIC unterstützen

Closes #27

## Zusammenfassung

Setzt [ADR 0019](../adr/0019-heif-xmp-writeback.md), [PRD `heif-xmp-writeback`](../prd/heif-xmp-writeback.md) und [Tech Spec `heif-xmp-writeback`](../design/heif-xmp-writeback.md) in reinem, sicherem Rust (ohne neue Abhängigkeit, ohne `unsafe`) um:

- **XMP-Lesen aus HEIF/HEIC (`src/stages/metadata.rs`):**
  - `scan_heif_xmp` liest unkomprimierte ISOBMFF-`mime`-Items (`application/rdf+xml`) über `meta`, `pitm`, `iinf`/`infe` (v2/v3), `iref` (`cdsc`), `idat` und `iloc` (v0/v1/v2, `construction_method` 0 und 1), begrenzt auf `MAX_XMP_BYTES` (4 MiB) und bereinigt über `Cleanup`.
  - Bestehende `dc:description`, `dc:rights`, `xmp:CreateDate` und sonstige XMP-Tags in HEIF/HEIC-Dateien werden damit wie bei JPEG/PNG/WebP erkannt.
- **Verlustfreies ISOBMFF-Writeback (`src/pipeline/writeback.rs`):**
  - `inject_heic` unterstützt `ImageFormat::Heic` direkt im Container (ohne Neukodierung der HEVC-Bilddaten, `mdat` bleibt bytegleich):
    - Schreibt/aktualisiert das XMP-`mime`-Item (`application/rdf+xml`, `flags = 1`, `cdsc`-Referenz auf `pitm`) über das namespace-genaue `merge_xmp` (Adressen inkl. `AddressEnglish`/`AddressLocal`, Zeitzone, Land/Flagge inkl. `Cca3`/`Capital`, Keywords, Beschreibung, Copyright `dc:rights`/`plus:CopyrightOwner`, Wetter `weather:*`).
    - Aktualisiert/ergänzt das ISOBMFF-`Exif`-Item für `Exif.Image.Copyright` (`0x8298`) über den append-only TIFF-Updater (alle bestehenden SubIFD-/MakerNote-Offsets bleiben unverändert).
    - Verschiebt im Standard-Layout (`meta` vor `mdat`, ohne `moov`) dateibezogene `iloc`-Offsets exakt um `delta`; bei vorhandenem `moov` oder nachgelagerter `meta` bleibt die alte Position als `free`-Box ohne Offset-Verschiebung.
- **Fehlertoleranz & Doku:**
  - Abgeschnittene/fehlerhafte ISOBMFF-Container und Symlinks lassen Originale bytegleich und erzeugen nicht-fatale Warnungen; `SCHEMA_VERSION` bleibt `1`, `STAGE_ORDER` unverändert.
  - `README.md`, `CHANGELOG.md` und `flagged_thumbs.toml.example` aktualisiert.

## Prüfungen

| Prüfung | Ergebnis |
| :--- | :--- |
| `cargo fmt --all --check` | bestanden |
| `cargo clippy --workspace --all-targets -- -D warnings` | bestanden |
| `cargo test --workspace` | bestanden (inkl. AC-1..AC-5 Tests in `writeback_test` & `description_test` mit bitgenauem `heic-rs`-Pixelvergleich) |
| `exiv2 -pa` Ende-zu-Ende (`apollo.heic`) | bestanden (`EXIT 0`, EXIF + `Exif.Image.Copyright` + XMP fehlerfrei) |
| `sdd gate pre-merge` | bestanden (0 Fehler, 0 Warnungen; ADR 0019 in `.sdd/adr-lock.json` gelockt) |
