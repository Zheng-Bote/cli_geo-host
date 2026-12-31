---
status: accepted
date: 2026-12-31
supersedes: []
references:
  - constitution.md
  - docs/adr/0009-weather-service.md
  - docs/adr/0011-config-and-state-storage.md
  - docs/adr/0014-original-metadata-writeback.md
  - docs/adr/0015-local-vlm-photo-description.md
---

# ADR 0017 — Erweiterung von Metadaten-Ausgabe und Writeback (Copyright in EXIF/IPTC/XMP, Wetter-XMP, Adressfelder, Namespace-sicheres XMP-Merging)

## Kontext

Nach Einführung des verlustfreien Opt-in-Writebacks ([ADR 0014](0014-original-metadata-writeback.md)) und der Bildbeschreibungsgenerierung ([ADR 0015](0015-local-vlm-photo-description.md)) zeigten sich im Praxiseinsatz fünf Lücken bzw. Fehler:

1. **Copyright fehlt vollständig** als Kommandozeilenoption (`--copyright`), in `flagged_thumbs.toml`, im JSON (`web/<name>.json`) und im Original-Writeback (EXIF `Copyright`, IPTC `CopyrightNotice`, XMP `dc:rights` und `plus:CopyrightOwner`).
2. **Adress-Zeichenketten (`address_english` und `address_local`)** fehlen im JSON (`location.place`); sie wurden bisher nur intern im Writeback zusammengesetzt.
3. **Namespace-blindes XMP-Merging:** `inspect_xmp` und `splice_into_existing_xmp` verglichen bisher nur XML-Local-Names ohne Namespace-URI (z. B. blockierte `Iptc4xmpExt:City` fälschlich `photoshop:City`, und `overwrite = true` konnte fremde Namespaces mit gleichem Local-Name entfernen). Zudem ließen vorhandene nicht-englische `photoshop:City`/`State`/`Country`-Tags im Original bei `overwrite = false` veraltete lokalisierte Werte stehen.
4. **Wetter im Original fehlt:** Selbst bei `[weather].enabled = true` bzw. `--weather` und aktivem `[writeback]` wurden ermittelte Open-Meteo-Wetterdaten bislang nie in die Originaldatei zurückgeschrieben.
5. **Bildbeschreibung fehlt in XMP:** `is_xmp_description_key` in `src/stages/metadata.rs` prüfte Groß-/Kleinschreibung ignorierend auf `"description"`, matchte damit auf `rdf:Description` und stufte bei jedem Foto mit beliebigem bestehendem XMP den ersten XMP-Wert fälschlich als bestehende Bildbeschreibung (`source: "metadata"`) ein — was sowohl den VLM-Aufruf als auch das XMP-Writeback (`dc:description`) verhinderte. Außerdem sperrte `source != Some("metadata")` im Writeback den Abgleich einer rein aus EXIF/IPTC stammenden Beschreibung ins XMP.

