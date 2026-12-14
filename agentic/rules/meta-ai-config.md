---
paths:
  - .claude/**
---

# AI Configuration Meta-Rule

Govern how `.claude/` artifacts (skills, rules, agents, hooks) are maintained. Load on work on any `.claude/` file.

## Where Sources Live

Repo-owned rules, skills and agents are authored under `agentic/{rules,skills,agents}/` and declared in `grimoire.toml` as path sources. `grim install` renders them into `.claude/`, `.opencode/`, `.codex/` and `.agents/skills/`; the renders are committed and never edited. After a source edit run `task agentic:check` and commit source, `grimoire.lock` and renders together. Paths below name the `.claude/` render that Claude Code loads. Hooks, `settings.json` and MCP servers are still hand-written for Claude only.

## Three Activation Layers

Three rule-activation mechanisms, each a different purpose. Conflating them = dead rules or context bloat.

| Layer | Activation | Use for | Example |
|---|---|---|---|
| **Rule** (`.claude/rules/*.md`) | `paths:` glob — fires when edit matches file | Standards/context needed *while writing* file | `quality-rust.md` on `**/*.rs` |
| **Skill** (`.claude/skills/<name>/SKILL.md`) | `description` matched by LLM vs current task | Workflow + criteria for task topic | `deps` for "add a crate" |
| **Catalog** (`.claude/rules.md`) | Read on demand during planning, pointed to from AGENTS.md | Discover what rules exist *before* file open | — |

Path-scoped rules do not fire during plan/research/architecture (no file open). Skills need the LLM to already know they exist. Catalog closes the gap: authoritative map to browse then. Any `.claude/rules/` change must reflect in catalog same commit; structural tests enforce parity.

### Current Global Rules (no `paths:` frontmatter)

Four rules under `.claude/rules/` have no `paths:` frontmatter and load unconditionally every session. Also listed in `rules.md` "Globals" footer. Any change to the set must update both this enumeration and `rules.md`.

1. `quality-core.md` — universal code quality
2. `product-tech-strategy.md` — tech golden paths
3. `workflow-intent.md` — work-type router (must fire at first touch)
4. `hex-state.md` — hex mode state lives in files (vendored via `hex` bundle, `grimoire.lock`)

A vendored global costs the same context as a hand-written one, so count it. Lever = bundle set in `grimoire.toml`, not an edit to the file.

Two more always-load files reach Claude by a different mechanism and are not counted (no path-scope frontmatter layer):

- `.claude/rules.md` — catalog itself; `@`-import from `AGENTS.md`
- `AGENTS.md` — project root instructions, read by every agent harness (Claude Code reaches it through `CLAUDE.md`, the template's two lines: the baseline marker and `@AGENTS.md`)

`meta-ai-config.md` is path-scoped to `.claude/**` (not true global); loads when AI config files are edited.

Count drift from 4 fails `test_global_rule_count_matches`.

## Core Principle: Context Budget

Every rule, skill description, AGENTS.md line competes for the same context window. Bloated config = Claude ignores instructions.

| Artifact | Budget | Impact |
|----------|--------|--------|
| AGENTS.md | <200 lines | Loads every request — every line costs attention |
| Rules (global) | <200 lines each | Load every request — minimize globals |
| Rules (scoped) | <200 lines each | Load only on path match — prefer scoping |
| Skill descriptions | 2% of context window total | All load at session start |
| Skill body (SKILL.md) | <500 lines | Loads only when invoked — safe for detail |
| Hooks | Zero context cost | External scripts, never in context window |
| Subagents | Isolated context | No impact on main session |

**Decision tree — where does this instruction belong?**

```
Must Claude know it every session?
├─ Yes → Is it file/directory-specific?
│  ├─ Yes → .claude/rules/ with paths: scoping
│  └─ No → AGENTS.md (only if removing it causes mistakes)
└─ No → Is it invoked manually or auto-triggered?
   ├─ Manual with side effects → Skill with disable-model-invocation: true
   ├─ Auto-triggered by context → Skill with good description
   └─ Pure automation, no LLM judgment → Hook (deterministic, zero cost)
```

## Research Protocol

**Every AI config edit must be research-informed**, using the multi-agent research pattern of `/hex-plan` (Phases 1-2: Discover + Research; full contract: "Research as a Reusable Primitive"). Do not reinvent — delegate. Spawn workers in parallel before writing:

- **`worker-explorer`** (1-2) — existing `.claude/` artifacts: conventions, cross-refs, prior decisions. Map neighborhood of the artifact created or changed.
- **`worker-researcher`** (1-3, split by axis when non-trivial):
  - *Claude Code / tooling* — `code.claude.com/docs`, frontmatter conventions, new hook/skill/agent features
  - *Domain* — best practices for artifact subject (Rust patterns, OCI spec, cargo-deny, testing, etc.)
  - *Community* — how other projects structure similar artifacts

Persist substantial findings as `.claude/artifacts/research_[topic].md` for reuse. Never author skill, rule, agent from memory alone.

## Artifact Conventions

### Rules (`.claude/rules/*.md`)

- `paths:` frontmatter for scoped rules; omit for global
- <200 lines. Longer → split by domain.
- Structure: types → invariants → gotchas → cross-refs
- Dead glob detection: after renaming directories, verify `paths:` patterns still match files
- **Shareable quality rules** use `quality-*.md` naming (e.g., `quality-rust.md`, `quality-python.md`). Must be **project-independent** — no refs to OCX types, modules, conventions. OCX-specific patterns live in `arch-principles.md` and `subsystem-*.md`. Use broad `paths:` globs (e.g., `**/*.rs`) so they activate regardless of project layout.

### Skills (`.claude/skills/<name>/SKILL.md` — canonical flat layout)

- `description` = #1 discovery factor — write trigger phrasing (Contextual Signal Only / CSO policy, see `.claude/artifacts/adr_ai_config_skill_description_csopolicy.md`). Forbidden verbs: `dispatches|runs|iterates|orchestrates|performs|executes|handles` — Claude reads the description as workflow and skips the body. Front-load discriminating keywords (truncation cuts from end). Max 1024 chars per skill.
- `argument-hint` must be quoted string
- `allowed-tools` NOT supported in frontmatter
- `disable-model-invocation: true` for action skills with side effects (deploy, release, config mutation). Owner may unlock one deliberately when the skill's own workflow is the safety rail (`commit`) — record it in `_EXPECTED_DISABLE_MODEL_INVOCATION` and `MODEL_INVOCABLE_ACTION_SKILLS` in `.claude/tests/test_ai_config.py` the same commit. Both tables scope to project-authored skills; a vendored skill's flag is upstream's
- `triggers:` (required for `user-invocable: true` skills) — 3–7 literal phrases the UserPromptSubmit routing hook matches against user prompts (case-insensitive substring). Hook reads the field at runtime from each SKILL.md — do not encode triggers in hook code. Each trigger ≥2 words OR a clear domain token (`deps`, `commit`); no duplicates across skills. Add `triggers:` in the same commit as a new user-invocable skill or `test_user_invocable_skills_have_triggers` fails.
- Progressive disclosure: SKILL.md <500 lines, reference files for details
- `context: fork` runs in isolated subagent (protects main context)
- **No category subdirectories.** Claude Code discovers in-project skills at exactly `.claude/skills/<name>/SKILL.md`, no deeper. Nesting for grouping (e.g., `personas/`, `operations/`) silently breaks `/slash-command` discovery. Enforced at test layer.

### Agents (`.claude/agents/worker-{name}.md`)

- `model`: sonnet by default (implementation, review, research, docs, tests); opus only for complex/architectural work (`worker-architect`); haiku only as explicit cheap override; never fable
- `tools`: minimum needed for role
- Keep concise — agents inherit project rules automatically
- **Minimal anchored preamble + catalog pointer.** Agents point at `.claude/rules.md` for the full rule catalog, then inline a short "Always Apply" preamble (≤5 block-tier anchors, each tagged with its source rule file). Preamble fires at attention even before path-scoped auto-load triggers. Anchors must cite source file so drift is visible at review. Do not duplicate whole rule checklists into agent bodies — that earlier pattern caused drift and heavy maintenance.

### Hooks (`.claude/hooks/*.py`)

- Zero context cost — only deterministic enforcement mechanism
- Exit 0 = proceed, exit 2 = block + feed stderr to Claude
- Types: `command` (shell/Python), `prompt` (LLM single-turn), `agent` (LLM multi-turn with tools)
- Write in Python (stdlib only), invoke via `uv run` for cross-platform compat
- PEP 723 inline script metadata (`# /// script`) for future dependency declaration
- Shared utilities in `hook_utils.py` — import via `sys.path` insertion
- `PreToolUse` for blocking, `PostToolUse` for logging/reminders (never exit non-zero)

## Plan Status Protocol

Every plan in `.claude/state/plans/plan_*.md` carries a `## Status` block at the top — first 30 lines after H1 — so `/next` and the user read current state at a glance.

### Schema

```markdown
## Status

- **Plan:** plan_<slug>
- **Active phase:** <N> — <phase title>
- **Step:** <skill or activity, e.g. /hex-execute → implementation>
- **Last update:** <YYYY-MM-DD> (after <commit-sha-short>: <subject>)
```

Allowed `Step` values:
- `/hex-plan → plan-approved`
- `/hex-execute → <stage>` (Stub, Specify, Implement, Review-Fix Loop)
- `/hex-review → round N`
- `awaiting /hex-review`
- `awaiting /hex-execute (review-fix loop)`
- `awaiting /finalize`
- `finalized` (terminal — `/finalize` writes this then deletes `current_plan.md`)
- `/hex-execute → <stage>`, `/hex-review → round N`, `awaiting /hex-execute` — the hex-family skills reuse this protocol with their own spellings

### Global pointer

`.claude/state/current_plan.md` (gitignored, per-worktree):

```markdown
# Current Plan Pointer

- **Plan:** .claude/state/plans/plan_<slug>.md
- **Branch:** <branch-name>
- **Updated:** <YYYY-MM-DD HH:MM UTC>
```

`/next` reads pointer first, jumps to referenced plan's Status block. No pointer → `/next` falls back to plan-glob, then commit-subject heuristic with user prompt (state-fixer path).

### Per-skill mutation table

| Skill | Reads | Writes |
|---|---|---|
| `/hex-plan` | — | Init Status in new plan; write `current_plan.md` |
| `/hex-execute` | Status | Flip `Step` on phase entry/advance; bump `Last update` |
| `/hex-review` | Status | Flip `Step` on round entry; set `awaiting /finalize` or `awaiting /hex-execute` on verdict |
| `/commit` | Status | Bump `Last update` only (no phase advance) |
| `/finalize` | Status | **Refuse if Step ≠ `finalized` and `Active phase` not last** (`--force` overrides); on success set `Step: finalized`, delete `current_plan.md` |
| `/next` | `current_plan.md` then Status | Read-only fast path; falls back to commit-subject heuristic with `AskUserQuestion`, then writes `current_plan.md` + injects Status block (state-fixer path) |

Phase advancement (`Active phase: N → N+1`) = orchestrator/plan-author decision encoded as Step transition — never an automatic side-effect of commits.

### Backfill + structural test

- `.claude/templates/artifacts/plan.template.md` and `bugfix_plan.template.md` carry a Status block at top, so every new plan gets one.
- `.claude/tests/test_ai_config.py::TestPlanStatusBlock`: every `plan_*.md` (excluding `meta-plan_*.md`) must contain `## Status` with all four mandatory fields. Skips silently on a fresh checkout with no plans.
- `.claude/hooks/post_tool_use_tracker.py` `CONFIG_REMINDERS` fires on plan-file edit — reminds to bump `Last update` and check `current_plan.md` freshness.

### Why both files

- `current_plan.md` = **fast path** for `/next` (one small file, jump to plan). Answers "which plan?".
- Status block = **truth** (survives `current_plan.md` deletion, captures plan-internal phase progression). Answers "where in that plan?".
- Either alone is incomplete.

### Subplans (parent-stack)

A plan may spawn a subplan (e.g. a high-tier review opens its own `plan_review_*.md`, or a discovered cross-cutting refactor needs its own plan before the parent resumes). Optional `**Parent plan:**` field nests:

```markdown
## Status

- **Plan:** plan_review_X
- **Parent plan:** plan_project_toolchain (resume after Step: finalized)
- **Active phase:** 1 — Findings triage
- **Step:** /hex-review → round 1
- **Last update:** 2026-04-25 (after 9c2b4c9: ...)
```

1. **Spawn**: skill (a) writes new plan with `Parent plan:` set to the current `current_plan.md` target, (b) repoints `current_plan.md` to the subplan. Parent's Status block untouched (its `Step` already records the trigger).
2. **Run**: standard mutation rules apply to the subplan only. `/next` reads the active `current_plan.md`, so suggestions track the deepest in-flight plan.
3. **Return**: when subplan reaches `Step: finalized`, `/finalize` checks `Parent plan:`. Present → repoint `current_plan.md` to parent and bump parent's `Last update` instead of deleting. Absent → delete `current_plan.md`.
4. **Depth**: implicit via `Parent plan:` chain — no stack file. `/next` follows one hop at most when reporting; deeper introspection on demand.

## Cross-Session Learnings Store

Project-local JSONL store for recurring technical patterns (oci-client quirks, clippy suppressions, test flakiness). Separate from human-authored `MEMORY.md`. Full schema + policy in `.claude/artifacts/adr_ai_config_cross_session_learnings_store.md`.

- **Canonical:** `.claude/state/learnings.jsonl` (per-worktree, gitignored); pending queue `.claude/hooks/.state/learnings-pending.jsonl`; schema mismatches quarantine to `learnings-orphan.jsonl`
- **Capture:** subagent emits `[LEARNING] { ... }` JSON → `subagent_stop_logger.py` parses + redacts secrets + appends → `stop_validator.py` merges at session end with fingerprint dedup, then TTL prune + confidence decay
- **Schema v1 required fields:** `schema_version=1`, `id` (uuid-v4), `created_at` (ISO-8601 UTC), `source_agent`, `category` ∈ {rust, python, ts, oci, test, clippy, mirror, build, other}, `fingerprint` (sha256(category|normalized_summary)[:16]), `summary` (≤160 chars), `confidence` (0–1), `ttl_days`. Also stored: `source_session`, `evidence_ref`, `confidence_updated_at`, `occurrence_count`
- **Staged rollout:** Stage 1 (30 days from merge, tracked via `.claude/state/.day30-review-reminder`) log-only (`[LEARNINGS] N captured, M unique total`); Stage 2 tune promotion thresholds and emit `[LEARNING PROMOTION CANDIDATE]` blocks when `occurrence_count ≥ N` AND `confidence ≥ C`. Promotion to `MEMORY.md` always human action
- **Cleanup:** drop past `created_at + ttl_days` (default 90d); drop `confidence < 0.3`; fingerprint dedup replenishes `confidence += 0.15`; decay `−0.02/day` since `confidence_updated_at`
- **Schema migration:** field additions need no migration; renames/removals need migration script + `schema_version` bump same commit

## Anti-Patterns

1. **Global rule >200 lines** — same problem as bloated AGENTS.md
2. **Rules matching `src/**/*`** — too broad, effectively another AGENTS.md
3. **Duplicate content** across AGENTS.md, rules, skills — single source of truth
4. **Verbose SKILL.md** without progressive disclosure — move reference material to support files
5. **No `disable-model-invocation`** on action skills — Claude triggers unpredictably
6. **Too many auto-trigger skills** — description budget fills, skills excluded
7. **Dead glob patterns** — rules silently never fire after directory rename
8. **Config drift** — embedded project knowledge goes stale as code evolves
9. **Category subdirectories under `.claude/skills/`** — break slash command discovery. Caught by `test_all_skills_at_flat_layout`.
10. **Language rules with project-specific content** — `quality-{lang}.md` files are shareable across repos. Refs to OCX types (`PackageErrorKind`, `ReferenceManager`) or modules (`ocx_lib/`, `crates/ocx_cli/`) belong in `arch-principles.md` or `subsystem-*.md`. Enforced by `test_shareable_rules_no_ocx_leak`.
11. **Catalog drift** — adding, removing, renaming a rule in `.claude/rules/` without updating `.claude/rules.md` same commit. Enforced by `test_catalog_covers_all_rules` and `test_catalog_references_resolve`.
12. **Missing `triggers:` on user-invocable skill** — routing hook silently excludes the skill; natural-language prompts never route. Enforced by `test_user_invocable_skills_have_triggers`.

## Consistency Checks

When editing any `.claude/` artifact:

- [ ] Frontmatter follows conventions for artifact type
- [ ] Cross-refs point to existing files
- [ ] New rules reference subsystem context rules where relevant
- [ ] AGENTS.md stays under 200 lines; `CLAUDE.md` stays the template's two lines
- [ ] Global rules total manageable (current 4 — monitor growth; see `### Current Global Rules` above for strict definition)
- [ ] AI config structural tests pass: `task claude:tests`

