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
  - flagged_thumbs.toml.example
---

# Tech Spec — Konfigurierbare Online-Dienste, persistenter Cache und GPS-Zeitzone (`online-services`)

Setzt das PRD [`docs/prd/online-services.md`](../prd/online-services.md) um und ergänzt die Tech Specs [des Kerns](core-pipeline.md) und [der Insights](photo-insights.md). Es gelten zusätzlich die ADRs [0011](../adr/0011-config-and-state-storage.md) und [0012](../adr/0012-geocoding-and-timezone-services.md). „AC“ ohne Zusatz meint die Kriterien dieses Features.

## Architektur

| Schicht / Pfad | Aufgabe |
| :--- | :--- |
| `src/model/settings.rs` | `Settings` um `NominatimConfig`, `TimezoneServiceConfig`, `CacheConfig` erweitern (reines Datenmodell ohne I/O) |
| `src/model/record.rs` | `TimelineRecord` um optionale additive Felder (`timezone_source`, `timezone_attribution`, `timezone_license`) erweitern |
| `src/config.rs` | TOML-Konfigurationsdatei finden, laden, prüfen und mit Vorgaben sowie CLI-Optionen zusammenführen |
| `src/cli.rs` | Option `--config <FILE>`, Zusammenführen von Config und CLI-Overrides, Validierung mit Exit-Code `2` |
| `src/pipeline/state.rs` | Persistente Cache- und Tageszähler-Datei (`ServiceStateStore`): sicheres Laden, Symlink-Schutz, atomares Speichern |
| `src/pipeline/http.rs` | `HttpTransport::with_user_agent(&str)` für konfigurierbaren `User-Agent` (gleiche TLS-/Größen-/Timeout-Grenzen wie ADR 0003) |
| `src/pipeline/geocoder.rs` | `Geocoder` mit konfigurierbarer URL, `email`-Parameter, `delay_seconds`, `daily_limit`, `query_decimals` und `ServiceStateStore` |
| `src/pipeline/timezone.rs` | `TimezoneClient`: HTTPS-Zeitzonendienst (Vorgabe GeoNames `timezoneJSON`), Drosselung, Tageslimit, Cache, Validierung |
| `src/pipeline/run.rs` | Aufbau von `ServiceStateStore`, `Geocoder` und `TimezoneClient`, Einbindung in `StageContext`, atomares Speichern am Laufende |
| `src/stages/ports.rs` | `QueryCoord::rounded(lat, lon, decimals)`, neues Trait `TimezoneService` + `TimezoneError`, Feld `timezone: Option<&dyn TimezoneService>` in `StageContext` |
| `src/stages/reversegeo.rs` | Nutzt `settings.cache.query_decimals` beim Bau von `QueryCoord` für Online-Abfragen |
| `src/stages/timeline.rs` | Fragt `ctx.timezone` ab, wenn weder EXIF/XMP-Offset noch `--timezone` vorliegt und GPS-Koordinaten vorhanden sind |
| `flagged_thumbs.toml.example` | Dokumentierte Beispielkonfiguration im Repository |

Die Schichtregeln der Verfassung bleiben gewahrt:

- `model` hat keine I/O-Abhängigkeiten.
- `stages` sehen nur `StageContext` (`PlaceService`, `TimezoneService`, `WeatherService`) und `Settings`; sie lesen weder TOML noch Cache-Dateien und greifen nie direkt aufs Netz oder die Uhr zu.
- `STAGE_ORDER` bleibt unverändert (`ReverseGeo` → … → `Timeline` → `WeatherEnrich` → … → `Thumbnail`).

## Konfigurationsdatei (`flagged_thumbs.toml`)

### Aufbau

```toml
[nominatim]
url = "https://nominatim.openstreetmap.org/reverse"
user_agent = "flagged_thumbs/0.1.0 (+https://example.org/photos)"
# Optionaler Kontakt/Benutzer für Nominatim (wird als `email`-Parameter übergeben)
user = "name@example.org"
daily_limit = 500
delay_seconds = 1.0

[timezone]
enabled = false
url = "https://secure.geonames.org/timezoneJSON"
# GeoNames-Benutzername (alternativ via Umgebungsvariable FLAGGED_THUMBS_TIMEZONE_USER)
username = ""
daily_limit = 1000
delay_seconds = 0.2

[cache]
enabled = true
# Leer = Standardpfad im Nutzer-Cache-Verzeichnis
path = ""
# Rundung für Online-Abfragen & Cache-Schlüssel (0..=6); web/*.json nutzt weiterhin --gps-decimals
query_decimals = 4
```

