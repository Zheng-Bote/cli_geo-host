# Review & Security Gates (`dev-gate`)

These rules apply in this workspace in addition to repo-local `AGENTS.md` and
`constitution.md` rules (repo rules win on conflict).

## Mandatory Pre-Push / Pre-PR Gate

Before pushing a branch or opening/updating a pull request:

1. Run `dev-gate --pr` (installed in `~/.local/bin/dev-gate`).
   - It automatically detects Rust, C++, Go, TypeScript/Node, and SDD, and runs language linters/tests plus `sec-patterns` (dangerous code/crypto patterns & live secret key scan on the diff), `osv-scanner`, and `trivy fs` (vulnerabilities, secrets, misconfigurations).
   - Live secret keys (`sec:patterns` **FAIL**) must be removed immediately before committing/pushing. Pattern warnings (`sec:patterns` **WARN**) must be fixed or clearly explained in the PR body for independent review.
2. Fix straightforward gate failures directly (formatting, simple lints/warnings, broken unit tests) and re-run `dev-gate --pr`.
3. Paste the `dev-gate summary` table verbatim into the **Verification** section of the PR description.
4. For release preparation or when explicitly asked for an SBOM, run `dev-gate --sbom` (or `dev-gate --sbom-only`).
   - Generated SBOM files (`sbom.cdx.json`, `sbom.spdx.json`) stay in `target/sbom/` or `.sbom/` and must **never** be committed to Git.

## Guardrails

- Never silence security findings on your own: do not add `.trivyignore` entries, `trivy.yaml` scan/skip-dirs exclusions, `deny.toml` ignores, or blanket lint suppressions without explicit architect/human approval.
- If a real vulnerability, license conflict, or non-trivial architectural/security issue fails the gate, report it clearly in the PR body for independent review and human triage instead of bypassing it.
- No AI attribution (`Co-Authored-By:` or "Generated with ...") in commits, issues, or PR bodies.
