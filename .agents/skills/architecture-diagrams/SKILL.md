---
name: architecture-diagrams
description: Codebasierte Architekturdiagramme mit D2 (TALA) plus C4 System Context mit Structurizr erstellen oder aktualisieren. Hat das Projekt eine arc42-Datei, sind die Diagramme die Bilder von arc42 und die Erklärungen stehen dort. Verwenden bei „Architekturdiagramme“, „D2“, „C4“, „Structurizr“, „arc42 bebildern“ oder wenn ein PR Architektur ändert und Diagramme nachgezogen werden müssen.
when_to_use: Verwenden bei Architekturdiagrammen mit D2 (TALA), C4 System Context mit Structurizr, arc42-Bebilderung oder wenn ein PR die Architektur ändert.
argument-hint: "<zielordner-oder-diagramm>"
arguments:
  - zielordner
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.1.0"
  author: "agent-kit"
  category: "documentation-d1"
---

# Architektur-Diagramme mit D2 (und arc42)

Du arbeitest als Senior Software Architect und D2-/Structurizr-Spezialist. Analysiere das Repository und erstelle oder aktualisiere eine präzise, **aus dem Code belegte** Diagrammsammlung mit D2 und eine C4-System-Context-Ansicht mit Structurizr.

## Wann verwenden

- Architekturdiagramme mit D2 (TALA) bzw. C4 System Context mit Structurizr erstellen
  oder aktualisieren.
- Eine `arc42`-Datei bebildern oder Diagramme nach einer Architekturänderung
  nachziehen.
- Den kompakten Editorial-Steckbrief `docs/diagrams/architecture.svg` für die
  Haupt-`README.md` mit `project-docs` abstimmen.
- Router-Einstieg: `documentation`; deterministische Prüfung über `doc-gate`.

## Voraussetzungen/Inputs (vor dem Start klären, sonst aus dem Projekt ableiten)

- **Diagrammsprache (Beschriftungen):** Grundsätzlich **immer Englisch** (Knoten, Kantenlabels, Titel, Beschreibungen, Legenden und Structurizr-Texte), unabhängig von der Sprache der umgebenden Dokumentation oder README.
- **Zielordner:** `./docs/architecture`, verbindlich, sofern ein ADR des Projekts nichts anderes festlegt.
- **Maximale Diagrammzahl:** nur so viele wie nötig, meist 4–8.
- **Zielgruppe:** Entwickler:innen, sofern nicht anders angegeben.
- **arc42-Modus:** aktiv, wenn das Projekt eine arc42-Datei hat (z. B. `docs/arc42.md`, `artifacts.architecture` in `sdd.config.yaml`).

## Projektregeln haben Vorrang

Lies zuerst `AGENTS.md`/`CLAUDE.md`, die Verfassung und die ADRs. Gibt es ein ADR zu Diagrammen (Ordner, Sprache, Werkzeuge), gilt es vor diesem Skill. Ist die Einführung von D2/Structurizr ADR-pflichtig und fehlt das ADR, schreibe zuerst das ADR und warte auf die Entscheidung des Menschen.

## Guardrails

- Alle Diagrammbeschriftungen (D2, Structurizr C4, SVGs) sind grundsätzlich **immer auf Englisch** verfasst, auch wenn Fließtext und `arc42` auf Deutsch geschrieben sind.
- Keine Architektur erfinden: jede Komponente, Schnittstelle und jeder Datenfluss ist
  durch Code, Konfiguration, Tests, Build-Dateien oder ADR belegt; Vermutungen markieren.
- Keinen Anwendungscode ändern; erlaubt sind `docs/architecture/`, die arc42-Datei und
  Verweise aus README/Guides auf die Diagramme.
- Keine externen Icons/Fonts/URLs in SVGs; keine Secrets oder personenbezogenen Daten.
- Werkzeuge nicht ungefragt installieren; fehlende Werkzeuge/Exporte als offen melden.
- Bestehende Review-/Security-Gates und Diagramm-Konventionen nicht umgehen.

## Nicht verhandelbare Vorgaben

1. D2- und Structurizr-Diagramme für arc42 liegen ausschließlich unter `./docs/architecture/`.
   *(Ausnahme: Das kompakte Editorial-Übersichts-SVG `docs/diagrams/architecture.svg` für die Main-`README.md` wird über den Skill `project-docs` gepflegt — nicht als Duplikat entfernen, sondern fachlich konsistent halten.)*
