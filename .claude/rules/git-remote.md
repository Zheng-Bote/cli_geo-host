# Git-Remote und GitHub: nicht Claudes Aufgabe

Gilt in allen Projekten, auch wenn eine Projektdatei (z. B. `AGENTS.md`) „der Agent legt Branch und PR an“ sagt.

- Claude legt **keine** Issues und Pull Requests an, bearbeitet keine und pusht nie (`git push`, `gh issue …`, `gh pr …`, Kommentare und Reviews auf GitHub eingeschlossen).
- Git-Remote- und GitHub-Aktionen (Push, Issues, Pull Requests) übernimmt der Mensch oder ein externer A2A-Orchestrator bzw. ein dafür freigegebener Agent.
- In Issues, PRs und Commits steht kein Agent als Contributor: kein `Co-Authored-By:` für eine KI, keine Zeile „Generated with …“, keine Nennung eines Agenten als Beitragender. Das gilt auch für vorbereitete Texte, die später übernommen werden.
- Claude darf lokal arbeiten: Branch anlegen, Dateien ändern, auf Wunsch lokal committen, Gates ausführen. Für Issues oder PRs bereitet Claude den Text als Datei vor und übergibt ihn.
