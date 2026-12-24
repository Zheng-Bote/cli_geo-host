---
feature: photo-insights
status: draft
archive-after:
touches:
  - Cargo.toml
  - Cargo.lock
  - src/**
  - tests/**
  - data/**
  - tools/**
  - NOTICE
---

# Tech Spec — Schlagwörter, Duplikate und Wetter (`photo-insights`)

Setzt das PRD [`docs/prd/photo-insights.md`](../prd/photo-insights.md) um und ergänzt die Tech Specs [des Kerns](core-pipeline.md) und [der Schwärzung](privacy-redaction.md). Es gelten zusätzlich die ADRs [0008](../adr/0008-tagging-model.md), [0009](../adr/0009-weather-service.md) und [0010](../adr/0010-sha256-crate.md). „AC“ ohne Zusatz meint die Kriterien dieses Features.

## Architektur

| Pfad | Aufgabe |
| :--- | :--- |
| `src/stages/ai_tagging.rs` | Stufe `ai-tagging`: Begriffe auswählen |
| `src/stages/vision/clip.rs` | CLIP laden und auswerten; `rten` bleibt auf `vision/` beschränkt |
| `src/stages/duplicate.rs` | Stufe `duplicate`: Fingerabdruck des Fotos berechnen |
| `src/stages/weather_enrich.rs` | Stufe `weather-enrich`: Ort und Stunde bestimmen, Dienst fragen |
| `src/pipeline/duplicates.rs` | Fotos eines Laufs vergleichen, JSON nachtragen |
| `src/pipeline/weather.rs` | Open-Meteo: Anfrage, Rate, Zwischenspeicher |
| `src/pipeline/tag_model.rs` | Modelldatei finden, lesen und prüfen |
| `data/labels/` | `labels.txt`, `labels.bin`, Lizenztext, Quellenangabe |
| `tools/fetch-tag-model.sh` | Modelldatei laden und prüfen |

`STAGE_ORDER` hat damit alle zwölf Stufen: `Metadata`, `ImageConvert`, `ReverseGeo`, `CountryFlag`, `AiTagging`, `Duplicate`, `Timeline`, `WeatherEnrich`, `OcrText`, `FaceDetection`, `PrivacyRedact`, `Thumbnail`.

### Schnittstellen

```rust
pub struct StageContext<'a> {
    // wie bisher: settings, places, text, faces
    pub tagger: &'a dyn Tagger,
    /// `None` ohne `--weather` oder mit `--offline`: Dann gibt es keine Anfrage.
    pub weather: Option<&'a dyn WeatherService>,
}

pub trait Tagger: Sync {
    /// Alle Begriffe mit Wahrscheinlichkeit, absteigend sortiert.
    fn tags(&self, image: &ImageData) -> Result<Vec<Tag>, VisionError>;
}

pub trait WeatherService: Sync {
    fn at(&self, at: QueryCoord, hour: UtcHour) -> Result<Option<Weather>, WeatherError>;
}
```

- `run_with` nimmt die austauschbaren Teile künftig gebündelt entgegen (`Services`), statt für jeden einen eigenen Parameter zu bekommen.
- `UtcHour` ist eine auf die Stunde abgerundete Zeit in UTC. Minuten können den Dienst deshalb nicht erreichen, ebenso wenig genaue Koordinaten.
- Fehler der drei Stufen lassen kein Foto fehlschlagen. Sie führen zu `undetermined` und einer Warnung ohne Pfad.

## Schlagwörter

- **Ort der Datei:** `--tag-model`, sonst `clip-vit-b32-vision-int8.onnx` im Ordner der ausführbaren Datei. Symbolische Links zum Programm werden vorher aufgelöst.
- **Prüfung:** einmal je Lauf vor dem ersten Foto, sofern es Fotos gibt: reguläre Datei, genau 88 648 877 Byte, SHA-256 nach ADR 0008. Geladen wird aus den geprüften Bytes, nicht noch einmal von der Platte.
- **Fehlt die Datei oder passt sie nicht:** Alle Fotos bekommen `undetermined` und die Warnung `tag_model_unavailable`. `RunReport` erhält eine Liste von Hinweisen; die Kommandozeile gibt sie einmal auf stderr aus und nennt das Skript.
- **Auswertung** wie im Quellprojekt (`plugins/ai-tagging/src/clip.rs`): kürzere Seite auf 224 Pixel, mittlerer Ausschnitt, Vektor auf Länge 1, Softmax mit Faktor 100 über alle Begriffe. Höchstens fünf Begriffe ab 0,10.
- Der Durchlauf zählt zu den höchstens vier gleichzeitigen Modellläufen und steht in einem eigenen `catch_unwind`.
- **Begriffe:** `labels.bin` enthält die SHA-256 von `labels.txt`. Ein Test vergleicht beide.
- **Skript:** `tools/fetch-tag-model.sh [Zielordner]` lädt mit `curl` nur über HTTPS in eine vorläufige Datei, prüft die SHA-256 und benennt erst dann um. Eine schon vorhandene richtige Datei bleibt.

## Duplikate

### Fingerabdruck

Die Stufe berechnet zwei Werte und legt sie nur im Speicher ab:

- SHA-256 der Originaldatei,
- dHash mit 64 Bit wie im Quellprojekt (`plugins/duplicate/src/lib.rs`): aufrechtes Arbeitsbild in Graustufen, 9 × 8 Pixel, je Bit „heller als der rechte Nachbar“.

### Vergleich

- **Identisch:** gleiche SHA-256.
- **Ähnlich:** nicht identisch, höchstens 4 Bit Unterschied und Seitenverhältnisse, die höchstens 2 % voneinander abweichen.
- Bilder fast ohne Helligkeitsunterschiede, etwa ein leerer Himmel, haben keinen brauchbaren dHash. Unterscheiden sich im 9 × 8 Pixel großen Bild hellster und dunkelster Wert um weniger als 8 von 255, wird nur auf „identisch“ geprüft.

Eine Messung vom 2026-12-24 an 67 verschiedenen Fotos stützt die Grenze. Kopien mit 1024, 300 und 128 Pixeln Breite als JPEG wichen höchstens 3 Bit vom Original ab. Verschiedene Fotos unterschieden sich um mindestens 7 Bit. Fast gleiche Serienaufnahmen waren nicht dabei.

### Nachtrag im JSON

Welche Fotos doppelt sind, steht erst fest, wenn alle fertig sind. Trotzdem soll jedes Foto sofort sein JSON bekommen, damit ein abgebrochener Lauf nichts Fertiges verliert:

1. Jedes Foto schreibt sein JSON wie bisher, zunächst mit `duplicates.status` `undetermined` und der Warnung `duplicates_not_compared`.
2. Nach dem letzten Foto vergleicht die Pipeline die Fingerabdrücke der erfolgreichen Fotos, sortiert nach Pfad.
3. Sie liest jede JSON-Datei erneut (höchstens 8 MiB, nur reguläre Dateien), ersetzt `duplicates`, entfernt die Warnung und schreibt atomar.

- Bei weniger als zwei erfolgreichen Fotos entfällt der Nachtrag. Es bleibt bei `undetermined`.
- Scheitert ein Nachtrag, bleibt die erste Fassung gültig. Das Foto gilt als verarbeitet, der Lauf gibt einen Hinweis aus.
- `serde_json` erhält das Feature `float_roundtrip`, damit Zahlen beim erneuten Lesen unverändert bleiben.
- Ein Nachtrag ändert `processed_at` nicht.

## Wetter

- **Voraussetzungen:** `--weather` ohne `--offline`, Koordinaten, Aufnahmezeit mit `precision: "second"` und bekanntem Versatz. Die Zeit muss aus EXIF oder XMP stammen, nicht aus Dateiname oder Änderungszeit. Fehlt etwas, nennt die Warnung den Grund, und es gibt keine Anfrage.
- **Anfrage:** `GET https://archive-api.open-meteo.com/v1/archive?latitude=<x.xx>&longitude=<x.xx>&start_date=<Tag>&end_date=<Tag>&timezone=GMT&hourly=temperature_2m,weather_code,relative_humidity_2m,precipitation,is_day`
- **Zeitraum:** 1. Januar 1940 bis zum Vortag in UTC. Den heutigen Tag bestimmt die Pipeline, nicht die Stufe.
- **Zwischenspeicher:** je gerundetem Ort und Tag eine Antwort mit allen Stunden, auch bei Fehlern. Ein Mutex umschließt Zwischenspeicher, Wartezeit und Anfrage, wie bei den Ortsnamen. Beide Dienste haben getrennte Zähler und warten nicht aufeinander.
- **Grenzen:** 0,2 s Abstand, 2000 Anfragen je Lauf, Abbruch nach 403 oder 429, keine Wiederholung. `Transport` und `Clock` aus `geocoder.rs` ziehen in ein gemeinsames Modul um.
- **Antwort prüfen:** Die gesuchte Stunde muss in `hourly.time` stehen. Werte außerhalb plausibler Grenzen (−100 bis 70 °C, 0 bis 100 %, 0 bis 500 mm) gelten als fehlend. Fehlen alle Messwerte, ist das Wetter nicht bestimmbar.
- **Übernahme:** Mit `--weather` übernimmt die Pipeline das Wetter aus der alten JSON-Datei nach denselben Regeln wie `place`, wenn zusätzlich `weather.hour` übereinstimmt.
- **Texte und Emoji:** Tabelle der WMO-Codes aus dem Quellprojekt, bei klarem Himmel nachts mit eigenem Emoji. Ein unbekannter Code steht ohne Text im JSON.

## Datenmodell

`Document` erhält nur im Speicher den Fingerabdruck. Neu im JSON, Schemaversion bleibt 1:

```json
{
  "tags": {
    "status": "found",
    "model": "clip-vit-b32",
    "items": [{ "label": "a village", "confidence": 0.62 }]
  },
  "duplicates": {
    "status": "found",
    "items": [{ "file": "2010/IMG_2.jpg", "kind": "similar" }]
  },
  "weather": {
    "status": "found",
    "hour": "2026-05-03T12:00:00Z",
    "temperature_c": 18.4,
    "condition": "Partly cloudy",
    "wmo_code": 2,
    "emoji": "⛅",
    "humidity_percent": 55,
    "precipitation_mm": 0.0,
    "source": "open-meteo",
    "attribution": "Weather data by Open-Meteo.com",
    "url": "https://open-meteo.com/",
    "license": "CC BY 4.0"
  }
}
```

| Feld | Regel |
| :--- | :--- |
| `tags.status` | `none`, wenn kein Begriff 0,10 erreicht; `undetermined` ohne Modell oder bei einem Fehler |
| `tags.items.confidence` | auf zwei Stellen gerundet |
| `duplicates.items.file` | Pfad relativ zum übergebenen Ordner, immer mit `/`; nach Pfad sortiert, höchstens 100, mehr mit Warnung |
| `duplicates.items.kind` | `identical` oder `similar` |
| `weather.status` | `found`, `undetermined` oder `disabled`; ohne `--weather` und mit `--offline` steht nur `disabled` |
| einzelne Messwerte | fehlen, wenn der Dienst keinen Wert liefert |

Pfade ohne gültiges UTF-8 kann es unter den Treffern nicht geben: Unterordner mit solchen Namen nehmen am Vergleich nicht teil, solche Dateien schlagen schon im Kern fehl.

## Kommandozeile

- Neu sind `--weather` und `--tag-model <FILE>`. Der Hilfetext von `--weather` nennt die Beschränkung auf nicht kommerzielle Nutzung.
- `--weather` zusammen mit `--offline` ist erlaubt; `--offline` gewinnt, mit einem Hinweis auf stderr.
- Eine mit `--tag-model` genannte, aber unbrauchbare Datei ist kein ungültiger Aufruf, sondern führt zum selben Hinweis wie eine fehlende.

## Speicher und Zeit

- Das Modell belegt rund 0,1 GB, einmal je Lauf. Die Umsetzung misst den Spitzenverbrauch erneut mit Fotos von 12 und 48 Megapixeln.
- Fingerabdrücke belegen je Foto unter 1 KB. Der Vergleich prüft jedes Paar; bei 10 000 Fotos sind das rund 100 Millionen Vergleiche von 64-Bit-Zahlen, also deutlich unter einer Sekunde.

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `stages::vision` | `tags_test::expected_labels_on_test_photos` (braucht das Modell) |
| AC-2 | `stages::ai_tagging` | `tags_test::at_most_five_known_labels` |
| AC-3 | `data/labels` | `tags_test::no_personal_attributes_in_labels` |
| AC-4 | `pipeline::tag_model` | `tags_test::missing_or_changed_model_gives_one_notice` |
| AC-5 | `stages::ai_tagging` | `tags_test::none_differs_from_undetermined` |
| AC-6 | `pipeline::duplicates` | `duplicates_test::identical_files_name_each_other` |
| AC-7 | `stages::duplicate` | `duplicates_test::copies_are_similar_other_photos_are_not` |
| AC-8 | `pipeline::duplicates` | `duplicates_test::result_is_independent_of_finish_order` |
| AC-9 | `pipeline::duplicates` | `duplicates_test::relative_paths_and_untouched_originals` |
| AC-10 | `pipeline::duplicates` | `duplicates_test::single_and_failed_photos` |
| AC-11 | `stages::weather_enrich` | `weather_test::values_of_the_capture_hour` |
| AC-12 | `stages::weather_enrich` | `weather_test::undetermined_without_requirements` |
| AC-13 | `pipeline::weather` | `weather_test::request_holds_only_rounded_place_and_day` |
| AC-14 | `pipeline::run` | `weather_test::disabled_without_option_or_offline` |
| AC-15 | `pipeline::weather` | `weather_test::one_request_per_place_and_day_and_limits` |
| AC-16 | `pipeline::weather` | `weather_test::bad_answers_only_warn` |
| AC-17 | `pipeline::order` | `insights_test::all_stages_in_source_order` |
| AC-18 | `pipeline::run` | `insights_test::tagging_shares_the_model_limit`; Messung im Pull Request |
| AC-19 | `pipeline::duplicates` | `insights_test::record_is_complete_before_comparison` |
| AC-20 | `model::record` | `insights_test::schema_version_stays_one` |

- Tests mit Modell sind mit `#[ignore = "needs the tag model"]` markiert. Die CI lädt die Datei mit dem Skript, hält sie im Cache und führt danach nur diese Tests zusätzlich aus. Kein anderer Test braucht das Netz oder das Modell.
- Bestehende Tests, die Einzelbild und Ordner vergleichen (`input_test::single_equals_folder_and_repeat`), nehmen `duplicates` und die zugehörige Warnung aus; das erlaubt die Verfassung (_Architektur_ 6).

## Sicherheit

| Regel der Verfassung | Umsetzung |
| :--- | :--- |
| _Architektur_ 1 | Das Modell sind Daten mit fester Prüfsumme, kein nachladbarer Code |
| _Architektur_ 4 | Netz, Uhr und Modelldatei liegen in der Pipeline; die Stufen sehen nur Schnittstellen |
| _Security_ 3 | keine absoluten Pfade und keine Prüfsummen im JSON; `weather` nennt keine Koordinaten |
| _Security_ 5 | Anfrage nur mit `--weather`, nur HTTPS, `--offline` schaltet alles ab |
| _Security_ 6 | `QueryCoord` und `UtcHour` erlauben nur gerundete Werte; Grenzen des Diensts im Programm |
| _Security_ 7 | Größe von Modell, Antwort und JSON-Datei begrenzt; Antwortwerte geprüft |
| _Strikte Regeln_ 2 | „nichts gefunden“, „nicht bestimmbar“ und „abgeschaltet“ sind getrennt |

## Offene Punkte

- Die Grenze von 4 Bit beruht auf wenigen Fotos. Bei Serienaufnahmen kann sie zu eng, bei schlichten Motiven zu weit sein.
- Relative Pfade der Treffer verraten Ordnernamen. Wer `web` veröffentlicht, veröffentlicht sie mit; die README weist darauf hin.
