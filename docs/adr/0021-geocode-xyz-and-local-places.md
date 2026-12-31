---
status: accepted
date: 2026-12-31
supersedes: []
references:
  - constitution.md
  - docs/adr/0002-offline-geodata.md
  - docs/adr/0003-geocoding-service.md
  - docs/adr/0011-config-and-state-storage.md
  - docs/adr/0012-geocoding-and-timezone-services.md
  - docs/adr/0018-country-details-offline.md
---

# ADR 0021 — Optionaler HTTPS-Dienst `geocode.xyz` und lokale Ortsnamen bei Nominatim

## Kontext

In `flagged_thumbs` liefert der eingebettete GeoNames-Gazetteer (`places.bin`, 25 km, [ADR 0002](0002-offline-geodata.md)) englische und lokale Ortsnamen vollständig offline. Außerhalb dieses Radius greift das Programm auf Nominatim ([ADR 0003](0003-geocoding-service.md), [ADR 0012](0012-geocoding-and-timezone-services.md)) und optional auf GeoNames `timezoneJSON` zurück. Dabei bestehen zwei Lücken:

1. **Kein alternativer Online-Geocoding-/Zeitzonendienst:** Fällt Nominatim aus, erreicht das Tageslimit oder möchte der Nutzer keinen getrennten GeoNames-Zeitzonen-Account pflegen, gibt es keinen alternativen HTTPS-Dienst. `geocode.xyz` liefert mit `moreinfo=1` in **einem** HTTPS-Aufruf sowohl Ortsangaben als auch die IANA-Zeitzone.
2. **Fehlende lokale Ortsnamen bei Nominatim:** Nominatim wird mit `accept-language=en` abgefragt, sodass `local_city`, `local_region`, `local_country` und `address_local` außerhalb von `places.bin` bislang leer bleiben.

Gemäß Verfassung (_Security_ 5 und 6) benötigt jeder neue externe Online-Dienst ein eigenes ADR und darf nur über HTTPS, mit gerundeten Koordinaten, unter Einhaltung seiner Anfragerate und abschaltbar per `--offline` genutzt werden.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Einbindung `geocode.xyz` | **Opt-in (`[geocode_xyz].enabled = false`), konfigurierbar als `fallback` (Vorgabe) oder `primary` (stets nach `places.bin`)** | keine Änderung für bestehende Nutzer, kein API-Key-Zwang, schont Kontingente, ergänzt Nominatim und GeoNames sauber |
| | Standardmäßig aktivieren | verstößt gegen sparsame Nutzung ohne API-Key (stark gedrosselt ohne `auth`-Token) |
| Zeitzonen-Synergie | **`moreinfo=1` liefert Adresse + IANA-Zeitzone in einem Aufruf; beide landen sofort im `ServiceStateStore`** | halbiert Netzaufrufe, `timeline` nutzt das Ergebnis direkt aus dem Cache |
| Nominatim-Lokalsprachen | **Zero-Cost für englischsprachige Länder + Opt-in `[nominatim].fetch_local_names = false`** | verdoppelt Nominatim-Kontingent nur auf ausdrücklichen Wunsch; englischsprachige Länder erhalten `address_local` immer kostenlos |
| | Immer 2 Nominatim-Aufrufe je Koordinate | halbiert effektives Nominatim-Tageslimit unerwartet für alle Nutzer |

## Entscheidung

Es kommen keine neuen Cargo-Abhängigkeiten hinzu; der bestehende HTTPS-Client (`ureq` 3.6 + `rustls` mit `ring` und `rustls-platform-verifier`, 5 s Timeout, max. 3 Weiterleitungen, 1 MiB Antwortgrenze aus ADR 0003) gilt unverändert.

### 1. Optionaler Dienst `geocode.xyz` (`[geocode_xyz]`)

- **Opt-in & Vorrang:** Standardmäßig deaktiviert (`enabled = false`). Auch wenn aktiv, hat der eingebettete Offline-Gazetteer `places.bin` stets Vorrang (_Security_ 5). `--offline` schaltet `geocode.xyz` vollständig ab.
- **Konfiguration:**
  - `url`: Vorgabe `https://geocode.xyz`; strikt `https://` ohne eingebettete Zugangsdaten, Query oder Fragment.
  - `api_key`: optionaler Auth-Token, bevorzugt über die Umgebungsvariable `FLAGGED_THUMBS_GEOCODE_XYZ_KEY`. Der Schlüssel wird ausschließlich als URL-kodierter Query-Parameter `auth=...` über HTTPS gesendet und erscheint **niemals** in `web/*.json`, `cache.json`, Logs oder Warnungen.
  - `delay_seconds`: Vorgabe `1.0` s; für den Host `geocode.xyz` ist ein Wert unter `1.0` s unzulässig.
  - `daily_limit`: Vorgabe `500` Anfragen je UTC-Tag (gezählt im `ServiceStateStore` unter dem Schlüssel `"geocode_xyz"`).
  - `role`: `"fallback"` (Vorgabe: nach Nominatim bzw. GeoNames Timezone) oder `"primary"` (direkt nach `places.bin`, mit Nominatim als Fallback).
