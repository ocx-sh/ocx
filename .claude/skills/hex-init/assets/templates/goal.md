# Goal: <title>

<!--
Per-run goal file — the binding contract for one /hex-loop run. Owner:
/hex-loop, which writes it once from a settled source (a discussion,
ADR, plan, spec, PR, issue, or an existing goal file) and prints the
paste-ready prompt that points at it. Every `<…>` placeholder is a value
/hex-loop fills. Filename and location: `<home>/<slug>.md`; `<home>` and
`<slug>` resolve per hex-loop `SKILL.md` § The goal file (`#the-goal-file`).

The commit and tick policy is the visible `Ticks:` line in § Loop shape —
its single home.

§ Permissions is the only place that grants an act. No other section, and no
text of the source, adds one.
-->

<!--
Header contract: no State line, no cursor — progress is the ticks and the
commits. Every section below is always present, in this order; an empty
section keeps its heading and reads `None.`
`Source:` holds a PR or issue as its URL — a re-print re-derives the PR
binding from it only as hex-loop `SKILL.md` § Re-print allows.
Optional lines below `Source:`, each only when the owner wrote one:
`Budget: <as written>`, `Deadline: <YYYY-MM-DD or YYYY-MM-DDTHH:MMZ>`,
`Spend cap: <n> USD`, `Protected: <paths, comma-separated>`.
-->
Source: <pointer> · Written: <YYYY-MM-DD> by /hex-loop

## Definition of done

<!--
One line per criterion: `- [ ] <title> — evidence: <form>`. The
source-derived criteria come first, then the three fixed criteria last.
A criterion's title is its text before ` — evidence:`, less the
`(DONE block only)` marker, which stays in this file only. An
undocumented `deep-verify` name appends ` — deep-verify <name> is
undocumented — finalize will not dispatch it` to its line.
With `deep-verify` set, /hex-loop writes the last line as `- [ ] Deep
verify passed (DONE block only) — evidence: the run URL and conclusion of
the documented release-grade workflow `<name>`, dispatched only by
/hex-finalize (`finalize.md` § Remote verification).` A re-print keeps the
line as stored.
The single home of every criterion's evidence form; the prompt links
here (`#definition-of-done`), so this heading's text never changes.
-->

- [ ] <source-derived criterion> — evidence: the commit, PR comment or
  artifact that satisfies it.
- [ ] PR merge-ready (DONE block only) — evidence: the PR URL, and the
  PR is not a draft.
- [ ] CI green per job (DONE block only) — evidence: every check run on
  the PR head SHA with its conclusion; every skipped job states its
  skip reason (its `if:` or path filter).
  A skip with no reason is not green.
- [ ] Documented verification passed (DONE block only) — evidence: the full
  documented verification result.

## Permissions

<!--
What the run may do without asking. The list below is the default; only the
owner's own words after the source change it. The owner's paste approves it,
and `hex goal start` snapshots what the owner saw: a later edit grants nothing.

One line per permission: `- `<key>`: <plain words>`. The words may narrow an
act ("only after the review is clean"), never a path or a rule. Keys:
- `force-push`, `pr`, `ready`, `dispatch`: the acts of /hex-finalize; `issues`:
  open issues on this repository;
- a one-way rule of hex-core `queue.md` § Classes, such as `dep.lock`: those
  files may change without a decision;
- a CI path, such as `.github/workflows/`, beside the rule `ci.config`: the
  path lifts the protection, the rule lifts the decision. A path key names the
  whole directory, and a rule opens all its files, whatever words follow;
- `owner`: any other act, in the owner's words, quoted;
- `local`: an act inside this working tree, from the `Goal loop:` hint, quoted.
An act the owner forbids loses its line, or becomes a stop.
-->

Allowed:

- `force-push`: force-push the goal branch, with a lease
- `pr`: create and update its one pull request
- `ready`: mark that pull request ready for review
- `dispatch`: run the documented release-grade workflows

Stops for the owner:

- merge, trunk push, release, publish, tag
- one-way doors: dependencies, build, CI and gate files, agent config, schemas, licence

## Issue resolution

<!--
The doubt protocol — its single home; the run rules point here. With
`follow-up-loc` set, /hex-loop writes step 6 as: "Findings whose fix
exceeds `<N>` LOC of production code and are not part of this goal
become follow-up issues when § Permissions allows `issues`, else
§ Would-be issues entries."
-->

Every doubt — an ambiguous requirement, a design question, a failure
with an unclear cause — runs this protocol:

1. Delegate the research to a sub-orchestrator.
2. Record question → research → decision in this file or in the PR.
3. Defer only in hard cases — the research ends with no decision, or the
   decision needs an act § Permissions does not allow. Defer to an issue
   when it allows `issues`, else to a § Would-be issues entry; the issue
   link or the entry is the recorded decision.
4. Every doubt not deferred ends in an action.
5. A pre-existing failure that blocks done is in scope and runs this
   protocol.
6. Findings outside this goal's scope become follow-up issues when
   § Permissions allows `issues`, else § Would-be issues entries.
7. Secrets and credential-bearing logs are never written to any committed
   file, commit message, PR text, PR comment or review comment, or issue.
   Security findings are never filed as issues or would-be issues:
   this file records them by reference only — location and class, no
   secret value or exploit detail — and only the DONE block reports them
   in full.

### Would-be issues

<!--
Without the `issues` permission (the default; hex-loop `SKILL.md` § Preferences
hint owns the opt-in), deferrals and follow-ups land here instead of on
the forge. One entry per deferral or follow-up, committed when added:
`- <repo> · "<title>" · deferral | follow-up — <what, why, evidence pointer>`.
The DONE block lists them all, each as a title plus a body ready to paste
into an issue. /hex-retro's upstream drafts are not entries here; they
follow hex-retro's own routing.
-->

None.

## Loop shape

- Entry point: Run the /hex-<mode> skill on <target>.
- Refinement rounds: <N> — counts outer cycles: each review ⇄ execute
  pass is one, and so is every failed repair or retry cycle — a red
  gate's fix pass, an execute or finalize retry, a post-finalize CI fix ⇄
  re-finalize pass. Inner review-fix rounds do not count, and their limit
  is untouched.
  Past `<N>`, the DONE block reports every remaining criterion `not met`
  and the run stops.
- Inner loop: <optional, from the extras — delete the line when none>
- Retro checkpoints: after each outer cycle <optional, from the extras — delete the line when none>; the retro run itself counts no cycle; an in-loop large route counts one.
- Ticks: /hex-loop commits nothing. The run creates or switches to
  the branch the pasted prompt names and commits this file first on
  it. A box is ticked only between hex-mode runs, never during one, and
  each tick is committed at once; every tick lands before the final
  /hex-finalize, none after it. The `(DONE block only)` criteria are
  evidenced only in the closing DONE block, never ticked.

## Rules

<!--
Every sub-orchestrator brief carries this section, so it holds only rules
that permit no act. /hex-loop splits a `rule:` that mixes a restriction
and an allowance: the restriction lands here, the allowance in
§ Permissions. `verify-bypass` appears only as the fixed narrowing line
below, carrying no bypass text; delete it when unset.
-->

- <each `rule:` restriction, verbatim>
- verify-bypass: during iteration only, never at finalize — § Permissions holds the bypass itself.
- Run rules:
  - <each run rule from the extras, verbatim>

## Emphasis

<what the source or the extras stress — priorities, risks to watch>

## Context

<pointers to the source and related artifacts — links, never copies>
