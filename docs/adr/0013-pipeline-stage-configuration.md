---
status: accepted
date: 2026-12-30
supersedes: []
references:
  - constitution.md
  - docs/adr/0007-detection-models.md
  - docs/adr/0008-tagging-model.md
  - docs/adr/0009-weather-service.md
  - docs/adr/0011-config-and-state-storage.md
---

# ADR 0013 — Konfigurierbare Modellpfade, Stufen-Optionen und Gauß-Weichzeichnung

## Kontext

Mit ADR 0011 besitzt `flagged_thumbs` eine optionale TOML-Konfigurationsdatei (`flagged_thumbs.toml`), die bislang nur Online-Dienste und den Cache steuert. Vier weitere Betriebseinstellungen sind bisher fest im Code oder nur über einzelne Kommandozeilenoptionen zugänglich:

1. **Modellpfade:** CLIP (`clip-vit-b32-vision-int8.onnx`, 89 MB, ADR 0008) ist nur per `--tag-model` oder neben dem Programm auffindbar; YuNet und PP-OCRv5 (ADR 0007) liegen immer eingebettet im Programm und lassen sich nicht aus einem konfigurierten Modellverzeichnis laden.
2. **Schlagwörter (`ai-tagging`):** Aktivierung, Mindestwahrscheinlichkeit (`0.10`) und Höchstzahl (`5`) sind fest kodiert.
3. **Wetter (`weather-enrich`):** Aktivierung ist nur über `--weather` auf der Kommandozeile möglich, nicht über die Konfigurationsdatei.
4. **Schwärzung (`privacy-redact`):** Bisher verpixelt das Programm immer fest nach relativer Blockzahl (höchstens 6 Blöcke für Gesichter, 2 für Kennzeichen). Das Quellprojekt `wasm_geo-host` bietet konfigurierbare Stile (`blur`, `pixelate`, `blackout`), `block_size` (Vorgabe `16`) und `blur_sigma` (Vorgabe `24.0`).

Alle dafür nötigen Funktionen — einschließlich `image::imageops::blur` für Gauß-Weichzeichnung — sind bereits in den bestehenden Abhängigkeiten enthalten; es kommt keine neue Crate hinzu.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Modellpfade | **Optional per `[models]`, Fallback auf eingebettete Bytes (YuNet/PP-OCRv5) bzw. Programmordner (CLIP)** | bestehende Einzeldatei-Nutzung bleibt unverändert möglich; zentrale Modellablage für alle Modelle wird unterstützt |
| | Eingebettete Modelle entfernen | bricht bestehendes Einzelbinary-Verhalten aus ADR 0007 |
| Integrität externer Modelle | **Feste SHA-256-Prüfung wie in ADR 0007 und ADR 0008** | schützt gegen beschädigte oder manipulierte ONNX-Dateien (_Strikte Regeln_ 6) |
| | Beliebige ONNX-Dateien ohne Prüfsumme laden | widerspricht _Strikte Regeln_ 6 (Modelle auf Version und SHA-256 festgelegt) |
| Standard-Schwärzungsstil | **`blur` (`blur_sigma = 24.0`), `block_size = 16` für `pixelate`, zusätzlich `blackout`** | entspricht dem gewünschten Standard und `wasm_geo-host`; `imageops::blur` bereits vorhanden |
| | Fest `pixelate` ohne Stilwahl | erfüllt die Konfigurationsanforderung nicht |
| Wetter-Vorgabe in Config | **`[weather].enabled = false` als Vorgabe** | wahrt ADR 0009 (kein ungefragter Open-Meteo-Zugriff wegen nicht kommerzieller Lizenz); Nutzer aktiviert bewusst in der Config oder per `--weather` |

## Entscheidung