- **Anfrage & Antwortverarbeitung (`moreinfo=1`):**
  - `GET <url>/?locate=<lat>,<lon>&geoit=json&moreinfo=1[&auth=<api_key>]` mit auf `[cache].query_decimals` gerundeten Koordinaten, ohne Bilddaten, Dateinamen oder Metadaten (_Security_ 6).
  - `prov` wird großgeschrieben und `"UK"` auf den ISO-3166-1-Code `"GB"` normalisiert.
  - `timezone` wird gegen die eingebettete IANA-Datenbank (`jiff`, ADR 0005) geprüft und bei Gültigkeit unmittelbar im `ServiceStateStore` (`timezones`) gespeichert, sodass `timeline` keinen zweiten Netzaufruf benötigt.
  - HTTP-200-JSON-Fehlerobjekte von `geocode.xyz` werden explizit behandelt: `error.code == "006"` (Throttling) sperrt den Dienst für den Rest des Laufs (`Blocked`); `error.code == "008"` (kein Treffer) wird als „kein Ort“ negativ gecacht; sonstige Fehler erzeugen eine bereinigte Warnung ohne Token-Leak.
- **Quellenangabe:** Von `geocode.xyz` gelieferte Orte tragen `location.place.source = "geocode_xyz"` und `attribution = "Geocode.xyz"`; Zeitzonen tragen `timeline.timezone_source = "geocode_xyz"` und `timezone_attribution = "Geocode.xyz"`.

### 2. Lokale Ortsnamen bei Nominatim (`[nominatim].fetch_local_names`)

- **Englischsprachige Länder (immer, 0 Zusatzanfragen):** Liefert Nominatim einen `country_code`, dessen Primärsprache in `data/countries.tsv` ([ADR 0018](0018-country-details-offline.md)) Englisch (`en` / `en-*`) ist, werden `local_country`, `local_region`, `local_city` und `local_language = "en"` direkt aus dem englischen Ergebnis übernommen.
- **Nicht-englischsprachige Länder (Opt-in):** Über `[nominatim].fetch_local_names = true` (Vorgabe: `false`) führt `Geocoder` nach der englischen Antwort unter Einhaltung von `delay_seconds` und `daily_limit` eine zweite Anfrage mit `accept-language=<Primärsprache>` aus und ergänzt `local_*` samt `local_language`. Schlägt die Zweitanfrage fehl oder ist das Tageslimit erreicht, bleibt das englische Ergebnis erhalten.
- Das zusammengeführte Ergebnis (englisch + lokal) wird im `ServiceStateStore` (`places`) gecacht.

## Konsequenzen

**Positiv**

- Nutzer können `geocode.xyz` als belastbaren Fallback oder Ein-Aufruf-Dienst für Adresse + Zeitzone zuschalten, ohne ein GeoNames-Konto zu benötigen.
- Außerhalb von `places.bin` stehen auf Wunsch vollständige englische **und** lokale Adressen (`address_english`, `address_local`) zur Verfügung.
- Keine neue Cargo-Abhängigkeit, `SCHEMA_VERSION` (`1`) und `cache.json`-Format bleiben vollständig abwärtskompatibel.

**Negativ**

- Bei aktivem `[nominatim].fetch_local_names = true` verdoppelt sich für nicht-englischsprachige Länder außerhalb von `places.bin` die Zahl der Nominatim-Anfragen pro neuer Koordinate (durch den persistenten Cache jedoch nur einmalig je Koordinate).
- Die API-Antworten von `geocode.xyz` liefern je nach Region gelegentlich gröbere Ortsangaben als Nominatim; als `fallback` (Vorgabe) bleibt Nominatim vorrangig.

**Verfassung:** _Security_ 5 und _Security_ 6 werden eingehalten (per ADR zugelassener Opt-in-HTTPS-Dienst, abschaltbar mit `--offline`, nur gerundete Koordinaten, API-Key strikt geheim, Rate-Limit erzwungen). Keine Verfassungsregel ändert sich.