## Structural Validation Tests

`.claude/tests/test_ai_config.py` = automated enforcement of the checklist above. Tests live beside the config they validate (not in `test/`, which holds OCX binary acceptance tests). `task claude:tests` runs three files — `test_ai_config.py`, `test_hooks.py` (hook modules' pure logic: verify-mark polarities, the release full-mark guard, commit-message extraction) and `test_workflows.py` (`.github/workflows/*.yml` glob liveness + `verify-deep.yml`'s trigger shape) — as part of `task verify` (via `claude:verify`) and catch:

- **Rule glob validity**: every `paths:` glob in scoped rules matches at least one file on disk (dead glob detection)
- **AGENTS.md consistency**: line budget, stated principle count matches headings, stated worktree count matches table rows; `CLAUDE.md` is exactly the baseline marker line plus `@AGENTS.md`
- **Cross-reference accuracy**: workflow filenames in rules exist on disk, artifact paths in skills use correct directories
- **Agent correctness**: tool/body consistency (no commands needing tools not in frontmatter), completion protocol compliance
- **Hook safety**: no `set -e` in PostToolUse hooks, conditional log trim
- **Taskfile robustness**: empty file list guards for lint tasks
- **Hook logic** (`test_hooks.py`): the surviving Claude hooks' pure logic, plus the *call sites* of the commit gate (the template's `release:prepare` reaches `release:gate`, which runs the provenance proof and asks for no readiness run, and `release:verify`, which runs no suite; `hooks:repo-commit-msg` passes the message file unquoted to the gate; `task verify:mark` can never hand-write a `full` one). The gate itself is `scripts/commit_gate.py`, run by git through the hooks `task git:hooks` installs (prek shims for `pre-commit` and `commit-msg`, a copy of `scripts/pre-push.sh` for `pre-push`), and shown red and green by its own tests (`scripts/tests/test_commit_gate.py`) under `task scripts:self-test` — a Claude hook never sees a commit, so it is not tested as one
- **Workflow shape** (`test_workflows.py`): every `paths:`/`paths-ignore:` entry matches a tracked file; `verify-deep.yml` fires on **no** pull request (opt-in via `workflow_dispatch`), in the merge queue and on push to `main`

