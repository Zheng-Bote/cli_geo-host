# Dokumentations-Workflow (Agenten-neutral)

Diese Anleitung ergänzt `.agents/rules/agent-rules.md` für alle Dokumentationsaufgaben
(Disziplinen D1–D7). Sie ist bewusst **agenten-neutral** gehalten — die Auswahl und
Koordination ausführender Agenten erfolgt extern (Mensch oder A2A-Orchestrator).

## Grundprinzipien

- Einstieg ist immer der workspace-lokale Router-Skill `documentation` unter
  `.agents/skills/documentation/SKILL.md`.
- Projektspezifische Konventionen stehen in `.agents/rules/docs-project.md` (falls
  vorhanden) und `.doc-gate.json`.
- Im geteilten Working Tree schreibt immer nur ein Agent zur Zeit; vor einem Commit wird
  der reale Diff gegen den Auftrag und den verifizierten Code geprüft.
- Der Mensch gibt Compliance-/Betriebsdokumente, rechtliche Aussagen, Security-Ausnahmen
  und Merges frei.

## Routing-Tabelle D1–D7

| Disziplin | Aufgabe | Skill (`.agents/skills/`) | Typischer Brief | Pflicht-Gates |
| :--- | :--- | :--- | :--- | :--- |
| **D1** Projekt-/Architekturdoku | `arc42`, `README`, `CHANGELOG`, Guides, Architektur-SVG, D2/C4 | `project-docs`, `architecture-diagrams` | `briefs/update-docs.md` | `doc-gate`, `sdd lint` |
| **D2** Informationsarchitektur/Docs-as-Code | Diátaxis-Audit, Docs-Site, Navigation, Versionierung | `docs-information-architecture` | `briefs/docs-structure.md` | `doc-gate`, Site-/Link-Check falls vorhanden |
| **D3** Technisches Schreiben/Developer Content | Tutorials, How-tos, Referenz, Blogposts, Editing | `technical-writing` | `briefs/update-docs.md` | `doc-gate` |
| **D4** API-/OpenAPI-Doku | OpenAPI-Spezifikation, Referenz, Beispiele, Breaking Changes | `api-docs` | `briefs/docs-api.md` | `doc-gate` (OpenAPI-Tools oder `SKIP`), `sdd lint` |
| **D5** Compliance-/Datenschutz | GDPR-Auditbericht, Maßnahmenplan | `compliance-docs` | `briefs/docs-compliance.md` | `doc-gate`, menschliche Freigabe |
| **D6** IT-Betriebshandbuch | Betriebshandbuch aus Vorlage | `operations-docs` | `briefs/docs-operations.md` | `doc-gate`, menschliche Freigabe |
| **D7** Doku-Review | Drift-/Typ-/Link-/Template-Review | `docs-review` | Review-Brief | `doc-gate`, Review-Bericht |

## Pflicht-Checks

```sh
doc-gate --dir . --files <geänderte-doku-dateien>   # gezielte Prüfung
doc-gate --dir . --all                               # vollständiger Doku-Scan
doc-gate --dir . --json                              # maschinenlesbar
```

- `doc-gate` prüft relative Links/Pfade, SVG-Offline/Geometrie, konfigurierte
  Frontmatter-Pflichtfelder und optionale OpenAPI-Tools; fehlende optionale Tools
  erscheinen als `SKIP`.
- In sdd-Projekten zusätzlich `sdd lint` und vor Merge `sdd gate pre-merge`.
- `dev-gate --pr` bleibt für Sprach-/Security-Gates zuständig und wird nicht ersetzt.

## Guardrails

- Diagramme (D2, Structurizr C4, `docs/diagrams/architecture.svg`) sind grundsätzlich
  immer auf Englisch beschriftet (Knoten, Kanten, Titel, Legenden), auch wenn die
  umgebende Dokumentation auf Deutsch verfasst ist.
- Keine Änderung von Produktionscode, ADRs, Tech Specs, PRDs, CI-Workflows oder
  Security-Ausnahmen durch einen Doku-Auftrag.
- Keine erfundenen Fakten; fehlende Angaben explizit markieren (`[INFO MISSING: …]` in
  Compliance-/Betriebsdoku).
- Keine Secrets, Tokens, Zugangsdaten oder personenbezogenen Echtdaten in Doku, Logs,
  Templates oder Reports.
- Keine AI-Attribution in Commits, Issues, PRs oder Doku.
- Compliance-/Betriebsdokumente bleiben Entwurf bis zur menschlichen Freigabe.
- Bestehende Gates nicht stumm schalten oder umgehen; Ausnahmen entscheidet der Mensch.

## Abschlussbericht

Nenne: Disziplin/Skill, geänderte Dateien, ausgeführte Checks mit Ergebnis
(`PASS`/`FAIL`/`SKIP`-Grund), offene Fragen an Auftraggeber/Mensch und finalen
`git status --short`.
