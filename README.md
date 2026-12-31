# flagged_thumbs

`flagged_thumbs` ist ein natives Kommandozeilenprogramm in reinem Rust. Es liest ein
Foto oder einen Ordner und schreibt je Foto eine bereinigte JSON-Datei und Thumbnails
in den Unterordner `web` neben die Originale. In den Thumbnails sind erkannte Gesichter
und Kennzeichen standardmäßig weichgezeichnet (`blur`). Die Originale bleiben ohne
ausdrücklichen Opt-in (`--write-original` bzw. `[writeback].enabled = true`) unverändert.

**Die Erkennung findet nicht alles, zum Beispiel oft keine Gesichter von der Seite.
Bilder vor dem Veröffentlichen ansehen.**

## Architektur

![Architecture](docs/diagrams/architecture.svg)

Eine vollständige Architekturdokumentation nach arc42 (Bausteine, alle 12 Stufen, Laufzeit-, Verteilungs- und Sicherheits-Sicht, Qualitätsanforderungen und Übersicht aller 21 ADRs) liegt in [`docs/arc42.md`](docs/arc42.md); die einzelnen codebasierten D2- (TALA) und Structurizr-C4-Diagramme sind in [`docs/architecture/README.md`](docs/architecture/README.md) indexiert.

## Bauen und Releases

Aus dem Quelltext mit `cargo build --release --locked`. Nötig sind Rust ab der in
`Cargo.toml` festgelegten `rust-version` (aktuell 1.95) und ein C-Compiler für `ring`.
Vorgefertigte Release-Archive für macOS (ARM64) und Linux (x86_64) samt `SHA256SUMS.txt`
sowie CycloneDX-/SPDX-SBOMs werden über `.github/workflows/release.yml` und
`.github/workflows/release-sbom.yml` bei Git-Tags (`v*`) erzeugt. Es gibt kein Paket auf
crates.io.

## Verwenden

```sh
# Einzelnes Foto: JSON-Datei und Thumbnails mit geschwärzten Gesichtern und Kennzeichen
flagged_thumbs IMG_1.jpg

# Ordner rekursiv mit eigener TOML-Konfiguration
flagged_thumbs --config flagged_thumbs.toml --recursive fotos/

# Vollständig offline (kein Nominatim, kein Zeitzonendienst, kein Open-Meteo, kein VLM)
flagged_thumbs --offline fotos/

# Wetter zur Aufnahme erfragen; nur für nicht kommerzielle Nutzung
flagged_thumbs --weather fotos/

# Fehlende Bildbeschreibungen lokal per oMLX (macOS) oder Ollama erzeugen
flagged_thumbs --describe fotos/

# Ermittelte Metadaten (Adresse, Zeitzone, Flagge, Keywords, Beschreibung, Copyright, Wetter) verlustfrei ins Original schreiben
flagged_thumbs --write-original --copyright "© 2026 Beispiel" fotos/

# Bestehende Ziel-Tags beim Writeback gezielt überschreiben (z. B. nicht-englische photoshop:City/Country)
flagged_thumbs --write-original --write-overwrite fotos/

# Schreibfreier Trockenlauf mit Fortschrittsanzeige (ändert weder web/, cache.json noch Originale)
flagged_thumbs --dry-run --progress --write-original fotos/

# Inkrementeller Lauf: bereits aktuelle Fotos (web/<name>.json + Thumbnails) überspringen
flagged_thumbs --skip-existing --progress --recursive fotos/

# Thumbnails ohne Schwärzung: Gesichter und Kennzeichen bleiben sichtbar
flagged_thumbs --no-redact fotos/

# Andere Thumbnail-Größen und Format
flagged_thumbs --sizes 256 --format jpeg IMG_1.jpg
```

Entstehende Dateien für `IMG_1.jpg` (Beispiel mit `--sizes 128`):

```text
web/IMG_1.jpg.json       alle Angaben zu diesem Foto
web/IMG_1.jpg.128.avif   Thumbnail
```

## Optionen

