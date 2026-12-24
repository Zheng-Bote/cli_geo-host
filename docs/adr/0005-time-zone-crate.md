---
status: accepted
date: 2026-12-24
supersedes: []
references:
  - docs/adr/0004-core-dependencies.md
---

# ADR 0005 — `jiff` statt `chrono` für Zeit und Zeitzonen

## Kontext

ADR 0004 legt `chrono` 0.4 und `chrono-tz` 0.10 für Aufnahmezeit und Zeitzonen fest. Beide gelten inzwischen als nicht mehr gepflegt (RUSTSEC-2026-0543 und RUSTSEC-2026-0555, alle Versionen, ohne Korrektur). Eine Sicherheitslücke melden die Hinweise nicht. `osv-scanner` schlägt deshalb in `dev-gate --pr` an.

Zeitzonenregeln ändern sich laufend. `chrono-tz` bettet sie ein; ohne Pflege veralten sie, und Aufnahmezeiten mit `--timezone` bekämen einen falschen Versatz.

## Varianten

| Variante | Bewertung |
| :--- | :--- |
| **`jiff` 1.1** | gepflegt, in beiden Hinweisen empfohlen, Zeitzonen einbettbar, unterscheidet doppelte und fehlende Ortszeiten |
| `time` | keine eingebauten Zeitzonen nach IANA; bräuchte eine weitere Crate |
| `chrono` behalten, Hinweise ausnehmen | kein Umbau, aber veraltende Zeitzonenregeln und eine dauerhafte Ausnahme im Gate |

Ein Probeprojekt mit `jiff` 1.1.1 hat am 2026-12-24 für `Europe/Berlin` die doppelte Zeit 2026-10-25 02:30 (+02 und +01) und die fehlende Zeit 2026-03-29 02:30 richtig erkannt. `osv-scanner` meldete dafür nichts.

## Entscheidung

1. **Ersatz.** `jiff` 1.1 (MIT oder Unlicense) ersetzt `chrono` und `chrono-tz`. Das ersetzt nur die Zeile zu diesen beiden Crates in ADR 0004; alles andere dort gilt weiter.
2. **Features.** `default-features = false` mit `std` und `tzdb-bundle-always`.
3. **Zeitzonen.** Benutzt wird nur die eingebettete Datenbank (`TimeZoneDatabase::bundled()`), nie die des Systems. So liefert dasselbe Programm auf jedem Rechner dasselbe Ergebnis.
4. **Verhalten.** Regeln, JSON-Schema und Akzeptanzkriterien bleiben gleich. Die vorhandenen Tests zu AC-24 und AC-25 müssen ohne Änderung ihrer Erwartungen bestehen.

## Konsequenzen

**Positiv**

- Zwei der drei Funde von `osv-scanner` entfallen.
- Neue Zeitzonenregeln kommen mit Updates von `jiff-tzdb`.

**Negativ**

- `timeline`, die Prüfung von `--timezone` und der Zeitstempel im JSON müssen umgestellt werden.
- `jiff` erkennt Zeitzonennamen ohne Rücksicht auf Groß- und Kleinschreibung. `--timezone europe/berlin` wird damit gültig.
- Der Fund zu `paste` (RUSTSEC-2024-0436) bleibt. Die Crate kommt über `ravif` und `rav1e` (ADR 0001) und ist hier nicht geregelt.

**Verfassung:** Keine Regel ändert sich.
