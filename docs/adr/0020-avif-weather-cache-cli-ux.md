---
status: accepted
date: 2026-12-31
supersedes: []
references:
  - constitution.md
  - docs/adr/0001-image-codecs.md
  - docs/adr/0009-weather-service.md
  - docs/adr/0011-config-and-state-storage.md
  - docs/adr/0014-original-metadata-writeback.md
  - docs/adr/0017-metadata-writeback-extensions.md
  - docs/adr/0019-heif-xmp-writeback.md
---

# ADR 0020 — AVIF-ISOBMFF-Writeback, persistenter Open-Meteo-Cache und CLI-Komfortoptionen

## Kontext

Nach der Einführung von reinem Rust-ISOBMFF-XMP-Lesen und verlustfreiem Writeback für HEIF/HEIC ([ADR 0019](0019-heif-xmp-writeback.md)) sowie der persistenten Cache-/Zustandsdatei für Nominatim und Zeitzonendienste ([ADR 0011](0011-config-and-state-storage.md)) bleiben drei praxisrelevante Lücken:

1. **AVIF-Writeback:** AVIF nutzt denselben ISOBMFF-Container (`ftyp`/`meta`/`iinf`/`iref`/`pitm`/`iloc`/`mdat`) wie HEIF/HEIC. Das XMP-Lesen funktioniert bereits container-generisch, beim Original-Writeback (`--write-original`) liefert `ImageFormat::Avif` jedoch noch `writeback_unsupported_format`.
2. **Persistenter Open-Meteo-Cache & Tageslimit:** [ADR 0009](0009-weather-service.md) speicherte Open-Meteo-Antworten und den Request-Zähler bislang nur laufintern im Arbeitsspeicher (da [ADR 0011](0011-config-and-state-storage.md) damals noch nicht existierte). Dadurch fragen getrennte Läufe über verschiedene Fotoordner desselben Tages/Ortes Open-Meteo unnötig erneut ab, und das Tageslimit wird nicht über Läufe hinweg gezählt.
3. **Inkrementelle Läufe, Trockenlauf & Fortschrittsanzeige:** Für große Fotobestände fehlen `--dry-run`, `--skip-existing` und `--progress`.

## Varianten

| Thema | Variante | Bewertung |
| :--- | :--- | :--- |
| AVIF-Writeback | **Bestehenden reinen Rust-ISOBMFF-Writer (`inject_isobmff`) für `ImageFormat::Avif` mitnutzen** | keine neue Abhängigkeit, kein `unsafe`, AV1-`mdat` bleibt 100 % bytegleich, pixelgenau mit `oxideav-avif` prüfbar |
| | AVIF weiterhin ausschließen | unnötige Lücke trotz identischem ISOBMFF-Container |
| Open-Meteo-Cache | **In bestehenden `ServiceStateStore` (`cache.json`, `schema_version = 1` per `#[serde(default)]`) integrieren** | abwärtskompatibel, ordnerübergreifender Cache, echtes UTC-Tageslimit über Läufe hinweg, strikt 2 Nachkommastellen gemäß ADR 0009 |
| | Separate Wetter-Cache-Datei | widerspricht dem Einzeldatei-Ansatz aus ADR 0011 |
| Fortschritt & Trockenlauf | **Fortschritt auf `stderr`, Abschlusszeile unverändert auf `stdout`; `--dry-run` ohne Dateisystem-Schreibzugriffe** | skriptfreundlich, erhält bestehende Ausgabeverträge und Sicherheitsregeln |

## Entscheidung

1. **AVIF XMP-Lesen und verlustfreies Writeback:**
   - Der reine Rust-ISOBMFF-XMP-Scanner (`scan_isobmff_xmp` in `src/stages/metadata.rs`) und der verlustfreie ISOBMFF-Writer (`inject_isobmff` in `src/pipeline/writeback.rs`) unterstützen neben `ImageFormat::Heic` auch `ImageFormat::Avif`.
   - Alle Garantien aus ADR 0014, ADR 0017 und ADR 0019 (bytegleiche komprimierte Bilddaten in `mdat`, atomares Schreiben mit Rechteerhalt, Symlink-Schutz, `overwrite`-Steuerung) gelten identisch für AVIF.
