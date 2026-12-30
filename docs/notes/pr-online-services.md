# feat: Konfigurierbare Online-Dienste, persistenter Cache und GPS-Zeitzone

Closes #<Issue-Nummer>

## Inhalt

- **TOML-Konfigurationsdatei (`--config`):** optionale Konfiguration (`flagged_thumbs.toml`, Vorlage `flagged_thumbs.toml.example`) mit `toml` 1.2 (ADR 0011). Kommandozeilenoptionen überschreiben entsprechende Konfigurationswerte.
- **Konfigurierbares Nominatim:** eigene HTTPS-URL, `user_agent`, optionaler Kontakt `user` (`email`-Parameter, nie in `web/*.json`), Tageslimit (`daily_limit`, Vorgabe `500`) und Mindestabstand (`delay_seconds`, Vorgabe `1.0` s; für `nominatim.openstreetmap.org` mindestens `1.0` s erzwingend). Der eingebettete Offline-Gazetteer (`places.bin`, 25 km) behält Vorrang.
- **Persistenter Cache & Rundung:** atomar geschriebene Zustandsdatei (`ServiceStateStore`) außerhalb von `web/` mit Symlink-Schutz, 16-MiB-Leselimit und UTC-Tageszählern je Dienst. Abfrage- und Cache-Rundung `query_decimals` standardmäßig auf **4 Nachkommastellen** (~11 m), getrennt von `--gps-decimals` (Vorgabe `2`) in `web/*.json`. Mit `--offline` erfolgen weder Netzzugriffe noch Schreibvorgänge.
- **GPS-Zeitzonendienst:** konfigurierbare HTTPS-URL (Vorgabe `https://secure.geonames.org/timezoneJSON`, Benutzername per Config oder `FLAGGED_THUMBS_TIMEZONE_USER`), eigene Drosselung, Tageslimit und Cache (ADR 0012). `timeline` fragt nur ohne EXIF/XMP-Offset und ohne `--timezone` an und berechnet den historischen `utc_offset` (inkl. Sommer-/Winterzeit) lokal über `jiff`; damit funktioniert auch `--weather` für Fotos ohne EXIF-Offset.
- **Schemaversion:** Das JSON behält Schemaversion `1` (nur optionale additive Felder in `timeline`).

## Hinweise für das Review

- **Verfassungsänderung (ADR 0011):** _Architektur/Layering_ 7 und _Security_ 2 erlauben eine konfigurierte Cache-/Zustandsdatei für Online-Dienste außerhalb von `web/`. Beide ADRs (0011 und 0012) sind in `.sdd/adr-lock.json` gesperrt.
- **SDD-Konfiguration:** `target/**` wurde in `sdd.config.yaml` zu `exclude` ergänzt.
- **Datenschutz:** `user`, `username`, `user_agent` und exakte Koordinaten erscheinen weder in `web/*.json` noch in der Cache-Datei.

## Verification

| Check | Status | Detail |
| :--- | :--- | :--- |
| `cargo fmt --all --check` | **PASS** | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** | ok |
| `cargo test --workspace` | **PASS** | ok (inkl. `config_test` AC-1–10 und `timezone_test` AC-11–16) |
| `cargo deny check` | **PASS** | advisories, bans, licenses, sources ok |
| `sdd gate pre-merge` | **PASS** | 0 error, 0 warn, 0 info |
