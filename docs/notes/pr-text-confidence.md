# fix: Unsichere Lesungen nicht als Text ausgeben

Closes #<Issue-Nummer>

## Inhalt

- Lesungen unter 0,5 Sicherheit stehen nicht mehr als Text im JSON. Für Kennzeichen zählt weiterhin jede Lesung.
- README, CHANGELOG und PRD nennen Gesichter von der Seite als Grenze der Erkennung.

## Messung

60 private Fotos (nicht im Repository), 412 Lesungen: Mit der Grenze bleiben 225, von 160 gut lesbaren gehen 3 verloren.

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
