# Changelog

## [Unreleased]

### Hinzugefügt

- Verarbeitet ein einzelnes Foto oder einen ganzen Ordner und schreibt je Foto eine
  vollständige JSON-Datei in den Unterordner `web` neben die Originale; die Originale
  bleiben unverändert.
- Erzeugt mit `--no-redact` Thumbnails als AVIF oder JPEG in mehreren Größen (Vorgabe:
  128, 512 und 1024 Pixel an der längsten Seite), aufrecht gedreht, ohne Metadaten und
  bei vorhandenem ICC-Profil nach sRGB umgerechnet.
- Erkennt die Formate JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF und AVIF am Inhalt, nicht
  an der Dateiendung.
- Liest Metadaten aus EXIF, bei JPEG zusätzlich aus IPTC und XMP, und übernimmt keine
  absoluten Pfade, Seriennummern und zu genauen Koordinaten.
- Bestimmt Land, Region, Kreis und Ort zuerst aus eingebetteten GeoNames-Daten und
  fragt sonst Nominatim mit auf zwei Stellen gerundeten Koordinaten an; `--offline`
  schaltet jeden Netzzugriff ab.
- Ergänzt zu jedem Ländercode Flaggen-Emoji, Ländername, Kontinent und Weltregion aus
  Unicode CLDR.
- Ermittelt die Aufnahmezeit aus EXIF, XMP, Dateinamen oder Änderungszeit der Datei,
  nennt die Quelle und setzt die Zeitzone nur, wenn sie bekannt ist.
- Verarbeitet mit `--recursive` auch Unterordner; jeder Unterordner bekommt ein
  eigenes `web`.
- Lässt ein defektes oder zu großes Foto den Lauf nicht abbrechen; am Ende steht eine
  Zusammenfassung, und der Exit-Code zeigt fehlgeschlagene Fotos.
- Schreibt Ausgabedateien atomar: Ein abgebrochener Lauf hinterlässt keine halben
  Dateien und lässt sich wiederholen.

### Bekannte Grenzen

- Die Schwärzung von Gesichtern und Kennzeichen gibt es noch nicht: Ohne `--no-redact`
  entstehen nur JSON-Dateien; mit `--no-redact` sind Gesichter und Kennzeichen in den
  Thumbnails sichtbar.
- IPTC und XMP werden nur aus JPEG gelesen; bei den anderen Formaten fehlen diese
  Angaben.
