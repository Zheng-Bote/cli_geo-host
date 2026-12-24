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
| `--recursive` | aus | verarbeitet auch Fotos in Unterordnern; jeder Unterordner bekommt ein eigenes `web` |
| `--offline` | aus | schaltet jeden Netzzugriff ab |
| `--geocoder-url <URL>` | `https://nominatim.openstreetmap.org/reverse` | stellt den Online-Dienst um; nur `https`, ohne Zugangsdaten, Abfrageteil oder Fragment |
| `--no-redact` | aus | erzeugt Thumbnails ohne Schwärzung; Gesichter und Kennzeichen bleiben sichtbar |
| `--sizes <px,…>` | `128,512,1024` | Größen an der längsten Seite der Thumbnails; ein bis acht Werte von 16 bis 8192 |
| `--format <avif\|jpeg>` | `avif` | Format der Thumbnails |
| `--gps-decimals <0–6>` | `2` | Nachkommastellen der Koordinaten im JSON |
| `--timezone <Zone>` | keine | Zeitzone für Aufnahmezeiten ohne eigenen Versatz: IANA-Name, `UTC` oder Versatz wie `+02:00` |

## Schwärzung

Ohne `--no-redact` entstehen die Thumbnails aus dem geschwärzten Bild: Die Fläche
jedes erkannten Gesichts und jedes erkannten Kennzeichens wird samt Rand verpixelt.
An der kürzeren Seite besteht ein Gesicht aus höchstens 6 Blöcken, ein Kennzeichen
aus höchstens 2.

Scheitert die Erkennung an einem Foto, entsteht für dieses Foto kein Thumbnail. Eine
Meldung nennt das Foto und den Grund, die Zusammenfassung nennt die Zahl dieser
Fotos; der Exit-Code ändert sich nicht.

Die Erkennung findet nicht alles; was übersehen werden kann, steht in den
[Grenzen des PRD](docs/prd/privacy-redaction.md#grenzen). Auch zu viel wird
verpixelt: Kurze Texte aus Buchstaben und Ziffern gelten als Kennzeichen, und
Tierköpfe oder Figuren können als Gesicht gelten. Und Verpixeln ist kein Löschen:
Grobe Farben bleiben erhalten.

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

## Datenschutz und Netz

- Die JSON-Dateien enthalten keine absoluten Pfade, keine Seriennummern von Kamera
  oder Objektiv und keine Koordinaten, die genauer sind als mit `--gps-decimals`
  eingestellt.
- Freie Texte wie Bildbeschreibungen bleiben im JSON und können Adressen enthalten.
- Die Erkennung von Gesichtern, Texten und Kennzeichen läuft vollständig auf dem
  eigenen Rechner; die Modelle sind in das Programm eingebettet. Sie braucht weder
  Netz noch zusätzliche Dateien.
- Kennzeichentexte und -positionen stehen nicht im JSON. Erkannte Texte aus dem Bild,
  etwa Namensschilder oder Straßenschilder, stehen im JSON.
- Metadaten wie Bildbeschreibungen werden nicht nach Kennzeichen durchsucht.
- Land, Region, Kreis und Ort kommen zuerst aus eingebetteten Daten. Liegt dort kein
  Ort höchstens 25 km entfernt, fragt das Programm den Onlinedienst Nominatim über
  HTTPS an: mit auf zwei Stellen gerundeten Koordinaten, ohne Dateinamen oder andere
  Metadaten und höchstens eine Anfrage pro Sekunde.
- `--offline` schaltet jeden Netzzugriff ab.

## Zeit und Speicher

Messwerte auf einem Mac mit 18 Kernen; keine Zusage für andere Rechner oder Fotos:

- 16 Fotos mit 12 Megapixeln: 9,2 Sekunden
- 8 Fotos mit 48 Megapixeln: 10,5 Sekunden
- einzelne Fotos: rund 2 Sekunden
- Speicherspitze: 2,2 GB bei mehreren Fotos, 0,3 bis 0,7 GB bei einem einzelnen

## Datenquellen und Lizenz

- Eingebettete Ortsdaten: GeoNames (CC BY 4.0); Länder-, Kontinent- und
  Weltregionsnamen: Unicode CLDR
- Online-Ortsnamen: Nominatim, © OpenStreetMap contributors (ODbL)
- Eingebettete Modelle für die Erkennung: YuNet (MIT) und PP-OCRv5 mobile
  (Apache-2.0), siehe [`data/models/SOURCES.md`](data/models/SOURCES.md)
- Das Programm steht unter der Apache-2.0-Lizenz, siehe [`LICENSE`](LICENSE).

Herkunft, Versionen und Lizenzen aller Daten nennt [`NOTICE`](NOTICE).

## Mehr

- [PRD — Kern](docs/prd/core-pipeline.md)
- [Tech Spec — Kern](docs/design/core-pipeline.md)
- [PRD — Schwärzung](docs/prd/privacy-redaction.md)
- [Tech Spec — Schwärzung](docs/design/privacy-redaction.md)
- Architekturentscheidungen: [ADR 0001](docs/adr/0001-image-codecs.md),
  [ADR 0002](docs/adr/0002-offline-geodata.md),
  [ADR 0003](docs/adr/0003-geocoding-service.md),
  [ADR 0004](docs/adr/0004-core-dependencies.md),
  [ADR 0005](docs/adr/0005-time-zone-crate.md),
  [ADR 0006](docs/adr/0006-inference-runtime.md),
  [ADR 0007](docs/adr/0007-detection-models.md)
- [AGENTS.md](AGENTS.md)
