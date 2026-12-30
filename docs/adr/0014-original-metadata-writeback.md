---
status: accepted
date: 2026-12-30
supersedes: []
references:
  - constitution.md
  - docs/adr/0001-image-codecs.md
  - docs/adr/0002-offline-geodata.md
  - docs/adr/0011-config-and-state-storage.md
  - docs/adr/0012-geocoding-and-timezone-services.md
---

# ADR 0014 — Verlustfreies Opt-in-Zurückschreiben von Metadaten in Originale (Pure Rust)

## Kontext

Bisher schreibt `flagged_thumbs` ermittelte Ortsdaten, Länderflaggen, Zeitzonen und Schlagwörter ausschließlich in die JSON-Dateien im Unterordner `web/`. Originale werden strikt nur gelesen (Verfassung, _Security_ 1 und 2).

Viele Nutzer möchten die ermittelten Angaben — Adressdaten in Landessprache und Englisch, Zeitzone, Länderflagge/Kontinent und Schlagwörter (Keywords) — optional direkt in die Originalfotos zurückschreiben lassen, sodass Bildverwaltungen (Lightroom, DigiKam, Apple Fotos, `reverse-geocoder`) diese Angaben unmittelbar im Foto selbst finden.

Das Schwesterprojekt `reverse-geocoder` verwendet dafür `gexiv2` (C++-Bibliothek `libgexiv2`/`libexiv2` unter GPL-2.0+/GPL-3.0). In `flagged_thumbs` ist das aus drei Gründen ungeeignet:

1. `flagged_thumbs` steht unter Apache-2.0; `deny.toml` lässt keine GPL-Abhängigkeiten zu.
2. Die Verfassung verlangt reines, sicheres Rust ohne eigenes `unsafe` und ohne unnötige C/C++-Abhängigkeiten (_Strikte Regeln_ 1 und 6).
3. `gexiv2` erfordert eine separate Systeminstallation (`brew install gexiv2` / `libgexiv2-dev`) und bricht die Einzelbinary-Auslieferung.

## Varianten

| Variante | Bewertung |
| :--- | :--- |
| **Pure-Rust verlustfreies Container-Writeback (JPEG XMP + IPTC, PNG XMP `iTXt`, WebP XMP-Chunk), Opt-in** | kein C-Code, kein `unsafe`, keine neue Abhängigkeit, Apache-2.0-kompatibel, Bildpixel bleiben 100 % unverändert (kein Re-Encoding), atomar über Temp-Datei + Rename |
| `gexiv2` (C/C++, GPL) | kollidiert mit Apache-2.0 und `deny.toml`, verlangt Systembibliotheken und C++-Toolchain |
| Externes CLI (`exiftool`) aufrufen | erfordert externe Perl-/ExifTool-Installation, schwer testbar, Prozess-Overhead je Foto |
| Bild neu kodieren mit Metadaten | verlustbehaftet bei JPEG/WebP — unzulässig für Originale |

## Entscheidung

1. **Strenges Opt-in (Standard: aus).** Ohne `[writeback].enabled = true` in `flagged_thumbs.toml` und ohne `--write-original` auf der Kommandozeile bleiben Originale wie bisher bytegleich und werden nie zum Schreiben geöffnet.
2. **Reines Rust, verlustfrei, keine neue Abhängigkeit.** Ein neues Pipeline-Modul (`src/pipeline/writeback.rs`) injiziert Metadaten direkt auf Container-Ebene ohne Neukodierung der Bilddaten:
   - **JPEG:** APP1-XMP-Segment (`http://ns.adobe.com/xap/1.0/\0`) und APP13-Photoshop-IPTC-Block (`Photoshop 3.0\0` / `8BIM 0x0404` mit UTF-8-Kennung `1:90`); alle übrigen Segmente (EXIF, ICC, DQT, DHT, SOS/Bilddaten) bleiben bytegleich. Bestehende fremde XMP-Eigenschaften, Photoshop-Blöcke und IPTC-Datasets bleiben erhalten.
   - **PNG:** Unkomprimierter `iTXt`-Chunk mit Schlüsselwort `XML:com.adobe.xmp` und IEEE-CRC32; alle Bild- und Farbprofil-Chunks bleiben bytegleich.
   - **WebP:** RIFF-`XMP `-Chunk (inkl. `VP8X`-Header mit XMP-Flag bei einfachen VP8/VP8L-Dateien); Bilddaten-Chunks bleiben bytegleich.
   - **Nicht unterstützte Formate** (HEIC/HEIF, AVIF, TIFF, BMP): Das Original bleibt bytegleich; das Foto erhält eine Warnung (`writeback_unsupported_format`) und schlägt nicht fehl.