### Suchreihenfolge und Vorrang

1. Ist `--config <Datei>` gesetzt: genau diese Datei muss als reguläre Datei (höchstens 1 MiB) lesbar und gültiges TOML sein; sonst Exit-Code `2`.
2. Ist `--config` nicht gesetzt: optional laden aus `./flagged_thumbs.toml`, sonst aus `<Nutzer-Config-Dir>/flagged_thumbs/config.toml` (macOS: `~/Library/Application Support/flagged_thumbs/config.toml`, Linux/XDG: `$XDG_CONFIG_HOME/flagged_thumbs/config.toml` bzw. `~/.config/flagged_thumbs/config.toml`). Existiert keine Datei, gelten die Vorgaben. Existiert eine Datei und ist ungültig, führt dies zu Exit-Code `2`.
3. Umgebungsvariable `FLAGGED_THUMBS_TIMEZONE_USER` überschreibt `[timezone].username`, sofern nicht leer.
4. Kommandozeilenoptionen überschreiben entsprechende Konfigurationswerte:
   - `--geocoder-url` überschreibt `[nominatim].url`,
   - `--offline` schaltet alle Online-Dienste und Schreibvorgänge in die Zustandsdatei ab,
   - `--timezone` hat in `timeline` Vorrang vor `[timezone]`,
   - `--gps-decimals` steuert weiterhin ausschließlich die Ausgabe in `web/*.json`.

### Validierungsregeln (Exit-Code `2`)

- Unbekannte Schlüssel in der TOML-Datei (`#[serde(deny_unknown_fields)]`) werden als Konfigurationsfehler abgewiesen, damit Tippfehler (z. B. `delay_sec` statt `delay_seconds`) nicht stillschweigend ignoriert werden.
- `[nominatim].url` und `[timezone].url` müssen die bestehende HTTPS-Prüfung bestehen (`https://`, gültiger Host, keine Zugangsdaten, kein `?Query`, kein `#Fragment`).
- `[nominatim].user_agent`: darf nicht leer sein, höchstens 200 Zeichen, keine Steuerzeichen (`\r`, `\n`, `\0`).
- `[nominatim].user`: optional; höchstens 200 Zeichen, keine Steuerzeichen.
- `[nominatim].delay_seconds`: endlich, `>= 0.0`, höchstens `3600.0`; zeigt `[nominatim].url` auf den Host `nominatim.openstreetmap.org` (ohne Rücksicht auf Groß-/Kleinschreibung), muss `delay_seconds >= 1.0` sein.
- `[timezone].delay_seconds`: endlich, `>= 0.0`, höchstens `3600.0`.
- `daily_limit`: `u32` (0 = keine Online-Anfragen erlaubt, d. h. Cache-only; sinnvolle Obergrenze z. B. `100_000` zur Vermeidung von Überläufen).
- `[cache].query_decimals`: `0..=6` (Vorgabe `4`).

## Persistente Cache- und Zustandsdatei (`src/pipeline/state.rs`)

### Speicherort

- Ist `[cache].enabled = false`: nur laufinterner Speicher-Cache; keine Datei wird gelesen oder geschrieben.
- Ist `[cache].path` gesetzt: genau dieser Pfad wird verwendet.
- Ist `[cache].path` leer: `<Nutzer-Cache-Dir>/flagged_thumbs/cache.json` (macOS: `~/Library/Caches/flagged_thumbs/cache.json`, Linux/XDG: `$XDG_CACHE_HOME/flagged_thumbs/cache.json` bzw. `~/.cache/flagged_thumbs/cache.json`).

### JSON-Format (Version 1)

```json
{
  "schema_version": 1,
  "quotas": {
    "nominatim": { "utc_day": "2026-12-30", "count": 12 },
    "timezone": { "utc_day": "2026-12-30", "count": 5 }
  },
  "places": {
    "48.1351,11.5820": {
      "found": true,
      "place": { "country_code": "DE", "country": "Germany", "region": "Bavaria", "city": "Munich" }
    }
  },
  "timezones": {
    "48.1351,11.5820": {
      "found": true,
      "iana": "Europe/Berlin"
    }
  }
}
```

### Schutz- und Betriebsregeln

