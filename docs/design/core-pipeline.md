---
feature: core-pipeline
status: draft
archive-after:
touches:
  - Cargo.toml
  - src/**
  - tests/**
  - data/**
  - tools/**
  - NOTICE
  - LICENSE
---

# Tech Spec — Kern (`core-pipeline`)

Setzt das PRD [`docs/prd/core-pipeline.md`](../prd/core-pipeline.md) um. Die Verfassung hat Vorrang; diese Tech Spec darf sie präzisieren, nie lockern. Es gelten die ADRs [0001](../adr/0001-image-codecs.md), [0002](../adr/0002-offline-geodata.md), [0003](../adr/0003-geocoding-service.md) und [0004](../adr/0004-core-dependencies.md).

## Architektur

Ein Cargo-Paket `flagged_thumbs` mit Bibliothek (`src/lib.rs`) und Programm (`src/main.rs`). Das Entwicklerwerkzeug `tools/geodata-import` ist ein eigenes Workspace-Mitglied und wird nicht ausgeliefert.

| Schicht | Pfad | Aufgabe | darf nutzen |
| :--- | :--- | :--- | :--- |
| Kommandozeile | `src/main.rs`, `src/cli.rs` | Optionen prüfen, Meldungen, Zusammenfassung, Exit-Code | alle darunter |
| Pipeline | `src/pipeline/` | Fotos finden, Threads, Reihenfolge, Dateien schreiben, Zugriff auf Netz und Uhr | Stufen, Datenmodell |
| Stufen | `src/stages/` | je Stufe ein Modul; Schnittstellen in `ports.rs` | Datenmodell |
| Datenmodell | `src/model/` | `Document`, `PhotoRecord`, Einstellungen | nichts davon |

### Reihenfolge

Die Reihenfolge steht als Konstante in `src/pipeline/order.rs` und ist nicht einstellbar:

```rust
pub const STAGE_ORDER: [StageId; 6] = [
    StageId::Metadata,
    StageId::ImageConvert,
    StageId::ReverseGeo,
    StageId::CountryFlag,
    // später: AiTagging, Duplicate
    StageId::Timeline,
    // später: WeatherEnrich, OcrText, FaceDetection, PrivacyRedact
    StageId::Thumbnail,
];
```

### Ablauf je Foto

1. Datei lesen (höchstens 512 MiB), Format am Inhalt erkennen, Pixelzahl aus dem Kopf prüfen.
2. Stufen in `STAGE_ORDER` ausführen, alles in einem `catch_unwind`.
3. Aus `Document` den veröffentlichbaren `PhotoRecord` bilden.
4. Alte Ausgaben dieses Fotos entfernen, neue Thumbnails schreiben, zuletzt die JSON-Datei. Eine vorhandene JSON-Datei bedeutet damit immer: Die Ausgabe ist vollständig.

Schlägt Schritt 1 oder 2 fehl, entfernt die Pipeline die alten Ausgaben und zählt das Foto als fehlgeschlagen. Bricht der Lauf vorher ab, bleibt die alte Ausgabe unverändert.

### Threads und Speicher

- Arbeitsthreads: so viele, wie `available_parallelism` meldet, höchstens einer je Foto.
- Gleichzeitig sind höchstens 150 Megapixel in Arbeit und zusammen höchstens 512 MiB Originaldateien im Speicher. Ein Thread wartet, bis sein Foto in dieses Budget passt. Die Umsetzung misst den Spitzenverbrauch mit Fotos von 12 und 48 Megapixeln; über 3 GiB wird das Budget gesenkt.
- Fotos werden nach Pfad sortiert verteilt. Meldungen erscheinen in der Reihenfolge der Fertigstellung.

## Schnittstellen

### Stufen und Zugriffe

```rust
pub trait Stage {
    fn id(&self) -> StageId;
    fn run(&self, doc: &mut Document, ctx: &StageContext) -> Result<(), StageError>;
}

pub struct StageContext<'a> {
    pub settings: &'a Settings,
    /// `None` bei `--offline`: Dann gibt es keinen HTTP-Client.
    pub places: Option<&'a dyn PlaceService>,
}

pub trait PlaceService: Sync {
    fn reverse(&self, at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError>;
}
```

- `StageError` lässt das Foto fehlschlagen. Alles andere, etwa ein nicht erreichbarer Dienst, trägt die Stufe als Warnung im Dokument ein.
- `QueryCoord` rundet im Konstruktor auf zwei Nachkommastellen. Genauere Koordinaten können den Dienst deshalb nicht erreichen.
- Änderungszeit und Inhalt der Datei legt die Pipeline ins Dokument. Den Zeitpunkt der Verarbeitung setzt sie beim Bilden des `PhotoRecord`. Keine Stufe greift auf Dateisystem oder Uhr zu.
- Thumbnails legt die Stufe als kodierte Bytes im Dokument ab. Den Ablageort kennt nur die Pipeline.

### Online-Dienst

- `GET <geocoder-url>?format=jsonv2&lat=<x.xx>&lon=<x.xx>&zoom=13&accept-language=en`
- Ein Mutex umschließt Zwischenspeicher, Wartezeit und Anfrage. Zwischen dem Ende einer Anfrage und dem Beginn der nächsten liegt mindestens eine Sekunde.
- Eine gültige Antwort ohne Ort, etwa auf offener See, gilt als „nichts gefunden“ und wird ebenso gemerkt.
- Der HTTP-Zugriff liegt hinter der Schnittstelle `Transport`. Tests ersetzen ihn.
- Adressen mit Zugangsdaten, Abfrageteil oder Fragment werden als ungültiger Aufruf abgelehnt.

### Kommandozeile

- Optionen und Vorgaben stehen im PRD. `--sizes` erlaubt ein bis acht Werte von 16 bis 8192, sortiert und ohne Doppelte.
- Ein Ordner namens `web` als Eingabe ist ein ungültiger Aufruf, ebenso ein Foto, das in einem solchen Ordner liegt.
- Die Zusammenfassung geht nach stdout, alle anderen Meldungen gehen nach stderr. Dort dürfen Pfade stehen, im JSON nicht.
- Ist `web` ein symbolischer Link oder kein Ordner, schlagen alle Fotos dieses Ordners fehl (Exit-Code `1`).

### Dateinamen in `web`

| Datei | Name | Beispiel |
| :--- | :--- | :--- |
| JSON | `<Originalname>.json` | `IMG_1.jpg.json` |
| Thumbnail | `<Originalname>.<Größe>.<avif\|jpg>` | `IMG_1.jpg.512.avif` |

- Der Originalname enthält die Endung, deshalb überschreiben sich gleichnamige Fotos nicht.
- Dateien nach genau diesem Muster gelten als Ausgabe des Fotos und werden bei einem neuen Lauf ersetzt. Alle anderen bleiben unberührt.
- Ist ein Name kein gültiges UTF-8 oder samt Zusatz zu lang für das Dateisystem, schlägt das Foto fehl.
- Vorläufige Dateien heißen `.flagged_thumbs-<zufällig>.tmp`. Reste, die älter als eine Stunde sind, entfernt der nächste Lauf.

## Datenmodell

### `Document` und `PhotoRecord`

`Document` lebt nur im Speicher. Es enthält auch nicht veröffentlichbare Werte: Originalbytes, genaue Koordinaten und das Arbeitsbild. Es implementiert `Serialize` nicht. Nur `PhotoRecord` wird geschrieben; seine Felder entstehen einzeln und ausdrücklich. So kann kein neues internes Feld unbemerkt ins JSON gelangen.

`Document::display_image()` ist der einzige Weg zu einem Bild für Thumbnails. Es liefert bei verlangter Schwärzung einen Fehler, solange kein geschwärztes Bild vorliegt. Die zweite Stufe des Projekts ergänzt nur dieses Bild.

### JSON-Schema, Version 1

```json
{
  "schema_version": 1,
  "generator": { "name": "flagged_thumbs", "version": "0.1.0" },
  "processed_at": "2026-12-24T12:00:00Z",
  "file": { "name": "IMG_1.jpg", "format": "jpeg", "size_bytes": 3145728, "width": 4000, "height": 3000 },
  "metadata": {
    "status": "found",
    "camera_make": "Beispiel",
    "camera_model": "Modell 1",
    "raw": { "exif": {}, "iptc": {}, "xmp": {} }
  },
  "location": {
    "status": "found",
    "latitude": 48.14,
    "longitude": 11.58,
    "altitude_m": 519,
    "place": {
      "status": "found",
      "source": "geonames",
      "attribution": "GeoNames",
      "license": "CC BY 4.0",
      "country_code": "DE",
      "country": "Germany",
      "region": "Bavaria",
      "county": "Upper Bavaria",
      "city": "Munich",
      "local_country": "Deutschland",
      "local_region": "Bayern",
      "local_city": "München",
      "local_language": "de"
    }
  },
  "country": {
    "status": "found",
    "code": "DE",
    "name": "Germany",
    "flag_emoji": "🇩🇪",
    "continent": "Europe",
    "region": "Western Europe"
  },
  "timeline": {
    "status": "found",
    "taken_at": "2026-05-03T14:05:09",
    "precision": "second",
    "utc_offset": "+02:00",
    "source": "exif_datetime_original"
  },
  "redaction": { "status": "disabled" },
  "thumbnails": {
    "status": "found",
    "items": [
      { "label": "small", "file": "IMG_1.jpg.128.avif", "format": "avif", "width": 128, "height": 96 }
    ]
  },
  "warnings": []
}
```

| Feld | Regel |
| :--- | :--- |
| `status` | `found` (bestimmt), `none` (nichts gefunden) oder `undetermined` (nicht bestimmbar, mit Eintrag in `warnings`) |
| `file.width`, `file.height` | Maße des aufrechten Bilds |
| `location.place` | Namen aus einer einzigen Quelle; fehlende Namen stehen nicht im JSON |
| `place.source` | `geonames` oder `openstreetmap`; beim Dienst mit `attribution` „© OpenStreetMap contributors“ und `license` „ODbL“ |
| `country` | Name, Kontinent und Weltregion aus CLDR, unabhängig von der Schreibweise in `place` |
| `timeline.utc_offset` | fehlt, wenn die Zeitzone unbekannt ist; dann steht `"timezone": "unknown"`. Stammt der Versatz aus `--timezone`, nennt `timezone` deren Wert |
| `timeline.precision` | `second` oder `date`; bei `date` enthält `taken_at` nur das Datum |
| `redaction.status` | `disabled` bei `--no-redact`, sonst in dieser Stufe `unavailable` |
| `thumbnails.items.label` | `small`, `medium`, `large` für 128, 512 und 1024 px, sonst die Größe als Text |
| `thumbnails` | bei `unavailable`: `undetermined`, leere Liste und Warnung `redaction_unavailable` |
| `warnings` | Liste aus `stage`, `code` und `message`, ohne Pfade |

Die Entfernung zum gefundenen Ort steht nicht im JSON, weil sie die gerundete Lage genauer eingrenzen würde. Neue Felder erhöhen die Schemaversion nicht; umbenannte, entfernte oder umgedeutete schon.

### Bereinigung der Rohdaten

`metadata` übernimmt Tags nach `metadata.raw`, außer eine dieser Regeln trifft zu:

1. Der Name enthält, ohne Rücksicht auf Groß- und Kleinschreibung, `gps`, `latitude`, `longitude`, `serial` oder `makernote`. Bei XMP zählt der ganze Pfad einschließlich der umgebenden Elemente.
2. Der Wert ist binär oder länger als 1024 Zeichen.
3. Der Wert enthält einen absoluten Pfad (Unix, Windows, UNC) oder eine `file:`-Adresse.
4. Der Wert enthält eine Seriennummer aus einem nach Regel 1 verworfenen Feld, sofern sie mindestens vier Zeichen lang ist.
5. Der Wert enthält eine Zahl, die höchstens 0,01° von der genauen Breite oder Länge des Fotos abweicht und mehr Nachkommastellen hat als eingestellt. Das gilt auch für Dezimalkommas und für Angaben in Grad, Minuten und Sekunden.

Die festen Felder wie `camera_model` durchlaufen die Regeln 2 bis 5 ebenfalls. IPTC und XMP liest die Stufe nur aus JPEG; bei den anderen Formaten bleiben `raw.iptc` und `raw.xmp` leer. Je Foto werden höchstens 2000 Tags und 4 MiB XMP gelesen; DTDs und Entitäten in XMP werden nicht aufgelöst.

### Aufnahmezeit

- Den Versatz liefern die EXIF-Tags `OffsetTimeOriginal`, `OffsetTimeDigitized` und `OffsetTime`, jeweils nur für ihre eigene Zeitangabe. Bei XMP steht er im Wert selbst.
- `--timezone` gilt nur ohne eigenen Versatz. Bei doppelten Zeiten der Zeitumstellung zählt die frühere. Gibt es die Zeit in der Zone nicht, bleibt die Zeitzone unbekannt, mit Warnung.
- Im Dateinamen werden `JJJJ-MM-TT_hhmmss`, `JJJJ-MM-TT` und Unix-Millisekunden (13 Ziffern) erkannt. Ein Name nur mit Datum ergibt `precision: "date"`; das Quellprojekt setzte dafür 12 Uhr ein.
- Unix-Millisekunden und Änderungszeit sind absolute Zeiten. Sie stehen in der Zone aus `--timezone`, sonst in UTC.

### Übernahme früherer Ergebnisse des Dienstes

Vor den Stufen liest die Pipeline die alte JSON-Datei, höchstens 8 MiB und nur als reguläre Datei. Übernommen wird `place` nur, wenn alles zutrifft: gleiche Schemaversion, `source` ist `openstreetmap`, `--gps-decimals` ist mindestens 2, und die auf zwei Stellen gerundeten Koordinaten stimmen überein. Eine unlesbare alte Datei wird ignoriert.

## Umsetzung der Akzeptanzkriterien

Alle Testdateien heißen `tests/<Bereich>_test.rs`. So findet `sdd` die Kennungen ohne Änderung an `sdd.config.yaml`. Kein Test braucht das Netz.

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `pipeline::discover` | `input_test::single_photo_only` |
| AC-2 | `pipeline::discover` | `input_test::folder_and_recursive` |
| AC-3 | `pipeline::run` | `input_test::single_equals_folder_and_repeat` |
| AC-4 | `pipeline::process_photo` | `robustness_test::broken_photos_do_not_stop_run` |
| AC-5 | `cli` | `cli_test::summary_and_exit_codes` |
| AC-6 | `model::record` | `output_test::record_is_complete` |
| AC-7 | `pipeline::names` | `output_test::same_stem_does_not_collide` |
| AC-8 | `pipeline::output` | `output_test::originals_unchanged_and_symlink_rejected` |
| AC-9 | `pipeline::output` | `output_test::killed_run_leaves_no_partial_files` |
| AC-10 | `pipeline::output` | `output_test::stale_outputs_removed_foreign_kept` |
| AC-11 | `stages::metadata` | `privacy_test::no_paths_serials_or_exact_coordinates` |
| AC-12 | `model::record` | `output_test::status_values_are_distinct` |
| AC-13 | `stages::image_convert` | `image_test::formats_detected_by_content` |
| AC-14 | `stages::image_convert` | `image_test::orientation_applied_once` |
| AC-15 | `stages::thumbnail` | `image_test::sizes_and_formats` |
| AC-16 | `Document::display_image` | `privacy_test::no_thumbnail_without_no_redact` |
| AC-17 | `stages::thumbnail` | `privacy_test::thumbnails_carry_no_metadata` |
| AC-18 | `stages::reversegeo` | `geo_test::offline_place_without_service` |
| AC-19 | `QueryCoord`, `pipeline::geocoder` | `geo_test::request_is_rounded_and_minimal` |
| AC-20 | `pipeline::geocoder` | `geo_test::rate_and_reuse` |
| AC-21 | `StageContext::places` | `geo_test::offline_opens_no_connection` |
| AC-22 | `pipeline::geocoder` | `geo_test::service_errors_leave_place_undetermined` |
| AC-23 | `stages::countryflag` | `country_test::all_codes_complete` |
| AC-24 | `stages::timeline` | `timeline_test::source_priority` |
| AC-25 | `stages::timeline` | `timeline_test::timezone_only_if_known` |
| AC-26 | `pipeline::order` | `pipeline_test::stage_order_is_fixed` |
| AC-27 | `stages::image_convert` | `image_test::icc_converted_to_srgb` |
| AC-28 | `cli`, `pipeline::geocoder` | `cli_test::geocoder_url_requires_https` |
| AC-29 | `pipeline::geocoder` | `geo_test::stops_after_block_or_limit` |
| AC-30 | `model::record` | `geo_test::attribution_in_json` |

Ein zusätzlicher Test prüft die SHA-256 von `places.bin` (ADR 0002). Testbilder kommen mit Quellenangabe aus dem Quellprojekt. EXIF, IPTC und XMP für einzelne Fälle erzeugt ein Hilfsmodul in `tests/common`.

## Sicherheit

| Regel der Verfassung | Umsetzung |
| :--- | :--- |
| _Security_ 1 | Originale werden nur zum Lesen geöffnet; geschrieben wird nur über `pipeline::output` |
| _Security_ 2 | `web` wird vor jedem Foto als echter Ordner geprüft; Umbenennen und Löschen folgen keinen Links |
| _Security_ 3 | getrennter Typ `PhotoRecord`, Bereinigung der Rohdaten, keine Entfernungsangabe |
| _Security_ 4 | `display_image()` ist der einzige Zugang zu Anzeigebildern |
| _Security_ 5 und 6 | `QueryCoord`, fester Client nach ADR 0003, kein Client bei `--offline` |
| _Security_ 7 | Grenzen für Dateigröße, Pixel, Tags, XMP und Antwort; `catch_unwind` je Foto |

Zwischen Prüfung und Schreiben könnte ein anderer Prozess `web` durch einen Link ersetzen. Das Programm schützt nicht vor Angreifern, die im selben Ordner schreiben dürfen.

## Offene Punkte

- Bei mehr als 500 nötigen Anfragen hängt es von der Reihenfolge der Threads ab, welche Orte unbestimmt bleiben.
