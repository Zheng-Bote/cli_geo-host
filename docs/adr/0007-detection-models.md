---
status: accepted
date: 2026-12-24
supersedes: []
references:
  - docs/adr/0006-inference-runtime.md
---

# ADR 0007 — YuNet und PP-OCRv5, eingebettet, mit Suche in Kacheln

## Kontext

Die Schwärzung braucht Modelle für Gesichter und für Text; Kennzeichen werden am Text erkannt (PRD `privacy-redaction`). Modelle brauchen eine Lizenz für kommerzielle Nutzung und Weitergabe und sind auf Version und SHA-256 festgelegt (Verfassung, _Strikte Regeln_ 6).

Beide Modelle verkleinern das Foto vor der Suche: YuNet auf 640, die Textsuche auf 960 Pixel an der längsten Seite. Was im Foto klein ist, geht dabei verloren. Eine Messung vom 2026-12-24 zeigt, wie stark das ins Gewicht fällt. Dafür wurde jedes Testbild des Quellprojekts verkleinert in ein Foto von 4000 × 3000 Pixeln gesetzt. „Kacheln“ heißt: vier überlappende Ausschnitte werden einzeln durchsucht.

| Breite des Motivs im Foto | Gesichter (10), ganzes Bild | Gesichter, vier Kacheln | Kennzeichen (4), ganzes Bild | Kennzeichen, vier Kacheln |
| :--- | --: | --: | --: | --: |
| volle Breite | 10 | 10 | 4 | 4 |
| ein Drittel | 10 | 10 | **0** | 4 |
| ein Sechstel | 4 | 10 | 0 | 3 |
| ein Zehntel | 0 | 8 | 0 | 0 |

Ein Auto, das ein Drittel des Fotos einnimmt, ist ein alltäglicher Fall, und sein Kennzeichen ist im Original gut lesbar. Das Verfahren des Quellprojekts hätte es nicht geschwärzt. Auf den vier Bildern ohne Gesicht meldeten auch die Kacheln keines.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Gesichter | **YuNet 2023mar** (MIT, 0,2 MB) | im Quellprojekt mit UltraFace verglichen: findet mehr Gesichter und ist kleiner |
| | UltraFace RFB-320 (MIT, 1,3 MB) | schneller, fand im Gruppenbild weniger |
| Text | **PP-OCRv5 mobile, lateinisch** (Apache-2.0, 12,9 MB) | im Quellprojekt 9 von 9 lesbaren Kennzeichen, länderunabhängig |
| Kennzeichen | **Regel auf erkanntem Text** | kein weiteres Modell |
| | eigener Detektor LPD-YuNet (Apache-2.0, 4 MB) | im Quellprojekt höchstens 4 von 9 europäischen Kennzeichen, mit Fehltreffern |
| Suche | nur ganzes Bild | schnell, übersieht Kennzeichen in alltäglichen Fotos |
| | **ganzes Bild und vier Kacheln** | fünf Durchläufe statt einem |
| | ganzes Bild und neun Kacheln | findet auch bei einem Zehntel alle 10 Gesichter; zehn Durchläufe |
| Ablage | **ins Programm einbetten** | eine Datei, funktioniert überall; wie `places.bin` in ADR 0002 |
| | beilegen | kleineres Programm, aber Dateien können fehlen |

## Entscheidung

1. **Gesichter.** YuNet `face_detection_yunet_2023mar.onnx`, SHA-256 `8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4`. Gesucht wird in vier Drehungen (0, 90, 180 und 270 Grad); doppelte Treffer werden zusammengeführt.
2. **Text.** PP-OCRv5 mobile aus den Hugging-Face-Repositorys von PaddlePaddle:
   - Suche `PP-OCRv5_mobile_det.onnx`, SHA-256 `a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d`;
   - Lesen `latin_PP-OCRv5_mobile_rec.onnx`, SHA-256 `7888113072263cb471b93f66dd5e2ad70548dc526fa1ace760d0d973dd121498`;
   - Zeichenliste `latin_PP-OCRv5_mobile_rec.yml`, SHA-256 `0bbe984570f597af3638e50bdf2e8276f3ab26a61966096538b3b0d1849f5c84`.
3. **Kennzeichen.** Sie werden nur über die Textregel des PRD erkannt. Ein eigener Detektor braucht ein neues ADR.
4. **Kacheln.** Fotos, die größer sind als die Eingabe des Modells, werden als Ganzes und zusätzlich in vier überlappenden Kacheln durchsucht. Doppelte Treffer werden zusammengeführt, damit Anzahl und Texte stimmen. Die Überlappung und die Schwelle für die Größe legt die Tech Spec fest.
5. **Ablage.** Die Dateien liegen unverändert unter `data/models/` und werden mit `include_bytes!` eingebettet. Ein Test prüft die Prüfsummen. Der Build lädt nichts herunter.
6. **Lizenzen.** `NOTICE` nennt Herkunft, Urheber und Lizenz; die Lizenztexte liegen neben den Modellen.
7. **Testbilder.** Übernommen werden die Bilder des Quellprojekts mit geklärter Lizenz (gemeinfrei oder CC BY-SA mit Namensnennung), mit ihren Quellenangaben.

## Konsequenzen

**Positiv**

- Kennzeichen und kleine Gesichter werden auch in großen Fotos gefunden.
- Beide Modelle sind im Quellprojekt erprobt.

**Negativ**

- Fünf Durchläufe kosten hochgerechnet rund 1,5 bis 2 Sekunden Rechenzeit je Foto und Thread. Mehrere Fotos laufen gleichzeitig, sodass sich die Zeit bei Ordnern verteilt.
- Programm und Repository wachsen um gut 13 MB. Das Programm hat heute knapp 18 MB.
- Sehr kleine Kennzeichen bleiben unerkannt, siehe die letzte Zeile der Messung und die Grenzen im PRD.
- Die Messreihe ist klein: 10 Gesichter und 4 Kennzeichen, künstlich verkleinert. Sie zeigt die Richtung, keine Trefferquote.
- Geprüft ist die Lizenz der Modelle, nicht die Herkunft ihrer Trainingsbilder.

**Verfassung:** Keine Regel ändert sich.
