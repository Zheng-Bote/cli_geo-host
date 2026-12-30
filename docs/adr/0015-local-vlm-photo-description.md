---
status: accepted
date: 2026-12-30
supersedes: []
references:
  - constitution.md
  - docs/adr/0003-geocoding-service.md
  - docs/adr/0011-config-and-state-storage.md
  - docs/adr/0014-original-metadata-writeback.md
---

# ADR 0015 — Lokale Bildbeschreibungen per oMLX und Ollama (Opt-in)

## Kontext

Viele Fotos tragen in EXIF, IPTC und XMP keine Bildbeschreibung (`ImageDescription`, `Caption-Abstract`, `dc:description`). CLIP ViT-B/32 (ADR 0008) liefert nur englische Schlagwörter, keine ausformulierten Beschreibungen.

Das Schwesterprojekt `photo_desc` zeigt, dass lokale Vision-Language-Modelle (VLMs) wie Qwen2.5-VL, Qwen3-VL, Gemma oder Llama-3.2-Vision auf dem eigenen Rechner brauchbare deutschsprachige Bildbeschreibungen aus verkleinerten Fotos (`max_dimension = 1280` px) erzeugen können. Auf macOS (Apple Silicon) ist neben Ollama insbesondere **oMLX** (`https://github.com/jundot/omlx`) mit MLX-Beschleunigung und OpenAI-kompatibler Vision-API (`POST /v1/chat/completions`, `GET /v1/models`, Vorgabe `http://127.0.0.1:8000`) verbreitet; auf anderen Plattformen ist **Ollama** (`POST /api/generate`, `GET /api/tags`, Vorgabe `http://127.0.0.1:11434`) Standard.

Zwei Verfassungsregeln sind zu prüfen:

1. **_Security_ 5** erlaubt bislang ausschließlich `https://`-Verbindungen. Lokale oMLX- und Ollama-Instanzen lauschen standardmäßig unverschlüsselt auf Loopback (`http://127.0.0.1:8000` bzw. `http://127.0.0.1:11434`).
2. **_Security_ 6** untersagt bislang das Senden von Bildern an Dienste. Für einen ausdrücklich aktivierten VLM-Endpunkt (vorrangig lokal auf demselben Rechner) muss ein verkleinertes Arbeitsbild (ohne EXIF/IPTC/XMP/Dateinamen) übergeben werden dürfen.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Backend | **oMLX (Default unter macOS) und Ollama (Default sonst), konfigurierbar per `[description]`** | nutzt Apple-Silicon-MLX nativ auf macOS und bleibt auf Linux/Windows mit Ollama nutzbar; beide über einfache JSON-HTTP-APIs ansprechbar |
| | Nur Ollama | schließt oMLX unter macOS aus |
| | Eingebettetes VLM im Binary | mehrere Gigabyte groß, sprengt das Einzelbinary |
| Protokoll | **`http://` ausschließlich für Loopback (`127.0.0.1`, `localhost`, `[::1]`), sonst zwingend `https://`** | erlaubt lokale oMLX-/Ollama-Server ohne TLS-Hürde und verhindert unverschlüsselte Übertragung über fremde Netze |
| | Beliebiges `http://` für beliebige Hosts | Sicherheitsrisiko beim Versand von Fotos über unverschlüsselte Netze |
| Abhängigkeiten | **Bestehendes `ureq` + `image` + eigener kleiner Base64-Encoder (reines Rust)** | keine neue Crate, kein C-Code, kein `unsafe` |
| | Neue `base64`- und `sysinfo`-Crates | unnötiger Abhängigkeitszuwachs für wenige Zeilen Code |

## Entscheidung

1. **Strenges Opt-in (Standard: aus).** Die Generierung läuft nur, wenn `[description].enabled = true` in `flagged_thumbs.toml` oder `--describe` auf der Kommandozeile gesetzt ist **und** `--offline` nicht gesetzt ist **und** die Foto-Metadaten noch keine Beschreibung enthalten (EXIF `ImageDescription`, IPTC `Caption-Abstract`, XMP `dc:description`).
2. **Backends und Vorgaben:**
   - `[description].backend`: `"auto"` (Vorgabe: unter macOS `"omlx"`, auf allen anderen Plattformen `"ollama"`), `"omlx"` oder `"ollama"`.
   - Standard-URLs: oMLX `http://127.0.0.1:8000`, Ollama `http://127.0.0.1:11434`.
   - URL-Validierung: `http://` ist ausschließlich für Loopback-Hosts (`127.0.0.1`, `localhost`, `[::1]`) zulässig; jeder andere Host erfordert `https://`. Keine eingebetteten Zugangsdaten, kein Abfrageteil, kein Fragment.
   - `[description].model`: expliziter Modellname (z. B. `"Qwen3.5-9B-4bit"` oder `"qwen2.5vl:7b"`). Bleibt das Feld leer, wählt der Client automatisch ein verfügbares Vision-Modell über `GET /v1/models` (oMLX) bzw. `GET /api/tags` (Ollama).
   - `[description].api_key`: optionaler Bearer-Token (alternativ über `FLAGGED_THUMBS_DESCRIPTION_API_KEY`, erscheint nie im JSON, Cache oder in Warnungen).
   - `[description].max_dimension`: maximale Kantenlänge vor JPEG-/Base64-Übergabe (`256..=2048`, Vorgabe `1280` px, Lanczos3 wie in `photo_desc`).
   - `[description].timeout_seconds`: Zeitgrenze je VLM-Anfrage (`5..=600`, Vorgabe `120` s).
