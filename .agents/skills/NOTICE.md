# NOTICE — Herkunft und Lizenzen der workspace-lokalen Skills

Diese Datei dokumentiert die Herkunft der 15 kuratierten, agenten-neutralen Skills unter
`.agents/skills/`. Alle übernommenen Inhalte sind selbstständig nutzbar und hängen zur
Laufzeit nicht von einer externen Materialsammlung ab.

| Skill | Quelle | Lizenzstatus | Übernahme |
| :--- | :--- | :--- | :--- |
| `documentation` | agent-kit (Eigenentwicklung) | Projektintern | Neu erstellt, agenten-neutral |
| `project-docs` | agent-kit (bestehend) | Projektintern | Bestehend, agenten-neutral |
| `architecture-diagrams` | agent-kit (bestehend), distilled from MIT-licensed diagram-design | Projektintern / MIT-Hinweis in Referenz | Bestehend, englische Diagrammsprache |
| `project-diagrams` | `diagram-design` (`type-gantt.md`, `type-swimlane.md`, Copyright 2025 Cathryn Lavery) | MIT | Destilliert für Offline-SVGs via `bin/diagram-gen` |
| `docs-information-architecture` | Konzepte aus `diataxis-docs` (MIT), `docs-site` (MIT), `docs-for-ai` (MIT) | MIT (Quellen) | Eigenständige deutsche Kurzanleitung inkl. Docs-für-AI |
| `technical-writing` | Ideen aus `technical-writing` | Lizenzfeld fehlte – interne Nutzung | Eigenständig neu formuliert, keine wörtliche Übernahme |
| `technical-writing/references/developer-blog-posts.md` | Ideen aus `developer-blog-posts` (MIT) | MIT | Eigenständige deutsche Kurzanleitung, neu formuliert |
| `api-docs` | Ideen aus `api-docs` (Lizenzfeld fehlte) und `openapi-spec` (MIT) | Teilweise unklar/MIT – interne Nutzung | Eigenständig neu formuliert, keine wörtliche Übernahme |
| `compliance-docs` | Vorlagen/Prompt aus der Compliance-Sammlung (`GDPR_Internal_Compliance_Audit_Report_Template.md`, `gdpr_prompt_template.md`) | Nicht angegeben – interne Nutzung | Deutschsprachig bereinigt; keine externe Weitergabe ohne vorherige Lizenzklärung |
| `operations-docs` | Vorlage/Prompt aus `IT-Betriebshandbuch/` | Nicht angegeben – interne Nutzung | Deutschsprachig bereinigt; keine externe Weitergabe ohne vorherige Lizenzklärung |
| `docs-review` | agent-kit (Eigenentwicklung) auf Basis bestehender Review-Regeln | Projektintern | Neu erstellt, agenten-neutral |
| `code-review` | agent-kit (Eigenentwicklung) | Projektintern | Als agenten-neutraler Read-only-Skill unter `.agents/skills/` |
| `spec-driven-development` | `spec-driven-development` (MIT) | MIT | Aus globalem Profil portabel integriert |
| `find-docs` | Context7 CLI (`ctx7`) Skill & Rule | Projektintern / Upstream-CLI-Nutzung | Aus globalem Profil portabel integriert |
| `md-vault` | `md-mcp` Vault-Skill & `vault-researcher` | Projektintern | Aus globalem Profil portabel integriert (ohne lokale Pfade) |
| `deja-history` | `deja` Past-Session-Memory (MCP-Skill) | Projektintern / Upstream-CLI-Nutzung | Aus globalem Profil portabel integriert |
| `deja-search` | `deja` Past-Session-Memory (CLI-Skill) | Projektintern / Upstream-CLI-Nutzung | Aus globalem Profil portabel integriert |

## Nutzungsentscheidung (abgeschlossen)

- Für Quellen ohne Lizenzfeld wurde nur eigenständig formulierter Inhalt übernommen, keine
  wörtliche Übernahme.
- Compliance- und Betriebshandbuch-Templates sowie sonstige Quellen ohne Lizenzangabe
  sind **ausschließlich für die interne Nutzung in agent-kit** freigegeben. Eine externe
  Weitergabe oder Veröffentlichung ist ohne vorherige Lizenzklärung nicht freigegeben.
- Die ausführlichen Originaldateien verbleiben in der ignorierten Materialsammlung und
  sind nicht Teil der Laufzeit-Skills.
- Menschliche Entscheidung (2026-12-17): Follow-up Lizenzstatus damit abgeschlossen.
