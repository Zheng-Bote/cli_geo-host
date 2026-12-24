---
name: documentation
description: Zentraler Einstiegspunkt für alle Dokumentationsaufgaben in agent-kit. Klassifiziert eine Doku-Aufgabe nach Disziplin D1–D7, wählt den passenden Fach-Skill, Brief und die Pflicht-Gates und verweist an den zuständigen Skill. Verwenden, sobald eine Doku erstellt, aktualisiert, strukturiert, geprüft oder aus einer Vorlage befüllt werden soll.
when_to_use: Verwenden, sobald eine Dokumentation neu erstellt, nachgezogen, umstrukturiert, geprüft oder aus einer Vorlage befüllt werden soll oder unklar ist, welcher Fach-Skill (D1–D7) zuständig ist.
argument-hint: "<aufgabe-oder-scope>"
arguments:
  - aufgabe
  - scope
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Bash
metadata:
  version: "2.0.0"
  author: "agent-kit"
  category: "documentation-router"
---

# Dokumentations-Router

Dieser Skill ist der zentrale, **agenten-neutrale** Einstiegspunkt für
Dokumentationsarbeit. Er ersetzt keinen Fach-Skill, sondern ordnet die Aufgabe einer
Disziplin D1–D7 zu, nennt Brief und Pflicht-Gates und verweist auf den zuständigen Skill.
Die Zuweisung an konkrete Agenten erfolgt extern (Mensch oder A2A-Orchestrator).

## Wann verwenden

- Eine Doku soll neu erstellt, aktualisiert, umstrukturiert oder geprüft werden.
- Unklar ist, welcher Fach-Skill (D1–D7) zuständig ist.
- Vor jedem Doku-Auftrag als erste Orientierung für Scope, Brief und Pflicht-Gates.

## Voraussetzungen/Inputs

- Auftrag mit Ziel, Zielgruppe, gewünschtem Ergebnis und Grenzen.
- Bindende Dokumente: `constitution.md`, akzeptierte ADRs, Tech Spec, PRD/Design.
- Verifizierter Ist-Stand: Code-Diff, Dateien, Tests, Konfiguration (nichts erfinden).
- Falls vorhanden: `.agents/rules/docs-project.md` (Projektspezifika), `.doc-gate.json`
  (Doku-Konfiguration) und die betroffenen Doku-Dateien.
- Projektregeln (`AGENTS.md`, `constitution.md`) haben Vorrang.

## Workflow

1. **Klassifizieren:** Aufgabe genau einer Disziplin D1–D7 zuordnen (bei Mischaufgaben
   eine Hauptdisziplin wählen und Nachbar-Skill verlinken).
2. **Brief & Scope klären:** Passendes Task-Template aus `briefs/` (bzw.
   `~/.local/share/agent-kit/briefs/`) nutzen; Grenzen (Dateien im Scope, nicht
   anzufassende Dateien, Freigabepflicht bei D5/D6) verbindlich festlegen.
3. **Fach-Skill laden:** den in der Tabelle genannten Skill unter `.agents/skills/`
   öffnen und dessen Workflow befolgen.
4. **Diagrammsprache beachten:** Alle Diagramme (D2, Structurizr C4,
   `docs/diagrams/architecture.svg`) grundsätzlich auf Englisch beschriften.
5. **Prüfen:** `doc-gate` im Scope der geänderten Doku ausführen, zusätzliche
   fachliche Checks des Skills laufen lassen, Ergebnis belegen.
6. **Berichten:** Abschlussbericht mit Dateien, Checks, offenen Fragen und
   `git status --short`.

## Routing-Tabelle D1–D7