1. **Abschnitt `[models]`:**
   - Optionales Basisverzeichnis `dir` sowie optionale Einzelpfade `tag_model`, `face_model`, `ocr_det_model`, `ocr_rec_model`, `ocr_rec_config`.
   - Vorrangfolge je Modell: CLI-Option (bei CLIP `--tag-model`) → expliziter Einzelpfad in `[models]` → passende Standarddatei in `[models].dir` (falls `dir` gesetzt und Datei dort vorhanden) → bisheriger Standard (eingebettete Bytes bei YuNet/PP-OCRv5; `clip-vit-b32-vision-int8.onnx` neben dem Programm bei CLIP).
   - Jede von der Platte gelesene Modelldatei wird auf reguläre Datei, erwartete Größe und die in ADR 0007 bzw. ADR 0008 festgelegte SHA-256 geprüft. Bei einem Fehler schlägt kein Foto ungeprüft durch: Für Gesichts-/Texterkennung entsteht kein ungeschwärztes Thumbnail (Verfassung _Security_ 4), für CLIP bleiben Schlagwörter `undetermined` mit Hinweis.
2. **Abschnitt `[ai_tagging]`:**
   - `enabled` (Vorgabe `true`), `min_confidence` (Vorgabe `0.10`, Bereich `0.0..=1.0`), `max_tags` (Vorgabe `5`, Bereich `1..=20`).
   - Ist `enabled = false`, wird das CLIP-Modell nicht geladen, es erscheint kein Hinweis auf ein fehlendes Modell, und `tags` erhält `status: "undetermined"` mit Warnung `ai_tagging_disabled`.
3. **Abschnitt `[weather]`:**
   - `enabled` (Vorgabe `false`, gemäß ADR 0009).
   - `--weather` auf der Kommandozeile aktiviert die Abfrage unabhängig von `enabled = false`; `--offline` hat weiterhin Vorrang vor beiden.
4. **Abschnitt `[privacy_redact]`:**
   - `enabled` (Vorgabe `true`, Verfassung _Security_ 4; `--no-redact` überschreibt auf `false`).
   - `style`: `"blur"` (neue Vorgabe), `"pixelate"` oder `"blackout"`.
   - `block_size`: `2..=128`, Vorgabe `16` (Pixel-Blockgröße für `style = "pixelate"`).
   - `blur_sigma`: `1.0..=100.0`, Vorgabe `24.0` (Standardabweichung für `image::imageops::blur` bei `style = "blur"`).
   - `redact_faces` (Vorgabe `true`) und `redact_plates` (Vorgabe `true`).
   - Wie bisher wird jede erkannte Fläche vor dem Schwärzen um 15 % ihrer kürzeren Seite erweitert; Pixel außerhalb der erweiterten Flächen bleiben unverändert.
   - Wird `privacy_redact.enabled = false` in der Konfiguration gesetzt, entspricht dies demselben ausdrücklichen Verzicht wie `--no-redact` (`redaction.status: "disabled"`).

## Konsequenzen

**Positiv**

- Alle Modelle und Kernstufen lassen sich zentral in `flagged_thumbs.toml` konfigurieren.
- Keine neue Abhängigkeit und kein C-Code kommen hinzu.
- Standardmäßig bleiben Schwärzung an und Open-Meteo aus; ohne Konfigurationsdatei laufen YuNet und PP-OCRv5 weiterhin direkt aus dem Binary.

**Negativ**

- Durch den neuen Standardstil `blur` ändern sich die geschwärzten Pixel gegenüber früheren Läufen mit Verpixelung (die Fläche und der Rand bleiben gleich). Bestehende Tests in `tests/redaction_test.rs` werden für `blur` (Standard) und `pixelate` angepasst.
- Feste `block_size = 16` im Stil `pixelate` verpixelt sehr große Gesichter feiner als die frühere Regel „höchstens 6 Blöcke“; für starke Unkenntlichkeit steht `blur` (Vorgabe, `blur_sigma = 24.0`), `blackout` oder eine größere `block_size` (bis `128`) bereit.

**Verfassung:** Keine Regel ändert sich.
