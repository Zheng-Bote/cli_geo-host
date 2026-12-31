---
feature: geocode-xyz-and-local-places
status: draft
archive-after:
touches:
  - src/pipeline/geocode_xyz.rs
  - src/pipeline/geocoder.rs
  - src/pipeline/state.rs
  - src/pipeline/run.rs
  - src/pipeline/mod.rs
  - src/stages/ports.rs
  - src/stages/reversegeo.rs
  - src/model/mod.rs
  - src/model/settings.rs
  - src/config.rs
  - src/cli.rs
  - tests/geocode_xyz_test.rs
  - tests/config_test.rs
  - flagged_thumbs.toml.example
  - README.md
  - CHANGELOG.md
  - NOTICE
  - docs/notes/**
---

# PRD — Optionaler `geocode.xyz`-Dienst und lokale Ortsnamen bei Nominatim (`geocode-xyz-and-local-places`)

## Problem

1. Fällt Nominatim aus, erreicht das Limit oder möchte der Nutzer Adresse und Zeitzone über einen einzigen Dienst mit eigenem API-Key beziehen, gibt es keinen optionalen Zweitdienst.
2. Außerhalb des 25-km-Radius von `places.bin` fragt Nominatim nur `accept-language=en` ab, sodass `local_city`, `local_region`, `local_country` und `address_local` leer bleiben.

## Ziel

Einen optionalen `geocode.xyz`-HTTPS-Dienst (`[geocode_xyz]`, Opt-in) für Adresse + IANA-Zeitzone in einem Aufruf bereitstellen und Nominatim um lokale Ortsnamen (kostenlos für englischsprachige Länder, opt-in `fetch_local_names` für übrige Länder) erweitern.

## Nutzer

- Nutzer mit eigenem `geocode.xyz`-API-Key, die einen zuverlässigen Fallback (oder Primär-Online-Dienst) für Adresse und Zeitzone wünschen, sowie Nutzer, die auch außerhalb von `places.bin` vollständige lokale Adressen (`address_local`) benötigen.

## Umfang

- **Optionaler `geocode.xyz`-Client (`src/pipeline/geocode_xyz.rs`):** HTTPS-only, `moreinfo=1` (Adresse + IANA-Zeitzone), `UK` → `GB`, HTTP-200-Fehlerbehandlung (`006`/`008`), `delay_seconds >= 1.0`, `daily_limit`, gemeinsamer `ServiceStateStore`, `FLAGGED_THUMBS_GEOCODE_XYZ_KEY`.
- **Fallback-/Primär-Kombination (`src/pipeline/run.rs`):** `geocode.xyz` nach `places.bin` als `fallback` (Vorgabe) oder `primary` für Orte und Zeitzonen; korrekte `source`/`attribution`-Angaben in `web/*.json`.
- **Nominatim-Lokalsprachen (`src/pipeline/geocoder.rs`):** Zero-Cost-Füllung für englischsprachige Länder aus `data/countries.tsv`, optional `[nominatim].fetch_local_names = true` für zweite gedrosselte/gecachte Abfrage in der Primärsprache.
- **Dokumentation:** `flagged_thumbs.toml.example`, `README.md`, `CHANGELOG.md`, `NOTICE`.

## Nicht-Ziele

- Neue Cargo-Abhängigkeiten oder Verfassungsänderungen.
- Standardmäßige Aktivierung von `geocode.xyz`.
- Änderung von `SCHEMA_VERSION` (`1`) oder `STAGE_ORDER`.

## Akzeptanzkriterien

- **AC-1** `[geocode_xyz]` validiert HTTPS-URL, `delay_seconds >= 1.0` für `geocode.xyz`, `daily_limit`, `role` (`fallback`/`primary`) und liest optional `FLAGGED_THUMBS_GEOCODE_XYZ_KEY`; der API-Key erscheint niemals in `web/*.json`, `cache.json` oder Warnungen.
- **AC-2** `GeocodeXyzClient` löst mit einem einzigen `moreinfo=1`-Aufruf Adresse (inkl. `UK` → `GB`) und IANA-Zeitzone auf, cacht beides im `ServiceStateStore`, sodass `timeline` die Zeitzone ohne zweiten Netzaufruf nutzt, und behandelt `error.code = "006"` (Block/Abbruch) sowie `"008"` (kein Ort) sauber.
- **AC-3** Fallback- und Primär-Kombination mit Nominatim/GeoNames greift nur nach `places.bin` und nie bei `--offline`; `location.place.source` und `timeline.timezone_source` nennen sauber `"geocode_xyz"` statt fälschlich OpenStreetMap.
- **AC-4** Nominatim füllt `local_*` und `address_local` für englischsprachige Länder (`data/countries.tsv`) ohne Zusatzanfrage und bei `[nominatim].fetch_local_names = true` für nicht-englischsprachige Länder per gedrosselter, gecachter Zweitabfrage mit `accept-language=<Primärsprache>` (bei Fehler/Limit mit Fallback auf Englisch).
- **AC-5** `SCHEMA_VERSION` bleibt `1`, `STAGE_ORDER` unverändert, `cache.json` bleibt abwärtskompatibel und `NOTICE` sowie `flagged_thumbs.toml.example` dokumentieren `geocode.xyz` und `fetch_local_names`.

## Entscheidungen zur Umsetzung

[ADR 0021](../adr/0021-geocode-xyz-and-local-places.md) legt den optionalen `geocode.xyz`-Dienst und die Nominatim-Lokalsprachen fest und ist vor dem Merge zu entscheiden (`status: accepted`).