- **Schlüssel:** Fest formatierte gerundete Koordinaten (`format!("{lat:.prec$},{lon:.prec$}")` mit `prec = query_decimals`, `-0.0` auf `0.0` normiert).
- **Keine sensiblen Daten:** Die Datei speichert weder Originaldateinamen noch Dateipfade, exakte Koordinaten, Zugangsdaten (`username`, `user`) oder `User-Agent`.
- **Tageszähler:** Je Dienst wird `utc_day` (`YYYY-MM-DD` in UTC, aus `Clock`/Systemzeit) mit dem aktuellen UTC-Tag verglichen; an einem neuen UTC-Tag startet `count` wieder bei `0`.
- **Laden:** Prüft `symlink_metadata` (Symlinks abweisen), prüft Größenlimit (höchstens 16 MiB), prüft `schema_version == 1`. Bei unlesbarer/beschädigter Datei wird ein Hinweis für `RunReport.notices` vermerkt und mit leerem Zustand weitergearbeitet; bei einem Symlink wird das Schreiben unterbunden und ein Hinweis ausgegeben.
- **Speichern:** Am Ende des Laufs (sofern sich Zähler oder Cache geändert haben und `--offline` nicht gesetzt ist) wird das Elternverzeichnis bei Bedarf angelegt (ohne Symlinks zu folgen), die Datei atomar im selben Verzeichnis über `.flagged_thumbs-state-<zufällig>.tmp` geschrieben und umbenannt. Maximale Einträge je Cache-Tabelle (z. B. 50 000 Einträge) verhindern unbegrenztes Wachstum.
- **Kein Schreiben bei `--offline`:** Bei `--offline` wird kein Netzwerkclient erzeugt und die Zustandsdatei nicht beschrieben.

## Schnittstellen und Dienste

### `QueryCoord` (`src/stages/ports.rs`)

```rust
pub struct QueryCoord {
    latitude: f64,
    longitude: f64,
    decimals: u8,
}

impl QueryCoord {
    /// Bestehend (z. B. für Open-Meteo nach ADR 0009): fest 2 Nachkommastellen.
    pub fn new(latitude: f64, longitude: f64) -> Result<Self, PlaceError>;
    /// Konfigurierbare Rundung für Nominatim und Zeitzonendienst (0..=6).
    pub fn rounded(latitude: f64, longitude: f64, decimals: u8) -> Result<Self, PlaceError>;
    pub fn decimals(&self) -> u8;
    pub fn format_lat(&self) -> String;
    pub fn format_lon(&self) -> String;
}
```

### Nominatim (`src/pipeline/geocoder.rs`)

- **Anfrage:**
  `GET <url>?format=jsonv2&lat=<lat>&lon=<lon>&zoom=13&accept-language=en[&email=<urlencoded_user>]`
  mit HTTP-Header `User-Agent: <user_agent>` über `HttpTransport::with_user_agent(&config.user_agent)`.
- **Ablauf im Mutex:**
  1. Cache-Treffer im gemeinsamen `ServiceStateStore` (bzw. In-Memory-Cache)? Sofort zurückgeben, kein Warten, kein Zähler.
  2. Bereits blockiert (`403`/`429`)? `Err(PlaceError::Blocked(...))`.
  3. Tageszähler `>= daily_limit`? `Err(PlaceError::LimitReached)`.
  4. Warten bis mindestens `delay_seconds` seit `last_finished` vergangen sind.
  5. Tageszähler erhöhen, HTTP-GET ausführen, `last_finished` aktualisieren.
  6. Antwort prüfen (wie bisher: max. 1 MiB, JSON-Objekt, Feldprüfung) und bei `Ok(Some(_))` oder `Ok(None)` in den Cache legen; bei `403`/`429` Dienst für diesen Lauf sperren.
- **Übernahme aus `web/*.json`:** Wie bisher nur für `source == "openstreetmap"`, wenn `settings.gps_decimals >= settings.cache.query_decimals` (so bleibt verhindert, dass eine gröbere 2-Stellen-Datei eine angeforderte 4-Stellen-Abfrage stillschweigend verdeckt, während bei identischer Genauigkeit weiterhin kein Netzaufruf nötig ist).

### Zeitzonendienst (`src/pipeline/timezone.rs` & `src/stages/ports.rs`)

```rust
pub trait TimezoneService: Sync {
    /// Liefert einen geprüften IANA-Zeitzonennamen (z. B. "Europe/Berlin") oder `None`.
    fn lookup(&self, at: QueryCoord) -> Result<Option<TimezoneLookup>, TimezoneError>;
}

pub struct TimezoneLookup {
    pub iana: String,
    pub source: String,
    pub attribution: Option<String>,
    pub license: Option<String>,
}
```

