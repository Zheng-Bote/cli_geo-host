# Leitfaden: Developer Blogposts

Detailreferenz für den Skill `technical-writing`.

## Leser und Versprechen

Schreibe einen Satz: „Nach dem Lesen kann ein <Rolle mit Kontext> <konkretes
Ergebnis erreichen>.“ Ohne diesen Satz ist der Artikel nicht bereit.

## Artikeltypen

| Typ | Struktur |
| :--- | :--- |
| Tutorial | Ziel & Voraussetzungen → Schritte mit Code → Ergebnis → nächste Schritte |
| Deep Dive | Frage → Hintergrund → Untersuchung → Befunde → Implikationen |
| War Story | Situation → was brach → wie wir es fanden → Fix → Lehren |
| Vergleich | Kriterien → Optionen → Ergebnisse mit Daten → Empfehlung + Abweichungsfälle |

## Titel und Einstieg

- Titel versprechen ein konkretes Ergebnis oder einen Insight
  („Debugging einer 3-Sekunden-Postgres-Query mit EXPLAIN ANALYZE“ statt
  „Postgres Performance-Tipps“).
- Erster Absatz: Problem, warum es wichtig ist, was der Leser bekommt. Keine
  lange Vorgeschichte.
- Ergebnis früh zeigen (Grafik, finale Ausgabe), damit Aufmerksamkeit entsteht.

## Codebeispiele und Evidenz

- Jedes Snippet läuft wie gezeigt oder ist klar als Exzerpt markiert; vollständiges
  Repository verlinken.
- Versionen (Sprache, Framework, Tool) nennen.
- Snippets kurz halten, relevante Zeilen hervorheben, „Warum“ statt nur „Was“ erklären.
- Ausgaben und typische Fehler zeigen.
- Benchmarks: Umgebung, Methode, Zahlen, Einschränkungen.
- Diagramme für Architektur/Flows, Screenshots für UI; ehrliche Trade-offs statt Hype.

## Editing-Pässe

1. **Struktur:** Dient jeder Abschnitt dem Versprechen? Abschweifungen streichen.
2. **Klarheit:** kurze Absätze, aussagekräftige Überschriften, Begriffe definieren.
3. **Zeilenlektorat:** Füllwörter („einfach“, „nur“, „offensichtlich“), unnötiges
   Passiv und Wiederholungen entfernen.
4. **Technische Prüfung:** Jemand führt die Schritte aus.
5. **Laut lesen:** Einstieg und Fazit prüfen.

## Schluss

Takeaway in zwei bis drei Sätzen, danach ein nächster Schritt: Repo-Link, Doku,
verwandter Artikel oder Diskussionsfrage.

## Regeln

- Eine Kernidee pro Artikel.
- Überschriften so, dass Überflieger etwas lernen.
- Keine internen Details (Hostnames, Kundendaten, Secrets) veröffentlichen; bei
  Unsicherheit Security-Review einplanen.
