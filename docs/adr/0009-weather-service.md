---
status: accepted
date: 2026-12-24
supersedes: []
references:
  - constitution.md
  - docs/adr/0003-geocoding-service.md
  - docs/adr/0005-time-zone-crate.md
---

# ADR 0009 — Open-Meteo für das Wetter, nur auf Wunsch

## Kontext

Das PRD `photo-insights` verlangt das Wetter am Ort und zur Stunde der Aufnahme. Eingebettete Daten gibt es dafür nicht. Dienste brauchen ein ADR (Verfassung, _Security_ 5), und an sie gehen nur gerundete Koordinaten und die Aufnahmezeit (_Security_ 6).

Die Bedingungen von Open-Meteo, Stand 2026-12-24:

- Der kostenlose Zugang gilt nur für nicht kommerzielle Zwecke. Webseiten mit Werbung oder Abonnements zählen als kommerziell.
- Erlaubt sind weniger als 600 Anfragen je Minute, 5000 je Stunde und 10 000 je Tag.
- Die Daten stehen unter CC BY 4.0. Wo sie angezeigt werden, gehört ein Link auf Open-Meteo daneben.
- Protokolle mit Koordinaten und IP-Adresse werden bis zu 90 Tage aufbewahrt.

Probeabfragen vom selben Tag für Berlin zeigen drei Eigenheiten:

- Das Archiv beginnt am 1. Januar 1940; frühere Tage beantwortet es mit einem Fehler.
- Für den laufenden Tag liefert es auch Stunden, die noch bevorstehen, also Vorhersagen.
- Mit `timezone=auto` nennt es für August 2010 den Versatz +1 Stunde. Richtig wäre die Sommerzeit mit +2.

## Varianten

| Frage | Variante | Bewertung |
| :--- | :--- | :--- |
| Dienst | **Open-Meteo, Archiv** | ohne Schlüssel, weltweit, ab 1940, im Quellprojekt erprobt; nur nicht kommerziell |
| | Dienste mit Schlüssel | jeder Nutzer bräuchte ein Konto, und das Programm müsste ein Geheimnis verwalten |
| | kein Wetter | keine Pflichten, aber das PRD wäre nicht erfüllt |
| Vorgabe | an, mit `--offline` aus | wie bei den Ortsnamen; verletzt bei kommerzieller Nutzung unbemerkt die Bedingungen |
| | **aus, mit `--weather` an** | der Nutzer entscheidet bewusst |

## Entscheidung

1. **Dienst.** `https://archive-api.open-meteo.com/v1/archive`. Die Adresse ist nicht einstellbar. Ein anderer Dienst oder der bezahlte Zugang braucht ein neues ADR.
2. **Nur auf Wunsch.** Gefragt wird nur mit `--weather`; `--offline` hat Vorrang. Hilfe und README nennen die Beschränkung auf nicht kommerzielle Nutzung.
3. **Inhalt der Anfrage.** Koordinaten mit höchstens zwei Nachkommastellen, der Tag in UTC, die gewünschten Messgrößen und der User-Agent `flagged_thumbs/<Version>`.
4. **Zeit.** Die Aufnahmezeit wird in UTC umgerechnet und die Stunde verwendet, in der sie liegt. Ohne bekannte Zeitzone bleibt das Wetter unbestimmt; `timezone=auto` wird nicht benutzt. Wer die Zeitzone kennt, gibt sie mit `--timezone` an.
5. **Zeitraum.** Vom 1. Januar 1940 bis zum Vortag in UTC. Andere Tage bleiben unbestimmt, ohne Anfrage.
6. **Rate.** Alle Anfragen laufen nacheinander mit mindestens 0,2 Sekunden Abstand, höchstens 2000 je Lauf. Weitere Fotos bleiben unbestimmt, mit Warnung.
7. **Merken.** Gleicher gerundeter Ort und Tag werden je Lauf einmal gefragt. Steht in der vorhandenen JSON-Datei des Fotos schon das Wetter zu demselben gerundeten Ort und derselben Stunde, wird es übernommen.
8. **Abbruch.** Nach HTTP 403 oder 429 fragt das Programm in diesem Lauf nicht mehr. Es wiederholt keine Anfrage.
9. **Client.** Der Client aus ADR 0003 mit denselben Grenzen für Zeit, Weiterleitungen und Antwortgröße. Es kommt keine neue Abhängigkeit hinzu.
10. **Quellenangabe.** Das JSON nennt „Weather data by Open-Meteo.com“, den Link und CC BY 4.0. Die README weist darauf hin, dass die Angabe bei der Anzeige zu übernehmen ist.

## Konsequenzen

**Positiv**

- Ohne `--weather` ändert sich für niemanden etwas: keine Anfrage, keine Pflichten.
- Jeder Wert gehört zur richtigen Stunde oder fehlt.

**Negativ**

- Viele ältere Kameras speichern keine Zeitzone. Ohne `--timezone` haben diese Fotos kein Wetter.
- Der Dienst sieht ungefähre Lage, Aufnahmetag und IP-Adresse.
- Mehrere große Läufe an einem Tag können die Tagesgrenze überschreiten. Das Programm zählt nicht über Läufe hinweg; die README nennt die Grenze.
- Die Werte sind für ein Gebiet von mehreren Kilometern berechnet, nicht am Ort gemessen.

**Verfassung:** _Security_ 5 ändert sich. Bisher: „Netzzugriffe sind standardmäßig an und mit einer einzigen Option vollständig abschaltbar.“ Neu: „Netzzugriffe sind standardmäßig an, sofern das ADR des Diensts sie nicht nur auf ausdrücklichen Wunsch erlaubt, und mit einer einzigen Option vollständig abschaltbar.“ Der Rest der Regel bleibt.
