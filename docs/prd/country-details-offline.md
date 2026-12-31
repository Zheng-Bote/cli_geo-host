---
feature: country-details-offline
status: draft
archive-after:
touches:
  - data/countries.tsv
  - tools/geodata-import/**
  - src/model/record.rs
  - src/stages/countryflag.rs
  - src/pipeline/writeback.rs
  - tests/country_test.rs
  - tests/writeback_test.rs
  - NOTICE
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — Erweiterte Offline-Länderdaten (`country-details-offline`)

## Problem

`countryflag` liefert bislang nur `code` (ISO alpha-2), `name`, `flag_emoji`, `continent` und `region` aus Unicode CLDR 49.1. Für vollständige Länderangaben im JSON (`web/<name>.json`) und im XMP-Writeback (insbesondere `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` nach Vorbild von `reverse-geocoder`) fehlen `cca3`, `capital`, `currency_code` und `languages`.

## Ziel

`data/countries.tsv` wird über `tools/geodata-import` deterministisch um `cca3`, `capital`, `currency_code` und `languages` aus GeoNames `countryInfo.txt` (CC BY 4.0) erweitert — vollständig offline, ohne API-Key und ohne Netzabfrage. `countryflag` übernimmt die neuen Felder additiv ins JSON (`schema_version = 1`), und `writeback` schreibt `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` optional verlustfrei ins Original.

## Nutzer

- Nutzer von `flagged_thumbs`, die ISO-Alpha-3-Codes, Hauptstädte, Währungscodes und Landessprachen im JSON sowie `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` in ihren Originalfotos ohne Online-Länder-API benötigen.

## Umfang

- **Datensatz (`data/countries.tsv` & `tools/geodata-import`):** 8 Spalten (`code`, `name`, `continent`, `region`, `cca3`, `capital`, `currency_code`, `languages`), deterministisch erzeugt aus Unicode CLDR 49.1 + GeoNames `countryInfo.txt`, mit festgelegter SHA-256-Prüfsumme.
- **JSON (`CountryRecord`, `schema_version = 1`):** Additive optionale Felder `cca3`, `capital`, `currency_code` und `languages` (`Vec<String>`, weggelassen wenn leer).
- **Writeback (`[writeback].country_flag = true`):** `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` für JPEG, PNG und WebP (unter Beachtung von `overwrite`, ohne leere Tags).
- **Dokumentation:** `NOTICE`, `README.md`, `CHANGELOG.md`, `tools/geodata-import/README.md`.

## Nicht-Ziele

- Online-Abfragen an `restcountries.com` oder andere externe Länder-APIs.
- API-Key-Verwaltung oder Erhöhung der JSON-Schemaversion.
- Erfinden fehlender Werte für unbewohnte Gebiete (z. B. `AQ` Antarktis).

## Akzeptanzkriterien

- **AC-1** `tools/geodata-import` erzeugt `data/countries.tsv` deterministisch aus Unicode CLDR 49.1 und GeoNames `countryInfo.txt` mit allen 8 Spalten; ein Test prüft die SHA-256-Prüfsumme (`bc9add394191d92803b93cdd82e07de83225187d9b5d0ea1d404fb8b9bdfe32a`) und Vollständigkeit für alle 250 Codes inkl. `XK`.
- **AC-2** `countryflag` liefert `cca3`, `capital`, `currency_code` und `languages` im `CountryRecord` (`web/<name>.json`); Gebiete ohne Hauptstadt, Währungscode oder Sprachen (z. B. `AQ`) lassen diese Felder im JSON weg.
- **AC-3** Bei aktivem Writeback (`[writeback].enabled = true` und `[writeback].country_flag = true`) werden `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` verlustfrei in JPEG, PNG und WebP geschrieben (unter Beachtung von `overwrite` und ohne leere Tags bei fehlender Hauptstadt).
- **AC-4** `SCHEMA_VERSION` bleibt `1`, `STAGE_ORDER` bleibt unverändert, und `NOTICE`, `README.md` sowie `CHANGELOG.md` dokumentieren die erweiterten Felder und die GeoNames-`countryInfo.txt`-Herkunft.

## Entscheidungen zur Umsetzung

[ADR 0018](../adr/0018-country-details-offline.md) legt Format, Datenquelle und SHA-256 von `data/countries.tsv` sowie die XMP-Felder `photoshop:Cca3` und `photoshop:Capital` fest und ist vor dem Merge zu entscheiden (`status: accepted`).