- **Anfrage:**
  `GET <url>?lat=<lat>&lng=<lon>[&username=<urlencoded_username>]`
  mit `HttpTransport::with_user_agent(...)` (Standard `flagged_thumbs/<Version>` oder konfigurierter User-Agent).
- **GeoNames-Prüfung:** Zeigt `url` auf `secure.geonames.org` und ist `username` leer, wird keine Anfrage gesendet; stattdessen liefert der Client `Err(TimezoneError::Unconfigured("timezone username is missing"))`.
- **Antwort-Parsing (GeoNames `timezoneJSON`):**
  - Antwortlänge ≤ 1 MiB, gültiges JSON-Objekt.
  - Enthält das Objekt `"status"` (GeoNames-Fehlerobjekt): `Err(TimezoneError::Response(...))`, nicht im Cache speichern.
  - Liest `timezoneId` als String (trim, keine Steuerzeichen, ≤ 100 Zeichen) und prüft mit `jiff::tz::TimeZoneDatabase::bundled().get(&iana)`.
  - Fehlt `timezoneId` (z. B. auf offener See außerhalb zugeordneter Zonen): `Ok(None)` (darf gecached werden).
  - Ungültiger IANA-Name: `Err(TimezoneError::Response("unknown IANA timezone"))`.
  - Für `secure.geonames.org` setzt der Dienst `source: "geonames"`, `attribution: Some("GeoNames")`, `license: Some("CC BY 4.0")`; für benutzerdefinierte HTTPS-URLs `source: "service"` ohne GeoNames-Attribution.
- **Drosselung & Tageslimit:** Eigener Mutex, eigenes `delay_seconds` (Vorgabe `0.2` s), eigenes `daily_limit` (Vorgabe `1000` je UTC-Tag) im `ServiceStateStore`, Abbruch bei HTTP `403`/`429`.

### Integration in `timeline` (`src/stages/timeline.rs`)

- **Vorrang bei lokaler Zeit mit `precision: "second"`:**
  1. Eigener Versatz in EXIF (`OffsetTime*`) oder XMP (`CreateDate`) → `utc_offset` gesetzt, `timezone` leer, kein Aufruf von `ctx.timezone`.
  2. CLI-Option `--timezone` → Umrechnung über `jiff`, `timezone = <CLI-Wert>`, `timezone_source = Some("cli")`, kein Aufruf von `ctx.timezone`.
  3. `ctx.timezone` ist `Some(service)` und `doc.exact_coordinates()` ist `Some((lat, lon))`:
     - `QueryCoord::rounded(lat, lon, settings.cache.query_decimals)` bilden, `service.lookup(coord)` aufrufen.
     - Bei `Ok(Some(lookup))`: `jiff::tz::TimeZoneDatabase::bundled().get(&lookup.iana)` auf das Aufnahmedatum (`date.to_datetime(time)`) anwenden (wie bei `--timezone`: bei Zeitumstellungs-Fold zählt die frühere Zeit; bei Gap Warnung `nonexistent_local_time` und `"timezone": "unknown"`).
     - Bei Erfolg: `utc_offset = Some(...)`, `timezone = Some(lookup.iana)`, `timezone_source = Some(lookup.source)`, sowie ggf. `timezone_attribution` / `timezone_license`.
     - Bei `Ok(None)`: `"timezone": "unknown"` ohne Fehler.
     - Bei `Err(error)`: Warnung (`stage: "timeline"`, passender `code` wie `timezone_unavailable`, `timezone_limit`, `timezone_blocked`, `timezone_unconfigured`, `timezone_response`) und `"timezone": "unknown"`.
  4. Sonst wie bisher: `"timezone": "unknown"`, kein `utc_offset`.
- **Absolute Zeiten** (`file_name` Unix-Millisekunden, `file_modified`): unverändert (`--timezone`, sonst UTC).
- **Wetter-Integration (`weather-enrich`):** Keine Änderung an `weather-enrich` nötig — `weather-enrich` liest bereits `doc.timeline()` und akzeptiert jede EXIF/XMP-Aufnahmezeit mit `precision: "second"` und bekanntem `utc_offset`.

### JSON-Schema (bleibt Version 1)

Beispiel für `timeline` nach Ermittlung über den Zeitzonendienst:

```json
"timeline": {
  "status": "found",
  "taken_at": "2026-07-15T14:05:09",
  "precision": "second",
  "utc_offset": "+02:00",
  "timezone": "Europe/Berlin",
  "timezone_source": "geonames",
  "timezone_attribution": "GeoNames",
  "timezone_license": "CC BY 4.0",
  "source": "exif_datetime_original"
}
```

