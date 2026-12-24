---
name: operations-docs
description: Erstellt und pflegt IT-Betriebsdokumentation wie ein Betriebshandbuch aus der mitgelieferten 7er-Vorlage (Beschreibung, Technik, Installation, Verfügbarkeit, Betrieb, Sicherheit, Störungsmanagement). Verwenden bei Betriebshandbuch, Runbook-/Betriebsdoku-Entwürfen oder faktenbasierter Befüllung aus Systemunterlagen; Ergebnis ist ein Entwurf zur menschlichen Freigabe.
when_to_use: Verwenden bei IT-Betriebshandbuch, Runbook- oder Betriebsdoku-Entwürfen aus bereitgestellten Systemunterlagen.
argument-hint: "<zieldatei-und-systemunterlagen>"
arguments:
  - zieldatei
  - unterlagen
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.1.0"
  author: "agent-kit"
  category: "documentation-d6"
---

# IT-Betriebsdokumentation & Betriebshandbuch

Erzeugt ein prüfbares, sachliches Betriebshandbuch für ein System/eine Anwendung nach
bewährter 7er-Gliederung. Inhalte stammen ausschließlich aus bereitgestellten Unterlagen;
Verweise auf Begleitdokumente ersetzen Duplikate.

## Wann verwenden

- Betriebshandbuch für eine Anwendung / ein System erstellen oder aktualisieren.
- Vorhandene Betriebsdoku mit `templates/it-betriebshandbuch.md` abgleichen.
- Systeminformationen aus Systemakte, Installations-/Sicherheitskonzepten, SLAs,
  Notfallplänen oder Arbeitsanleitungen einsammeln und strukturieren.
- Nicht für rechtliche/Compliance-Audits (dafür `compliance-docs`) oder Code-Doku.

## Voraussetzungen/Inputs

- Vorlage `templates/it-betriebshandbuch.md`, Prompt
  `prompts/fill-betriebshandbuch.md`.
- Bereitgestellte Systemunterlagen: Beschreibung, Architektur/Komponenten, Plattformen,
  Installations-/Konfigurationsdoku, Betriebszeiten/SLAs, Monitoring/Backup/Archivierung,
  Berechtigungskonzept, Sicherheitskonzept, Störungs-/Notfallpläne, Verantwortliche.
- Fachliche Freigabeperson und Vertraulichkeitsklassifizierung.

## Workflow

1. **Metadaten klären:** Titel, Anwendung, Version, Stand, Verantwortliche, Hersteller,
   Klassifizierung, Dokumenteigentümer, Review-Zyklus.
2. **Unterlagen sichten und Fakten zuordnen:** Jede Aussage aus Quellen belegen; fehlende
   Angaben als `[INFO MISSING: <benötigte Information>]` markieren.
3. **7er-Struktur befüllen:**
   1. Beschreibung der Anwendung (a–f: Ziel/Funktionen, Leistungen, Verantwortlichkeiten,
      Ansprechpartner, Verträge, Lizenzen)
   2. Technische Beschreibung (a–e: Komponenten, Plattformen, Anforderungen, externe und
      interne Schnittstellen)
   3. Installation und Konfiguration (Produktiv- und Testumgebung)
   4. Verfügbarkeit (Betriebszeiten/Wartungsfenster, SLAs/OLAs)
   5. System-/Anwendungsbetrieb (Rollen, Überwachung/Reporting, Datensicherung,
      Archivierung, systemspezifische Tätigkeiten)
   6. Sicherheit (Berechtigungskonzept, Schutzbedarf/Sicherheitsrichtlinien)
   7. Störungsmanagement (Alarmierung/Eskalation, Fehlerbehebung inkl. Test, Restart/
      Wiederanlauf, Verweis auf Notfallpläne)
4. **Duplikate vermeiden:** Auf Begleitdokumente verweisen statt Inhalte zu kopieren;
   Verweise als Pfade/Dokumentnamen nennen, nicht erfinden.
5. **Entwurf kennzeichnen:** Platzhalter konsequent belassen/ersetzen; Entwurf zur
   Freigabe markieren; offene Punkte am Ende auflisten.
6. **Abgleichen:** Verantwortliche, Kontakte, Verträge und Lizenzen nur aus den
   bereitgestellten Unterlagen übernehmen; keine sensiblen Details erfinden.

## Freigabe/Vertraulichkeit

- Das Ergebnis ist **Entwurf** und wird erst nach fachlicher Prüfung/Freigabe durch den
  Menschen veröffentlicht oder in Betriebsdokumentation übernommen.
- Keine Secrets, Passwörter, Tokens, Zugangsdaten, internen URLs mit Credentials oder
  personenbezogenen Echtdaten eintragen; auf Secret-Manager/Systemakte verweisen.
- Klassifizierung (z. B. intern/vertraulich/öffentlich) aus dem Auftrag übernehmen.

## Guardrails

- Keine erfundenen Systeme, Komponenten, Kontakte, Verträge oder SLAs.
- Keine Architektur-/Produktionsänderungen im Doku-Auftrag.
- Keine Duplikation von Begleitdokumenten; Verweise nutzen.
- Keine AI-Attribution in Dokument/Bericht/Commits.

## Verifikation

- `doc-gate` über die erzeugte Markdown-Datei (Links, Pflicht-Frontmatter, ggf.
  Template-Felder).
- Alle 7 Hauptabschnitte (inkl. a–f-Unterpunkte) vorhanden und mit Inhalt oder
  `[INFO MISSING: …]`/Verweis gefüllt.
- Offene Angaben vollständig am Ende; keine Secrets/echten personenbezogenen Daten
  (Stichprobe + `sec-patterns`, sofern verfügbar).
- Fakten gegen die bereitgestellten Unterlagen geprüft.

## Abschlussbericht

1. Erzeugte/geänderte Dateien und verwendete Quellen.
2. Abdeckung der 7er-Struktur sowie offene `[INFO MISSING]`-Punkte.
3. Ausgeführte Checks (`doc-gate`, ggf. `sdd lint`) mit Ergebnis.
4. Offene Fragen an Freigabeperson/Mensch.
5. Finaler `git status --short`.

## Nachbar-Skills

- `compliance-docs` für GDPR-/Compliance-Doku
- `docs-information-architecture` für Doku-Struktur
- `docs-review` für Doku-Review
