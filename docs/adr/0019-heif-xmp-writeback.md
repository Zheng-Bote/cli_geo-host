---
status: accepted
date: 2026-12-31
supersedes: []
references:
  - constitution.md
  - docs/adr/0001-image-codecs.md
  - docs/adr/0014-original-metadata-writeback.md
  - docs/adr/0017-metadata-writeback-extensions.md
---

# ADR 0019 — Reines Rust XMP-Lesen und verlustfreies Metadaten-Writeback für HEIF/HEIC (ISOBMFF)

## Kontext

`flagged_thumbs` dekodiert HEIF/HEIC-Fotos bereits in reinem Rust ([ADR 0001](0001-image-codecs.md), `heic-rs`) und liest deren EXIF-Daten über `kamadak-exif`. Zwei Lücken blieben bislang offen:

1. **XMP-Lesen:** `src/stages/metadata.rs` extrahierte XMP bislang nur aus JPEG (APP1), PNG (`iTXt`) und WebP (`RIFF XMP `), nicht aus dem ISOBMFF-`mime`-Item (`application/rdf+xml`) in HEIF/HEIC. Bestehende XMP-Beschreibungen (`dc:description`), Rechte (`dc:rights`) oder Ortsdaten in HEIC-Dateien wurden daher übersehen.
2. **Original-Writeback:** [ADR 0014](0014-original-metadata-writeback.md) unterstützte beim verlustfreien Zurückschreiben zunächst nur JPEG, PNG und WebP; HEIF/HEIC blieben mit Warnung `writeback_unsupported_format` unverändert.

## Varianten

| Variante | Bewertung |
| :--- | :--- |
| **Direktes, verlustfreies ISOBMFF-XMP/EXIF-Writeback in reinem Rust (ohne neue Abhängigkeit)** | kein C/C++ (`libheif`/`gexiv2`), kein `unsafe`, keine Verfassungsänderung (schreibt nur atomar ins unterstützte Original wie nach ADR 0014), komprimierte HEVC-Bilddaten (`mdat`) bleiben 100 % bytegleich, direkt lesbar für `exiv2`, Apple Fotos, `heic-rs` und `kamadak-exif` |
| XMP-Sidecar-Dateien (`<foto>.heic.xmp`) neben Originalen | würde eine Änderung von `constitution.md` (_Security_ 2: neue Dateien außerhalb von `web/`) erfordern und trennt Metadaten vom Foto |
| `libheif` / `gexiv2` einbinden | C++/GPL-Abhängigkeit, bricht Einzelbinary-Ziel und `deny.toml` (ADR 0014) |

## Entscheidung

1. **XMP-Lesen aus HEIF/HEIC (`src/stages/metadata.rs`):**
   - Ein reiner, streng grenzgeprüfter Rust-ISOBMFF-Scanner liest die Top-Level-`meta`-Box, `iinf`/`infe` (Version 2 und 3), `iref` (`cdsc`), `pitm`, `idat` und `iloc` (Version 0, 1 und 2; `construction_method` 0 und 1).
   - XMP-Items (`item_type = "mime"`, `content_type = "application/rdf+xml"`, unkomprimiert) werden bis maximal `MAX_XMP_BYTES` (4 MiB) extrahiert und durchlaufen denselben `parse_xmp`- und `Cleanup`-Pfad wie JPEG/PNG/WebP.
   - Fehlerhafte oder abgeschnittene ISOBMFF-Boxen erzeugen keinen Panic und brechen kein Foto ab.
2. **Verlustfreies ISOBMFF-Writeback für HEIF/HEIC (`src/pipeline/writeback.rs`):**
   - Unterstützt alle von `heic-rs` erkannten HEIF/HEIC-Container (`ImageFormat::Heic`).
   - Aktualisiert bzw. ergänzt das XMP-`mime`-Item (`application/rdf+xml`, `flags = 0x000001`, per `cdsc`-Referenz in `iref` mit dem `pitm`-Primärbild verknüpft) über denselben namespace-genauen `merge_xmp`-Pfad wie JPEG/PNG/WebP (Adresse inkl. `AddressEnglish`/`AddressLocal`, Zeitzone, Land/Flagge inkl. `Cca3`/`Capital`, Keywords, Beschreibung, Copyright `dc:rights`/`plus:CopyrightOwner` und Wetter `weather:*`).
   - Bei gesetztem Copyright (`patch.copyright`) wird zudem das ISOBMFF-`Exif`-Item (`4`-Byte-Prefix `6` + `Exif\0\0` + TIFF) über denselben append-only `update_tiff_copyright`-Updater aus [ADR 0017](0017-metadata-writeback-extensions.md) aktualisiert bzw. angelegt (alle bestehenden EXIF-SubIFDs und MakerNotes bleiben unverändert).
   - **Bytegleiche Bilddaten:** Die ursprüngliche `mdat`-Box mit den HEVC-Bilddaten wird unverändert übernommen; neue XMP-/EXIF-Nutzdaten werden in einer angehängten `mdat`-Box am Dateiende abgelegt.
     - Im Standard-Layout (`meta` vor `mdat`, ohne `moov`) werden alle dateibezogenen `iloc`-Offsets (`construction_method == 0`), die hinter der alten `meta`-Box liegen, exakt um `delta = new_meta_len - old_meta_len` verschoben.
     - Bei vorhandenem `moov` oder wenn `meta` hinter `mdat` liegt, bleibt die alte `meta`-Position (ggf. als gleich große `free`-Box) unverändert und die neue `meta`- sowie `mdat`-Box werden angehängt (`delta == 0`, keine Offset-Verschiebung).
     - Hatte eine letzte Box `size == 0` (bis EOF), wird ihre tatsächliche Länge vor dem Anhängen explizit geschrieben.
   - Atomares Schreiben über Temp-Datei + `sync_all` + Rechteerhalt + `persist` und Symlink-Schutz gelten unverändert nach ADR 0014.

## Konsequenzen

**Positiv**

- Vollständige Parität von HEIF/HEIC mit JPEG, PNG und WebP beim Lesen von XMP sowie beim verlustfreien Opt-in-Writeback (XMP + EXIF Copyright).
- Keine neue Cargo-Abhängigkeit, kein C/C++-Code, kein `unsafe`, keine Verfassungsänderung.
- Dekodierte HEVC-Pixeldaten bleiben bitgenau identisch; `exiv2`, `heic-rs` und `kamadak-exif` lesen das Ergebnis fehlerfrei.

**Negativ**

- Sehr komplexe ISOBMFF-Spezialkonstrukte (z. B. komprimierte `mime`-Items mit `content_encoding != ""` oder fehlende `meta`/`pitm`-Box) werden konservativ mit `WritebackError::MalformedContainer` abgewiesen (Warnung, Original bleibt bytegleich).
- AVIF, TIFF und BMP bleiben weiterhin beim Writeback außen vor (`writeback_unsupported_format`).

**Verfassung:** Keine Regel ändert sich (Opt-in verlustfreies, atomares Original-Writeback ist bereits durch ADR 0014 in _Security_ 1 und 2 geregelt).
