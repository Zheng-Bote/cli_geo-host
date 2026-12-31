# Architecture Diagrams — `flagged_thumbs` (`cli_geo-host`)

Index der codebasierten Architekturdiagramme (D2 mit TALA-Layout sowie Structurizr C4 System Context) als Bebilderung von [`docs/arc42.md`](../arc42.md). Sämtliche Diagramme sind durchgängig auf Englisch beschriftet, offline-fähig (keine externen URLs/Fonts) und direkt aus dem verifizierten Codebestand abgeleitet.

- **Stand:** 2026-12-31 (`v0.1.0`, Commit `932db4b`)
- **Architekturdokumentation:** [`docs/arc42.md`](../arc42.md)
- **Hero-Steckbrief für die Haupt-README:** [`docs/diagrams/architecture.svg`](../diagrams/architecture.svg)

## Diagrammübersicht

| Nr. | Diagramm | Fokus | arc42-Abschnitt | SVG |
| :---: | :--- | :--- | :--- | :--- |
| `00` | System Context (D2) | Nutzer, lokale Dateien, `web/`, `cache.json`, optionale HTTPS-Dienste und lokales VLM | [§3 Kontextabgrenzung](../arc42.md#section-context-and-scope) | [`00-system-context.svg`](00-system-context.svg) |
| `00` | System Context (C4 / Structurizr) | Standardisierte C4-Kontextsicht konsistent zu `00-system-context` inkl. Legende | [§3 Kontextabgrenzung](../arc42.md#section-context-and-scope) | [`SystemContext.svg`](structurizr/SystemContext.svg) · [`Legende`](structurizr/SystemContext-key.svg) |
| `01` | Building Blocks | 4-Schichten-Architektur (`CLI` → `Pipeline` → `12 Stufen` → `Datenmodell`), Port-Traits & `tools/geodata-import` | [§5 Bausteinsicht](../arc42.md#section-building-block-view) | [`01-building-blocks.svg`](01-building-blocks.svg) |
| `02` | Runtime Pipeline Flow | Feste 12-Stufen-Reihenfolge (`STAGE_ORDER`), Budgets/Slots, atomare Ausgaben & Opt-in-Writeback | [§6 Laufzeitsicht](../arc42.md#section-runtime-view) | [`02-pipeline-flow.svg`](02-pipeline-flow.svg) |
| `03` | Deployment View | Lokales Single-Binary (macOS ARM64 / Linux x86_64), externes CLIP-FP16-Modell, Loopback-VLM, CI/Release | [§7 Verteilungssicht](../arc42.md#section-deployment-view) | [`03-deployment.svg`](03-deployment.svg) |
| `04` | Security & Trust Boundaries | Nicht vertrauenswürdige Eingaben, Ressourcen-/Symlink-Schutz, Privacy-Sanitizer, Redaction-Gate, Egress-Minimierung | [§8 Querschnittliche Konzepte](../arc42.md#section-concepts) | [`04-security-boundaries.svg`](04-security-boundaries.svg) |

## Analysierte Quellen

- **Verfassung & ADRs:** [`constitution.md`](../../constitution.md), [`docs/adr/0001-image-codecs.md`](../adr/0001-image-codecs.md) bis [`docs/adr/0021-geocode-xyz-and-local-places.md`](../adr/0021-geocode-xyz-and-local-places.md)
- **Manifest & CI/Release:** [`Cargo.toml`](../../Cargo.toml), [`.github/workflows/rust.yml`](../../.github/workflows/rust.yml), [`sdd.yml`](../../.github/workflows/sdd.yml), [`security.yml`](../../.github/workflows/security.yml), [`release.yml`](../../.github/workflows/release.yml), [`release-sbom.yml`](../../.github/workflows/release-sbom.yml)
- **CLI & Konfiguration:** `src/main.rs`, `src/cli.rs`, `src/config.rs`, [`flagged_thumbs.toml.example`](../../flagged_thumbs.toml.example)
- **Pipeline & Clients:** `src/pipeline/order.rs` (`STAGE_ORDER`), `src/pipeline/run.rs`, `src/pipeline/state.rs` (`ServiceStateStore`), `src/pipeline/writeback.rs`, `src/pipeline/geocoder.rs`, `src/pipeline/geocode_xyz.rs`, `src/pipeline/timezone.rs`, `src/pipeline/weather.rs`, `src/pipeline/description.rs`
- **Stufen & Datenmodell:** `src/stages/ports.rs`, `src/stages/*.rs`, `src/model/document.rs`, `src/model/record.rs` (`SCHEMA_VERSION`), `src/model/cleanup.rs`, `src/model/settings.rs`

## Rendering

Voraussetzungen: [`d2`](https://d2lang.com/) (mit eingebautem `tala`-Layout, getestet mit `v0.12.0`) und [`structurizr`](https://docs.structurizr.com/) CLI (getestet mit `2026.10.26`).

```sh
# Alle D2-Diagramme und den Structurizr-C4-Systemkontext neu erzeugen
docs/architecture/render.sh

# Nur Structurizr C4 validieren und exportieren
docs/architecture/structurizr/render.sh
```
