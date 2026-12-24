# fix: Unsichere Lesungen nicht als Text ausgeben

## Intent

An echten Fotos liest die Texterkennung in Laub, Mauerwerk und Möbeln einzelne Zeichen, die als Text im JSON landen. Lesungen unter 0,5 Sicherheit sollen dort nicht mehr stehen. Für Kennzeichen zählt weiterhin jede Lesung.

## Feature slug

`privacy-redaction` (Korrektur, kein neues PRD)

## Scope

`src/stages/ocr_text.rs`, `tests/text_test.rs`, PRD und Tech Spec `privacy-redaction`, `README.md`, `CHANGELOG.md`.

## Extension point

Keiner; die Stufe `ocr-text` bleibt an ihrem Platz.

## Constitution check (`constitution.md`)

- [x] **Architecture:** unverändert.
- [x] **Security:** Kennzeichen werden unverändert erkannt und geschwärzt.
- [x] **No data loss:** unverändert.
- [x] **Standards:** Format, `clippy` und Tests ohne Fehler.
- [x] **Dependencies:** keine neuen.
- [x] **ADR:** nicht nötig.

## Acceptance criteria

- [x] AC-13 des PRD `privacy-redaction`: `text_test::uncertain_readings_only_count_as_plates`

## Out of scope

Gesichter von der Seite erkennen. README und PRD nennen sie jetzt als Grenze.

## Definition of done

- [x] README und CHANGELOG sind aktuell.
- [ ] `sdd gate pre-merge` läuft lokal und in der CI ohne Fehler.
