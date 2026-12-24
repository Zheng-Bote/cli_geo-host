---
name: project-diagrams
description: Deterministische Offline-SVGs für IT-Projekte (Gantt-Projektpläne und Swimlane-Prozessdiagramme) aus JSON oder kompakter Pipe-Kurzsyntax mit diagram-gen erzeugen und prüfen. Verwenden bei Projektplan, Rollout-Timeline, Meilensteinplan, Gantt, Swimlane oder teamübergreifenden Prozessabläufen.
when_to_use: Verwenden für Gantt-Charts, Meilensteinpläne und Swimlane-Diagramme von IT-Projekten (JSON/Pipe-Input -> Offline-SVG via diagram-gen).
argument-hint: "<input-oder-beschreibung>"
arguments:
  - input
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.0.0"
  author: "agent-kit"
  category: "documentation-d1"
---

# Projekt- & Prozessdiagramme (`project-diagrams`)

Erzeugt eigenständige, barrierefreie Offline-SVGs für **Gantt-** und
**Swimlane-Diagramme** in IT-Projekten über das deterministische CLI `diagram-gen`
(reine Python-Stdlib, kein HTML-Wrapper, kein Playwright/Chromium). Die
Layout-Konventionen sind aus dem MIT-lizenzierten `diagram-design` (`type-gantt.md`,
`type-swimlane.md`, Copyright 2025 Cathryn Lavery) abgeleitet.

## Wann verwenden

- IT-Projektpläne, Rollouts, Phasen- und Meilensteinpläne (`gantt`).
- Teamübergreifende Prozesse, Freigaben und Übergaben/Handoffs (`swimlane`).
- **Nicht** für Software-/Systemarchitektur (dafür `architecture-diagrams` mit D2/C4
  bzw. `project-docs` für `docs/diagrams/architecture.svg`).

## Voraussetzungen/Inputs

- Strukturierter Input als **JSON** (bevorzugt) oder **Pipe-Kurzsyntax** (`--stdin`
  bzw. `.txt`), siehe [references/type-gantt.md](references/type-gantt.md) und
  [references/type-swimlane.md](references/type-swimlane.md).
- **Dauern:** Kalendertage (`d`), Wochen = 7 Kalendertage (`w`), Kalendermonate (`m`,
  Monatsende wird begrenzt, z. B. `2026-01-31 + 1m → 2026-02-28`), `0d` = Milestone.
- **Sprache:** `project-diagrams` übernimmt die **Sprache des Inputs** (z. B. deutsch
  für deutsche IT-Projektpläne). Architekturdiagramme (`docs/architecture/`,
  `docs/diagrams/architecture.svg`) bleiben davon unberührt immer Englisch.
- Kein YAML-Import (bewusst ohne `PyYAML`-Abhängigkeit).

## Workflow

1. **Diagrammtyp wählen:** Zeitplan/Überlappung/Meilensteine → `gantt`; Verantwortliche
   und Übergaben zwischen Teams/Rollen → `swimlane`.
2. **Input strukturieren:** Freitext oder Ticketliste in valides JSON (oder kompakte
   Pipe-Kurzsyntax) übersetzen; fehlende Daten/Dauern nicht erfinden, sondern als offen
   markieren.
3. **Deterministisch erzeugen:**
   ```sh
   diagram-gen --input plan.json --out docs/diagrams/roadmap.svg
   diagram-gen --type gantt --stdin --out docs/diagrams/roadmap.svg < plan.txt
   ```
   Bei CI-/Doku-Pflege Drift-Check nutzen:
   ```sh
   diagram-gen --input plan.json --out docs/diagrams/roadmap.svg --check
   ```
4. **Prüfen:** `doc-gate` (SVG-Offline) und `verify_geometry.py` ausführen.

## Guardrails

- Keine frei handgezeichneten SVG-Dateien bei Gantt/Swimlane — immer über `diagram-gen`
  aus der Input-Quelle erzeugen.
- Keine erfundenen Termine, Dauern, Meilensteine oder Zuständigkeiten.
- Keine externen URLs, Fonts oder Bilder im SVG; keine Secrets oder personenbezogenen
  Echtdaten.
- Architekturdiagramme (`docs/architecture/`, `docs/diagrams/architecture.svg`) bleiben
  weiterhin strikt Englisch.
- Keine Abhängigkeitspfeile in Gantt v1 (bei Bedarf zuerst PRD/Tech Spec erweitern).

## Verifikation

- `diagram-gen --input <quelle> --out <ziel.svg> --check` endet mit Exitcode `0`.
- `doc-gate --dir . --files <ziel.svg>` meldet `PASS` (offline, keine externen URLs).
- `python3 .agents/skills/project-docs/scripts/verify_geometry.py <ziel.svg>` liefert
  `0 finding(s)`.
- `grep -En 'https?://' <ziel.svg>` zeigt ausschließlich den SVG-Namespace.

## Abschlussbericht

1. Diagrammtyp, Eingabequelle und erzeugte SVG-Datei(en).
2. Ausgeführte Prüfungen (`diagram-gen --check`, `doc-gate`, `verify_geometry.py`).
3. Offene Annahmen (z. B. fehlende Termine/Zuständigkeiten) und `git status --short`.

## Nachbar-Skills

- `documentation` (Router)
- `architecture-diagrams` (D2/Structurizr C4 für Softwarearchitektur, Englisch)
- `project-docs` (README, arc42, CHANGELOG, `architecture.svg`)
