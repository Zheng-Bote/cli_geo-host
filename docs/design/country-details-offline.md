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
---

# Tech Spec — Erweiterte Offline-Länderdaten (`country-details-offline`)

Setzt [`docs/prd/country-details-offline.md`](../prd/country-details-offline.md) um. Es gilt [ADR 0018](../adr/0018-country-details-offline.md) in Ergänzung zu [ADR 0002](../adr/0002-offline-geodata.md) und [ADR 0014](../adr/0014-original-metadata-writeback.md).

## Architektur & geänderte Module

| Pfad | Aufgabe |
| :--- | :--- |
| `tools/geodata-import/src/countries.rs` | Liest zusätzlich `countryInfo.txt` (Spalten `0` ISO2, `1` ISO3/`cca3`, `5` Capital, `10` CurrencyCode, `15` Languages), validiert Formate und schreibt `data/countries.tsv` atomar mit 8 Spalten |
| `data/countries.tsv` | Neu erzeugt (250 Länder, 8 Spalten, SHA-256 `bc9add394191d92803b93cdd82e07de83225187d9b5d0ea1d404fb8b9bdfe32a`) |
| `src/model/record.rs` | `CountryRecord` ergänzt um `cca3`, `capital`, `currency_code` (`Option<String>`) und `languages` (`Vec<String>`) mit `#[serde(default, skip_serializing_if = ...)]` |
| `src/stages/countryflag.rs` | `CountryInfo` und `lookup_country` auf 8 Spalten erweitern; `CountryFlag::run` befüllt alle neuen Felder (leere Spalten bleiben `None` / leer) |
| `src/pipeline/writeback.rs` | `MetadataPatch` ergänzt um `cca3` und `capital`; unter `cfg.country_flag` Ausgabe nach `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` |

`STAGE_ORDER` und Schichtgrenzen bleiben unverändert.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `tools/geodata-import/src/countries.rs`, `data/countries.tsv` | `country_test::countries_tsv_sha256_and_extended_fields_complete` & `geodata-import::countries_test` |
| AC-2 | `src/stages/countryflag.rs`, `src/model/record.rs` | `country_test::country_record_includes_details_and_omits_absent_fields` |
| AC-3 | `src/pipeline/writeback.rs` | `writeback_test::country_flag_writeback_writes_cca3_and_capital` |
| AC-4 | `src/model/record.rs`, `NOTICE`, `README.md`, `CHANGELOG.md` | `country_test::country_details_keep_schema_v1_stage_order_and_notice` |
