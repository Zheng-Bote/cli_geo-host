# feat: Generierung fehlender Bildbeschreibungen per oMLX und Ollama

Closes #<Issue-Nummer>

## Zusammenfassung

Setzt Teil 3 der Pipeline-Erweiterungen nach [ADR 0015](../adr/0015-local-vlm-photo-description.md), [PRD `photo-description`](../prd/photo-description.md) und [Tech Spec `photo-description`](../design/photo-description.md) um:

- **Konfiguration & CLI (`[description]` / `--describe`):**
  - Strenges Opt-in (`enabled = false` standardmäßig); `--describe` aktiviert die Generierung für den Lauf, `--offline` schaltet sie zuverlässig ab.
  - `backend = "auto"` wählt unter macOS **oMLX** (`http://127.0.0.1:8000`) und auf anderen Plattformen **Ollama** (`http://127.0.0.1:11434`); alternativ explizit `"omlx"` oder `"ollama"`.
  - `model` konfigurierbar (z. B. `Qwen3.5-9B-4bit` / `qwen2.5vl:7b`), leer = automatische Vision-Modellwahl über `/v1/models` (oMLX) bzw. `/api/tags` (Ollama) mit `OnceLock`-Caching pro Lauf.
  - Optionaler Bearer-Token über `[description].api_key` oder `FLAGGED_THUMBS_DESCRIPTION_API_KEY`.
  - URL-Prüfung (`validate_vlm_url`): `http://` ausschließlich für Loopback (`127.0.0.1`, `localhost`, `[::1]`), sonst zwingend `https://` ohne Zugangsdaten/Query/Fragment.
- **Bestehende Metadaten zuerst:** `metadata` liest vorhandene Beschreibungen aus EXIF `ImageDescription`, IPTC `Caption-Abstract` oder XMP `dc:description` (`source: "metadata"`) — vorhandene Beschreibungen werden nie überschrieben und lösen keinen VLM-Aufruf aus.
- **VLM-Client (`src/pipeline/description.rs`):** Keine neuen Crate-Abhängigkeiten; verkleinert das aufrechte Arbeitsbild (ohne Metadaten/Dateinamen) auf höchstens `max_dimension` px (Lanczos3), kodiert JPEG + Pure-Rust Base64 und parst strukturierte `photo_desc`-JSON-Antworten resilient (inkl. Markdown-Codeblock-Bereinigung und Klartext-Fallback).
- **Writeback-Integration:** Bei aktiviertem `[writeback]` und `[writeback].description = true` wird eine generierte Beschreibung verlustfrei nach XMP `dc:description` und (bei JPEG) IPTC `Caption-Abstract` geschrieben, sodass Folgeläufe sie direkt aus den Metadaten lesen.
- **Fehlertoleranz & Schema:** Fehler am VLM-Server lassen kein Foto fehlschlagen (`description.status = "undetermined"` mit Warnung ohne API-Key/Pfade); `SCHEMA_VERSION` bleibt `1` und `STAGE_ORDER` unverändert.

## Hinweise fürs Review

- `constitution.md` wurde gemäß dem freigegebenen ADR 0015 (_Security_ 5 und 6) präzisiert.
- Alle 8 Akzeptanzkriterien (`AC-1` bis `AC-8`) sind vollständig offline über austauschbare `VlmTransport`-/`DescriptionService`-Mocks in `tests/description_test.rs` abgedeckt.
- Keine Änderungen an `Cargo.toml` / `Cargo.lock`.

## Prüfungen

| Prüfung | Ergebnis |
| :--- | :--- |
| `cargo fmt --all --check` | bestanden |
| `cargo clippy --workspace --all-targets -- -D warnings` | bestanden |
| `cargo test --workspace` | bestanden (inkl. `tests/description_test.rs`) |
| `sdd gate pre-merge` | bestanden (0 Fehler, 0 Warnungen; ADR 0015 in `.sdd/adr-lock.json` gelockt) |
