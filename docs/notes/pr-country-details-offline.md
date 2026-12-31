# feat: Offline-Länderdaten um cca3, capital, Währungscode und Sprachen erweitern

Closes #26

## Zusammenfassung

Setzt [ADR 0018](../adr/0018-country-details-offline.md), [PRD `country-details-offline`](../prd/country-details-offline.md) und [Tech Spec `country-details-offline`](../design/country-details-offline.md) um:

- **Offline-Datensatz (`data/countries.tsv` & `tools/geodata-import`):**
  - Kombiniert Unicode CLDR 49.1 (`supplementalData.xml`, `en.xml`, `region.xml`) mit GeoNames `countryInfo.txt` (CC BY 4.0, SHA-256 `79f8f59ea01cbb40438bf1856dd6c2ff201f03f8fc72d0530b2646aaf603ef04`) deterministisch zu 8 tabulatorgetrennten Spalten (`code`, `name`, `continent`, `region`, `cca3`, `capital`, `currency_code`, `languages`) für alle 250 Ländercodes inkl. `XK`.
  - Neue SHA-256 von `data/countries.tsv`: `bc9add394191d92803b93cdd82e07de83225187d9b5d0ea1d404fb8b9bdfe32a` (durch Test geprüft).
- **JSON (`CountryRecord`, `schema_version = 1`, rein additiv):**
  - Ergänzt `cca3`, `capital`, `currency_code` und `languages` (`Vec<String>`, weggelassen wenn leer). Gebiete ohne Hauptstadt/Währung/Sprachen (z. B. `AQ`) enthalten keine erfundenen oder leeren Felder.
- **Original-Writeback (`[writeback].country_flag = true`):**
  - Schreibt zusätzlich `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` verlustfrei in JPEG, PNG und WebP (kompatibel zu `reverse-geocoder`), unter Beachtung von `overwrite` und ohne leere Tags.
- **Dokumentation & Lizenzen:**
  - `NOTICE`, `README.md`, `CHANGELOG.md` und `tools/geodata-import/README.md` aktualisiert.

## Prüfungen

| Prüfung | Ergebnis |
| :--- | :--- |
| `cargo fmt --all --check` | bestanden |
| `cargo clippy --workspace --all-targets -- -D warnings` | bestanden |
| `cargo test --workspace` | bestanden (inkl. AC-1..AC-4 Tests in `country_test`, `writeback_test` und `geodata-import`) |
| `sdd gate pre-merge` | bestanden (0 Fehler, 0 Warnungen; ADR 0018 in `.sdd/adr-lock.json` gelockt) |
