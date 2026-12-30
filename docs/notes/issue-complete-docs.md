# docs: README.md, Architekturdiagramm, CHANGELOG und NOTICE komplettieren

## Intent

Nach Abschluss der Features `online-services`, `pipeline-config`, `metadata-writeback`, `photo-description` und `clip-fp16-model` (ADRs 0011–0016) werden `README.md`, `CHANGELOG.md` und `NOTICE` gegen den verifizierten Code-Stand komplettiert und um das Editorial-Architektur-SVG (`docs/diagrams/architecture.svg`) ergänzt.

## Scope

`README.md`, `docs/diagrams/architecture.svg`, `CHANGELOG.md`, `NOTICE`.

## Prüfungen

- [x] `python3 .agents/skills/project-docs/scripts/verify_geometry.py docs/diagrams/architecture.svg` (`0 findings`)
- [x] `doc-gate --dir . --all` (`PASS`, 0 Warnungen/Fehler)
- [x] `cargo test --test tags_test fp16_docs_and_schema_consistent` bestanden
- [x] `sdd lint` (`0 error, 0 warn, 0 info`)