Alle neuen Felder sind optional (`#[serde(skip_serializing_if = "Option::is_none")]`), sodass bestehende JSON-Ausgaben kompatibel bleiben und `schema_version` bei `1` bleibt.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `config`, `cli` | `config_test::loads_toml_and_rejects_invalid_or_missing_explicit` |
| AC-2 | `cli`, `config` | `config_test::cli_flags_override_config_file` |
| AC-3 | `config`, `cli` | `config_test::service_urls_require_clean_https` |
| AC-4 | `pipeline::geocoder`, `pipeline::http` | `config_test::nominatim_sends_user_agent_and_email_without_leaking` |
| AC-5 | `config`, `pipeline::geocoder` | `config_test::nominatim_enforces_delay_and_public_minimum` |
| AC-6 | `pipeline::state`, `pipeline::geocoder` | `config_test::daily_limit_persists_across_runs` |
| AC-7 | `stages::ports::QueryCoord`, `config` | `config_test::query_decimals_defaults_to_four_and_validates_range` |
| AC-8 | `stages::reversegeo`, `model::record` | `config_test::published_json_keeps_gps_decimals_separate` |
| AC-9 | `pipeline::state`, `pipeline::geocoder`, `pipeline::timezone` | `config_test::persistent_cache_reuses_entries_without_sensitive_data` |
| AC-10 | `pipeline::state`, `pipeline::run` | `config_test::corrupt_or_symlink_state_and_offline_mode` |
| AC-11 | `pipeline::timezone`, `stages::timeline` | `timezone_test::resolves_iana_and_historical_dst_offset` |
| AC-12 | `stages::timeline` | `timezone_test::exif_offset_and_cli_timezone_take_precedence` |
| AC-13 | `pipeline::timezone`, `pipeline::state` | `timezone_test::timezone_service_enforces_delay_limit_cache_and_block` |
| AC-14 | `pipeline::timezone`, `stages::timeline` | `timezone_test::timezone_errors_warn_and_keep_unknown` |
| AC-15 | `stages::timeline`, `stages::weather_enrich` | `timezone_test::gps_timezone_enables_weather_enrichment` |
| AC-16 | `model::record`, `stages::reversegeo`, `pipeline::order` | `timezone_test::schema_version_gazetteer_priority_and_stage_order` |

Kein Test braucht das Netz; HTTP-Antworten und Uhr werden über `Transport` und `Clock` bereitgestellt.

## Sicherheit

| Regel der Verfassung | Umsetzung |
| :--- | :--- |
| _Architektur_ 2–4 | Konfigurations- und Cache-I/O liegen in `cli`/`config`/`pipeline`; Stufen nutzen nur `Settings` und Traits |
| _Architektur_ 7 (mit ADR 0011) | Foto-Ausgaben bleiben vollständig in `web/`; nur Dienst-Cache und Tageszähler liegen in der Zustandsdatei |
| _Security_ 2 (mit ADR 0011) | Atomares Schreiben + Symlink-Prüfung auch für die Zustandsdatei; `--offline` schreibt nie dorthin |
| _Security_ 3 | `user`, `username`, `user_agent` und exakte Koordinaten gelangen nie in `web/*.json` oder Cache-Datei |
| _Security_ 5 und 6 | Nur HTTPS, `--offline` schaltet alle Dienste ab, Mindestabstand ≥ 1 s für öffentliches Nominatim, nur gerundete Koordinaten |
| _Security_ 7 | Größenlimits für TOML (1 MiB), Zustandsdatei (16 MiB) und HTTP-Antworten (1 MiB); strikte Validierung aller Felder |

## Offene Punkte

- Für `user` gegenüber Nominatim: Soll der Wert ausschließlich als `email`-Query-Parameter gesendet werden oder zusätzlich in den `User-Agent` (falls dort noch nicht enthalten) eingebettet werden? Vorgesehen ist der offizielle Nominatim-Parameter `email` plus konfigurierbarer `user_agent`.
- Sollen bei `daily_limit = 0` Online-Anfragen vollständig gesperrt („nur Cache“) oder unbegrenzt (nur für eigene Instanzen) sein? Vorgesehen ist: `0` sperrt Online-Anfragen (Cache-only), um Fehlkonfigurationen zu vermeiden; hohe Werte bis `100_000` erlauben große eigene Instanzen.
