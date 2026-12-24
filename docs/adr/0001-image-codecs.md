---
status: accepted
date: 2026-12-24
supersedes: []
references: []
---

# ADR 0001 — Bilddecoder, AVIF-Encoder und Arbeitsbild

## Kontext

Der Kern liest JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF und AVIF und schreibt Thumbnails als AVIF oder JPEG (PRD `core-pipeline`, AC-13 bis AC-17). Die Verfassung verlangt ein ADR für neue Abhängigkeiten und lässt C- oder C++-Code nur mit ADR zu (_Strikte Regeln_ 1 und 6).

Das Quellprojekt nutzt `image`, `heic-rs` 0.1.5 und `oxideav-avif` 0.0.18, auch zum Kodieren von AVIF. Zu beiden jungen Crates gibt es neuere Versionen.

**Messung vom 2026-12-24** (Release-Build, nativ, macOS auf Apple Silicon, ein Thread, Median aus drei Läufen, Testbilder des Quellprojekts):

| Datei | Alt (`heic-rs` 0.1.5, `oxideav-avif` 0.0.18) | Neu (0.2.0, 0.0.20) |
| :--- | :--- | :--- |
| HEIC 640 × 503 | 14 ms, 41,9 dB | 13 ms, 41,9 dB |
| HEIC 48 MP (synthetischer Verlauf) | 127 ms | 109 ms |
| AVIF 640 × 503, 8 Bit | 11 ms, 38,6 dB | 10 ms, 38,6 dB |
| AVIF 640 × 503, 10 Bit | 11 ms, 39,1 dB | 11 ms, 39,1 dB |
| abgeschnittenes HEIC und AVIF | Fehler, kein Panic | Fehler, kein Panic |

Der PSNR bezieht sich auf das PNG desselben Motivs und enthält den Verlust der Testdatei. Um 90° gedrehte Dateien kommen mit vertauschten Maßen heraus. Das 48-MP-Bild ist ein einfacher Verlauf; echte Fotos dieser Größe dauern länger.

AVIF-Kodierung eines Fotos (1600 × 1257, mit Lanczos3 verkleinert) bei Qualität 70:

| Längste Seite | `oxideav-avif` 0.0.20 | `ravif` 0.13.0, Stufe 6 | `ravif` 0.13.0, Stufe 10 |
| ---: | :--- | :--- | :--- |
| 128 px | 11 ms, 4.260 B, 34,1 dB | 20 ms, 2.854 B, 31,7 dB | 8 ms, 3.196 B, 28,3 dB |
| 512 px | 133 ms, 24.908 B, 30,7 dB | 210 ms, 21.036 B, 34,8 dB | 62 ms, 24.888 B, 34,0 dB |
| 1024 px | 350 ms, 75.390 B, 35,0 dB | 754 ms, 53.747 B, 36,7 dB | 214 ms, 64.579 B, 36,2 dB |

Die Qualitätsskalen der Encoder sind nicht gleich, und gemessen wurde nur ein Foto. Bei 512 und 1024 px ist `ravif` aber zugleich kleiner und genauer.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| HEIC | **`heic-rs`** | reines Rust, im Quellprojekt mit anderen Decodern verglichen |
| | `libheif` | ausgereift, aber C++ und eine zusätzliche Systembibliothek |
| AVIF lesen | **`oxideav-avif`** | reines Rust, liest 8 und 10 Bit |
| | `dav1d` | ausgereift und schnell, aber C und Assembler |
| AVIF schreiben | **`ravif`** (auf `rav1e`) | reines Rust ohne das Feature `asm`, weit verbreitet, bessere Bilder ab 512 px |
| | `oxideav-avif` | keine weitere Abhängigkeit, etwa doppelt so schnell wie Stufe 6, schlechtere Bilder ab 512 px |
| Arbeitsbild | **im Speicher** | kein zusätzlicher JPEG-Verlust, keine ungeschwärzte Zwischendatei |
| | Datei im temporären Verzeichnis | im Quellprojekt nötig, weil Plugins getrennt laufen |

## Entscheidung

1. **Lesen.** `image` 0.25 liest JPEG, PNG, TIFF, BMP und WebP, mit nur diesen Formaten als Features. `heic-rs` `=0.2.0` liest HEIC/HEIF, `oxideav-avif` `=0.0.20` liest AVIF. Die beiden jungen Crates sind fest gepinnt; eine neue Version kommt nur nach erneutem Test mit den Testbildern.
2. **Schreiben.** `ravif` 0.13 schreibt AVIF ohne Default-Features, mit Qualität 70, Stufe 6 und einem Thread je Bild. `image` schreibt JPEG mit Qualität 75.
3. **Arbeitsbild.** `image-convert` legt das aufrechte Bild als 8-Bit-RGB im gemeinsamen Dokument im Speicher ab. Transparenz liegt auf Weiß. Eine Zwischendatei gibt es nicht. Alle späteren Stufen lesen dieses Bild.
4. **Drehung.** Bei JPEG, PNG, TIFF und WebP gilt EXIF `Orientation`, bei HEIC und AVIF gelten nur die Transformationen des Containers.
5. **Farbe.** Hat das Original ein ICC-Profil, wird das Arbeitsbild mit `moxcms` 0.8 nach sRGB umgerechnet. Lässt sich ein Profil nicht auswerten, bleibt das Bild unverändert, und das Programm warnt. `moxcms` ist über `image` ohnehin eingebunden.
6. **Unvollständige JPEGs.** Ein JPEG ohne Endmarke gilt als fehlerhaft, weil der Decoder fehlende Teile sonst grau füllt.
7. **Schutz vor fehlerhaften Dateien.** Die Pixelzahl wird vor dem Dekodieren aus dem Dateikopf geprüft. Jedes Foto wird in `catch_unwind` verarbeitet; ein Panic in einem Decoder zählt als fehlgeschlagenes Foto. Der Release-Build behält dafür `panic = "unwind"`.

## Konsequenzen

**Positiv**

- Die geprüften Codecs sind reines Rust; der Build braucht für sie weder C-Compiler noch Systembibliotheken.
- Fotos mit Display-P3, etwa von iPhones, behalten ihre Farben. Das Quellprojekt übergeht das Profil bei Thumbnails.
- Es entsteht nie ein ungeschwärztes Zwischenbild auf der Platte.

**Negativ**

- Die drei Standardgrößen kosten zusammen etwa 1 s Rechenzeit je Foto, rund doppelt so viel wie mit `oxideav-avif`. Mehrere Fotos laufen parallel (ADR 0004); `--format jpeg` ist deutlich schneller.
- Zwei AV1-Implementierungen sind im Programm: eine zum Lesen, eine zum Schreiben.
- `heic-rs` und `oxideav-avif` sind jung. Einen Absturz durch Stapelüberlauf oder Speichermangel fängt `catch_unwind` nicht ab; dagegen hilft nur die Pixelgrenze.
- `oxideav-avif` lehnte im Quellprojekt einzelne AV1-Bilder über etwa 35 Megapixel ab. Solche Fotos schlagen fehl.
- `rav1e` nutzt die nicht mehr gepflegte Makro-Crate `paste`. Meldet die Lizenz- und Sicherheitsprüfung sie, entscheidet der Mensch über eine Ausnahme.

**Verfassung:** Keine Regel ändert sich.