| Option | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `PHOTO_OR_FOLDER` | — | Foto-Datei oder Ordner zum Verarbeiten, Pflichtangabe |
| `--config <FILE>` | optional `flagged_thumbs.toml` | TOML-Konfigurationsdatei für Online-Dienste, Cache, Modelle, Stufen, Writeback und VLM-Beschreibungen |
| `--recursive` | aus | verarbeitet auch Fotos in Unterordnern; jeder Unterordner bekommt ein eigenes `web` |
| `--offline` | aus | schaltet jeden Netzzugriff und das Schreiben der Cache-Datei ab |
| `--geocoder-url <URL>` | `https://nominatim.openstreetmap.org/reverse` | stellt den Online-Dienst um; nur `https`, ohne Zugangsdaten, Abfrageteil oder Fragment |
| `--no-redact` | aus | erzeugt Thumbnails ohne Schwärzung; Gesichter und Kennzeichen bleiben sichtbar |
| `--sizes <px,…>` | `128,512,1024` | Größen an der längsten Seite der Thumbnails; ein bis acht Werte von 16 bis 8192 |
| `--format <avif\|jpeg>` | `avif` | Format der Thumbnails |
| `--gps-decimals <0–6>` | `2` | Nachkommastellen der Koordinaten im JSON |
| `--timezone <Zone>` | keine | Zeitzone für Aufnahmezeiten ohne eigenen Versatz: IANA-Name, `UTC` oder Versatz wie `+02:00` |
| `--tag-model <FILE>` | `clip-vit-b32-vision-fp16.onnx` neben dem Programm | Ort der Modelldatei für die Schlagwörter |
| `--weather` | aus | fragt das Wetter zur Aufnahme bei Open-Meteo ab; nur für nicht kommerzielle Nutzung |
| `--write-original` | aus | Opt-in: schreibt Adressdaten, Zeitzone, Flagge, Keywords, Beschreibung, Copyright und Wetter verlustfrei ins Original (JPEG/PNG/WebP/HEIC/AVIF) |
| `--write-overwrite` | aus | überschreibt bestehende Ziel-Tags beim Original-Writeback (überschreibt `[writeback].overwrite = false`) |
| `--copyright <TEXT>` | leer | setzt den Copyright-Hinweis für JSON und Original-Writeback (EXIF, IPTC, XMP; überschreibt `[copyright].notice`) |
| `--describe` | aus | Opt-in: generiert fehlende Bildbeschreibungen per lokalem VLM (oMLX unter macOS, sonst Ollama) |
| `--dry-run` | aus | analysiert Fotos ohne Schreibzugriffe auf `web/`, `cache.json` oder Originale und meldet geplante Aktionen auf `stderr` |
| `--skip-existing` | aus | überspringt Fotos, deren `web/<name>.json` (`schema_version = 1`, `mtime >= Original`) und angeforderte Thumbnails bereits existieren |
| `--progress` | aus | gibt während der Verarbeitung `[done/total] <status> <dateiname>` auf `stderr` aus (`stdout` bleibt sauber) |

`--offline` hat Vorrang vor `--weather`, `[timezone]`, Nominatim und `--describe`.
Kommandozeilenoptionen überschreiben stets die entsprechenden Werte aus der
Konfigurationsdatei.

## Konfiguration (`flagged_thumbs.toml`)

Eine vollständige, dokumentierte Vorlage liegt in
[`flagged_thumbs.toml.example`](flagged_thumbs.toml.example). Ohne `--config` sucht
das Programm in folgender Reihenfolge nach einer Konfigurationsdatei:

1. `./flagged_thumbs.toml`
2. `$XDG_CONFIG_HOME/flagged_thumbs/config.toml` (falls gesetzt)
3. unter macOS `~/Library/Application Support/flagged_thumbs/config.toml`, sonst `~/.config/flagged_thumbs/config.toml` (Windows: `%APPDATA%\flagged_thumbs\config.toml`)

