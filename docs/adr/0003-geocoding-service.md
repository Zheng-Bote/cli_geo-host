---
status: accepted
date: 2026-12-24
supersedes: []
references:
  - docs/adr/0002-offline-geodata.md
---

# ADR 0003 — Online-Dienst für Ortsnamen und HTTPS-Client

## Kontext

Findet ADR 0002 keinen Ort bis 25 km, darf der Kern online fragen (PRD `core-pipeline`, AC-19 bis AC-22). Die Verfassung erlaubt nur per ADR festgelegte Dienste, nur über HTTPS und unter Einhaltung ihrer Nutzungsregeln (_Security_ 5 und 6). Das Quellprojekt fragt das öffentliche Nominatim von OpenStreetMap.

Dessen [Nutzungsregeln](https://operations.osmfoundation.org/policies/nominatim/) (gelesen am 2026-12-24) verlangen unter anderem:

- höchstens eine Anfrage pro Sekunde, bei Massenabfragen nur ein Thread und ein Rechner;
- höchstens vier Anfragen pro Minute bei Skripten, die länger als einen Tag oder regelmäßig laufen;
- einen eigenen User-Agent und eine sichtbare Quellenangabe (ODbL);
- dass Ergebnisse gemerkt und gleiche Anfragen nicht wiederholt werden;
- dass sich der Dienst ohne neues Programm umschalten lässt;
- eine bewusste Entscheidung des Entwicklers für den Dienst. Massenabfragen sind nicht erwünscht, kleine einmalige geduldet.

Anfragen gibt es nur für Fotos fern jedes Orts, etwa auf See oder in der Wildnis. Ein Ordner mit Tausenden solcher Fotos wäre trotzdem eine Massenabfrage.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Dienst | **öffentliches Nominatim, Adresse umstellbar** | wie im Quellprojekt, ohne Schlüssel; nur für kleine Mengen |
| | kommerzieller Anbieter | höhere Grenzen, aber Konto und Schlüssel nötig |
| | kein Dienst | einfachste Lösung, widerspricht der Entscheidung „standardmäßig online“ |
| Merken | **frühere JSON-Datei des Fotos** | kein neuer Zustand, passt zu _Architektur_ 7 |
| | eigene Cache-Datei | verboten: Zustand liegt nur in `web`, und dort gibt es keine Sammeldatei |
| Client | **`ureq` mit rustls** | blockierend, schlank, Grenzen eingebaut |
| | `reqwest` | bringt eine asynchrone Laufzeit mit |
| Zertifikate | **Zertifikatsspeicher des Systems** | eigene und Firmen-Zertifikate funktionieren |
| | mitgelieferte Mozilla-Liste | unabhängig vom System, aber nur mit Updates aktuell |

## Entscheidung

1. **Dienst.** Vorgabe ist `https://nominatim.openstreetmap.org/reverse`. `--geocoder-url` stellt auf einen anderen Dienst mit derselben Schnittstelle um, etwa eine eigene Instanz. Erlaubt ist nur `https`. Weitere Dienste brauchen ein neues ADR.
2. **Inhalt der Anfrage.** Gesendet werden Koordinaten mit höchstens zwei Nachkommastellen, Antwortformat, Sprache `en` und der User-Agent `flagged_thumbs/<Version>`. Persönliche Angaben enthält die Anfrage nicht.
3. **Rate.** Alle Anfragen laufen nacheinander über eine Stelle, mit mindestens einer Sekunde Abstand. Je Lauf gehen höchstens 500 Anfragen hinaus. Weitere Orte bleiben unbestimmt, mit Warnung.
4. **Merken.** Gleiche gerundete Koordinaten werden je Lauf einmal gefragt. Steht in der vorhandenen JSON-Datei des Fotos schon ein Ergebnis des Dienstes zu denselben gerundeten Koordinaten, wird es übernommen. Ist `--gps-decimals` kleiner als 2, geht das nicht, weil die Datei die Koordinaten zu grob enthält.
5. **Abbruch.** Nach HTTP 403 oder 429 fragt das Programm in diesem Lauf nicht mehr. Es wiederholt keine Anfrage.
6. **Quellenangabe.** Stammt ein Ort vom Dienst, nennt das JSON „© OpenStreetMap contributors“ und die Lizenz ODbL. Wer die Daten anzeigt, übernimmt die Angabe; die README weist darauf hin.
7. **Client.** `ureq` 3.6 mit rustls und `rustls-platform-verifier`, ohne Komprimierung. Fest eingestellt sind `https_only`, 5 s Gesamtzeit, höchstens drei Weiterleitungen und 1 MiB Antwort. Die Zertifikatsprüfung ist nicht abschaltbar. Proxy-Variablen der Umgebung gelten.
8. **C-Code.** rustls nutzt `ring`, das C und Assembler enthält. Das ist hiermit nach _Strikte Regeln_ 1 zugelassen, nur für TLS.
9. **`--offline`.** Mit dieser Option wird der Client gar nicht erst erzeugt.

## Konsequenzen

**Positiv**

- Das Programm hält die Regeln des Dienstes von sich aus ein, auch bei Ordnern.
- Ein wiederholter Lauf fragt bekannte Orte nicht erneut.

**Negativ**

- Der Dienst sieht die ungefähre Lage und die IP-Adresse. Wer das nicht will, nutzt `--offline`.
- Wegen der Rundung auf etwa 1 km kann der Dienst einen Nachbarort nennen.
- Fotos mit vielen verschiedenen abgelegenen Orten verlangsamen den Lauf um mindestens eine Sekunde je Ort.
- Regelmäßige Läufe (etwa per Cron) überschreiten womöglich die vier Anfragen pro Minute. Das Programm erkennt das nicht; die README nennt dafür `--offline` oder eine eigene Instanz.
- Der Build braucht für `ring` einen C-Compiler. Unter Linux müssen `ca-certificates` installiert sein.

**Verfassung:** Keine Regel ändert sich.
