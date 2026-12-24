---
feature: core-pipeline
status: draft
archive-after:
touches:
  - Cargo.toml
  - Cargo.lock
  - clippy.toml
  - osv-scanner.toml
  - README.md
  - CHANGELOG.md
  - src/**
  - tests/**
  - data/**
  - tools/**
  - NOTICE
---

# PRD — Kern: Fotos auswerten und Thumbnails erzeugen (`core-pipeline`)

## Problem

Wer Fotos veröffentlichen oder in eine Webseite einbinden will, braucht zu jedem Foto kleine Anzeigebilder und lesbare Angaben zu Ort, Land und Aufnahmezeit. Das Projekt `wasm_geo-host` liefert beides, verlangt dafür aber eine Wasm-Laufzeit, zwölf einzeln gebaute Plugins, eine Konfigurationsdatei und eine SQLite-Datenbank. Die Ergebnisse liegen in Datenbank und Cache statt neben den Fotos.

## Ziel

Ein Aufruf eines einzigen Programms genügt, für ein Foto ebenso wie für einen Ordner:

```sh
flagged_thumbs <Foto oder Ordner>
```

Danach liegt im Unterordner `web` neben den Originalen je Foto eine vollständige JSON-Datei. Ist die Schwärzung ausdrücklich abgeschaltet, liegen dort auch die Thumbnails (siehe [Schwärzung in dieser Stufe](#schwärzung-in-dieser-stufe)).

## Nutzer

- Personen, die eigene Fotos oder ganze Fotoordner auf der Kommandozeile für das Web aufbereiten.
- Skripte und Webseiten, die die JSON-Dateien und Thumbnails weiterverarbeiten.

## Umfang

Der Kern ist die erste von drei Stufen. Er übernimmt das Verhalten von sechs Plugins des Quellprojekts:

| Stufe der Pipeline | Ergebnis |
| :--- | :--- |
| `metadata` | Angaben aus EXIF, bei JPEG auch aus IPTC und XMP, bereinigt nach der Verfassung |
| `image-convert` | aufrecht gedrehtes Arbeitsbild aus JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF oder AVIF |
| `reversegeo` | Land, Region, Kreis und Ort zu den Koordinaten, zuerst aus eingebetteten Daten, sonst online |
| `countryflag` | Flaggen-Emoji, Ländername, Kontinent und Weltregion, nur als Daten im JSON |
| `timeline` | Aufnahmezeit und die Quelle, aus der sie stammt |
| `thumbnail` | Anzeigebilder in mehreren Größen |

Dazu gehören die Kommandozeile, die Ordnerverarbeitung und die Ausgabe in `web`.

### Reihenfolge der Pipeline

Die Reihenfolge ist verbindlich und entspricht der `config.yaml` des Quellprojekts. Der Kern führt die fett gesetzten Schritte aus; die übrigen kommen in den späteren Stufen genau an ihrem Platz hinzu:

1. **`metadata`**
2. **`image-convert`**
3. **`reversegeo`**
4. **`countryflag`**
5. `ai-tagging`
6. `duplicate`
7. **`timeline`**
8. `weather-enrich`
9. `ocr-text`
10. `face-detection`
11. `privacy-redact`
12. **`thumbnail`**

### Optionen

| Option | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `--recursive` | aus | verarbeitet auch Unterordner; jeder bekommt sein eigenes `web` |
| `--offline` | aus | schaltet jeden Netzzugriff ab |
| `--geocoder-url <URL>` | Nominatim | stellt den Online-Dienst um, nur `https` |
| `--no-redact` | aus | verzichtet ausdrücklich auf die Schwärzung |
| `--sizes <px,…>` | `128,512,1024` | längste Seite der Thumbnails |
| `--format <avif\|jpeg>` | `avif` | Format der Thumbnails |
| `--gps-decimals <0–6>` | `2` | Nachkommastellen der Koordinaten im JSON (2 entspricht etwa 1 km) |
| `--timezone <Zone>` | keine | Zeitzone für Aufnahmezeiten ohne eigene Zeitzone, als IANA-Name, `UTC` oder Versatz |

### Schwärzung in dieser Stufe

Die Verfassung verlangt die Schwärzung als Vorgabe und verbietet den Rückfall auf das Original (_Security_ 4). Gesichter und Kennzeichen erkennt aber erst die zweite Stufe. Bis dahin gilt eine verlangte Schwärzung als nicht ausführbar: Ohne `--no-redact` entstehen nur JSON-Dateien. Thumbnails gibt es in dieser Stufe nur mit `--no-redact`. Sobald die zweite Stufe fertig ist, liefert derselbe Aufruf ohne Option geschwärzte Thumbnails.

## Nicht-Ziele

- Texterkennung, Gesichtserkennung und Schwärzung (zweite Stufe).
- KI-Tags, Duplikate und Wetter (dritte Stufe).
- Die Flagge ins Bild zeichnen.
- Ein Index oder eine Übersicht über den Ordner in `web`.
- Datenbank, Server, Ordnerüberwachung, Suche und Konfigurationsdatei.
- Unveränderte Fotos bei einem weiteren Lauf überspringen; jeder Lauf verarbeitet alle Fotos neu.
- GIF, RAW-Formate und Videos.
- Die Zeitzone aus den Koordinaten ableiten.
- IPTC und XMP aus anderen Formaten als JPEG. EXIF wird dort gelesen, soweit vorhanden; Titel, Stichwörter und XMP `CreateDate` fehlen dann. Das ist ein späteres, eigenes Feature.

## Akzeptanzkriterien

### Aufruf und Ordner

- **AC-1** Ist die Eingabe ein einzelnes Foto, entsteht dessen Ausgabe in `<Ordner des Fotos>/web`. Andere Fotos im Ordner bleiben unverarbeitet.
- **AC-2** Ist die Eingabe ein Ordner, werden alle Fotos direkt darin verarbeitet, mit `--recursive` auch die in Unterordnern. Ordner namens `web`, versteckte Dateien und verlinkte Unterordner werden übergangen.
- **AC-3** Ein Foto liefert einzeln und im Ordner dieselbe Ausgabe. Zwei Läufe mit gleichen Eingaben, Optionen und Dienstantworten unterscheiden sich höchstens im Zeitpunkt der Verarbeitung.
- **AC-4** Ein defektes, abgeschnittenes oder zu großes Foto (über 100 Megapixel) beendet den Lauf nicht. Die übrigen Fotos werden verarbeitet, und die Meldung nennt Datei und Ursache.
- **AC-5** Am Ende steht eine Zusammenfassung mit der Zahl der verarbeiteten, übergangenen und fehlgeschlagenen Dateien. Der Exit-Code ist `0`, wenn kein Foto fehlschlug, `1`, wenn mindestens eines fehlschlug, und `2` bei ungültigem Aufruf oder nicht lesbarer Eingabe.

- **AC-26** Jedes Foto durchläuft die Schritte in der Reihenfolge `metadata`, `image-convert`, `reversegeo`, `countryflag`, `timeline`, `thumbnail`. Keine Option ändert sie.

### Ausgabe in `web`

- **AC-6** Zu jedem erfolgreich verarbeiteten Foto gibt es genau eine JSON-Datei. Sie nennt die Version ihres Schemas, den Dateinamen des Originals und die Namen, Maße und Größenbezeichnungen der zugehörigen Thumbnails.
- **AC-7** Gleichnamige Fotos mit verschiedener Endung, etwa `IMG.jpg` und `IMG.heic`, erhalten getrennte JSON-Dateien und Thumbnails.
- **AC-8** Originale sind nach jedem Lauf bytegleich, auch wenn er fehlschlägt oder abgebrochen wird. Außerhalb von `web` und dem temporären Verzeichnis wird nichts geschrieben. Ist `web` ein symbolischer Link, schlägt die Verarbeitung mit einer Meldung fehl.
- **AC-9** Ein abgebrochener Lauf hinterlässt in `web` keine unvollständigen Dateien unter ihrem endgültigen Namen. Ein erneuter Lauf stellt die vollständige Ausgabe her.
- **AC-10** Nach einem Lauf enthält `web` zu jedem dabei verarbeiteten Foto nur Dateien aus diesem Lauf. Frühere Thumbnails und JSON-Dateien dieses Fotos sind entfernt, auch wenn es diesmal fehlschlug. Fremde Dateien in `web` bleiben unberührt.
- **AC-11** Keine JSON-Datei enthält absolute Pfade, Seriennummern von Kamera oder Objektiv oder Koordinaten, die genauer sind als mit `--gps-decimals` eingestellt. Das gilt auch für übernommene Rohdaten aus EXIF, IPTC und XMP; Herstellerblöcke (MakerNotes) und andere Binärdaten werden nicht übernommen.
- **AC-12** Im JSON ist für Ort, Land, Aufnahmezeit und Thumbnails unterscheidbar, ob ein Wert bestimmt wurde, ob nichts gefunden wurde oder ob er nicht bestimmt werden konnte. Im letzten Fall nennt eine Warnung die Ursache.

### Bild und Thumbnails

- **AC-13** JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF und AVIF werden am Inhalt erkannt, nicht an der Dateiendung. Andere Dateien in einem Ordner werden übergangen und gezählt; als einzelne Eingabe führen sie zu Exit-Code `2`.
- **AC-14** Thumbnails stehen aufrecht: Die Drehung aus EXIF oder dem HEIF-Container ist genau einmal angewandt.
- **AC-15** Mit `--no-redact` entsteht je eingestellter Größe ein Thumbnail im eingestellten Format. Die längste Seite ist höchstens so lang wie die Größe, das Seitenverhältnis bleibt bis auf die Rundung auf ganze Pixel erhalten, und kleinere Bilder werden nicht vergrößert.
- **AC-16** Ohne `--no-redact` entsteht kein Thumbnail. Die JSON-Datei entsteht trotzdem und nennt die fehlende Schwärzung als Grund. Das Programm weist einmal je Lauf darauf hin; der Exit-Code ändert sich dadurch nicht.
- **AC-17** Thumbnails enthalten weder EXIF-, IPTC- oder XMP-Daten noch eingebettete Vorschaubilder.

- **AC-27** Hat das Original ein lesbares ICC-Farbprofil, sind die Thumbnails nach sRGB umgerechnet.

### Ort und Land

- **AC-18** Liegt ein Ort der eingebetteten Daten höchstens 25 km entfernt, kommen Land, Region, Kreis und Ort ohne Netzzugriff von dort. Angaben, die dort fehlen, bleiben leer.
- **AC-19** Findet sich dort kein Ort und fehlt `--offline`, wird der per ADR festgelegte Dienst über HTTPS gefragt. Die Anfrage enthält Koordinaten mit höchstens zwei Nachkommastellen, unabhängig von `--gps-decimals`, und weder Dateinamen noch andere Metadaten.
- **AC-20** Über alle Fotos eines Laufs hinweg geht höchstens eine Anfrage pro Sekunde an den Dienst. Gleiche gerundete Koordinaten werden je Lauf nur einmal angefragt. Ein früheres Ergebnis des Dienstes zu denselben gerundeten Koordinaten wird aus der vorhandenen JSON-Datei des Fotos übernommen, sofern `--gps-decimals` mindestens 2 ist.
- **AC-21** Mit `--offline` findet kein Netzzugriff statt.
- **AC-22** Antwortet der Dienst nicht, fehlerhaft oder mit zu langer Antwort, bleibt der Ort leer und gilt als nicht bestimmt. Das Foto wird trotzdem vollständig verarbeitet und zählt nicht als fehlgeschlagen.
- **AC-23** Zu jedem vergebenen Ländercode nach ISO 3166-1 alpha-2 und zu `XK` (Kosovo) enthält das JSON Flaggen-Emoji, Ländername, Kontinent und Weltregion. Ohne gültigen Ländercode bleiben diese Felder leer; Platzhalter wie „Global / Unknown“ gibt es nicht.

- **AC-28** `--geocoder-url` leitet alle Anfragen an die angegebene Adresse; eine Adresse ohne `https` führt zu Exit-Code `2`.
- **AC-29** Nach HTTP 403 oder 429 und nach 500 Anfragen fragt das Programm in diesem Lauf nicht mehr. Die übrigen Orte gelten als nicht bestimmt.
- **AC-30** Das JSON nennt die Quelle der Ortsangaben, bei Angaben des Dienstes mit „© OpenStreetMap contributors“ und Lizenz.

### Aufnahmezeit

- **AC-24** Die Aufnahmezeit kommt aus der ersten vorhandenen Quelle dieser Reihenfolge: EXIF `DateTimeOriginal`, EXIF `DateTimeDigitized`, EXIF `DateTime`, XMP `CreateDate`, Zeitangabe im Dateinamen, Änderungszeit der Datei. Das JSON nennt die Quelle. Ungültige Werte werden übersprungen.
- **AC-25** Eine Zeitzone steht nur dann im JSON, wenn die Quelle sie nennt oder `--timezone` gesetzt ist; die Angabe der Quelle hat Vorrang. Sonst steht dort die Ortszeit mit dem Vermerk, dass die Zeitzone unbekannt ist.

## Abweichungen vom Quellprojekt

- Zeiten ohne Zeitzone gelten nicht mehr stillschweigend als UTC (AC-25).
- Die Länderliste ist vollständig; das Quellprojekt kennt nur rund 60 Länder (AC-23).
- Koordinaten werden schon im Kern gerundet, auch vor der Online-Abfrage (AC-11, AC-19).
- Abfrageergebnisse werden im Lauf und über die JSON-Datei des Fotos gemerkt, weil es keine Datenbank gibt (AC-20).
- Farbprofile werden bei Thumbnails berücksichtigt (AC-27).

## Entscheidungen zur Umsetzung

Diese Punkte sind mit angenommenen ADRs entschieden:

1. [ADR 0001](../adr/0001-image-codecs.md): Bilddecoder, AVIF-Encoder und Arbeitsbild
2. [ADR 0002](../adr/0002-offline-geodata.md): eingebettete Orts- und Länderdaten
3. [ADR 0003](../adr/0003-geocoding-service.md): Online-Dienst und HTTPS-Client
4. [ADR 0004](../adr/0004-core-dependencies.md): weitere Abhängigkeiten

Dateinamen, JSON-Schema und Schichten legt die Tech Spec fest.