| Abschnitt | Zweck & wichtige Felder |
| :--- | :--- |
| `[nominatim]` | `url` (nur `https://`), `user_agent`, `user` (als `email`-Parameter), `daily_limit` (Vorgabe `500`), `delay_seconds` (Vorgabe `1.0`; für `nominatim.openstreetmap.org` mind. `1.0`), `fetch_local_names` (Vorgabe `false`, opt-in lokale Namen für nicht-englischsprachige Länder) |
| `[geocode_xyz]` | Optionaler HTTPS-Dienst für Adresse & IANA-Zeitzone in einem `moreinfo=1`-Aufruf (`enabled = false`, `url = "https://geocode.xyz"`, `api_key`, `daily_limit = 500`, `delay_seconds = 1.0`, `role = "fallback" \| "primary"`) |
| `[timezone]` | Optionaler HTTPS-Zeitzonendienst aus GPS-Koordinaten (`enabled`, `url` Vorgabe `https://secure.geonames.org/timezoneJSON`, `username`, `daily_limit = 1000`, `delay_seconds = 0.2`) |
| `[cache]` | Persistenter Cache & Tageszähler außerhalb von `web/` (`enabled`, `path` leer = Nutzer-Cache-Ordner, `query_decimals = 4` für Online-Abfragen, getrennt von `--gps-decimals`) |
| `[models]` | Optionale externe Modellpfade (`dir`, `tag_model`, `face_model`, `ocr_det_model`, `ocr_rec_model`, `ocr_rec_config`); SHA-256 wird geprüft, bei YuNet/PP-OCRv5 Fallback auf eingebettete Modelle |
| `[ai_tagging]` | CLIP-Schlagwörter (`enabled = true`, `min_confidence = 0.10`, `max_tags = 5`, Bereich `1..=20`) |
| `[weather]` | Wetterabfrage über Open-Meteo (`enabled = false`, `daily_limit = 2000`, `delay_seconds = 0.2`, persistent über `[cache]` gecacht; überschreibbar per `--weather`) |
| `[privacy_redact]` | Schwärzung (`enabled = true`, `style = "blur" \| "pixelate" \| "blackout"`, `block_size = 16`, `blur_sigma = 24.0`, `redact_faces = true`, `redact_plates = true`) |
| `[copyright]` | Standard-Copyright-Hinweis (`notice = ""`, überschreibbar per `--copyright`) |
| `[writeback]` | Opt-in-Writeback ins Original (`enabled = false`, `address`, `timezone`, `country_flag`, `keywords`, `description`, `copyright`, `weather`, `overwrite = false`) |
| `[description]` | Opt-in-Bildbeschreibung per lokalem VLM (`enabled = false`, `backend = "auto" \| "omlx" \| "ollama"`, `url`, `model`, `api_key`, `max_dimension = 1280`, `timeout_seconds = 120`) |

### Umgebungsvariablen

| Variable | Wirkung |
| :--- | :--- |
| `FLAGGED_THUMBS_TIMEZONE_USER` | überschreibt `[timezone].username` (z. B. GeoNames-Benutzername) |
| `FLAGGED_THUMBS_GEOCODE_XYZ_KEY` | überschreibt `[geocode_xyz].api_key` (optionaler Auth-Token für `geocode.xyz`) |
| `FLAGGED_THUMBS_DESCRIPTION_API_KEY` | überschreibt `[description].api_key` (optionaler Bearer-Token für den VLM-Server) |

## Schwärzung

Ohne `--no-redact` (und bei `[privacy_redact].enabled = true`) entstehen die Thumbnails
aus dem geschwärzten Bild: Die Fläche jedes erkannten Gesichts und jedes erkannten
Kennzeichens wird samt Rand unkenntlich gemacht — standardmäßig per
Gauß-Weichzeichnung (`blur`, `blur_sigma = 24.0`), über `[privacy_redact]` in
`flagged_thumbs.toml` umschaltbar auf Verpixelung (`pixelate`, Vorgabe `block_size = 16`)
oder vollständige Schwärzung (`blackout`). Gesichter (`redact_faces`) und Kennzeichen
(`redact_plates`) lassen sich auch getrennt steuern.

Scheitert die Erkennung an einem Foto, entsteht für dieses Foto kein Thumbnail. Eine
Meldung nennt das Foto und den Grund, die Zusammenfassung nennt die Zahl dieser
Fotos; der Exit-Code ändert sich nicht.