2. **Persistenter Open-Meteo-Cache und Tageszähler (`ServiceStateStore`):**
   - `StateFile` (`schema_version = 1`, abwärtskompatibel über `#[serde(default)]`) erhält eine Tabelle `weather` für Tagesantworten unter dem Schlüssel `"<lat:.2>,<lon:.2>:<YYYY-MM-DD>"` (weiterhin strikt 2 Nachkommastellen nach ADR 0009, keine exakten Koordinaten, keine Dateinamen) sowie den Tageszähler `"open_meteo"` in `quotas`.
   - `[weather]` in `flagged_thumbs.toml` unterstützt optional `daily_limit` (Vorgabe `2000`, wie ADR 0009) und `delay_seconds` (Vorgabe `0.2`, Mindestwert `0.2` s für das öffentliche Open-Meteo).
   - Bei einem Cache-Treffer im `ServiceStateStore` erfolgt kein HTTP-Aufruf und kein Verbrauch des Tageskontingents.
3. **CLI-Komfortoptionen:**
   - **`--dry-run`:** Führt Discovery und komplette Analyse aus, nimmt aber **keinerlei Schreibzugriffe** vor (weder `web/`-Ausgaben noch `cleanup_stale_temps`, weder `cache.json`-Speicherung noch Original-Writeback) und meldet geplante Aktionen auf `stderr`.
   - **`--skip-existing`:** Überspringt Fotos als `PhotoStatus::Skipped` (zählt unter `skipped`), wenn eine reguläre, lesbare `web/<name>.json` mit `schema_version == 1` und `mtime >= Original-mtime` existiert und alle gemäß `--sizes` und `--format` erwarteten Thumbnails (sofern `redaction.status != "unavailable"`) als reguläre Dateien vorliegen. Übersprungene Fotos lösen weder Netzabfragen noch Modell-Inferenz noch Writeback aus.
   - **`--progress`:** Schreibt pro abgeschlossenem Foto eine kompakte Fortschrittszeile (`[done/total] <status> <dateiname>`) auf `stderr`; `stdout` enthält weiterhin ausschließlich die Abschluss-Zusammenfassung.

## Konsequenzen

**Positiv**

- AVIF erreicht volle Metadaten- und Writeback-Parität mit JPEG, PNG, WebP und HEIF/HEIC.
- Wiederholte Läufe über mehrere Ordner teilen sich Open-Meteo-Wetterdaten und halten das Tageslimit zuverlässig über Läufe hinweg ein (löst die bisherige Einschränkung aus ADR 0009).
- Große Fotobestände lassen sich sicher vorab prüfen (`--dry-run`), inkrementell aktualisieren (`--skip-existing`) und mit Fortschrittsanzeige (`--progress`) verarbeiten.

**Negativ**

- `cache.json` wächst bei aktivem `--weather` zusätzlich um stündliche Tageseinträge (weiterhin begrenzt durch `MAX_CACHE_ENTRIES` und `MAX_STATE_BYTES = 16 MiB`).
- `--skip-existing` vergleicht Zeitstempel (`mtime`) und Vorhandensein der Ziel-Dateien; geänderte Metadaten-Optionen (z. B. neues `--copyright` oder nachträglich aktiviertes `--weather`) erfordern einen Lauf ohne `--skip-existing`.

**Verfassung:** Keine Regel ändert sich. Alle Änderungen bewegen sich innerhalb der bestehenden Regeln (_Architektur/Layering_ 7, _Security_ 1, 2, 5, 6 und _Strikte Regeln_ 1–9).
