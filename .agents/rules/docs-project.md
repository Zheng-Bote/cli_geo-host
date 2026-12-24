# Dokumentationsprojekt: <Projekt>

Ergänzt den workspace-lokalen Router-Skill `documentation` (`.agents/skills/documentation/SKILL.md`,
Disziplinen D1–D7) und die Fach-Skills unter `.agents/skills/`.
Projektregeln (`AGENTS.md`, `constitution.md`) haben Vorrang.

## Doku-Konventionen

- **Sprache:** <z. B. Deutsch>
- **Diagrammsprache:** Grundsätzlich immer Englisch (D2, Structurizr C4, README-SVGs)
- **Doku-Ordner:** <z. B. `docs/`, `docs/arc42.md`>
- **README/Hero-SVG:** `README.md` verweist auf `docs/diagrams/architecture.svg`
- **Changelog:** `CHANGELOG.md` (Keep a Changelog)
- **ADR/Tech Spec/PRD:** `docs/adr/`, `docs/design/`, `docs/prd/`

## Docs-Site / Informationsarchitektur

- **Generator:** <keiner / Starlight / Docusaurus / VitePress / MkDocs Material>
- **Vier Diátaxis-Bereiche:** `docs/tutorials/`, `docs/how-to/`, `docs/reference/`, `docs/explanation/` (falls genutzt)
- **Navigation/Versionierung/Suche:** <Pfade/Konfiguration>
- **Pflicht-Frontmatter:** <z. B. `type` für Seiten unter `docs/`; in `.doc-gate.json` unter `required_frontmatter` hinterlegen>

## API-Dokumentation

- **OpenAPI-Spezifikation:** <z. B. `openapi.yaml` oder `docs/openapi/api.yaml`>
- **Ansatz:** <design-first / code-first>
- **Tools:** <redocly / spectral / oasdiff, falls installiert; sonst `SKIP`>
- **Referenz-Ausgabe:** <z. B. `docs/reference/api/`>

## Doku-Checks

- Lokales Gate: `doc-gate --dir . --files <geänderte-dateien>` bzw. `doc-gate --dir . --all`
- Konfiguration: `.doc-gate.json` (Links, SVG-Geometrie, Pflichtfelder, OpenAPI)
- Optional: Prosa-/Rechtschreibprüfung (`vale`), Link-Checker (`lychee`), Site-Build
- In sdd-Projekten zusätzlich: `sdd lint` / `sdd gate pre-merge`

## Compliance- und Betriebsdokumentation

- **Disziplinen aktiv:** <D5 GDPR / D6 IT-Betriebshandbuch / keine>
- **Ziel-Dateien:** <Pfade>
- **Vorlagen:** `.agents/skills/compliance-docs/` und `.agents/skills/operations-docs/` mit `templates/` und `prompts/`
- **Freigabeperson(en):** <Name/Rolle>
- **Klassifizierung:** <intern / vertraulich / öffentlich>
- **Vertraulichkeit:** keine Secrets, Zugangsdaten oder personenbezogenen Echtdaten;
  Ergebnisse bleiben Entwurf bis zur menschlichen Freigabe.
