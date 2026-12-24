# feat: Gesichter und Kennzeichen in Thumbnails schwärzen

Closes #<Issue-Nummer>

## Inhalt

- Neue Stufen `ocr-text`, `face-detection` und `privacy-redact`. Ohne `--no-redact` entstehen Thumbnails jetzt aus dem geschwärzten Bild.
- Das JSON nennt erkannte Texte und die Anzahl der Gesichter und Kennzeichen, aber keine Positionen und keine Kennzeichentexte. Die Schemaversion bleibt 1.
- Scheitert die Erkennung, entsteht für dieses Foto kein Thumbnail; eine Meldung nennt Foto und Grund.
- Die Modelle (YuNet, PP-OCRv5 mobile) sind eingebettet und laufen mit `rten` (ADR 0006 und 0007).

## Hinweise für das Review

- Vorläufige Thumbnails eines abgebrochenen Laufs mit `--no-redact` entfernt der nächste Lauf mit Schwärzung sofort (`src/pipeline/output.rs`).
- Textteile werden so lange zu Zeilen zusammengefasst, bis sich nichts mehr ändert, damit schräge Kennzeichen nicht zerfallen. Beides steht in der Tech Spec.
- Bekannter Fehltreffer: In `apollo11.jpg` gilt ein Anschluss am Raumanzug als Gesicht. Der Test erlaubt höchstens einen Fehltreffer je Bild.
- Restrisiko: Überdecken sich zwei Lesungen eines Kennzeichens zu weniger als der Hälfte, kann ein Teil davon im JSON stehen. An den Testbildern kam das nicht vor.
- `opt-level = 2` gilt jetzt auch für den Testbuild, weil die Erkennung sonst zu langsam ist.

## Messung (AC-19)

Mac mit 18 Kernen, höchstens vier Fotos gleichzeitig in der Erkennung, mit Schwärzung:

| Fotos | Zeit | Speicherspitze |
| :--- | :--- | :--- |
| 16 mit 12 Megapixeln | 9,2 s | 2,2 GB |
| 8 mit 48 Megapixeln | 10,5 s | 2,2 GB |

## Verification

| Check | Status | Detail |
| :--- | :--- | :--- |
| `rust:fmt` | **PASS** | ok |
| `rust:clippy` | **PASS** | ok |
| `rust:test` | **PASS** | ok |
| `rust:audit` | **PASS** | ok |
| `rust:deny` | **SKIP** | no deny.toml in repo |
| `docs:doc-gate` | **PASS** | ok |
| `sdd:lint` | **PASS** | ok |
| `sdd:pre-merge` | **PASS** | ok |
| `sec:patterns` | **PASS** | ok |
| `sec:osv-scanner` | **PASS** | ok |
| `sec:trivy-fs` | **PASS** | ok |

Totals: 10 PASS, 0 FAIL, 1 SKIP
