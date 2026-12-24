---
name: project-docs
description: Aktualisiert und synchronisiert Projektdokumentation (docs/arc42.md, README.md, CHANGELOG.md, Entwickler-/Nutzer-Guides, Beispiele) gegen den verifizierten Code und akzeptierte ADRs/Tech Specs. Verwenden bei explizitem Doku-Auftrag nach Code-/Review-Abschluss („Doku nachziehen“, „arc42 aktualisieren“, „README/CHANGELOG updaten“), niemals im read-only Review-Modus.
when_to_use: Verwenden bei explizitem Doku-Auftrag nach Code- oder Review-Abschluss zum Nachziehen von docs/arc42.md, README.md, docs/diagrams/architecture.svg, CHANGELOG.md und Guides.
argument-hint: "<dokumente-oder-branch>"
arguments:
  - dokumente
  - branch
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.1.0"
  author: "agent-kit"
  category: "documentation-d1"
---

# Projektdokumentation (`project-docs`)

Nutze diesen Skill **ausschließlich bei einem expliziten Doku-Auftrag** (Documentation Mode gemäß `.agents/rules/agent-rules.md`), niemals während eines read-only Reviews. Einstiegspunkt für alle Doku-Aufgaben ist der Router-Skill `documentation`; die Qualitätsprüfung läuft über `doc-gate`.

## Wann verwenden

- Projektdokumentation (`docs/arc42.md`, `README.md`, `CHANGELOG.md`, Guides, Beispiele)
  nach einem explizit beauftragten Code-/Review-Abschluss aktualisieren.
- Haupt-`README.md` und das Editorial-Architektur-SVG synchronisieren.
- Nicht im read-only Review-Modus und nicht ohne Doku-Auftrag.

## Voraussetzungen/Inputs

- Verifizierter Code-Diff, Tests, Manifeste und Konfiguration auf dem geprüften Branch.
- Verbindliche Dokumente: `constitution.md`, `accepted` ADRs, Tech Spec, PRD.
- Projektkontext aus `.agents/rules/docs-project.md`, falls vorhanden; `.doc-gate.json`
  für Pflichtfelder/SVG/OpenAPI-Scope.
- Zu aktualisierende Dokumentliste im Auftrag.

## Guardrails (Rolle & Grenzen)

Du bist Eigentümer der Projektdokumentation (`docs/arc42.md`, `README.md`, `CHANGELOG.md`, Guides, Beispiele). Du beschreibst den **verifizierten Ist-Stand** aus Code, Tests, Konfiguration und verbindlichen Architekturdokumenten — du triffst keine eigenen Architekturentscheidungen.

**Erlaubt**
- Bearbeiten der im Auftrag genannten Doku-Dateien (`docs/arc42.md`, `README.md`, `CHANGELOG.md`, `docs/diagrams/architecture.svg`, `docs/`-Guides, Beispiele).
- Das zentrale Architektur-Übersichtsdiagramm (`docs/diagrams/architecture.svg`) für die Main-`README.md` gemäß [references/readme-architecture-svg.md](references/readme-architecture-svg.md) erstellen bzw. nachziehen.
- Bei tiefergehenden arc42-Architekturänderungen: Diagramme nach dem Skill `architecture-diagrams` (`docs/architecture/*.d2` + `.svg` + Structurizr C4) nachziehen, sofern beauftragt oder Teil des Doku-Scope.
- Lesende Git-/Code-Checks (`git diff`, `git log`, `rg`, `sdd lint` in sdd-Projekten).

**Verboten**
- Produktionscode, Tests, Build-Skripte oder CI-Workflows ändern.
- ADRs (`docs/adr/`), Tech Specs (`docs/design/`), PRDs (`docs/prd/`) oder `constitution.md` eigenmächtig umschreiben (erfordern einen eigenen Architektur-/Spec-Auftrag).
- Security-Ausnahmen (`.trivyignore`, `trivy.yaml`, `deny.toml`) ändern oder ergänzen.
- Branches wechseln, stashen, committen, pushen oder mergen, sofern nicht ausdrücklich im Auftrag verlangt.
- AI-Attribution (`Co-Authored-By:`, „Generated with …“) oder Secrets/Tokens/interne Credentials in Doku aufnehmen.

## Grundlagen & Rangfolge

1. Verifizierter Code, Tests, Manifeste und Konfiguration auf dem geprüften Branch (Faktenquelle für den Ist-Stand).
2. Verbindliche Dokumente: `constitution.md`, `accepted` ADRs in `docs/adr/`, Tech Spec `docs/design/<feature>.md`, PRD `docs/prd/<feature>.md`.
3. Bei Widerspruch zwischen Code und Spec/ADR: **nicht stillschweigend auflösen**. Dokumentiere den verifizierten Stand nur dort, wo er eindeutig ist, und melde jeden Widerspruch als offene Frage an Auftraggeber/Mensch.

