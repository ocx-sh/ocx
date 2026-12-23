# hex-init Audit Checklist

The checklist `/hex-init` runs in Step 1, and the copy-ready blocks it proposes in Steps 2 and 6.
Each item names what to look for, where, and what "documented" looks like. A project passes an item
only when that concrete bar is met. Items that `hex doctor`, `hex config check` or `hex
config resolve` decide are stubs: the call is the check, the stub keeps the fix.

## Audit items

### Verification documented?

- **Look for:** how to build, test and lint the project.
- **Where:** the project-context file(s), or a doc they point to (README, CONTRIBUTING.md, `docs/`).
- **Documented looks like:** a runnable command or short named set, stated explicitly ("run `make
  check`"), reachable from project context. "There is a test suite" does not count.
- **De facto discovery:** scan CI workflows, `Makefile` / `Taskfile.yml` / `justfile` targets and
  package-manifest scripts. A found command is proposed for adoption via pointer; do not invent one.

### Selective test command documented?

- **Look for:** a command that runs the tests a change affects, named beside the full one.
- **Where:** project context and checked-in files. No network read.
- **Documented looks like:** a runnable template with placeholders, such as `nx affected -t test
  --base={base}`, `pytest --testmon` or `npx jest --findRelatedTests {files}`. Not "we use Nx".
- **De facto discovery:** `nx.json` or `turbo.json`, a `.testmondata` entry in `.gitignore`, an
  `affected`-shaped CI job. Adopt via pointer; only what the user consents to record is what hex
  runs ([`verify.md`](../../hex-core/references/verify.md)).

### Single-build job count recorded?

- **Look for:** one build's parallel-job setting, the budget live pipelines share.
- **Where:** build configs (`.cargo/config.toml` `jobs`, `make -j`, `bazel --jobs`, `ninja -j`,
  `pytest -n`) and `hex.md › Pointers`.
- **Documented looks like:** a `Build jobs: <n>` row. Where nothing is configured, record `unset`;
  propose a number only with consent. The tool's default (all cores) counts only when the user confirms.

### No worker-side build locks?

- **Look for:** an instruction or script that makes a worker wait: a build lock, a semaphore, a
  "take the heavy slot" step, a serialized wrapper around build or test.
- **Where:** project lessons (`.agents/memory/hex-archive.md`, `.agents/` lessons, shared worker briefs), project
  scripts and task wrappers (`flock`, lock-directory loops, `*lock*` tasks).
- **Clean looks like:** none, or the exclusive tool runs at the orchestrator's gates only. A step that
  needs one hands it to the orchestrator and returns.
- **Fix:** propose the exact reword or removal as a diff; write it only with consent.

### Verify-before-commit lines carry a hex-run carve-out?

- **Look for:** always-on lines telling every agent to run the full verification before committing;
  commit hooks (hex commits with `--no-verify`).
- **Documented looks like:** each such line says a hex run is the exception, because the run's
  integration and release gates satisfy it. Without that, the line reaches every subagent and puts the
  full gate on every step.
- **Fix:** propose the one carve-out sentence (see the blocks below) as a diff; consent-gated.

### Scoped commands that escalate to full?

- **Look for:** a selective or "affected" command that falls through to the full suite on some input
  (a shared crate, a lockfile, a config touched). **Where:** the task runners and scripts behind the
  selective command.
- **Clean looks like:** the narrow command a step may use (one package, one file) never escalates;
  escalation is confined to the gates.
- **Fix:** report it and propose naming the plain narrow command in project context; consent-gated.

### Hub / generated file list documented?

- **Look for:** files pipelines must not commit (lockfiles, baselines, goldens, generated schemas,
  snapshots) and the minimal command that regenerates each, with no dependency upgrade.
- **Documented looks like:** a `Hub files: <location>` row pointing at a list with the command per entry.
- **De facto discovery:** `Cargo.lock`, `uv.lock`, `package-lock.json`, `*.snap`, `golden/` or
  `baselines/` trees, files headed "generated" or "do not edit". Adopt via pointer.

### Release gate no-cache switch documented?

- **Look for:** the project's way to run the full verification fresh, with no cache; the release gate
  (`/hex-finalize`) runs it that way. **Where:** project context, CI config, task runners.
- **Documented looks like:** a runnable switch (a clean target, `--no-cache`, an env var) recorded as a
  `Fresh gate:` row, or an explicit "no cache in this project".

### Full suite proven by CI documented? (conditional)

Asked only when project context, CI config or the run history shows the full suite cannot run locally
(CI-only toolchains, a suite too long for a gate, failures by design outside CI).

- **Look for:** the CI workflow or job that runs the full suite on the pushed head, plus a documented
  [selective command](#selective-test-command-documented) to run locally in its place
  ([`verify.md` § Full suite proven by CI](../../hex-core/references/verify.md#full-suite-proven-by-ci)).
- **Documented looks like:** a `Full suite: <CI workflow or job>` row with the selective command beside
  it. Absent is the default and silent: both gates run the full verification locally. Never inferred
  from one slow run.

### Forge declared? (conditional)

Asked only when detection is ambiguous: the `origin` host is neither `github.com` nor `gitlab.com` and
neither CLI is signed in for it, or the project uses a forge or self-hosted instance the CLIs cannot
identify. **Look for:** which forge, and for a self-hosted instance its host
([`forge.md` § Which forge](../../hex-core/references/forge.md#which-forge)). **Where:** project
context, `git remote get-url origin`, a `Forge:` row. **Documented looks like:** a `Forge:` row
(`github`, `gitlab` or `none`, optional host), proposed with consent, never guessed from a URL path.

### Commit and landing requirements documented?

- **Look for:** DCO sign-off, signed commits, a commit-message convention; which suites are
  release-grade; which workflows are the release gate.
- **Where:** project context and checked-in files only. No network read: every forge read in hex lives
  inside `/hex-finalize`, behind its gate.
- **Documented looks like:** a named requirement paired with its enforcement point ("commits must carry
  `Signed-off-by`, enforced by the `dco` check"). A convention nobody enforces and a check nobody
  documented are both gaps.
- **De facto discovery:** commitlint-family configs (`commitlint.config.*`, `.commitlintrc*`,
  `cog.toml`, `.gitlint`), `CONTRIBUTING.md`, the dialect of the last ~20 non-merge commits. Adopt via
  pointer.
- **Recommend the control that holds:** protection on the target branch (restrict force pushes, require
  a pull request). It is enforced server-side, so it binds whatever any agent's prompt says. Recommend
  it even when commit requirements are documented.
- **Series-shape offer (conditional, consent-gated).** Only when discovery finds both axes undocumented
  (the default commit count per PR, and which test triggers a squash), offer to record the team's
  preference as prose in `hex.md › Preferences`. Name the alternative in the offer: without it,
  `/hex-finalize` ships a minimal bisectable series, one commit per user-facing change with riders
  split out. A documented convention wins and is not asked.

### Spec / plan / ADR conventions documented?

- **Look for:** where specs, plans and ADRs live and what format or template they follow.
- **Documented looks like:** a named location plus a named format ("plain markdown, no fixed template"
  counts). Silence does not.
- **De facto discovery:** `docs/adr*`, `docs/decisions*`, `docs/plans*`, `specs/`, an existing
  `.agents/` tree. Adopt via pointer; the shipped templates are the last resort.

#### Spec home documented (conditional)

Asked only when a plan carries an unresolved `## Spec Deltas` block (`Target: unresolved`) or the
conventions entry names plans and ADRs but no specs.

- **Proposal order:** an existing practiced location (the glob above, `docs/specs/`, `specs/`), else
  `.agents/specs/` as the last resort, with consent.
- **ID-marker question:** default heading shape or a project marker? A non-default answer is `Spec ID
  marker:` prose in `hex.md › Preferences` (user-owned; only `/hex-init` writes it).
- **Seed offer:** when the home is empty, copy [`spec.md`](../assets/templates/spec.md) to
  `<home>/spec_<slug>.md`, only if absent, with consent. Resolution and containment:
  [`archive.md`](../../hex-core/references/archive.md#destination-resolution).

### Discussions home documented (conditional)

Asked only when a discussion artifact exists or the user asks; hex never raises it first.

- **Proposal order:** an existing practiced location (`docs/discussions*`, `discussions/`), else
  `.agents/discussions/` as the last resort, with consent.
- **Recorded as:** ``- Discussions: `<home>` — pre-plan discussion artifacts (/hex-discuss).``
- **Seed offer:** when the home is empty, copy [`discussion.md`](../assets/templates/discussion.md) to
  `<home>/_template.md`, only if absent, with consent; say that the underscore marks it as never a
  discussion, so nothing scanning for a live one picks it up.
- Home resolution is [`memory.md`](../../hex-core/references/memory.md#location-and-resolution);
  containment is [`archive.md`](../../hex-core/references/archive.md#destination-resolution), whose
  path conditions bind every write under `<home>`.

### Goals home documented (conditional)

Asked only when a goal file exists or the user asks.

- **Proposal order:** an existing practiced location (`docs/goals*`, `goals/`), else `.agents/goals/`
  as the last resort, with consent.
- **Recorded as:** ``- Goals: `<home>` — per-run goal files (/hex-loop).`` `/hex-loop` reads the row
  and never writes it.
- **No seed offer:** only `/hex-loop` writes goal files, one per run, from
  [`goal.md`](../assets/templates/goal.md).
- Resolution and containment as for the discussions home.

### Goal-loop defaults recorded? (optional)

- **Look for:** a `- Goal loop:` prose hint in `hex.md › Preferences`, following the grammar of
  [`hex-loop/SKILL.md`](../../hex-loop/SKILL.md#preferences-hint), or an explicit note that the shipped
  defaults are accepted.
- **De facto discovery:** a note in `hex.md › Memory` or its archive of a hand-written goal prompt with a value it repeated
  run after run proposes the matching sub-item as Preferences prose, with consent. Prose, not a config
  key. Propose `issues:` only when the user asks for runs to open issues on this repo.
- No candidate and no hint: the item stays silent.

### Rules carry architectural context?

- **Look for:** rules stating module boundaries, invariants, a golden path, or security-sensitive paths,
  not only formatting or lint.
- **Documented looks like:** a rule that would change how a reviewer or architect reasons about a diff
  ("code under `src/auth/**` is security-sensitive"). Style-only rules do not count.
- **De facto discovery:** `CONTRIBUTING*`, `docs/`, design docs not linked from project context.
  Propose a pointer, not a rewrite.

### Product context documented?

- **Look for:** what the product is, who uses it and where it runs, related repositories, doc homes,
  research keywords, comparable tools.
- **Where:** a short section in the project-context file(s), or a product doc (README, `docs/`,
  provisioned `.agents/product.md`) reached from a one-line index entry in the context file.
- **Documented looks like:** a reader new to the repo can say in two sentences what it does and for
  whom, and name one comparable tool. Gaps become wizard questions: this is the one item whose answers
  usually cannot be discovered from the repo.

### Constitution / governing principles pointer? (optional)

A named file of binding decisions plans are checked against, in project context or cached in
`hex.md › Pointers`. Not a style guide. Absent is fine and the gate stays off
([`protocol.md#constitution-gate`](../../hex-core/references/protocol.md#constitution-gate)).

### Worktree path gitignored?

Checked by `hex doctor` (`ignore-local`). Fix offered: add the worktree path (default
`.agents/worktrees/`, or the path `hex.md › Pointers` declares) to the ignore file, as the [hex ignore
block](#hex-ignore-block) shows, with a diff and consent. Which hex paths git ignores is
[`memory.md` § Version control](../../hex-core/references/memory.md#version-control).

### Retro home gitignored? (conditional)

Checked by `hex doctor` (`ignore-local`), which probes `<retro home>/inbox/` only when the retro
home exists. Fix offered: add `<home>/inbox/` to the ignore file with a diff and consent. When a retro
home is in use, record it as one `hex.md › Pointers` row, ``- Retro: `<home>`; owner /hex-retro.``;
`/hex-retro` reads it and never writes it.

### Versioned hex homes not ignored?

Checked by `hex doctor` (`ignore-versioned`): one `git check-ignore` probe per versioned home
(`hex.md`'s directory, each artifact home, the retro ledger, `.agents/workers/`,
`.agents/workflows/`), on a path that does not exist, so a rule hiding only real artifacts counts. A
hit names its `<source>:<line>:<pattern>`. The usual source is an ignore line added to silence an
uncommitted plan instead of leaving it uncommitted; a wholesale `.agents/` line is the same defect.

- **Fix offered:** delete the matching line, or narrow it to the two local paths, with a diff and
  consent. Never add an un-ignore (`!...`) line: it keeps one path versioned and leaves the rule in
  place. A hit in `.git/info/exclude` or `core.excludesFile` is outside the repository: report it with
  its source and leave the file alone.

### Cross-model adversary skill installed?

- **Look for:** an installed skill whose `SKILL.md` frontmatter carries a `metadata` map with a
  `hex-adversary-scopes` key; whether `config resolve` shows an `adversary` value.
- **Where:** `grim status --format json`'s `items[]` (each entry's `outputs[]` lists installed paths;
  `outputs_pending[]` before install), the supported way to find install locations. Without grim, the
  client's skill roots (Claude Code: `.claude/skills/*/SKILL.md`, `~/.claude/skills/*/SKILL.md`).
  Frontmatter only: no network read, nothing executed.
- **De facto discovery:** a marker with no pin proposes `adversary: <skill-name>`, folded into Step 4½'s
  single diff. A user-typed pin is never overwritten or removed. A marker-less skill such as
  `codex:adversarial-review` is untouched.
- **Drift:** a pin naming a skill that is not installed is reported, not repaired: a dangling pin makes
  every adversary pass log a skip and no one sees why.

### Agent worktrees excluded from watchers and indexers?

- **Look for:** whether the worktree path is excluded from IDE file watchers, search indexes and other
  background indexers. An untracked worktree can still be watched and churned on.
- **Where:** `.vscode/settings.json` (`files.watcherExclude`, `search.exclude`), a JetBrains excluded
  folder, any file-watch or index config the project carries.
- **Documented looks like:** the worktree path in at least one exclusion list, or a note in project
  context that no watcher or indexer runs here. Silence does not count when an editor is known to
  index the repo.
- **Fix:** propose adding the resolved path to the exclusion config the project already has; never
  invent a watcher config for a project that runs none.

### Scratch / temp convention documented?

- **Look for:** where tools and scripts write transient files, and whether the project opted `HOME`
  into the per-run scratch redirect. **Where:** project context; the `Scratch:` row (the per-run root
  that `TMPDIR`, `XDG_CACHE_HOME` and `XDG_STATE_HOME` are redirected to by default).
- **Documented looks like:** a named scratch location, or "no convention, tools use their defaults".
  With the `HOME` opt-in, one line recording the consent.
- **`HOME` is not redirected by default:** redirecting it breaks every tool that reads real
  credentials from it (git identity, `gh` auth, registry tokens, ssh). Offer the opt-in, recorded as
  project-context prose with consent, for two reasons: a suite known to write to `$HOME`, and
  credential exposure to a verification command the project does not fully trust (hex runs it
  unattended and N-way concurrent, with read access to `~/.ssh`, `~/.config/gh`, `~/.aws`). Do not
  redirect `HOME` without that consent; do not propose it as the default.

### Existing `hex.md › Pointers` and index lines still resolve?

`hex doctor` (`pointers`) checks that each pointer naming a path exists. What stays here: a pointer
to a section (`CLAUDE.md › "Verification"`) still says what it claims, and each one-line index entry
hex seeded in the context file still resolves. A pointer to a moved or rewritten section is drift:
report it and re-point with consent, do not trust it silently.

### hex.md holds active state only?

- **Look for:** `## Memory` entries that are over by [`memory.md` § What leaves
  Memory](../../hex-core/references/memory.md#what-leaves-memory). `hex status --json` has each plan's
  `State`.
- **Fix:** one move, with a diff and consent. Append those entries word for word to
  `.agents/memory/hex-archive.md` under a dated heading, then delete them from `hex.md`. What stays:
  open plans, open hand-offs, candidates the user has not answered, and any entry you cannot place.
- **Merge:** branches append lessons at the same spot, so propose the `.gitattributes` line
  `.agents/memory/hex-archive.md merge=union`. Never set it for `hex.md`: it would merge
  `Preferences` conflicts silently.

### Federation pointers still resolve? (lead repos)

- **Look for:** in a repo whose `hex.md › Pointers` carries `Federation:` bullets, whether each
  satellite `<path>` exists and each verification clause still points at where that satellite
  documents verification. The `<remote>` is identity only and is never fetched.
- **Resolved looks like:** the path resolves and the clause still covers what it claims. A moved path
  or a missing verification target is drift: re-detect from the satellite's project context and
  re-point in the same run.

### Federation back-pointer slugs still live?

- **Look for:** in a satellite whose `hex.md › Pointers` carries a `Federation lead:` bullet, whether
  each listed plan slug names a live, unfinished plan in the lead. `/hex-init` is exempt from the
  satellite halt ([`memory.md` § Location and
  resolution](../../hex-core/references/memory.md#location-and-resolution)) so it can run this audit.
- **Where:** the bullet, and the lead repo it names; check each slug against the lead's plans and
  their Status `State` (`hex status --json` in the lead).
- **Resolved looks like:** every slug names a plan that exists and is not `done`. Offer removal for any
  that is absent or `done`; when the list empties, delete the bullet, and the file too if it held
  nothing else. A second `Federation lead:` bullet naming a different lead is a design smell: report
  it, never merge.

### Workflow fork stamps current?

`hex config check` covers each `workflows.<skill>.<tier>` pointer: the file exists, parses, and
carries a `Forked from ... @ hex <version>` stamp. What stays here: compare the stamped version with
the installed hex version (the spine cannot see it). An older stamp is drift: report it with the
[drift block](#workflow-fork-drift-report) and show what changed in the shipped tier file. Never
auto-merge or rewrite the fork; runs use it as-is, and fall back to the shipped file when `config
check` fails it ([`config.md` § Workflows](../../hex-core/references/config.md#workflows)).

## Best-practice blocks

Copy-ready templates `/hex-init` proposes for the gaps above. Fill the placeholders from what the
audit found; never paste them unfilled.

### Verification section

```markdown
## Verification
Run `<command>` before considering any change complete. Covers: <build |
test | lint - whatever it actually runs>. <Anything it doesn't cover, if
relevant.>
```

### Selective test command block

Extends the Verification section; proposed only when the audit found a selective command or the user
named one.

```markdown
Selective tests: run `<template, e.g. nx affected -t test --base={base}>`
for the tests a change affects; `<command>` still runs the full suite.
```

A `hex.md › Pointers` row records where it is documented:

``- Selective tests: `<location>` — where the selective test command is documented.``

### Run-cost rows

Four `hex.md › Pointers` rows, proposed from the run-cost items above and written only with consent:

``- Build jobs: `<n>` — one build's parallel jobs; live pipelines × jobs per pipeline stay within it.``
``- Hub files: `<location>` — lockfiles, baselines, goldens, with regeneration commands; pipelines never commit them.``
``- Fresh gate: `<command or switch>` — the no-cache full verification the release gate runs.``
``- Full suite: `<CI workflow or job>` — proves the full suite on the pushed head; the gates run the selective command locally.`` (only when the full suite cannot run locally)

When a verify-before-commit line has no carve-out, the sentence for project context is:

```markdown
In a hex run (a /hex-execute pipeline or step), the run's integration and
release gates satisfy "verify before commit"; commits use `--no-verify`.
```

### Spec / plan / ADR conventions block

```markdown
## Spec / plan / ADR conventions
- Specs and plans live in `<path>`, format: `<format>`.
- ADRs live in `<path>`, format: `<format, e.g. MADR>`.
- Shipped hex templates (`hex-init/assets/templates/`) are the fallback
  only, used when nothing above is documented.
```

### Constitution pointer block

```markdown
- Constitution: `<path>` (optional; plans gated against it when present).
```

### Product doc (provisioned)

A standalone product doc, written to a de facto home when one exists (`README`, `docs/`) or to a
provisioned `.agents/product.md`. No hex markers: it is ordinary project documentation.

```markdown
# Product
- What: <one or two sentences: what the product is>.
- Users: <who, and where it runs — local, CI, server, embedded>.
- Related repos: <repositories this product depends on or serves>.
- Docs / spec: <where the spec and user docs are maintained>.
- Research keywords: <terms researchers should search for>.
- Comparable tools: <tools solving the same problem>.
```

### Product index line (context file)

One line in the project-context file so every agent finds the doc; `hex.md › Pointers` records the same
location.

```markdown
Product overview: `<path/to/product-doc>` — what it is, who uses it,
comparable tools.
```

Short facts may instead live as a `## Product` section in the context file
([`memory.md`](../../hex-core/references/memory.md#destination-of-knowledge)).

### hex ignore block

```gitignore
# hex: only these two paths stay local (the defaults; a moved worktree path
# or retro home changes the lines). Everything else hex writes is versioned.
# Never add a line here to keep an artifact out of a change: leave it
# uncommitted.
.agents/worktrees/
.agents/retro/inbox/
```

Proposed by the worktree and retro items; with a declared worktree path or retro home, the lines name
those. Never `.agents/` wholesale and never one artifact home
([`memory.md` § Version control](../../hex-core/references/memory.md#version-control) has the full
table). The comment ships with the lines because it sits where the next edit happens.

### Discovery note block

```markdown
<!-- hex:start -->
Swarm memory: `.agents/memory/hex.md` (search upward; pointers + preferences).
Commands: `/hex-init`, `/hex-discuss`, `/hex-loop`, `/hex-plan`, `/hex-execute`, `/hex-review`, `/hex-architect`, `/hex-finalize`.
<!-- hex:end -->
```

### Workflow fork drift report

Emitted by the re-audit for a fork whose stamped version differs from the installed hex version. It
points at what changed upstream and applies no patch.

```
Workflow drift: .agents/workflows/<skill>-<tier>.md
  forked from hex-<skill>/tier-<tier>.md @ hex <stamped-version>
  installed hex <current-version>
  shipped changes: <phases added / removed / re-pointed, gates changed>
  Fix: re-fork to adopt the new baseline, or hand-edit the fork; runs use
  the fork as-is until you do.
```
