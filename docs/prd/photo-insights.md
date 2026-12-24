---
feature: photo-insights
status: draft
archive-after:
touches:
  - Cargo.toml
  - Cargo.lock
  - deny.toml
  - src/**
  - tests/**
  - data/**
  - tools/**
  - NOTICE
  - README.md
  - CHANGELOG.md
  - docs/notes/**
  - .github/workflows/rust.yml
---

# PRD — Schlagwörter, Duplikate und Wetter (`photo-insights`)

## Problem

Das JSON sagt, wann und wo ein Foto entstand, aber nicht, was darauf zu sehen ist. Wer eine Sammlung sortiert oder veröffentlicht, muss jedes Foto öffnen. Doppelte und fast gleiche Fotos fallen nicht auf. Von den zwölf Stufen des Quellprojekts fehlen noch diese drei.

## Ziel

Derselbe Aufruf wie bisher ergänzt das JSON jedes Fotos um Schlagwörter und Hinweise auf doppelte Fotos, mit `--weather` auch um das Wetter bei der Aufnahme:

```sh
flagged_thumbs <Foto oder Ordner>
flagged_thumbs --weather <Foto oder Ordner>
```

Fehlt eine Voraussetzung, bleibt die Angabe leer und als „nicht bestimmbar“ erkennbar. Alles andere entsteht wie bisher.

## Nutzer

- Personen, die ihre Fotos nach Inhalt sortieren oder doppelte Aufnahmen finden wollen.
- Skripte und Webseiten, die Schlagwörter und Wetter aus dem JSON anzeigen.

## Umfang

Drei Stufen kommen an ihren festen Platz in der Reihenfolge des Kerns.

| Stufe | Platz | Ergebnis |
| :--- | :--- | :--- |
| `ai-tagging` | nach `countryflag` | Schlagwörter zum Bildinhalt |
| `duplicate` | nach `ai-tagging` | identische und sehr ähnliche Fotos desselben Laufs |
| `weather-enrich` | nach `timeline` | Wetter am Ort und zur Stunde der Aufnahme |

### Schlagwörter

- Englische Begriffe aus einer festen Liste im Repository, höchstens fünf je Foto, mit Wahrscheinlichkeit. Unter einer Mindestwahrscheinlichkeit entfällt der Begriff.
- Die Liste enthält nichts zu Geschlecht, Alter, Herkunft, Hautfarbe, Religion, Aussehen, Gesundheit oder Beruf von Personen. Erlaubt sind neutrale Begriffe wie „people“.
- Das Modell ist rund 89 MB groß und liegt als eigene Datei neben dem Programm. Ein Skript lädt es von einer festen Quelle und prüft die SHA-256. Das Programm selbst lädt nie ein Modell aus dem Netz.
- Fehlt die Datei oder stimmt ihre SHA-256 nicht, gibt es keine Schlagwörter, sondern einen Hinweis je Lauf.

### Duplikate

- Verglichen werden die Fotos eines Laufs, mit `--recursive` auch über Unterordner hinweg. Frühere Läufe zählen nicht.
- „Identisch“ heißt: Die Dateien sind Byte für Byte gleich. „Ähnlich“ heißt: Die aufrechten Bilder gleichen sich fast, etwa nach Verkleinern oder in einem anderen Format.
- Das JSON nennt die Treffer mit ihrem Pfad relativ zum übergebenen Ordner und der Art des Treffers.
- Das Programm löscht, verschiebt und überspringt keine doppelten Fotos.

### Wetter

- Quelle ist das Archiv von Open-Meteo: Temperatur, Wetterlage nach WMO mit Emoji, Luftfeuchte und Niederschlag.
- Gefragt wird nur mit der Option `--weather`. Der kostenlose Zugang ist auf nicht kommerzielle Nutzung beschränkt, und Ort und Datum sollen nur auf ausdrücklichen Wunsch an den Dienst gehen.
- Gefragt wird außerdem nur, wenn das Foto eine Position hat und die Aufnahmezeit aus dem Foto selbst stammt, nicht aus dem Änderungsdatum der Datei.
- An den Dienst gehen die auf zwei Stellen gerundete Position und das Datum, sonst nichts. Fotos vom selben Ort und Tag brauchen nur eine Abfrage je Lauf.
- `--offline` hat Vorrang vor `--weather`.

### Optionen

| Option | Vorgabe | Wirkung |
| :--- | :--- | :--- |
| `--weather` | aus | fragt das Wetter bei Open-Meteo ab |
| `--tag-model <Datei>` | neben dem Programm | Ort der Modelldatei für die Schlagwörter |

## Nicht-Ziele

- Bildbeschreibungen in ganzen Sätzen.
- Eigene Begriffslisten oder deutsche Schlagwörter.
- Ähnlichkeitssuche und die Ausgabe von Bildvektoren.
- Personen wiedererkennen oder beschreiben.
- Vergleich mit Fotos außerhalb des Laufs; eine Datenbank oder ein Index.
- Wettervorhersage oder ein anderer Wetterdienst.

## Akzeptanzkriterien

### Schlagwörter

- **AC-1** Auf den Testbildern mit freier Lizenz steht der erwartete Begriff unter den Schlagwörtern, etwa ein Auto auf den Autofotos.
- **AC-2** Jedes Schlagwort stammt aus der festen Liste, höchstens fünf je Foto, absteigend nach Wahrscheinlichkeit.
- **AC-3** Die Liste enthält keinen Begriff zu den oben genannten persönlichen Merkmalen.
- **AC-4** Fehlt die Modelldatei oder ist sie verändert, sind die Schlagwörter „nicht bestimmbar“. Ein Hinweis erscheint einmal je Lauf, alle übrigen Angaben und Thumbnails entstehen, der Exit-Code ändert sich nicht.
- **AC-5** „Kein Begriff sicher genug“ und „nicht bestimmbar“ sind im JSON unterscheidbar.

### Duplikate

- **AC-6** Zwei bytegleiche Fotos eines Laufs nennen sich gegenseitig als identisch.
- **AC-7** Dasselbe Motiv verkleinert, in anderem Format oder nur per EXIF gedreht gilt als ähnlich. Die verschiedenen Testbilder gelten untereinander nicht als ähnlich.
- **AC-8** Das Ergebnis hängt nicht davon ab, in welcher Reihenfolge die Fotos fertig werden.
- **AC-9** Im JSON stehen keine absoluten Pfade der Treffer. Kein Original wird verändert, verschoben oder gelöscht.
- **AC-10** Bei einem einzelnen Foto sind Duplikate „nicht bestimmbar“, nicht „keine gefunden“. Fehlgeschlagene Fotos nehmen am Vergleich nicht teil.

### Wetter

- **AC-11** Mit `--weather`, Position und Aufnahmezeit nennt das JSON Temperatur, Wetterlage, Emoji, Luftfeuchte und Niederschlag der Stunde der Aufnahme sowie die Quelle.
- **AC-12** Ohne Position, ohne Aufnahmezeit aus dem Foto, ohne bekannte Zeitzone oder ohne Daten beim Dienst ist das Wetter „nicht bestimmbar“. Es gibt keinen geschätzten Wert.
- **AC-13** Eine Anfrage enthält nur die gerundete Position, das Datum und die gewünschten Messgrößen.
- **AC-14** Ohne `--weather` oder mit `--offline` findet keine Wetteranfrage statt. Das JSON nennt die Abfrage dann als abgeschaltet, unterscheidbar von „nicht bestimmbar“.
- **AC-15** Fotos vom selben gerundeten Ort und Tag lösen je Lauf höchstens eine Anfrage aus. Die Anfragegrenzen des Diensts werden auch bei großen Ordnern eingehalten.
- **AC-16** Zeitüberschreitung, Fehler und ungültige oder zu große Antworten führen zu einer Warnung, nicht zu einem fehlgeschlagenen Foto.

### Betrieb

- **AC-17** Die Reihenfolge der Stufen entspricht der des Quellprojekts und ist durch keine Option änderbar.
- **AC-18** Die Speichergrenze des Kerns von 3 GiB gilt auch mit Schlagwörtern und Vergleich.
- **AC-19** Ein abgebrochener Lauf hinterlässt keine halben Dateien und lässt sich wiederholen.
- **AC-20** Das JSON behält die Schemaversion 1: Es kommen nur Felder hinzu.

## Grenzen

- Schlagwörter sind Schätzungen und können falsch sein. OpenAI rät in der Modellkarte vom produktiven Einsatz des Modells ab; README und `NOTICE` nennen das.
- Wer nur ein Foto eines Ordners neu verarbeitet, verliert in dessen JSON die Hinweise auf Duplikate.
- Das Wetter ist ein berechneter Wert für ein Gebiet von mehreren Kilometern, keine Messung am Ort. Für den laufenden Tag gibt es keinen.
- Viele ältere Kameras speichern keine Zeitzone. Ihre Fotos bekommen nur mit `--timezone` ein Wetter.
- Der kostenlose Zugang von Open-Meteo ist nur für nicht kommerzielle Zwecke erlaubt, höchstens 10 000 Anfragen am Tag. Schon Webseiten mit Werbung zählen als kommerziell. Die Daten stehen unter CC BY 4.0 und brauchen eine Quellenangabe ([Bedingungen](https://open-meteo.com/en/terms), Stand 2026-12-24).

## Abweichungen vom Quellprojekt

- Duplikate gelten je Lauf statt für eine ganze Bibliothek; beide Fotos nennen einander, nicht nur das spätere.
- Bildvektoren stehen nicht im JSON.
- Das Wetter wird nur mit `--weather` abgefragt und nur mit einer Aufnahmezeit aus dem Foto.

## Entscheidungen zur Umsetzung

Zwei Punkte brauchen ein eigenes ADR, bevor Code entsteht:

1. Modell, Lizenz und Auslieferung für die Schlagwörter (Kandidat: CLIP ViT-B/32 in int8, MIT),
2. der Wetterdienst (Kandidat: Open-Meteo, nur mit `--weather`).
