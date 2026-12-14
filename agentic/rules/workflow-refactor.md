---
paths:
  - "crates/**"
  - "test/**"
  - "website/**"
  - ".claude/**"
  - "Cargo.toml"
  - "Cargo.lock"
---

# Refactoring Workflow

Auto-loads on `crates/**`, `test/**`, `website/**`, `.claude/**`, `Cargo.toml`, `Cargo.lock`. Routed from [workflow-intent.md](./workflow-intent.md) for refactoring. Enforces Two Hats Rule: change structure, never behavior.

> **Two Hats Rule** (`quality-core.md`): never mix refactor and behavior change in one session. Tests pass unchanged. Commit before switching hats.

## Sequence

```
Safety Net → Scope → Transform → Verify → Repeat
```

One transformation = one cycle = one commit.

## Phase 1: Safety Net

- [ ] Check test coverage of the code being refactored
- [ ] Coverage inadequate: write **characterization tests** first (document current behavior, even if ugly). Commit them separately before the refactor.

**Gate**: tests exercise the refactored behavior. Code untestable = higher risk; consider a plan artifact.

## Phase 2: Scope

Define exactly one named transformation, not "clean up this module."

| Transformation | Example | Scope |
|---------------|---------|-------|
| Rename | Rename `foo` to `bar` across the codebase | Single symbol |
| Extract | Extract method/function/module from inline code | One extraction |
| Move | Move function/struct to a different module | One move |
| Inline | Inline a function/variable that adds no clarity | One inlining |
| Simplify | Replace complex conditional with simpler equivalent | One simplification |
| Dedup | Extract shared logic from 2+ genuinely duplicated call sites | One extraction |

**Rule**: cannot name it in 2-3 words = too broad. Split.

**Gate**: transformation named, scoped to specific files/symbols, outcome clear.

## Phase 3: Transform

- [ ] Make the structural change
- [ ] Prefer LSP refactor tools (rename, find references) over regex
- [ ] Do NOT change behavior, fix bugs or add features
- [ ] Do NOT update tests to match new structure: tests passing as-is is the proof

## Phase 4: Verify

- [ ] All existing tests pass unmodified (subsystem verify for changed area)
- [ ] Any test fails = behavior changed: revert, investigate
- [ ] Review diff: every change serves the named transformation? Remove the rest

**Gate**: subsystem verify passes, no test mods, diff clean and focused.

## Phase 5: Review-Fix Loop

Canonical loop: [`workflow-workers.md`](./workflow-workers.md#review-fix-loop), applied to each transformation's diff. Refactor perspectives run first in Round 1:
- **Behavior preservation**: diff changes only structure?
- **Scope discipline**: every line serves the Phase 2 transformation?
- **Test integrity**: any test modified? Behavior likely changed: flag
- **Code quality**: clearer, no new smells?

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

## Phase 6: Commit & Repeat

- [ ] Commit with `refactor:` conventional commit type
- [ ] Deferred review findings in commit summary
- [ ] One named transformation per commit, reviewable in isolation
- [ ] Next transformation: back to Phase 2

## Plan Artifacts

Status block: `meta-ai-config.md` "Plan Status Protocol".

| Scope | Artifact |
|-------|----------|
| Single transformation | None; follow phases inline |
| Multi-step (3+ transformations) | `.claude/state/plans/plan_refactor_[topic].md` from `plan.template.md`, transformations in order |
| Cross-subsystem | `/hex-plan` (multiple subsystem rules may apply) |

## Red Flags

| Rationalization | Red flag | Correct action |
|---|---|---|
| "The existing tests cover the general area, we're good" | No explicit check that the specific code path is tested | Write a characterization test for the exact function or branch being transformed. |
| "I'll do the rename AND extract the helper in one pass" | Diff contains 2+ named transformations | Split. Commit each separately (Two Hats Rule per transformation). |
| "The test started failing, so I updated it to match" | Test file modified during refactor | Revert the test change. A behavior-preserving transformation passes tests unchanged. |
| "The cleanup is small, I'll sneak in a bug fix" | Refactor commit fixes a bug | Split. `refactor:` and `fix:` are different commit types. |

## Anti-Patterns

- **"Refactor this module"**: too broad; name specific transformations
- **Behavior change during refactor**: found a bug? Commit the refactor first, fix in a separate commit
- **Skipping characterization tests**: "code has tests" is not enough; check the *specific code changed* is tested
- **Giant refactor commits**: one transformation per commit: reviewable, revertible, bisectable
- **Modifying tests during refactor**: needing test changes = changing behavior (exception: import paths after a move)

## References

- [workflow-intent.md](./workflow-intent.md): work-type router
- [workflow-git.md](./workflow-git.md): commit conventions (`refactor:` type)
- [quality-core.md](./quality-core.md): Two Hats Rule, reusability assessment
