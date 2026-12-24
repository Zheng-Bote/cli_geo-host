# feat: Kern — Fotos auswerten und Thumbnails erzeugen

## Intent

Ein Aufruf von `flagged_thumbs <Foto oder Ordner>` schreibt je Foto eine JSON-Datei und, bei `--no-redact`, Thumbnails in den Unterordner `web`. Das ersetzt für diesen Zweck Wasm-Laufzeit, Plugins und Datenbank von `wasm_geo-host`.

## Feature slug

`core-pipeline`

## Scope

`Cargo.toml`, `src/**`, `tests/**`, `data/**`, `tools/**`, `NOTICE`, `LICENSE`. Pipeline in fester Reihenfolge: `metadata`, `image-convert`, `reversegeo`, `countryflag`, `timeline`, `thumbnail`.

## Extension point

Neue Stufen kommen an ihren festen Platz in `STAGE_ORDER` (Tech Spec, Abschnitt Reihenfolge).

## Constitution check (`constitution.md`)

- [x] **Architecture:** Schichten und Richtung laut Tech Spec.
- [x] **Security:** Netzzugriff nach ADR 0003, sonst keine neuen Zugriffe.
- [x] **No data loss:** Originale werden nur gelesen, Ausgaben atomar geschrieben.
- [ ] **Standards:** wird mit der Umsetzung geprüft.
- [x] **Dependencies:** ADR 0001, 0003, 0004 und 0005.
- [x] **ADR:** 0001 bis 0005 sind angenommen.

## Acceptance criteria

AC-1 bis AC-30 stehen im PRD `docs/prd/core-pipeline.md`. Jedes Kriterium hat mindestens einen Test mit `// core-pipeline AC-<n>: …`.

## Out of scope

Texterkennung, Gesichter, Schwärzung, KI-Tags, Duplikate, Wetter, Datenbank, Server und Konfigurationsdatei.

## Definition of done

- [ ] Builds und Tests laufen auf allen unterstützten Plattformen.
- [ ] `sdd gate pre-merge` läuft lokal und in der CI ohne Fehler.
- [ ] README und CHANGELOG sind aktuell.