3. **API-Protokolle (ohne neue Abhängigkeiten):**
   - **oMLX:** `POST <url>/v1/chat/completions` mit OpenAI-kompatiblen `messages` (`type: "image_url"` mit `data:image/jpeg;base64,...` und `type: "text"` mit dem strukturierten Analyse-Prompt aus `photo_desc`).
   - **Ollama:** `POST <url>/api/generate` mit `{ model, prompt, images: [base64], format: "json", stream: false }` (wie in `photo_desc`).
   - Antworten werden auf 1 MiB begrenzt, resilient aus JSON (inkl. Entfernen optionaler Markdown-Codeblöcke) oder bei fehlendem JSON-Wrapper aus bereinigtem Klartext gelesen und wie Metadaten bereinigt.
4. **Datenschutz & Zusammenspiel mit `writeback`:**
   - Übermittelt wird ausschließlich das herunterskalierte JPEG ohne EXIF/IPTC/XMP und ohne Dateinamen.
   - Ist eine Beschreibung bereits in den Metadaten vorhanden, erfolgt kein VLM-Aufruf; das JSON nennt sie mit `source: "metadata"`.
   - Bei aktiviertem `[writeback]` (ADR 0014) und `[writeback].description = true` (Vorgabe `true`) wird eine generierte Beschreibung verlustfrei nach XMP `dc:description` und (bei JPEG) IPTC `Caption-Abstract` (`2:120`) ins Original geschrieben, sodass spätere Läufe keinen erneuten VLM-Aufruf benötigen.
5. **Ausfallsicherheit:** Ist der oMLX-/Ollama-Server nicht erreichbar, läuft ein Timeout ab oder ist die Antwort unbrauchbar, schlägt kein Foto fehl; `description` erhält `status: "undetermined"` mit Warnung.

## Konsequenzen

**Positiv**

- Fotos ohne eigene Beschreibung erhalten auf Wunsch automatisch eine ausführliche Beschreibung lokal über Apple-Silicon-oMLX oder Ollama.
- Ohne Opt-in ändert sich am Verhalten, am Netzverkehr und an der Laufzeit nichts.
- Keine neue Cargo-Abhängigkeit, kein C-Code.

**Negativ**

- Bei aktivierter Beschreibung verlängert die VLM-Inferenz die Laufzeit je Foto deutlich (je nach Modell einige Sekunden pro Bild).
- Wird in der Konfiguration ein entfernter `https://`-VLM-Server eingetragen, verlässt das verkleinerte Arbeitsbild den eigenen Rechner; die README weist darauf hin.

**Verfassung:** Zwei Regeln werden für ausdrückliche VLM-Opt-in-Dienste präzisiert:

- **_Security_ 5**
  - Bisher: „Netzzugriffe sind standardmäßig an, sofern das ADR des Diensts sie nicht nur auf ausdrücklichen Wunsch erlaubt, und mit einer einzigen Option vollständig abschaltbar. Erlaubt sind nur per ADR festgelegte Dienste, nur über HTTPS und nur, wenn die eingebetteten Daten nicht ausreichen.“
  - Neu: „Netzzugriffe sind standardmäßig an, sofern das ADR des Diensts sie nicht nur auf ausdrücklichen Wunsch erlaubt, und mit einer einzigen Option vollständig abschaltbar. Erlaubt sind nur per ADR festgelegte Dienste, nur über HTTPS — ausgenommen lokale Loopback-Endpunkte (`127.0.0.1`, `localhost`, `[::1]`) eines per ADR zugelassenen lokalen Modell-Servers (ADR 0015) — und nur, wenn die eingebetteten Daten nicht ausreichen.“
- **_Security_ 6**
  - Bisher: „An einen Dienst gehen nur Koordinaten in der nötigen, gerundeten Genauigkeit und die Aufnahmezeit, nie Bilder, Dateinamen oder andere Metadaten. Die Nutzungsregeln des Dienstes, insbesondere seine Anfragerate, gelten auch bei der Ordnerverarbeitung.“
  - Neu: „An externe Orts-, Zeitzonen- und Wetterdienste gehen nur Koordinaten in der nötigen, gerundeten Genauigkeit und die Aufnahmezeit, nie Bilder, Dateinamen oder andere Metadaten. Ein verkleinertes Arbeitsbild ohne Metadaten und ohne Dateinamen darf nur auf ausdrücklichen Opt-in an den konfigurierten VLM-Dienst zur Bildbeschreibung übermittelt werden (ADR 0015). Die Nutzungsregeln jedes Dienstes, insbesondere seine Anfragerate, gelten auch bei der Ordnerverarbeitung.“
