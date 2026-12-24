# Gantt-Referenz (`project-diagrams`)

Destilliert aus dem MIT-lizenzierten `diagram-design` (`type-gantt.md`, Copyright 2025
Cathryn Lavery) für eigenständige Offline-SVGs via `bin/diagram-gen`.

## JSON-Format (kanonisch)

```json
{
  "type": "gantt",
  "title": "CRM Migration Q1",
  "subtitle": "Optionaler Untertitel",
  "today": "2026-01-28",
  "tasks": [
    { "start": "2026-01-12", "duration": "2w", "text": "Discovery & Konzept", "phase": "Setup", "focal": true },
    { "start": "2026-01-26", "duration": "3w", "text": "Datenmigration", "phase": "Umsetzung" },
    { "start": "2026-02-16", "duration": "10d", "text": "UAT & Cutover", "phase": "Launch" },
    { "start": "2026-02-27", "duration": "0d", "text": "Go-Live", "milestone": true }
  ]
}
```

## Pipe-Kurzsyntax (`--stdin` oder `.txt`)

```text
# type: gantt
# title: CRM Migration Q1
# today: 2026-01-28
2026-01-12 | 2w  | Discovery & Konzept | phase=Setup | focal
2026-01-26 | 3w  | Datenmigration      | phase=Umsetzung
2026-02-16 | 10d | UAT & Cutover       | phase=Launch
2026-02-27 | 0d  | Go-Live             | milestone
```

## Regeln & Gestaltung (Editorial Skin)

- **Dauer-Arithmetik:** `d` = Kalendertage, `w` = 7 Kalendertage, `m` = Kalendermonate
  (Monatsende begrenzt), `0d` = Milestone (Raute statt Balken).
- **Komplexitätsbudget:** Richtwert **max. 12 Aufgaben** und **max. 5 parallele Tracks**
  je Phase — größere Pläne in Teilpläne oder Phasenansichten aufteilen.
- **Focal-Highlight:** Höchstens **1–2** Balken/Meilensteine mit `focal` in `#bf4520`.
- **v1-Grenze:** Keine Abhängigkeitspfeile zwischen Balken (klarer Fokus auf
  Zeitüberlappung, Phasen und Meilensteine).