### When to extend the tests

| Trigger | Test to add |
|---------|------------|
| New skill added | Covered auto (orphan detection + path existence) |
| New scoped rule added | Covered auto (glob match validation) |
| New keyword trigger | Covered auto (overlap + noise detection) |
| New agent with tool restrictions | Add test: body uses no commands outside `tools:` |
| New convention in AGENTS.md | Add test counting/validating the stated fact |
| New hook script | Add safety tests (no `set -e` for PostToolUse, exit code discipline) |
| New cross-reference pattern | Add test resolving reference to real file |

### Running the tests

```sh
task claude:tests                      # via task runner (used by task verify): the three files above
uv run --directory .claude/tests pytest test_ai_config.py test_hooks.py test_workflows.py -q   # directly
```

### Principle: test the contract, not the content

Tests validate **structural invariants** (paths exist, counts match, conventions hold), NOT semantic correctness (rule advice accurate? skill output good?). Semantic validation = `/meta-validate-context` skill, on demand.

## Automated Staleness Detection

PostToolUse hook (`.claude/hooks/post_tool_use_tracker.py`) fires on every `Edit|Write` and outputs AI config update reminders when infrastructure files change. Two types:

1. **`context_reminder`** — source subsystem changes (e.g., edit `crates/ocx_sign/`) → update matching `subsystem-*.md` rule
2. **`config_reminder`** — infrastructure changes (Taskfiles, website components, Astro config, CI workflows, Cargo.toml, deny.toml, mirror configs) → lists specific AI config files needing update

**New infrastructure dependency** (new Taskfile, component library, CI tool): add a `config_reminder` entry to `post_tool_use_tracker.py` mapping file pattern to all AI config files referencing it, so future changes trigger update reminders.

## When to Update

| Trigger | Action |
|---------|--------|
| New subsystem created | Add `subsystem-{name}.md` scoped rule |
| Codebase pattern changed | Update affected subsystem rules |
| New tool integrated | Add to relevant skills, `quality-core.md`, and `config_reminder` in hook |
| Taskfile changed | Update AGENTS.md, quality-core.md, relevant skill Task Runner sections |
| Website component added/changed | Update `subsystem-website.md`, `docs-style.md`, documentation skill |
| CI workflow changed | Update `subsystem-ci.md` rule |
| Claude Code new release | Run `/meta-maintain-config research "Claude Code features"` |
| Directory renamed | Verify `paths:` globs in scoped rules still match |
| Config feels stale | Run `/meta-maintain-config refresh` |
