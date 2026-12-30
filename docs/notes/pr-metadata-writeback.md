# feat: Verlustfreies Opt-in-Zurückschreiben von Metadaten ins Original

Closes #<Issue-Nummer>

## Inhalt

- **Opt-in-Writeback (`--write-original` / `[writeback]`):** Standardmäßig abgeschaltet (`enabled = false`); Originale bleiben ohne Opt-in bytegleich.
- **Reines Rust, verlustfrei, keine neue Abhängigkeit:** `src/pipeline/writeback.rs` injiziert XMP- und IPTC-Metadaten direkt auf Container-Ebene ohne Neukodierung der Bildpixel:
  - **JPEG:** APP1-XMP + APP13-Photoshop-IPTC (`8BIM 0x0404`, UTF-8 `1:90`); EXIF, ICC und Bilddaten ab SOS bleiben bytegleich.
  - **PNG:** unkomprimierter `iTXt`-Chunk (`XML:com.adobe.xmp`, IEEE-CRC32); Pixel- und Farbprofil-Chunks bleiben bytegleich.
  - **WebP:** RIFF-`XMP `-Chunk inkl. `VP8X`-Extended-Header mit XMP-Flag; Bilddaten bleiben bytegleich.
  - Nicht unterstützte Formate (HEIC/HEIF, AVIF, TIFF, BMP) bleiben bytegleich und melden `writeback_unsupported_format`.
- **Schreibbare Gruppen (einzeln schaltbar):** `address` (englisch + lokal), `timezone` (nur wenn bekannt), `country_flag` (Kontinent, Ländercode, Flaggen-Emoji), `keywords` (`ai-tagging`-Schlagwörter, dedupliziert ergänzt bei `overwrite = false`), plus `description`-Slot als Vorbereitung für Teil 3 (`photo-description`).
- **Schutz vor Datenverlust:** Symlink-Ablehnung, Erhalt der Dateiberechtigungen, atomares `tempfile` + `sync_all` + `persist`.

## Hinweise für das Review

- **Verfassungsänderung (ADR 0014):** _Security_ 1 und _Security_ 2 erlauben nun explizites Opt-in-Writeback auf Container-Ebene.
- Keine GPL-/C-Abhängigkeiten (`gexiv2`), kein `unsafe`.
- Dies ist Teil 2 von 3 der Pipeline-Erweiterungen; Bildbeschreibungen per oMLX/Ollama (`photo-description`) folgen in Teil 3.

## Verification

| Check | Status | Detail |
| :--- | :--- | :--- |
| `cargo fmt --all --check` | **PASS** | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** | ok |
| `cargo test --workspace` | **PASS** | ok (inkl. `writeback_test` AC-1–8) |
| `sdd gate pre-merge` | **PASS** | 0 error, 0 warn, 0 info |
