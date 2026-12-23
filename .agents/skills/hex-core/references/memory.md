# .agents/memory/hex.md — Swarm Memory

The AI-maintained memory file for the hex bundle. An LLM reads it whole;
the spine reads only the Pointers rows, the config block and the
`Active plan:` bullets. So it is one small markdown file, structured by plain
headings and maintained by the skills themselves. It holds **cached pointers,
swarm preferences and active state — never the only copy of project truth.**

## Location and resolution

The file lives at `.agents/memory/hex.md`. To find it, **search
upward from the current working directory** (like `.git`). A **missing
file is normal** — skills fall back to their shipped defaults and suggest
`/hex-init` to create one. Each arcana bundle keeps its own file under
`.agents/memory/<bundle>.md`; hex owns `hex.md` and its
[archive](#what-leaves-memory) outright — no section sharing across bundles,
and therefore no marker fences: plain headings are enough, skills edit
sections in place by heading.

The ancestor directory `.agents/` (e.g. `plans/`, `research/`) is
the default artifact home, used only when project conventions do not name
a better one; `.agents/workers/` may hold project-local worker
personas (same format as hex-core's `workers/` files), folded in via
spawn-selection precedence
([`protocol.md`](protocol.md#spawn-selection-precedence)).

### Federation satellites

When a change spans sibling git repos, one repo is the **lead** — it
holds the plan and the `Federation:` pointers under `## Pointers` — and
the others are **satellites**. Running a hex orchestrator from a
satellite's own cwd resolves the *satellite's* memory by the upward
search above (nearest-wins, ancestors never merged), so it silently
picks up a different active plan and different verification than the
one the change actually belongs to. That split brain is converted into a
**halt**, and this section is its single definition site.

**Back-pointer grammar.** `/hex-execute` writes one bullet under
`## Pointers` in each satellite's own `hex.md`, lazily at first satellite
worktree creation for a plan (creating the file holding only this bullet
if the satellite had none):

```markdown
- Federation lead: `../acme` — this repo participates as satellite key
  `mirror` for plan(s): `acme-lib-v050`. Run hex orchestrators from the
  lead, not here.
```

The trailing **plan-slug list is part of the grammar, not decoration**:
it is what makes removal (the **Removal lifecycle** below) decidable and what tells a human reading
the satellite why it is locked. A slug is appended on first worktree
creation for that plan; the list never holds duplicates. The bullet is
written into the satellite's **main checkout working tree** and left
uncommitted — memory resolution reads the filesystem, not git, so the
guard is live the instant the file is written and never waits on a branch
landing.

**The refusal.** Every orchestrator, in its resolve-memory step,
**halts** if the resolved `hex.md` carries a `Federation lead:` bullet,
and prints:

```
Error: this repo is a federation satellite (key `mirror`) for active
       plan(s) `acme-lib-v050`; its swarm memory is not the plan's memory.
Fix:   cd ../acme && claude --add-dir <this repo> …   # then re-run
       (or, if that plan is finished, delete the `Federation lead:`
        bullet from this repo's hex.md — see Removal lifecycle below)
```

This is the only home of that text; the orchestrators link here.

**Scope, and the one exemption.** The halt fires on the bullet's
presence, unconditionally, for `/hex-plan`, `/hex-execute`, `/hex-review`
and `/hex-architect` — a satellite mid-federated-change must not
accumulate a second, competing active plan. **`/hex-finalize` is inside the
halt too**: it resolves no plan, but it rewrites and force-pushes a branch
that may be a row in a lead's `Repos:` ledger.
A hex skill that is not an orchestrator — one that resolves no
plan, writes no plan or federation state, **and performs no act on a git
remote or forge** (the act set `finalize.md` enumerates) — sits
**outside** the halt rather than exempt from it; today those are
`hex-discuss`, whose memory writes are limited to the post-gate
hand-off line and promotion candidates, and `hex-retro`,
whose only memory writes are its candidate lines. Those
writes land in whatever memory file the ordinary upward search resolves —
in a satellite, that repo's own — and are **advisory**: no federated run
reads a satellite's `hex.md` (§ Destination of knowledge › "One `hex.md`,
the lead's").
**`/hex-init` is exempt** rather than outside, because it *does* write
federation state — the `Federation lead:` bullet removal below is its
own: it writes no plan, resolves no active-plan pointer, and must stay
runnable so a satellite can be audited (and so that removal can be
offered). The two escape hatches are both printed in the `Fix:` line:
relaunch from the lead, or delete the bullet. **Halt, never degrade** — a
satellite with *no* memory file is the benign case: upward search finds
nothing, the run falls back to shipped defaults with no active-plan
pointer, so it stops and asks for a target. Visible, not silent.

**`/hex-finalize` prints its own `Fix:`.** The `Fix:` block above
tells the reader to relaunch from the lead, and for finalize that is a
wrong-repo action — re-running it there finalizes *the lead's* branch, not
this one. Its halt prints instead:

```
Error: this repo is a federation satellite (key `mirror`) for active
       plan(s) `acme-lib-v050`; /hex-finalize is single-repo, and this
       branch may be a row in the lead's `Repos:` ledger.
Fix:   finalize this branch by hand — the recomposition and the push are
       yours until federated finalize exists. Keep a backup ref before
       the rewrite and pin your own `--force-with-lease`. Do not re-run
       from the lead; that finalizes the lead's own branch, not this one.
```

**Two residual limits.** The halt keys on a bullet that a virgin satellite
lacks and that the user may delete, so for finalize it is a heuristic, not a
guarantee. The structural invariant (**Fail-closed by construction**, below)
reads the *plan*, which is terminal by the time finalize runs, so it is no
second check here.

**Removal lifecycle.** The bullet is a **lock on running hex
locally in a satellite**, so it expires with the plan that justified it:

- **Remove:** `/hex-execute`'s upkeep step removes a plan's slug from
  every participating satellite's bullet when that plan reaches State
  `done` — which for a federated plan requires every repo confirmed
  landed, so the lock outlives the broken-integration window rather than
  expiring inside it. The delete-when-empty / delete-file-if-sole cascade
  that follows is defined in full in
  [`protocol.md` § Upkeep step](protocol.md#upkeep-step).
- **Also removed** when a plan is abandoned: `/hex-init` in a satellite
  offers removal for any slug whose lead-side plan no longer exists, or
  exists with State `done`, resolving the lead by the bullet's own path —
  the re-audit shape already used for stale pointers.
- **Manual removal is always legitimate** — deleting the bullet by hand
  is supported and printed in the `Fix:` line; the bullet is
  skill-managed, never authoritative, and the worst case of removing it
  early is the pre-guard status quo, which the next federated run
  repairs.
- **Never** removed silently as a side effect of anything else, and never
  rewritten to point at a different lead: a satellite that would need two
  leads is a design smell, so a second `Federation lead:` bullet naming a
  different lead **halts** at the pre-flight.

**Fail-closed by construction.** The back-pointer cannot be the
guarantee, because it is written by the very execution it guards — a
**virgin** satellite (a fresh clone, a second machine, the first run ever
launched there) carries none. The load-bearing invariant is structural
instead: **a run is federated only if its own resolved `hex.md` carries
at least one `Federation:` bullet.** Satellite paths resolve from exactly
one place — the lead's `## Pointers` — so a run without those bullets
cannot name a satellite at all; it is an ordinary single-repo run.
Therefore a plan carrying a `Repo` column, executed or reviewed by such a
run, **halts**:

```
Error: this plan is federated (`Repo` column: `.`, mirror, mcp) but this
       run resolved no `Federation:` pointers — it cannot address those
       repos and must not execute a partial plan.
Fix:   cd <lead> && claude --add-dir <satellite> …   # run from the lead
```

Every `Repo` value must additionally resolve to a declared key, or halt
with the same pair — no key, no path, no write. The back-pointer bullet stays
as the earlier refusal, which names the lead, and as the lock marker the
removal lifecycle collects; it is a diagnostic, not the guard. Where the two
disagree, the `Federation:` pointer rule is the invariant.

**Vacuous when absent.** No `Federation:` bullet and no `Repo` column
trips none of this: a single-repo project resolves memory exactly as
described above and behaves byte-identically.

## The three sections

Sections are heading conventions, not a schema. Skills read the whole
file (small by contract) and edit sections in place, respecting the
ownership column. Other hex files reference them as `hex.md › Pointers`,
`hex.md › Preferences`, and `hex.md › Memory`.

| Section | Holds | Owner |
|---|---|---|
| `## Pointers` | Cached locations discovered from project context, plus: where verification is documented, where the selective test command is documented, where spec/plan/ADR conventions live, doc and product-knowledge homes, key rule files, any worktree-location deviation from the default, the constitution / governing-principles location (optional), and the run-cost rows **`Build jobs:`** (one build's parallel jobs), **`Hub files:`** (lockfiles, baselines, goldens a pipeline never commits), **`Fresh gate:`** (the no-cache switch the release gate uses) and **`Full suite:`** (the CI workflow or job that proves the full suite on the pushed head; absent means both gates run the full documented verification locally) — pointers the project documents, never measured values — and the conditional **`Forge:`** row (`github | gitlab | none`, optional host; absent means the forge is detected from the remote host, [`forge.md` § Which forge](forge.md#which-forge)). All of these are cache like every other entry here, never authoritative, under this row's ownership rule; [Staleness](#staleness) re-detects first and fails closed only if re-detection finds nothing. **Federation** pointers to sibling repos, when a change spans them — one bullet per satellite in the **lead** repo, fixed grammar `- Federation: <key> → <path> (<remote>); verification documented in …`: the `<key>` is the plan table's `Repo` value (the lead is `.` and is **never** listed), `<path>` is lead-relative (absolute permitted), `<remote>` is identity only (hex never clones, fetches, pulls or pushes), and the verification clause is a **pointer, never a command literal** — unlike an own-repo verification pointer it does not cache the satellite's command. Vacuous when absent. The goals home (`Goals:`, recorded by `/hex-init`) — where `/hex-loop` writes its per-run goal files. The reviews home (`Reviews:`, default `.agents/reviews/`) — where `/hex-review` writes the review record of a branch target ([`record-blocks.md`](record-blocks.md#the-review-record)). **`Retro siblings:`**, checkouts whose harness friction `/hex-retro` also folds here; only the user names them. | **Skills** — a self-managed cache. Never authoritative: on conflict, project context wins; a stale pointer means re-detect and re-point (upkeep step), never wrong behavior. |
| `## Preferences` | The instantiated model matrix (literal names) and per-cell overrides, the cross-model adversary skill, limits (max-workers, loop rounds, adversary-timeout), always-on perspectives / research axes, and the `Goal loop:` prose hint, read only by `/hex-loop` (grammar: [its SKILL.md](../../hex-loop/SKILL.md#preferences-hint)). | **User** — written by `/hex-init` with consent; orchestrators read it, never edit it. |
| `## Memory` | Active state only: one `- Active plan:` bullet per plan in flight, one line per hand-off nobody has picked up, and candidate lines waiting for `/hex-init`. | **Skills** — updated during runs, emptied by [§ What leaves Memory](#what-leaves-memory). |

**Config carrier.** `## Preferences`'s first content, when present, is one
fenced ` ```yaml ` block; prose bullets continue below it and still carry
nuance the keys cannot. A missing file, section, or block is **normal** —
shipped defaults apply. The block is written **only by `/hex-init` with
consent**; orchestrators read it and never write it. The key vocabulary,
defaults, and merge rules it carries are defined in
[`config.md`](config.md), not here — a project with no block costs a run
nothing to skip.

### What leaves Memory

Every run reads `hex.md` whole, so an entry that is over leaves `## Memory` in
the [upkeep step](protocol.md#upkeep-step) of the run that ends it, or of the
next run that notices:

- **A finished plan leaves nothing.** The run that writes the terminal state
  deletes every line about the plan. Its Status block, its `Folded:` receipt,
  the ADR and git are the record; review history, gate counts and commit ids
  belong there and are not copied here.
- **A hand-off** goes when its plan, ADR or goal exists, **a candidate** when
  `/hex-init` has put it to the user.
- **A lesson moves.** One that any agent needs goes to project context
  ([§ Destination of knowledge](#destination-of-knowledge)). Any other is one
  bullet at the end of `.agents/memory/hex-archive.md`:
  `- <date> · <plan or record path>: <lesson>`. No run reads that file by
  default; search it when a question about the past comes up.
- **An oversized file** is brought down once by `/hex-init`
  ([audit item](../../hex-init/references/audit.md#hexmd-holds-active-state-only)).

## Example file

```markdown
# hex — swarm memory

Maintained by the hex skills. Small by contract: pointers and
preferences, not copies. Team-shared — commit it.

## Pointers

- Verification: `README.md` › "Checks" — run `make check` before any merge.
- Plan / ADR conventions: decisions in `docs/decisions/` (MADR format),
  plans in `docs/plans/`. Shipped hex templates are the fallback only.
- Spec home: `docs/specs/` — the fold-back target; ID marker: see
  Preferences › Spec ID marker.
- Product knowledge: `.agents/product.md` (indexed from `CLAUDE.md`).
- Key rules: `CONTRIBUTING.md` › "Conventions"; code under `src/auth/**`
  is security-sensitive.
- Worktrees: default `.agents/worktrees/`.
- Retro: `.agents/retro/`; owner /hex-retro. Which of these git tracks:
  [§ Version control](#version-control).
- Build jobs: `4` — live pipelines × jobs per pipeline stay within it.
- Hub files: `Cargo.lock`, `tests/golden/` — regenerate at integration only.
- Fresh gate: `make check CACHE=off`.
- Constitution: `docs/constitution.md` (optional — plans are gated
  against it when present; gate skipped silently when absent).
- Federation: `mirror` → `../acme-mirror`
  (`https://github.com/acme-sh/acme-mirror.git`); verification documented in
  its `CLAUDE.md` › "Verify" — a pointer, not the command (contrast the
  Verification bullet above, which caches `make check`).

## Preferences

- Models (instantiated for this harness): `standard` → Sonnet,
  `deep` → Opus. Override: builder:implement → `standard-high`.
- Cross-model adversary: `codex-adversary` skill.
- Limits: max-workers 6, loop-rounds 2, adversary-timeout 3 (below the
  default, so it lowers the stall window).
- Always-on perspectives: security review mandatory under `src/auth/**`.
- Research axes of interest: registry ecosystems, OCI spec evolution.
- Spec ID marker: `^#{1,6}\s+(C|S)-[0-9]+\b` (body = heading to next
  heading of same or shallower depth) — user-owned; only `/hex-init`
  writes it, a run never edits it.

## Memory

- Active plan: `docs/plans/2026-07-add-export.md` (phase: Implement).
- Discussion handed off: `.agents/discussions/cache.md` → architect.
```

## Editing rules

- **Ownership per section** (table above): skills edit Pointers and
  Memory freely as part of their flow; Preferences changes — including its
  fenced `yaml` config block ([`config.md`](config.md)) — only through
  `/hex-init` with the user's consent; orchestrators read the block, never
  write it.
- **Keep it small — pointers, not prose dumps.** If a section wants to
  grow, move the content into a file under `.agents/` (or a
  project doc home) and point at it.
- **Team-shared: it belongs in version control**, like every hex
  artifact. [§ Version control](#version-control) lists what git tracks
  and the two paths it ignores.

## Version control

The single definition site for which hex paths git tracks. Every path
hex writes is in this table; a home that project context or Pointers
moves keeps its row, so the Git column follows the home, not the default
path.

| Path (default) | Holds | Git |
|---|---|---|
| `.agents/memory/hex.md`, `.agents/memory/hex-archive.md` | this file (Pointers, Preferences, Memory) and the [lessons of finished work](#what-leaves-memory) | versioned |
| plans home (`.agents/plans/`) | plans with their Status blocks — the archive, in place ([`archive.md`](archive.md#plan-archive)) | versioned |
| spec, ADR and research homes (`.agents/specs/`, `.agents/adrs/`, `.agents/research/`) | specs (the fold target), decisions, research artifacts | versioned |
| discussions home (`.agents/discussions/`) | `/hex-discuss` artifacts | versioned |
| goals home (`.agents/goals/`) | `/hex-loop` goal files | versioned |
| reviews home (`.agents/reviews/`, Pointers `Reviews:`) | `/hex-review` review records, one per branch ([`record-blocks.md`](record-blocks.md#the-review-record)) | versioned, on the feature branch; the caller commits |
| `<Retro: home>/ledger/` and `<Retro: home>/reports/` (default home `.agents/retro/`) | consolidated findings and retro reports | versioned |
| project configuration `/hex-init` provisions, at the paths project context or Pointers name (defaults `.agents/product.md`, the seeded templates, `.agents/workers/`, `.agents/workflows/`) | product context, templates, personas, workflow forks | versioned |
| worktree path (default `.agents/worktrees/`) | `/hex-execute`'s transient pipeline checkouts | **ignored** |
| `<Retro: home>/inbox/` (default `.agents/retro/inbox/`) | raw friction entries, its `consumed/` and `rejected/`, `.mine-state.json` | **ignored** |
| per-run scratch root (Pointers `Scratch:`) | a run's transient files | outside the repo |
| `<git common dir>/hex/tracks/` | a goal loop's track reports ([`tracks.md`](tracks.md#track-report)) | run file, outside the repository; where agents cannot write it, see [`tracks.md`](tracks.md#levels) Client limit |
| `<git common dir>/hex/queue/` | a goal loop's decision records ([`queue.md`](queue.md#the-record)) | run file, outside the repository, never committed |
| `<git common dir>/hex/spend/` | the opt-in `hex statusline` reading of the goal session ([`queue.md`](queue.md#spend)) | run file, outside the repository, never committed |
| `<git common dir>/hex/console/` | the console's comments, inbox items and registrations, written by `hex mcp` only | run file, outside the repository, never committed |
| `console-prefs.json` and `idle-probe.json` under `<user state dir>/hex/` | the console's preferences and a local idle-probe result | run file, outside the repository, never committed |

- **Exactly the two ignored rows are hex's to ignore.** The project's
  ignore file names the worktree path and the retro inbox (the block
  `/hex-init` proposes:
  [`audit.md` § hex ignore block](../../hex-init/references/audit.md#hex-ignore-block)).
  The block's two literal lines, `.agents/worktrees/` and
  `.agents/retro/inbox/`, are the defaults: with a worktree path or retro
  home moved through Pointers, the lines name those homes instead.
  `hex retro` also writes `<inbox>/.gitignore` with `*`, so the inbox stays
  ignored before that line exists; a tracked inbox entry is skipped as
  planted.
- **Never ignore a versioned row** — not `.agents/` wholesale, not one
  home such as `.agents/plans/`, not a pattern that matches its files.
  Later runs and teammates read them from version control: the fold's write
  lands with
  `git add <spec-path> <plan-path>`, `/hex-loop` commits its goal file
  first, and an in-flight discussion is shared once committed.
- **Uncommitted is not ignored.** `/hex-review` and `/hex-retro` never
  commit, and the modes below commit only on an explicit ask, so what they
  write stays uncommitted until the change that lands the work commits it.
  To keep an artifact out of a change, leave it uncommitted or commit it on
  its own — never add an ignore line for it.
- **An artifact mode commits its own artifacts, on an explicit ask, and
  never pushes.** `/hex-plan`, `/hex-architect` and `/hex-discuss` each
  commit exactly the artifacts they wrote in this run, staged by name and
  nothing else: for `/hex-plan` the plan and any ADR or spec file it wrote,
  for `/hex-architect` the ADR or system design, for `/hex-discuss` the
  discussion artifact it kept — each with the research artifacts the run
  persisted. The commit is the run's last act, after its upkeep. The ask is
  a line in the invoking brief — a `/hex-loop` brief for a planning,
  architecture or execution run carries it
  ([`goal-prompt.md`](../../hex-loop/assets/goal-prompt.md), the hygiene
  line) — or the human's own words in the invocation, or, for
  `/hex-discuss`, the explicit yes at its restate-gate, which names the
  commit. Without the ask a mode commits nothing and its artifacts stay
  uncommitted. A run's upkeep writes to `hex.md` and its archive join the
  commit only when the file was clean when the run began; otherwise they stay
  for the human,
  so an edit of theirs is never swept in.
- **Later writes on a plan.** `/hex-execute` and `/hex-review` change the
  plan's Status block, and `/hex-review`'s fold adds the resolved spec file
  and the plan's receipt. On the same ask, `/hex-execute` commits them:
  after the review's exit round and its upkeep, it stages the plan and the
  files that round wrote by name and commits them before it hands off to
  `/hex-finalize`, which then starts on a clean tree. `/hex-review` itself
  never commits. Without the ask nothing here is committed, and a fold
  stays for the human's `git add`, where finalize's halt names it.
- **`/hex-init` audits both directions:**
  [worktree path](../../hex-init/references/audit.md#worktree-path-gitignored)
  and [retro inbox](../../hex-init/references/audit.md#retro-home-gitignored-conditional)
  ignored, and [no versioned home ignored](../../hex-init/references/audit.md#versioned-hex-homes-not-ignored).

## Destination of knowledge

Every fact hex learns has exactly one home — it is never duplicated,
because a second copy drifts:

- **Useful to any agent or human** (how to verify, spec/plan/ADR
  conventions, product identity, worktree location) → **project
  context**. Short facts go straight into the client's context file
  (CLAUDE.md / AGENTS.md / project rules) as a section; larger bodies get
  their own doc — a de-facto home when one exists (`docs/`, README), else
  a provisioned file such as `.agents/product.md` — plus a **one-line
  index entry in the context file** so every agent discovers it
  ambiently. `/hex-init` provisions both, with consent.
- **Only the swarm consumes it** (model overrides, the adversary skill,
  limits, perspectives, research axes) → **`hex.md › Preferences`**.
- **Where things live** (locations discovered from project context) →
  **`hex.md › Pointers`** — a cache the skills maintain themselves so a
  run doesn't re-discover the repo; never the truth, always re-pointable.
- **Run state** → **`hex.md › Memory`**, while it is active. A lesson only the
  swarm needs → [the archive](#what-leaves-memory).
- **In-flight discussion state** → **the discussion artifact**, never
  `hex.md`. `hex.md` holds pointers, not prose (§ Editing rules — "keep it
  small"), and a discussion is prose by nature; `hex.md › Memory` records
  only the hand-off line and the promotion candidate a drain leaves behind.
  That candidate is proposed into **project context** by the next `/hex-init` **re-audit**,
  with consent ([§ Staleness](#staleness)) — the route for *project*
  knowledge. Destination is what separates it from
  [`protocol.md` § Upkeep step](protocol.md#upkeep-step)'s route for a
  surfaced *preference*, which is bound for `hex.md › Preferences`.

Product identity (what the product is, who uses it and where, related
repositories, research keywords, comparable tools) is project knowledge,
not swarm knowledge: it lives in the README / product doc / provisioned
product file, and `hex.md › Pointers` merely records where. Researchers
and reviewers follow the pointer.

**One `hex.md`, the lead's.** When a change spans repos, a
federated run resolves **exactly one** memory file — the **lead's** — and
the satellite halt ([§ Location and resolution](#location-and-resolution) ›
Federation satellites) guarantees no run ever resolves a satellite's. So
the destinations above keep their single owner unchanged across the repo
boundary: the lead's `Preferences` (model matrix, adversary, perspectives,
`max-workers`), the lead's `Pointers`, and the active-plan pointer in the
lead's `Memory` are the lead's **exclusively**. A satellite's own copies
are never read, merged, reconciled or ranked — there is **no cross-repo
merge, precedence or nearest-wins rule**; the single upward search of
§ Location and resolution is unchanged. A satellite's own verification and
project rules are not swarm knowledge: they are read from **that repo's
project context** by explicit `Read`, never assumed from ambient context
and never from its `hex.md`.

## Staleness

Keeping memory true is made cheap rather than impossible:

- **Pointers, not copies.** A stale pointer degrades to "re-detect and
  re-point", never to wrong behavior — which is why this file holds
  locations, not contents.
- **Verify on consumption.** A skill that acts on a Pointers entry first
  checks the target still exists and still covers what the pointer
  claims. On a miss it re-discovers from project context, **updates the
  pointer in the same run**, and proceeds — stale memory is recognized
  and repaired where it is found, never silently trusted or deferred.
- **Per-run upkeep.** Each orchestrator's final phase re-points any
  remaining Pointers drift this run revealed and updates Memory (see the
  upkeep step in [`protocol.md`](protocol.md#upkeep-step)). Portable —
  part of the flow, no hooks.
- **`/hex-init` re-audit.** Re-entrant runs re-verify that each pointer
  and each context-file index line still resolves, report drift, and fix
  it with the user's consent.