| Disziplin | Aufgabe | Zuständiger Skill | Typischer Brief | Pflicht-Gates |
| :--- | :--- | :--- | :--- | :--- |
| **D1** Projekt-/Architekturdoku | `arc42`, `README`, `CHANGELOG`, Guides, Architektur-SVG, D2/C4-Diagramme, Projekt-/Prozessdiagramme (Gantt/Swimlane) | `project-docs`, `architecture-diagrams`, `project-diagrams` | `briefs/update-docs.md` | `doc-gate`, `sdd lint` (in sdd-Projekten), SVG-Geometrie/Offline |
| **D2** Informationsarchitektur/Docs-as-Code | Diátaxis-Audit, Docs-Site-Konzept, Navigation, Versionierung, Link-/Prosa-Checks | `docs-information-architecture` | `briefs/docs-structure.md` | `doc-gate` (Links/SVG), Docs-Build/Link-Check sofern vorhanden |
| **D3** Technisches Schreiben/Developer Content | Tutorials, How-tos, Referenz, Blogposts, Editing | `technical-writing` | `briefs/update-docs.md` | `doc-gate`, fachliches Review |
| **D4** API-/OpenAPI-Doku | OpenAPI-Spezifikation, API-Referenz, Beispiele, Breaking Changes | `api-docs` | `briefs/docs-api.md` | `doc-gate` (Links, optionale OpenAPI-Tools), `sdd lint` |
| **D5** Compliance-/Datenschutzdoku | GDPR-Auditbericht, Maßnahmenplan, Lückenliste | `compliance-docs` | `briefs/docs-compliance.md` | `doc-gate`, menschliche Freigabe, Inhaltliche Prüfung |
| **D6** IT-Betriebsdokumentation | Betriebshandbuch aus Vorlage, Begleitverweise | `operations-docs` | `briefs/docs-operations.md` | `doc-gate`, menschliche Freigabe, Faktenabgleich |
| **D7** Doku-Review/Qualitätsgates | Doku-Audit, Drift-/Konsistenzprüfung, Link-/Frontmatter-/Template-Review | `docs-review` | Review-Brief | `doc-gate`, Review-Bericht |

## Guardrails

- Diagramme (D2, Structurizr C4, README-SVGs) sind grundsätzlich immer auf Englisch
  beschriftet. IT-Projekt-/Prozessdiagramme über `project-diagrams` (`diagram-gen`)
  übernehmen die Sprache des Inputs.
- Keine Änderung von Produktionscode, ADRs, Tech Specs, PRDs, CI-Workflows oder
  Security-Ausnahmen durch einen Doku-Auftrag.
- Keine erfundenen Fakten; fehlende Angaben explizit als offen markieren.
- Keine Secrets, Tokens, Zugangsdaten oder personenbezogenen Echtdaten in Doku,
  Templates, Reports oder Logs.
- Keine AI-Attribution (`Co-Authored-By`, „Generated with …“) in Commits/PRs/Doku.
- Keine Laufzeitabhängigkeit von einer losen Materialsammlung; Fach-Skills sind
  selbstständig.
- Im geteilten Working Tree schreibt immer nur ein Agent zur Zeit.
- Bestehende Gates (`dev-gate`, `sec-patterns`, Review-Gates) nicht umgehen oder
  stumm schalten.
- Compliance-/Betriebsdokumente (D5/D6) bleiben Entwurf bis zur menschlichen Freigabe.

## Verifikation

- `doc-gate` für die geänderten Doku-Dateien (mindestens Links, konfigurierte
  Pflichtfelder/SVG/OpenAPI); Ergebnis mit Exitcode und Funden berichten.
- Skill-spezifische Verifikation ausführen (z. B. `sdd lint`, OpenAPI-Lint,
  SVG-Geometrie, Link-Check, Template-Pflichtfelder).
- Realen Diff prüfen: keine unerwarteten Dateien, keine Secrets, Scope eingehalten.

## Abschlussbericht

1. Klassifizierte Disziplin und gewählter Skill.
2. Geänderte/erzeugte Dateien mit Kurzbeschreibung.
3. Ausgeführte Checks inkl. Ergebnis, `SKIP`-Gründe und offene Punkte.
4. Widersprüche zwischen Code und Dokumenten zur Entscheidung durch Auftraggeber/Mensch.
5. Finaler `git status --short`.

## Nachbar-Skills

- `project-docs`, `architecture-diagrams`, `project-diagrams` (D1)
- `docs-information-architecture` (D2)
- `technical-writing` (D3)
- `api-docs` (D4)
- `compliance-docs` (D5)
- `operations-docs` (D6)
- `docs-review` (D7)