Die Verfassung (_Security_ 1 und 2) erlaubt nach ADR 0014 bereits ausdrückliches Opt-in-Writeback in unterstützte Originale (verlustfrei und atomar). Für `Exif.Image.Copyright` (`0x8298`) ist jedoch eine verlustfreie, reine Rust-Aktualisierung des EXIF-TIFF-Blocks erforderlich, ohne bestehende EXIF-Tags, SubIFDs (ExifIFD, GPSIFD, MakerNote) oder komprimierte Bilddaten zu beschädigen.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| EXIF-`Copyright` (`0x8298`) schreiben | **Append-only TIFF-IFD0-Updater in reinem Rust (ohne neue Abhängigkeit)** | kein C/C++, kein `unsafe`, bestehende Bytes `0..old_len` bleiben unverändert (alle SubIFD-/MakerNote-Offsets bleiben 100 % gültig), funktioniert einheitlich für JPEG APP1 (`Exif\0\0`), PNG `eXIf` und WebP `EXIF` |
| | Externe C++-Bibliothek (`gexiv2`/`exiv2`) | verstößt gegen Lizenzpolitik (`deny.toml`, GPL) und Einzelbinary-Ziel (ADR 0014) |
| | Nur XMP + IPTC, ohne EXIF | erfüllt Anforderung nach konsistentem Copyright in EXIF, IPTC und XMP nicht |
| XMP-Schema für Wetter | **Eigener Namespace `weather:` (`https://flagged-thumbs.local/ns/weather/1.0/`)** | kollisionsfrei, sauber von `photoshop:`/`dc:` getrennt, von `exiv2` verlustfrei les- und schreibbar (`Xmp.weather.*`), trägt Open-Meteo-Attribution (CC BY 4.0, ADR 0009) |
| | Erweiterung von `photoshop:Weather*` | vermischt Wetterdaten mit Adobe-Photoshop-Namespace |
| XMP-Merge-Identität | **Qualifiziertes Matching `(namespace_uri, local_name)`** | verhindert Fehlblockaden durch fremde Namespaces (`Iptc4xmpExt:*`, `Iptc4xmpCore:*`) und schützt fremde Tags bei `overwrite = true` |
| | Bisheriges Local-Name-Matching | fehleranfällig bei Namensgleichheit zwischen Schemata |

## Entscheidung

1. **Copyright (`--copyright`, `[copyright].notice`, `[writeback].copyright`, JSON + EXIF/IPTC/XMP):**
   - CLI erhält `--copyright <TEXT>` (überschreibt `[copyright].notice`) sowie `--write-overwrite` (überschreibt `[writeback].overwrite = false` auf `true`).
   - `flagged_thumbs.toml` erhält `[copyright]` mit `notice = ""` sowie `[writeback].copyright = true` (Vorgabe `true`).
   - `metadata` extrahiert bestehendes Copyright (EXIF `Copyright`, IPTC `CopyrightNotice` `2:116`, XMP `dc:rights`, `plus:CopyrightOwnerName`), bereinigt es über `Cleanup` und löst Konflikte nach klarer Vorrangregel:
     - Explizites `--copyright` auf der CLI hat stets Vorrang (`source: "cli"`).
     - `[copyright].notice` hat bei `overwrite = true` oder fehlendem Foto-Copyright Vorrang (`source: "config"`); bei `overwrite = false` und vorhandenem Foto-Copyright bleibt letzteres erhalten (`source: "metadata"`).
   - Im JSON (`schema_version = 1`, additiv) ergänzt `PhotoRecord` das optionale Feld `copyright: { status, text, source }`.
   - Bei aktivem `[writeback]` und `writeback.copyright = true` wird Copyright verlustfrei geschrieben nach:
     - **XMP** (JPEG, PNG, WebP): `dc:rights` (`rdf:Alt` mit `xml:lang="x-default"`) und `plus:CopyrightOwner` (`rdf:Seq` mit `plus:CopyrightOwnerName`).
     - **IPTC** (JPEG APP13): Dataset `2:116` (`CopyrightNotice`).
     - **EXIF** (JPEG APP1 `Exif\0\0`, PNG `eXIf`, WebP `EXIF`): TIFF-IFD0-Tag `0x8298` (`Copyright`, ASCII/UTF-8 NUL-terminiert) über einen reinen Rust Append-only-TIFF-Updater, der alle bestehenden Bytes und Offsets (ExifIFD, GPSIFD, MakerNote, IFD1) unverändert lässt.
   - Bei `overwrite = true` oder explizitem `--copyright` werden bestehende Copyright-Tags in EXIF, IPTC und XMP gezielt überschrieben.
2. **Adress-Zeichenketten im JSON und Original:**
   - `PlaceRecord` ergänzt additiv `address_english` und `address_local` (mit `#[serde(default, skip_serializing_if = "Option::is_none")]`, `schema_version` bleibt `1`).
   - `reversegeo` befüllt beide Felder direkt aus den ermittelten Ortsnamen (`[city, region, country]` bzw. `[local_city, local_region, local_country]`, verbunden mit `", "`); `writeback` nutzt genau diese Felder für `Xmp.dc.AddressEnglish` und `Xmp.dc.AddressLocal`.
