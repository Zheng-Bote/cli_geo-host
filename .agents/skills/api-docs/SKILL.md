---
name: api-docs
description: Erstellt und pflegt API-Dokumentation und OpenAPI-Spezifikationen (3.1/3.2): Design-first vs. Code-first, Komponenten/$ref, Beispiele und Fehlerfälle, Security-Schemes, Versionierung, Linting mit Spectral/Redocly, Breaking-Change-Prüfung mit oasdiff und Doku-Generierung. Verwenden bei REST-/HTTP-API-Referenz, OpenAPI-YAML, SDK-/Beispiel-Doku oder API-Doku-Reviews.
when_to_use: Verwenden bei REST-/HTTP-API-Referenz, OpenAPI-YAML (3.1/3.2), Spectral/Redocly-Linting, oasdiff-Breaking-Changes oder API-Beispiel-Doku.
argument-hint: "<openapi-pfad>"
arguments:
  - spec_path
license: SEE LICENSE IN ../NOTICE.md
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.1.0"
  author: "agent-kit"
  category: "documentation-d4"
---

# API-Dokumentation & OpenAPI-Spezifikation

Erzeugt valide, lint-saubere und entwicklungsfähige API-Spezifikationen sowie eine
dazu passende Referenz. Die Spezifikation ist die einzige Quelle für Endpunkte, Typen,
Beispiele und Fehlerfälle.

## Wann verwenden

- Neue `openapi.yaml` schreiben oder eine bestehende bereinigen/migrieren.
- Von OpenAPI 3.0 auf 3.1 umstellen (`nullable`, `examples`, `exclusiveMinimum`).
- Authentifizierung, Pagination, Fehler-Schemas oder Webhooks ergänzen.
- Spectral/Redocly-Linting und Breaking-Change-Checks in CI einrichten.
- Typisierte Clients, Server-Stubs oder Referenzdoku aus der Spezifikation erzeugen.
- API-Doku gegen tatsächliches Endpunktverhalten prüfen.

## Voraussetzungen/Inputs

- Verifizierte API-Routen, Handler/Typen oder design-first geplante Verträge.
- Zielgruppe (public/partner/intern), Versionierungsstrategie, Auth-Mechanismus.
- Vorhandene OpenAPI-Datei, Linter-Konfiguration (`.spectral.yaml`/`redocly.yaml`)
  und CI-Gates; `.doc-gate.json` mit `openapi_paths`/`optional_tools`.
- Werkzeuge auf `PATH`: `redocly` oder `spectral`, optional `oasdiff`. Fehlen sie,
  werden Checks als `SKIP` behandelt; nichts ungefragt installieren.

## Workflow

1. **Ansatz wählen:** Design-first bei öffentlichen/Partner-APIs und mehreren Teams;
   Code-first bei internen APIs mit typisierten Frameworks (z. B. FastAPI/NestJS/
   Springdoc/zod-openapi). In beiden Fällen die Spezifikation im Repo committen.
2. **Version wählen:** Standard `openapi: 3.1.2` (JSON-Schema-2020-12-Ausrichtung);
   3.2 nur einsetzen, wenn Generator/Linter/Docs-Renderer es nachweislich unterstützen.
   `info.version` ist die API-Dokumentversion, nicht die OpenAPI-Version.
3. **Struktur anlegen:** `servers`, Tags, Pfade mit Parametern, `components/schemas`,
   wiederverwendbare `parameters`, `responses`, `examples` und `securitySchemes`.
   Ein `components/schemas`-Eintrag pro Domänentyp; Request/Response trennen, wenn sie
   sich unterscheiden; jede Operation hat eine stabile `operationId`.
4. **Beispiele und Fehlerfälle:** für jede Operation mindestens ein realistisches
   Request-/Response-Beispiel, Fehlerantworten (4xx/5xx, z. B. RFC 9457 Problem
   Details), Rate-Limit-Header und Pagination dokumentieren. Beispiele gegen echte
   Ausgabe/Tests prüfen.
5. **Validieren:** `doc-gate` nutzt vorhandene `redocly lint`/`spectral lint`; alternativ
   direkt ausführen. Breaking Changes gegen Basis-Ref mit `oasdiff breaking` prüfen,
   sofern installiert; Ergebnis als `SKIP` ausweisen, wenn ein Tool fehlt.
6. **Referenz generieren/pflegen:** Redoc, Swagger UI, Stoplight Elements oder
   statische Generatoren aus der Spezifikation ableiten; handgeschriebene Referenz nur
   für das, was die Spezifikation nicht ausdrückt. Doku-Version an API-Version koppeln.
7. **Drift prüfen:** Spezifikation, Handler-Tests und generierte Clients/Referenz
   gegeneinander abgleichen; Abweichungen als offene Punkte melden.

## Guardrails

- Keine erfundenen Endpunkte, Statuscodes oder Beispiele; Code/Design-Verträge sind die
  Faktenquelle.
- Keine Breaking Changes stillschweigend einführen; Versionierung/Betrieb muss
  entscheiden.
- Keine Secrets/Tokens in Beispielen oder `servers`-URLs; Platzhalter verwenden.
- Keine externen Tools ungefragt installieren oder Netzwerkaufrufe erzwingen; fehlende
  optionale Tools bleiben `SKIP`.
- Keine Änderung von Produktions-Handlern ohne separaten Code-Auftrag.

## Verifikation

- `doc-gate` über die geänderte Spezifikation/Doku; `openapi`-Check muss `PASS` oder
  dokumentiertes `SKIP` (Tool fehlt) liefern.
- OpenAPI-Lint (`redocly`/`spectral`) ohne Fehler; Breaking-Change-Prüfung mit
  `oasdiff` (oder `SKIP` mit Grund).
- Beispiele und Fehlerantworten vorhanden; `$ref`s auflösbar; keine Duplikate in
  Komponenten.
- Relative Links/Pfade in begleitender API-Doku über `doc-gate` geprüft.

## Abschlussbericht

1. Geänderte Spezifikations-/Doku-Dateien und gewählter Ansatz (Design-/Code-first).
2. OpenAPI-Version, API-Version, Abdeckung (Endpunkte, Beispiele, Fehlerfälle).
3. Ausgeführte Checks inkl. Tool-Version/`SKIP`-Grund.
4. Breaking Changes/offene Entscheidungen an Auftraggeber/Mensch.
5. Finaler `git status --short`.

## Nachbar-Skills

- `docs-information-architecture` für Referenz-Seitenstruktur/Navigation
- `technical-writing` für erklärende API-Texte/Tutorials
- `docs-review` für Doku-Review
