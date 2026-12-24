---
name: technical-writing
description: Verfasst und überarbeitet technische Dokumentation und Developer Content auf Deutsch: Zielgruppe und Struktur klären, Tutorials/How-tos/Referenzen/Explanation, lauffähige Codebeispiele mit Ausgabe, Scanning-freundliche Prosa, Editing-Passes und Entwickler-Blogposts. Verwenden bei Texten, Anleitungen, Readmes, Tutorials, API-Beispieltexten oder Blogartikeln für Entwickler.
when_to_use: Verwenden beim Verfassen, Kürzen oder Redigieren technischer Anleitungen, Tutorials, How-tos, Readmes oder Entwickler-Blogposts auf Deutsch.
argument-hint: "<datei-oder-thema>"
arguments:
  - ziel
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.1.0"
  author: "agent-kit"
  category: "documentation-d3"
---

# Technisches Schreiben & Developer Content

Schreibt praxisnahe, prüfbare Texte für die jeweilige Zielgruppe. Jeder Text beantwortet
eine konkrete Leserfrage, zeigt lauffähige Beispiele und überlässt Typ-spezifische Regeln
dem passenden Nachbar-Skill.

## Wann verwenden

- Benutzerhandbücher, Tutorials, How-tos, Referenztexte oder Erklärungstexte schreiben.
- Bestehende Doku kürzen, scannen-freundlich strukturieren oder sprachlich redigieren.
- Entwickler-Blogposts, Deep Dives, War Stories oder Vergleiche verfassen/lektorieren.
- Codebeispiele, Ausgaben und Voraussetzungen ergänzen, die tatsächlich laufen.

## Voraussetzungen/Inputs

- Zielgruppe und Vorwissen (Anfänger/Fortgeschrittene/Experten).
- Ziel des Textes in einem Satz („Nach dem Lesen kann …“).
- Verifizierte Befehle, Codeausschnitte, Versionen und erwartete Ausgaben aus dem Code.
- Bindende Projektbegriffe und Doku-Struktur (siehe `docs-information-architecture`).
- Bei Blogposts: Freigabe, ob interne Details öffentlich sein dürfen.

## Workflow

1. **Leser und Versprechen festlegen:** Adressat, Ausgangslage und Ergebnis in einem
   Satz; fehlt der Satz, ist der Text noch nicht bereit.
2. **Texttyp wählen:** Tutorial, How-to, Referenz oder Explanation (nach Diátaxis) bzw.
   für Blogposts Tutorial, Deep Dive, War Story oder Vergleich.
3. **Struktur entwerfen:** Titel, kurze Einordnung, Voraussetzungen, Schritte/Abschnitte,
   Beispiele, erwartete Ergebnisse, nächste Schritte. Überschriften sollen beim
   Überfliegen den Inhalt tragen.
4. **Schreiben:**
   - mit dem Nutzerziel beginnen, nicht mit der Tool-Beschreibung;
   - aktive Sprache, Imperativ für Anweisungen, kurze Absätze und Listen;
   - Begriffe beim ersten Auftreten erklären;
   - Befehle und Codebeispiele minimal und vollständig, mit Version und Ausgabe;
   - „Warum“ sparsam als ein Satz mit Link zur Explanation;
   - Tutorials ohne Wahlmöglichkeiten; How-tos ohne Installations-/Grundlagenteile.
5. **Developer-Blogpost (falls zutreffend):** Titel mit konkretem Ergebnis/Insight,
   erster Absatz mit Problem/Nutzen, Ergebnis früh zeigen, Benchmarks mit Umwelt/
   Methode/Zahlen, Trade-offs ehrlich benennen, Schluss mit Takeaway und nächstem Schritt.
6. **Editing-Pässe:** (1) Struktur/Ziel, (2) Klarheit/Überschriften, (3) Zeilen-
   lektorat (Füllwörter, Passiv, „einfach“/„nur“), (4) technische Prüfung der Schritte,
   (5) laut lesen von Intro und Fazit.
7. **Verifizieren:** Links/Datei-Pfade mit `doc-gate`, Codebeispiele gegen echte Ausgabe
   prüfen, Versionen/Flags mit dem Code abgleichen.

## Guardrails

- Keine unbelegten Behauptungen, erfundenen Ausgaben oder nicht getesteten Befehle.
- Keine Geheimnisse, Hostnames, Kundendaten oder internen Zugangsdaten in Beispielen;
  bei öffentlichen Blogposts vor Veröffentlichung Security-Review einplanen.
- Keine Architektur-/Produktentscheidungen erfinden; offene Punkte melden.
- Keine Duplikation von Referenzdaten aus `api-docs`/`project-docs`; verlinken.
- Keine AI-Attribution in Texten/Commits/PRs.

## Verifikation

- `doc-gate` für geänderte Markdown-Dateien (Links, optional Pflicht-Frontmatter).
- Jedes Codebeispiel: Version/Umgebung genannt, Ausgabe sichtbar, lokal oder in CI
  ausgeführt (bzw. klar als Exzerpt gekennzeichnet).
- Fachliche Prüfung durch zweite Person/Agent bei sicherheits- oder compliance-relevanten
  Aussagen.
- Links, Dateipfade, CLI-Flags und Umgebungsvariablen gegen den Code abgeglichen.

## Abschlussbericht

1. Geänderte/erzeugte Dateien und Texttyp je Datei.
2. Leserschaft/Versprechen in einem Satz.
3. Ausgeführte Checks (Links, Beispiele, ggf. `sdd lint`/Site-Build) und `SKIP`-Gründe.
4. Offene Angaben/fehlende Fakten an den Auftraggeber.
5. Finaler `git status --short`.

## Referenzen & Nachbar-Skills

- `references/developer-blog-posts.md` – Detailleitfaden für Blogposts
- `docs-information-architecture` – Seitenstruktur/Diátaxis
- `api-docs` – API-/OpenAPI-Referenz
- `project-docs` – Projekt-README/CHANGELOG/arc42
