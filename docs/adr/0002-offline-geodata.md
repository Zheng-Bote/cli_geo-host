---
status: accepted
date: 2026-12-24
supersedes: []
references: []
---

# ADR 0002 — Eingebettete Orts- und Länderdaten

## Kontext

`reversegeo` soll Orte ohne Netz bestimmen, `countryflag` zu jedem Ländercode Name, Kontinent und Weltregion liefern (PRD `core-pipeline`, AC-18 und AC-23). Datensätze brauchen eine Lizenz für kommerzielle Nutzung und Weitergabe und sind auf Version und SHA-256 festgelegt (Verfassung, _Strikte Regeln_ 6). Der normale Build braucht kein Netz (_Strikte Regeln_ 7).

- **Orte:** Das Quellprojekt hat GeoNames `cities1000` in ein kompaktes Binärformat gebracht (`places.bin`, 6,7 MB, Dumps vom 2026-11-27). Dort gemessen: Der Median der Entfernung zum nächsten Ort liegt in Deutschland und den Alpen bei 3,7 km.
- **Länder:** Die Tabelle des Quellprojekts ist von Hand gepflegt, nennt rund 60 Länder und sonst „Global / Unknown“. Das widerspricht _Strikte Regeln_ 2.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Orte | **`places.bin` übernehmen** | geprüft, Leser in sicherem Rust vorhanden |
| | neu aus GeoNames erzeugen | aktueller, aber derselbe Aufwand ohne erkennbaren Nutzen |
| Länder | **Unicode CLDR** | vollständig, Gruppen nach UN M49, freie Lizenz |
| | GeoNames `countryInfo.txt` | nennt Kontinente, aber keine Weltregionen |
| | Tabelle des Quellprojekts | unvollständig |
| Ablage | **ins Programm einbetten** | eine Datei, funktioniert überall |
| | beilegen | kleineres Programm, aber Dateien können fehlen |

## Entscheidung

1. **Orte.** `places.bin` wird unverändert übernommen und mit `include_bytes!` eingebettet. SHA-256: `b8fa22a4e9464ca519fce626b640799cae99641a0b4547fff8be8a8445f93fc0`. Ein Test prüft den Wert.
2. **Zuordnung.** Es gilt der nächste Ort nach Großkreisentfernung bis 25 km. Land, Region, Kreis und Ort stammen alle von diesem Ort. Gesucht wird mit den ungerundeten Koordinaten, gerundet wird erst für Ausgabe und Dienst.
3. **Namen.** Wie im Quellprojekt gibt es englische Namen und Namen in der ersten Landessprache. Nichts wird übersetzt oder ergänzt.
4. **Länder.** Eine kleine Tabelle mit Code, englischem Namen, Kontinent und Weltregion wird aus Unicode CLDR 49.1 erzeugt, committet und eingebettet. Sie enthält alle vergebenen Codes nach ISO 3166-1 alpha-2 und zusätzlich `XK` (Kosovo), weil GeoNames diesen Code verwendet. Das Flaggen-Emoji wird aus dem Code berechnet. Was CLDR nicht zuordnet, bleibt leer.
5. **Werkzeug.** Ein Entwicklerwerkzeug unter `tools/` erzeugt beide Dateien neu. Für Orte wird das Werkzeug des Quellprojekts übernommen. Es gehört nicht zur Auslieferung. Aktualisiert wird nur bewusst, mit eigenem Commit, der Datum und neue Prüfsumme nennt.
6. **Lizenzen.** `NOTICE` nennt GeoNames (CC BY 4.0, Datum der Dumps, Hinweis auf die Umwandlung) und Unicode CLDR (Unicode License v3). Jede JSON-Datei nennt die Quelle ihrer Ortsangaben.

## Konsequenzen

**Positiv**

- Die meisten Fotos in besiedelten Gegenden brauchen keinen Netzzugriff.
- Die Länderdaten sind vollständig und nachvollziehbar erzeugt.

**Negativ**

- Das Programm und das Repository wachsen um knapp 7 MB; jede Aktualisierung vergrößert die Git-Historie erneut.
- In Grenznähe kann der nächste Ort im Nachbarland liegen.
- In mehrsprachigen Ländern passt der lokale Name nicht immer zur Sprache am Ort, etwa „Genf“ statt „Genève“.
- Ländernamen aus GeoNames und CLDR können sich in der Schreibweise unterscheiden. Die Tech Spec legt fest, welches Feld woher kommt.

**Verfassung:** Keine Regel ändert sich.