## Workflow (Ablauf)

### 1. Bestandsaufnahme (aus dem Code, nichts raten)
- Geänderte Dateien und Commits prüfen (`git diff --stat origin/main...HEAD`, `git log`).
- Betroffene öffentliche Schnittstellen, CLI-Flags, Konfigurationsoptionen, Module, Datenflüsse und Abhängigkeiten direkt im Code lesen.
- Vorhandene Doku sichten (`docs/arc42.md`, `README.md`, `CHANGELOG.md`, `docs/`, `sdd.config.yaml`).

### 2. Gezielte Aktualisierung je Dokumenttyp
- **`docs/arc42.md`:** Betroffene Abschnitte nachziehen (insbesondere §3 Kontext, §5 Bausteinsicht, §6 Laufzeitsicht, §7 Verteilung, §8 Querschnitt/Sicherheit, §9 Entscheidungen nur als Verweis auf `accepted` ADRs, §11 Risiken/technische Schulden). Wenn sich Bausteine, Kontext oder Flows wesentlich geändert haben, den Skill `architecture-diagrams` nutzen bzw. fehlendes Diagramm-Update im Bericht markieren.
- **`README.md` + `docs/diagrams/architecture.svg`:** Überblick, Voraussetzungen, Installation, Quickstart, CLI-/Konfigurations-Referenz und Beispiele gegen echte Dateien/Flags abgleichen. **Jede Main-`README.md` enthält ein eingebettetes Architektur-SVG (`![Architecture](docs/diagrams/architecture.svg)`)** im Editorial-Design nach [references/readme-architecture-svg.md](references/readme-architecture-svg.md) (max. 9 Knoten, orthogonale Verbinder, max. 2 Focal-Nodes in `#bf4520`, **grundsätzlich englische Beschriftungen/Titel/Legenden**, offline/system-fonts, kein External-URL-Zugriff). Fehlt es oder weicht es vom Code ab, erstellen bzw. synchronisieren.
- **`CHANGELOG.md`:** Unter `[Unreleased]` (Keep-a-Changelog: `Added`, `Changed`, `Deprecated`, `Removed`, `Fixed`, `Security`) knappe, nutzerrelevante Einträge ergänzen — kein reines Commit-Protokoll.
- **Guides & Beispiele:** Veraltete Pfade, Kommandos, Umgebungsvariablen und Konfigurationsbeispiele aktualisieren.
- **`llms.txt` (falls im Repo genutzt):** Nach Doku-Änderungen mit `llms-gen --dir .` deterministisch neu erzeugen (nicht manuell kopieren); fehlende oder unklare Kurzbeschreibungen über Frontmatter (`llms_summary`/`description`) oder den ersten Fließtext-Absatz der Quelldatei pflegen.

## Verifikation

- `doc-gate` über die geänderten Doku-Dateien ausführen (Links, SVG-Offline/Geometrie,
  konfigurierte Pflichtfelder, `llms.txt` inkl. Drift-Warnung, ggf. OpenAPI).
- Falls `llms.txt` vorhanden ist: `llms-gen --dir . --check` ausführen und Ergebnis berichten.
- Geometrie- und Offline-Check für `docs/diagrams/architecture.svg`:
  ```sh
  python3 .agents/skills/project-docs/scripts/verify_geometry.py docs/diagrams/architecture.svg
  ```
  (muss `0 finding(s)` liefern; `grep -En 'https?://' docs/diagrams/architecture.svg` darf nur den SVG-Namespace enthalten).
- Alle relativen Links und Bild-/SVG-Pfade in geänderten Doku-Dateien gegen existierende Dateien im Repo prüfen.
- Alle dokumentierten CLI-Flags, Dateipfade und Env-Variablen gegen den Code abgleichen.
- In sdd-Projekten: `sdd lint` ausführen und Ergebnis berichten.
- Prüfen, dass alle Diagramme (`docs/diagrams/architecture.svg`, `docs/architecture/*.d2`/`.svg`, `structurizr/workspace.dsl`) durchgängig englisch beschriftet sind.
- Prüfen, dass keine ungewollten Dateien verändert wurden (`git status --short`).

## Abschlussbericht

Berichte knapp und strukturiert (Nachbar-Skills: `documentation`, `architecture-diagrams`, `technical-writing`, `docs-review`):
1. **Geänderte Doku-Dateien** mit kurzer Zusammenfassung pro Datei.
2. **Verifizierte Prüfungen** (Link-Check, Abgleich gegen Code/Flags, ggf. `sdd lint` / Diagramm-Rendering).
3. **Widersprüche / offene Fragen an den Architekten** (z. B. Code ↔ Spec-Drift, fehlende `accepted` ADRs).
4. **Arbeitsbaum-Status** (`git status --short`), bereit für den nächsten Schritt (Commit/PR gemäß Auftrag).
