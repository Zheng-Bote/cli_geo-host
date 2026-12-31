---
feature: heif-xmp-writeback
status: draft
archive-after:
touches:
  - src/stages/metadata.rs
  - src/pipeline/writeback.rs
  - tests/writeback_test.rs
  - tests/description_test.rs
  - flagged_thumbs.toml.example
---

# Tech Spec — XMP-Lesen und verlustfreies Metadaten-Writeback für HEIF/HEIC (`heif-xmp-writeback`)

Setzt [`docs/prd/heif-xmp-writeback.md`](../prd/heif-xmp-writeback.md) um. Es gilt [ADR 0019](../adr/0019-heif-xmp-writeback.md) in Ergänzung zu [ADR 0001](../adr/0001-image-codecs.md), [ADR 0014](../adr/0014-original-metadata-writeback.md) und [ADR 0017](../adr/0017-metadata-writeback-extensions.md).

## Architektur & geänderte Module

| Pfad | Aufgabe |
| :--- | :--- |
| `src/stages/metadata.rs` | `scan_heif_xmp(bytes)` liest ISOBMFF `meta` → `iinf`/`infe` (`mime` + `application/rdf+xml`), `iref` (`cdsc`), `pitm`, `idat`, `iloc` (v0/v1/v2, `construction_method` 0/1) und extrahiert XMP-Bytes bis `MAX_XMP_BYTES` |
| `src/pipeline/writeback.rs` | `inject_heic(original, patch, overwrite)` für `ImageFormat::Heic`: liest bestehende XMP- und EXIF-Items, wendet `merge_xmp` und `update_tiff_copyright` an, aktualisiert `iinf`/`iref`/`iloc` in `meta`, übernimmt bestehende `mdat`-HEVC-Daten bytegleich und hängt neue Metadaten in einer neuen `mdat`-Box an |

`STAGE_ORDER` und Schichtgrenzen bleiben unverändert.

## ISOBMFF-Detaildesign

### Lesen (`scan_heif_xmp` in `src/stages/metadata.rs`)
1. Prüft `ftyp`-Box am Dateianfang (Bytes `4..8 == b"ftyp"`).
2. Durchläuft Top-Level-Boxen (32-Bit-Größe, 64-Bit-`largesize == 1`, `size == 0` bis EOF) bis zur ersten `meta`-Box (FullBox: 4 Bytes Version/Flags vor Kindboxen).
3. Parst Kindboxen in `meta`: `pitm`, `iinf` (`infe` v2/v3 → erkennt `item_type == b"mime"`, `content_type == "application/rdf+xml"`, leeres `content_encoding`), `iref` (`cdsc` zur Bevorzugung des primär verknüpften XMP-Items), `idat` und `iloc` (v0/v1/v2, `offset_size`/`length_size`/`base_offset_size`/`index_size` ∈ `{0, 4, 8}`).
4. Liest alle Extents des gewählten XMP-Items (`construction_method == 0`: Datei-Offset; `construction_method == 1`: `idat`-Offset), begrenzt auf `MAX_XMP_BYTES`.

### Verlustfreies Writeback (`inject_heic` in `src/pipeline/writeback.rs`)
1. Parst alle Top-Level-Boxen (inkl. Erkennen, ob `moov` vorhanden ist und ob `meta` vor `mdat` liegt) sowie die Kindboxen von `meta` (`pitm`, `iinf`, `iref`, `iloc`, `idat`, alle übrigen Kindboxen wie `hdlr`, `iprp` bleiben bytegleich).
2. Liest vorhandenes XMP-Item (falls vorhanden) und führt `merge_xmp` aus; falls `patch.copyright.is_some()`, liest vorhandenes `Exif`-Item (`4`-Byte-TIFF-Header-Offset + TIFF), ruft `update_tiff_copyright` auf und verpackt das Ergebnis als `6u32.to_be_bytes() || b"Exif\0\0" || tiff_bytes`.
3. Aktualisiert `iinf` (neues `infe` v2/v3 mit `flags = 0x000001` für neu angelegte XMP-/EXIF-Items) und `iref` (neue `cdsc`-Referenz auf `primary_item_id`, bzw. legt `iref` neu an, falls fehlend).
4. **Layout-Entscheidung:**
   - Standard (`meta` vor `mdat`, kein `moov`): `new_meta` an Stelle von `old_meta`, alle `construction_method == 0`-Offsets `>= old_meta_end` um `delta = new_meta_len - old_meta_len` verschieben, ursprüngliche Boxen nach `meta` unverändert kopieren (mit expliziter Größe, falls letzte Box `size == 0` hatte), neue `mdat`-Box mit XMP (+ ggf. EXIF) anhängen.
   - `moov` vorhanden oder `meta` hinter `mdat`: `old_meta` ggf. durch gleich große `free`-Box ersetzen (`delta = 0`), `new_meta` und neue `mdat`-Box anhängen — kein einziger bestehender Datei-Offset ändert sich.
5. `inject_bytes` schaltet `ImageFormat::Heic => inject_heic(original, patch, overwrite)` frei.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `stages::metadata::scan_heif_xmp` | `writeback_test::heic_reads_xmp_and_applies_cleanup` |
| AC-2 | `pipeline::writeback::inject_heic` | `writeback_test::heic_writes_xmp_and_exif_copyright_losslessly` |
| AC-3 | `pipeline::writeback` (`merge_xmp` + `overwrite`) | `writeback_test::heic_overwrite_false_and_true_preserve_foreign_tags` |
| AC-4 | `stages::metadata` + `pipeline::writeback` | `description_test::heic_description_writeback_skips_vlm_on_rerun` |
| AC-5 | `pipeline::writeback` (Grenzen, Symlink, Fehler) | `writeback_test::heic_malformed_and_symlink_warn_without_failing` |
