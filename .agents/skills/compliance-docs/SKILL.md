---
name: compliance-docs
description: Erstellt und prüft Datenschutz- und Compliance-Dokumentation (insbesondere GDPR-Auditberichte) faktenbasiert aus bereitgestellten Unterlagen. Verwenden bei GDPR-Audit, Compliance-Checkliste, Maßnahmenplan oder Datenschutz-Entwürfen; liefert immer einen Entwurf zur menschlichen Freigabe, keine Rechtsberatung.
when_to_use: Verwenden bei GDPR-Auditberichten, Datenschutz-Checklisten, Maßnahmenplänen oder Compliance-Entwürfen aus bereitgestellten Nachweisen.
argument-hint: "<zieldatei-und-quellen>"
arguments:
  - zieldatei
  - quellen
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.1.0"
  author: "agent-kit"
  category: "documentation-d5"
---

# Compliance- & Datenschutzdokumentation

Befüllt Compliance-Vorlagen (Standards: GDPR-Auditbericht mit Governance, Rechtsgrundlagen,
Betroffenenrechten, Auftragsverarbeitung, Sicherheit/DPIA/Vorfälle) ausschließlich mit
belegten Fakten. Das Ergebnis ist ein prüfbarer Entwurf, keine rechtliche Zertifizierung.

## Wann verwenden

- GDPR-Auditbericht oder vergleichbare Compliance-Checkliste aus einer Vorlage erstellen.
- Bestehende Compliance-Doku auf Lücken, veraltete Nachweise oder fehlende
  Maßnahmenprüfung prüfen.
- Maßnahmenplan aus festgestellten Gaps ableiten.
- Nicht verwenden für Rechtsberatung oder rechtsverbindliche Erklärungen.

## Voraussetzungen/Inputs

- Bereitgestellte Unterlagen: Unternehmensinfo, Auditzeitraum, Scope, vorhandene
  Richtlinien/Nachweise (z. B. RoPA, AVVs, TOMs, DPIA, Schulungen, Löschfristen,
  bekannte Vorfälle).
- Vorlage `templates/gdpr-audit-report.md` und Prompt `prompts/fill-audit.md`.
- Freigabeperson im Auftrag; bei fehlenden Informationen wird nicht geraten.

## Workflow

1. **Scope und Basis festhalten:** Auftrag, Zielorganisation, Auditzeitraum und
   vorhandene Quellen dokumentieren; fehlende Pflichtangaben sammeln.
2. **Vorlage kopieren/übernehmen** und die Struktur exakt beibehalten. Keine
   Abschnitte eigenmächtig entfernen.
3. **Fakten zuordnen:** Jede Aussage einer Quelle zuordnen. Fehlt eine Information,
   `[INFO MISSING: <benötigte Information>]` eintragen und am Ende unter „Offene
   Angaben / Follow-up-Fragen“ auflisten.
4. **Checkliste bewerten:** Status je Kontrollfeld konsequent `Pass`, `Gap` oder `N/A`
   mit Evidenz/Quelle/Notiz; keine Vermutungen als `Pass` werten.
5. **Maßnahmenplan ableiten:** Für jeden `Gap` einen Eintrag (`F-01`, `F-02`, …) mit
   Bereich/Artikel, Beschreibung, Risikostufe (`High`/`Medium`/`Low`), konkreter
   Maßnahme, Verantwortlicher und Zieldatum (oder `[INFO MISSING: …]`).
6. **Executive Summary zuletzt:** Gesamtbewertung, Scope, Stärken und kritische Risiken
   müssen zu Checkliste und Maßnahmenplan passen.
7. **Zur Freigabe markieren:** Kopfzeile/Status „Entwurf zur Prüfung“ ergänzen;
   offene Punkte, Annahmen und Quellen im Bericht nennen.

## Freigabe/Vertraulichkeit

- Das Ergebnis ist **Entwurf** und benötigt fachliche/rechtliche Prüfung und Freigabe
  durch den Menschen (DPO/Management/Geschäftsführung).
- Keine personenbezogenen Echtdaten, Kundendaten, Secrets, Zugangsdaten oder interne
  URLs mit Credentials in den Bericht aufnehmen; Beispiele anonymisieren.
- Vertraulichkeitsklassifizierung gemäß Projektvorgabe beachten; keine Weitergabe an
  externe Systeme ohne Auftrag.

## Guardrails

- Keine erfundenen Fakten, Daten, Dokumentnamen, Zertifikate oder Nachweise.
- Keine verbindliche Rechtsaussage, Zertifizierung oder Garantie; Unsicherheiten
  kennzeichnen.
- Keine Architektur-/Produktionsänderungen durch den Doku-Auftrag.
- Keine AI-Attribution in Texten/Berichten.
- Bei Zielkonflikt zwischen Vorlage und Projektregeln: Projektregeln und Freigabeperson
  entscheiden.

## Verifikation

- `doc-gate` über die erzeugte Markdown-Datei (Links, Frontmatter/Pflichtfelder gemäß
  Projektkonfiguration).
- Jeder `Gap` hat einen Maßnahmen-Eintrag; jede Bewertung hat Evidenz/Notiz oder
  `[INFO MISSING: …]`; offene Punkte am Ende vollständig.
- Keine Secrets/echten personenbezogenen Daten (Stichprobe + `sec-patterns`, sofern
  verfügbar).
- Struktur und Überschriften gegen `templates/gdpr-audit-report.md` abgeglichen.

## Abschlussbericht

1. Erzeugte/geänderte Dateien und verwendete Quellen.
2. Zusammenfassung: Bewertung, Anzahl Gaps, `[INFO MISSING]`-Punkte.
3. Ausgeführte Checks (`doc-gate`, ggf. `sdd lint`) mit Ergebnis.
4. Offene Fragen an Freigabeperson/Mensch.
5. Finaler `git status --short`.

## Nachbar-Skills

- `technical-writing` für Formulierung und Redaktion
- `operations-docs` für IT-Betriebshandbuch
- `docs-review` für Doku-Review
