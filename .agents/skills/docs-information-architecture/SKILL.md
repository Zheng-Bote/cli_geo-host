---
name: docs-information-architecture
description: Strukturiert, auditiert und migriert Dokumentation nach Diátaxis (Tutorials, How-to Guides, Referenz, Explanation), plant Docs-Sites (Starlight, Docusaurus, VitePress, MkDocs Material), Navigation, Versionierung, Suche, Redirects und Docs-as-Code-Checks. Verwenden bei unklarer Doku-Struktur, gemischten Seiten, README-Aufteilung, Docs-Site-Konzept oder Doku-für-AI-Konventionen.
when_to_use: Verwenden bei Diátaxis-Audit, README-Aufteilung, Docs-Site-Konzept, Navigation, Versionierung, llms.txt oder Doku-für-KI-Struktur.
argument-hint: "<docs-pfad-oder-thema>"
arguments:
  - pfad
license: MIT
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.1.0"
  author: "agent-kit"
  category: "documentation-d2"
---

# Dokumentations-Informationsarchitektur & Docs-as-Code

Macht Doku auffindbar und wartbar: jede Seite erfüllt genau einen Zweck nach Diátaxis,
eine Docs-Site mirror die Nutzerziele, und Doku lebt als Code im Repository.

## Wann verwenden

- Neue Doku-Struktur oder Docs-Site planen.
- Bestehende Doku wirkt „konfus“ oder Seiten mischen Tutorial, Anleitung, Referenz und
  Erklärung.
- Zu langes README in einen `docs/`-Ordner aufteilen.
- Doku-PRs auf Typverletzungen, Navigation oder Link-/Qualitätschecks prüfen.
- Doku so aufbauen, dass Menschen und KI-Agenten sie vorhersehbar nutzen können.
- `/llms.txt` (und optional `llms-full.txt`), Markdown-Versionen von Seiten oder ein
  `AGENTS.md` für Coding-Agenten ergänzen bzw. prüfen.
- Doku so umstrukturieren, dass Chatbots, RAG-Pipelines oder Coding-Agenten Inhalte
  nicht mehr falsch zitieren bzw. Inhalte nur in Bildern/Tabs/clientseitigem Rendering
  verstecken.

## Voraussetzungen/Inputs

- Bestehende Doku-Dateien, README, `docs/`, ggf. Docs-Site-Konfiguration.
- Zielgruppe, Produkt-/Projektkontext und verbindliche Architektur-/ADR-Dokumente.
- Vorhandene Werkzeuge und CI (z. B. Link-Checker, Markdown-Linter, Site-Build).
- `.agents/rules/docs-project.md` und `.doc-gate.json`, falls vorhanden.

## Workflow

1. **Inventar erstellen:** alle Seiten mit Pfad, Titel, Kurzbeschreibung und ungefährer
   Größe erfassen; es müssen nicht alle Metriken automatisch erhoben werden.
2. **Nach Diátaxis klassifizieren** (Kompass):

   | | Aneignung (lernen) | Anwendung (arbeiten) |
   | :--- | :--- | :--- |
   | **Handlung** | Tutorial | How-to Guide |
   | **Kognition** | Explanation | Referenz |

   Gemischte Seiten als „mixed“ markieren und in die vier Quadranten aufteilen.
3. **Zielstruktur festlegen:** vier Hauptbereiche (`Tutorials`, `How-to Guides`,
   `Referenz`, `Explanation`) plus Landing-Page als Router. Navigation nach Nutzerzielen,
   nicht nach Code-Modulen; Referenz spiegelt die Code-/CLI-Struktur.
4. **Migration planen und umsetzen:** Seiten einzeln verschieben/aufteilen, Cross-Links
   statt Duplikate, Redirects für bewegte Seiten, veraltete Seiten löschen.
5. **Schreibregeln je Typ anwenden:**
   - Tutorial: ein garantierter Pfad, keine Wahlmöglichkeiten, sichtbare Zwischen-
     ergebnisse, end-to-end getestet.
   - How-to: zielorientierter Titel, annahmegemäß kompetente Nutzer, keine
     Grundlagen, realistische Abzweige/Fehlerfälle.
   - Referenz: knapp, vollständig, konsistent, aus Code/OpenAPI generiert wo möglich.
   - Explanation: Kontext, Hintergründe, Trade-offs, Alternativen; keine Schrittlisten.
