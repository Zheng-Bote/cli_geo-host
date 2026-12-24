---
titel: "[TITEL DES BETRIEBSHANDBUCHS, z. B. Betriebshandbuch [Anwendungsname]]"
anwendung: "[NAME DER ANWENDUNG / DES SYSTEMS]"
version: "[VERSION, z. B. 1.0]"
stand: "[JJJJ-MM-TT]"
verantwortlich: "[NAME / ROLLE DES VERANTWORTLICHEN]"
hersteller: "[HERSTELLER / LIEFERANT DER ANWENDUNG]"
klassifizierung: "[z. B. intern / vertraulich / öffentlich]"
dokumenteneigentümer: "[TEAM / FACHBEREICH]"
review-zyklus: "[z. B. jährlich, quartalsweise, anlassbezogen]"
status: entwurf-zur-freigabe
---

> **Hinweis:** Dieses Dokument folgt der 7er-Beispielgliederung für ein
> IT-Betriebshandbuch. Verweise auf separate Dokumente (Installationshandbuch,
> Arbeitsanleitungen, Schnittstellendokumente, Berechtigungs-/Sicherheitskonzept,
> SLA-Dokumentation, Notfallpläne, Systemakte) sind ausdrücklich zulässig und oft
> vorzuziehen. Platzhalter in eckigen Klammern ersetzen; fehlende Angaben als
> `[INFO MISSING: <benötigte Information>]` markieren. Entwurf zur menschlichen Freigabe.

# Betriebshandbuch für die Anwendung

## 1. Beschreibung der Anwendung

### 1a) Hauptzielsetzung und Funktionen im Überblick
[Zweck und Kernfunktionen; Liste der Kernfunktionen]

### 1b) Leistungsbeschreibung
| Leistung | Beschreibung | Umfang/Optionen |
|---|---|---|
| [LEISTUNG] | [BESCHREIBUNG] | [UMFANG/OPTIONEN] |

### 1c) Verantwortlichkeiten
| Rolle | Person/Team | Aufgaben/Kontakt |
|---|---|---|
| Fachliche Verantwortung | [NAME/TEAM] | [AUFGABEN] |
| Technische Verantwortung | [NAME/TEAM] | [AUFGABEN] |
| Betrieb/Support | [NAME/TEAM] | [AUFGABEN] |

### 1d) Ansprechpartner/Support/Hersteller
| Ansprechpartner | Organisation | Kontakt | Servicezeiten |
|---|---|---|---|
| [NAME/TEAM] | [HERSTELLER/INTERN] | [KONTAKT] | [SERVICEZEITEN] |

Support-Kanal / Prozedere bei Störungsmeldung: [BESCHREIBUNG ODER VERWEIS]

### 1e) Verträge
| Vertrag | Vertragspartner | Laufzeit | Ablage/Verweis |
|---|---|---|---|
| [VERTRAGSTYP] | [PARTNER] | [LAUFZEIT] | [ABLEGEORT/VERWEIS] |

### 1f) Lizenzen
| Lizenz | Typ | Anzahl | Bindung | Verweis |
|---|---|---|---|---|
| [LIZENZBEZEICHNUNG] | [TYP] | [ANZAHL] | [GERÄT/BENUTZER/SERVER] | [ABLEGEORT/VERWEIS] |

## 2. Technische Beschreibung

### 2a) Systemkomponenten (ggf. Verweis auf Systemakte)
| Komponente | Zweck | Standorte/Umgebungen | Verweis |
|---|---|---|---|
| [KOMPONENTE] | [ZWECK] | [PROD/TEST/...] | [SYSTEMAKTE/VERWEIS] |

### 2b) Plattformen
- [BETRIEBSSYSTEM/PLATTFORM] – [VERWENDUNG]
- [CLOUD-UMGEBUNG/HOSTING] – [VERWENDUNG]

### 2c) Anforderungen Produktivbetrieb und Testbetrieb
| Anforderung | Produktivbetrieb | Testbetrieb |
|---|---|---|
| [Hardware/Ressourcen] | [ANGABE] | [ANGABE] |

### 2d) Externe Schnittstellen – Quell- und Zielsysteme
| Schnittstelle | Richtung | Partner/System | Protokoll/Format | Verweis |
|---|---|---|---|---|
| [SCHNITTSTELLE] | [QUELLE/ZIEL] | [SYSTEM] | [PROTOKOLL] | [VERWEIS] |

### 2e) Interne Schnittstellen und Datenflüsse
[BESCHREIBUNG ODER VERWEIS AUF SCHNITTSTELLENDOKUMENTE]

## 3. Installation und Konfiguration

### 3a) Installation/Konfiguration Produktivumgebung
[VERFAHREN ODER VERWEIS AUF INSTALLATIONSHANDBUCH/SYSTEMAKTE]

### 3b) Installation/Konfiguration Testumgebung
[VERFAHREN ODER VERWEIS AUF INSTALLATIONSHANDBUCH/SYSTEMAKTE]

## 4. Verfügbarkeit

### 4a) Betriebszeiten/Wartungsfenster
[BETRIEBSZEITEN, WARTUNGSFENSTER]

### 4b) SLAs/OLAs (ggf. Verweis auf Leistungsschein)
[SLAS/OLAS ODER VERWEIS]

## 5. System-/Anwendungsbetrieb

### 5a) Rollen und Aufgaben
[ROLLEN, AUFGABEN, VERTRETUNGEN]

### 5b) Überwachung und Reporting
[MONITORING, ALARME, REPORTS, VERANTWORTLICHKEITEN]

### 5c) Datensicherung
[BACKUP-VERFAHREN, FÄLLIGKEITEN, WIEDERHERSTELLUNG, VERWEIS]

### 5d) Archivierung
[ARCHIVIERUNG, AUFBEWAHRUNGSFRISTEN, VERWEIS]

### 5e) Systemspezifische Tätigkeiten
[TÄTIGKEITEN ODER VERWEIS AUF ARBEITSANLEITUNGEN/ABLAUFBESCHREIBUNGEN]

## 6. Sicherheit

### 6a) Berechtigungskonzept und Berechtigungen (ggf. Verweis)
[ROLLEN-/RECHTEKONZEPT ODER VERWEIS]

### 6b) Schutzbedarf und Sicherheitsrichtlinien (ggf. Verweis)
[SCHUTZBEDARF, RICHTLINIEN, VERWEIS AUF SICHERHEITSKONZEPT]

## 7. Störungsmanagement

### 7a) Alarmierung und Eskalation
[ALARMIERUNGSPFAD, ESKALATIONSSTUFEN, KONTAKTE/VERWEIS]

### 7b) Fehlerbehebung (inkl. Test)
[STANDARDPROZEDERE, DIAGNOSE, TEST NACH BEHEBUNG]

### 7c) Restart und Wiederanlauf
[RESTART-/WIEDERANLAUFVERFAHREN, REIHENFOLGE, PRÜFUNGEN]

### 7d) Verweis auf Notfallpläne
[VERWEIS AUF NOTFALLPLAN/BCM-DOKUMENTATION]

---

## Offene Angaben / Follow-up-Fragen

- [INFO MISSING: …]
