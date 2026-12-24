# Workspace Agent Rules (Agent-Neutral)

These rules apply to **every** AI coding, review, research, or documentation agent working
in this workspace, in addition to `AGENTS.md` and `constitution.md`. On conflict,
`constitution.md` and repository-specific rules win.

Task assignment and multi-agent coordination are handled externally (by the human or an
A2A orchestrator), not by hardcoded vendor roles in this file.

## Operating Modes (Task-Driven)

1. **Implementation Mode:**
   - Follow the task brief, SDD artifacts (`constitution.md` → accepted ADRs → Tech Spec →
     PRD → Plan), and `.agents/rules/coding-rules.md`.
   - Never commit directly to `main`; use Issue → Feature Branch (`<type>/<slug>`) → Pull
     Request with `Closes #<n>`.
   - Never make an architectural change or add a new dependency without an accepted ADR.
   - Stage only files owned by the task; never stage generated SBOMs (`.sbom/`,
     `target/sbom/`) or unrelated local files.
   - Run `dev-gate --pr` (see `.agents/instructions/review-gates.md`) before pushing or
     opening a PR, and paste the verbatim `dev-gate summary` table into the PR's
     *Verification* section.
   - For Rust code: stable Rust, strong typing, no `.unwrap()`/`.expect()`/`panic!` in
     production code, explicit errors (`anyhow`/`thiserror`), no global mutable state, no
     unnecessary `unsafe`.

2. **Read-Only Review & Audit Mode:**
   - Follow `.agents/skills/code-review/SKILL.md` and `.agents/rules/review-project.md`.
   - Strictly **read-only**: no file edits in the repository, no branch switches
     (`checkout`/`switch`/`stash`/`reset`/`rebase`), no commits, no pushes, no GitHub
     comments/reviews/merges.
   - Run verification builds/tests only under `$TMPDIR`; inspect other commits/branches via
     `git show` and `git diff`.
   - Triage `dev-gate --pr` findings (reachability, false positives, `sec-patterns`
     warnings, new `.trivyignore`/`trivy.yaml`/`deny.toml` exceptions), verify spec/ADR
     compliance, and check docs ↔ code drift.

3. **Documentation Mode (Explicit Commission Only):**
   - Start with the workspace-local router skill `.agents/skills/documentation/SKILL.md`
     (disciplines D1–D7) and follow `.agents/instructions/documentation.md` plus
     `.agents/rules/docs-project.md`.
   - All architecture and documentation diagrams (D2, Structurizr C4,
     `docs/diagrams/architecture.svg`) must always use **English** labels, titles, edge
     descriptions, and legends.
   - Validate documentation edits with `doc-gate` (and `sdd lint` in SDD repositories).
   - Never modify production code, ADRs, Tech Specs, PRDs, CI workflows, or security
     exceptions during a documentation task.
   - Compliance and operations documents (D5/D6) are strictly fact-based drafts requiring
     human sign-off; mark missing facts as `[INFO MISSING: …]`.

## Non-Negotiable Guardrails

- **Human Governance:** ADRs (`status: accepted`), `sdd baseline`, ADR lockfiles,
  `sdd adopt --apply`, security-gate exceptions (`.trivyignore`, `trivy.yaml` exclusions,
  `deny.toml` ignores), compliance/operations sign-off, and PR merges are exclusively
  human decisions.
- **No Silent Gate Bypasses:** Never silence security or quality gates (`dev-gate`,
  `sec-patterns`, `doc-gate`, CI workflows) on your own.
- **No AI Attribution:** Never add `Co-Authored-By:` trailers naming an AI or
  "Generated with …" lines in commits, issues, PRs, reviews, or documentation.
- **No Secrets or Real PII:** Never commit or log API keys, tokens, credentials, hardcoded
  absolute home directory paths, or real personal data.
- **Shared Working Tree:** Only one writer operates on a working tree at a time. Always
  verify real diffs and real command outputs; a summary is not evidence.
