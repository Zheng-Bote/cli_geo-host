---
status: active
release: 0.1.0
---
<!--
Gliederung: arc42-Template 9.1, © Dr. Peter Hruschka, Dr. Gernot Starke und Mitwirkende, https://arc42.org
Lizenz: Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0), https://creativecommons.org/licenses/by-sa/4.0/
Geändert: deutsche Übersetzung der Gliederung, Hilfetexte gekürzt (SDD Studio, ADR 0006). Der Inhalt, den das Projekt einträgt, gehört dem Projekt.
-->

# Architekturdokumentation — flagged_thumbs (`cli_geo-host`)

Gliederung nach dem [arc42](https://arc42.org)-Template 9.1 (© Dr. Peter Hruschka, Dr. Gernot Starke und Mitwirkende), lizenziert unter [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/); deutsche Fassung der Gliederung. `release:` im Kopf nennt den Stand (`0.1.0`), den diese Seite beschreibt.

![Architecture](diagrams/architecture.svg)

# Einführung und Ziele {#section-introduction-and-goals}

## Aufgabenstellung {#_requirements_overview}

`flagged_thumbs` ist ein natives Kommandozeilenprogramm in reinem Rust (Apache-2.0). Es liest ein einzelnes Foto oder einen Ordner (optional rekursiv) und erzeugt je Foto eine bereinigte, für sich vollständige JSON-Datei (`schema_version: 1`) sowie aufrechte, metadatenfreie Thumbnails (AVIF oder JPEG) im Unterordner `web/` neben den Originalen.

Originale werden standardmäßig ausschließlich gelesen. Nur auf ausdrücklichen Opt-in (`--write-original` oder `[writeback].enabled = true`) schreibt das Programm ermittelte Metadaten verlustfrei und atomar in unterstützte Originaldateien (JPEG, PNG, WebP, HEIF/HEIC, AVIF) zurück. Verbindliche Projektregeln stehen in der [Verfassung](../constitution.md); die fachlichen Anforderungen liegen in den PRDs unter [`docs/prd/`](prd/core-pipeline.md).

## Qualitätsziele {#_quality_goals}

| Priorität | Qualitätsziel | Konkrete Ausprägung |
| :---: | :--- | :--- |
| 1 | **Datenschutz & Sicherheit** | Standardmäßige Schwärzung erkannter Gesichter und Kennzeichen ohne Rückfall auf das Original; keine absoluten Pfade, Seriennummern, API-Keys, Kennzeichentexte oder zu genauen Koordinaten in `web/*.json`; Symlink-Schutz und striktes HTTPS (Loopback-Ausnahme nur für lokales VLM). |
| 2 | **Integrität der Originale** | Originale bleiben ohne Opt-in bytegleich; Opt-in-Writeback arbeitet rein verlustfrei (ohne Bild-Rekodierung) und atomar mit Rechteerhalt; fehlerhafte Einzelbilder brechen nie den Gesamtlauf ab. |
| 3 | **Offline-Fähigkeit & Portabilität** | Genau ein ausführbares Binary ohne Datenbank, Server oder Wasm-Laufzeit; eingebetteter GeoNames-Gazetteer (`places.bin`), CLDR-/GeoNames-Ländertabelle (`countries.tsv`), eingebettete Zeitzonendatenbank (`jiff`) sowie eingebettete YuNet- und PP-OCRv5-Modelle; `--offline` kappt jeden Netzzugriff. |
| 4 | **Determinismus & Nachvollziehbarkeit** | Feste 12-stufige Pipeline (`STAGE_ORDER`); „nicht bestimmt“ (`undetermined`) und „nichts gefunden“ (`none`) sind im JSON klar unterscheidbar; alle Modelle und Datensätze sind über Version und SHA-256 festgelegt. |
| 5 | **Wartbarkeit & Testbarkeit** | Strikte 4-Schichten-Architektur mit Port-Traits (`StageContext`), wodurch jede Stufe ohne Netz und Dateisystem testbar ist; `unsafe_code = "forbid"` sowie `unwrap_used`/`expect_used`/`panic = "deny"`. |

## Stakeholder {#_stakeholders}

| Rolle | Erwartung |
| :--- | :--- |
| **Fotografierende / Endnutzer** | Sichere, schnelle Aufbereitung lokaler Fotobestände für Web-Galerien (`web/`) mit Datenschutz-Schwärzung, Orts-/Länder-/Wetterdaten und optionalem verlustfreiem Metadaten-Writeback. |
| **Betreibende / Skript-Nutzer** | Stabiler CLI-Vertrag (Exit-Codes `0`/`1`/`2`, sauberes `stdout`, `--dry-run`, `--skip-existing`, `--progress`), konfigurierbare TOML-Datei ([`flagged_thumbs.toml.example`](../flagged_thumbs.toml.example)), persistenter Cache und eingehaltene Dienst-Rate-Limits. |
| **Entwickelnde / Prüfende** | Klare Schichtgrenzen, Spec-Driven Development (`sdd`), nachvollziehbare ADRs, reproduzierbare Builds (`--locked`) und schnelle lokale Tests ohne Netz. |

# Randbedingungen {#section-architecture-constraints}

Die verbindlichen Randbedingungen stammen aus [`constitution.md`](../constitution.md) und [`Cargo.toml`](../Cargo.toml):

- **Einzelbinary ohne Infrastruktur:** Genau ein natives Executable (`flagged_thumbs`); keine Wasm-Laufzeit, keine Plugins, kein Server, keine Datenbank (auch kein SQLite).
- **Sprache & Sicherheit:** Rust Edition 2021, MSRV `1.95` (CI gepinnt auf `1.100.1`), `unsafe_code = "forbid"`, `clippy::{unwrap_used, expect_used, panic} = "deny"`, `panic = "unwind"` im Release-Profil für `catch_unwind` je Foto.
- **Abhängigkeiten & Lizenzen:** Neue Crates, C/C++-Code, Modelle und Datensätze erfordern ein akzeptiertes ADR, eine kommerziell nutzbare Lizenz und einen Eintrag in [`NOTICE`](../NOTICE). Der normale Build benötigt über die Cargo-Abhängigkeiten hinaus kein Netz.
- **SDD-Prozess:** Änderungen folgen Issue → Feature-Branch → Pull Request (`Closes #<n>`); vor jedem Merge laufen `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` und `sdd gate pre-merge`.

# Kontextabgrenzung {#section-context-and-scope}

## Fachlicher Kontext {#_business_context}

![System Context (D2)](architecture/00-system-context.svg)

- **Lokal-erster Kern:** `flagged_thumbs` liest Originale (JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF, AVIF) und optional `flagged_thumbs.toml` sowie das externe CLIP-FP16-Modell und schreibt atomar veröffentlichbare Ergebnisse nach `web/`.
- **Optionale lokale Ziele:** Nur außerhalb von `--offline` und `--dry-run` wird `cache.json` ([ADR 0011](adr/0011-config-and-state-storage.md)) aktualisiert; Originale bleiben ohne `--write-original` bzw. `[writeback].enabled = true` ([ADR 0014](adr/0014-original-metadata-writeback.md)) bytegleich.
- **Sparsame Online-Anbindung:** Nominatim ([ADR 0003](adr/0003-geocoding-service.md), [ADR 0012](adr/0012-geocoding-and-timezone-services.md)) greift nur außerhalb des 25-km-Radius von `places.bin`; `geocode.xyz` ([ADR 0021](adr/0021-geocode-xyz-and-local-places.md)), GeoNames Timezone ([ADR 0012](adr/0012-geocoding-and-timezone-services.md)), Open-Meteo ([ADR 0009](adr/0009-weather-service.md), [ADR 0020](adr/0020-avif-weather-cache-cli-ux.md)) und das lokale VLM ([ADR 0015](adr/0015-local-vlm-photo-description.md)) sind strikt Opt-in.
- **Vollständige Abschaltbarkeit:** `--offline` unterbindet ausnahmslos jeden Netz- und Loopback-Zugriff sowie das Schreiben der Cache-Datei.

### C4 System Context (Structurizr)

Die C4-Kontextansicht ergänzt das D2-Diagramm um standardisierte C4-Elementtypen und Protokollbeziehungen auf Systemebene; die fachliche Systemgrenze ist deckungsgleich.

![C4 System Context](architecture/structurizr/SystemContext.svg)

![C4 System Context Key](architecture/structurizr/SystemContext-key.svg)

| Kommunikationspartner | Richtung | Ausgetauschte Daten |
| :--- | :--- | :--- |
| **Lokales Dateisystem (Originale)** | lesend (Standard) / schreibend (nur Opt-in) | Bilddateien (JPEG, PNG, TIFF, BMP, WebP, HEIC/HEIF, AVIF); bei `--write-original` atomares, verlustfreies Metadaten-Update (JPEG, PNG, WebP, HEIC/HEIF, AVIF). |
| **Ausgabeordner `web/`** | schreibend | Bereinigte `<foto>.json` (`schema_version: 1`) und Thumbnails `<foto>.<größe>.<avif\|jpg>`. |
| **Zustandsdatei `cache.json`** | lesend & schreibend (außer `--offline` / `--dry-run`) | Schema-Version, UTC-Tageszähler und gecachte Antworten gerundeter Koordinaten (nie exakte Koordinaten, Pfade oder Secrets). |
| **Nominatim (OSM)** | ausgehend HTTPS (Fallback nach `places.bin`) | Gerundete Koordinaten (`query_decimals`, Vorgabe 4), optional Kontakt-`email`; zurück: englische (und opt-in lokale) Ortsnamen. |
| **geocode.xyz (Opt-in)** | ausgehend HTTPS | Gerundete Koordinaten + optionaler `auth`-Key (`FLAGGED_THUMBS_GEOCODE_XYZ_KEY`); zurück: Adresse (`UK` → `GB`) + IANA-Zeitzone (`moreinfo=1`). |
| **GeoNames Timezone (Opt-in)** | ausgehend HTTPS | Gerundete Koordinaten + `username` (`FLAGGED_THUMBS_TIMEZONE_USER`); zurück: IANA-Zeitzonenname. |
| **Open-Meteo Archive (Opt-in)** | ausgehend HTTPS | Auf 2 Nachkommastellen gerundete Koordinaten + UTC-Tag (1940 bis Vortag); zurück: stündliche Wetterdaten. |
| **oMLX / Ollama VLM (Opt-in)** | ausgehend Loopback-HTTP oder HTTPS | Verkleinertes, aufrechtes JPEG ohne Metadaten und ohne Dateinamen; zurück: Bildbeschreibung. |

## Technischer Kontext {#_technical_context}

- **CLI & Konfiguration:** `clap` 4.6, optionale TOML-Datei (`toml` 1.2) über `--config` oder Suchpfad (`./flagged_thumbs.toml`, XDG/macOS/Windows-Konfigurationsordner), Umgebungsvariablen (`FLAGGED_THUMBS_TIMEZONE_USER`, `FLAGGED_THUMBS_GEOCODE_XYZ_KEY`, `FLAGGED_THUMBS_DESCRIPTION_API_KEY`).
- **HTTP/TLS:** `ureq` 3.6 mit `rustls` 0.23 (`ring`, `rustls-platform-verifier`), `https_only` (Ausnahme: Loopback `127.0.0.1`/`localhost`/`[::1]` ausschließlich für VLM nach ADR 0015), 5 s Timeout (VLM konfigurierbar 5–600 s), max. 3 Weiterleitungen, 1 MiB Antwortgrenze.
- **Atomare Dateioperationen:** Temporäre Dateien im Zielverzeichnis über `tempfile`, `sync_all`, Rechteerhalt und atomares Umbenennen (`persist`); Symlinks werden durchgängig abgewiesen.

# Lösungsstrategie {#section-solution-strategy}

1. **Strikte Schichten & Ports:** Kommandozeile (`src/cli.rs`, `src/config.rs`, `src/main.rs`) → Pipeline (`src/pipeline/`) → Stufen (`src/stages/`) → Datenmodell (`src/model/`). Stufen kennen nur `Document` und `StageContext` (Port-Traits für Netz, Modelle und Dienste).
2. **Offline-First & Einbettung:** Häufige Nachschlagewerke (`data/places.bin`, `data/countries.tsv`, `jiff`-TZDB) und Kernmodelle (YuNet, PP-OCRv5, CLIP-Begriffsvektoren) sind direkt ins Binary eingebettet; externe Dienste werden nur als Fallback oder per Opt-in genutzt.
3. **Verlustfreie Container-Manipulation in reinem Rust:** Statt C/C++-Bibliotheken (`exiv2`/`libheif`) nutzt `writeback` reine, grenzgeprüfte Rust-Parser/-Writer für JPEG (APP1/APP13), PNG (`eXIf`/`iTXt`), WebP (RIFF `EXIF`/`XMP `), HEIC/HEIF und AVIF (ISOBMFF `meta`/`iinf`/`iref`/`iloc`/`mdat`) sowie einen append-only TIFF-Copyright-Updater.
4. **Ressourcen- & Fehlerisolation:** `Budgets` begrenzen parallel gehaltene Dateigrößen (`512 MiB`) und Pixel (`150 MP`); `ModelSlots` begrenzt parallele ONNX-Inferenz auf `4`; `catch_unwind` isoliert Fehler pro Foto.

# Bausteinsicht {#section-building-block-view}

## Whitebox Gesamtsystem {#_whitebox_overall_system}

![Building Block View](architecture/01-building-blocks.svg)

- **Strikte 4-Schichten-Abhängigkeit:** Abhängigkeiten verlaufen ausschließlich von `CLI & Config` → `Pipeline` → `12 Stufen` → `Datenmodell` (`src/model/` kennt keine andere Schicht, Verfassung _Architektur/Layering_ 2).
- **Port-Traits (`src/stages/ports.rs`):** Stufen greifen auf Netz, Uhr und Modelle nur über abstrakte Traits (`PlaceService`, `TimezoneService`, `WeatherService`, `Tagger`, `TextReader`, `FaceFinder`, `DescriptionService`) zu und bleiben vollständig offline testbar.
- **Eingebettete Offline-Assets:** `data/places.bin`, `data/countries.tsv`, YuNet, PP-OCRv5, CLIP-Begriffsvektoren und die `jiff`-Zeitzonendatenbank werden über `include_bytes!`/`include_str!` bzw. `tzdb-bundle-always` direkt im Binary ausgeliefert.
- **Reproduzierbarer Datenimport:** Das separate Workspace-Crate `tools/geodata-import` erzeugt `data/places.bin` und `data/countries.tsv` deterministisch aus GeoNames- und Unicode-CLDR-Quellen ([ADR 0002](adr/0002-offline-geodata.md), [ADR 0018](adr/0018-country-details-offline.md)).

| Schicht / Modul | Verantwortung |
| :--- | :--- |
| **`src/main.rs`, `src/cli.rs`, `src/config.rs`** | CLI-Parsing, TOML-/Env-Validierung, Fortschritts- und Exit-Code-Ausgabe (`0`/`1`/`2`). |
| **`src/pipeline/`** | Foto-Discovery (`discover.rs`), Worker-Pool mit Speicher-/Pixel-Budgets (`run.rs`), Ausgaben & Namensregeln (`names.rs`, `output.rs`), Duplikatabgleich (`duplicates.rs`), Online-Clients (`http.rs`, `geocoder.rs`, `geocode_xyz.rs`, `timezone.rs`, `weather.rs`, `description.rs`), persistenter Cache (`state.rs`), CLIP-Modelllader (`tag_model.rs`) und Original-Writeback (`writeback.rs`). |
| **`src/stages/`** | Die 12 isolierten Verarbeitungsstufen (`STAGE_ORDER`), Port-Traits (`ports.rs`), Offline-Gazetteer (`gazetteer.rs`), Offline-Ländertabelle (`countryflag.rs`) sowie ONNX-Inferenz über `rten` (`vision/`). |
| **`src/model/`** | Unabhängiges Datenmodell: `Document`, `PhotoRecord` (`SCHEMA_VERSION = 1`), `Settings`, `StageId`, `Status`, `Warning`, `Fingerprint`, `ImageFormat` und Bereinigung (`cleanup.rs`). |
| **`tools/geodata-import`** | Eigenes Workspace-Crate zur reproduzierbaren Erzeugung von `data/places.bin` und `data/countries.tsv` aus GeoNames- und Unicode-CLDR-Quellen. |

## Ebene 2 — Feste Pipeline-Reihenfolge (`src/pipeline/order.rs`) {#_level_2}

Die Reihenfolge der 12 Stufen ist im Code fest vorgegeben (`STAGE_ORDER`) und durch keine Option änderbar:

| # | Stufe (`StageId`) | Modul | Aufgabe |
| :---: | :--- | :--- | :--- |
| 1 | `metadata` | `stages/metadata.rs` | Liest EXIF, IPTC (JPEG) und XMP (JPEG, PNG, WebP, HEIC/HEIF, AVIF); bereinigt Pfade/Seriennummern/Koordinaten; übernimmt Copyright & Beschreibung. |
| 2 | `image-convert` | `stages/image_convert.rs` | Erkennt Format per Magic-Bytes, prüft Grenzen, dekodiert (JPEG/PNG/TIFF/BMP/WebP, `heic-rs`, `oxideav-avif`), dreht aufrecht und konvertiert ICC → sRGB (`moxcms`). |
| 3 | `reversegeo` | `stages/reversegeo.rs` | Bestimmt Ort zuerst aus `places.bin` (≤ 25 km), sonst aus vorherigem JSON oder über `PlaceService` (Nominatim / `geocode.xyz`). |
| 4 | `countryflag` | `stages/countryflag.rs` | Ergänzt Land, Flaggen-Emoji, Kontinent, Weltregion, `cca3`, Hauptstadt, Währung und Sprachen offline aus `data/countries.tsv`. |
| 5 | `ai-tagging` | `stages/ai_tagging.rs` | Berechnet bis zu `max_tags` Schlagwörter per CLIP-FP16 (`rten`); anschließend optional VLM-Bildbeschreibung in der Pipeline, falls Metadaten-Beschreibung fehlt. |
| 6 | `duplicate` | `stages/duplicate.rs` | Berechnet SHA-256 (`identical`) und Wahrnehmungs-Hash (`similar`) für den anschließenden Lauf-weiten Vergleich. |
| 7 | `timeline` | `stages/timeline.rs` | Bestimmt Aufnahmezeit und Zeitzone (EXIF/XMP-Offset → `--timezone` → optionaler `TimezoneService` → `unknown`) mit historischem UTC-Versatz via `jiff`. |
| 8 | `weather-enrich` | `stages/weather_enrich.rs` | Ruft bei `--weather` / `[weather].enabled` das historische Stundenwetter über `WeatherService` (Open-Meteo) ab. |
| 9 | `ocr-text` | `stages/ocr_text.rs` | Erkennt Textzeilen lokal per PP-OCRv5 (`rten`), klassifiziert mögliche Kennzeichen und hält Kennzeichentexte aus dem JSON fern. |
| 10 | `face-detection` | `stages/face_detection.rs` | Erkennt Gesichtsregionen lokal per YuNet (`rten`) und speichert nur die Anzahl im JSON. |
| 11 | `privacy-redact` | `stages/privacy_redact.rs` | Schwärzt Gesichter und Kennzeichen (`blur`, `pixelate` oder `blackout`) auf dem Anzeigebild; bei Fehler entsteht kein Anzeigebild. |
| 12 | `thumbnail` | `stages/thumbnail.rs` | Erzeugt metadatenfreie AVIF- (`ravif`) oder JPEG-Thumbnails in den gewählten Größen aus dem geschwärzten Anzeigebild. |

# Laufzeitsicht {#section-runtime-view}

![Runtime Pipeline Flow](architecture/02-pipeline-flow.svg)

- **Inkrementeller Einstieg & Budgets:** Vor dem Dekodieren prüft `pipeline::run` optional `--skip-existing` (`mtime` und Ziel-Thumbnails) und reserviert Datei- (`512 MiB`) sowie Pixel-Budgets (`150 MP`), sodass parallele Worker sich nie gegenseitig blockieren oder den RAM sprengen.
- **Feste Stufenreihenfolge (`STAGE_ORDER`):** Jedes Foto durchläuft exakt die Stufen 1–12; `ocr-text`, `face-detection` und `ai-tagging` teilen sich maximal `4` parallele `ModelSlots`.
- **Verbindliches Datenschutz-Gate:** `privacy-redact` läuft immer nach `ocr-text` und `face-detection` und vor `thumbnail`; schlägt die Erkennung fehl, entstehen keine Thumbnails (kein Rückfall auf das Original).
- **Atomarer Commit & `--dry-run`:** Bei `--dry-run` endet der Ablauf nach Analyse und JSON-Serialisierungsprüfung ohne Schreibzugriffe; ansonsten erfolgen optionales verlustfreies Writeback, atomares Schreiben nach `web/`, Speichern von `cache.json` und der laufweite Duplikatabgleich.

# Verteilungssicht {#section-deployment-view}

## Infrastruktur Ebene 1 {#_infrastructure_level_1}

`flagged_thumbs` läuft lokal als einzelnes natives Binary auf macOS (Apple Silicon) und Linux (x86_64) ohne Hintergrunddienste, Datenbank oder Laufzeitumgebung.

![Deployment View](architecture/03-deployment.svg)

- **Single Binary auf dem Arbeitsplatzrechner:** Sämtliche Bildcodecs, Offline-Geodaten (`places.bin`, `countries.tsv`, `jiff`-TZDB) und Erkennungsmodelle (YuNet, PP-OCRv5) sind im Binary gebündelt; nur das optionale CLIP-FP16-Modell (~176 MB, SHA-256-geprüft) liegt extern.
- **Lokale vs. externe Dienste:** Ein optionaler VLM-Server (oMLX unter macOS, Ollama unter Linux) läuft typischerweise lokal auf Loopback; externe HTTPS-Dienste (`rustls` + `ring`) sind einzeln konfigurierbar und mit `--offline` global abschaltbar.
- **Reproduzierbare CI- & Release-Strecke:** Pull Requests durchlaufen `rust.yml`, `sdd.yml` und `security.yml`; Git-Tags `v*` bauen über `release.yml` und `release-sbom.yml` signierte/prüfsummengesicherte Archive und SBOMs.

## Infrastruktur Ebene 2 — Build & Release {#_infrastructure_level_2}

- **CI-Prüfungen (`.github/workflows/rust.yml`, `sdd.yml`, `security.yml`):** Format, Clippy, vollständige Workspace-Tests (inkl. CLIP-FP16-Tagging-Tests) auf `ubuntu-latest` und `macos-latest`, SDD-Gates (`pre-merge`, `pre-release`) sowie Trivy, OSV-Scanner, `cargo-audit` und `cargo-deny`.
- **Release-Artefakte (`.github/workflows/release.yml`, `release-sbom.yml`):** Bei Tags `v*` entstehen plattformspezifische `.tar.gz`-Archive (`macos-arm64`, `linux-x86_64`) samt `SHA256SUMS.txt` sowie CycloneDX- und SPDX-SBOMs als GitHub-Release-Assets.

# Querschnittliche Konzepte {#section-concepts}

![Security & Privacy Trust Boundaries](architecture/04-security-boundaries.svg)

- **Nicht vertrauenswürdige Eingaben & Ressourcen-Schutz:** Alle Bilddateien, Container-Boxen (JPEG, PNG, WebP, ISOBMFF) und HTTP-Antworten werden als feindlich behandelt (`unsafe_code = "forbid"`, keine `.unwrap()`/`.expect()`/`panic!`, `catch_unwind` pro Foto, strikte Größen-/Pixel-/Tiefenlimits und durchgängige Symlink-Abweisung).
- **Datenschutz & Bereinigung (`src/model/cleanup.rs`):** Entfernt absolute Dateipfade, Kamera-/Objektiv-Seriennummern, erkannte Kennzeichentexte und übergenaue Koordinaten vor dem Schreiben nach `web/*.json`. Zugangsdaten/API-Keys werden niemals in JSON, Cache oder Warnungen übernommen.
- **Speicher-, Pixel- & Datei-Limits:** Eingabedateien ≤ `512 MiB`, Pixel-Budget `150 MP`, XMP ≤ `4 MiB` / Tiefe `64`, Metadaten-Tags ≤ `2000`, HTTP-Antworten ≤ `1 MiB`, `cache.json` ≤ `16 MiB` / `50 000` Einträge je Tabelle.
- **Fehlerbehandlung:** Nicht-fatale Probleme einzelner Stufen (z. B. fehlendes GPS, Netz-Timeout, ungültiges XMP) erzeugen strukturierte `Warning`-Einträge im JSON statt Abbruch; fehlerhafte Fotos räumen eigene Teilausgaben auf und lassen den Ordnerlauf weiterlaufen (`Exit-Code 1`).
- **Metadaten-Writeback (`src/pipeline/writeback.rs`):** Namespace-genaues XMP-Merging (`(namespace_uri, local_name)`), optionales `overwrite`, append-only EXIF-Copyright-Updater (`0x8298`), IPTC-UTF-8-Envelope (`1:90`) für JPEG sowie bytegleicher Erhalt komprimierter Bilddaten in allen fünf unterstützten Formaten.

Vollständiger Diagramm-Index und Render-Anleitung: [`docs/architecture/README.md`](architecture/README.md).

# Architekturentscheidungen {#section-design-decisions}

Alle 21 Architekturentscheidungen liegen akzeptiert unter `docs/adr/` und sind in `.sdd/adr-lock.json` fixiert:

| ADR | Entscheidung |
| :--- | :--- |
| [ADR 0001](adr/0001-image-codecs.md) | Reine Rust-Bildcodecs (`image`, `heic-rs`, `oxideav-avif`, `ravif`, `moxcms`) mit `panic = "unwind"`. |
| [ADR 0002](adr/0002-offline-geodata.md) | Eingebettete Offline-Geodaten aus GeoNames (`places.bin`) und Unicode CLDR (`countries.tsv`). |
| [ADR 0003](adr/0003-geocoding-service.md) | Nominatim-HTTPS-Fallback über `ureq` + `rustls` (`ring`, `rustls-platform-verifier`) mit Rate-Limit. |
| [ADR 0004](adr/0004-core-dependencies.md) | Kernabhängigkeiten (`clap`, `serde`, `serde_json`, `kamadak-exif`, `quick-xml`, `tempfile`, `anyhow`, `thiserror`). |
| [ADR 0005](adr/0005-time-zone-crate.md) | `jiff` mit eingebetteter IANA-Zeitzonendatenbank für reproduzierbare historische UTC-Versätze. |
| [ADR 0006](adr/0006-inference-runtime.md) | Reine Rust-ONNX-Laufzeit `rten` / `rten-tensor` für alle lokalen Erkennungsmodelle. |
| [ADR 0007](adr/0007-detection-models.md) | Eingebettete Erkennungsmodelle YuNet (Gesichter) und PP-OCRv5 mobile (Text/Kennzeichen) mit SHA-256-Prüfung. |
| [ADR 0008](adr/0008-tagging-model.md) | OpenAI CLIP ViT-B/32 Begriffsvektoren eingebettet, Bildmodell extern per `tools/fetch-tag-model.sh`. |
| [ADR 0009](adr/0009-weather-service.md) | Open-Meteo-Archivdienst als Opt-in (`--weather`) für nicht kommerzielle Nutzung (2 Nachkommastellen). |
| [ADR 0010](adr/0010-sha256-crate.md) | `sha2` für Modellprüfung und Duplikaterkennung (`identical`). |
| [ADR 0011](adr/0011-config-and-state-storage.md) | `toml` 1.2 für Konfigurationsdateien und persistente JSON-Zustandsdatei (`cache.json`) außerhalb von `web/`. |
| [ADR 0012](adr/0012-geocoding-and-timezone-services.md) | Konfigurierbares Nominatim (`query_decimals = 4`, `user_agent`, `user`) und optionaler HTTPS-Zeitzonendienst (GeoNames). |
| [ADR 0013](adr/0013-pipeline-stage-configuration.md) | Konfigurierbare Modellpfade (`[models]`), `[ai_tagging]`, `[weather]` und Schwärzungsstile (`[privacy_redact]`). |
| [ADR 0014](adr/0014-original-metadata-writeback.md) | Opt-in verlustfreies, atomares Metadaten-Writeback in reinem Rust (initial JPEG, PNG, WebP). |
| [ADR 0015](adr/0015-local-vlm-photo-description.md) | Opt-in Bildbeschreibung per lokalem VLM (oMLX unter macOS, Ollama sonst; Loopback-HTTP-Ausnahme). |
| [ADR 0016](adr/0016-clip-fp16-model.md) | Umstellung des CLIP-Bildmodells auf FP16 (sättigungsfrei auf x86_64 ohne AVX-512 VNNI). |
| [ADR 0017](adr/0017-metadata-writeback-extensions.md) | Copyright (EXIF/IPTC/XMP), `AddressEnglish`/`AddressLocal`, namespace-genaues XMP-Merging, Wetter-Writeback (`Xmp.weather.*`) und `dc:description`-Fix. |
| [ADR 0018](adr/0018-country-details-offline.md) | Erweiterung von `data/countries.tsv` um `cca3`, `capital`, `currency_code`, `languages` aus GeoNames `countryInfo.txt` (offline). |
| [ADR 0019](adr/0019-heif-xmp-writeback.md) | Reines Rust-ISOBMFF-XMP-Lesen und verlustfreies Writeback (XMP + EXIF Copyright) für HEIF/HEIC. |
| [ADR 0020](adr/0020-avif-weather-cache-cli-ux.md) | AVIF-ISOBMFF-Writeback, persistenter Open-Meteo-Cache/Tageszähler und CLI-Optionen `--dry-run`, `--skip-existing`, `--progress`. |
| [ADR 0021](adr/0021-geocode-xyz-and-local-places.md) | Optionaler HTTPS-Dienst `geocode.xyz` (`moreinfo=1`: Adresse + Zeitzone) und lokale Ortsnamen bei Nominatim (`fetch_local_names`). |

# Qualitätsanforderungen {#section-quality-scenarios}

## Übersicht der Qualitätsanforderungen {#_quality_requirements_overview}

Neben den fünf Hauptzielen aus Abschnitt 1 gelten strikte Anforderungen an Ausfallsicherheit bei feindlichen Bilddateien, Rückwärtskompatibilität von `schema_version = 1` und `cache.json` sowie reproduzierbare Sicherheits- und Lizenzprüfungen in CI.

## Qualitätsszenarien {#_quality_scenarios}

| Ziel | Szenario | Erwartete Reaktion |
| :--- | :--- | :--- |
| **Datenschutz** | Gesichts- oder Kennzeichenerkennung scheitert an einem Foto ohne `--no-redact`. | Kein Thumbnail wird erzeugt (`redaction.status = "unavailable"`), kein Rückfall auf das Original, Hinweis auf `stderr`. |
| **Datenschutz** | Foto enthält Seriennummern, absolute Pfade oder exakte GPS-Koordinaten in EXIF/XMP; API-Keys sind gesetzt. | Bereinigte `web/*.json` enthält keine Seriennummern, Pfade, Keys oder Koordinaten genauer als `--gps-decimals`. |
| **Originalintegrität** | `--write-original` läuft auf JPEG, PNG, WebP, HEIC oder AVIF (auch bei beschädigtem Container oder Symlink). | Unterstützte gültige Dateien behalten bitgleiche Bilddaten und Dateirechte (atomar geschrieben); Symlinks und kaputte Dateien bleiben bytegleich mit Warnung. |
| **Trockenlauf** | `--dry-run --write-original` auf einen Ordner ohne bestehendes `web/`. | Weder `web/` noch `cache.json` noch Originale werden angelegt oder verändert; geplante Aktionen stehen auf `stderr`. |
| **Robustheit** | Gemischter Ordner mit einem abgeschnittenen oder defekten Bild und gültigen Fotos. | Gültige Fotos werden vollständig verarbeitet, defekte Dateien räumen Teilausgaben auf und der Lauf endet mit `Exit-Code 1`. |
| **Rate-Limits** | Mehrere aufeinanderfolgende Läufe am selben UTC-Tag gegen Nominatim, Open-Meteo, GeoNames oder `geocode.xyz`. | Persistenter Cache vermeidet Doppelabfragen; Tageszähler in `cache.json` stoppt bei Erreichen von `daily_limit` ohne Überschreitung. |

# Risiken und technische Schulden {#section-technical-risks}

| Priorität | Risiko / Technische Schuld | Bewertung & Gegenmaßnahme |
| :---: | :--- | :--- |
| 1 | **Grenzen der Erkennungsmodelle** | YuNet und PP-OCRv5 übersehen z. B. Gesichter im Profil oder stark gekippte Kennzeichen und liefern gelegentlich Falsch-Positive. Die README warnt ausdrücklich; Bilder müssen vor Veröffentlichung gesichtet werden. |
| 2 | **Parallele Prozesse auf gemeinsamer `cache.json`** | Bewusst keine Datenbank/Sperrdatei (ADR 0011): atomares Umbenennen verhindert Korruption, bei parallelen Prozessen gewinnt der letzte Schreibvorgang. |
| 3 | **Ungepflegtes Writeback für TIFF/BMP und komprimierte ISOBMFF-XMP-Items** | Bewusst als Nicht-Ziel abgegrenzt; werden konservativ mit nicht-fataler Warnung (`writeback_unsupported_format` / `writeback_malformed`) unverändert belassen. |
| 4 | **`--skip-existing` prüft Zeitstempel und Zieldateien** | Geänderte Metadaten-Optionen (z. B. neues `--copyright` oder nachträglich aktiviertes `--weather`) werden über `mtime` allein nicht erkannt und erfordern einen Lauf ohne `--skip-existing`. |
| 5 | **Externe Abhängigkeiten der Online-Dienste** | Änderungen an APIs oder Nutzungsbedingungen von Nominatim, GeoNames, Open-Meteo oder `geocode.xyz` können Ausfälle verursachen; alle Online-Aufrufe sind nicht-fatal und mit `--offline` abschaltbar. |

# Glossar {#section-glossary}

| Begriff | Definition |
| :--- | :--- |
| **ISOBMFF** | ISO Base Media File Format (Container für HEIF/HEIC und AVIF mit `ftyp`-, `meta`-, `iinf`-, `iref`-, `iloc`- und `mdat`-Boxen). |
| **Gazetteer (`places.bin`)** | Ins Binary eingebettete kompakte GeoNames-Ortsdatenbank für Offline-Reverse-Geocoding im Radius von 25 km (ADR 0002). |
| **Schwärzung (`privacy-redact`)** | Unkenntlichmachen erkannter Gesichter und Kennzeichen auf dem Anzeigebild per `blur`, `pixelate` oder `blackout` vor der Thumbnail-Erzeugung. |
| **ServiceStateStore (`cache.json`)** | Persistente, atomar geschriebene JSON-Zustandsdatei außerhalb von `web/` für Online-Caches und UTC-Tageszähler (ADR 0011). |
| **Writeback (`--write-original`)** | Opt-in verlustfreies, atomares Zurückschreiben ermittelter Metadaten (EXIF, IPTC, XMP) in unterstützte Originaldateien ohne Bild-Rekodierung (ADR 0014–0020). |
| **VLM** | Vision-Language-Model (lokal über oMLX oder Ollama), das optional fehlende Bildbeschreibungen erzeugt (ADR 0015). |