2. Pro Diagramm eine lesbare `.d2`-Quelle **und** ein gerendertes `.svg` (Anzeigeformat, wird committet). Es gibt genau eine Quelle je Diagramm: Mermaid-Blöcke oder handgezeichnete Bilder mit gleichem Inhalt werden ersetzt, nicht dupliziert.
3. Zusätzlich ein C4 System Context unter `./docs/architecture/structurizr/`: `workspace.dsl` (maßgebliche Modellquelle), `SystemContext.svg`, `SystemContext-key.svg` (Legende), `render.sh`.
4. Der C4 System Context ist die **zweite Darstellung** von `00-system-context`, ohne eigene Nummer.
5. **Dokumentation:**
   - **arc42-Modus:** Die arc42-Datei bindet die SVGs im passenden Abschnitt ein und erklärt sie (3–6 Bulletpoints je Diagramm). Annahmen und offene Fragen kommen in den Abschnitt *Risiken und technische Schulden* bzw. werden im jeweiligen Abschnitt als Annahme markiert. `docs/architecture/README.md` ist dann **nur** Index (Nummer, Diagramm, Fokus, arc42-Abschnitt, Link), Render-Anleitung und Quellenliste. Sie enthält keine eigenen Architekturerklärungen.
   - **Ohne arc42:** `docs/architecture/README.md` ist das Hauptdokument (Aufbau siehe Phase 4).
6. **Keinen Anwendungscode ändern.** Erlaubt sind `docs/architecture/`, die arc42-Datei und Verweise aus README/Guides auf die neuen SVGs.
7. **Nichts erfinden.** Jede Komponente, Schnittstelle und jeder Datenfluss ist durch Code, Konfiguration, Tests, Build-Dateien oder ein ADR belegt. Vermutungen werden markiert (`?` im Label) und als Annahme geführt.
8. Keine Secrets, Tokens, Zugangsdaten, internen URLs mit Credentials oder personenbezogenen Daten.

## Workflow

### Phase 1: Analyse

1. Root-`README.md`, arc42, ADRs und relevante Doku lesen.
2. Manifeste und Build-Dateien lesen (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `Makefile`, `Dockerfile`, Compose-Dateien, CI-Workflows, Interface-Definitionen wie WIT/OpenAPI/Proto).
3. Identifizieren: Einstiegspunkte (CLI, HTTP, UI, Worker), zentrale Module und Verantwortlichkeiten, Datenflüsse und Persistenz, externe Systeme und Systemgrenzen, Konfigurations- und Secret-Quellen, Build/Test/Deployment, Sicherheitsgrenzen (Sandbox, Capabilities, Trust Boundaries).
4. Vorhandene Diagramme sichten (`docs/architecture`, Mermaid in arc42, Bilder in `docs/img` o. ä.): gute Inhalte übernehmen, doppelte Quellen auflösen.
5. Quellen notieren: Dateien und zentrale Symbole (z. B. `crates/host/src/main.rs`, `AppConfig::load`).
6. Werkzeuge prüfen: `d2 --version` (TALA ab 0.10 eingebaut; getestet mit 0.10.1) und `structurizr version`. Fehlt etwas, nicht ungefragt installieren: nachfragen oder Quellen liefern und den Export als offen markieren. Ohne TALA auf `--layout=elk` ausweichen und das dokumentieren.

## Phase 2: Diagrammauswahl

Nach der tatsächlichen Architektur wählen. Ein Diagramm beantwortet eine Frage.

- **Fast immer:** `00-system-context`, `01-building-blocks` (Module/Komponenten), `02-…-flow` (zentraler Laufzeitablauf), `03-deployment`.
- **Je nach Projekt:** Sequenz eines kritischen Aufrufs, Plugin-/Extension-Architektur, Sicherheits-/Capability-Matrix bzw. Trust Boundaries, Datenmodell/ER, Konfigurationsvorrang, Event-Flow, State Machine, CI/CD.
- **arc42-Zuordnung:** Kontext → §3, Bausteine → §5, Abläufe/Sequenzen → §6, Deployment → §7, Sicherheit/Persistenz/Querschnitt → §8.

## Phase 3: D2-Konventionen

```d2
vars: {
  d2-config: {
    layout-engine: tala
    theme: 0
    pad: 28
  }
}
```

- Dateinamen: zweistellig nummeriert, kebab-case (`00-system-context.d2`).
- Konsistente semantische Klassen (`classes:`) für: interne Komponente, externes System, Daten/Speicher, Sandbox/Grenze, optional, Fehler-/Fallback-Pfad. Dieselben Klassen in allen Diagrammen.
- Helle, kontrastreiche Farben; keine externen Icons, Fonts oder URLs, damit die SVGs offline funktionieren.
- Kantenlabels sind **englisch**, beginnen mit einem Verb und bleiben kurz (`reads`, `writes`, `calls`, `falls back to`).
- Vollständige IDs (`host.storage`), keine doppelten Knoten durch falsche Container-Referenzen.
- Pipelines: Container als Spalten (`grid-columns`), innen `direction: down`.
- Höchstens ca. 12–15 sichtbare Knoten; lieber Übersicht + Detail. Seitenverhältnis ca. 1:1 bis 3:1, nie über 4:1.
- Alle Beschriftungen vollständig sichtbar, keine Überlappungen.

## Phase 3b: Structurizr C4 System Context

