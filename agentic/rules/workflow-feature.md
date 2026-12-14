---
paths:
  - ".claude/agents/**"
  - ".claude/skills/hex-*/**"
  - ".claude/artifacts/**"
---

# Feature Development Workflow

Two workflows for feature impl. Plan artifacts use `plan.template.md` from `.claude/templates/artifacts/`. Referenced from [workflow-intent.md](./workflow-intent.md) for feature work.

## Hex Workflow (Primary)

Subagent orchestration + **contract-first TDD**.

### Planning Phase
1. **Plan** — Human describes feature. Invoke `/hex-architect` or `/hex-plan`. `/hex-plan` takes tier arg (`low | auto | high | max`) scaling worker count, research depth, review adversariness; `auto` (default) classifies from prompt signals. Tiers/overlays → `.claude/skills/hex-plan/overlays.md`.
2. **Research** — `worker-researcher` scouts tech landscape. Persist as `.claude/artifacts/research_[topic].md`.
3. **Design** — Architect reads subsystem context rules + code + research, writes plan in `.claude/artifacts/`. Plan must include testable component contracts + UX scenarios. At `max` tier (or `--codex` overlay), `/hex-plan` runs optional Codex plan-artifact review as cross-model final gate before handoff — see `workflow-workers.md` "Codex Plan Review".
4. **Review** — Human reviews + approves plan.

### Execution Phase (Contract-First TDD)

Run `/hex-execute` (optional tier `low | high | max`; `auto` default reads plan header). Tier scales stub/impl builder model, Review-Fix Loop rounds, Stage 2 perspective breadth, Codex code-diff review trigger (see `/hex-execute` skill).

5. **Stub** — `worker-builder` (focus: `stubbing`) creates type sigs, traits, function shells with `unimplemented!()` / `raise NotImplementedError`. Gate: `cargo check` passes.
6. **Verify Architecture** — `worker-reviewer` (focus: `spec-compliance`, phase: `post-stub`) validates stubs match design record. Gate: reviewer passes. *Optional for features touching ≤3 files.*
7. **Specify** — `worker-tester` (focus: `specification`) writes unit + acceptance tests from design record. Tests fail against stubs. Gate: tests compile + fail with `unimplemented`.
8. **Implement** — `worker-builder` (focus: `implementation`) fills stub bodies until all tests pass. Gate: `task verify:scoped --force` succeeds (see Quality Gate section in each `subsystem-*.md` rule).
9. **Review-Fix Loop** — Apply canonical Review-Fix Loop to feature diff. See [`workflow-workers.md`](./workflow-workers.md#review-fix-loop). Per iteration: `task verify:scoped --force`, NOT full `task verify`; CI is the full gate, finalize included (see Quality Gates).
10. **Cross-Model Adversarial Pass** — Part of canonical Review-Fix Loop (see [`workflow-workers.md`](./workflow-workers.md#review-fix-loop)). Opt out: `--no-cross-model` on `/hex-execute`.
11. **Commit** — All changes committed on feature branch, conventional commit message. Deferred findings printed as summary.
12. **Push** — Human decides when to push (CI cost real).

## Agent Team Workflow (Experimental)

Enable `CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS=1`. Multiple Claude sessions coordinate via shared task lists, contract-first TDD:

1. **Create team** — Human creates team: architect + builder + tester + reviewer.
2. **Architect plans** — Reads subsystem context, writes plan with testable contracts + UX scenarios.
3. **Builder stubs** — Creates type sigs, trait impls, function shells with `unimplemented!()`. Marks for reviewer.
4. **Reviewer verifies** — Validates stubs against design record (spec-compliance, post-stub). Reports issues or approves.
5. **Tester specifies** — Writes tests from design record (not stubs). Tests must fail against stubs. Marks for builder.
6. **Builder implements** — Fills stub bodies until all tests pass. Marks for reviewer.
7. **Reviewer checks** — Diff-scoped review: spec-compliance, quality, security. Classifies findings actionable or deferred. Reports actionable to builder.
8. **Iterate** — Builder fixes actionable findings, reviewer re-checks only perspectives with findings. Loop until none actionable (max 3 rounds). Deferred findings go to human.
9. **Complete** — All teammates commit on feature branch. Human reviews deferred findings, decides push.

### Team Sizing

- 3-5 teammates optimal (coordination overhead grows w/ size)
- ~5-6 tasks per teammate
- No two teammates editing same file

## Worker Assignment Guide

Worker types, models, tools, focus modes → `.claude/rules/workflow-workers.md`.

## Plan Status Tracking

`## Status` block in every `.claude/state/plans/plan_*.md` → [`meta-ai-config.md`](./meta-ai-config.md) "Plan Status Protocol".

## Quality Gates

Levels and when full `task verify` runs → `workflow-git.md` § Verification Levels. Per task / review-fix iteration: `task verify:scoped --force`; no local full `task verify`, finalize included. Canonical gate list: `.claude/rules/quality-core.md`.
