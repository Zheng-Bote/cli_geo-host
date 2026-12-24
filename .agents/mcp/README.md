# MCP-Profile & Server-Vorlagen (`.agents/mcp/`)

Dieses Verzeichnis enthält portable, secret-freie MCP- und `wasmcp`-Profile.
Maschinenspezifische Pfade, API-Keys und `.env`-Dateien werden **niemals** ins Repository
committet, sondern lokal per Umgebungsvariable oder lokaler Runtime-Konfiguration ergänzt.

## Enthaltene Profile

- [`agy-omlx.toml`](agy-omlx.toml): Scoped `wasmcp`-Profil für lokale oMLX-Inferenz-Tools
  (`omlx_chat`, `omlx_embed`, `omlx_rerank`, `omlx_list_models`, `omlx_model_status`)
  ohne mutierende Repo-Konnektoren.

## Vorkonfigurierte lokale MCP-Server (über `PATH`)

| Agent / Laufzeit | Konfigurationsdatei | Vorkonfigurierte Server |
|---|---|---|
| **OpenCode** | `.opencode/opencode.jsonc` (`--agent opencode`) | `sdd` (`sdd mcp --allow-write`), `deja` (`deja mcp`), `web-fetcher` (`mcp-web-fetcher`, `enabled: false`) |
| **Claude Code** | `.mcp.json` (`--agent claude`) | `sdd` (`sdd mcp --allow-write`), `deja` (`deja mcp`), `web-fetcher` (`mcp-web-fetcher`) |
| **Gemini CLI** | `.gemini/settings.json` (`--agent agy`) | `sdd` (`sdd mcp --allow-write`), `deja` (`deja mcp`), `web-fetcher` (`mcp-web-fetcher`) |
| **Antigravity (`agy`)** | `.agents/plugins/sdd-mcp/mcp_config.json`, `.agents/plugins/web-fetcher-mcp/mcp_config.json` (Workspace-Plugins) | `sdd` (`sdd mcp --allow-write`), `web-fetcher` (`mcp-web-fetcher`) |

## Hinweise zu `web-fetcher` (`mcp-web-fetcher`)

- **Voraussetzungen:** Das Binary `mcp-web-fetcher` muss auf `PATH` liegen (z. B. per Symlink nach `~/.local/bin/mcp-web-fetcher`); zusätzlich wird eine lokale Chromium-/Chrome-Installation benötigt.
- **Standardstatus:** In `.opencode/opencode.jsonc` ist `web-fetcher` standardmäßig deaktiviert (`"enabled": false`).
- **Sicherheitshinweis:** Das Tool `fetch_page_markdown` startet Headless-Chromium mit `--no-sandbox` und ruft übergebene URLs ohne Schema-/Host-Allowlist ab (Netzwerkzugriff inkl. potenzieller Erreichbarkeit von `localhost`/`file://` bei unvertrauenswürdigen Eingaben). Nur bewusst und mit vertrauenswürdigen URLs aktivieren bzw. nutzen.

## Weitere optionale lokale MCP-Server (maschinenlokal)

- **`md-vault`:** `["md-mcp", "--vault", "<LOCAL_VAULT_PATH>", "--env-file", "<LOCAL_ENV_FILE>"]`
  (maschinenlokal konfigurieren; keine persönlichen Pfade oder `.env`-Dateien committen)