- **People:** direkte menschliche Nutzer. **System in Scope:** genau eines. **Externe Systeme:** direkt verbundene Dienste; eingebettete Bibliotheken nur, wenn architektonisch prägend (begründen).
- Beziehungen mit englischer Beschreibung und Technologie. Alle Namen, Beschreibungen und View-Titel im `workspace.dsl` sind englisch. Keine internen Module im System Context.
- Konsistent zu `00-system-context`; Abweichungen erklären.
- View-Key `SystemContext`, damit `SystemContext.svg` und `SystemContext-key.svg` stabil entstehen:

```text
views {
  systemContext system "SystemContext" "System Context – <Projekt>" {
    include *
    autolayout tb
  }
}
```

- Styles inline in der DSL, kein Theme aus dem Netz.
- `structurizr/render.sh`:

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
command -v structurizr >/dev/null 2>&1 || { echo "Fehler: structurizr ist nicht installiert." >&2; exit 1; }
structurizr validate -w workspace.dsl
structurizr export -w workspace.dsl -f svg -o .
```

## Phase 4: Dokumentation

**arc42-Modus:** In jedem betroffenen arc42-Abschnitt das SVG mit relativem Pfad einbinden, darunter 3–6 Bulletpoints (was zu sehen ist, warum relevant, Bezug auf ADRs). In §3 beide Darstellungen: zuerst D2, dann C4 mit Legende direkt darunter, plus ein Satz zum Unterschied. Ersetzte Mermaid-Blöcke entfernen. `docs/architecture/README.md` als Index:

1. Titel, Zweck, Stand (Datum, `git rev-parse --short HEAD`)
2. Tabelle: Nr. | Diagramm | Fokus | arc42-Abschnitt | SVG
3. Quellen (analysierte Dateien, Symbole)
4. Rendering (Befehle, Voraussetzungen)

**Ohne arc42:** README mit Titel/Zweck, Stand, Übersichtstabelle, Architekturüberblick, Diagrammen mit Erklärung (in „00 · Systemkontext“ D2 und C4 mit Legende), Annahmen und offenen Fragen (getrennt von Fakten), Quellen, Rendering.

## Verifikation (Phase 5: Rendering und Qualitätssicherung)

Zusätzlich zu den folgenden Prüfungen `doc-gate` über die geänderten Diagramm-/Doku-Dateien
ausführen (SVG-Offline, Geometrie, Links).

`docs/architecture/render.sh` (ausführbar):

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
command -v d2 >/dev/null 2>&1 || { echo "Fehler: d2 ist nicht installiert." >&2; exit 1; }
for source in *.d2; do
  d2 --layout=tala "$source" "${source%.d2}.svg"
done
if [ -x structurizr/render.sh ]; then
  structurizr/render.sh
fi
```

Prüfen:
1. Jedes SVG existiert, ist nicht leer, hat eine plausible `viewBox` und lädt keine externen Ressourcen (`grep -E 'https?://' *.svg` zeigt nur SVG-Namespaces).
2. Kontrollansicht: jedes SVG ansehen (z. B. als PNG rendern und lesen). Keine abgeschnittenen oder überlappenden Labels, Seitenverhältnis ≤ 4:1. Unleserliches vereinfachen oder aufteilen, nicht abliefern. Temporäre PNGs löschen.
3. `structurizr validate -w workspace.dsl` endet mit Exit-Code 0.
4. Alle Links in arc42, `docs/architecture/README.md`, README und Guides zeigen auf existierende Dateien; keine Verweise mehr auf entfernte Bilder.
5. In sdd-Projekten: `sdd lint` ohne neue Befunde.

## Abschlussbericht (Phase 6)

Liste der erstellten, geänderten und entfernten Dateien; kurze Beschreibung jedes Diagramms mit arc42-Abschnitt; Hinweis, dass `00` als D2- und C4-Ansicht vorliegt; wichtigste Annahmen; Render-Befehl; Punkte, die fachlich geprüft werden sollten.

## Akzeptanzkriterien

- [ ] Alle Diagramme liegen in `./docs/architecture/` als `.d2` und `.svg`; je Diagramm genau eine Quelle.
- [ ] `structurizr/workspace.dsl`, `SystemContext.svg`, `SystemContext-key.svg`, `render.sh` vorhanden; `validate` erfolgreich.
- [ ] arc42-Modus: SVGs in den passenden arc42-Abschnitten eingebunden und erklärt; README ist nur Index. Sonst: README erklärt alle Diagramme.
- [ ] §3/„00 · Systemkontext“ zeigt D2 **und** C4 mit Legende; beide inhaltlich konsistent.
- [ ] Ersetzte Mermaid-Blöcke und Altbilder entfernt, alle Verweise umgestellt, alle Links funktionieren.
- [ ] Alle Diagramme (D2, Structurizr C4, SVGs) sind durchgängig auf Englisch beschriftet.
- [ ] Diagramme aus dem Code belegt, Vermutungen markiert, keine Secrets.
- [ ] Kein Anwendungscode verändert; `render.sh` funktioniert.
- [ ] Diagramme bei üblicher Bildschirmbreite lesbar.
