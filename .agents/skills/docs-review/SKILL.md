---
name: docs-review
description: Prüft Dokumentation systematisch auf Diátaxis-Typverletzungen, Code↔Doku-Drift, veraltete Pfade/Flags/Env-Variablen, gebrochene Links, SVG-/Frontmatter-/Template-Fehler und fehlende Quellen. Verwenden bei Doku-Review, Doku-Audit oder Review von Doku-PRs (strikt read-only).
when_to_use: Verwenden bei Doku-Review, Doku-Audit, Prüfung auf Code↔Doku-Drift, Link-/Frontmatter-/SVG-Prüfung oder Review von Doku-PRs (strikt read-only).
argument-hint: "<pr-oder-doku-pfad>"
arguments:
  - target
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Bash
disallowed-tools: Write Edit
metadata:
  version: "1.1.0"
  author: "agent-kit"
  category: "documentation-d7"
---

# Dokumentations-Review

Führt ein risikoorientiertes, nachvollziehbares Doku-Review durch: deterministische
Fehler zuerst über `doc-gate`, danach semantische Prüfung von Struktur, Aktualität und
Konsistenz zum verifizierten Code/den verbindlichen Dokumenten.

## Wann verwenden

- Doku-PR oder Doku-Änderung vor Merge prüfen.
- Bestehende Dokumentation regelmäßig auf Drift/Qualität auditieren.
- Prüfen, ob Compliance-/Betriebsdoku vollständig, faktenbasiert und freigabefähig ist.
- Als Doku-Baustein im read-only Review-Prozess.

## Voraussetzungen/Inputs

- Diff/geänderte Dateien, PR-/Issue-Kontext, betroffene Doku-Dateien.
- Verifizierter Code, Tests, Konfiguration, CLI-/Flag-/Env-Definitionen.
- Bindende Dokumente (`constitution.md`, ADRs, Tech Spec, PRD) und
  `.agents/rules/docs-project.md`.
- `doc-gate`-Konfiguration (`.doc-gate.json`) und Review-Berichtsformat des Projekts.

## Workflow

1. **Deterministisch prüfen:** `doc-gate` für geänderte Doku-Dateien ausführen
   (`--files` oder Default-Diff); Funde mit Datei:Zeile erfassen. Falls `llms.txt`
   vorhanden ist, Drift mit `llms-gen --dir . --check` (read-only) gegenprüfen.
   Zusätzlich `sdd lint` in sdd-Projekten.
2. **Typen/Struktur prüfen:** Jede Seite gegen Diátaxis klassifizieren; gemischte Seiten,
   falsche Navigation oder fehlende Cross-Links melden. Landing-Page/Router prüfen.
3. **Code↔Doku-Drift & Diagrammsprache prüfen:** Dokumentierte Pfade, CLI-Flags,
   Umgebungsvariablen, Konfiguration, Diagramme und Beispiele gegen den realen Code/die
   Tests abgleichen; prüfen, dass alle Diagramme (D2, Structurizr C4, README-SVGs)
   durchgängig auf Englisch beschriftet sind.
4. **Inhalt/Fakten prüfen:** Aussagen gegen Quellen; erfundene oder veraltete Angaben
   als Befund mit Beleg; fehlende Quellen/Annahmen markieren.
5. **Compliance-/Betriebsdoku prüfen:** Pflichtfelder/Template-Struktur, `[INFO MISSING]`-
   Liste, Maßnahmenplan bei Gaps, keine Secrets/Echtdaten, Entwurfsstatus und
   Freigabehinweis vorhanden.
6. **Guardrails prüfen:** Keine AI-Attribution, keine Secrets, keine unbeabsichtigten
   Code-/CI-/ADR-Änderungen, bestehende Gates nicht stummgeschaltet.
7. **Befund formatieren:** Schweregrad (P0–P3), Datei:Zeile, konkreter Nachweis/Eingabe,
   Ist/Soll, verletzte Regel, Status `BELEGT` oder `VERDACHT`; für geprüfte Bereiche ohne
   Befund eine kurze Zeile.

## Guardrails

- Im reinen Review-Modus strikt read-only: keine Dateien ändern, keine Commits, keine
  GitHub-Kommentare, kein Branch-/Working-Tree-Wechsel.
- Keine Vermutung als Befund verkaufen; Verdacht kennzeichnen und Belegstelle nennen.
- Keine Architektur-/Produktentscheidungen selbst treffen; Widersprüche an Auftraggeber/Mensch.
- Keine Secrets/echten personenbezogenen Daten in Berichte kopieren.
- Keine Security-/Review-Gates eigenmächtig umgehen oder stumm schalten.

## Verifikation

- `doc-gate`-Exitcode und Funde dokumentiert; `SKIP`-Gründe (fehlende optionale Tools)
  genannt.
- Jeder semantische Befund hat Datei:Zeile plus konkretes Soll/Ist und Status.
- Abgleich gegen Code/Tests/CLI-Hilfe für alle geänderten Doku-Aussagen.
- Bei Doku-Erstellung/-Änderung: realer Diff auf Scope-Einhaltung geprüft.

## Abschlussbericht

1. Geprüfte Dateien/Commits und Quellen.
2. Deterministische Ergebnisse (`doc-gate`, ggf. `sdd lint`) mit Exitcode.
3. Semantische Befunde nach Schweregrad sortiert; geprüfte Bereiche ohne Befund knapp.
4. Offene Fragen/Entscheidungen an Auftraggeber/Mensch.
5. Verdict: merge / merge nach Fixes / do not merge.

## Nachbar-Skills

- `documentation` (Router)
- `docs-information-architecture` (D2)
- `api-docs` (D4)
- `compliance-docs`, `operations-docs` (D5/D6)
- `project-docs`, `architecture-diagrams` (D1)
