# Fold-Back

Read from [`SKILL.md`](SKILL.md#fold-back) only when the plan under review
carries a `## Spec Deltas` block and `hex.md › Pointers` names a spec home
(the conditional-load rule of [`archive.md`](../hex-core/references/archive.md)).
Every mechanic is `archive.md`'s: the delta grammar, destination resolution
and containment, the safety envelope and its four pasted commands, halt
semantics, idempotence, the fold receipt and revert. This file says only
where the phase sits in a review and what the report block carries.

## Preconditions

The phase runs after the convergence check and before Upkeep, only when all
four hold:

1. the target traces to a plan artifact;
2. the verdict is **Approve**;
3. the convergence check reported **Converged**;
4. this run is about to write the plan's terminal review state: `done`, or
   `landing` for a plan carrying a `Repo` column.

Convergence runs first because folding a plan that was not fully delivered
would write aspiration into the spec
([`loop.md`](../hex-core/references/loop.md#convergence-contract)). When a
precondition fails the report prints `### Fold-Back` as `not performed -
<reason>` (verdict not Approve, unconverged, not the terminal review state).

## Writes

The phase's only writes are the one resolved spec file and the fold receipt
appended to the plan's `## Spec Deltas` block. Both land uncommitted. A
fold is never inferred from silence. A halted fold keeps the terminal review
state and never fails the review
([`archive.md` § Halt semantics](../hex-core/references/archive.md#halt-semantics)).

## Report block

Every line is pasted command output, never narration
([`archive.md` § Evidence](../hex-core/references/archive.md#evidence-is-command-output-not-narration)).
An absent block, or a prose assertion where a transcript belongs, is a spec
violation. The block carries:

- the **target** and how it resolved (`Related Spec:`, the ids, the plan slug);
- the **ID-marker convention** and its source (default or `hex.md › Preferences`);
- the **census**: `live` as a pasted `grep` transcript, `incoming` from the
  delta block;
- the **disposition** per id (modified, removed, added);
- per touched id a **content excerpt**: the live body's first line and
  non-blank line count beside the incoming body's, and for each `MODIFIED` id
  the live and incoming sub-id sets, so a dropped clause shows;
- the **containment verdict** with the resolved path and its `git ls-files`
  transcript, on every run;
- **destination cleanliness** as `git status --porcelain` output at step 4 and
  again at step 6;
- **`targets: 1`**, prepared then written;
- the **fold receipt** appended to the plan (`Folded: ...`);
- the **revert** command, `git checkout -- <target>`.

The handoff's Fold-Back section repeats the target, the receipt and the revert
line, and points here for the transcripts.
