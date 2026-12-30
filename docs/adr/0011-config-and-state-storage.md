---
status: accepted
date: 2026-12-30
supersedes: []
references:
  - constitution.md
  - docs/adr/0003-geocoding-service.md
  - docs/adr/0004-core-dependencies.md
---

# ADR 0011 — TOML-Konfigurationsdatei und persistente Cache-/Zustandsdatei

## Kontext

Bisher nimmt `flagged_thumbs` alle Einstellungen ausschließlich über Kommandozeilenoptionen entgegen. Feste Werte für den Online-Dienst — wie User-Agent, Kontaktkennung, Anfrageabstand, Tagesgrenze und Rundungsgenauigkeit — stehen fest im Code (ADR 0003). Außerdem zählt das Programm Anfragen nur innerhalb eines einzelnen Laufs und merkt sich Online-Antworten nur im Speicher sowie in bereits vorhandenen Foto-JSON-Dateien unter `web/`.

Für den konfigurierbaren Betrieb von Nominatim und einem Zeitzonendienst (PRD `online-services`) reichen diese beiden Einschränkungen nicht aus:

1. Dienst-URLs, Kennungen (User-Agent, Kontakt/Benutzername), Pausen und Tageslimits gehören in eine lesbare Konfigurationsdatei statt in lange Aufrufe mit sensiblen Parametern in der Prozessliste.
2. Ein **Tages-Rate-Limit** über mehrere Läufe am selben Tag sowie ein **ordnerübergreifender Cache** gerundeter Koordinaten erfordern eine dauerhafte Zustandsdatei außerhalb von `web/`.

Die Verfassung verlangt ein ADR für jede neue Abhängigkeit (_Strikte Regeln_ 6) und für jede Änderung einer Verfassungsregel. Betroffen sind _Architektur/Layering_ 7 (dauerhafter Zustand nur in `web/`) und _Security_ 2 (Schreiben nur in `web/` und das temporäre Verzeichnis).

## Varianten

### Konfigurationsformat

| Variante | Bewertung |
| :--- | :--- |
| **`toml` 1.2 (MIT oder Apache-2.0)** | im Rust-Ökosystem etabliert, gut lesbar mit Tabellen und Kommentaren, reines Rust ohne C-Code, MSRV 1.85 (Projekt nutzt 1.95), typisierte Deserialisierung über `serde` |
| JSON (`serde_json`) | keine neue Abhängigkeit, aber keine Kommentare und für Menschen unbequem zu pflegen |
| INI (eigener Parser) | keine neue Abhängigkeit, aber kein Standard für Typen (Zahlen, Booleans, verschachtelte Tabellen) und eigener Parser-Code nötig |

### Persistenter Zustand für Cache und Tageslimits

| Variante | Bewertung |
| :--- | :--- |
| **Eigene JSON-Zustandsdatei außerhalb von `web/`** | hält Tageszähler über mehrere Läufe am selben UTC-Tag ein, teilt Cache-Treffer über verschiedene Fotoordner hinweg, bleibt klar getrennt von veröffentlichbaren Dateien in `web/` |
| Zustand nur pro Lauf + `web/*.json` | keine Verfassungsänderung, aber kein echtes Tageslimit über mehrere Läufe und kein Cache über verschiedene Ordner |
| SQLite-Datenbank | verstößt gegen _Architektur/Layering_ 1 (keine Datenbank) und bringt C-Code mit |

## Entscheidung