3. **Namespace-genaues XMP-Merging & englische Ortsfelder:**
   - `inspect_xmp` und `splice_into_existing_xmp` lösen XML-Präfixe auf ihre Namespace-URIs auf und matchen streng nach `(namespace_uri, local_name)`.
   - Bei `overwrite = true` werden vorhandene nicht-englische `photoshop:City`, `photoshop:State`, `photoshop:Country` (und zugehörige JPEG-IPTC-Datasets `2:90`, `2:95`, `2:101`) sauber durch die englischen Werte ersetzt, ohne fremde Namespaces anzutasten.
4. **Wetter-Writeback in XMP (Option A):**
   - `[writeback].weather` (Vorgabe `true`) steuert das Zurückschreiben ermittelter Wetterdaten ins Original.
   - Ist `[writeback].enabled = true`, `[writeback].weather = true` und `weather.status == "found"`, schreibt `writeback` die vorhandenen Wetterfelder in den eigenen XMP-Namespace `xmlns:weather="https://flagged-thumbs.local/ns/weather/1.0/"`: `weather:Hour`, `weather:TemperatureC`, `weather:Condition`, `weather:WmoCode`, `weather:Emoji`, `weather:HumidityPercent`, `weather:PrecipitationMm`, `weather:Source`, `weather:Attribution`, `weather:License` (für Open-Meteo CC BY 4.0 nach ADR 0009).
5. **Korrekte XMP-Beschreibungs-Erkennung & -Writeback (inkl. PNG/WebP-Lesen):**
   - `is_xmp_description_key` matcht ausschließlich `dc:description` (Element und Attribut), niemals `rdf:Description`.
   - `writeback` schreibt jede ermittelte Beschreibung (`status == Found`) nach XMP `dc:description` und JPEG IPTC `Caption-Abstract` (`2:120`), wenn `writeback.description == true` und das Ziel-Tag fehlt oder `overwrite = true` gesetzt ist (auch wenn die Beschreibung zuvor nur in EXIF/IPTC stand).
   - `metadata` liest XMP zusätzlich aus PNG (`iTXt` `XML:com.adobe.xmp`) und WebP (`RIFF XMP `), sodass zurückgeschriebene XMP-Tags (`dc:description`, `dc:rights`, Adressen, Wetter) in Folgeläufen auch dort erkannt werden.

## Konsequenzen

**Positiv**

- Copyright, englische/lokale Adressen, Bildbeschreibung und Wetter stehen konsistent sowohl im `web/*.json` als auch (optional) verlustfrei im Originalfoto.
- Keine neue Cargo-Abhängigkeit, kein C/C++-Code, kein `unsafe`.
- Bestehende MakerNotes, EXIF-SubIFDs, ICC-Profile und komprimierte Bilddaten bleiben bytegleich bzw. strukturell unangetastet.
- `rdf:Description` blockiert keine VLM-Bildbeschreibungen mehr; fremde XMP-Namespaces blockieren keine `photoshop:*`-Tags mehr.

**Negativ**

- Das Append-only-Anhängen einer neuen IFD0 bei erstmaligem Hinzufügen von `Exif.Image.Copyright` vergrößert den EXIF-APP1-Block um wenige Hundert Bytes (bleibt weiterhin unter der 64-KiB-JPEG-APP1-Grenze; bei Überschreitung greift `WritebackError::TooLarge` ohne Datenverlust).
- Bestehende Installationen mit `overwrite = false` behalten weiterhin alte lokalisierte Tags, bis `overwrite = true` bzw. `--write-overwrite` aktiviert wird.

**Verfassung:** Keine Regel ändert sich (Opt-in verlustfreies, atomares Original-Writeback ist bereits durch ADR 0014 in _Security_ 1 und 2 geregelt).
