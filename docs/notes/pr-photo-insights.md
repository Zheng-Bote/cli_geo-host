# feat: Schlagwörter, Duplikate und Wetter

Closes #<Issue-Nummer>

## Inhalt

- **Schlagwörter:** höchstens fünf englische Begriffe aus einer festen Liste ohne persönliche Merkmale. Das Modell (CLIP ViT-B/32, 89 MB) lädt `tools/fetch-tag-model.sh`; ohne Modell läuft alles andere (ADR 0008).
- **Duplikate:** gleiche und fast gleiche Fotos eines Laufs mit Pfaden relativ zum übergebenen Ordner. Gelöscht wird nichts.
- **Wetter:** nur mit `--weather`, von Open-Meteo, nur für nicht kommerzielle Nutzung. `--offline` hat Vorrang (ADR 0009).
- Das JSON behält die Schemaversion 1.

## Hinweise für das Review

- Die Verfassung ist geändert: Nach _Security_ 5 kann das ADR eines Diensts festlegen, dass er nur auf ausdrücklichen Wunsch gefragt wird (ADR 0009).
- Jedes JSON entsteht zuerst vollständig; das Ergebnis des Vergleichs kommt nach dem letzten Foto dazu. Ausgetauschte Dateien oder Ordner bleiben dabei unverändert.
- Der Test zu AC-1 braucht das Modell und ist deshalb mit `#[ignore]` markiert. Die CI lädt das Modell und führt ihn in einem eigenen Schritt aus; dieser Schritt läuft mit diesem Pull Request zum ersten Mal.
- Bekannte Ungenauigkeit: Bei Zeitzonen mit Sekunden im Versatz (z. B. Liberia bis 1972) kann das Wetter an einer Stundengrenze von der Nachbarstunde stammen.
- `sec:patterns` warnt, weil eine Workflow-Datei geändert wurde. Die Änderung verwendet keine Eingaben aus Issues oder Pull Requests.

## Messung (AC-18)

Mac mit 18 Kernen, mit Schwärzung und Schlagwörtern, ohne Netz; Grenze 3 GiB:

| Fotos | Zeit | Speicherspitze |
| :--- | :--- | :--- |
| 16 mit 12 Megapixeln | 9,7 s | 2,4 GB |
| 8 mit 48 Megapixeln | 11,8 s | 2,3 GB |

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
