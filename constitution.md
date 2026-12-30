---
status: active
---

# Verfassung — flagged_thumbs

Diese Verfassung enthält die systemweiten, dauerhaften Regeln des Projekts. Feature-Inhalte (User Stories, Tasklisten, Planung) gehören in PRD, Tech Spec und Plan. Jede Änderung einer Regel verweist auf ein ADR unter `docs/adr`.

`flagged_thumbs` ist ein natives Kommandozeilenprogramm. Es liest ein einzelnes Foto oder einen Ordner und schreibt je Foto Thumbnails und eine JSON-Datei in den Unterordner `web` neben den Originalen. Fachliche Vorlage ist das Projekt `wasm_geo-host`; dessen ADRs gelten hier nur, wenn ein eigenes ADR sie übernimmt.

## Architektur/Layering

1. Das Projekt liefert genau ein ausführbares Programm. Es gibt keine Wasm-Laufzeit, keine nachladbaren Plugins, keinen Server und keine Datenbank, auch kein SQLite.
2. Die Schichten sind Kommandozeile, Pipeline, Stufen und Datenmodell. Abhängigkeiten zeigen nur in dieser Richtung; das Datenmodell kennt keine andere Schicht.
3. Eine Stufe liest und ergänzt nur das gemeinsame Dokument. Sie hängt von keiner anderen Stufe ab und kennt weder die Kommandozeile noch den Ablageort der Ausgabe.
4. Stufen greifen auf Dateisystem, Netz und Uhr nur über Schnittstellen zu, die die Pipeline ihnen übergibt. So ist jede Stufe ohne Netz testbar.
5. Die Reihenfolge der Stufen steht im Code. Die Schwärzung läuft nach der Gesichts- und Texterkennung und vor jeder Stufe, die Anzeigebilder erzeugt.
6. Einzelbild und Ordner durchlaufen dieselbe Pipeline und liefern je Foto dasselbe Ergebnis. Ausgenommen sind Angaben, die sich auf andere Fotos beziehen, etwa Duplikate.
7. Dauerhafte Foto-Ausgaben liegen nur im Ordner `web`; jede JSON-Datei ist für sich vollständig und nennt die Version ihres Schemas. Ein gemeinsamer Cache und Tageszähler für Online-Dienste darf in einer konfigurierten Zustandsdatei außerhalb von `web` liegen (ADR 0011).

## Security

1. Originale werden standardmäßig nur gelesen und nie verschoben oder gelöscht. Nur auf ausdrücklichen Wunsch des Nutzers (Opt-in per Konfiguration oder Option) darf das Programm Metadaten verlustfrei und atomar in unterstützte Originale schreiben (ADR 0014).
2. Geschrieben wird nur in den Ordner `web`, in eine per Konfiguration erlaubte Cache-/Zustandsdatei für Online-Dienste (ADR 0011), auf ausdrücklichen Opt-in verlustfrei und atomar in unterstützte Originaldateien (ADR 0014) und in ein temporäres Verzeichnis, das am Ende des Laufs entfernt wird. Symbolische Links führen nicht aus diesen Zielorten hinaus.
3. Der Ordner `web` gilt als veröffentlichbar. Er enthält keine ungeschwärzten Zwischenbilder, und die JSON-Dateien enthalten keine absoluten Pfade, keine Seriennummern, keine erkannten Kennzeichentexte und keine Koordinaten, die genauer sind als eingestellt. Das gilt auch für übernommene Rohdaten aus EXIF, IPTC und XMP.
4. Die Schwärzung ist standardmäßig an. Ist sie verlangt und schlägt fehl, entsteht für dieses Foto kein Anzeigebild. Es gibt keinen Rückfall auf das Original.
5. Netzzugriffe sind standardmäßig an, sofern das ADR des Diensts sie nicht nur auf ausdrücklichen Wunsch erlaubt, und mit einer einzigen Option vollständig abschaltbar. Erlaubt sind nur per ADR festgelegte Dienste, nur über HTTPS — ausgenommen lokale Loopback-Endpunkte (`127.0.0.1`, `localhost`, `[::1]`) eines per ADR zugelassenen lokalen Modell-Servers (ADR 0015) — und nur, wenn die eingebetteten Daten nicht ausreichen.
6. An externe Orts-, Zeitzonen- und Wetterdienste gehen nur Koordinaten in der nötigen, gerundeten Genauigkeit und die Aufnahmezeit, nie Bilder, Dateinamen oder andere Metadaten. Ein verkleinertes Arbeitsbild ohne Metadaten und ohne Dateinamen darf nur auf ausdrücklichen Opt-in an den konfigurierten VLM-Dienst zur Bildbeschreibung übermittelt werden (ADR 0015). Die Nutzungsregeln jedes Dienstes, insbesondere seine Anfragerate, gelten auch bei der Ordnerverarbeitung.
7. Bilddateien, ihre Metadaten und Antworten aus dem Netz sind nicht vertrauenswürdig. Größe, Pixelzahl und Antwortlänge sind begrenzt; eine fehlerhafte Datei beendet nie das Programm.

## Strikte Regeln

1. Der Produktionscode ist sicheres, idiomatisches Rust ohne eigenes `unsafe`. Abhängigkeiten, die C- oder C++-Code einbinden, brauchen ein ADR.
2. Kein Wert wird erfunden. Was sich nicht bestimmen lässt, bleibt leer und wird als Warnung gemeldet; „nicht bestimmt“ und „nichts gefunden“ sind im JSON unterscheidbar. Mocks und Platzhalter gibt es nur in Tests.
3. Produktionscode enthält kein `.unwrap()`, `.expect()` und `panic!`. Fehler werden mit `?` weitergegeben: `anyhow` im Programm, `thiserror` in Bibliotheken.
4. Bei der Ordnerverarbeitung bricht ein fehlerhaftes Foto den Lauf nicht ab. Am Ende steht eine Zusammenfassung, und der Exit-Code zeigt an, ob Fotos fehlgeschlagen sind.
5. Ausgabedateien werden atomar geschrieben. Ein abgebrochener Lauf lässt sich wiederholen und hinterlässt keine halben Dateien. Zwei Originale überschreiben sich nie gegenseitig die Ausgabe.
6. Neue Abhängigkeiten, Modelle und Datensätze brauchen ein ADR und eine Lizenz, die kommerzielle Nutzung und Weitergabe erlaubt. `NOTICE` nennt Herkunft und Lizenz. Modelle und Datensätze sind auf Version und SHA-256 festgelegt.
7. Der normale Build braucht über die Cargo-Abhängigkeiten hinaus kein Netz.
8. Jeder Test nennt sein Akzeptanzkriterium direkt darüber in der Form `// <slug> AC-<n>: <Beschreibung>`. Testbilder haben eine geklärte Lizenz und eine Quellenangabe; private Fotos kommen nicht ins Repository.
9. Vor jedem Merge laufen `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` und `sdd gate pre-merge` ohne Fehler.