Die Erkennung findet nicht alles; was übersehen werden kann, steht in den
[Grenzen des PRD](docs/prd/privacy-redaction.md#grenzen). Auch zu viel wird
geschwärzt: Kurze Texte aus Buchstaben und Ziffern gelten als Kennzeichen, und
Tierköpfe oder Figuren können als Gesicht gelten. Weichzeichnen und Verpixeln sind
kein vollständiges Löschen: Grobe Farben und Umrisse bleiben erhalten (für maximale
Abdeckung `style = "blackout"` wählen).

## Schlagwörter

Jedes Foto bekommt standardmäßig höchstens fünf englische Schlagwörter zum Bildinhalt
(konfigurierbar über `[ai_tagging].max_tags` und `min_confidence`), mit
Wahrscheinlichkeit und absteigend sortiert. Die Begriffe stammen aus einer festen Liste
([`data/labels/labels.txt`](data/labels/labels.txt)) und enthalten nichts zu
persönlichen Merkmalen von Personen. Es sind Schätzungen und können falsch sein; OpenAI
rät in der Modellkarte vom produktiven Einsatz ab.

Das FP16-Modell ist rund 176 MB groß (sättigungsfrei auch auf x86_64-CPUs ohne
AVX-512 VNNI, [ADR 0016](docs/adr/0016-clip-fp16-model.md)) und gehört nicht zum
Programm. Das Skript [`tools/fetch-tag-model.sh`](tools/fetch-tag-model.sh) lädt es
von einer festen Quelle über HTTPS, prüft Größe und SHA-256 und legt es erst dann an
seinen Platz:

```sh
# nach target/release (Vorgabe)
tools/fetch-tag-model.sh

# oder in einen anderen Ordner (z. B. für [models].dir)
tools/fetch-tag-model.sh /pfad/zum/ordner
```

Ohne Modell läuft alles andere weiter; das Programm gibt je Lauf einen Hinweis aus und
nennt das Skript. Über `[ai_tagging].enabled = false` lässt sich das Laden vollständig
abschalten.

## Duplikate

Verglichen werden nur die Fotos eines Laufs, mit `--recursive` auch über
Unterordner hinweg; frühere Läufe zählen nicht. Das JSON nennt die Treffer als
`identical` (bytegleich) oder `similar` (fast gleich, etwa verkleinert, in
anderem Format oder nur per EXIF gedreht). Gelöscht, verschoben oder
übersprungen wird nichts.

Wer nur ein Foto neu verarbeitet, verliert in dessen JSON die Hinweise auf
Duplikate. Die Treffer nennen Pfade relativ zum übergebenen Ordner: Wer `web`
veröffentlicht, veröffentlicht diese Ordner- und Dateinamen mit.

## Zeitzone und Wetter

### Zeitzone
Liegt kein EXIF-/XMP-Versatz vor und wurde kein `--timezone` übergeben, kann
`[timezone].enabled = true` die IANA-Zeitzone über einen konfigurierbaren
HTTPS-Dienst (Vorgabe: GeoNames `https://secure.geonames.org/timezoneJSON`,
Benutzername über `[timezone].username` oder `FLAGGED_THUMBS_TIMEZONE_USER`) anhand
gerundeter GPS-Koordinaten abfragen. Der historische UTC-Versatz zum Aufnahmezeitpunkt
(inkl. Sommer-/Winterzeit) wird anschließend lokal über `jiff` berechnet und steht
auch der Wetterabfrage zur Verfügung.

### Wetter
Mit `--weather` (oder `[weather].enabled = true`) fragt das Programm das Wetter am Ort
und zur Stunde der Aufnahme bei Open-Meteo ab: Temperatur, Wetterlage mit Emoji,
Luftfeuchte und Niederschlag. Nötig sind eine Position, die Aufnahmezeit aus EXIF oder
XMP und eine bekannte Zeitzone (aus EXIF/XMP, `--timezone` oder `[timezone]`). Der
Zeitraum reicht vom 1. Januar 1940 bis zum Vortag. Die Werte sind für ein Gebiet von
mehreren Kilometern berechnet, keine Messung am Ort.

Der kostenlose Zugang ist nur für nicht kommerzielle Nutzung erlaubt; Webseiten
mit Werbung oder Abonnements zählen als kommerziell. Erlaubt sind weniger als
10 000 Anfragen am Tag. Mit aktivem `[cache]` speichert das Programm Tagesantworten
(auf zwei Nachkommastellen gerundet) sowie den UTC-Tageszähler (`[weather].daily_limit`,
Vorgabe `2000`) persistent in `cache.json` über Läufe und Ordner hinweg. Wer die Werte
anzeigt, nennt „Weather data by Open-Meteo.com“ mit Link; die Daten stehen unter
CC BY 4.0 ([Bedingungen](https://open-meteo.com/en/terms)).

## Bildbeschreibungen (`--describe`)

Enthält ein Foto bereits eine Beschreibung in EXIF (`ImageDescription`), IPTC
(`Caption-Abstract`) oder XMP (`dc:description`), wird diese bereinigt ins JSON
übernommen (`description.source = "metadata"`). Bestehende Beschreibungen werden nie
überschrieben und lösen keinen VLM-Aufruf aus.

Fehlt eine Beschreibung und ist `--describe` bzw. `[description].enabled = true` aktiv
(und `--offline` nicht gesetzt), sendet `flagged_thumbs` das auf höchstens
`max_dimension` px (Vorgabe `1280`) verkleinerte, aufrechte Arbeitsbild als
metadatenfreies JPEG per Base64 an einen lokalen Vision-Language-Model-Server:

- **`backend = "auto"` (Vorgabe):** wählt unter macOS **oMLX** (`http://127.0.0.1:8000`,
  `/v1/models` + `/v1/chat/completions`) und auf allen anderen Plattformen **Ollama**
  (`http://127.0.0.1:11434`, `/api/tags` + `/api/generate`).
- **Modellwahl:** Über `[description].model` fest konfigurierbar (z. B.
  `Qwen3.5-9B-4bit` für oMLX oder `qwen2.5vl:7b` für Ollama); bleibt das Feld leer,
  wird einmal pro Lauf automatisch ein geeignetes Vision-Modell ermittelt.
- **Sicherheit:** `http://` ist ausschließlich für Loopback (`127.0.0.1`, `localhost`,
  `[::1]`) zulässig; für entfernte Server wird `https://` erzwungen. Server- oder
  Antwortfehler lassen kein Foto fehlschlagen (`description.status = "undetermined"`
  mit Warnung).

## Metadaten-Writeback (`--write-original`)

Ohne ausdrücklichen Opt-in bleiben Originaldateien bytegleich unverändert. Mit
`--write-original` oder `[writeback].enabled = true` schreibt `flagged_thumbs`
ermittelte Metadaten verlustfrei (ohne Bild-Rekodierung) und atomar in reinem Rust ins
Original zurück:

- **Unterstützte Formate:** JPEG (APP1 EXIF `Copyright` + APP1 XMP + APP13 IPTC), PNG
  (`eXIf` + `iTXt` XMP), WebP (RIFF `EXIF` + `XMP ` + `VP8X`) sowie HEIF/HEIC und AVIF
  (ISOBMFF `mime` `application/rdf+xml` XMP + `Exif`-Item). Andere Formate (TIFF, BMP)
  bleiben unverändert und erhalten eine nicht-fatale Warnung.
- **Schreibbare Kategorien (einzeln schaltbar unter `[writeback]`):**
  - `address`: Land, Region, Ort (englisch und lokal) sowie zusammengesetzte Adressen
    (`Xmp.dc.AddressEnglish`, `Xmp.dc.AddressLocal`)
  - `timezone`: bekannte IANA-Zeitzone nach `Xmp.photoshop.Timezone`
  - `country_flag`: Kontinent, Ländercodes (`Xmp.photoshop.Cca2`, `Xmp.photoshop.Cca3`),
    Hauptstadt (`Xmp.photoshop.Capital`) und Flaggen-Emoji
  - `keywords`: Schlagwörter aus `ai-tagging` (`dc:subject` und bei JPEG IPTC `Keywords`)
  - `description`: Bildbeschreibung (VLM oder EXIF/IPTC) nach `Xmp.dc.description` und
    bei JPEG IPTC `Caption-Abstract`, sodass ein Folgelauf sie direkt aus den Metadaten liest
  - `copyright`: Copyright-Hinweis nach EXIF `Copyright` (`0x8298`), JPEG IPTC
    `CopyrightNotice` (`2:116`) sowie XMP `dc:rights` und `plus:CopyrightOwner`
  - `weather`: ermittelte Wetterdaten (`--weather` / `[weather].enabled = true`) im
    eigenen XMP-Namespace `Xmp.weather.*` (`Hour`, `TemperatureC`, `Condition`,
    `WmoCode`, `Emoji`, `HumidityPercent`, `PrecipitationMm`, `Source`, `Attribution`,
    `License`)
- **Schutz bestehender Tags:** XMP-Merging arbeitet streng namespace-genau. Mit
  `overwrite = false` (Vorgabe) bleiben vorhandene Tags erhalten und Keywords werden
  dedupliziert ergänzt; `overwrite = true` (oder `--write-overwrite`) ersetzt bestehende
  Ziel-Tags (z. B. nicht-englische `Xmp.photoshop.City/State/Country` und Copyright),
  ohne fremde Namespaces anzutasten. Symlinks werden abgewiesen, Dateiberechtigungen
  bleiben erhalten.

## Exit-Codes

| Code | Bedeutung |
| :--- | :--- |
| `0` | kein Foto ist fehlgeschlagen |
| `1` | mindestens ein Foto ist fehlgeschlagen |
| `2` | ungültiger Aufruf, fehlerhafte Konfiguration oder nicht lesbare Eingabe |

## Formate

JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF und AVIF werden am Inhalt erkannt, nicht an der
Dateiendung. Andere Dateien in einem Ordner werden übergangen; GIF, RAW-Formate und
Videos werden nicht verarbeitet. Metadaten liest das Programm aus EXIF, bei JPEG
zusätzlich aus IPTC und XMP, sowie XMP aus PNG, WebP, HEIF/HEIC und AVIF.

## JSON

Alle JSON-Dateien nutzen Schemaversion `1` (`schema_version: 1`) und nennen neben den
Metadaten auch:

- `copyright`: bereinigter Copyright-Hinweis aus `--copyright` (`source: "cli"`),
  `[copyright].notice` (`source: "config"`) oder EXIF/IPTC/XMP (`source: "metadata"`);
  `copyright.status` ist `found` oder `none`.
- `description`: vorhandene Bildbeschreibung aus EXIF/IPTC/XMP (`source: "metadata"`)
  oder – bei `--describe` bzw. `[description].enabled = true` – lokal per oMLX
  (`source: "omlx"`) bzw. Ollama (`source: "ollama"`) generierte Beschreibung mit
  Modellnamen; `description.status` ist `found`, `none` oder `undetermined`.
- `country`: Ländercode (`code`, `cca3`), Name, Flaggen-Emoji, Kontinent, Weltregion,
  Hauptstadt (`capital`), Währungscode (`currency_code`) und Sprachen (`languages`)
  vollständig offline aus Unicode CLDR 49.1 und GeoNames `countryInfo.txt`.
- `location.place`: neben `country`/`region`/`city` und `local_*` nun auch die
  zusammengesetzten Adressen `address_english` und `address_local`.
- `text`: die im Bild mit ausreichender Sicherheit erkannten Texte, bereinigt wie die
  Metadaten; Texte, die als Kennzeichen gelten, fehlen.
- `faces` und `plates`: nur die Anzahl der Gesichter und Kennzeichen, keine
  Positionen und keine Kennzeichentexte.
- `redaction.status`: `applied` (etwas geschwärzt), `not_needed` (geprüft, nichts
  gefunden), `disabled` (`--no-redact` oder `[privacy_redact].enabled = false`),
  `unavailable` (Erkennung gescheitert, für dieses Foto kein Thumbnail).
- `tags`: höchstens `max_tags` (Vorgabe fünf) Schlagwörter zum Bildinhalt mit
  Wahrscheinlichkeit; `tags.status` ist `found`, `none` (kein Begriff sicher genug)
  oder `undetermined` (Modell fehlt, abgeschaltet oder Fehler).
- `duplicates`: Treffer auf identische oder ähnliche Fotos desselben Laufs mit
  Pfad relativ zum übergebenen Ordner; `duplicates.status` ist `found`, `none`
  oder `undetermined`.
- `weather`: Temperatur, Wetterlage, Emoji, Luftfeuchte und Niederschlag der
  Aufnahmestunde; `weather.status` ist `found`, `undetermined` oder `disabled`
  (ohne `--weather`/`[weather].enabled` oder mit `--offline`).

## Datenschutz und Netz

- Die JSON-Dateien enthalten keine absoluten Pfade, keine Seriennummern von Kamera
  oder Objektiv, keine API-Keys/Zugangsdaten und keine Koordinaten, die genauer sind
  als mit `--gps-decimals` eingestellt.
- Freie Texte wie Bildbeschreibungen bleiben im JSON und können Adressen enthalten.
- Die Erkennung von Gesichtern, Texten und Kennzeichen läuft vollständig auf dem
  eigenen Rechner; die Modelle sind in das Programm eingebettet (optional durch
  SHA-256-geprüfte Dateien unter `[models]` ersetzbar). Sie braucht kein Netz.
- Schlagwörter und Duplikatvergleich laufen vollständig auf dem eigenen Rechner;
  die Schlagwörter brauchen dafür die FP16-Modelldatei aus dem Skript (siehe Abschnitt
  „Schlagwörter“).
- Kennzeichentexte und -positionen stehen nicht im JSON. Erkannte Texte aus dem Bild,
  etwa Namensschilder oder Straßenschilder, stehen im JSON.
- Metadaten wie Bildbeschreibungen werden nicht nach Kennzeichen durchsucht.
- Land, Region, Kreis und Ort kommen zuerst aus eingebetteten Daten. Liegt dort kein
  Ort höchstens 25 km entfernt, fragt das Programm den Onlinedienst Nominatim über
  HTTPS an: mit gerundeten Koordinaten (Vorgabe: 4 Nachkommastellen per
  `[cache].query_decimals`, getrennt von `--gps-decimals` in `web/`), ohne Dateinamen
  oder andere Metadaten und gedrosselt nach `[nominatim].delay_seconds` (mindestens
  1 Sekunde für `nominatim.openstreetmap.org`) sowie `[nominatim].daily_limit`. Mit
  `[nominatim].fetch_local_names = true` werden für nicht-englischsprachige Länder
  zusätzlich lokale Ortsnamen in der Primärsprache nachgeladen (englischsprachige Länder
  werden ohne Zusatzanfrage befüllt).
- Optional kann `[geocode_xyz].enabled = true` als HTTPS-Fallback oder Primär-Online-Dienst
  (stets nach `places.bin`) zugeschaltet werden: ein `moreinfo=1`-Aufruf liefert Adresse
  (`UK` → `GB`) und IANA-Zeitzone zusammen und cacht beides in `cache.json`; der API-Key
  (`FLAGGED_THUMBS_GEOCODE_XYZ_KEY`) erscheint nie in `web/*.json`, `cache.json` oder
  Warnungen.
- Nur bei `[timezone].enabled = true` gehen gerundete Koordinaten über HTTPS an den
  konfigurierten Zeitzonendienst (Vorgabe: GeoNames `secure.geonames.org/timezoneJSON`);
  der Benutzername erscheint nie in `web/*.json` oder der Cache-Datei.
- Nur mit `--weather` (oder `[weather].enabled = true`) gehen auf zwei Stellen
  gerundete Position und Aufnahmetag (in UTC) an Open-Meteo; der Dienst sieht auch
  die IP-Adresse und bewahrt Protokolle bis zu 90 Tage auf.
- Nur mit `--describe` (oder `[description].enabled = true`) wird das verkleinerte
  Arbeitsbild ohne Metadaten und ohne Dateinamen an den konfigurierten VLM-Server
  gesendet (`http://` nur auf Loopback, sonst zwingend `https://`).
- `--offline` schaltet jeden Netzzugriff (inkl. Loopback-VLM) und das Schreiben der
  Cache-Datei ab.

## Zeit und Speicher

Messwerte auf einem Mac mit 18 Kernen, mit Schlagwörtern und ohne Netz; keine
Zusage für andere Rechner oder Fotos:

- 16 Fotos mit 12 Megapixeln: 9,7 Sekunden
- 8 Fotos mit 48 Megapixeln: 11,8 Sekunden
- einzelnes Foto mit 48 Megapixeln: 3,8 Sekunden
- Speicherspitze: 2,4 GB bei mehreren Fotos, 0,9 GB bei diesem einzelnen Foto

## Datenquellen und Lizenz

- Eingebettete Ortsdaten: GeoNames (CC BY 4.0); Länder-, Kontinent- und
  Weltregionsnamen: Unicode CLDR
- Online-Ortsnamen: Nominatim, © OpenStreetMap contributors (ODbL); optional
  `geocode.xyz` (`[geocode_xyz].enabled = true`, Adresse + IANA-Zeitzone)
- Online-Zeitzonen (optional): GeoNames (CC BY 4.0), nur bei `[timezone].enabled = true`
- Eingebettete Modelle für die Erkennung: YuNet (MIT) und PP-OCRv5 mobile
  (Apache-2.0), siehe [`data/models/SOURCES.md`](data/models/SOURCES.md)
- Schlagwörter: Begriffsvektoren, berechnet mit OpenAI CLIP ViT-B/32 (MIT); das
  FP16-Bildmodell selbst ist nicht enthalten, nur die Vektoren, siehe
  [`data/labels/SOURCES.md`](data/labels/SOURCES.md)
- Online-Wetter: Open-Meteo (CC BY 4.0), nur mit `--weather` / `[weather].enabled = true`
- Das Programm steht unter der Apache-2.0-Lizenz, siehe [`LICENSE`](LICENSE).

Herkunft, Versionen und Lizenzen aller Daten nennt [`NOTICE`](NOTICE).

## Mehr

- [Architekturdokumentation nach arc42 (`docs/arc42.md`)](docs/arc42.md)
- [Architekturdiagramme — D2 (TALA) & Structurizr C4 (`docs/architecture/README.md`)](docs/architecture/README.md)
- [Beispielkonfiguration (`flagged_thumbs.toml.example`)](flagged_thumbs.toml.example)
- [Verfassung (`constitution.md`)](constitution.md)
- [PRD — Kern](docs/prd/core-pipeline.md) | [Tech Spec — Kern](docs/design/core-pipeline.md)
- [PRD — Schwärzung](docs/prd/privacy-redaction.md) | [Tech Spec — Schwärzung](docs/design/privacy-redaction.md)
- [PRD — Schlagwörter, Duplikate und Wetter](docs/prd/photo-insights.md) | [Tech Spec — Schlagwörter, Duplikate und Wetter](docs/design/photo-insights.md)
- [PRD — Online-Dienste, Cache und GPS-Zeitzone](docs/prd/online-services.md) | [Tech Spec — Online-Dienste, Cache und GPS-Zeitzone](docs/design/online-services.md)
- [PRD — Konfigurierbare Modelle, Schlagwörter, Wetter und Schwärzung](docs/prd/pipeline-config.md) | [Tech Spec — Konfigurierbare Modelle, Schlagwörter, Wetter und Schwärzung](docs/design/pipeline-config.md)
- [PRD — Verlustfreies Opt-in-Zurückschreiben von Metadaten ins Original](docs/prd/metadata-writeback.md) | [Tech Spec — Verlustfreies Opt-in-Zurückschreiben von Metadaten ins Original](docs/design/metadata-writeback.md)
- [PRD — Generierung fehlender Bildbeschreibungen per oMLX und Ollama](docs/prd/photo-description.md) | [Tech Spec — Generierung fehlender Bildbeschreibungen per oMLX und Ollama](docs/design/photo-description.md)
- [PRD — Sättigungsfreies CLIP-FP16-Modell](docs/prd/clip-fp16-model.md)
- [PRD — Metadaten-Vervollständigung und Writeback-Korrekturen](docs/prd/metadata-writeback-extensions.md) | [Tech Spec — Metadaten-Vervollständigung und Writeback-Korrekturen](docs/design/metadata-writeback-extensions.md)
- [PRD — Erweiterte Offline-Länderdaten](docs/prd/country-details-offline.md) | [Tech Spec — Erweiterte Offline-Länderdaten](docs/design/country-details-offline.md)
- [PRD — XMP-Lesen und Writeback für HEIF/HEIC](docs/prd/heif-xmp-writeback.md) | [Tech Spec — XMP-Lesen und Writeback für HEIF/HEIC](docs/design/heif-xmp-writeback.md)
- [PRD — AVIF-Writeback, persistenter Open-Meteo-Cache und CLI-UX](docs/prd/avif-cache-cli-ux.md) | [Tech Spec — AVIF-Writeback, persistenter Open-Meteo-Cache und CLI-UX](docs/design/avif-cache-cli-ux.md)
- [PRD — Optionaler `geocode.xyz`-Dienst und lokale Ortsnamen bei Nominatim](docs/prd/geocode-xyz-and-local-places.md) | [Tech Spec — Optionaler `geocode.xyz`-Dienst und lokale Ortsnamen bei Nominatim](docs/design/geocode-xyz-and-local-places.md)
- Architekturentscheidungen: [ADR 0001](docs/adr/0001-image-codecs.md),
  [ADR 0002](docs/adr/0002-offline-geodata.md),
  [ADR 0003](docs/adr/0003-geocoding-service.md),
  [ADR 0004](docs/adr/0004-core-dependencies.md),
  [ADR 0005](docs/adr/0005-time-zone-crate.md),
  [ADR 0006](docs/adr/0006-inference-runtime.md),
  [ADR 0007](docs/adr/0007-detection-models.md),
  [ADR 0008](docs/adr/0008-tagging-model.md),
  [ADR 0009](docs/adr/0009-weather-service.md),
  [ADR 0010](docs/adr/0010-sha256-crate.md),
  [ADR 0011](docs/adr/0011-config-and-state-storage.md),
  [ADR 0012](docs/adr/0012-geocoding-and-timezone-services.md),
  [ADR 0013](docs/adr/0013-pipeline-stage-configuration.md),
  [ADR 0014](docs/adr/0014-original-metadata-writeback.md),
  [ADR 0015](docs/adr/0015-local-vlm-photo-description.md),
  [ADR 0016](docs/adr/0016-clip-fp16-model.md),
  [ADR 0017](docs/adr/0017-metadata-writeback-extensions.md),
  [ADR 0018](docs/adr/0018-country-details-offline.md),
  [ADR 0019](docs/adr/0019-heif-xmp-writeback.md),
  [ADR 0020](docs/adr/0020-avif-weather-cache-cli-ux.md),
  [ADR 0021](docs/adr/0021-geocode-xyz-and-local-places.md)
- [AGENTS.md](AGENTS.md)
