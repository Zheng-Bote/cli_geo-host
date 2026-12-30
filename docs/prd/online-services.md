---
feature: online-services
status: draft
archive-after:
touches:
  - constitution.md
  - Cargo.toml
  - Cargo.lock
  - deny.toml
  - src/**
  - tests/**
  - NOTICE
  - README.md
  - CHANGELOG.md
  - flagged_thumbs.toml.example
  - docs/notes/**
---

# PRD — Konfigurierbare Online-Dienste, persistenter Cache und GPS-Zeitzone (`online-services`)

## Problem

Im Kern (`core-pipeline`) sind die Einstellungen für Nominatim fest im Programm verdrahtet: fester User-Agent ohne Kontaktkennung, feste 1-Sekunden-Pause, Limit nur je Lauf statt je Tag und Rundung auf zwei Nachkommastellen (~1 km). Ergebnisse werden nur innerhalb eines Laufs und über vorhandene Foto-JSON-Dateien desselben Ordners gemerkt.

Gleichzeitig bestimmt das Programm bislang keine Zeitzone aus GPS-Koordinaten. Fotos älterer Kameras ohne EXIF-Offset erhalten `"timezone": "unknown"`, wenn `--timezone` nicht von Hand angegeben wird — und bekommen deshalb auch mit `--weather` kein Wetter.

## Ziel

Eine optionale TOML-Konfigurationsdatei (`flagged_thumbs.toml`) steuert die Online-Dienste zentral:

```sh
flagged_thumbs --config flagged_thumbs.toml <Foto oder Ordner>
```

Darin legt der Nutzer fest:

- die HTTPS-URLs für Nominatim (Reverse-Geocoding) und den Zeitzonendienst,
- Kennung (`user_agent`) und Kontakt/Benutzer gegenüber Nominatim sowie Zugangsdaten für den Zeitzonendienst,
- das Tages-Rate-Limit (`daily_limit`) und den Mindestabstand (`delay_seconds`) je Dienst,
- die persistente Cache-/Zustandsdatei und die Rundungsgenauigkeit für Online-Abfragen (Vorgabe: **4 Nachkommastellen**, ~11 m), während die veröffentlichten Koordinaten im JSON unter `web/` bei `--gps-decimals` (Vorgabe: 2 Nachkommastellen) bleiben,
- die automatische Ermittlung der IANA-Zeitzone aus GPS-Koordinaten über eine konfigurierbare HTTPS-URL (Vorgabe: GeoNames `https://secure.geonames.org/timezoneJSON`), aus der `jiff` den historisch korrekten UTC-Versatz zum Aufnahmedatum berechnet.

Ohne Konfigurationsdatei funktioniert das Programm weiterhin mit sicheren Vorgaben; `--offline` schaltet wie bisher jeden Netzzugriff ab.

## Nutzer

- Personen, die eigene oder öffentliche Nominatim-Instanzen regelkonform mit eigener Kennung, Tageslimit und konfigurierbarer Pause betreiben wollen.
- Personen, die große oder mehrere Fotoordner verarbeiten und Online-Antworten sowie Tageszähler über mehrere Läufe hinweg zwischenspeichern möchten.
- Personen mit Fotos ohne EXIF-Zeitzonenoffset, die anhand der GPS-Koordinaten automatisch die passende IANA-Zeitzone (und ggf. das Wetter mit `--weather`) bestimmen wollen.

## Umfang

### Konfigurationsdatei (TOML)

- Beispielvorlage `flagged_thumbs.toml.example` im Repository.
- Laden über `--config <Datei>`; ohne diese Option wird optional eine vorhandene `flagged_thumbs.toml` am Standardpfad geladen (aktuelles Arbeitsverzeichnis, sonst Nutzer-Konfigurationsverzeichnis).
- Abschnitte:
  - `[nominatim]`: `url`, `user_agent`, `user` (optionaler Kontakt/E-Mail für Nominatim), `daily_limit`, `delay_seconds`.
  - `[timezone]`: `enabled`, `url`, `username` (optional über Umgebungsvariable `FLAGGED_THUMBS_TIMEZONE_USER`), `daily_limit`, `delay_seconds`.
  - `[cache]`: `enabled`, `path`, `query_decimals` (Vorgabe `4`, Bereich `0..=6`).
- Kommandozeilenoptionen (`--geocoder-url`, `--gps-decimals`, `--timezone`, `--offline`) haben Vorrang vor der Konfigurationsdatei.
- Zugangsdaten und Kontaktkennungen erscheinen nie in `web/*.json`, Logs oder Fehlermeldungen.

### Nominatim (Reverse-Geocoding)

- Der eingebettete Offline-Gazetteer (`places.bin`, 25 km) bleibt erste Wahl vor jedem Online-Aufruf.
- Alle Anfragen laufen weiterhin serialisiert über einen Mutex, mit mindestens `delay_seconds` Abstand nach Ende der vorigen Anfrage (Vorgabe `1.0` s; für `nominatim.openstreetmap.org` mindestens `1.0` s).
- Das Tageslimit `daily_limit` (Vorgabe `500` je UTC-Tag) zählt über alle Läufe desselben UTC-Tags. Nach Erreichen des Limits oder nach HTTP `403`/`429` erfolgen keine weiteren Anfragen.

### Persistentes Caching und Rundung

- Online-Abfragen an Nominatim und Zeitzonendienst sowie die zugehörigen Cache-Schlüssel verwenden Koordinaten, die auf `[cache].query_decimals` gerundet sind (Vorgabe `4` Nachkommastellen ≈ 11 m).
- Die im JSON unter `web/` veröffentlichten Koordinaten verwenden unabhängig davon weiterhin `--gps-decimals` (Vorgabe `2` Nachkommastellen ≈ 1 km).
- Antworten (auch „kein Ort gefunden“) und Tageszähler liegen in einer einzelnen, atomar geschriebenen JSON-Zustandsdatei außerhalb von `web/`.
- Die Zustandsdatei speichert nur gerundete Koordinaten, Dienstantworten und Tageszähler — keine Dateinamen, Pfade, exakten Koordinaten oder Zugangsdaten.

### Zeitzone aus GPS

- Nominatim selbst liefert keine Zeitzone; dafür fragt das Programm bei aktiviertem `[timezone]`-Dienst eine konfigurierbare HTTPS-URL (Vorgabe: `https://secure.geonames.org/timezoneJSON`) mit den gerundeten GPS-Koordinaten an.
- Die Abfrage findet nur statt, wenn:
  1. der Zeitzonendienst aktiviert und `--offline` nicht gesetzt ist,
  2. das Foto gültige GPS-Koordinaten hat,
  3. eine Aufnahmezeit mit Genauigkeit `second` vorliegt, die **keinen** eigenen Versatz aus EXIF/XMP besitzt, und
  4. `--timezone` nicht auf der Kommandozeile gesetzt wurde.
- Der Dienst liefert einen IANA-Zeitzonennamen (z. B. `Europe/Berlin`). `timeline` prüft ihn gegen die eingebettete `jiff`-Datenbank und berechnet den historischen `utc_offset` zum Aufnahmedatum (inkl. Sommer-/Winterzeit).
- Die nachfolgende Stufe `weather-enrich` nutzt den so bestimmten `utc_offset` automatisch mit.

### Optionen

| Option | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `--config <Datei>` | optionaler Standardpfad | lädt die TOML-Konfigurationsdatei |

Bestehende Optionen bleiben unverändert und überschreiben entsprechende Werte aus der Konfigurationsdatei.

## Nicht-Ziele

- Offline-Zeitzonenermittlung aus eingebetteten Grenzpolygonen (z. B. `tzf-rs`).
- Zweisprachige Mehrfachabfragen an Nominatim oder parallele Nominatim-Requests.
- Änderung der Rundung für Open-Meteo (bleibt gemäß ADR 0009 bei 2 Nachkommastellen).
- Datenbank (z. B. SQLite) oder Netzwerk-Server für den Cache.
- Unverschlüsselte `http://`-Verbindungen (auch nicht für GeoNames).
- Versteckte oder ungesicherte Speicherung von Passwörtern/Keys in `web/`.

## Akzeptanzkriterien

### Konfigurationsdatei und Sicherheit

- **AC-1** `--config <Datei>` lädt eine TOML-Konfigurationsdatei; ohne Option wird optional `flagged_thumbs.toml` am Standardpfad geladen. Eine fehlende Datei am Standardpfad ist zulässig; eine fehlende Datei bei explizitem `--config` oder fehlerhafte TOML-Syntax führt zu Exit-Code `2`.
- **AC-2** Kommandozeilenoptionen (`--geocoder-url`, `--gps-decimals`, `--timezone`, `--offline`) überschreiben die entsprechenden Einstellungen der Konfigurationsdatei.
- **AC-3** URLs für Nominatim und Zeitzonendienst lassen nur `https://` ohne Zugangsdaten, Abfrageteil oder Fragment zu; unzulässige URLs führen zu Exit-Code `2`.

### Nominatim

- **AC-4** Der konfigurierte `user_agent` wird als HTTP-Header `User-Agent` gesendet; ein konfigurierter `user` wird als URL-kodierter Query-Parameter `email` an Nominatim übergeben und erscheint nie in `web/*.json`.
- **AC-5** Zwischen zwei Nominatim-Anfragen vergehen mindestens `delay_seconds` (Vorgabe `1.0` s). Für `nominatim.openstreetmap.org` führt ein Wert unter `1.0` s zu Exit-Code `2`.
- **AC-6** Das konfigurierte Tageslimit `daily_limit` (Vorgabe `500` je UTC-Tag) zählt über mehrere Programmläufe hinweg. Bei Erreichen erfolgen keine weiteren Anfragen; betroffene Orte bleiben mit Warnung `undetermined`.

### Caching und Rundung

- **AC-7** Online-Abfragen an Nominatim und den Zeitzonendienst sowie deren Cache-Schlüssel runden Koordinaten standardmäßig auf `4` Nachkommastellen (`query_decimals`, gültiger Bereich `0..=6`; ungültige Werte führen zu Exit-Code `2`).
- **AC-8** Die veröffentlichten Koordinaten in `web/*.json` richten sich weiterhin nach `--gps-decimals` (Vorgabe `2`), unabhängig von `query_decimals`.
- **AC-9** Antworten von Nominatim und Zeitzonendienst werden atomar in der persistenten Zustandsdatei außerhalb von `web/` gespeichert und bei späteren Läufen (auch in anderen Fotoordnern) ohne neuen Netzaufruf wiederverwendet. Die Datei enthält keine Originaldateinamen, Pfade, exakten Koordinaten oder Zugangsdaten.
- **AC-10** Eine beschädigte oder unlesbare Zustandsdatei bricht den Lauf nicht ab, sondern führt zu einer Warnung/einem Hinweis; symbolische Links als Zustandsdatei werden abgewiesen. Mit `--offline` erfolgen weder Netzzugriffe noch Schreibvorgänge in die Zustandsdatei.

### Zeitzone aus GPS

- **AC-11** Bei aktiviertem Zeitzonendienst ohne `--offline` fragt `timeline` für Fotos mit GPS-Koordinaten und lokaler Aufnahmezeit (`precision: "second"`) ohne eigenen Versatz die konfigurierte HTTPS-URL ab, prüft den gelieferten IANA-Namen gegen `jiff` und schreibt `timezone`, historisch korrekten `utc_offset` (inkl. Sommer-/Winterzeit) und `timezone_source` ins JSON.
- **AC-12** Ein eigener Versatz aus EXIF/XMP sowie `--timezone` auf der Kommandozeile haben Vorrang und lösen keine Zeitzonenanfrage aus.
- **AC-13** Der Zeitzonendienst hält eigene `delay_seconds`, eigenes `daily_limit`, persistenten Cache und sofortigen Abbruch nach HTTP `403`/`429` ein.
- **AC-14** Fehlt der Benutzername (bei GeoNames), schlägt die Anfrage fehl oder liefert der Dienst einen Fehler bzw. einen unbekannten Zeitzonennamen, schlägt das Foto nicht fehl, sondern erhält `"timezone": "unknown"` mit einer Warnung.
- **AC-15** Eine über den Zeitzonendienst ermittelte Zeitzone ermöglicht der nachfolgenden Stufe `weather-enrich` (`--weather`) die Wetterabfrage für Fotos ohne EXIF-Offset.

### Kompatibilität

- **AC-16** Das JSON behält Schemaversion `1` (nur additive Felder). Der eingebettete Offline-Gazetteer (`places.bin`, 25 km) behält Vorrang vor Nominatim; `STAGE_ORDER` bleibt unverändert.

## Grenzen

- Eine Rundung auf 4 Nachkommastellen (~11 m) übermittelt dem Online-Dienst eine deutlich genauere Position als bisher (~1 km). Wer dies nicht wünscht, setzt `query_decimals = 2` oder nutzt `--offline`.
- Der Standard-Zeitzonendienst GeoNames (`https://secure.geonames.org/timezoneJSON`) verlangt einen kostenlosen GeoNames-Benutzernamen und unterliegt den GeoNames-Nutzungsbedingungen (CC BY 4.0, Credits-Limit).
- Ohne zentralen Sperrdienst können zwei gleichzeitig gestartete `flagged_thumbs`-Prozesse desselben Nutzers den Tageszähler geringfügig überschreiten; beim Speichern gewinnt der letzte atomare Schreibvorgang.

## Entscheidungen zur Umsetzung

Zwei ADRs sind vor Beginn der Umsetzung erforderlich und liegen als Entwurf zur Freigabe vor:

1. [ADR 0011](../adr/0011-config-and-state-storage.md): TOML-Konfigurationsdatei (`toml` 1.2) und persistente Cache-/Zustandsdatei außerhalb von `web/` (inkl. Anpassung von `constitution.md` _Architektur_ 7 und _Security_ 2),
2. [ADR 0012](../adr/0012-geocoding-and-timezone-services.md): konfigurierbares Nominatim-Geocoding (Kennung, Pause, Tageslimit, 4 Nachkommastellen) und konfigurierbarer HTTPS-Zeitzonendienst.
