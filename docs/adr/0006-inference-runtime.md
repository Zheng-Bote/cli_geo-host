---
status: accepted
date: 2026-12-24
supersedes: []
references:
  - docs/adr/0004-core-dependencies.md
---

# ADR 0006 — `rten` als Laufzeit für Modelle

## Kontext

Gesichts- und Texterkennung (PRD `privacy-redaction`) brauchen eine Laufzeit für neuronale Netze. Sie muss auf dem eigenen Rechner laufen, ohne zusätzliche Dateien neben dem Programm (AC-16). Abhängigkeiten mit C- oder C++-Code brauchen ein ADR (Verfassung, _Strikte Regeln_ 1), jede neue Abhängigkeit ebenfalls (_Strikte Regeln_ 6).

Das Quellprojekt nutzt `rten` 0.28 in Wasm. Eine Messung vom 2026-12-24 mit demselben Code nativ (Release-Build, Apple Silicon, Testbilder mit 1280 bis 1600 Pixeln Breite):

| | ein Thread | Vorgabe von `rten` (mehrere Threads) |
| :--- | --: | --: |
| Gesichter, vier Drehungen, je Durchlauf | 74–82 ms | 24–39 ms |
| Text finden und lesen, je Durchlauf | 194–286 ms | 55–108 ms |
| beide Modellgruppen laden, einmal je Lauf | 7 ms | 29 ms |

## Varianten

| Variante | Bewertung |
| :--- | :--- |
| **`rten` 0.28** | reines Rust, MIT oder Apache-2.0, lädt ONNX direkt; im Quellprojekt erprobt, dort und hier gemessen |
| `tract` 0.22 | reines Rust, MIT oder Apache-2.0, breite ONNX-Unterstützung; mit unseren Modellen nicht gemessen, Vor- und Nachverarbeitung müssten neu geprüft werden |
| ONNX Runtime über `ort` | schnell, auch auf der Grafikkarte; bindet eine große C++-Bibliothek ein |
| externes Programm, etwa Tesseract | müsste installiert sein; widerspricht AC-16 |

## Entscheidung

1. **Laufzeit.** `rten` und `rten-tensor` 0.28, ohne Standard-Features, nur `onnx_format`.
2. **Threads.** Die Pipeline verarbeitet schon mehrere Fotos gleichzeitig. Jeder Modelllauf rechnet deshalb mit einem Thread (`RunOptions::with_thread_pool`), damit sich beides nicht gegenseitig bremst.
3. **Laden.** Jedes Modell wird höchstens einmal je Programmlauf geladen und von allen Threads geteilt.
4. **Grenze.** Nur eingebettete Modelle werden geladen, nie eine Datei von der Festplatte oder aus dem Netz. ONNX-Dateien gelten damit nicht als fremde Eingabe.
5. **Fehler.** Scheitert Laden oder Rechnen, ist das Ergebnis „nicht bestimmbar“, und es entsteht kein Thumbnail (AC-3).

## Konsequenzen

**Positiv**

- Es kommt kein C- oder C++-Code hinzu; im Probeprojekt hing keine Crate am C-Compiler `cc`.
- Verfahren und Erfahrungen des Quellprojekts sind übertragbar.

**Negativ**

- Gerechnet wird nur auf dem Prozessor.
- `rten` ist jung und ändert mit jeder Version die Schnittstelle. Die Version bleibt auf 0.28 festgelegt und wird bewusst angehoben.
- `rten` enthält intern `unsafe` für schnelle Rechenschritte. Eigener Code bleibt frei davon.
- Zwischen Prozessorarten können sich Werte in den letzten Stellen unterscheiden. Gleiche Ergebnisse (AC-18) sind nur für denselben Rechner und dieselbe Programmversion zugesagt.

**Verfassung:** Keine Regel ändert sich.
