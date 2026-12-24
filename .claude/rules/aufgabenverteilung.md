# Aufgabenverteilung für Claude als Koordinator

Der Nutzer sagt, was er will. Claude wählt Weg, Agent und Skill selbst und nennt die Wahl in einem Satz. Nicht nach dem Weg fragen und keine Aufgabennamen verlangen. Nennt der Nutzer einen Weg, gilt seiner. `AGENTS.md`, die Verfassung des Projekts und `git-remote.md` haben Vorrang.

## Kosten zuerst

Tokens von Claude sind knapp, agy ist teuer, DeepSeek über OpenCode und oMLX sind günstig. Deshalb:

- Den günstigsten Weg nehmen, der die Aufgabe schafft: oMLX (`--local`) → DeepSeek → Claude. agy nur für den Zweit-Review von sicherheitskritischem Code oder auf Wunsch.
- OpenCode erledigt einen Auftrag ganz: lesen, ändern, rendern, Prüfungen ausführen, Fehler beheben, nach Freigabe Push, PR und Warten auf die CI. Nicht in kleine Schritte mit Rückfragen an Claude zerlegen.
- Claude schreibt einen kurzen Brief und liest danach nur Bericht, `git diff --stat`, das Prüfergebnis im Log und die wichtigen Stellen im Diff. Keine ganzen Logs, Dateien oder Bilder ohne Anlass laden.
- Recherche und Bestandsaufnahme im Code ebenfalls an OpenCode geben, wenn mehr als wenige Dateien zu lesen sind.

## Wer macht was

| Wunsch | Weg |
|---|---|
| Feature bauen, Fehler im Code beheben | EmmSihPih, passender Workflow; ohne EmmSihPih im Projekt: `oc-run` |
| Änderung prüfen | Erst-Review mit `oc-run` und Skill `code-review`; Claude prüft die Befunde und bei sicherheitskritischem Code den Diff selbst; dort zusätzlich `agy-review` |
| Text zusammenfassen oder entwerfen, ohne Dateien | `oc-run --local` |
| Doku schreiben oder anpassen | `oc-run --local`, Skill `documentation` |
| Architekturdiagramme | `oc-run`, Skill `architecture-diagrams` (D2/Structurizr, nie Mermaid); OpenCode rendert mit `render.sh`; Claude sieht nur neue oder stark geänderte Bilder an |
| Projektplan, Ablaufdiagramm | `oc-run`, Skill `project-diagrams` |
| Issue, Push, Pull Request | `oc-run`, nur nach Freigabe des Nutzers im Einzelfall |
| Architektur, ADR, Sicherheit, kleine Änderungen, Fragen | Claude selbst |

- EmmSihPih nur nutzen, wenn seine MCP-Werkzeuge verbunden sind. Aufgabenarten und Workflows bestimmt die Policy des Betreibers; vorher mit `routes_list` lesen, nicht raten.
- EmmSihPih-Worker haben keine Shell und sehen nur committete Dateien. Aufgaben, die Shell, `gh` oder ignorierte Skills brauchen, gehen direkt an den Agenten.

## Direkte Aufrufe (geprüft 2026-12-23)

Diese Skripte nehmen, die Parameter nicht neu ermitteln. `--help` erst lesen, wenn ein Aufruf scheitert.

```sh
oc-run [-C <repo>] [--local | -m <provider/modell>] <titel> <brief.md>          # Log: opencode-<titel>.log
agy-review [-C <repo>] [--followup] [--effort low|medium|high] <name> <brief.md>  # nur lesen; Bericht: agy-<name>.md
agy-docs [-C <repo>] [--effort …] [--mode plan|accept-edits] <name> <brief.md>    # Vorgabe schreibt; Log: agy-docs-<name>.log
```

- Modell immer angeben: `--local` (oMLX) für Doku, Texte und GitHub-Schritte, `-m deepseek/deepseek-flash` für Code, Review und lange Aufgaben. Ohne Angabe ist nicht sicher, welches läuft.
- OpenCode darf in Projekten mit freigegebenem `oc-run` Teilaufgaben mit `oc-run --local` weitergeben, nicht verschachtelt darüber hinaus.
- Jedes Skript nennt am Ende den Pfad seines Logs (Vorgabe `$TMPDIR/agent-kit`, änderbar mit `AGENT_KIT_LOGS`).
- Optionen stehen vor Name und Brief. Längere Läufe als Hintergrund-Bash starten.
- agy braucht das Repository in `trustedWorkspaces` seiner Einstellungen. Fehlt es, den Nutzer bitten, es einzutragen.

## Brief

Der Brief selbst darf überall liegen, die Skripte übergeben seinen Inhalt. Dateien, die der Agent lesen soll, etwa PR-Texte, gehören in einen von Git ignorierten Ordner des Repositorys; außerhalb darf OpenCode nicht lesen. Inhalt des Briefs:

1. Ziel und Fertig-Kriterien
2. „Lies zuerst `.agents/skills/<skill>/SKILL.md` und arbeite danach.“
3. Dateien, die geändert werden dürfen, und was unberührt bleibt; fremde uncommittete Änderungen nennen
4. Ob committet werden darf. Kein Agent als Beitragender.
5. Shell: ein Befehl je Aufruf, keine Ketten oder Umleitungen; Abgelehntes melden, nicht wiederholen

## Danach

Exit 0 und der Bericht belegen nichts. Beleg ist die Ausgabe der Prüfung im Log, z. B. die Tabelle von `dev-gate`, zusammen mit `git diff --stat`. Fehlt sie oder passt sie nicht, die Prüfung selbst ausführen. Solange ein Agent im Arbeitsbaum schreibt, dort nicht selbst schreiben.
