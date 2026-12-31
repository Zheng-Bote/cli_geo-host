# Changelog

## [Unreleased]

### Hinzugefügt

- Verarbeitet ein einzelnes Foto oder einen ganzen Ordner und schreibt je Foto eine
  vollständige JSON-Datei in den Unterordner `web` neben die Originale; ohne
  ausdrücklichen Opt-in (`--write-original` / `[writeback]`) bleiben die Originale
  unverändert.
- Erzeugt Thumbnails als AVIF oder JPEG in mehreren Größen (Vorgabe: 128, 512 und
  1024 Pixel an der längsten Seite), aufrecht gedreht, ohne Metadaten und bei
  vorhandenem ICC-Profil nach sRGB umgerechnet; mit `--no-redact` ohne Schwärzung.
- Schwärzt erkannte Gesichter und Kennzeichen in den Thumbnails standardmäßig per
  Gauß-Weichzeichnung (`blur`, `blur_sigma = 24.0`), konfigurierbar über
  `[privacy_redact]` in `flagged_thumbs.toml` (`blur`, `pixelate` mit Vorgabe
  `block_size = 16`, `blackout`, `redact_faces`, `redact_plates`, `enabled`).
  Scheitert die Erkennung an einem Foto, entsteht für dieses Foto kein Thumbnail; eine
  Meldung nennt Foto und Grund, die Zusammenfassung nennt die Zahl, der Exit-Code
  ändert sich nicht.
- Konfiguriert Modellpfade (`[models]` mit optionalem Verzeichnis/Einzelpfaden und
  SHA-256-Prüfung, Fallback auf eingebettete Modelle), `[ai_tagging]` (`enabled`,
  `min_confidence`, `max_tags`) und `[weather]` (`enabled`, `daily_limit`,
  `delay_seconds`, inkl. persistentem Open-Meteo-Cache und UTC-Tageszähler in
  `cache.json`) über `flagged_thumbs.toml`.
- Schreibt auf ausdrücklichen Opt-in (`--write-original` oder `[writeback].enabled = true`,
  optional mit `--write-overwrite`) Adressdaten (englisch und lokal inkl.
  `Xmp.dc.AddressEnglish`/`Xmp.dc.AddressLocal`), Zeitzone, Kontinent/Ländercode/Flagge,
  Schlagwörter (Keywords), Bildbeschreibungen (`Xmp.dc.description` + IPTC
  `Caption-Abstract`), Copyright (`--copyright` / `[copyright].notice` nach EXIF
  `0x8298`, IPTC `2:116`, XMP `dc:rights` & `plus:CopyrightOwner`) sowie Wetterdaten
  (`Xmp.weather.*`) verlustfrei und atomar in reinem Rust ins Original zurück (JPEG,
  PNG, WebP, HEIF/HEIC und AVIF); XMP-Merging arbeitet streng namespace-genau; ohne Opt-in
  bleiben Originale bytegleich.
- Ergänzt `copyright` sowie `location.place.address_english` und `address_local` additiv
  im JSON (`schema_version = 1`), liest XMP auch aus PNG, WebP, HEIF/HEIC und AVIF und behebt
  die Fehlerkennung von `rdf:Description` als `dc:description`.
- Bietet die CLI-Komfortoptionen `--dry-run` (schreibfreier Trockenlauf ohne Änderungen
  an `web/`, `cache.json` oder Originalen), `--skip-existing` (inkrementelles
  Überspringen aktueller Ausgaben) und `--progress` (kompakter `[done/total]`-Fortschritt
  auf `stderr`).
- Unterstützt auf ausdrücklichen Opt-in (`[geocode_xyz].enabled = true`, API-Key bevorzugt
  über `FLAGGED_THUMBS_GEOCODE_XYZ_KEY`) den HTTPS-Dienst `geocode.xyz` (`moreinfo=1`)
  als Fallback oder Primär-Online-Dienst nach `places.bin` für Adresse (`UK` → `GB`) und
  IANA-Zeitzone in einem Aufruf samt gemeinsamem Cache.
- Befüllt bei Nominatim `local_*` / `address_local` für englischsprachige Länder ohne
  Zusatzanfrage und lädt für nicht-englischsprachige Länder bei
  `[nominatim].fetch_local_names = true` lokale Ortsnamen in der Primärsprache nach.
- Ergänzt die vollständige Architekturdokumentation nach arc42 (`docs/arc42.md`) sowie
  den Release-Binary-Workflow (`.github/workflows/release.yml`) für macOS ARM64 und
  Linux x86_64 samt `SHA256SUMS.txt`.
- Generiert auf ausdrücklichen Opt-in (`--describe` oder `[description].enabled = true`)
  fehlende Bildbeschreibungen über einen lokalen Vision-Language-Model-Server —
  standardmäßig **oMLX** unter macOS (`http://127.0.0.1:8000`) und **Ollama** sonst
  (`http://127.0.0.1:11434`), mit konfigurierbarem Modell oder automatischer
  Vision-Modellwahl, Loopback-HTTP-Beschränkung (`https://` für andere Hosts) und
  Schutz bestehender Beschreibungen aus EXIF/IPTC/XMP.
- Liest Texte im Bild und schreibt sie bereinigt ins JSON, unsichere Lesungen nicht;
  Texte, die als Kennzeichen gelten, fehlen dort.
