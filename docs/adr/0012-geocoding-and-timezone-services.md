---
status: accepted
date: 2026-12-30
supersedes: []
references:
  - constitution.md
  - docs/adr/0002-offline-geodata.md
  - docs/adr/0003-geocoding-service.md
  - docs/adr/0005-time-zone-crate.md
  - docs/adr/0009-weather-service.md
  - docs/adr/0011-config-and-state-storage.md
---

# ADR 0012 — Konfigurierbares Nominatim-Geocoding und HTTPS-Zeitzonendienst

## Kontext

ADR 0003 legt für Nominatim feste Werte im Programm fest: User-Agent `flagged_thumbs/<Version>`, 1 Sekunde Abstand, 500 Anfragen je Lauf und Rundung auf zwei Nachkommastellen (~1 km). Gleichzeitig bestimmt das Programm bisher keine Zeitzone aus GPS-Koordinaten; Fotos älterer Kameras ohne EXIF-Offset erhalten `"timezone": "unknown"`, weshalb für sie auch `--weather` nicht nutzbar ist (ADR 0009).

In der Praxis ergeben sich daraus vier Anforderungen (PRD `online-services`):

1. **Eigene Kennung und Kontakt gegenüber Nominatim:** Die [Nutzungsregeln von Nominatim](https://operations.osmfoundation.org/policies/nominatim/) verlangen einen eindeutigen `User-Agent` der Anwendung und empfehlen bei regelmäßiger Nutzung eine Kontaktadresse (`email`-Parameter oder im `User-Agent`).
2. **Konfigurierbare Drosselung und Tageslimit:** Abstand zwischen Aufrufen (`delay_seconds`) und tägliches Limit (`daily_limit`) sollen an die eigene Nutzung bzw. eine eigene Nominatim-Instanz anpassbar sein, ohne die Schutzgrenzen für das öffentliche Nominatim zu unterlaufen.
3. **Genauere Abfrage- und Cache-Rundung:** Vier Nachkommastellen (~11 m) als Vorgabe für Online-Abfragen und Cache-Schlüssel liefern genauere Orts- und Zeitzonenzuordnungen (insbesondere nahe Stadt- oder Zeitzonengrenzen), während die veröffentlichte JSON-Ausgabe in `web/` weiterhin über `--gps-decimals` (Vorgabe `2`, ~1 km) grob gerundet bleibt.
4. **Zeitzone aus GPS-Koordinaten:** Nominatim selbst liefert keine Zeitzone. Dafür wird ein konfigurierbarer HTTPS-Zeitzonendienst (Vorgabe: GeoNames `https://secure.geonames.org/timezoneJSON`) ergänzt, der aus den gerundeten Koordinaten die IANA-Zeitzone liefert. Den historischen UTC-Versatz zum Aufnahmedatum berechnet weiterhin `jiff` mit der eingebetteten Zeitzonendatenbank (ADR 0005).

Der HTTPS-Client aus ADR 0003 (`ureq` 3.6, rustls mit `ring`, `rustls-platform-verifier`, `https_only`, 5 s Timeout, höchstens 3 Weiterleitungen, 1 MiB Antwortgrenze) gilt unverändert weiter.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Zeitzonenquelle | **Konfigurierbarer HTTPS-Dienst (Vorgabe GeoNames `timezoneJSON`)** | keine große eingebettete Polygon-Datenbank (~10–20 MB) im Binary, weltweit aktuell, über eigene URL austauschbar; benötigt GeoNames-Benutzername und Netz |
| | Offline-Zeitzonen-Crate (z. B. `tzf-rs`) | funktioniert ohne Netz und Konto, vergrößert aber das Binary deutlich und erfordert laufende Datensatzpflege |
| | Nominatim | technisch nicht möglich: Nominatim liefert keine Zeitzonen |
| Anfrage-Rundung | **Konfigurierbar, Vorgabe 4 Nachkommastellen (~11 m), getrennt von `--gps-decimals` (Vorgabe 2)** | genauere Orts-/Zeitzonentreffer bei Online-Abfragen, ohne die veröffentlichten Koordinaten in `web/` genauer zu machen |
| | Fest 2 Nachkommastellen (~1 km) | gröber an Grenzen, entspricht nicht der Anforderung |
| | 4 Nachkommastellen auch in `web/` | verschlechtert den Datenschutz der veröffentlichbaren Ausgabe (_Security_ 3) |
| Schutz öffentliches Nominatim | **Mindestabstand ≥ 1,0 s für `nominatim.openstreetmap.org` erzwingen** | verhindert versehentliche Verstöße gegen die Nominatim-Policy durch Fehlkonfiguration; eigene Instanzen dürfen kleinere Werte setzen |
| | Beliebige Werte ohne Prüfung | Risiko einer IP-/User-Agent-Sperre durch Nominatim |

## Entscheidung

Dieses ADR ergänzt und präzisiert ADR 0003 für das Online-Geocoding und führt den HTTPS-Zeitzonendienst ein. Die Client-Entscheidungen aus ADR 0003 (Abschnitt 7–9) und ADR 0009 (Open-Meteo mit 2 Nachkommastellen) bleiben unberührt.

### 1. Nominatim (Reverse-Geocoding)

- **Vorfilter bleibt:** Der eingebettete Offline-Gazetteer (`places.bin`, 25 km, ADR 0002) hat weiterhin Vorrang (_Security_ 5). Nominatim wird nur gefragt, wenn dort kein Ort gefunden wird und `--offline` nicht gesetzt ist.
- **URL:** Konfigurierbar über `[nominatim].url` (Vorgabe `https://nominatim.openstreetmap.org/reverse`), überschreibbar durch `--geocoder-url`. Zulässig ist nur `https://` ohne eingebettete Zugangsdaten, Abfrageteil oder Fragment.
- **Kennung und Benutzer:**
  - `[nominatim].user_agent` legt den HTTP-Header `User-Agent` fest (Vorgabe `flagged_thumbs/<Version>`). Leere Werte oder Werte mit Steuerzeichen sind ungültig.
  - `[nominatim].user` (oder `email`, optional) nennt die Kontaktkennung gegenüber Nominatim. Ist ein Wert gesetzt, wird er als Query-Parameter `email=<Wert>` (URL-kodiert) an Nominatim übergeben und – sofern nicht bereits enthalten – zur eindeutigen Identifikation dokumentiert. In `web/*.json` erscheint er nie.
- **Rate-Limiting und Tagesgrenze:**
  - `[nominatim].delay_seconds` (Vorgabe `1.0`): Mindestabstand zwischen Ende einer Anfrage und Beginn der nächsten, global serialisiert über einen Mutex. Für den Host `nominatim.openstreetmap.org` ist ein Wert unter `1.0` unzulässig.
  - `[nominatim].daily_limit` (Vorgabe `500`): maximale Anzahl HTTP-Anfragen je UTC-Tag, gezählt über die Zustandsdatei aus ADR 0011. Nach Erreichen des Limits oder nach HTTP `403`/`429` erfolgen keine weiteren Anfragen.
- **Rundung und Caching:**
  - `[cache].query_decimals` (Vorgabe `4`, erlaubt `0..=6`) bestimmt die Rundung der Koordinaten in der Anfrage (`lat`, `lon`) und im Cache-Schlüssel.
  - Die JSON-Ausgabe in `web/` richtet sich weiterhin ausschließlich nach `--gps-decimals` (Vorgabe `2`).
  - Vor einer HTTP-Anfrage prüft der Dienst den persistenten Cache (ADR 0011), den laufinternen Cache und die vorhandene JSON-Datei unter `web/` (letztere nur, wenn `--gps-decimals >= query_decimals` oder eine kompatible Rundung vorliegt).

### 2. Zeitzonendienst (GPS → IANA-Zeitzone)

- **Dienst und URL:** Konfigurierbar über `[timezone].url` (Vorgabe `https://secure.geonames.org/timezoneJSON`). Nur `https://` ohne eingebettete Zugangsdaten, Abfrageteil oder Fragment ist zulässig.
- **Aktivierung und Kennung:**
  - Der Dienst ist nur aktiv, wenn `[timezone]` konfiguriert und `enabled = true` gesetzt ist (Vorgabe ohne Konfigurationsabschnitt: aus) und `--offline` nicht gesetzt ist.
  - `[timezone].username` (optional überschreibbar per Umgebungsvariable `FLAGGED_THUMBS_TIMEZONE_USER`) liefert den Benutzernamen für den Parameter `username=...`. Fehlt er bei `secure.geonames.org`, erfolgt keine Anfrage; stattdessen wird eine Warnung erzeugt.
- **Inhalt der Anfrage:** `GET <url>?lat=<gerundet>&lng=<gerundet>[&username=<Benutzer>]` mit den auf `query_decimals` gerundeten Koordinaten, ohne Dateinamen, Bilddaten oder Aufnahmezeit.
- **Rate-Limiting, Tagesgrenze und Cache:**
  - Eigener Mutex, eigenes `[timezone].delay_seconds` (Vorgabe `0.2` s), eigenes `[timezone].daily_limit` (Vorgabe `1000` je UTC-Tag), Abbruch nach HTTP `403`/`429`.
  - Antworten (`timezoneId` sowie „keine Zeitzone gefunden“) werden im gemeinsamen persistenten Cache (ADR 0011) unter dem Dienstschlüssel `timezone` und den gerundeten Koordinaten gespeichert.
- **Verwendung in `timeline`:**
  - Vorrangfolge für lokale Aufnahmezeiten ohne eigenen Versatz:
    1. Eigener Versatz in EXIF (`OffsetTimeOriginal`/`Digitized`/`OffsetTime`) oder XMP `CreateDate` (kein Netz).
    2. Explizite Option `--timezone` (kein Netz).
    3. Zeitzonendienst anhand der GPS-Koordinaten des Fotos (sofern aktiv, nicht `--offline` und Zeitgenauigkeit `second`).
    4. Sonst `"timezone": "unknown"` ohne `utc_offset`.
  - Der zurückgelieferte IANA-Name (`timezoneId`, z. B. `Europe/Berlin`) wird gegen `TimeZoneDatabase::bundled()` (`jiff`, ADR 0005) geprüft. Nur gültige IANA-Namen werden akzeptiert; ungültige Werte oder GeoNames-`status`-Fehler führen zu einer Warnung und `"timezone": "unknown"`.
  - Den `utc_offset` berechnet `jiff` lokal aus dem IANA-Namen und dem Aufnahmedatum des Fotos (inkl. historischer Sommer-/Winterzeit; nicht aus dem aktuellen `gmtOffset` der API!).
- **Quellenangabe:** Stammt die Zeitzone von einem Online-Dienst, vermerkt `timeline` im JSON die Quelle (z. B. `timezone_source: "geonames"` bzw. `"service"`). `NOTICE` und README nennen GeoNames (CC BY 4.0) auch für Zeitzonendaten.

### 3. Open-Meteo (ADR 0009)

- Wetteranfragen runden weiterhin fest auf zwei Nachkommastellen gemäß ADR 0009.
- Da `timeline` vor `weather-enrich` läuft, profitieren Fotos ohne EXIF-Offset künftig automatisch von einer über den Zeitzonendienst bestimmten Zeitzone.

## Konsequenzen

**Positiv**

- Nominatim-Identifikation, Pause und Tageslimit lassen sich sauber an die Nutzungsregeln und eigene Instanzen anpassen.
- Fotos mit GPS-Koordinaten aber ohne EXIF-Offset erhalten automatisch eine korrekte IANA-Zeitzone samt historisch richtigem UTC-Versatz (und können damit auch `--weather` nutzen).
- Die veröffentlichte JSON-Ausgabe in `web/` behält ihre grobe Standardrundung (2 Nachkommastellen).

**Negativ**

- Mit 4 Nachkommastellen (~11 m) sieht der Online-Dienst (Nominatim bzw. Zeitzonendienst) genauere Positionen als bisher (~1 km). Nutzer, die das nicht möchten, setzen `query_decimals = 2` oder nutzen `--offline`.
- Für den Standard-Zeitzonendienst GeoNames ist ein kostenloses Konto (Username) nötig.

**Verfassung:** _Security_ 5 und _Security_ 6 werden eingehalten (nur HTTPS, per ADR festgelegte Dienste, abschaltbar mit `--offline`, nur gerundete Koordinaten). Die nötigen Anpassungen für die Zustandsdatei regelt ADR 0011.
