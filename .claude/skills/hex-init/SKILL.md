---
name: hex-init
description: Use when the user explicitly runs /hex-init, asks to set up or reconfigure a project for the hex swarm, wants the project context (CLAUDE.md, AGENTS.md) audited for what the orchestrators need, wants default templates or model classes provisioned, or wants to create or change a workflow fork. Re-entrant; run again any time to re-audit.
license: Apache-2.0
metadata:
  keywords: init,setup,configuration,conventions,templates,swarm,onboarding
  repository: https://github.com/michael-herwig/arcana
  summary: Project-context audit and setup for the hex swarm bundle
disable-model-invocation: true
user-invocable: true
---

# hex-init — Project Initializer

`hex-init` audits and bootstraps a project for the hex swarm. Run it only when the user explicitly
invokes it; no other skill triggers it. It is re-entrant: every run re-audits, reports drift, and fixes
it with the user's consent. Its state machines and checks live in the spine; call it as
[§ Calling the spine](../hex-core/references/protocol.md#calling-the-spine) says, and
write `hex <command> --json` where this text names a call.

## Core stance

Knowledge about the project (how to verify it, where specs, plans and ADRs live and in what format,
which rules carry architectural weight, what the product is and who uses it) belongs in the project's
own context: CLAUDE.md, AGENTS.md, or docs they point to, where every agent already reads it. hex keeps
no second copy, because a second source drifts. `hex-init` audits and provisions project context first,
and writes config only for what belongs to the swarm: model preferences, cross-model review,
perspectives of interest. `.agents/memory/hex.md` holds three things: pointers to where project
knowledge lives, swarm config, and the orchestrators' working memory
([`memory.md`](../hex-core/references/memory.md)).

Every fact has one home: useful to any agent, in project context; useful only to the swarm, in `hex.md ›
Preferences`. Project knowledge appears in `hex.md › Pointers` only as a pointer, never as a copy, because a copy drifts.
The destination is the user's choice; the user may redirect any proposal ("put the worktree convention
in CLAUDE.md so every tool uses it").

## The wizard

`hex-init` runs as an interactive wizard. The single-gate rule of the orchestrators exists because an
interruption strands parallel workers; `hex-init` runs no swarm and may ask in sequence
([`protocol.md` § The meta-plan approval gate](../hex-core/references/protocol.md#the-meta-plan-approval-gate)
names the exemption). Every question in the Flow follows these rules, which are this skill's caps and
halts:

- **Flags are validated before any prompt.** A bad `-d` value or an unknown key prints `Error:` and
  `Fix:` first, with the accepted values inline, so it cannot discard a finished walk. A key and value
  are accepted when [`config.md`](../hex-core/references/config.md#key-vocabulary) lists the key and the
  value meets its type, floor and ceiling: the rules `hex config resolve` applies.
- **Each question has an `[n/N]` header** whose label says why the step matters, not only the field name.
- **Validation re-prompts in place** with the validator's error and prior answers intact; an accepted
  answer echoes back.
- **Detectable answers are never asked**, because asking one wastes the user's turn: the harness, whether the worktree path is ignored, whether a
  persona file exists, the verification command, anything answered on a prior run and unchanged.
- **Conditional questions fire only on a Step 1 trigger.** The perspectives question needs a
  security-sensitive path or a project persona; the research-axes question needs research artifacts.
- **Current state prints first.** Read it from `hex config resolve --json`, not from the yaml by
  hand. Each value carries a `[current]` label and is its default; multi-selects start pre-checked. Print
  its `announcements` verbatim and its `warnings` as a gap list.
- **A diff prints before every write** (one line per changed key, old to new, derived keys named), and
  **apply is a separate consent** taken after it.
- **Cancel is always available and writes nothing.** Every refusal pairs `Error:` with `Fix:`.
- **A locked discussion stops every write.** Before any write run `hex status --json`. When
  `edit_lock.locked` is true, name the paths in `edit_lock.by`, write nothing, and keep auditing and
  reporting: a live discussion is another session's work and a write here would overwrite its context.
- **Client settings files are never written by this skill**, because a permission rule changes what an
  unattended run may do, and that is the user's call. Step 1 prints the exact rules to add by hand.

The non-interactive twin answers the same questions without prompting; see [Arguments](#arguments).

## Flow

### 1. Audit project context

Run the preflight calls, then the checklist in [`references/audit.md`](references/audit.md) against the
project-context file(s) and the docs they point to:

- `hex status --json`: homes (each with `source` `pointer` or `default`), `edit_lock`, plans,
  discussions, goals, and `homes.federation_lead`. `hex-init` is exempt from the satellite halt: it
  audits the back-pointer slugs of a satellite instead of stopping.
- `hex config resolve --json` and `hex config check --json`: the current config, its `warnings` and
  the `errors` and `warnings` items of the block and of every workflow fork.
- `hex doctor --json`: show every check. For `ignore-local`, `ignore-versioned` and `pointers`, offer
  the fix named under the same heading in `audit.md`. For `allow-rule`, offer `doctor --fix`: it writes
  `would_write.allow_rule` into `would_write.files` and copies the workflow driver, and nothing else. For
  `unattended`, tell the user the `missing_permissions` rules to add by hand.

Each audit item carries a de facto discovery hint: scan where a practiced but undocumented scheme
lives (CI workflows, task runners, `docs/adr*`) and propose adopting what exists by pointer before
proposing anything new. The items, all in `audit.md`:

- Verification; selective test command; commit and landing requirements; spec / plan / ADR conventions.
- Conditional homes, asked only on their trigger (a project that has not used one is not asked, because the question would be noise): spec home, discussions home, goals
  home; goal-loop defaults (optional).
- Rules that carry architectural context; product context; constitution pointer (optional).
- Run cost: single-build job count; worker-side build locks; verify-before-commit carve-out; scoped
  commands that escalate to full; hub files; release-gate no-cache switch; full suite proven by CI
  (conditional); forge declared (conditional).
- Environment: worktree path and retro inbox ignored; no versioned home ignored (these three are
  `doctor`'s); agent worktrees excluded from watchers; scratch convention; cross-model adversary skill.
- Drift: pointers and index lines (what `doctor`'s `pointers` cannot see: a pointed-at section that moved);
  finished work left in `hex.md › Memory`;
  federation pointers and back-pointer slugs; workflow fork stamps against the installed hex version.

Produce a gap report, one line per item: found, missing or drifted. This step writes nothing.

### 2. Fill gaps, with consent

For each gap, propose the matching block from
[`audit.md`](references/audit.md#best-practice-blocks) and a destination, as a wizard question. The
assembled set prints as one diff before the write.

Rule of thumb for the destination: knowledge useful to any agent goes to project context; knowledge only
the swarm reads goes to `hex.md › Preferences`
([`memory.md` § Destination of knowledge](../hex-core/references/memory.md#destination-of-knowledge)).

- **Product knowledge** goes to project context, not swarm memory, because a copy there would drift from the source. Short facts become a section of the
  context file; a larger body gets a de facto home (`README`, `docs/`) or `.agents/product.md`, plus a
  one-line index entry. `hex.md › Pointers` records only where it landed.
- **Spec, discussions and goals homes** (conditional): propose an existing practiced location first, else
  the `.agents/` default as the last resort. Record each as a `hex.md › Pointers` row in the grammar of
  its `audit.md` item. A non-default spec ID marker is `Spec ID marker:` prose in `Preferences`. Offer
  the seed copy (spec: `assets/templates/spec.md` to `<home>/spec_<slug>.md`; discussions:
  `discussion.md` to `<home>/_template.md`, saying the underscore marks it as never a discussion; goals:
  none), copy only if absent. Resolution and containment are
  [`memory.md`](../hex-core/references/memory.md#location-and-resolution) and
  [`archive.md`](../hex-core/references/archive.md#destination-resolution); this step asks and records.
- **Selective test command and run-cost items**: propose a found command or setting for adoption by
  pointer with the matching block. Rows: `Selective tests:`, `Build jobs:`, `Hub files:`, `Fresh gate:`,
  `Full suite:`. A lock to remove or a carve-out line to add is project text: propose the exact edit as a
  diff, write it with consent only.
- **Commit and landing requirements**: propose a found requirement by pointer, and two Pointers rows for
  what only the swarm reads:

  ``- Forge: `<github|gitlab|none>` `<host>` — the project's forge, read by [`forge.md`](../hex-core/references/forge.md#which-forge).``
  ``- Target branch: `<branch>` — where feature branches land (/hex-finalize).``

  Propose the forge row only when detection is ambiguous, from the checked-in remote alone (`git remote
  -v`), never from a CLI auth probe, which would reach the network. Propose the target-branch row only
  where the trunk is not plainly `main`. Pair the proposal with the branch-protection recommendation: it
  is the one control enforced outside hex, so offer it even to a project that documents its requirements.
- **Series shape** (conditional): when the series-shape offer in `audit.md` fires, record the team's
  preference as prose in `Preferences`, not a config key, because nothing reads such a key. The trigger, the named alternative and the
  documented-convention defer are in the `audit.md` item.

After the apply consent, write each block into the chosen file. Replace a hex-authored block from a prior
run in place; leave content the user or another tool wrote alone. Declined items are noted as
still-missing in the summary; nothing is written without consent.

### 3. Templates (only if wanted)

Only when Step 1 found no documented conventions and no de facto scheme to adopt, and the user opts in as
part of Step 2: copy [`assets/templates/`](assets/templates/) (`plan.md`, `adr.md`, `discussion.md`,
`research.md`, `spec.md`) to a location of the user's choice, only if the target file is absent, because
an existing file is the project's. Document the location in the conventions block. This is a fallback,
not a default push: a project with its own templates keeps them and documents where they live.

### 4. Instantiate the model classes

Present the four classes of [`models.md`](../hex-core/references/models.md): `light`, `standard`,
`standard-high`, `deep`. Detect the harness (from the client running this skill, or ask when ambiguous)
and propose a literal `model` and an `effort` per class; `models.md` has the example mapping. Each class
becomes one agent definition in the client's agent directory (Claude Code:
`.claude/agents/hex-<class>.md`). Every spawn also sets `effort` explicitly, since several current models
default to medium.

```markdown
---
name: hex-<class>
description: hex worker, class <class>.
model: <literal model for the class>
effort: <effort for the class>
---
You are a hex worker. The spawn prompt carries your task; do that only.
```

Update an existing definition only in `model` and `effort`, after the diff; the user's other edits stay.
A per-role override is the `models.overrides` key, not a separate definition. Skipping this step is
fine: spawns then run the harness default and class escalation has no effect.

### 4½. Assemble the `Preferences` block, with consent

Gather every swarm-only choice into the one fenced `yaml` block that opens `hex.md › Preferences`
([placement](../hex-core/references/config.md#carrier-and-placement)), plus any candidate a prior run
left in `hex.md › Memory` ([upkeep](../hex-core/references/protocol.md#upkeep-step)). Key set, types,
defaults and effects are [`config.md`'s](../hex-core/references/config.md#key-vocabulary); do not
restate them. Write vocabulary v6: the block's first line is `# hex config, vocabulary v6. ...`, the
`models.*` leaves are `light`, `standard`, `standard-high`, `deep`, and there is no `review` key.

Offer only keys something reads. The wizard offers `adversary`, `models.*` and `models.overrides` (Step
4), `finder` when it detects a usable one, `limits.*`, `perspectives.*` (conditional), `research-axes` (conditional) and, through the fork flow
below, `workflows`. It does not offer the `tiers.*` keys: they are for hand-authored project tiers, and
the wizard keeps any the user wrote. `limits.max-workers` is `auto` unless the user sets an integer.
A usable finder is a review skill in the client's skill list that takes a level and a no-limit
argument (for example Claude Code's `code-review` with `--max-findings all`): propose `skill` and the
two argument strings of [`config.md`'s](../hex-core/references/config.md#key-vocabulary) example. An
existing project gains the line only when its owner accepts this diff.

Print the assembled block as one diff against the current state, with the Step 4 agent definitions in
the same diff, gated by the wizard's apply consent. On consent, write both. After the write run `hex
config check --json`: a new `error` is a defect in this write, so report it and offer the fix. On decline,
leave `Preferences` as it is and list it as still-missing in the summary. An unconfigured project writes
nothing: empty is normal and the shipped defaults apply.

### 5. Bootstrap `.agents/memory/hex.md`

Write or update the file per [`memory.md`](../hex-core/references/memory.md). `Preferences` is already
written by Step 4½; this step covers the other two sections.

- **`Pointers`** is a cache seeded from Step 1: where verification and the selective test command are
  documented, where conventions live, the doc and product homes, the discussions and goals homes when
  resolved, key architectural rules, any worktree-path deviation, the constitution (optional), and the
  run-cost rows. Pointers only, never copies, because a copy drifts.
- **`Memory`** stays empty at bootstrap; the orchestrators maintain it.

On a re-entrant run update only what Step 1 found drifted or the user changed in Steps 2 to 4½. `Pointers`
and `Memory` are skill-managed: a re-run re-points drifted pointers, moves finished `Memory` entries to the
archive after the consent of its audit item, and touches nothing else. A missing `hex.md` is normal; every hex skill falls
back to its shipped defaults.

### 6. Discovery note (optional)

For a client that does not load project context ambiently, or on request, write the 3-line
marker-fenced pointer block of [`audit.md`](references/audit.md#best-practice-blocks) into the context
file. It points only and does not copy from `hex.md`, because a copy drifts. On a re-run, replace the block between the markers.

### 7. Summary

Three short lists: what was audited (pass or gap per item), what was written and where (file and
section), what was proposed but skipped (declined, or not applicable). Deprecated keys the block still
carries are listed here. Then run `hex handoff --mode hex-init --json` and print its three `lines`
verbatim after the summary.

## Workflow forks (`/hex-init workflows`)

A workflow fork is a project-authored tier file that redirects an orchestrator's phase plan. The file
format, stamp and checks are [`config.md` § Workflows](../hex-core/references/config.md#workflows); this
flow creates and tracks the files, asking through the wizard.

1. **List** the forkable skill and tier pairs (the orchestrators that ship tier files, times the five
   tiers) with each one's shipped phases, and mark `[forked]` where `config resolve` shows a
   `workflows.<skill>.<tier>` value.
2. **Fork.** Copy the shipped `hex-<skill>/tier-<tier>.md` to `.agents/workflows/<skill>-<tier>.md`,
   prepend the header table derived from its phases, and stamp it `Forked from hex-<skill>/tier-<tier>.md
   @ hex <version>`. Do not overwrite an existing fork, because it holds the user's edits.
3. **Edit.** The user edits the copy: delete a phase row and its section, add a role, re-point an edge.
4. **Diff, consent, write.** Print the diff by cell, not only by phase: added, removed and re-pointed
   rows, and `Roles` and `Count` deltas inside a kept phase, each against the file the stamp names. A
   narrowed `Roles` cell (dropping `reviewer:security` from a kept review phase) must show here: it is
   the human's one look before the fork is wired in, and the consent backstop for the security-reviewer
   invariant. Take the apply consent, write the `workflows.<skill>.<tier>` pointer into the block, then
   run `hex config check --json` and report the fork's `workflow-1` to `workflow-7` items.
5. **Drift on re-audit.** A stamped version older than the installed one is reported with the drift
   block of `audit.md`, showing what changed in the shipped tier file. The fork is not merged and not
   rewritten, because it is the project's file.

## Re-entrancy

Every property above holds on every run. Step 1 re-audits, templates are copied only if absent, and
marker-fenced blocks replace in place. There is no separate reconfigure flow.

**The `Preferences` block is user-owned; a re-run leaves it untouched, because the user owns it.** The `hex.md` section skeleton,
seeded pointers and marker-fenced blocks regenerate; the yaml block does not. Keys the user did not touch
keep their values, comments and order. The wizard rewrites only the keys its diff named, changing a value
in place with that line's quoting, and appends a new key in the style of the
[complete example](../hex-core/references/config.md#complete-example). A key a later hex version dropped
from the vocabulary is reported deprecated in the summary and left in place, because hex has no code
layer that can safely rewrite a user-owned block. When the block carries a key in both the nested and the
flat spelling, surface the `config resolve` warning (its `Error:` and `Fix:`) and leave both spellings.

## Structure

- `SKILL.md`: this flow.
- [`references/audit.md`](references/audit.md): the audit checklist and the best-practice block templates.
- `assets/templates/`: the fallback `plan.md`, `adr.md`, `discussion.md`, `research.md`, `spec.md` of
  Step 3, and `goal.md`, which only `/hex-loop` instantiates.

The reference links resolve when `hex-core` is installed alongside this skill; if it is not:
`grim add ghcr.io/michael-herwig/arcana/hex-core:latest`.

## Arguments

A positional concern narrows the run to one area: `verification`, `conventions`, `worktrees`, `models`,
`templates`, or `workflows` (the [fork lifecycle](#workflow-forks-hex-init-workflows)). Omitted, the
full flow runs.

Two flags drive the non-interactive twin:

- `--yes` accepts every recommendation the audit produces and writes the diff the wizard would show.
- `-d key=value` (repeatable) sets one config key, for example `-d limits.max-workers=6 -d
  adversary=nox-review`.

The twin engages when there is no TTY, when any `-d` is given, or when `CI` is set. A refusal still
pairs `Error:` with `Fix:` and lists the accepted values inline so the correction can be pasted
(`Error: -d adversary=nope unknown. Fix: accepted: <skill-name> | none`).

$ARGUMENTS