6. **Docs-as-Code einrichten:** Doku im selben Repo wie Code, Änderungen mit Code
   ausliefern; lokale/CI-Checks für Links (`doc-gate`, optional `lychee`), Prosa
   (optional `vale`), Rechtschreibung und getestete Codebeispiele (`doc-gate`).
7. **Docs-Site bewerten (nur bei Bedarf):** Generator nach Projektkontext wählen:
   Starlight (Astro) für schnelle statische Doku, Docusaurus für React/Versionierung,
   VitePress für Vue, MkDocs Material für Python/Markdown. Versionierung nur für
   tatsächlich genutzte Major-Linien; Suche (Pagefind/lokal oder Algolia) passend zur
   Größe; Preview-Deploys pro PR.
8. **Doku-für-AI:** stabile Pfade, sprechende Dateinamen, Frontmatter mit `type` und
   klaren Überschriften, kurze fokussierte Seiten, Querverweise statt Duplikate; bei
   Bedarf die Konventionen aus „Docs für KI-Agenten & LLMs“ unten anwenden.

## Docs für KI-Agenten & LLMs

### `llms.txt` (llmstxt.org v2.1)

- Ort: `/llms.txt` oder beliebiger Unterpfad wie `/docs/llms.txt` (gilt für alle
  URLs darunter; bei mehreren Dateien gewinnt die spezifischere).
- Reihenfolge der Abschnitte; nur die H1 ist Pflicht:
  1. Optionales Byte-Order-Mark (BOM)
  2. `# Project name` (H1)
  3. `> Ein-Absatz-Zusammenfassung` (Blockquote): was es ist, für wen
  4. Optional eigenständige Zeile `Base URL: https://.../` im Kopfbereich (gegen die
     relative Links aufgelöst werden; ohne `Base URL:` gilt die URL/der Pfad von `llms.txt`)
  5. Optional Prosa/Stichpunkte/Codeblöcke/H3+ im Kopfbereich (H1 und H2 sind reserviert)
  6. `## Section`-Dateilisten (optionale Kurzbeschreibung + `- [Name](url): optionale Notiz`)
- Links auf die **Markdown-Versionen** (`.md`), nicht auf HTML; die Notiz nach `:`
  beschreibt in einer Zeile, welche Frage die Seite beantwortet.
- `llms-full.txt` ist kein Teil der Spezifikation; im Repo-Modus von `agent-kit`
  (`bin/llms-gen`) wird bewusst keine `llms-full.txt` erzeugt.
- Aus der Dokuquelle deterministisch generieren (z. B. `llms-gen --dir .`), nie als
  handgepflegte Kopie; Struktur, Links und Drift mit `doc-gate` prüfen.

### Markdown-Versionen von Seiten

- Konvention: `page.html` → `page.html.md` (oder `page.md`); Verzeichnis-URLs →
  `index.html.md`/`index.md`.
- Auffindbarkeit über Standard-Link-Relations (HTML `<link>` oder HTTP `Link:`-Header):
  - `rel="alternate" type="text/markdown"` verweist auf die Markdown-Version einer Seite
  - `rel="describedby"` verweist auf die zuständige `llms.txt` (z. B. `/docs/llms.txt`)
- `Accept: text/markdown` ist eine Community-Konvention ohne formalen Standard: als
  zusätzliche Inhaltsaushandlung unterstützen, nie statt der `.md`-URLs.
- Bei inhaltsaushandelnden Antworten `Vary: Accept` senden, damit Caches Browser nicht
  fälschlich Markdown liefern.
- Markdown zur Build-Zeit aus derselben Quelle wie HTML erzeugen; MDX-Komponenten zu
  einfachem Markdown reduzieren, Tabs/Includes inline auflösen, Navigation,
  Cookie-Banner und Footer entfernen.

### `AGENTS.md` für Repositories

- Plain Markdown im Repo-Root, gelesen von Coding-Agenten (u. a. OpenCode, Codex, Cursor,
  Copilot-Agent, Gemini CLI); die nähere `AGENTS.md` zur bearbeiteten Datei gewinnt, der
  Nutzer-Prompt überschreibt sie.
