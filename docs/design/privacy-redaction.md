---
feature: privacy-redaction
status: draft
archive-after:
touches:
  - Cargo.toml
  - Cargo.lock
  - src/**
  - tests/**
  - data/**
  - NOTICE
---

# Tech Spec — Schwärzung (`privacy-redaction`)

Setzt das PRD [`docs/prd/privacy-redaction.md`](../prd/privacy-redaction.md) um und ergänzt die [Tech Spec des Kerns](core-pipeline.md). Es gelten zusätzlich die ADRs [0006](../adr/0006-inference-runtime.md) und [0007](../adr/0007-detection-models.md). „AC“ ohne Zusatz meint die Kriterien dieses Features.

## Architektur

Die Schichten des Kerns bleiben. Neu sind:

| Pfad | Aufgabe |
| :--- | :--- |
| `src/stages/ocr_text.rs` | Stufe `ocr-text`: Texte lesen, Kennzeichen bestimmen |
| `src/stages/face_detection.rs` | Stufe `face-detection`: Gesichter zählen und ihre Flächen merken |
| `src/stages/privacy_redact.rs` | Stufe `privacy-redact`: Flächen verpixeln |
| `src/stages/vision/` | YuNet, PP-OCRv5 und Kacheln; einziger Ort, der `rten` nutzt |
| `src/model/cleanup.rs` | Bereinigungsregeln, bisher in `stages::metadata`; beide Stufen brauchen sie, und keine Stufe hängt von einer anderen ab |
| `data/models/` | Modelle, Zeichenliste, Lizenztexte, Quellenangabe |

`STAGE_ORDER` erhält hinter `Timeline` die Einträge `OcrText`, `FaceDetection` und `PrivacyRedact`, davor steht unverändert der Rest, danach `Thumbnail`.

### Schnittstellen

```rust
pub struct StageContext<'a> {
    pub settings: &'a Settings,
    pub places: Option<&'a dyn PlaceService>,
    pub text: &'a dyn TextReader,
    pub faces: &'a dyn FaceFinder,
}

pub trait TextReader: Sync {
    fn read(&self, image: &ImageData) -> Result<Vec<TextRegion>, VisionError>;
}

pub trait FaceFinder: Sync {
    fn find(&self, image: &ImageData) -> Result<Vec<Region>, VisionError>;
}
```

- `Region` ist ein Rechteck in Pixeln des aufrechten Arbeitsbilds. `TextRegion` hat zusätzlich Text und Sicherheit.
- Die Pipeline erzeugt je Lauf ein Exemplar jedes Modells, beim ersten Gebrauch (`OnceLock`), und gibt es allen Threads. Tests übergeben eigene Umsetzungen, auch solche, die scheitern.
- Jeder Modelllauf rechnet in einem Pool mit einem Thread und steht in einem eigenen `catch_unwind`. Ein Absturz im Modell wird so zu einem `VisionError` und lässt das Foto nicht fehlschlagen.
- Ein `VisionError` führt zu Status `undetermined` und einer Warnung ohne Pfad und ohne erkannten Text.

## Suche

### Kacheln

- Durchsucht wird immer das ganze Bild. Ist die längere Seite größer als die Eingabe des Modells (Gesichter 640, Text 960 Pixel), kommen vier Kacheln dazu.
- Eine Kachel misst in jeder Richtung 1/1,75 des Bilds, aufgerundet. Benachbarte Kacheln überlappen sich damit um ein Viertel ihrer Breite.
- Kacheln sind Ausschnitte ohne Kopie des Originals; nur das verkleinerte Bild wird angelegt.

### Gesichter

- Vorverarbeitung, vier Drehungen und Rückrechnung wie im Quellprojekt (`plugins/face-detection/src/yunet.rs`), Schwelle 0,7.
- Treffer aus allen Durchläufen werden der Sicherheit nach sortiert. Ein Treffer entfällt als doppelt, wenn er sich mit einem behaltenen zu mindestens 0,3 überdeckt (Schnitt durch Vereinigung) oder zu mindestens der Hälfte seiner eigenen Fläche darin liegt.
- Entfällt ein Treffer als doppelt, wächst die behaltene Fläche auf das gemeinsame Rechteck. So wird im Zweifel mehr geschwärzt, nie weniger.

### Text

- Vor- und Nachverarbeitung und das Zusammenfassen zu Zeilen wie im Quellprojekt (`plugins/ocr-text/src/paddle.rs`). Zusammengefasst wird aber so lange, bis sich nichts mehr ändert, damit ein schräg stehendes Kennzeichen nicht in Teile zerfällt.
- Die Eingabe zum Lesen ist höchstens 3200 Pixel breit; breitere Zeilen werden gestaucht.
- Je Foto werden höchstens 1000 Zeilen gelesen. Sind es mehr, ist das Ergebnis nicht bestimmbar, denn unter den ungelesenen könnte ein Kennzeichen sein.
- Zeilen aus verschiedenen Durchläufen gelten als dieselbe Stelle, wenn sie sich zu mindestens der Hälfte der kleineren Fläche überdecken. Fürs JSON zählt je Stelle die Lesung aus der Zeile, die kein Kachelrand abschneidet, bei mehreren die sicherste. Liegt ihre Sicherheit unter 0,5, gilt sie nicht als Text. Für Kennzeichen zählt jede Lesung, auch die unsicherste.

### Kennzeichen

`is_plate(text)` nach der Regel des PRD:

1. Alle Zeichen außer Buchstaben und Ziffern entfernen. Bleiben 3 bis 10 Zeichen mit mindestens einem Buchstaben und einer Ziffer, ist es ein Kennzeichen.
2. Sonst dieselbe Prüfung für jede Folge benachbarter Wörter der Zeile, sofern die Folge keinen Kleinbuchstaben enthält.

- Geprüft werden alle Lesungen aller Durchläufe, bevor doppelte zusammengefasst werden. Hält eine einzige Lesung die Stelle für ein Kennzeichen, gilt die ganze Stelle als Kennzeichen.
- Geschwärzt wird das gemeinsame Rechteck aller Lesungen der Stelle, bei längeren Zeilen also die ganze Zeile.
- Kein Text einer solchen Stelle gelangt ins JSON, auch keine unvollständige Lesung.

## Schwärzung

`privacy-redact` läuft nur, wenn die Schwärzung verlangt ist.

- Sind Gesichter oder Texte nicht bestimmbar, entsteht kein geschwärztes Bild. `display_image()` liefert dann wie bisher einen Fehler.
- Sonst nimmt die Stufe das Arbeitsbild aus dem Dokument, verpixelt es an Ort und Stelle und legt es als geschwärztes Bild ab. Es gibt danach kein ungeschwärztes Bild mehr im Dokument und keinen zusätzlichen Speicherbedarf.
- **Rand:** 15 % der kürzeren Seite auf jeder Seite der Fläche, begrenzt durch das Bild.
- **Blöcke:** Die kürzere Seite wird bei Gesichtern in höchstens 6, bei Kennzeichen in höchstens 2 Blöcke geteilt; die Blockgröße wird aufgerundet. Bei Kennzeichen blieben mit 6 Blöcken Umrisse der Zeichen erhalten.
- Jeder Block erhält den Mittelwert seiner Pixel. Überlappende Flächen werden nacheinander bearbeitet.
- **Reste nach einem Abbruch:** Vorläufige Thumbnails eines Laufs mit `--no-redact` heißen `.flagged_thumbs-unredacted-<zufällig>.tmp`. Ein Lauf mit Schwärzung entfernt sie zu Beginn, unabhängig vom Alter.

## Datenmodell

`Document` erhält nur im Speicher: Flächen der Gesichter, Flächen der Kennzeichen und die Seriennummern für die Bereinigung. Nichts davon wird serialisiert.

Neu im JSON, Schemaversion bleibt 1:

```json
{
  "text": { "status": "found", "items": ["Rathaus", "Marktplatz"] },
  "faces": { "status": "found", "count": 3 },
  "plates": { "status": "none", "count": 0 },
  "redaction": { "status": "applied" }
}
```

| Feld | Regel |
| :--- | :--- |
| `text.items` | je Stelle ein Text in Leserichtung, bereinigt nach den Regeln 2 bis 5 des Kerns; höchstens 200 Texte zu höchstens 200 Zeichen, mehr mit Warnung |
| `faces.count`, `plates.count` | fehlen bei `undetermined`; `0` steht nur bei `none` |
| `text.status` | `none`, wenn kein Text mit einer Sicherheit ab 0,5 und kein Kennzeichen gefunden wurde; bleiben nach der Bereinigung keine übrig, `found` mit leerer Liste |
| `redaction.status` | `applied` (etwas geschwärzt), `not_needed` (geprüft, nichts gefunden), `disabled` (`--no-redact`), `unavailable` (gescheitert) |
| `thumbnails` | bei `unavailable` wie bisher `undetermined`, leere Liste und Warnung `redaction_unavailable` |

## Kommandozeile

- Der Hinweis, dass es die Schwärzung noch nicht gibt, entfällt.
- Entsteht wegen gescheiterter Schwärzung kein Thumbnail, nennt eine Meldung auf stderr das Foto und den Grund. Die Zusammenfassung nennt die Zahl dieser Fotos, sofern es welche gibt. Das Foto gilt als verarbeitet; der Exit-Code ändert sich nicht.
- Der Text eines Kennzeichens erscheint in keiner Meldung.

## Speicher und Zeit

- Wie viele Fotos gleichzeitig durch die Modelle laufen, ist begrenzt. Die Umsetzung misst den Spitzenverbrauch mit Fotos von 12 und 48 Megapixeln und setzt die Grenze so, dass 3 GiB eingehalten werden. Ausgangswert ist 4.
- Gemessen und in der README genannt wird auch die Zeit je Foto.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `stages::privacy_redact` | `redaction_test::default_run_writes_thumbnails` |
| AC-2 | `stages::privacy_redact` | `redaction_test::regions_pixelated_rest_unchanged` |
| AC-3 | `Document::display_image` | `redaction_test::failure_yields_json_without_thumbnails` |
| AC-4 | `stages::privacy_redact` | `redaction_test::few_blocks_for_any_size` |
| AC-5 | `stages::privacy_redact` | `redaction_test::no_redact_keeps_image` |
| AC-6 | `stages::privacy_redact`, `pipeline::output` | `redaction_test::no_unredacted_file_is_written` |
| AC-7 | `pipeline::output` | `redaction_test::earlier_thumbnails_are_removed` |
| AC-8 | `stages::vision` | `face_test::faces_found_in_all_rotations` |
| AC-9 | `stages::vision` | `face_test::no_face_on_other_photos` |
| AC-10 | `model::record` | `face_test::json_holds_only_the_count` |
| AC-11 | `stages::vision`, `stages::ocr_text` | `text_test::plates_found_also_in_large_photos` |
| AC-12 | `stages::ocr_text` | `text_test::plate_inside_longer_line` |
| AC-13 | `stages::ocr_text`, `model::record` | `text_test::plate_text_never_leaves_the_program` |
| AC-14 | `model::cleanup` | `text_test::texts_are_cleaned_and_limited` |
| AC-15 | `model::record` | `text_test::none_differs_from_undetermined` |
| AC-16 | `stages::vision` | `text_test::models_are_embedded_and_unchanged` |
| AC-17 | `stages::vision` | `redaction_test::model_failure_does_not_stop_run` |
| AC-18 | `stages::vision` | `redaction_test::repeat_gives_same_result` |
| AC-19 | `pipeline::run` | `redaction_test::parallel_model_runs_are_limited`; Messung im Pull Request |
| AC-20 | `model::record` | `redaction_test::schema_version_stays_one` |

Die großen Fotos für AC-8 und AC-11 entstehen im Test aus den kleinen Testbildern, wie in der Messung zu ADR 0007.

Die Tests `no_thumbnail_without_no_redact` und `stage_order_is_fixed` des Kerns prüfen den alten Stand und werden angepasst: der erste mit einer gescheiterten Erkennung, der zweite mit der neuen Reihenfolge.

## Sicherheit

| Regel der Verfassung | Umsetzung |
| :--- | :--- |
| _Security_ 3 | Kennzeichentexte bleiben in der Stufe `ocr-text`; ins Dokument gelangen nur Flächen und Anzahl |
| _Security_ 4 | `display_image()` bleibt der einzige Zugang; ohne Ergebnis beider Erkennungen kein Bild |
| _Security_ 7 | Grenzen für Zeilen, Breite, Textlänge und gleichzeitige Modellläufe |
| _Strikte Regeln_ 2 | „nicht bestimmbar“ und „nichts gefunden“ sind getrennt; keine geschätzten Werte |

## Offene Punkte

- Verpixeln ist kein Löschen: Grobe Farben bleiben erhalten. Wer das Foto mit bekannten Personen vergleicht, könnte Rückschlüsse ziehen.
- Metadaten können Kennzeichen als freien Text enthalten, etwa in der Bildbeschreibung. Sie bleiben nach der Entscheidung zum Kern erhalten.
