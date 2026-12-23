# hex config vocabulary

The single definition site for the `hex.md › Preferences` config block: its keys, effects, merge
rules and the workflow-fork file format. Roles are in [`workers.md`](workers.md); model classes in
[`models.md`](models.md); spawn precedence and the cap in [`protocol.md`](protocol.md). Read this
file only when `hex.md › Preferences` contains a fenced `yaml` block.

`hex config resolve --json` reads the block ([§ Calling the
spine](protocol.md#calling-the-spine)). It returns each key's value with its source
(`default`, `block`, `clamped`, `legacy`) and line, `warnings` (the `Error:`/`Fix:` text and a check
id), and `announcements` (tier shift, model rename, clamps) that the gate prints verbatim. `hex
config check --json` lists what a hand edit must fix. A bad key degrades to its default; a run
never aborts.

## Carrier and placement

One fenced `yaml` block opens `## Preferences` in `.agents/memory/hex.md`; prose bullets follow. A
missing file, section or block is normal: skills suggest `/hex-init`, the only writer of the block
(with consent); orchestrators and the spine read it.

## Key vocabulary

The block's first comment, `# hex config, vocabulary vN`, states the version it was written against;
the reader implements v7. `workflows` is v2; the other top-level keys are v1.
v4: the `<tier>` segment is `low | medium | high | xhigh | max`; `adversary` may be a list. A block
written at v3 or lower is read with every tier segment one step up (`low` to `medium` ... `high` to
`xhigh`), announced once and not rewritten (the block is user-owned). v5: the `models.*` leaves are
the four classes. A block written at v4 or lower reads `models.fast-balanced` as `standard` and
`models.deep-reasoning` as `deep`, announced once and not rewritten. `review` and `limits.heavy` are
gone: unknown keys. v6 adds `finder` (`adr_0028`). v7 adds `one-way-doors` (`adr_0032`). Old keys are never renamed.

| Key | Type | Default | Effect |
|---|---|---|---|
| `models.light`, `.standard`, `.standard-high`, `.deep` | string (literal model) | unset: shipped class prose | Instantiates the class for this harness ([`models.md`](models.md)). `deep` is never an orchestrator-class model. |
| `models.overrides` | map `role[:focus]` to class | `{}` | Per-role class override at every tier. Escalation above the shipped cell is the orchestrator's, on repeated failure ([`models.md`](models.md)). |
| `adversary` | skill name, list of names, or `none` | unset: the adversary contract's per-tier default | Names the cross-model adversary ([`adversary.md`](adversary.md#adversary-contract)). A list launches every entry at tier `max`; below `max` its order is the fallback order: the first available entry runs. It must be read-only: a write-capable delegate such as `codex:rescue` is not an adversary. The documented example is `nox-review`; without nox installed, the read-only `codex:adversarial-review` stands in. |
| `finder` | map `skill`, `high`, `xhigh` | unset: no finder, the panel runs | Names the client's review skill as the finder of a review call ([`loop.md`](loop.md#review-calls)). `skill` is its name (Claude Code's `code-review`, as an example); `high` is the argument string for tiers `medium` and `high` (`high --max-findings all`); `xhigh` for `xhigh` and `max` (`xhigh --max-findings all`). `/hex-init` offers the line when it detects a usable finder. |
| `one-way-doors` | list of repository globs | `[]` | Public interfaces, wire formats and schemas a goal loop's decision queue classes as one-way doors. It only adds rules; `hex goal start` snapshots the set, so a mid-run edit changes nothing ([`queue.md`](queue.md#classes)). |
| `limits.max-workers` | `auto` or int >= 1 | `auto` | A concurrency ceiling, not a panel size. `hex width` resolves `auto` from the machine and the work; an integer is its preference bound. No clamp ([`protocol.md`](protocol.md#worker-coordination)). |
| `limits.loop-rounds` | int >= 1 | 2 | Ceiling on `--loop-rounds`. Never raises the loop's cap ([`loop.md`](loop.md#the-review-fix-loop)); a larger value clamps to it. |
| `limits.artifact-loop-rounds` | int >= 1 | 1 | Plan and ADR loop rounds. No ceiling: the one limit a value raises ([`loop.md`](loop.md#the-review-fix-loop)). |
| `limits.adversary-timeout` | int minutes >= 1 | 5 | Stall window for a pollable background adversary call, and only that ([`adversary.md`](adversary.md#adversary-contract)). A larger value clamps to 5. |
| `perspectives.always` | list of rule objects | `[]` | Adds a seat to the review and artifact panels ([§ Perspectives](#perspectives)). |
| `perspectives.never` | list of `role[:focus]` | `[]` | Removes a perspective from the resolved panel, applied last. Rules 4 and 5 limit it. |
| `perspectives.security-sensitive-paths` | the literal `none` | unset | Attestation that the project has no security-sensitive path. Required to suppress the security reviewer (rule 5). |
| `research-axes` | list of strings | `[]` | Pre-seeds the candidate axes of `/hex-architect` and `/hex-plan`; never auto-selects. |
| `tiers.<skill>.<tier>.inherits` | `low\|medium\|high\|xhigh\|max` | unset | Starts this project's tier from that shipped baseline ([§ tiers](#tiers)). |
| `tiers.<skill>.<tier>.counts` | map `<Phase>.<role[:focus]>` to int >= 0 | `{}` | Spawn count for a role in a phase, against the resolved baseline. `0` removes it. |
| `tiers.<skill>.<tier>.overlays` | map axis to value | `{}` | Per-project default for an overlay axis (`review: full`), below a user flag. |
| `workflows.<skill>.<tier>` | path to a markdown file | unset | Dispatch reads this fork instead of the shipped `tier-<tier>.md`. |

`<skill>` is `hex-plan`, `hex-review` or `hex-architect`; `<tier>` is not `auto`, a classifier
input. A literal model name appears only as a `models.*` value a user sets. Nested and flat
spellings (`tiers: {hex-plan: {medium: ...}}`, `tiers: {hex-plan.medium: ...}`) are one key.

## Perspectives

A `perspectives.always` rule object:

| Field | Type | Default | Effect |
|---|---|---|---|
| `role` | `role[:focus]`, required | none | A shipped role ([`workers.md`](workers.md)) or a project persona (`.agents/workers/<role>.md`). Naming a persona here is how it enters a launch list. |
| `when` | path glob | unset: every run | Fires only when a path in the run's target file set matches. |
| `skills` | list of skill names | all three panel skills | Limits the rule's scope. |
| `phase` | [phase identifier](#phase-identifiers) | the skill's review phase | The phase the spawn joins. |

Glob syntax (`config check` validates it; you apply it): repository-relative, `/`-separated, no
leading `/` or `./`. `?` is one character within a segment; `*` stays within a segment; `**` matches
zero or more whole segments (`a/**/b` matches `a/b`); `{x,y}` is alternation; `[a-z]` a class. No
wildcard matches that exact path; a trailing `/` or `/**`, or a bare directory, matches the subtree.
Case-sensitive; dotfiles are ordinary; a symlink matches by its own path. `!`, `..`, an absolute
path and an unterminated class are invalid.

The orchestrator computes the **target file set** for `when`: for `hex-review`, every path added,
modified or deleted in the diff (a rename contributes both paths); for `hex-plan`, the files the
input names, every path Discover read and every path a drafted pipeline names; for `hex-architect`,
the paths the decision input names plus every path Discover read. An empty set makes every rule with
a `when` not fire; that is normal, not a warning.

## tiers

`inherits`, `counts` and `overlays` may share one `tiers.<skill>.<tier>` block, applied in this
order: `inherits` first (the baseline becomes the shipped `<skill>.<inherits>` tier file in full;
the declaring tier's own file contributes nothing), `counts` second (validated and applied against
that result), `overlays` third (still below any user flag). Then the panel of [rule 3](#merge-rules)
and rule 6's phase ceiling. `inherits` names only a shipped tier and never chains; naming the
declaring tier or a non-tier value is malformed.

## Phase identifiers

A phase identifier is the text of a tier file's `## Phase N:` heading after the colon, cut at the
first `(` or ` — `, then trimmed: `## Phase 5: Review (plan panel)` is `Review`; `## Phase 2: Stage
1 — Correctness` is `Stage 1`. Matching ignores case and whitespace. The heading is the index. Under
an active workflow fork the fork's `Phase` column is the index: a preference naming a phase the fork
removed is ignored per entry (never relocated: moving a security reviewer silently is worse than not
running it) and warned once.

## Merge rules

Precedence is the three inputs of [`protocol.md`](protocol.md#spawn-selection-precedence); `tiers`
and `workflows` rewrite layer 1 first. The spine applies the rules marked Spine when it resolves
the block; the orchestrator applies the rest at spawn time.

1. Scalars: a later layer replaces an earlier one. A `workflows` entry never composes. (Spine.)
2. Maps merge per key. (Spine.)
3. Lists replace wholesale across layers, never append. Within a layer the panel is `baseline ∪
   always(matching) − never`. (Orchestrator: it knows the target file set and the tier baseline.)
4. `never` cannot remove `reviewer:spec`: a traceability gate, not a perspective. (Spine refuses.)
5. `never: [reviewer:security]` is honoured only when the block declares
   `perspectives.security-sensitive-paths: none` and no security-sensitive path matched this run (no
   `always` rule whose `when` names one, no hit on `classify.md`'s markers). Any other case, doubt
   included, refuses it: the reviewer runs and the gate prints why. An honoured entry prints a
   warning line. `config check` reports the static half (`config-security`); the orchestrator
   checks the run's paths. The rule guides an AI reviewer and enforces no policy, so a compliance
   obligation is not met by `perspectives`.
6. The cap batches; the phase ceiling displaces. The cap is the width `hex width` returns: a
   phase above it runs in sequential batches and keeps every baseline perspective. The ceiling
   bounds what preferences add: `ceiling = max(shipped phase baseline total, width)`. Only
   preference-added spawns displace (`always` entries, `counts` above baseline). Over the ceiling:
   drop the last-declared `always` spawn of the phase, one at a time, announcing `— phase ceiling N
   reached`; then lower by one the `counts` entry furthest above its baseline (ties by
   `<Phase>.<role[:focus]>`, ascending), re-evaluating each step. A baseline spawn keeps its
   shipped value, because preferences only add. (Orchestrator.)
7. `counts: 0` removes a spawn, except a role the tier file marks mandatory. (Spine warns.)
8. An unknown key warns once with a did-you-mean and is ignored. (Spine.)
9. A malformed value (wrong type, below a floor, bad glob, unknown role, skill, tier or phase, a
   `workflows` path naming no readable file) is ignored, its default kept, and warned; a well-formed
   value above a ceiling clamps and is announced. (Spine.)
10. An unparseable block is skipped whole and announced; prose bullets still apply. (Spine.)

## Workflows

`workflows.<skill>.<tier>` points dispatch at a project-authored fork of a shipped tier file, with
one header table added at the top, in place of `tier-<tier>.md`. A fork is executed, not read for
guidance: every cell must resolve to a definite value before its phase runs. `/hex-init workflows`
creates and tracks forks. The stamp `Forked from <shipped tier file> @ hex <version>` is required
(`config check`) and read by drift detection. The header table has one row per phase:

| Column | Meaning |
|---|---|
| `Phase` | A [phase identifier](#phase-identifiers), unique in the file; matches its `## Phase: <id>` heading. |
| `Depends on` | Comma-separated `Phase` ids, or `—`. Happens-before edges within one file; phases with no unmet dependency run concurrently under the cap. |
| `Roles` | `role[:focus]` list, or `—`. |
| `Count` | An integer >= 1: that many spawns of each role. Or `—`: no spawns, the phase runs inline, and `Roles` is `—` too. A range is not a count: it is read as its lower bound and warned. |
| `Gate` | A machine or verification condition before a dependent phase starts. Never a question to the user: the single meta-plan gate is the only approval point. |

Each `## Phase: <id>` section holds the phase body; a renamed heading is a renamed phase. `config
check` runs the seven checks as `workflow-1` to `workflow-7`: unique ids; `Depends on` targets
exist; no cycle; roles resolve; counts are definite; the required phase set (derived from the
skill's shipped tier files) is present, forbidden phases (`Decompose` in `hex-architect`) are
absent, and the stamp exists; no Gate asks the user. A fork failing a check, or one of the
invariants below (judgement about prose, not spine checks), is not used: dispatch announces the
`Error:`/`Fix:` and falls back to the shipped tier file and its phase identifiers.
- A required phase discharges its duty, not merely exists: `hex-review` Verdict & Output emits the
  verdict, resolves the fold target and prints the Fold-Back block; `hex-plan` Decompose emits
  pipelines; `hex-architect` Reason & Design emits the ADR.
- A `hex-review` fork writes only what `hex-review/SKILL.md` § Caps and halts allows (the plan Status
  block, convergence rows, the folded spec), and one that folds discharges [`archive.md` § Safety
  envelope](archive.md#safety-envelope) in full.
- A fork that drops `reviewer:security` from a kept review phase carries the rule 5 attestation.

## Complete example

````markdown
## Preferences
```yaml
# hex config, vocabulary v7. Unknown keys warn once and are ignored.
models:
  light: <this harness's light model>
  standard: <this harness's standard model>
  deep: <this harness's deep model>
  overrides:
    researcher: light
adversary: nox-review
limits:
  max-workers: 6            # default auto: derived from the machine
  loop-rounds: 2            # ceiling on --loop-rounds
  artifact-loop-rounds: 1   # 1 = shipped behaviour
  adversary-timeout: 3      # below the default: lowers the stall window
perspectives:
  always:
    - role: reviewer:security
      when: "hex/hex-core/**"
    - role: reviewer:accessibility     # .agents/workers/ persona
      when: "src/ui/**"
      skills: [hex-review, hex-plan]
  never: [doc-reviewer]
research-axes: [registry ecosystems, OCI spec evolution]
tiers:
  hex-plan.medium:
    counts:
      Research.researcher: 3           # shipped baseline is 1
      Discover.explorer: 2             # shipped baseline is 2-4
    overlays:
      adversary: on
  hex-review.high:
    inherits: medium                   # this repo's "high" is medium's panel
workflows:
  hex-plan.medium: .agents/workflows/plan-docs.md
```
````
