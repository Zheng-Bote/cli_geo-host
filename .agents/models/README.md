# Modelle & Fähigkeitsprofile (`.agents/models/`)

Dieses Verzeichnis dokumentiert optionale, agenten-neutrale Modell- und
Fähigkeitsprofile für lokale und Cloud-Laufzeiten. Die eigentliche Aufgabenverteilung
zwischen Agenten übernimmt der Mensch oder ein externer A2A-Orchestrator — nicht eine
feste Rollenzuweisung im Repository.

## Beispiel-Profile

- **Lokal / Low-Cost (z. B. `omlx/Qwen4-35B-A3B-oQ4e-mtp`):** geeignet für isolierte
  Single-File-Aufgaben, Boilerplate, Kompression, Read-only-Vault-Suche
  (`.agents/agents/local_tier-0.md`, `.agents/agents/vault-researcher.md`). Überschreibbar
  über `AGENT_KIT_LOCAL_MODEL`.
- **Scoped Inferenz-Profil:** [`.agents/mcp/agy-omlx.toml`](../mcp/agy-omlx.toml) für
  read-only lokale Inferenz-Tools ohne mutierende Repo-Konnektoren.
