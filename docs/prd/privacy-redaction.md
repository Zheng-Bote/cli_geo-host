---
feature: privacy-redaction
status: draft
archive-after:
touches:
  - Cargo.toml
  - Cargo.lock
  - src/**
  - tests/**
  - data/**
  - NOTICE
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — Schwärzung: Gesichter und Kennzeichen unkenntlich machen (`privacy-redaction`)

## Problem

Der Kern kann noch nicht schwärzen. Ohne `--no-redact` entstehen deshalb nur JSON-Dateien, und mit `--no-redact` sind Gesichter und Kennzeichen in den Thumbnails sichtbar. Wer Fotos mit Personen oder Autos veröffentlichen will, bekommt heute entweder keine Bilder oder ungeschützte.

## Ziel

Der einfachste Aufruf liefert Bilder, die sich veröffentlichen lassen:

```sh
flagged_thumbs <Foto oder Ordner>
```

Danach liegen in `web` neben der JSON-Datei Thumbnails, in denen erkannte Gesichter und Kennzeichen unkenntlich sind. Gelingt die Prüfung eines Fotos nicht, entsteht für dieses Foto kein Thumbnail.

## Nutzer

- Personen, die eigene Fotos mit Menschen oder Fahrzeugen im Web zeigen wollen.
- Skripte und Webseiten, die Texte aus dem Bild und die Zahl der Gesichter aus dem JSON verwenden.

## Umfang

Drei Stufen kommen hinzu, an ihrem festen Platz in der Reihenfolge des Kerns: nach `timeline` und vor `thumbnail`.

| Stufe | Ergebnis |
| :--- | :--- |
| `ocr-text` | Texte im Bild in lateinischer Schrift |
| `face-detection` | Gesichter im Bild, auch seitlich liegende und auf dem Kopf stehende |
| `privacy-redact` | Bild mit unkenntlichen Gesichtern und Kennzeichen, nur im Speicher |

- **Schwärzung:** grob verpixelt. Die Größe der Blöcke richtet sich nach der geschwärzten Fläche, damit auch ein großes Gesicht aus nur wenigen Blöcken besteht. Feste Blöcke wie im Quellprojekt ließen große Gesichter erkennbar.
- **Kennzeichen:** Ein erkannter Text gilt als Kennzeichen, wenn er ohne Leer- und Satzzeichen 3 bis 10 Zeichen lang ist und mindestens einen Buchstaben und eine Ziffer enthält. In längeren Zeilen gilt das auch für jeden Teil aus benachbarten Wörtern, sofern er keine Kleinbuchstaben enthält; sonst träfe die Regel fast jede Zeile mit einer Zahl, etwa Öffnungszeiten. Im Zweifel wird geschwärzt, auch eine Hausnummer oder Typenbezeichnung.
- **Texte im JSON:** Erkannte Texte stehen im JSON, bereinigt wie die Metadaten. Texte, die als Kennzeichen gelten, fehlen dort.
- **Gesichter im JSON:** nur ihre Anzahl, keine Positionen.
- **`--no-redact`:** verzichtet weiterhin ausdrücklich auf die Schwärzung. Texte und Anzahl der Gesichter stehen trotzdem im JSON.

Es gibt keine neue Option. AC-16 des Kerns (`core-pipeline`: ohne `--no-redact` kein Thumbnail) galt nur bis zu diesem Feature; AC-1 und AC-3 unten treten an seine Stelle.

## Nicht-Ziele

- Personen wiedererkennen oder Gesichter vergleichen.
- Alter, Geschlecht oder andere Merkmale von Personen bestimmen.
- Andere Schrift als die lateinische.
- Texte außer Kennzeichen schwärzen, etwa Namensschilder oder Hausnummern.
- Geschwärzte Bilder in voller Größe ausgeben; geschrieben werden nur Thumbnails.
- Stil oder Stärke der Schwärzung einstellen.
- Bereiche von Hand festlegen oder ausnehmen.

## Akzeptanzkriterien

### Schwärzung

- **AC-1** Ohne `--no-redact` entstehen Thumbnails aus dem geschwärzten Bild. Enthält das Foto weder Gesichter noch Kennzeichen, entstehen sie unverändert.
- **AC-2** Die Fläche jedes erkannten Gesichts und jedes erkannten Kennzeichens ist samt einem Rand in allen Thumbnail-Größen verpixelt; außerhalb dieser Flächen bleibt das Bild unverändert.
- **AC-3** Scheitert die Erkennung der Gesichter, die Texterkennung oder die Schwärzung, entsteht für dieses Foto kein Thumbnail. Die JSON-Datei entsteht trotzdem und nennt den Grund als Warnung. Es gibt keinen Rückfall auf das Original.
- **AC-4** Jede geschwärzte Fläche besteht an ihrer kürzeren Seite aus höchstens 6 Blöcken, unabhängig von der Größe der Fläche und des Fotos.
- **AC-5** Mit `--no-redact` entstehen Thumbnails ohne Schwärzung; das JSON nennt die Schwärzung als abgeschaltet.
- **AC-6** Weder in `web` noch in einem temporären Verzeichnis entsteht zu irgendeinem Zeitpunkt ein ungeschwärztes Bild, solange die Schwärzung verlangt ist.
- **AC-7** Thumbnails eines früheren Laufs mit `--no-redact` sind nach einem Lauf mit Schwärzung ersetzt oder gelöscht, auch wenn die Schwärzung scheitert.

### Gesichter

- **AC-8** Auf den Testbildern mit freier Lizenz werden alle deutlich sichtbaren, dem Betrachter zugewandten Gesichter gefunden, auch wenn das Bild um 90, 180 oder 270 Grad gedreht ist.
- **AC-9** Auf den Testbildern ohne Gesicht wird keines gemeldet.
- **AC-10** Das JSON nennt die Anzahl der Gesichter. „Kein Gesicht gefunden“ und „nicht bestimmbar“ sind unterscheidbar. Positionen, Merkmale und Sicherheitswerte stehen nicht im JSON.

### Text und Kennzeichen

- **AC-11** Auf den Testbildern mit freier Lizenz werden alle lesbaren Kennzeichen gefunden und geschwärzt.
- **AC-12** Ein Kennzeichen wird auch dann geschwärzt, wenn die Texterkennung es zusammen mit anderem Text in einer Zeile liefert.
- **AC-13** Das JSON enthält die erkannten Texte, aber keinen Text, der als Kennzeichen gilt, sondern nur die Anzahl der Kennzeichen. Das gilt auch mit `--no-redact` und für Warnungen und Meldungen auf der Konsole.
- **AC-14** Für erkannte Texte gelten dieselben Regeln wie für übernommene Metadaten: keine absoluten Pfade, Seriennummern oder zu genauen Koordinaten; Anzahl und Länge sind begrenzt.
- **AC-15** „Kein Text gefunden“ und „nicht bestimmbar“ sind im JSON unterscheidbar.

### Betrieb

- **AC-16** Die Erkennung läuft vollständig auf dem eigenen Rechner. Sie braucht weder Netz noch zusätzliche Dateien neben dem Programm.
- **AC-17** Ein Foto, an dem ein Modell scheitert, bricht den Lauf nicht ab.
- **AC-18** Zwei Läufe mit demselben Foto und denselben Optionen liefern dieselben Flächen, Texte und Anzahlen.
- **AC-19** Die Speichergrenze des Kerns von 3 GiB gilt auch mit Erkennung und Schwärzung.
- **AC-20** Das JSON behält die Schemaversion 1: Es kommen nur Felder hinzu.

## Grenzen

Die Erkennung findet nicht alles. Übersehen werden können insbesondere:

- sehr kleine, stark verdeckte, von der Seite gezeigte oder abgewandte Gesichter,
- unscharfe oder sehr kleine Kennzeichen,
- Kennzeichen nur aus Buchstaben oder nur aus Ziffern,
- zweizeilige Kennzeichen, etwa an Motorrädern, wenn jede Zeile für sich keine Buchstaben und Ziffern mischt.

Die README sagt deutlich, dass Bilder vor dem Veröffentlichen anzusehen sind.

## Abweichungen vom Quellprojekt

- Blöcke wachsen mit der Fläche, statt fest 16 Pixel groß zu sein.
- Kennzeichen werden auch als Teil einer längeren Zeile erkannt.
- Das JSON enthält keine Positionen von Gesichtern und keine Kennzeichentexte.
- Es entsteht keine geschwärzte Bilddatei in voller Größe.

## Entscheidungen zur Umsetzung

Zwei Punkte brauchen ein eigenes ADR, bevor Code entsteht:

1. die Laufzeit für die Modelle (Kandidat: `rten` wie im Quellprojekt, reines Rust),
2. die Modelle, ihre Lizenz und Einbettung (Kandidaten: YuNet, MIT, 0,2 MB; PP-OCRv5, Apache-2.0, 13 MB). Das Programm würde dadurch um rund 13 MB größer.
