# flagged_thumbs

`flagged_thumbs` ist ein natives Kommandozeilenprogramm. Es liest ein Foto oder einen
Ordner und schreibt je Foto eine vollständige JSON-Datei in den Unterordner `web`
neben die Originale, mit `--no-redact` zusätzlich Thumbnails. Die Originale bleiben
dabei unverändert.

**Die Schwärzung gibt es noch nicht.** Ohne `--no-redact` entstehen nur JSON-Dateien,
keine Thumbnails. Mit `--no-redact` sind Gesichter und Kennzeichen in den Thumbnails
sichtbar.

## Bauen

Aus dem Quelltext mit `cargo build --release`. Nötig sind Rust ab der in `Cargo.toml`
festgelegten `rust-version` (aktuell 1.95) und ein C-Compiler für `ring`. Es gibt kein
Release und kein Paket auf crates.io.

## Verwenden

```sh
# Einzelnes Foto: erzeugt die JSON-Datei, keine Thumbnails
flagged_thumbs IMG_1.jpg

# Ordner rekursiv, Thumbnails mit ausdrücklich abgeschalteter Schwärzung
flagged_thumbs --no-redact --recursive fotos/

# Andere Thumbnail-Größen und Format
flagged_thumbs --no-redact --sizes 256 --format jpeg IMG_1.jpg
```

Entstehende Dateien für `IMG_1.jpg` (Beispiel mit `--sizes 128`):

```text
web/IMG_1.jpg.json       alle Angaben zu diesem Foto
web/IMG_1.jpg.128.avif   Thumbnail (nur mit --no-redact)
```

## Optionen

| Option | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `PHOTO_OR_FOLDER` | — | Foto-Datei oder Ordner zum Verarbeiten, Pflichtangabe |
| `--recursive` | aus | verarbeitet auch Fotos in Unterordnern; jeder Unterordner bekommt ein eigenes `web` |
| `--offline` | aus | schaltet jeden Netzzugriff ab |
| `--geocoder-url <URL>` | `https://nominatim.openstreetmap.org/reverse` | stellt den Online-Dienst um; nur `https`, ohne Zugangsdaten, Abfrageteil oder Fragment |
| `--no-redact` | aus | verzichtet ausdrücklich auf die Schwärzung und erzeugt Thumbnails |
| `--sizes <px,…>` | `128,512,1024` | Größen an der längsten Seite der Thumbnails; ein bis acht Werte von 16 bis 8192 |
| `--format <avif\|jpeg>` | `avif` | Format der Thumbnails |
| `--gps-decimals <0–6>` | `2` | Nachkommastellen der Koordinaten im JSON |
| `--timezone <Zone>` | keine | Zeitzone für Aufnahmezeiten ohne eigenen Versatz: IANA-Name, `UTC` oder Versatz wie `+02:00` |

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

## Datenschutz und Netz

- Die JSON-Dateien enthalten keine absoluten Pfade, keine Seriennummern von Kamera
  oder Objektiv und keine Koordinaten, die genauer sind als mit `--gps-decimals`
  eingestellt.
- Freie Texte wie Bildbeschreibungen bleiben im JSON und können Adressen enthalten.
- Land, Region, Kreis und Ort kommen zuerst aus eingebetteten Daten. Liegt dort kein
  Ort höchstens 25 km entfernt, fragt das Programm den Onlinedienst Nominatim über
  HTTPS an: mit auf zwei Stellen gerundeten Koordinaten, ohne Dateinamen oder andere
  Metadaten und höchstens eine Anfrage pro Sekunde.
- `--offline` schaltet jeden Netzzugriff ab.

## Datenquellen und Lizenz

- Eingebettete Ortsdaten: GeoNames (CC BY 4.0); Länder-, Kontinent- und
  Weltregionsnamen: Unicode CLDR
- Online-Ortsnamen: Nominatim, © OpenStreetMap contributors (ODbL)
- Das Programm steht unter der Apache-2.0-Lizenz, siehe [`LICENSE`](LICENSE).

Herkunft, Versionen und Lizenzen aller Daten nennt [`NOTICE`](NOTICE).

## Mehr

- [PRD — Kern](docs/prd/core-pipeline.md)
- [Tech Spec — Kern](docs/design/core-pipeline.md)
- Architekturentscheidungen: [ADR 0001](docs/adr/0001-image-codecs.md),
  [ADR 0002](docs/adr/0002-offline-geodata.md),
  [ADR 0003](docs/adr/0003-geocoding-service.md),
  [ADR 0004](docs/adr/0004-core-dependencies.md),
  [ADR 0005](docs/adr/0005-time-zone-crate.md)
- [AGENTS.md](AGENTS.md)
