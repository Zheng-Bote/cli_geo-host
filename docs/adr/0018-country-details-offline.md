---
status: accepted
date: 2026-12-31
supersedes: []
references:
  - constitution.md
  - docs/adr/0002-offline-geodata.md
  - docs/adr/0014-original-metadata-writeback.md
---

# ADR 0018 — Erweiterte Offline-Länderdaten (`cca3`, `capital`, Währungscode, Sprachen) aus GeoNames `countryInfo.txt`

## Kontext

[ADR 0002](0002-offline-geodata.md) bettet `data/countries.tsv` (Unicode CLDR 49.1: `code`, `name`, `continent`, `region`) sowie `data/places.bin` (GeoNames CC BY 4.0) direkt ins Programm ein. Im JSON (`web/<name>.json`) und beim Original-Writeback ([ADR 0014](0014-original-metadata-writeback.md)) fehlten bislang jedoch häufig genutzte Länderangaben wie ISO 3166-1 alpha-3 (`cca3`), Hauptstadt (`capital`, für `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` kompatibel zu `reverse-geocoder`), Währungscode (`currency_code`) und Sprachen (`languages`).

Eine Prüfung externer Länder-APIs (z. B. REST Countries API v5) ergab, dass deren Nutzungsbedingungen Bulk-Dumps und Offline-Weiterverteilung verbieten und Caching auf maximal 3 Tage begrenzen; zudem wäre ein API-Key nötig. Demgegenüber enthält GeoNames `countryInfo.txt` (CC BY 4.0, bereits über ADR 0002 zugelassen) alle vier Felder für sämtliche 250 Ländercodes in `data/countries.tsv` (einschließlich `XK`).

## Varianten

| Variante | Bewertung |
| :--- | :--- |
| **`data/countries.tsv` offline aus CLDR 49.1 + GeoNames `countryInfo.txt` (CC BY 4.0) erweitern** | vollständig offline, kein API-Key, keine 3-Tage-Cache-Grenze, kein neuer Online-Dienst, keine neue Abhängigkeit, deterministisch über `tools/geodata-import` reproduzierbar, nur ~5 KB mehr Dateigröße |
| Online-Abfrage gegen REST Countries API v5 | benötigt API-Key, Netzverbindung, Rate-Limit- und 3-Tage-TTL-Verwaltung; kein Offline-Dump erlaubt |
| Manuell gepflegte Zusatztabelle | fehleranfällig und widerspricht ADR 0002 |

## Entscheidung

1. **Erweiterung von `data/countries.tsv`.** `tools/geodata-import` (`countries.rs`) kombiniert die drei Unicode-CLDR-49.1-Dateien (`supplementalData.xml`, `en.xml`, `region.xml`) mit GeoNames `countryInfo.txt` (CC BY 4.0, SHA-256 `79f8f59ea01cbb40438bf1856dd6c2ff201f03f8fc72d0530b2646aaf603ef04`, Stand 2026-12-31) zu acht tabulatorgetrennten Spalten: `code`, `name`, `continent`, `region`, `cca3`, `capital`, `currency_code`, `languages`.
2. **Prüfsumme.** Die erzeugte `data/countries.tsv` (250 Länder, 13,5 KB) ist festgelegt auf SHA-256 `bc9add394191d92803b93cdd82e07de83225187d9b5d0ea1d404fb8b9bdfe32a`. Ein Test in `tests/country_test.rs` prüft diesen Wert.
3. **Keine erfundenen Werte.** Fehlende Angaben einzelner Gebiete in `countryInfo.txt` (z. B. `AQ` Antarktis ohne Hauptstadt/Währung/Sprachen, `BV`/`HM` ohne Hauptstadt/Sprachen) bleiben in `data/countries.tsv` leer und werden im JSON und XMP weggelassen (_Strikte Regeln_ 2).
4. **JSON (`schema_version = 1`, rein additiv).** `CountryRecord` ergänzt die optionalen Felder `cca3`, `capital`, `currency_code` und `languages` (`Vec<String>`, weggelassen wenn leer).
5. **Original-Writeback ([ADR 0014](0014-original-metadata-writeback.md)).** Bei aktiviertem `[writeback]` und `[writeback].country_flag = true` schreibt `writeback.rs` zusätzlich `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` (sofern vorhanden) verlustfrei in JPEG, PNG und WebP.
6. **Lizenzen.** `NOTICE` nennt neben Unicode CLDR 49.1 auch GeoNames `countryInfo.txt` (CC BY 4.0) als Datenquelle für `data/countries.tsv`.

## Konsequenzen

**Positiv**

- Vollständige Offline-Länderdaten (`cca3`, `capital`, `currency_code`, `languages`) ohne Netz, ohne API-Key und ohne Laufzeit-Overhead.
- `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` sind direkt kompatibel zu `reverse-geocoder`.
- Keine neue Cargo-Abhängigkeit, keine Verfassungsänderung.

**Negativ**

- Das eingebettete `data/countries.tsv` wächst um rund 5 KB (von 8,8 KB auf 13,5 KB).
- Währungscodes oder Hauptstadt-Änderungen werden wie `places.bin` erst bei einer bewussten Datenaktualisierung über `tools/geodata-import` nachgezogen.

**Verfassung:** Keine Regel ändert sich.