- Inhalt: **Setup** (Versionen, Installations-/Dev-Befehle), **Checks** (vor Abschluss
  auszuführen; Einzeltest-Kommando), **Konventionsgrenzen** (z. B. wo Server-Code liegt
  und was ihn nicht importieren darf; Migrationsregeln), **Don't** (z. B. keine
  `.env*` committen, keine Abhängigkeiten ohne Auftrag ändern).
- Kurz halten: Befehle, Grenzen, Stolperfallen. Was Menschen brauchen, gehört ins
  README; was Agenten falsch machen, ins `AGENTS.md`.
- Jeder Befehl muss exakt so laufen; versioniert halten und in einem sauberen Checkout
  prüfen. Bei OpenCode kann `opencode.json` mit `"instructions"` weitere Dateien laden.

### Seiten, die gut abrufbar sind

- Ein Thema pro Seite, eine Frage pro Abschnitt; beschreibende Überschriften
  („Fehlgeschlagenen Job erneut versuchen“, nicht „Überblick“).
- Jeden Abschnitt eigenständig formulieren: Produkt und Version nennen, kein „wie oben“.
- Codeblöcke vollständig: Imports, Installationsbefehl, Env-Variablen, erwartete Ausgabe.
- Versionen und Defaults explizit nennen; veraltete APIs mit Ersatz direkt markieren.
- Fakten als Text, nicht nur in Bildern, Diagrammen, Tabs oder Tooltips.
- Tabellen für Parameter (Name, Typ, Default, Beschreibung).

## Guardrails

- Keine fremden Doku-Generatoren oder Tooling-Abhängigkeiten ohne Bedarf einführen;
  Projektvorgaben/ADRs haben Vorrang.
- Keine Architektur- oder Produktentscheidungen in Doku erfinden; Widersprüche melden.
- Keine bestehenden Seiten stillschweigend löschen oder umbenennen ohne Redirects/
  Verweisprüfung.
- Keine Secrets, internen URLs mit Credentials oder personenbezogenen Echtdaten –
  auch nicht in `llms.txt`-, Markdown-Exporten oder `AGENTS.md`.
- Nicht behaupten, `llms.txt` verbessere Suchrankings oder ein bestimmter Crawler
  nutze es.
- Keine Schema-/Build-Änderungen außerhalb des beauftragten Doku-Scopes.

## Verifikation

- `doc-gate` über alle geänderten Markdown-/SVG-Dateien (Links, SVG/Offline,
  Pflicht-Frontmatter).
- Alle relativen Links und Bildpfade gegen existierende Dateien geprüft.
- Seiten gegen Diátaxis-Typregeln prüfen: ein Quadrant pro Seite, keine Mischung.
- Bei Docs-Site: Site-Build und Link-Check laufen lassen oder als `SKIP` mit Grund
  berichten; Redirects/Preview prüfen.
- Docs für KI: `llms.txt` beginnt (nach optionalem BOM) mit H1, danach Blockquote
  (und optional `Base URL:`); alle Links lösen auf und zeigen auf `.md`-Versionen.
  Im Repo-Modus mit `llms-gen --dir . --check` und `doc-gate` prüfen (Format-/Linkfehler
  = `FAIL`, fehlendes Blockquote/Kurznotiz oder Drift = `WARN`, `--strict` = Exit `1`).
  Bei Docs-Sites liefert `Accept: text/markdown` `content-type: text/markdown` und
  `vary: Accept`; `.md`-URLs enthalten kein HTML/MDX.
  Jeden Befehl aus `AGENTS.md` in einem sauberen Checkout ausführen; ein Agent mit
  `llms.txt` plus einer Seite beantwortet eine Frage mit korrekter Version.
- In sdd-Projekten: `sdd lint` ohne neue Befunde.

## Abschlussbericht

1. Inventar-/Klassifikationstabelle (Seite, Typ, Aktion keep/split/merge/move).
2. Zielstruktur und vorgenommene Änderungen (Dateien, Redirects; ggf. angelegte
   KI-Doku-Artefakte `llms.txt`, Markdown-Exporte, `AGENTS.md`).
3. Ausgeführte Checks und offene Tools (`SKIP`).
4. Offene Fragen/Code↔Doku-Widersprüche an Auftraggeber/Mensch.
5. Finaler `git status --short`.

## Nachbar-Skills

- `technical-writing` für Prosa und Developer Content
- `api-docs` für API-/OpenAPI-Referenz
- `project-docs` für README/CHANGELOG/arc42
- `docs-review` für Doku-Audits