1. **Abhängigkeit.** `toml` 1.2 (MIT oder Apache-2.0, reines Rust) mit `default-features = false, features = ["std", "parse", "serde"]` wird Abhängigkeit des Programms. `NOTICE` nennt Herkunft und Lizenz.
2. **Konfigurationsdatei.** Das Programm unterstützt eine optionale TOML-Konfigurationsdatei (`flagged_thumbs.toml`), wählbar über `--config <Datei>` oder automatisch über einen festen Suchpfad (aktuelles Arbeitsverzeichnis bzw. Nutzer-Konfigurationsverzeichnis), sofern vorhanden. Fehlt eine Datei, gelten sichere Vorgaben. Kommandozeilenoptionen überschreiben entsprechende Werte aus der Datei. Zugangsdaten (z. B. Benutzername für den Zeitzonendienst) können zusätzlich über Umgebungsvariablen gesetzt werden und erscheinen nie in `web/`, Logs oder Fehlermeldungen.
3. **Zustandsdatei für Cache und Tageszähler.** Für Online-Dienste darf das Programm eine einzelne JSON-Zustandsdatei außerhalb von `web/` lesen und atomar schreiben (über den Konfigurationsschlüssel `[cache].path`, Vorgabe im Nutzer-Cache-Verzeichnis bzw. abschaltbar mit `enabled = false`).
4. **Inhalt und Schutz der Zustandsdatei.**
   - Gespeichert werden ausschließlich: Schema-Version, Tageszähler je Dienst und UTC-Datum (`YYYY-MM-DD`) sowie zwischengespeicherte Dienstantworten pro Dienst und gerundeter Koordinate.
   - Niemals gespeichert werden Originaldateien, Dateipfade, exakte Koordinaten, Zugangsdaten oder User-Agents.
   - Lesen und Schreiben unterliegen denselben Schutzregeln wie `web/`: reguläre Datei (kein Symlink), Größenbegrenzung beim Lesen (höchstens 16 MiB), atomares Schreiben über temporäre Datei im selben Verzeichnis und Umbenennen.
   - Eine unlesbare oder beschädigte Zustandsdatei bricht keinen Lauf ab, sondern wird als leerer Cache mit Warnung/Hinweis behandelt (bei einem Tageslimit gilt im Zweifel das laufinterne Limit).
   - Mit `--offline` erfolgen weder Netzzugriffe noch Schreibvorgänge in die Zustandsdatei.

## Konsequenzen

**Positiv**

- Dienst-URLs, Kennungen, Pausen und Limits sind dauerhaft und nachvollziehbar konfigurierbar, ohne Zugangsdaten in der Shell-Historie.
- Tages-Rate-Limits greifen auch bei mehreren aufeinanderfolgenden Läufen am selben Tag.
- Verschiedene Fotoordner derselben Reise teilen sich denselben Orts- und Zeitzonencache.
- `web/` bleibt strikt auf veröffentlichbare Foto-Ausgaben beschränkt.

**Negativ**

- Eine zusätzliche Abhängigkeit (`toml` samt `toml_parser`/`winnow`) kommt hinzu.
- Außerhalb von `web/` existiert auf Wunsch eine weitere Datei auf dem Rechner; sie enthält gerundete besuchte Koordinaten und muss daher als privat gelten (nicht in `web/`).
- Bei parallelen Prozessen desselben Nutzers gewinnt beim Speichern der Zustandsdatei der letzte atomare Schreibvorgang; eine zentrale Datenbank gibt es bewusst weiterhin nicht.

**Verfassung:** Zwei Regeln ändern sich mit Annahme dieses ADR:

- **_Architektur/Layering_ 7**
  - Bisher: „Dauerhafter Zustand liegt nur im Ordner `web`. Jede JSON-Datei ist für sich vollständig und nennt die Version ihres Schemas.“
  - Neu: „Dauerhafte Foto-Ausgaben liegen nur im Ordner `web`; jede JSON-Datei ist für sich vollständig und nennt die Version ihres Schemas. Ein gemeinsamer Cache und Tageszähler für Online-Dienste darf in einer konfigurierten Zustandsdatei außerhalb von `web` liegen (ADR 0011).“
- **_Security_ 2**
  - Bisher: „Geschrieben wird nur in den Ordner `web` und in ein temporäres Verzeichnis, das am Ende des Laufs entfernt wird. Symbolische Links führen nicht aus diesen Ordnern hinaus.“
  - Neu: „Geschrieben wird nur in den Ordner `web`, in eine per Konfiguration erlaubte Cache-/Zustandsdatei für Online-Dienste (ADR 0011) und in ein temporäres Verzeichnis, das am Ende des Laufs entfernt wird. Symbolische Links führen nicht aus diesen Zielorten hinaus.“
