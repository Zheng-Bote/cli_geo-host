# flagged_thumbs

`flagged_thumbs` ist ein natives Kommandozeilenprogramm. Es liest ein Foto oder einen
Ordner und schreibt je Foto eine vollständige JSON-Datei und Thumbnails in den
Unterordner `web` neben die Originale. In den Thumbnails sind erkannte Gesichter und
Kennzeichen grob verpixelt. Die Originale bleiben unverändert.

**Die Erkennung findet nicht alles, zum Beispiel oft keine Gesichter von der Seite.
Bilder vor dem Veröffentlichen ansehen.**

## Bauen

Aus dem Quelltext mit `cargo build --release`. Nötig sind Rust ab der in `Cargo.toml`
festgelegten `rust-version` (aktuell 1.95) und ein C-Compiler für `ring`. Es gibt kein
Release und kein Paket auf crates.io.

## Verwenden

```sh
# Einzelnes Foto: JSON-Datei und Thumbnails mit verpixelten Gesichtern und Kennzeichen
flagged_thumbs IMG_1.jpg

# Ordner rekursiv
flagged_thumbs --recursive fotos/

# Wetter zur Aufnahme erfragen; nur für nicht kommerzielle Nutzung
flagged_thumbs --weather fotos/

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
| `--config <FILE>` | optional `flagged_thumbs.toml` | TOML-Konfigurationsdatei für Online-Dienste, Cache, Limits und Zeitzonendienst |
| `--recursive` | aus | verarbeitet auch Fotos in Unterordnern; jeder Unterordner bekommt ein eigenes `web` |
| `--offline` | aus | schaltet jeden Netzzugriff ab |
| `--geocoder-url <URL>` | `https://nominatim.openstreetmap.org/reverse` | stellt den Online-Dienst um; nur `https`, ohne Zugangsdaten, Abfrageteil oder Fragment |
| `--no-redact` | aus | erzeugt Thumbnails ohne Schwärzung; Gesichter und Kennzeichen bleiben sichtbar |
| `--sizes <px,…>` | `128,512,1024` | Größen an der längsten Seite der Thumbnails; ein bis acht Werte von 16 bis 8192 |
| `--format <avif\|jpeg>` | `avif` | Format der Thumbnails |
| `--gps-decimals <0–6>` | `2` | Nachkommastellen der Koordinaten im JSON |
| `--timezone <Zone>` | keine | Zeitzone für Aufnahmezeiten ohne eigenen Versatz: IANA-Name, `UTC` oder Versatz wie `+02:00` |
| `--tag-model <FILE>` | `clip-vit-b32-vision-fp16.onnx` neben dem Programm | Ort der Modelldatei für die Schlagwörter |
| `--weather` | aus | fragt das Wetter zur Aufnahme bei Open-Meteo ab; nur für nicht kommerzielle Nutzung |
| `--write-original` | aus | Opt-in: schreibt Adressdaten, Zeitzone, Flagge, Keywords und generierte Beschreibung verlustfrei ins Original (JPEG/PNG/WebP) |
| `--describe` | aus | Opt-in: generiert fehlende Bildbeschreibungen per lokalem VLM (oMLX unter macOS, sonst Ollama) |

`--offline` hat Vorrang vor `--weather` und `--describe`.

## Schwärzung

Ohne `--no-redact` entstehen die Thumbnails aus dem geschwärzten Bild: Die Fläche
jedes erkannten Gesichts und jedes erkannten Kennzeichens wird samt Rand unkenntlich
gemacht — standardmäßig per Gauß-Weichzeichnung (`blur`, `blur_sigma = 24.0`), über
`[privacy_redact]` in `flagged_thumbs.toml` umschaltbar auf Verpixelung (`pixelate`,
Vorgabe `block_size = 16`) oder vollständige Schwärzung (`blackout`).

Scheitert die Erkennung an einem Foto, entsteht für dieses Foto kein Thumbnail. Eine
Meldung nennt das Foto und den Grund, die Zusammenfassung nennt die Zahl dieser
Fotos; der Exit-Code ändert sich nicht.

