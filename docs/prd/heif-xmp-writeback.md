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
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — XMP-Lesen und verlustfreies Metadaten-Writeback für HEIF/HEIC (`heif-xmp-writeback`)

## Problem

HEIF/HEIC-Fotos (z. B. von iPhones und modernen Kameras) werden zwar als Eingabe dekodiert und ihre EXIF-Daten gelesen, jedoch werden eingebettete XMP-Daten (`mime`/`application/rdf+xml`) bislang ignoriert und `--write-original` bricht bei HEIC/HEIF mit `writeback_unsupported_format` ab.

## Ziel

HEIF/HEIC erreicht beim XMP-Lesen und beim verlustfreien Opt-in-Writeback (XMP + EXIF `Copyright`) volle Parität mit JPEG, PNG und WebP — vollständig in reinem, sicherem Rust ohne neue Abhängigkeiten und ohne Neukodierung der HEVC-Bilddaten.

## Nutzer

- Personen mit HEIF/HEIC-Fotos, die vorhandene XMP-Metadaten (inkl. `dc:description`, `dc:rights`, `xmp:CreateDate`) im JSON auswerten und ermittelte Metadaten (Adressen, Zeitzone, Flagge/`Cca3`/`Capital`, Keywords, Bildbeschreibung, Copyright, Wetter) verlustfrei ins HEIC-Original zurückschreiben möchten.

## Umfang

- **XMP-Lesen (`src/stages/metadata.rs`):** Extraktion von unkomprimierten `mime` (`application/rdf+xml`) ISOBMFF-Items aus HEIF/HEIC (mit `iloc` v0/v1/v2, `construction_method` 0 und 1, `iinf` v0/v1, `infe` v2/v3, `MAX_XMP_BYTES`-Limit und `Cleanup`).
- **Verlustfreies HEIF/HEIC-Writeback (`src/pipeline/writeback.rs`):** Aktualisierung/Einfügen des ISOBMFF-XMP-Items (`mime` `application/rdf+xml` + `cdsc`-Referenz auf `pitm`) sowie des `Exif`-Items für `Copyright` (`0x8298`), unter vollständigem Byte-Erhalt der ursprünglichen HEVC-`mdat`-Box und atomarem Schreiben.
- **Dokumentation:** Aktualisierung von `README.md` und `CHANGELOG.md`.

## Nicht-Ziele

- HEVC-Neukodierung oder Einbindung von `libheif`/`gexiv2`.
- XMP-Sidecar-Dateien außerhalb des Containers.
- Writeback für AVIF, TIFF oder BMP.

## Akzeptanzkriterien

- **AC-1** `metadata` extrahiert XMP aus dem ISOBMFF-`mime`-Item (`application/rdf+xml`) von HEIF/HEIC-Dateien, wendet `Cleanup` und die `MAX_XMP_BYTES`/`MAX_TAGS`-Grenzen an und erkennt `dc:description`, `dc:rights`, `xmp:CreateDate` sowie sonstige XMP-Tags.
- **AC-2** Mit `--write-original` oder `[writeback].enabled = true` schreibt `writeback` Adressdaten (englisch + lokal), Zeitzone, Länderflagge (`Cca2`/`Cca3`/`Capital`/`FlagUnicode`), Keywords, Bildbeschreibung, Copyright (EXIF + XMP) und Wetter verlustfrei und atomar in HEIF/HEIC zurück, ohne die dekodierten HEVC-Pixeldaten zu verändern.
- **AC-3** Bei `overwrite = false` bleiben bestehende fremde und vorhandene Ziel-Tags in HEIF/HEIC erhalten (Keywords dedupliziert ergänzt); bei `overwrite = true` / `--write-overwrite` werden Ziel-Tags namespace-genau aktualisiert.
- **AC-4** Ein Folgelauf auf derselben HEIF/HEIC-Datei liest zurückgeschriebene `dc:description`, `dc:rights` und XMP-Tags über `metadata` wieder ein (kein erneuter VLM-Aufruf).
- **AC-5** Fehlerhafte/abgeschnittene ISOBMFF-Boxen und Symlinks lassen das HEIF/HEIC-Original bytegleich und erzeugen eine nicht-fatale Warnung ohne Abbruch; `SCHEMA_VERSION` bleibt `1` und `STAGE_ORDER` unverändert.

## Entscheidungen zur Umsetzung

[ADR 0019](../adr/0019-heif-xmp-writeback.md) legt das reine Rust-ISOBMFF-Verfahren fest und ist vor dem Merge zu entscheiden (`status: accepted`).
