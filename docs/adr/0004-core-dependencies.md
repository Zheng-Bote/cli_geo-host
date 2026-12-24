---
status: accepted
date: 2026-12-24
supersedes: []
references:
  - docs/adr/0001-image-codecs.md
  - docs/adr/0003-geocoding-service.md
---

# ADR 0004 — Weitere Abhängigkeiten des Kerns

## Kontext

Jede neue Abhängigkeit braucht ein ADR und eine Lizenz für kommerzielle Nutzung und Weitergabe (Verfassung, _Strikte Regeln_ 6). Codecs und HTTPS-Client regeln ADR 0001 und ADR 0003. Offen sind Kommandozeile, Metadaten, Zeit, JSON, Dateien, Fehler und Parallelverarbeitung. Versionen und Lizenzen stammen von crates.io, Stand 2026-12-24.

## Varianten

| Aufgabe | Gewählt | Verworfen |
| :--- | :--- | :--- |
| XMP lesen | **`quick-xml`** | Textsuche wie im Quellprojekt: übersieht Schreibweisen, die XML erlaubt |
| IPTC lesen | **eigener Code** | eine Crate für ein kleines, festes Binärformat |
| Zeitzonen | **`chrono` mit `chrono-tz`** | `jiff`: gleichwertig, aber die Logik des Quellprojekts nutzt `chrono` |
| Parallelität | **`std::thread::scope`** | `rayon`: für unabhängige Fotos nicht nötig |
| Ordner lesen | **`std::fs`** | `walkdir`: für diese Regeln nicht nötig |

## Entscheidung

| Crate | Version | Lizenz | Zweck |
| :--- | :--- | :--- | :--- |
| `clap` | 4.6 | MIT oder Apache-2.0 | Kommandozeile |
| `serde`, `serde_json` | 1 | MIT oder Apache-2.0 | JSON-Dateien und Antworten des Dienstes |
| `kamadak-exif` | 0.6 | BSD-2-Clause | EXIF |
| `quick-xml` | 0.43 | MIT | XMP |
| `chrono`, `chrono-tz` | 0.4, 0.10 | MIT oder Apache-2.0 | Aufnahmezeit, eingebettete Zeitzonen |
| `tempfile` | 3 | MIT oder Apache-2.0 | atomares Schreiben |
| `anyhow`, `thiserror` | 1, 2 | MIT oder Apache-2.0 | Fehler, wie in der Verfassung festgelegt |

1. **Parallelverarbeitung.** Mehrere Fotos laufen gleichzeitig in Threads der Standardbibliothek, jedes einzelne Foto in einem Thread. Die Tech Spec legt die Zahl der Threads und eine Speichergrenze fest, denn ein Foto mit 100 Megapixeln belegt allein als RGB etwa 300 MB.
2. **Atomares Schreiben.** `tempfile` legt die vorläufige Datei in `web` selbst an und benennt sie dann um. So bleiben beide auf demselben Dateisystem.
3. **Features.** Alle Crates werden mit den kleinsten nötigen Features eingebunden. `Cargo.lock` wird committet.
4. **Testabhängigkeiten** dürfen nur unter `[dev-dependencies]` stehen und brauchen ebenfalls einen Eintrag in einem ADR.

## Konsequenzen

**Positiv**

- Wenige, weit verbreitete Crates; keine asynchrone Laufzeit.
- Große Teile der Logik für Metadaten und Zeit lassen sich übernehmen.

**Negativ**

- Der eigene IPTC-Code verarbeitet nicht vertrauenswürdige Daten und braucht Tests mit beschädigten Eingaben.
- Neue Regeln für Zeitzonen kommen nur mit einer neuen Version von `chrono-tz`.

**Verfassung:** Keine Regel ändert sich.
