# docs: README.md, Architekturdiagramm, CHANGELOG und NOTICE komplettieren

Closes #<Issue-Nummer>

## Zusammenfassung

Synchronisiert die Projektdokumentation vollständig gegen den verifizierten Code-Stand auf `main` und alle akzeptierten ADRs (0001–0016):

- **`docs/diagrams/architecture.svg` (neu):** Offline-Editorial-Architektur-SVG (englisch beschriftet, 9 Knoten, 3 Zonen, 0 Kreuzungen, 0 `verify_geometry.py`-Befunde) eingebettet in `README.md`.
- **`README.md`:**
  - Einleitungs- und Schwärzungstext auf Standard `blur` (ADR 0013) und Opt-in-Writeback (ADR 0014) aktualisiert.
  - Quickstart um `--config`, `--offline`, `--describe` und `--write-original` erweitert.
  - Vollständige Abschnitte für **Konfiguration (`flagged_thumbs.toml`)** (Suchreihenfolge, alle 9 TOML-Abschnitte, Umgebungsvariablen), **Zeitzone und Wetter**, **Bildbeschreibungen (`--describe`)** (oMLX/Ollama) und **Metadaten-Writeback (`--write-original`)** ergänzt.
  - JSON-, Datenschutz-/Netz-, Datenquellen- und Referenz-Links (inkl. `docs/prd/clip-fp16-model.md`, `constitution.md`, `flagged_thumbs.toml.example`) vervollständigt.
- **`CHANGELOG.md`:** Hinweise zu Originaldateien und `Bekannte Grenzen` präzisiert.
- **`NOTICE`:** FP16-CLIP-Download (ADR 0016), `[weather].enabled` und optionale lokale VLM-Server (oMLX/Ollama, ADR 0015) nachgezogen.

## Prüfungen

| Prüfung | Ergebnis |
| :--- | :--- |
| `verify_geometry.py docs/diagrams/architecture.svg` | bestanden (`0 findings`, strikt offline) |
| `doc-gate --dir . --all` | bestanden (`110` Markdown + `1` SVG, 0 Fehler/Warnungen) |
| `cargo test --test tags_test fp16_docs_and_schema_consistent` | bestanden |
| `sdd lint` | bestanden (`0 error, 0 warn, 0 info`) |
