---
paths:
  - "crates/**"
  - "test/**"
  - "website/**"
  - ".claude/**"
  - "Cargo.toml"
  - "Cargo.lock"
---

# Bug Fix Workflow

Auto-loads on source-work surfaces. Routed from [workflow-intent.md](./workflow-intent.md) for bug fixes. Understand bug before fix.

## Non-Negotiable Sequence

```
Reproduce → Root Cause Analysis → Regression Test → Fix → Verify → Document
```

Each step completes before next. Skipping steps (esp. RCA + regression test) = #1 cause of incomplete fixes + regressions.

## Phase 1: Reproduce

Confirm bug exists + capture exact conditions.

- [ ] Identify failing behavior (error message, wrong output, crash)
- [ ] Write exact repro steps (commands, inputs, environment)
- [ ] Confirm reproducible — intermittent: note frequency + conditions
- [ ] Identify scope: versions, platforms, configurations affected

**Gate**: reproducible with documented steps. Cannot reproduce → investigate more; no guess fixes.

## Phase 2: Root Cause Analysis

Trace symptom to actual cause; no stopping at first suspicious code. `/rca` drives this phase from a ticket; `/fix` drives Phases 1–4 to an approved plan.

- [ ] Read code path producing error; trace symptom to source
- [ ] Separate root cause from proximate cause (line that throws vs condition that made it throw)
- [ ] Single bug or pattern? Search similar code with same defect
- [ ] Git blame / history: regression from recent change?

**Output**: root cause statement "X happens because Y, introduced by Z" — not "error on line N."

**Gate**: root cause identified + explained. Unclear → dig deeper; no speculative fix.

## Phase 3: Regression Test

Failing test proving the bug, written *before* fix.

- [ ] Test exercises exact repro steps from Phase 1
- [ ] Test MUST fail on current code
- [ ] Test targets root cause, not just symptom
- [ ] Acceptance-level bugs: pytest test in `test/tests/`
- [ ] Unit-level bugs: inline `#[cfg(test)]` test in affected module

**Gate**: test exists, compiles, fails with expected error. Test = proof fix works.

## Phase 4: Fix

Minimal change addressing root cause.

- [ ] Target Phase 2 root cause, not symptom
- [ ] Minimal: no drive-by refactor, no "while I'm here" extras
- [ ] RCA revealed pattern of similar bugs → fix all instances
- [ ] Fix needs architectural change → escalate to feature workflow with plan artifact

## Phase 5: Verify

Confirm fix works + no new regressions.

- [ ] Phase 3 regression test passes
- [ ] Existing tests pass (subsystem verify for changed area)
- [ ] Manually confirm Phase 1 repro steps no longer reproduce
- [ ] Hot path or security impact → check edge cases

**Gate**: subsystem verify passes, regression test passes, manual verify confirms fix.

## Phase 6: Review-Fix Loop

Apply canonical Review-Fix Loop to bug-fix diff. Bug-fix perspectives run first in Round 1:
- **Correctness**: fix addresses root cause (Phase 2), not symptom?
- **Regression risk**: could change break other callers or edge cases?
- **Minimality**: every diff line necessary? No drive-by changes?
- **Test coverage**: regression test (Phase 3) prove fix adequately?

<!-- REVIEW_FIX_LOOP_CANONICAL_BEGIN -->
Diff-scoped, bounded iterative review. Tier-scaled: 1 round at `low`, up to 3 rounds at `high`/`max`.

**Round 1** — run every perspective on diff. Perspectives most likely find blockers run first (e.g. spec-compliance, correctness, behavior-preservation); if surface actionable findings, fix before remaining perspectives in same round.

Classify each finding:

- **Actionable** — fix automatically, re-run affected perspectives next round.
- **Deferred** — needs human judgment; surface in commit summary with context.

**Subsequent rounds** — re-run only perspectives with actionable findings prior round. Loop exits when no actionable findings remain or tier's round cap hit. Oscillating findings (same issue surfaced two rounds) auto-defer.

**Cross-model adversarial pass** (optional, tier-scaled): after Claude loop converges, run single Codex adversarial review against diff as final gate. One-shot, no looping — two-family stylistic thrash = failure mode. Codex model scales with tier (`low→terra` opt-in, `high→terra` default-on, `max→sol`) — see "Cross-model model tiers" in `workflow-workers.md`. Skipped gracefully if Codex unavailable.

**Gate to exit**: no actionable findings remain, verification passes on final state, deferred findings documented for handoff.
<!-- REVIEW_FIX_LOOP_CANONICAL_END -->

## Phase 7: Commit & Document

Close loop so fix is traceable.

- [ ] Commit with `fix:` type, root cause in body
- [ ] Open GitHub issue for bug → reference in commit (`fixes #N`)
- [ ] Non-trivial bug, no issue → consider creating one
- [ ] Test coverage gap revealed → note for future work

## Plan Artifacts

| Scope | Artifact |
|-------|----------|
| Trivial (obvious cause, < 30 min) | None — follow phases inline |
| Non-trivial (unclear cause, multi-file, or high risk) | `.claude/artifacts/bugfix_plan_[topic].md` from `bugfix_plan.template.md` |
| Post-incident (production impact, security) | `.claude/artifacts/postmortem_[topic].md` from `postmortem.template.md` |

Template plans carry `## Status` block at top, same schema + mutation protocol as feature plans: [`meta-ai-config.md`](./meta-ai-config.md) "Plan Status Protocol".

## Red Flags — Rationalizations

Left column thought → stop, apply right column.

| Rationalization | Red flag | Correct action |
|---|---|---|
| "I know what's wrong, I'll just fix it" | No Phase 2 RCA written | Write root-cause statement first. Can't → cause unknown. |
| "Test trivial, I'll add after fix" | Planning test after fix | Failing test first. Test added after fix doesn't prove fix works. |
| "Clippy warns nearby — I'll fix while I'm here" | Diff contains unrelated changes | Commit fix alone. Separate cleanup commit. |
| "Catching exception simpler than preventing state" | Fix in `try/except` | Symptom fix. Find condition producing bad state. |

## Anti-Patterns

- **Fix without RCA**: "It works now" not a fix — explain *why* it works
- **Test after fix**: does not prove test catches bug
- **Symptom fix**: catching exception instead of preventing cause
- **Scope creep**: refactoring nearby code — split into separate commits
- **Speculative fix**: "might be cause" → investigate until certain

## References

- [workflow-intent.md](./workflow-intent.md) — work-type router
- [workflow-git.md](./workflow-git.md) — commit conventions (`fix:` type)
- [quality-core.md](./quality-core.md) — code review checklist
- [workflow-github.md](./workflow-github.md) — issue creation protocol
