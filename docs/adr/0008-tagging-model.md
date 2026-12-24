---
status: accepted
date: 2026-12-24
supersedes: []
references:
  - docs/adr/0006-inference-runtime.md
  - docs/adr/0007-detection-models.md
---

# ADR 0008 — CLIP für Schlagwörter, als Datei neben dem Programm

## Kontext

Das PRD `photo-insights` verlangt Schlagwörter aus einer festen Liste. Das Quellprojekt nutzt dafür den Bildteil von CLIP ViT-B/32: Das Modell bildet das Foto auf einen Vektor ab, verglichen wird mit vorab berechneten Vektoren der Begriffe. Die Modelldatei hat 89 MB; die drei Modelle aus ADR 0007 haben zusammen 13 MB und sind eingebettet.

Messung vom 2026-12-24 mit dem Code des Quellprojekts, nativ, ein Thread, Apple Silicon, 22 Fotos (8 Testbilder und 14 private):

| Größe | Wert |
| :--- | --: |
| Laden samt Prüfsumme, einmal je Lauf | 0,17 s |
| Verkleinern und Auswerten je Foto | 51–74 ms |
| Speicherspitze des ganzen Messprogramms | 0,35 GB |
| Fotos mit mindestens einem Begriff ab 0,10 | 18 von 22 |

Die Begriffe passen meist, etwa „a car“ auf drei der vier Autofotos und „a space suit“ auf dem Bild des Astronauten. Es gibt auch Fehler: Eine Tafel mit deutschem Text gilt als „a timetable“.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Modell | **CLIP ViT-B/32, Bildteil, int8** (89 MB) | im Quellprojekt erprobt, läuft mit `rten`, Begriffe ohne Training änderbar |
| | Klassifikator mit festen ImageNet-Klassen | kleiner, aber viele Hunderassen und kaum Szenen wie „a village“ |
| | Modell für Bildbeschreibungen | ganze Sätze sind laut PRD kein Ziel; deutlich größer |
| Ablage | einbetten | immer vorhanden, aber Programm und Repository wachsen um 89 MB, auch für alle, die keine Schlagwörter brauchen |
| | **eigene Datei, von einem Skript geladen** | kleines Programm; ohne Datei fehlen nur die Schlagwörter |
| | Programm lädt die Datei selbst | bequem, aber ein weiterer Netzzugriff im Programm |

## Entscheidung

1. **Modell.** `onnx/vision_model_int8.onnx` aus `Xenova/clip-vit-base-patch32` auf Hugging Face, Revision `6b7c523703ae26e39be4b03774966f8571c7f523`, 88 648 877 Byte, SHA-256 `0ab0c1b3ace708e539633af1744d5a95247fe4e14d3e08ff197ef82a6cb9bd93`.
2. **Ablage.** Das Programm sucht `clip-vit-b32-vision-int8.onnx` neben der ausführbaren Datei oder am Ort aus `--tag-model`. Es prüft Größe und SHA-256, bevor es die Datei lädt. Passt etwas nicht, bleiben die Schlagwörter unbestimmt, mit einem Hinweis je Lauf. Ein anderes Modell braucht ein neues ADR.
3. **Laden.** Ein Skript im Repository holt die Datei über HTTPS von der festen Revision und legt sie erst nach erfolgreicher Prüfung an ihren Platz. Weder Programm noch Build laden sie. Ins Repository kommt sie nicht.
4. **Begriffe.** Liste und Vektoren (`labels.txt`, `labels.bin`, 0,6 MB) werden aus dem Quellprojekt übernommen und eingebettet. Ein Test prüft, dass beide zusammengehören. Neue Begriffe werden mit dem Werkzeug des Quellprojekts berechnet; der Textteil des Modells kommt nicht in dieses Projekt.
5. **Personen.** Die Liste enthält nur neutrale Begriffe wie „people“. Ein Test vergleicht sie mit einer Sperrliste der im PRD genannten Merkmale.
6. **Auswahl.** Höchstens fünf Begriffe ab 0,10 Wahrscheinlichkeit, wie im Quellprojekt.
7. **Laufzeit.** `rten` nach ADR 0006, auf demselben Weg wie die übrigen Modelle: ein Thread je Lauf, begrenzte Zahl gleichzeitiger Läufe.
8. **Tests.** Tests, die das Modell brauchen, sind mit `#[ignore]` und Begründung markiert, damit ein fehlendes Modell sichtbar ist und nicht als bestanden zählt. Die CI lädt die Datei mit dem Skript und führt sie aus.
9. **Lizenz.** `NOTICE` nennt OpenAI, die Quelle der ONNX-Fassung und MIT; der Lizenztext liegt bei den Begriffen.

## Konsequenzen

**Positiv**

- Das Programm wächst nur um 0,6 MB.
- Wer keine Schlagwörter braucht, muss nichts laden.

**Negativ**

- Schlagwörter brauchen einen zusätzlichen Schritt nach der Installation.
- Die Wahrscheinlichkeit gilt nur im Vergleich mit den anderen Begriffen der Liste. Sie sagt nicht, wie sicher ein Begriff auf dem Foto zu sehen ist.
- OpenAI rät in der Modellkarte vom produktiven Einsatz ab. README und `NOTICE` nennen das.
- Die MIT-Lizenz stammt aus dem Repository von OpenAI. Die Seite der ONNX-Fassung nennt im Text keine eigene. Geprüft ist nicht, woher die Trainingsbilder stammen.
- Verschwindet die Datei bei Hugging Face, braucht das Skript eine andere Quelle; die Prüfsumme bleibt.

**Verfassung:** Keine Regel ändert sich.
