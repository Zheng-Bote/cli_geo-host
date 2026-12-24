---
status: accepted
date: 2026-12-24
supersedes: []
references:
  - docs/adr/0003-geocoding-service.md
  - docs/adr/0004-core-dependencies.md
  - docs/adr/0008-tagging-model.md
---

# ADR 0010 — `sha2` für Prüfsummen

## Kontext

Das PRD `photo-insights` braucht SHA-256 an zwei Stellen: um die Modelldatei zu prüfen (ADR 0008) und um bytegleiche Fotos zu erkennen. Bisher rechnet das Programm keine Prüfsummen. Jede neue Abhängigkeit braucht ein ADR (Verfassung, _Strikte Regeln_ 6).

## Varianten

| Variante | Bewertung |
| :--- | :--- |
| **`sha2` 0.11** | reines Rust, MIT oder Apache-2.0, vom Projekt RustCrypto gepflegt; das Quellprojekt nutzt dieselbe Crate |
| `ring` mitbenutzen | schon im Programm, aber ADR 0003 erlaubt den C-Code darin nur für TLS |
| selbst schreiben | keine Abhängigkeit, aber eigener Code für einen gelösten Fall |
| Dateien ohne Prüfsumme vergleichen | reicht für Duplikate, nicht für die Modelldatei |

## Entscheidung

`sha2` 0.11 mit `default-features = false` wird Abhängigkeit des Programms. Benutzt wird nur SHA-256.

## Konsequenzen

- Wenige kleine Crates von RustCrypto kommen hinzu, kein C-Code.
- Prüfsummen der Fotos bleiben im Speicher. Sie stehen nicht im JSON, weil sich damit ein veröffentlichtes Foto einem Original zuordnen ließe.

**Verfassung:** Keine Regel ändert sich.