Die Erkennung findet nicht alles; was übersehen werden kann, steht in den
[Grenzen des PRD](docs/prd/privacy-redaction.md#grenzen). Auch zu viel wird
verpixelt: Kurze Texte aus Buchstaben und Ziffern gelten als Kennzeichen, und
Tierköpfe oder Figuren können als Gesicht gelten. Und Verpixeln ist kein Löschen:
Grobe Farben bleiben erhalten.

## Schlagwörter

Jedes Foto bekommt höchstens fünf englische Schlagwörter zum Bildinhalt, mit
Wahrscheinlichkeit und absteigend sortiert. Die Begriffe stammen aus einer
festen Liste ([`data/labels/labels.txt`](data/labels/labels.txt)) und enthalten
nichts zu persönlichen Merkmalen von Personen. Es sind Schätzungen und können
falsch sein; OpenAI rät in der Modellkarte vom produktiven Einsatz ab.

Das Modell ist rund 176 MB groß und gehört nicht zum Programm. Das Skript
[`tools/fetch-tag-model.sh`](tools/fetch-tag-model.sh) lädt es von einer festen
Quelle über HTTPS, prüft die Prüfsumme und legt es erst dann an seinen Platz:

```sh
# nach target/release (Vorgabe)
tools/fetch-tag-model.sh

# oder in einen anderen Ordner
tools/fetch-tag-model.sh /pfad/zum/ordner
```

Ohne Modell läuft alles andere weiter; das Programm gibt je Lauf einen Hinweis
aus und nennt das Skript.

## Duplikate

Verglichen werden nur die Fotos eines Laufs, mit `--recursive` auch über
Unterordner hinweg; frühere Läufe zählen nicht. Das JSON nennt die Treffer als
`identical` (bytegleich) oder `similar` (fast gleich, etwa verkleinert, in
anderem Format oder nur per EXIF gedreht). Gelöscht, verschoben oder
übersprungen wird nichts.

Wer nur ein Foto neu verarbeitet, verliert in dessen JSON die Hinweise auf
Duplikate. Die Treffer nennen Pfade relativ zum übergebenen Ordner: Wer `web`
veröffentlicht, veröffentlicht diese Ordner- und Dateinamen mit.

## Wetter

Mit `--weather` fragt das Programm das Wetter am Ort und zur Stunde der
Aufnahme bei Open-Meteo ab: Temperatur, Wetterlage mit Emoji, Luftfeuchte und
Niederschlag. Nötig sind eine Position, die Aufnahmezeit aus EXIF oder XMP und
eine bekannte Zeitzone; ohne letztere hilft nur `--timezone`. Der Zeitraum
reicht vom 1. Januar 1940 bis zum Vortag. Die Werte sind für ein Gebiet von
mehreren Kilometern berechnet, keine Messung am Ort.

Der kostenlose Zugang ist nur für nicht kommerzielle Nutzung erlaubt; Webseiten
mit Werbung oder Abonnements zählen als kommerziell. Erlaubt sind weniger als
10 000 Anfragen am Tag. Das Programm fragt höchstens 2000-mal je Lauf an und
zählt nicht über Läufe hinweg. Wer die Werte anzeigt, nennt „Weather data by
Open-Meteo.com“ mit Link; die Daten stehen unter CC BY 4.0
([Bedingungen](https://open-meteo.com/en/terms)).

## Exit-Codes

| Code | Bedeutung |
| :--- | :--- |
| `0` | kein Foto ist fehlgeschlagen |
| `1` | mindestens ein Foto ist fehlgeschlagen |
| `2` | ungültiger Aufruf oder nicht lesbare Eingabe |

## Formate

JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF und AVIF werden am Inhalt erkannt, nicht an der
Dateiendung. Andere Dateien in einem Ordner werden übergangen; GIF, RAW-Formate und
Videos werden nicht verarbeitet. Metadaten liest das Programm aus EXIF, bei JPEG
zusätzlich aus IPTC und XMP.

## JSON

Die JSON-Datei nennt neben den Metadaten auch:

- `text`: die im Bild mit ausreichender Sicherheit erkannten Texte, bereinigt wie die
  Metadaten; Texte, die als Kennzeichen gelten, fehlen.
- `faces` und `plates`: nur die Anzahl der Gesichter und Kennzeichen, keine
  Positionen und keine Kennzeichentexte.
- `redaction.status`: `applied` (etwas geschwärzt), `not_needed` (geprüft, nichts
  gefunden), `disabled` (`--no-redact`), `unavailable` (Erkennung gescheitert, für
  dieses Foto kein Thumbnail).
- `tags`: höchstens fünf Schlagwörter zum Bildinhalt mit Wahrscheinlichkeit;
  `tags.status` ist `found`, `none` (kein Begriff sicher genug) oder
  `undetermined` (Modell fehlt oder Fehler).
- `duplicates`: Treffer auf identische oder ähnliche Fotos desselben Laufs mit
  Pfad relativ zum übergebenen Ordner; `duplicates.status` ist `found`, `none`
  oder `undetermined`.
- `weather`: Temperatur, Wetterlage, Emoji, Luftfeuchte und Niederschlag der
  Aufnahmestunde; `weather.status` ist `found`, `undetermined` oder `disabled`
  (ohne `--weather` oder mit `--offline`).
- `description`: vorhandene Bildbeschreibung aus EXIF/IPTC/XMP (`source: "metadata"`)
  oder – bei `--describe` bzw. `[description].enabled = true` – lokal per oMLX
  (`source: "omlx"`) bzw. Ollama (`source: "ollama"`) generierte Beschreibung mit
  Modellnamen; `description.status` ist `found`, `none` oder `undetermined`.

## Datenschutz und Netz

- Die JSON-Dateien enthalten keine absoluten Pfade, keine Seriennummern von Kamera
  oder Objektiv und keine Koordinaten, die genauer sind als mit `--gps-decimals`
  eingestellt.
- Freie Texte wie Bildbeschreibungen bleiben im JSON und können Adressen enthalten.
- Die Erkennung von Gesichtern, Texten und Kennzeichen läuft vollständig auf dem
  eigenen Rechner; die Modelle sind in das Programm eingebettet. Sie braucht weder
  Netz noch zusätzliche Dateien.
- Schlagwörter und Duplikatvergleich laufen vollständig auf dem eigenen Rechner;
  die Schlagwörter brauchen dafür die Modelldatei aus dem Skript (siehe Abschnitt
  „Schlagwörter“).
- Kennzeichentexte und -positionen stehen nicht im JSON. Erkannte Texte aus dem Bild,
  etwa Namensschilder oder Straßenschilder, stehen im JSON.
- Metadaten wie Bildbeschreibungen werden nicht nach Kennzeichen durchsucht.
- Land, Region, Kreis und Ort kommen zuerst aus eingebetteten Daten. Liegt dort kein
  Ort höchstens 25 km entfernt, fragt das Programm den Onlinedienst Nominatim über
  HTTPS an: mit gerundeten Koordinaten (Vorgabe: 4 Nachkommastellen per
  `[cache].query_decimals`, getrennt von `--gps-decimals` in `web/`), ohne Dateinamen
  oder andere Metadaten und gedrosselt nach `[nominatim].delay_seconds` (mindestens
  1 Sekunde für `nominatim.openstreetmap.org`) sowie `[nominatim].daily_limit`.
- Über eine optionale TOML-Konfigurationsdatei (Vorlage:
  [`flagged_thumbs.toml.example`](flagged_thumbs.toml.example)) lassen sich
  Dienst-URLs, `User-Agent`, Nominatim-Kontakt (`user`), Pausen, Tageslimits,
  eine persistente Cache-/Zustandsdatei außerhalb von `web/` sowie ein
  HTTPS-Zeitzonendienst (Vorgabe: GeoNames `https://secure.geonames.org/timezoneJSON`,
  Username per Config oder `FLAGGED_THUMBS_TIMEZONE_USER`) konfigurieren.
- Nur mit `--weather` gehen auf zwei Stellen gerundete Position und Aufnahmetag
  (in UTC) an Open-Meteo; der Dienst sieht auch die IP-Adresse und bewahrt
  Protokolle bis zu 90 Tage auf.
- `--offline` schaltet jeden Netzzugriff und das Schreiben der Cache-Datei ab.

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
- Online-Ortsnamen: Nominatim, © OpenStreetMap contributors (ODbL)
- Eingebettete Modelle für die Erkennung: YuNet (MIT) und PP-OCRv5 mobile
  (Apache-2.0), siehe [`data/models/SOURCES.md`](data/models/SOURCES.md)
- Schlagwörter: Begriffsvektoren, berechnet mit OpenAI CLIP ViT-B/32 (MIT); das
  Modell selbst ist nicht enthalten, nur die Vektoren, siehe
  [`data/labels/SOURCES.md`](data/labels/SOURCES.md)
- Online-Wetter: Open-Meteo (CC BY 4.0), nur mit `--weather`
- Das Programm steht unter der Apache-2.0-Lizenz, siehe [`LICENSE`](LICENSE).

Herkunft, Versionen und Lizenzen aller Daten nennt [`NOTICE`](NOTICE).

## Mehr

- [PRD — Kern](docs/prd/core-pipeline.md)
- [Tech Spec — Kern](docs/design/core-pipeline.md)
- [PRD — Schwärzung](docs/prd/privacy-redaction.md)
- [Tech Spec — Schwärzung](docs/design/privacy-redaction.md)
- [PRD — Schlagwörter, Duplikate und Wetter](docs/prd/photo-insights.md)
- [Tech Spec — Schlagwörter, Duplikate und Wetter](docs/design/photo-insights.md)
- [PRD — Online-Dienste, Cache und GPS-Zeitzone](docs/prd/online-services.md)
- [Tech Spec — Online-Dienste, Cache und GPS-Zeitzone](docs/design/online-services.md)
- [PRD — Konfigurierbare Modelle, Schlagwörter, Wetter und Schwärzung](docs/prd/pipeline-config.md)
- [Tech Spec — Konfigurierbare Modelle, Schlagwörter, Wetter und Schwärzung](docs/design/pipeline-config.md)
- [PRD — Verlustfreies Opt-in-Zurückschreiben von Metadaten ins Original](docs/prd/metadata-writeback.md)
- [Tech Spec — Verlustfreies Opt-in-Zurückschreiben von Metadaten ins Original](docs/design/metadata-writeback.md)
- [PRD — Generierung fehlender Bildbeschreibungen per oMLX und Ollama](docs/prd/photo-description.md)
- [Tech Spec — Generierung fehlender Bildbeschreibungen per oMLX und Ollama](docs/design/photo-description.md)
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
  [ADR 0016](docs/adr/0016-clip-fp16-model.md)
- [AGENTS.md](AGENTS.md)
