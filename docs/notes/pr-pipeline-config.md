# feat: Konfigurierbare Modelle, Schlagwörter, Wetter und Schwärzung

Closes #<Issue-Nummer>

## Inhalt

- **Modellpfade (`[models]`):** optionales Modellverzeichnis (`dir`) sowie optionale Einzelpfade für CLIP (`tag_model`, überschreibbar per `--tag-model`), YuNet (`face_model`) und PP-OCRv5 (`ocr_det_model`, `ocr_rec_model`, `ocr_rec_config`). Externe Dateien werden auf Größe und SHA-256 (ADR 0007 / ADR 0008) geprüft; ohne Angabe nutzen YuNet und PP-OCRv5 weiter die eingebetteten Modelle (ADR 0013).
- **Schlagwörter (`[ai_tagging]`):** `enabled` (Vorgabe `true`), `min_confidence` (Vorgabe `0.10`) und `max_tags` (Vorgabe `5`). Bei `enabled = false` wird CLIP nicht geladen und es erscheint kein Hinweis auf eine fehlende Modelldatei.
- **Wetter (`[weather]`):** `enabled` (Vorgabe `false`, wie `--weather`; `--offline` hat Vorrang).
- **Schwärzung (`[privacy_redact]`):** `enabled` (Vorgabe `true`, überschreibbar per `--no-redact`), `style` (**Vorgabe `"blur"`**, außerdem `"pixelate"` und `"blackout"`), `block_size` (**Vorgabe `16`**, `2..=128`), `blur_sigma` (Vorgabe `24.0`, `1.0..=100.0`), `redact_faces` und `redact_plates`.
- **Beispielkonfiguration:** `flagged_thumbs.toml.example` ergänzt und per Test validiert.

## Hinweise für das Review

- Keine neuen Abhängigkeiten (`image::imageops::blur` war bereits in `image` 0.25 enthalten) und keine Verfassungsänderung nötig.
- Bestehende Tests in `tests/redaction_test.rs` und `tests/text_test.rs` wurden an den neuen Standardstil `blur` (und expliziten `pixelate`-Test mit `block_size = 16`) angepasst.
- Dies ist Teil 1 von 3 der Pipeline-Erweiterungen; Original-Metadaten-Writeback (`metadata-writeback`) und Bildbeschreibungen per oMLX/Ollama (`photo-description`) folgen in getrennten PRs.

## Verification

| Check | Status | Detail |
| :--- | :--- | :--- |
| `cargo fmt --all --check` | **PASS** | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** | ok |
| `cargo test --workspace` | **PASS** | ok (inkl. `pipeline_config_test` AC-1–10, `redaction_test`, `text_test`) |
| `sdd gate pre-merge` | **PASS** | 0 error, 0 warn, 0 info |
