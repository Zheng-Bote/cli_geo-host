# chore: Rust-Prüfungen in der CI

Closes #<Nummer des Issues>

## Inhalt

Der neue Workflow `.github/workflows/rust.yml` führt bei jedem Pull Request und bei jedem Push auf `main` Format, `clippy` und Tests unter Linux und macOS aus. Die Rust-Version ist auf 1.100.1 festgelegt, damit neue Lints keine fremde Änderung aufhalten.

## Hinweise für das Review

- `sec:patterns` warnt allgemein bei jeder geänderten Workflow-Datei. Der Workflow hat nur Leserechte, nutzt keine Secrets und setzt keine fremden Eingaben in Befehle ein.
- Unter Linux laufen die Tests mit diesem Pull Request zum ersten Mal.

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
| `sec:patterns` | **WARN** | pattern warning(s) — review |
| `sec:osv-scanner` | **PASS** | ok |
| `sec:trivy-fs` | **PASS** | ok |

Totals: 9 PASS, 1 WARN, 0 FAIL, 1 SKIP
