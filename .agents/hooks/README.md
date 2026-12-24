# Hooks (`.agents/hooks/`)

Dieses Verzeichnis nimmt optionale, ausführbare workspace-lokale Hook-Skripte auf
(z. B. Pre-/Post-Tool-Checks ohne externe Netzwerkzugriffe).

- **Agy:** Ein optionales Hook-Manifest liegt bei Bedarf direkt unter `.agents/hooks.json`
  und verweist auf ausführbare Skripte in `.agents/hooks/`.
- **OpenCode:** Edit-Hooks laufen als native Plugins unter `.opencode/plugins/`
  (kanonische Kopien liegen in `.agents/plugins/opencode/`).
- **Guardrails:** Hooks arbeiten offline, fail-open für Editor-Komfort oder klar dokumentiert
  als Pflicht-Gate und speichern niemals Secrets oder personenbezogene Echtdaten.
