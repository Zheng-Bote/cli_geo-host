---
feature: metadata-writeback-extensions
status: draft
archive-after:
touches:
  - src/**
  - tests/**
  - flagged_thumbs.toml.example
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — Metadaten-Vervollständigung und Writeback-Korrekturen (`metadata-writeback-extensions`)

## Problem

Im Praxiseinsatz mit `flagged_thumbs --write-original` und `--describe` traten fünf Unstimmigkeiten auf:

1. Es gibt keine Möglichkeit, einen Copyright-Hinweis per Kommandozeile (`--copyright`) oder `flagged_thumbs.toml` anzugeben und strukturiert ins JSON sowie (optional) nach EXIF, IPTC und XMP ins Original zu schreiben.
2. `address_english` und `address_local` (`Xmp.dc.AddressEnglish` / `Xmp.dc.AddressLocal`) fehlen im `web/<name>.json`.
3. `Xmp.photoshop.City`, `Country` und `State` bleiben im Original teils nicht-englisch, wenn fremde XMP-Namespaces mit gleichem Local-Name blockieren oder vorhandene lokalisierte Tags mit `overwrite = false` nicht ersetzt werden.
4. Ermittelte Wetterdaten (`--weather` / `[weather].enabled = true`) werden nur ins JSON, aber nicht ins Original zurückgeschrieben.
5. `Xmp.dc.description` fehlt in vielen Fotos im XMP (und VLM-Beschreibungen laufen nicht an), weil `metadata` jedes beliebige XMP-Tag unter `<rdf:Description>` fälschlich als bestehende Beschreibung erkennt und `writeback` Beschreibungen mit `source: "metadata"` aus EXIF/IPTC nicht nach XMP übernimmt.

## Ziel

Alle fünf Punkte werden konsistent, verlustfrei und ohne neue Abhängigkeiten behoben:

```sh
flagged_thumbs --copyright "© 2026 Beispiel" --weather --describe --write-original --write-overwrite fotos/
```

- Copyright landet bereinigt im JSON und (bei aktivem Writeback) in EXIF `Copyright` (`0x8298`), IPTC `CopyrightNotice` (`2:116`), XMP `dc:rights` und `plus:CopyrightOwner` (bei `overwrite = true` bzw. `--copyright` überschreibend).
- `address_english` und `address_local` stehen einheitlich in `location.place` im JSON und in `Xmp.dc.AddressEnglish` / `Xmp.dc.AddressLocal` im Original.
- XMP-Merging arbeitet streng namespace-genau; bei `overwrite = true` werden nicht-englische `Xmp.photoshop.City/State/Country` zuverlässig durch englische Ortsnamen ersetzt, ohne fremde Namespaces zu zerstören.
- Wetterdaten (`weather.status == "found"`) werden bei aktivem Writeback und `[writeback].weather = true` in den XMP-Namespace `Xmp.weather.*` geschrieben.
- Bildbeschreibungen werden korrekt von `rdf:Description` getrennt, bei Bedarf per VLM erzeugt und zuverlässig im JSON sowie als `Xmp.dc.description` (und JPEG IPTC `Caption-Abstract`) im Original abgelegt.

## Nutzer

- Fotografierende, die vollständige, einheitliche Metadaten (Copyright, englische + lokale Adressen, Bildbeschreibung, Wetter) sowohl in ihren `web/*.json`-Ausgaben als auch verlustfrei in ihren Originalfotos (JPEG, PNG, WebP) benötigen.

## Umfang

### Neue Optionen und Konfiguration

| Option / Schlüssel | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `--copyright <TEXT>` (CLI) | leer | setzt den Copyright-Hinweis für JSON und Writeback (überschreibt `[copyright].notice` und bestehende Copyright-Tags) |
| `--write-overwrite` (CLI) | aus | überschreibt `[writeback].overwrite = false` auf `true` |
| `[copyright].notice` | `""` | Standard-Copyright-Hinweis aus `flagged_thumbs.toml` |
| `[writeback].copyright` | `true` | schreibt Copyright bei aktivem Writeback nach EXIF, IPTC und XMP |
| `[writeback].weather` | `true` | schreibt ermittelte Wetterdaten bei aktivem Writeback nach XMP `weather:*` |

### JSON-Erweiterungen (`schema_version = 1`, rein additiv)

- `copyright`: `{ status, text?, source? }` (analog `description`, `source`: `"metadata" | "config" | "cli"`).
- `location.place.address_english` und `location.place.address_local`.

### Original-Writeback-Erweiterungen

- **Copyright:** EXIF `0x8298` (`Copyright`, JPEG APP1 `Exif\0\0`, PNG `eXIf`, WebP `EXIF`), JPEG IPTC `2:116` (`CopyrightNotice`), XMP `dc:rights` (`rdf:Alt`) und `plus:CopyrightOwner` (`plus:CopyrightOwnerName`).
- **Wetter (XMP-Namespace `xmlns:weather="https://flagged-thumbs.local/ns/weather/1.0/"`):** `weather:Hour`, `weather:TemperatureC`, `weather:Condition`, `weather:WmoCode`, `weather:Emoji`, `weather:HumidityPercent`, `weather:PrecipitationMm`, `weather:Source`, `weather:Attribution`, `weather:License`.
- **Namespace-genaues XMP-Merging:** `(namespace_uri, local_name)` statt bloßem Local-Name.
- **Bildbeschreibung:** Fehlerfreie Erkennung von `dc:description` (kein Fehlmatch auf `rdf:Description`) + XMP-Writeback auch für aus EXIF/IPTC übernommene Beschreibungen sowie XMP-Lesen aus PNG/WebP.

## Nicht-Ziele

- Schreiben in nicht unterstützte Formate (HEIC/HEIF, AVIF, TIFF, BMP).
- Erhöhung der JSON-Schemaversion (alle neuen JSON-Felder sind additiv und abwärtskompatibel).
- Neue Cargo-Abhängigkeiten oder C/C++-Bibliotheken (`gexiv2`/`exiv2`).

## Akzeptanzkriterien

- **AC-1** `--copyright <TEXT>` und `[copyright].notice` werden validiert, über `Cleanup` bereinigt und strukturiert unter `copyright` im JSON abgelegt (`source`: `"cli"`, `"config"` oder `"metadata"`). CLI `--copyright` überschreibt `[copyright].notice`.
- **AC-2** Bei aktivem Writeback (`[writeback].enabled = true` oder `--write-original`) und `[writeback].copyright = true` wird Copyright verlustfrei in EXIF (`0x8298`), JPEG-IPTC (`2:116`) und XMP (`dc:rights` + `plus:CopyrightOwner`) geschrieben; bestehende EXIF-Tags (Kamera, GPS, Aufnahmezeit) und Bilddaten bleiben erhalten. Bei `overwrite = true` oder `--copyright` werden vorhandene Copyright-Werte in EXIF, IPTC und XMP überschrieben.
- **AC-3** `location.place.address_english` und `location.place.address_local` stehen im `web/<name>.json` und stimmen mit `Xmp.dc.AddressEnglish` und `Xmp.dc.AddressLocal` im Original überein.
- **AC-4** XMP-Merging prüft streng nach `(namespace_uri, local_name)`: Ein vorhandenes Tag in einem fremden Namespace (z. B. `Iptc4xmpExt:City` oder `Iptc4xmpCore:CountryCode`) blockiert weder `photoshop:City` / `dc:CountryCode` noch wird es bei `overwrite = true` gelöscht; bei `overwrite = true` (oder `--write-overwrite`) werden nicht-englische `Xmp.photoshop.City`, `State`, `Country` und IPTC-Ortsfelder auf die englischen Namen aktualisiert, während `CountryLocal`, `StateLocal`, `CityLocal` erhalten bleiben.
- **AC-5** Bei aktivem Wetter (`--weather` oder `[weather].enabled = true`, `weather.status == "found"`) und aktivem Writeback (`[writeback].weather = true`) werden alle ermittelten Wetterfelder inkl. Quellenangabe nach `Xmp.weather.*` in JPEG, PNG und WebP geschrieben; bei `[writeback].weather = false` oder inaktivem Wetter werden keine `weather:*`-Tags geschrieben.
- **AC-6** Fotos mit bestehenden anderen XMP-Tags (unter `<rdf:Description>`, z. B. `photoshop:Country`, `xmp:CreatorTool`, `dc:format`), aber ohne `dc:description`, werden von `metadata` als `description.status = "none"` erkannt, rufen bei aktiviertem VLM den Dienst auf und schreiben die erzeugte Beschreibung sowohl ins JSON als auch als `Xmp.dc.description` (und JPEG IPTC `Caption-Abstract`) ins Original.
- **AC-7** Eine bereits in EXIF `ImageDescription` oder IPTC `Caption-Abstract` vorhandene Beschreibung wird bei `[writeback].enabled = true && [writeback].description = true` nach `Xmp.dc.description` ergänzt; bei PNG und WebP liest `metadata` geschriebenes XMP (`dc:description`, `dc:rights`, usw.) im Folgelauf wieder ein.
- **AC-8** `SCHEMA_VERSION` bleibt `1`, `STAGE_ORDER` bleibt unverändert, und `flagged_thumbs.toml.example` dokumentiert alle neuen Schlüssel (`[copyright]`, `[writeback].copyright`, `[writeback].weather`).

## Entscheidungen zur Umsetzung

[ADR 0017](../adr/0017-metadata-writeback-extensions.md) dokumentiert das XMP-Wetter-Schema, das Append-only-EXIF-Copyright-Writeback und das namespace-genaue XMP-Merging und ist vor dem Merge zu entscheiden (`status: accepted`).
