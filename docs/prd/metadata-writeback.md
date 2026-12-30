---
feature: metadata-writeback
status: draft
archive-after:
touches:
  - constitution.md
  - src/**
  - tests/**
  - flagged_thumbs.toml.example
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — Verlustfreies Opt-in-Zurückschreiben von Metadaten ins Original (`metadata-writeback`)

## Problem

Ermittelte Adressdaten (in Landessprache und Englisch), Zeitzonen, Länderflaggen und Schlagwörter stehen bislang nur in den JSON-Dateien im Unterordner `web/`. Bildverwaltungen und andere Werkzeuge (wie `reverse-geocoder` oder `wasm_geo-host`) lesen diese Angaben jedoch aus den XMP- und IPTC-Metadaten der Bilddatei selbst.

## Ziel

Auf ausdrücklichen Wunsch (Opt-in per `--write-original` oder `[writeback].enabled = true` in `flagged_thumbs.toml`) schreibt `flagged_thumbs` ausgewählte Metadaten verlustfrei und atomar ins Originalfoto zurück:

```sh
flagged_thumbs --write-original fotos/
```

Standardmäßig bleibt das Zurückschreiben abgeschaltet; ohne Opt-in bleiben Originale bytegleich.

## Nutzer

- Personen, die Ortsnamen, Zeitzone, Länderflagge und Schlagwörter direkt in ihren Originalfotos dauerhaft ablegen möchten, ohne Bildqualität durch Neukodierung zu verlieren.

## Umfang

### Konfiguration (`[writeback]`) und Option

| Einstellung / Option | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `--write-original` (CLI) | aus | aktiviert das Zurückschreiben ins Original (überschreibt `[writeback].enabled = false`) |
| `[writeback].enabled` | `false` | Opt-in in `flagged_thumbs.toml` |
| `[writeback].address` | `true` | schreibt Adressdaten (englisch + lokal) in XMP (und bei JPEG auch IPTC) |
| `[writeback].timezone` | `true` | schreibt bekannte Zeitzone nach `Xmp.photoshop.Timezone` |
| `[writeback].country_flag` | `true` | schreibt Kontinent, Ländercode und Flaggen-Emoji nach XMP |
| `[writeback].keywords` | `true` | schreibt `ai-tagging`-Schlagwörter nach `Xmp.dc.subject` (und bei JPEG IPTC `Keywords`) |
| `[writeback].overwrite` | `false` | `false`: bestehende Tags im Original bleiben erhalten (Keywords werden dedupliziert ergänzt); `true`: bestehende Ziel-Tags werden aktualisiert |

### Unterstützte Formate

- **JPEG:** verlustfreies Schreiben in APP1-XMP und APP13-Photoshop-IPTC (EXIF, ICC-Profil und Bilddaten bleiben bytegleich).
- **PNG:** verlustfreies Schreiben in einen XMP-`iTXt`-Chunk (`XML:com.adobe.xmp`; Bild- und Farbprofil-Chunks bleiben bytegleich).
- **WebP:** verlustfreies Schreiben in einen RIFF-`XMP `-Chunk (Bilddaten bleiben bytegleich).
- **Andere Formate** (HEIC/HEIF, AVIF, TIFF, BMP): bleiben bytegleich und erhalten eine Warnung (`writeback_unsupported_format`), ohne dass das Foto fehlschlägt.

### Geschriebene Felder (kompatibel zu `reverse-geocoder`)

- **Adresse:** `photoshop:Country`, `photoshop:State`, `photoshop:City`, `photoshop:CountryLocal`, `photoshop:StateLocal`, `photoshop:CityLocal`, `dc:AddressEnglish`, `dc:AddressLocal`, `dc:CountryCode` (XMP) sowie bei JPEG IPTC `City` (`2:90`), `Province-State` (`2:95`), `Country-PrimaryLocationCode` (`2:100`), `Country-PrimaryLocationName` (`2:101`).
- **Flagge/Land:** `photoshop:Continent`, `photoshop:Cca2`, `photoshop:FlagUnicode` (XMP).
- **Zeitzone:** `photoshop:Timezone` (XMP), nur wenn bekannt (`!= "unknown"`).
- **Keywords:** `dc:subject` (`rdf:Bag` in XMP) und bei JPEG IPTC `Keywords` (`2:25`).

## Nicht-Ziele

- Schreiben in HEIC/HEIF, AVIF, TIFF oder BMP.
- Bild-Neukodierung oder Änderung von EXIF-Aufnahmedaten/GPS-Koordinaten im Original.
- Einbindung von `gexiv2` (GPL/C++) oder Aufruf externer Programme (`exiftool`).
- Generieren fehlender Bildbeschreibungen (eigenes Feature `photo-description`, Teil 3).
- Standardmäßiges Aktivieren des Original-Schreibens.

## Akzeptanzkriterien

- **AC-1** Ohne `--write-original` und ohne `[writeback].enabled = true` bleiben alle Originale bytegleich.
- **AC-2** Mit `--write-original` oder `[writeback].enabled = true` werden bei JPEG Adressdaten (englisch + lokal), Zeitzone, Kontinent/Ländercode/Flaggen-Emoji und Schlagwörter verlustfrei in XMP und IPTC geschrieben und beim erneuten Lesen durch `metadata` vollständig wiedergefunden; EXIF und Bilddaten ab SOS bleiben bytegleich.
- **AC-3** Bei PNG und WebP werden dieselben Angaben verlustfrei im XMP-Chunk gespeichert, ohne die dekodierten Pixeldaten zu verändern.
- **AC-4** Bei `overwrite = false` (Vorgabe) werden bestehende fremde und vorhandene Ziel-Tags im Original bewahrt und bestehende Keywords dedupliziert ergänzt; bei `overwrite = true` werden vorhandene Ziel-Tags aktualisiert.
- **AC-5** Die Einzelschalter `address`, `timezone`, `country_flag` und `keywords` steuern getrennt, welche Gruppen geschrieben werden; unbekannte Zeitzonen (`"unknown"`) werden nie geschrieben.
- **AC-6** Nicht unterstützte Formate (z. B. TIFF oder AVIF) bleiben bytegleich und melden eine Warnung `writeback_unsupported_format`, ohne dass das Foto fehlschlägt.
- **AC-7** Symbolische Links als Original werden nicht überschrieben (Warnung, Ziel bleibt bytegleich); das Schreiben in echte Originale erfolgt atomar im selben Verzeichnis unter Erhalt der Dateiberechtigungen.
- **AC-8** Das JSON unter `web/` behält Schemaversion `1`, bleibt weiterhin bereinigt (keine Seriennummern/exakten GPS-Koordinaten), und `STAGE_ORDER` bleibt unverändert.

## Entscheidungen zur Umsetzung

Vor der Umsetzung ist [ADR 0014](../adr/0014-original-metadata-writeback.md) zu entscheiden (`status: accepted`), einschließlich der Anpassung von `constitution.md` (_Security_ 1 und 2).