3. **Schreibbare Felder (einzeln schaltbar in `[writeback]`):**
   - `address` (Vorgabe `true`): `photoshop:Country`, `photoshop:State`, `photoshop:City`, `photoshop:CountryLocal`, `photoshop:StateLocal`, `photoshop:CityLocal`, `dc:AddressEnglish`, `dc:AddressLocal`, `dc:CountryCode` (XMP) sowie bei JPEG IPTC `City` (`2:90`), `Province-State` (`2:95`), `Country-PrimaryLocationCode` (`2:100`), `Country-PrimaryLocationName` (`2:101`).
   - `country_flag` (Vorgabe `true`): `photoshop:Continent`, `photoshop:Cca2`, `photoshop:FlagUnicode` (XMP) sowie `photoshop:Country`, falls noch nicht gesetzt.
   - `timezone` (Vorgabe `true`): `photoshop:Timezone` (XMP), nur wenn eine bekannte Zeitzone (`!= "unknown"`) vorliegt.
   - `keywords` (Vorgabe `true`): `dc:subject` (`rdf:Bag` in XMP) sowie bei JPEG IPTC `Keywords` (`2:25`), gespeist aus den erkannten Schlagwörtern (`ai-tagging`).
   - `overwrite` (Vorgabe `false`): Bestehende Werte im Original werden nicht überschrieben; bei `keywords` werden neue Schlagwörter dedupliziert zu bestehenden ergänzt.
4. **Atomarität und Schutz vor Datenverlust.**
   - Symbolische Links als Original werden für Writeback abgewiesen (Warnung, Ziel unverändert).
   - Das geänderte Bild wird zunächst vollständig im Speicher zusammengesetzt, strukturell geprüft (gültige Signatur/Header), in eine temporäre Datei im selben Verzeichnis geschrieben, mit `sync_all` gesichert, erhält die ursprünglichen Dateiberechtigungen und ersetzt das Original atomar per `persist`.
   - Writeback erfolgt ausschließlich in der Pipeline-Schicht (`src/pipeline/writeback.rs`), nie in einer Stage (_Architektur_ 3 und 4).

## Konsequenzen

**Positiv**

- Ermittelte Orts-, Flaggen-, Zeitzonen- und Schlagwortdaten stehen direkt in den Originalfotos für andere Programme bereit — ohne GPL-Abhängigkeit, ohne Systembibliotheken und ohne Qualitätsverlust.
- Standardmäßig ändert sich ohne Opt-in nichts an bestehenden Läufen.
- Bestehende EXIF-Daten (Aufnahmezeit, Kamera, GPS), ICC-Profile und Pixeldaten bleiben bytegleich erhalten.

**Negativ**

- HEIC/HEIF, AVIF, TIFF und BMP werden zunächst nicht zurückgeschrieben (bleiben unverändert mit Warnung).
- Ein fehlgeschlagenes Writeback ändert das Original nicht, erzeugt aber eine Warnung im JSON.

**Verfassung:** Zwei Regeln ändern sich mit Annahme dieses ADR:

- **_Security_ 1**
  - Bisher: „Originale werden nur gelesen. Das Programm ändert, verschiebt oder löscht sie nie.“
  - Neu: „Originale werden standardmäßig nur gelesen und nie verschoben oder gelöscht. Nur auf ausdrücklichen Wunsch des Nutzers (Opt-in per Konfiguration oder Option) darf das Programm Metadaten verlustfrei und atomar in unterstützte Originale schreiben (ADR 0014).“
- **_Security_ 2**
  - Bisher: „Geschrieben wird nur in den Ordner `web`, in eine per Konfiguration erlaubte Cache-/Zustandsdatei für Online-Dienste (ADR 0011) und in ein temporäres Verzeichnis, das am Ende des Laufs entfernt wird. Symbolische Links führen nicht aus diesen Zielorten hinaus.“
  - Neu: „Geschrieben wird nur in den Ordner `web`, in eine per Konfiguration erlaubte Cache-/Zustandsdatei für Online-Dienste (ADR 0011), auf ausdrücklichen Opt-in verlustfrei und atomar in unterstützte Originaldateien (ADR 0014) und in ein temporäres Verzeichnis, das am Ende des Laufs entfernt wird. Symbolische Links führen nicht aus diesen Zielorten hinaus.“
