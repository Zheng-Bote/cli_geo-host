---
feature: photo-description
status: draft
archive-after:
touches:
  - constitution.md
  - src/**
  - tests/**
  - flagged_thumbs.toml.example
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — Generierung fehlender Bildbeschreibungen per oMLX und Ollama (`photo-description`)

## Problem

Fotos enthalten häufig keine Beschreibung in EXIF (`ImageDescription`), IPTC (`Caption-Abstract`) oder XMP (`dc:description`). Während `ai-tagging` nur kurze englische Schlagwörter liefert, fehlen lesbare Bildbeschreibungen für Webgalerien, Barrierefreiheit (Alt-Texte) und Suche.

## Ziel

Enthalten die Metadaten eines Fotos keine Beschreibung, kann `flagged_thumbs` auf ausdrücklichen Wunsch (Opt-in per `[description].enabled = true` in `flagged_thumbs.toml` oder `--describe`) automatisch eine Beschreibung über einen lokalen Vision-Language-Model-Server generieren — standardmäßig **oMLX** unter macOS und **Ollama** auf anderen Plattformen:

```sh
flagged_thumbs --describe fotos/
```

Ist bereits eine Beschreibung in den Metadaten vorhanden, wird sie übernommen und kein VLM angefragt. Ist zusätzlich `--write-original` / `[writeback]` aktiv, wird eine generierte Beschreibung auch verlustfrei ins Original geschrieben (`dc:description` / IPTC `Caption-Abstract`).

## Nutzer

- Personen, die auf Apple Silicon (oMLX) oder Linux/Windows (Ollama) lokal Bildbeschreibungen für Fotos ohne bestehende Beschreibung erzeugen möchten.

## Umfang

### Konfiguration (`[description]`) und Option

| Einstellung / Option | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `--describe` (CLI) | aus | aktiviert die Beschreibungsgenerierung (überschreibt `[description].enabled = false`; `--offline` hat Vorrang) |
| `[description].enabled` | `false` | Opt-in in `flagged_thumbs.toml` |
| `[description].backend` | `"auto"` | `"auto"` (macOS: `"omlx"`, sonst `"ollama"`), `"omlx"` oder `"ollama"` |
| `[description].url` | leer | Standard: `http://127.0.0.1:8000` (oMLX) bzw. `http://127.0.0.1:11434` (Ollama); `http://` nur auf Loopback, sonst zwingend `https://` |
| `[description].model` | leer | fester Modellname (z. B. `Qwen3.5-9B-4bit`, `qwen2.5vl:7b`); leer = automatische Modellwahl aus `/v1/models` bzw. `/api/tags` |
| `[description].api_key` | leer | optionaler Bearer-Token (auch per `FLAGGED_THUMBS_DESCRIPTION_API_KEY`) |
| `[description].max_dimension` | `1280` | maximale Kantenlänge vor JPEG-/Base64-Übergabe (`256..=2048`) |
| `[description].timeout_seconds` | `120` | Zeitgrenze je Anfrage in Sekunden (`5..=600`) |
| `[writeback].description` | `true` | schreibt eine generierte Beschreibung bei aktivem `[writeback]` ins Original zurück |

### Ablauf

1. `metadata` extrahiert eine vorhandene Beschreibung aus EXIF `ImageDescription`, IPTC `Caption-Abstract` oder XMP `dc:description` (in dieser Reihenfolge, nach Bereinigung).
2. Ist eine Beschreibung vorhanden: `description` im JSON erhält `status: "found"`, `source: "metadata"`, `text: "..."` — das VLM wird **nicht** aufgerufen.
3. Fehlt eine Beschreibung und ist der Dienst deaktiviert oder `--offline` gesetzt: `description` erhält `status: "none"` (ohne VLM-Aufruf).
4. Fehlt eine Beschreibung und ist der Dienst aktiv:
   - Das aufrechte Arbeitsbild wird auf höchstens `max_dimension` px verkleinert, als JPEG kodiert (ohne Metadaten) und per Base64 an oMLX (`POST /v1/chat/completions`) oder Ollama (`POST /api/generate`) gesendet.
   - Die Antwort (strukturiertes JSON wie in `photo_desc` oder Klartext-Fallback) wird geprüft, bereinigt und im JSON unter `description` (`status: "found"`, `text`, `source: "omlx" | "ollama"`, `model`) gespeichert.
   - Bei aktiviertem `[writeback]` und `[writeback].description = true` wird die generierte Beschreibung verlustfrei nach XMP `dc:description` und (bei JPEG) IPTC `Caption-Abstract` geschrieben.

## Nicht-Ziele

- Cloud-VLM-Dienste mit proprietären SDKs (z. B. OpenAI/Anthropic/Gemini Cloud).
- Überschreiben bereits vorhandener Bildbeschreibungen in den Metadaten.
- Unverschlüsseltes `http://` für Nicht-Loopback-Hosts.
- Einbetten von VLM-Gewichten ins Binary.

## Akzeptanzkriterien

- **AC-1** `[description]` ist in `flagged_thumbs.toml` konfigurierbar (`enabled`, `backend`, `url`, `model`, `api_key`, `max_dimension`, `timeout_seconds`); `backend = "auto"` wählt unter macOS `omlx` (`http://127.0.0.1:8000`) und sonst `ollama` (`http://127.0.0.1:11434`). `--describe` überschreibt `enabled = false`; `--offline` schaltet den Dienst ab.
- **AC-2** URL-Prüfung erlaubt `http://` ausschließlich für Loopback (`127.0.0.1`, `localhost`, `[::1]`) und verlangt für alle anderen Hosts `https://` ohne Zugangsdaten/Query/Fragment; ungültige URLs oder Grenzen führen zu Exit-Code `2`.
- **AC-3** Enthält ein Foto bereits eine Beschreibung in EXIF `ImageDescription`, IPTC `Caption-Abstract` oder XMP `dc:description`, steht sie mit `source: "metadata"` im JSON und der VLM-Dienst wird **nicht** aufgerufen.
- **AC-4** Fehlt eine Beschreibung und ist `omlx` aktiv, sendet der Client ein auf `max_dimension` skaliertes JPEG als Base64-`image_url` an `POST /v1/chat/completions` (mit optionalem Bearer-Token und automatischer Modellwahl über `GET /v1/models`, wenn `model` leer ist) und übernimmt die geparste Beschreibung ins JSON (`source: "omlx"`, `model`).
- **AC-5** Fehlt eine Beschreibung und ist `ollama` aktiv, sendet der Client das skalierte JPEG als Base64 an `POST /api/generate` (mit automatischer Vision-Modellwahl über `GET /api/tags`, wenn `model` leer ist) und parst die `photo_desc`-JSON-Antwort resilient (inkl. Markdown-Codeblock-Bereinigung) ins JSON (`source: "ollama"`, `model`).
- **AC-6** Bei aktiviertem `[writeback]` und `[writeback].description = true` wird eine generierte Beschreibung verlustfrei nach XMP `dc:description` und (bei JPEG) IPTC `Caption-Abstract` ins Original geschrieben, sodass ein Folgelauf sie aus den Metadaten liest und das VLM nicht erneut aufruft.
- **AC-7** Nicht erreichbarer Server, HTTP-Fehler, fehlendes Modell oder unbrauchbare/zu große Antworten lassen kein Foto fehlschlagen, sondern führen zu `description.status = "undetermined"` mit Warnung (ohne API-Key oder Pfade).
- **AC-8** Das JSON behält Schemaversion `1` (`description` ist ein additives Feld), `STAGE_ORDER` bleibt unverändert, und `flagged_thumbs.toml.example` dokumentiert alle neuen Einstellungen.

## Entscheidungen zur Umsetzung

Vor der Umsetzung ist [ADR 0015](../adr/0015-local-vlm-photo-description.md) zu entscheiden (`status: accepted`), einschließlich der Präzisierung von `constitution.md` (_Security_ 5 und 6).
