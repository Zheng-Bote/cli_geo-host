---
feature: metadata-writeback-extensions
status: draft
archive-after:
touches:
  - src/**
  - tests/**
  - flagged_thumbs.toml.example
---

# Tech Spec — Metadaten-Vervollständigung und Writeback-Korrekturen (`metadata-writeback-extensions`)

Setzt [`docs/prd/metadata-writeback-extensions.md`](../prd/metadata-writeback-extensions.md) um. Es gilt [ADR 0017](../adr/0017-metadata-writeback-extensions.md) in Ergänzung zu [ADR 0014](../adr/0014-original-metadata-writeback.md) und [ADR 0015](../adr/0015-local-vlm-photo-description.md).

## Architektur & geänderte Module

| Pfad | Aufgabe |
| :--- | :--- |
| `src/model/settings.rs` | `CopyrightConfig { notice: Option<String> }`, `WritebackConfig` erweitert um `copyright: bool` (`true`) und `weather: bool` (`true`), `Settings` erweitert um `copyright: CopyrightConfig` und `copyright_cli: Option<String>` |
| `src/model/record.rs` | `CopyrightRecord`, `PhotoRecord.copyright`, `PlaceRecord.address_english`, `PlaceRecord.address_local`, Hilfsfunktion `join_address_parts` |
| `src/model/document.rs` | `copyright: CopyrightRecord` im `Document` + Getter/Setter + Serialisierung in `photo_record` |
| `src/config.rs` | `[copyright].notice`, `[writeback].copyright`, `[writeback].weather` parsen und validieren |
| `src/cli.rs` | `--copyright <TEXT>` und `--write-overwrite` |
| `src/stages/metadata.rs` | `is_xmp_description_key` auf echtes `dc:description` begrenzen; Copyright aus EXIF/IPTC/XMP lesen und mit CLI/Konfig auflösen; XMP auch aus PNG `iTXt` und WebP `XMP ` einlesen |
| `src/stages/reversegeo.rs` | `address_english` und `address_local` direkt im `PlaceRecord` erzeugen (inkl. Backfill bei `previous_place`) |
| `src/pipeline/writeback.rs` | Namespace-genaues XMP-Merging `(ns_uri, local)`, `dc:description` auch bei `source == "metadata"`, Copyright in EXIF (`0x8298` append-only TIFF-Updater) + IPTC (`2:116`) + XMP (`dc:rights`, `plus:CopyrightOwner`), Wetter in XMP (`xmlns:weather="https://flagged-thumbs.local/ns/weather/1.0/"`) |
| `flagged_thumbs.toml.example` | `[copyright]` sowie `[writeback].copyright` und `[writeback].weather` dokumentieren |

`STAGE_ORDER` (alle 12 Stufen) und die Schichtgrenzen bleiben unverändert.

## Detaildesign

### 1. Copyright-Auflösung (`src/stages/metadata.rs`)

Extraktion aus Original-Metadaten (Priorität):
1. EXIF `Tag::Copyright` (`0x8298`)
2. IPTC `CopyrightNotice` (`2:116`)
3. XMP `dc:rights` oder `plus:CopyrightOwnerName`

Auflösung mit Konfiguration/CLI (alle Werte über `Cleanup` bereinigt):
1. `settings.copyright_cli` gesetzt → `Found`, `source = "cli"`
2. `settings.copyright.notice` gesetzt **und** (`settings.writeback.overwrite` **oder** kein bestehendes Foto-Copyright) → `Found`, `source = "config"`
3. Bestehendes Foto-Copyright vorhanden → `Found`, `source = "metadata"`
4. Sonst → `Status::None`

### 2. Append-only EXIF-Copyright-Updater (`src/pipeline/writeback.rs`)

Funktion `update_tiff_copyright(existing: Option<&[u8]>, notice: &str, overwrite: bool) -> Result<Option<Vec<u8>>, WritebackError>`:
- Unterstützt Little-Endian (`II*\0`) und Big-Endian (`MM\0*`).
- Liest IFD0 an `ifd0_offset`. Prüft vorhandenen Eintrag `0x8298` (Tag `Copyright`).
  - Existiert ein nicht-leerer Eintrag und `!overwrite` → `Ok(None)` (unverändert).
- Baut `value_bytes` = `notice.as_bytes()` + `0u8` (NUL-terminiert).
- **Alle bisherigen Bytes `0..old_len` bleiben an ihren Original-Offsets stehen**, sodass SubIFDs (`ExifIFD`, `GPSIFD`, `MakerNote`, `IFD1`) unverändert gültig bleiben:
  - Falls Tag `0x8298` bereits in IFD0 existiert:
    - `value_bytes.len() <= 4`: Typ=2, Count=`len`, Inline-Wert direkt in den 12-Byte-Eintrag schreiben.
    - `value_bytes.len() > 4`: `value_bytes` (auf gerade Byte-Grenze gepolstert) ans Ende anhängen, in IFD0 nur Typ=2, Count=`len`, Offset=`end_offset` aktualisieren.
  - Falls Tag `0x8298` noch nicht in IFD0 existiert:
    - Kopie aller IFD0-Einträge + neuer `0x8298`-Eintrag, nach Tag-ID aufsteigend sortiert, plus ursprünglicher `next_ifd_offset`, ans Ende (gerade Grenze) anhängen; `value_bytes` (falls `> 4`) direkt dahinter anhängen; im TIFF-Header ausschließlich Bytes `4..8` (`ifd0_offset`) auf die neue IFD0 setzen.
- Fehlt ein EXIF-Block ganz: minimalen Little-Endian-TIFF mit IFD0 (`0x8298`) erzeugen.
- Eingebunden in:
  - **JPEG:** APP1-Segment `Exif\0\0` + TIFF (Größenprüfung `<= 65_533` Byte).
  - **PNG:** `eXIf`-Chunk (rohes TIFF) vor `IDAT`.
  - **WebP:** RIFF-Chunk `EXIF` (rohes TIFF) + `VP8X`-Bit `0x08` (EXIF-Flag).

### 3. Namespace-genaues XMP-Merging (`src/pipeline/writeback.rs`)

- Bekannte Namespace-URIs:
  - `NS_DC = "http://purl.org/dc/elements/1.1/"`
  - `NS_PHOTOSHOP = "http://ns.adobe.com/photoshop/1.0/"`
  - `NS_PLUS = "http://ns.useplus.org/ldf/xmp/1.0/"`
  - `NS_WEATHER = "https://flagged-thumbs.local/ns/weather/1.0/"`
  - `NS_RDF = "http://www.w3.org/1999/02/22-rdf-syntax-ns#"`
- `inspect_xmp` und `splice_into_existing_xmp` führen einen Namespace-Stack (`xmlns:<prefix>="uri"`), lösen QNames `prefix:local` auf `(uri, local)` auf und prüfen/strippen ausschließlich exakte `(uri, local)`-Paare.
- Strukturierte XMP-Elemente:
  - `dc:description`: `<dc:description><rdf:Alt><rdf:li xml:lang="x-default">…</rdf:li></rdf:Alt></dc:description>`
  - `dc:rights`: `<dc:rights><rdf:Alt><rdf:li xml:lang="x-default">…</rdf:li></rdf:Alt></dc:rights>`
  - `plus:CopyrightOwner`: `<plus:CopyrightOwner><rdf:Seq><rdf:li rdf:parseType="Resource"><plus:CopyrightOwnerName>…</plus:CopyrightOwnerName></rdf:li></rdf:Seq></plus:CopyrightOwner>`
  - `weather:*` (nur wenn `cfg.weather && weather.status == Found`): `Hour`, `TemperatureC`, `Condition`, `WmoCode`, `Emoji`, `HumidityPercent`, `PrecipitationMm`, `Source`, `Attribution`, `License`.

### 4. Fehlerfreie XMP-Extraktion in `metadata.rs`

- `is_xmp_description_key`: prüft exakt `dc:description` (Element-Segment oder Attribut `@dc:description`), nie `rdf:Description` und nie `@xml:lang`.
- `is_xmp_copyright_key`: prüft `dc:rights` (Element/Attribut) und `plus:CopyrightOwnerName`.
- Container-Scanner ergänzt um PNG `iTXt` (`XML:com.adobe.xmp\0`) und WebP `XMP `, sodass XMP aus allen drei Writeback-Formaten eingelesen wird.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `cli`, `config`, `metadata`, `record` | `writeback_test::copyright_cli_and_config_populate_json_and_sanitize` |
| AC-2 | `pipeline::writeback` (EXIF/IPTC/XMP) | `writeback_test::copyright_writes_and_overwrites_exif_iptc_and_xmp` |
| AC-3 | `stages::reversegeo`, `model::record`, `writeback` | `writeback_test::address_english_and_local_match_between_json_and_xmp` |
| AC-4 | `pipeline::writeback` (Namespace-XMP + `overwrite`) | `writeback_test::namespace_aware_xmp_and_overwrite_fixes_non_english_places` |
| AC-5 | `pipeline::writeback` (`Xmp.weather.*`) | `writeback_test::weather_writeback_writes_xmp_when_enabled` |
| AC-6 | `stages::metadata`, `pipeline::run`, `writeback` | `description_test::existing_other_xmp_does_not_block_vlm_or_dc_description_writeback` |
| AC-7 | `stages::metadata`, `pipeline::writeback` | `description_test::exif_description_syncs_to_xmp_and_png_webp_reread_xmp` |
| AC-8 | `model::record`, `pipeline::order`, `flagged_thumbs.toml.example` | `writeback_test::extensions_keep_schema_v1_and_example_config` |