- Nennt im JSON die Anzahl der Gesichter und der Kennzeichen, ohne Positionen und
  ohne Kennzeichentexte.
- Erkennt die Formate JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF und AVIF am Inhalt, nicht
  an der Dateiendung.
- Liest Metadaten aus EXIF, bei JPEG zusätzlich aus IPTC und XMP, und übernimmt keine
  absoluten Pfade, Seriennummern und zu genauen Koordinaten.
- Bestimmt Land, Region, Kreis und Ort zuerst aus eingebetteten GeoNames-Daten und
  fragt sonst Nominatim über HTTPS an; URL, `User-Agent`, Kontaktkennung (`user`),
  Tageslimit (`daily_limit`), Pause (`delay_seconds`), persistenter Cache und
  Abfrage-Rundung (Vorgabe: 4 Nachkommastellen, getrennt von `--gps-decimals` in
  `web/`) lassen sich über eine optionale TOML-Konfigurationsdatei (`--config`,
  Vorlage `flagged_thumbs.toml.example`) einstellen; `--offline` schaltet jeden
  Netzzugriff ab.
- Ermittelt auf Wunsch über einen konfigurierbaren HTTPS-Zeitzonendienst (Vorgabe:
  GeoNames `secure.geonames.org/timezoneJSON`) die IANA-Zeitzone aus den
  GPS-Koordinaten, wenn weder EXIF/XMP noch `--timezone` einen Versatz nennen, und
  berechnet den historischen UTC-Versatz lokal über `jiff` (damit auch für
  `--weather` nutzbar).
- Ergänzt zu jedem Ländercode Flaggen-Emoji, Ländername, Kontinent und Weltregion aus
  Unicode CLDR 49.1 sowie vollständig offline `cca3` (ISO alpha-3), Hauptstadt
  (`capital`), Währungscode (`currency_code`) und Sprachen (`languages`) aus GeoNames
  `countryInfo.txt` (inkl. `Xmp.photoshop.Cca3` und `Xmp.photoshop.Capital` beim
  Writeback).
- Erzeugt höchstens fünf englische Schlagwörter zum Bildinhalt mit
  Wahrscheinlichkeit aus einer festen Liste ohne Begriffe zu persönlichen
  Merkmalen; das Modell (FP16, rund 176 MB, sättigungsfrei auch auf x86_64 ohne
  AVX-512 VNNI) lädt `tools/fetch-tag-model.sh` als eigene Datei und ist nicht Teil
  des Programms.
- Findet identische und sehr ähnliche Fotos unter den Fotos eines Laufs, mit
  `--recursive` auch über Unterordner hinweg, und nennt sie im JSON mit Pfad
  relativ zum übergebenen Ordner; gelöscht, verschoben oder übersprungen wird
  nichts.
- Ermittelt die Aufnahmezeit aus EXIF, XMP, Dateinamen oder Änderungszeit der Datei,
  nennt die Quelle und setzt die Zeitzone nur, wenn sie bekannt ist.
- Fragt mit `--weather` das Wetter zur Aufnahme bei Open-Meteo ab: Temperatur,
  Wetterlage mit Emoji, Luftfeuchte und Niederschlag der Stunde der Aufnahme;
  `--offline` hat Vorrang, der kostenlose Zugang ist nur für nicht kommerzielle
  Nutzung erlaubt.
- Verarbeitet mit `--recursive` auch Unterordner; jeder Unterordner bekommt ein
  eigenes `web`.
- Lässt ein defektes oder zu großes Foto den Lauf nicht abbrechen; am Ende steht eine
  Zusammenfassung, und der Exit-Code zeigt fehlgeschlagene Fotos.
- Schreibt Ausgabedateien atomar: Ein abgebrochener Lauf hinterlässt keine halben
  Dateien und lässt sich wiederholen.

### Bekannte Grenzen

- Die Erkennung findet nicht alles: übersehen werden können sehr kleine, stark
  verdeckte, von der Seite gezeigte oder abgewandte Gesichter, unscharfe oder
  sehr kleine Kennzeichen sowie Kennzeichen nur aus Buchstaben oder Ziffern.
  Bilder vor dem Veröffentlichen ansehen.
- Schlagwörter sind Schätzungen und können falsch sein; OpenAI rät in der
  Modellkarte vom produktiven Einsatz des Modells ab.
- Das Wetter ist nur mit bekannter Zeitzone bestimmbar (EXIF/XMP, `--timezone` oder
  `[timezone].enabled = true`); der kostenlose Zugang von Open-Meteo ist nur für nicht
  kommerzielle Nutzung erlaubt.
- IPTC wird nur aus JPEG gelesen (XMP aus JPEG, PNG, WebP und HEIF/HEIC); verlustfreies
  Metadaten-Writeback unterstützt JPEG (EXIF + XMP + IPTC), PNG (eXIf + XMP), WebP
  (EXIF + XMP) und HEIF/HEIC (ISOBMFF EXIF + XMP), nicht TIFF, BMP oder AVIF.
- Bildbeschreibungen per `--describe` erfordern einen laufenden lokalen oMLX- oder
  Ollama-Server (bzw. einen konfigurierten HTTPS-Endpunkt) und ein geladenes
  Vision-Modell.
