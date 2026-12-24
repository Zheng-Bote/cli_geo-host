# feat: Gesichter und Kennzeichen in Thumbnails schwärzen

## Intent

Ohne `--no-redact` entstehen bisher keine Thumbnails, mit `--no-redact` sind Gesichter und Kennzeichen sichtbar. Künftig entstehen Thumbnails, in denen erkannte Gesichter und Kennzeichen verpixelt sind. Erkannte Texte und die Anzahl der Gesichter und Kennzeichen stehen im JSON.

## Feature slug

`privacy-redaction`

## Scope

`Cargo.toml`, `src/**`, `tests/**`, `data/models/**`, `NOTICE`, `README.md`, `CHANGELOG.md`. Neue Stufen: `ocr-text`, `face-detection`, `privacy-redact`.

## Extension point

Die Stufen stehen an ihrem festen Platz in `STAGE_ORDER`, zwischen `timeline` und `thumbnail`.

## Constitution check (`constitution.md`)

- [x] **Architecture:** Schichten und Richtung laut Tech Spec; nur `src/stages/vision/` nutzt `rten`.
- [x] **Security:** Erkennung ganz auf dem eigenen Rechner; kein neuer Zugriff auf Netz oder Dateien.
- [x] **No data loss:** Originale werden nur gelesen, Ausgaben atomar geschrieben.
- [x] **Standards:** Format, `clippy` und Tests ohne Fehler.
- [x] **Dependencies:** `rten` nach ADR 0006, Modelle nach ADR 0007.
- [x] **ADR:** 0006 und 0007 sind angenommen.

## Acceptance criteria

AC-1 bis AC-20 stehen im PRD `docs/prd/privacy-redaction.md`. Jedes Kriterium hat mindestens einen Test mit `// privacy-redaction AC-<n>: …`.

## Out of scope

Personen wiedererkennen, Positionen im JSON, geschwärzte Bilder in voller Größe, Kennzeichen in Metadaten.

## Definition of done

- [ ] Builds und Tests laufen auf allen unterstützten Plattformen.
- [ ] `sdd gate pre-merge` läuft lokal und in der CI ohne Fehler.
- [x] README und CHANGELOG sind aktuell.
