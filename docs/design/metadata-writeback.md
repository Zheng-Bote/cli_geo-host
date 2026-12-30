---
feature: metadata-writeback
status: draft
archive-after:
touches:
  - constitution.md
  - src/**
  - tests/**
  - flagged_thumbs.toml.example
---

# Tech Spec — Verlustfreies Opt-in-Zurückschreiben von Metadaten ins Original (`metadata-writeback`)

Setzt das PRD [`docs/prd/metadata-writeback.md`](../prd/metadata-writeback.md) um. Es gilt [ADR 0014](../adr/0014-original-metadata-writeback.md). „AC“ ohne Zusatz meint die Kriterien dieses Features.

## Architektur

| Pfad | Aufgabe |
| :--- | :--- |
| `src/model/settings.rs` | `WritebackConfig` (`enabled`, `address`, `timezone`, `country_flag`, `keywords`, `overwrite`) im Datenmodell `Settings` |
| `src/config.rs` | Parsing und Validierung von `[writeback]` in `flagged_thumbs.toml` |
| `src/cli.rs` | Option `--write-original` (überschreibt `[writeback].enabled = false` auf `true`) |
| `src/pipeline/writeback.rs` | Pure-Rust verlustfreies Container-Writeback für JPEG (APP1 XMP + APP13 IPTC), PNG (`iTXt` XMP) und WebP (RIFF `XMP `) inkl. atomarem Schreiben und Symlink-Schutz |
| `src/pipeline/run.rs` | Führt `writeback::apply(path, &doc, settings)` nach Abschluss der Stufen aus, trägt eventuelle Warnungen ins `Document` ein, bevor `web/<name>.json` geschrieben wird |
| `flagged_thumbs.toml.example` | Abschnitt `[writeback]` mit allen Vorgaben dokumentieren |

Die Schichtregeln bleiben strikt gewahrt: Keine Stage schreibt Dateien; `writeback` lebt vollständig in `src/pipeline/`.

## Datenmodell (`src/model/settings.rs` & `src/pipeline/writeback.rs`)

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WritebackConfig {
    pub enabled: bool,      // default: false
    pub address: bool,      // default: true
    pub timezone: bool,     // default: true
    pub country_flag: bool, // default: true
    pub keywords: bool,     // default: true
    pub overwrite: bool,    // default: false
}
```

Interner Patch-Typ in `src/pipeline/writeback.rs`:

```rust
pub struct MetadataPatch {
    pub country_code: Option<String>,
    pub country: Option<String>,
    pub state: Option<String>,
    pub city: Option<String>,
    pub country_local: Option<String>,
    pub state_local: Option<String>,
    pub city_local: Option<String>,
    pub address_english: Option<String>,
    pub address_local: Option<String>,
    pub continent: Option<String>,
    pub flag_unicode: Option<String>,
    pub timezone: Option<String>,
    pub keywords: Vec<String>,
    /// Vorbereitung für Feature 3 (`photo-description`): noch leer in diesem Feature.
    pub description: Option<String>,
}
```

- `address_english`: nicht-leere Werte aus `[city, state, country]` mit `", "` verbunden.
- `address_local`: nicht-leere Werte aus `[city_local, state_local, country_local]` mit `", "` verbunden.
- `timezone`: nur gesetzt, wenn `doc.timeline().timezone` vorhanden und `!= "unknown"`.
- `keywords`: alle `item.label` aus `doc.tags().items` (bei `doc.tags().status == Status::Found`).
- Ist der Patch komplett leer (nichts zu schreiben), wird das Original **nicht** angefasst.

## XMP-Zusammenführung (`src/pipeline/writeback.rs`)

- Liest ein vorhandenes XMP-Paket (falls im Container vorhanden) als UTF-8.
- Nutzt `quick-xml` (bereits in `Cargo.toml`!) zum sicheren XML-Escaping (`&`, `<`, `>`, `"`, `'`) und zum Prüfen vorhandener Properties im `<rdf:Description>`-Block, sodass **alle fremden XMP-Einträge** (z. B. `xmp:CreateDate`, `xmp:Rating`, Lightroom-Tags) vollständig erhalten bleiben.
- Fehlt ein XMP-Paket, wird ein sauberes Standard-XMP-Dokument (`<x:xmpmeta>` / `<rdf:RDF>` / `<rdf:Description>`) mit den Namespaces `xmlns:dc="http://purl.org/dc/elements/1.1/"` und `xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/"` erzeugt.
- Für skalare Felder (`photoshop:City`, `dc:AddressEnglish`, `photoshop:Timezone`, `photoshop:FlagUnicode`, …):
  - Bei `overwrite == false`: nur schreiben, wenn das Feld im bestehenden XMP noch nicht (oder leer) vorhanden ist.
  - Bei `overwrite == true`: bestehenden Wert ersetzen bzw. neu einfügen.
- Für `dc:subject` (`keywords`):
  - Bestehende `<rdf:li>`-Einträge werden gelesen; bei `overwrite == false` werden neue Keywords fallunabhängig dedupliziert angehängt; bei `overwrite == true` wird die Liste ersetzt.
- Für JPEG gilt die XMP-Standardgrenze von 65 502 Bytes im APP1-Segment; wird sie überschritten, schlägt das Writeback mit einer Warnung fehl, ohne das Original anzutasten.

## Container-Injektion (verlustfrei, reines Rust)

### JPEG

1. Prüft SOI (`0xFF 0xD8`) und durchläuft alle Segmente bis SOS (`0xFF 0xDA`).
2. Alle Nicht-XMP- und Nicht-Photoshop-IPTC-Segmente (insbesondere EXIF-APP1, ICC-APP2, DQT, DHT, SOF, sowie SOS + gesamte komprimierte Bilddaten bis EOF) werden **unverändert** übernommen.
3. Ein vorhandenes XMP-APP1-Segment (`0xFF 0xE1` + `http://ns.adobe.com/xap/1.0/\0`) wird aktualisiert (oder vor SOS neu eingefügt).
4. Ein vorhandenes APP13-Photoshop-Segment (`0xFF 0xED` + `Photoshop 3.0\0`) wird geparst: fremde `8BIM`-Ressourcen bleiben erhalten, der IPTC-Block (`0x0404`) wird mit UTF-8-Marker (`1:90` = `ESC % G`) und den freigegebenen Record-2-Datasets (`2:25` Keywords, `2:90` City, `2:95` Province-State, `2:100` CountryCode, `2:101` CountryName) zusammengeführt und mit korrekter 2-Byte-Ausrichtung neu verpackt.

### PNG

1. Prüft die 8-Byte-PNG-Signatur und iteriert alle Chunks (`length`, `type`, `data`, `crc`).
2. Bestehende `iTXt`-Chunks mit Schlüsselwort `XML:com.adobe.xmp` werden ausgelesen und ersetzt; fehlt ein solcher Chunk, wird ein neuer unkomprimierter `iTXt`-Chunk (`XML:com.adobe.xmp\0\0\0\0\0` + XMP-UTF-8) direkt vor dem ersten `IDAT`-Chunk eingefügt.
3. IEEE-CRC32 wird in reinem Rust (256-Einträge-Tabelle) über `chunk_type || chunk_data` berechnet. Alle übrigen Chunks bleiben bytegleich.

### WebP

1. Prüft `RIFF` + Dateigröße + `WEBP` und parst die RIFF-Subchunks (mit 2-Byte-Padding).
2. Bestehender `XMP `-Chunk wird gelesen und ersetzt; fehlt er, wird er am Ende angehängt.
3. Liegt eine einfache `VP8 `- oder `VP8L`-Datei ohne `VP8X`-Header vor, wird ein gültiger `VP8X`-Chunk (10 Byte Payload: Flags `0x04` für XMP, Canvas-Breite/Höhe aus dem bereits von `image-convert` ermittelten Bildmaß bzw. Bitstream-Header) vorangestellt und die RIFF-Gesamtgröße aktualisiert. Bilddaten-Chunks bleiben bytegleich.

### Atomares Schreiben und Schutz

1. `fs::symlink_metadata(path)` prüfen: Symlink → `Err(WritebackError::Symlink)` → Warnung `writeback_symlink`, Ziel unberührt.
2. Ursprüngliche `Permissions` sichern.
3. `tempfile::Builder::new().prefix(".flagged_thumbs-wb-").suffix(".tmp").tempfile_in(parent)` → `write_all` → `sync_all` → ursprüngliche `Permissions` setzen → `persist(path)`.
4. Tritt irgendein Fehler auf, bleibt das Original unverändert; `run.rs` ergänzt eine Warnung (`stage: StageId::Metadata` oder eigene Warnungscodes `writeback_*`), das Foto zählt nicht als fehlgeschlagen (Ausgabe in `web/` entsteht normal).

## Umsetzung der Akzeptanzkriterien

| AC | Umsetzung | Test |
| :--- | :--- | :--- |
| AC-1 | `config`, `cli`, `pipeline::run` | `writeback_test::originals_unchanged_by_default` |
| AC-2 | `pipeline::writeback` (JPEG XMP + IPTC) | `writeback_test::jpeg_writes_address_timezone_flag_and_keywords_losslessly` |
| AC-3 | `pipeline::writeback` (PNG `iTXt`, WebP `XMP `) | `writeback_test::png_and_webp_write_xmp_losslessly` |
| AC-4 | `pipeline::writeback` (XMP/IPTC Merge) | `writeback_test::overwrite_false_preserves_existing_and_merges_keywords` |
| AC-5 | `config`, `pipeline::writeback` | `writeback_test::category_toggles_and_unknown_timezone_skipped` |
| AC-6 | `pipeline::writeback`, `pipeline::run` | `writeback_test::unsupported_format_warns_without_modifying_or_failing` |
| AC-7 | `pipeline::writeback` | `writeback_test::symlink_rejected_and_permissions_preserved` |
| AC-8 | `model::record`, `pipeline::order` | `writeback_test::web_json_stays_sanitized_and_schema_v1` |
