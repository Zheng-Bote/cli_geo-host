# feat: Kern — Fotos auswerten und Thumbnails erzeugen

Closes #<Nummer des Issues>

## Inhalt

`flagged_thumbs <Foto oder Ordner>` schreibt je Foto eine JSON-Datei und mit `--no-redact` Thumbnails nach `web`. Die Stufen laufen in fester Reihenfolge: `metadata`, `image-convert`, `reversegeo`, `countryflag`, `timeline`, `thumbnail`. Grundlage sind PRD und Tech Spec `core-pipeline` sowie die ADRs 0001 bis 0005.

## Hinweise für das Review

- `ring` ist in `rustls` als veraltet markiert, weil Verfahren gegen Quantencomputer fehlen. ADR 0003 legt es fest; die Ausnahme steht an einer Stelle in `src/pipeline/geocoder.rs`.
- `osv-scanner.toml` nimmt RUSTSEC-2024-0436 (`paste`, nicht mehr gepflegt, über `ravif`) bis 2027-06-30 aus.
- Bekannte Grenzen: keine Schwärzung, IPTC und XMP nur aus JPEG, freie Texte bleiben im JSON.

## Verification

| Check | Status | Detail |
| :--- | :--- | :--- |
| `links` | **PASS** | 67 Datei(en) geprüft |
| `svg` | **SKIP** | keine SVG-Datei im Scope |
| `frontmatter` | **SKIP** | keine Pflichtfelder konfiguriert |
| `openapi` | **SKIP** | keine OpenAPI-Datei im Scope |
| `llms-txt` | **SKIP** | keine llms.txt im Scope |

Totals: 1 PASS, 0 WARN, 0 FAIL, 4 SKIP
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
