---
name: spec-driven-development
description: "Use when doing spec driven development with an AI coding agent — writing a feature spec before code, turning it into a technical plan and ordered tasks, clarifying ambiguity, implementing task by task with tests, and keeping spec and code in sync; covers a tool-agnostic specs/ workflow plus GitHub Spec Kit and Kiro specs."
when_to_use: Use when writing a feature spec before code, deriving a technical plan and tasks, clarifying ambiguity, or verifying code against specs.
argument-hint: "<feature-slug-or-spec>"
arguments:
  - feature
license: MIT
allowed-tools: Read Glob Grep Edit Write Bash
metadata:
  version: "1.0.0"
  author: "agent-kit"
  category: "methodology"
---

# Spec-Driven Development

Makes the agent work spec → plan → tasks → implementation: agree on *what* and *why* in a
reviewable spec before any code, derive *how* in a plan, execute small verifiable tasks, and
check the result against the spec instead of against the agent's memory of the chat.

## When to Use This Skill
- Starting a feature larger than a single PR, or one that several people or agents will touch
- The user asks to "write a spec first", "plan before coding", or use Spec Kit or Kiro specs
- A previous attempt drifted: the agent built something plausible but not what was asked
- Handing work between sessions or agents, where chat history will not survive
- Reviewing whether an implementation actually satisfies its requirements

Product-level requirements for humans: `prd-writing`. Cross-team design proposals: `rfc-process`.
Recording a single decision: `adr-records`. Test-first loop per task: `tdd-workflow`.
Breaking epics into stories: `epic-planning`.

## The Artifacts
Keep them in the repo, next to the code, under version control:
```text
specs/
  014-bulk-export/
    spec.md       # what and why: user stories, acceptance criteria, non-goals, open questions
    plan.md       # how: architecture, data model, API contracts, risks, test strategy
    tasks.md      # ordered checklist; each task small, testable, mapped to a requirement
AGENTS.md         # project-wide rules ("constitution"): stack, commands, conventions
```
| File | Answers | Must not contain |
|------|---------|------------------|
| spec.md | What does the user get? How do we know it works? | Framework or library choices |
| plan.md | How will we build it, and why this way? | New requirements |
| tasks.md | What is the next small, verifiable step? | Vague items like "implement backend" |

## Workflow
1. **Spec.** Draft `spec.md` from the request. Write acceptance criteria as testable statements;
   EARS style keeps them unambiguous: `WHEN a user requests an export larger than 1 GB THE SYSTEM
   SHALL email a download link within 15 minutes`. List non-goals and `[NEEDS CLARIFICATION]` items.
2. **Clarify.** Ask the user the open questions (at most ~5, highest-impact first), fold the
   answers into the spec, and stop for approval. No plan until the spec is approved.
3. **Plan.** Read the codebase and AGENTS.md, then write `plan.md`: components touched, data
   model and migrations, API contracts, alternatives considered, risks, and the test strategy
   that proves each acceptance criterion. Get approval.
4. **Tasks.** Write `tasks.md`: numbered, each completable in one sitting, each naming files and
   the requirement it serves, tests before or with the code, `[P]` marking tasks that can run in
   parallel. Order by dependency.
5. **Implement** one task at a time: make the change, run the checks, tick the box, commit.
   If reality contradicts the plan, stop and update plan.md (or spec.md) first, then continue.
6. **Verify against the spec**: walk every acceptance criterion and point to the test or manual
   check that proves it. Record anything deferred under "Follow-ups" in spec.md.

```markdown
## tasks.md
- [ ] T1 Add `exports` table + migration (R2) — `db/migrations/`, test: migration up/down
- [ ] T2 [P] `POST /exports` returns 202 with job id (R1) — contract test first
- [ ] T3 [P] Worker streams CSV to object storage (R2, R3) — integration test with 2 GB fixture
- [ ] T4 Email link on completion; link expires after 7 days (R3) — unit test for expiry
- [ ] T5 Verify: run acceptance checklist in spec.md, update docs
```

## Tooling
- **GitHub Spec Kit** — install the CLI with `uv tool install specify-cli`, then
  `specify init <project> --integration <agent>` (`specify integration list` shows supported
  agents). It adds agent commands for each phase: constitution, specify, clarify (optional),
  plan, checklist (optional), tasks, analyze (optional, read-only consistency check), implement,
  and converge in current releases. Command spelling differs by version and agent
  (`/speckit.plan` in older releases, `/speckit-plan` in current docs) — use whatever `init`
  generated in the repo rather than guessing.
- **Kiro** — specs are `requirements.md` (EARS notation), `design.md` and `tasks.md`, with a
  requirements-first or design-first flow, plus bugfix specs. Follow the files it generates.
- **No tool** — the `specs/` layout above works with any agent; it is just markdown.

| Situation | Approach |
|-----------|----------|
| Bug fix or one-file change | Skip the spec; write a failing test and fix it |
| Feature, clear scope, one person | Short spec + tasks; plan can be a section of spec.md |
| Multi-PR feature, team, or unclear scope | Full spec → clarify → plan → tasks |
| Exploratory spike | Time-box the spike, throw it away, then write the spec from what you learned |

## Rules
- No production code before the spec is approved; no new requirements invented during the plan.
- Every acceptance criterion is observable and testable; every task traces to a requirement.
- Keep specs in the repo and update them in the same PR as the code that changes behaviour.
- Mark unknowns `[NEEDS CLARIFICATION]` and ask; never fill gaps with silent assumptions.
- Keep tasks small enough that each ends with green checks and a commit.
- When the code and the spec disagree, decide which is right, then fix the other — explicitly.

## Common Mistakes
- **Spec full of implementation** ("use Redis streams"): move it to plan.md; the spec stays testable by a user.
- **Unreviewed wall of generated markdown**: specs nobody reads catch nothing — keep them short and get a human yes at each gate.
- **Giant tasks** ("build the API"): the agent loses the thread; split to file-level, testable steps.
- **Spec drift**: code changes, spec does not; the next agent session re-implements the old idea.
- **Using full ceremony for a typo fix**: match the process to the size of the change.
- **Skipping the final walkthrough**: "tasks done" is not "requirements met".

## Verify
- Every requirement ID in spec.md appears in tasks.md and maps to at least one test.
- No `[NEEDS CLARIFICATION]` left in an approved spec: `grep -rn "NEEDS CLARIFICATION" specs/`.
- All tasks ticked, and the project's checks pass (e.g. `pnpm test`, `pytest`, CI green).
- The acceptance checklist in spec.md is walked item by item, each with evidence (test name, screenshot, command output).
