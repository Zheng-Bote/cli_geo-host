---
name: Feature (sdd)
about: Propose a feature or other change, managed with sdd.
title: 'feat: '
labels: ''
assignees: ''
---
<!-- DOCTOC SKIP -->

## Intent
*What should change, and why? Keep it to a few sentences.*

## Feature slug
*Kebab-case slug, the same for the branch (`<type>/<slug>`), the PRD (`docs/prd/<slug>.md`) and the tests (`// <slug> AC-<n>: …`). Leave empty for a small change without PRD.*

## Scope
*Which components and paths does this touch? They become `touches:` in the PRD.*

## Extension point
*Does this add or use an extension point? If it changes central classes instead, explain why.*

## Constitution check (`constitution.md`)
- [ ] **Architecture:** layering and dependency direction kept; new features through the intended extension points.
- [ ] **Security:** untrusted input stays untrusted; no new capability (file, network, script access) without an ADR.
- [ ] **No data loss:** atomic writes; external changes are never overwritten silently.
- [ ] **Standards:** language standard, no warnings, licence header, comments and i18n as the constitution requires.
- [ ] **Dependencies:** new dependency only with an ADR and a permitted licence.
- [ ] **ADR:** a significant change (dependency, interface, storage, protocol, security or deployment model) has an ADR first.

## Acceptance criteria
*Each criterion gets an id and at least one test that names it, e.g. `// <slug> AC-1: <what the test checks>`.*

- [ ] AC-1: …
- [ ] AC-2: …

## Out of scope
*What this issue deliberately does not do.*

## Definition of done
- [ ] PRD, Tech Spec and Plan exist, if the change needs them.
- [ ] Builds and tests pass on all supported platforms.
- [ ] `sdd gate pre-merge` passes locally and in CI.
- [ ] CHANGELOG.md, README and developer docs are up to date.
