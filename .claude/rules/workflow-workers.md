---
paths:
  - ".claude/agents/**"
  - ".claude/skills/hex-*/**"
---

# Worker Guidelines

Rules for multi-agent hex execution.

## Context Efficiency

1. **Workers inherit session context** - CLAUDE.md and rules loaded; workers use focused tool sets
2. **Narrow scope** - one task per worker
3. **Minimal tools** - only tools needed
4. **Opus for review and non-mechanical implementation; Sonnet for everything mechanical.** Opus: security/code review, adversarial passes, multi-file or async/error-semantics/wire-format/credential-path implementation, one-way-door architecture (may fan back out to Sonnet workers). Sonnet: exploration, search, research, docs, fixtures, renames, test scaffolding. Fable (near-)never a subagent — main-loop synthesis only. Haiku only as explicit user override

## Universal Worker Protocol (Critical Steps for Every Build/Test/Review Worker)

1. **Read relevant quality rules FIRST, before any writes.** Path-scoped, auto-load by file type: `.claude/rules/quality-core.md` (universal, always loaded) plus language leaf (`quality-rust.md`, `quality-python.md`, `quality-typescript.md`, `quality-bash.md`, `quality-vite.md`) matching edited files. Python acceptance tests also read `.claude/rules/subsystem-tests.md`. Post-completion self-review no substitute.
2. **Grep for existing utilities before writing new code.** OCX has `DirWalker`, `PackageDir`, `ReferenceManager`, `DIGEST_FILENAME`, etc. Check `crates/ocx_util/src/` and related modules.
3. **Existing utility doesn't fit → extend it, don't work around it.** Workarounds = #1 source of over-engineered iteration loops.
4. **Report deferred findings instead of oscillating.** Fix needs human judgment or regresses on re-attempt → stop, report deferred.
5. **Never auto-commit.** All commits are Michael's explicit decision. Workers report `git status` only.
6. **Flag product-level insights.** Research/architecture/implementation surfaces shift in OCX positioning, differentiators, target users, competitive landscape or product principles → update `.claude/rules/product-context.md` same commit (or flag in completion report if human decision needed). Trigger list: "Update Protocol" at bottom of that file. Applies especially to `worker-researcher`, `worker-architect`, `worker-doc-writer`.

## Worker Types

| Worker | Model | Tools | Use |
|--------|-------|-------|-----|
| `worker-architecture-explorer` | sonnet | Read, Glob, Grep | Architecture discovery |
| `worker-explorer` | sonnet | Read, Glob, Grep | Fast codebase search |
| `worker-builder` | sonnet; opus only for complex/architectural work | Read, Write, Edit, Bash, Glob, Grep | Stubbing/implementation/refactoring (see model rationale below) |
| `worker-tester` | sonnet (opus at tier=max) | Read, Write, Edit, Bash, Glob, Grep | Specification tests and validation |
| `worker-reviewer` | sonnet (opus for architectural or auth/credential-path reviews) | Read, Glob, Grep, Bash | Code review/security/spec-compliance (diff-scoped; see `.claude/artifacts/adr_tier_model_correlation.md`) |
| `worker-researcher` | sonnet | Read, Glob, Grep, WebFetch, WebSearch | External research |
| `worker-architect` | opus | Read, Write, Edit, Glob, Grep | Complex design decisions |
| `worker-doc-reviewer` | sonnet | Read, Glob, Grep, Bash | Documentation consistency review |
| `worker-doc-writer` | sonnet | Read, Write, Edit, Bash, Glob, Grep | Documentation writing |

## Worker Focus Modes

Orchestrators pick a focus mode in the worker prompt.

**worker-builder focus modes:**
- `stubbing`: public API surface only — types, traits, signatures with `unimplemented!()`/`NotImplementedError`. Gate: `cargo check` passes. Sonnet default.
- `implementation` (default): fill stub bodies so spec tests pass. Sonnet default; orchestrator passes `model: opus` for architecturally complex / cross-subsystem work.
- `testing`: write tests, cover happy path + edge cases, keep deterministic. Sonnet default.
- `refactoring`: extract patterns, simplify conditionals, apply SOLID/DRY. Follow Two Hats Rule (quality-core.md). Sonnet default.

**Model selection rationale (owner policy 2026-07-24, Opus 5 release — supersedes the 2026-07-16 Sonnet-floor policy):** axis is *nature of the work*, not tier alone. **Opus**: security and code review, adversarial/verification passes, non-mechanical implementation — multi-file, async/concurrency, error and exit-code semantics, OCI/wire-format or serializer work, auth/SSRF/credential paths, ADR and one-way-door architecture; may fan work back out to Sonnet workers. **Sonnet**: mechanical and breadth work — exploration, codebase search, research, web fetch, docs, fixtures, renames, test scaffolding, planning workers. "Mechanical" = local change whose shape is already decided; design still open → Opus. **Fable**: main-loop/last-instance decider over pre-digested multi-agent results, (near-)never a subagent. **Haiku**: only explicit user override, never on security paths. Per-tier defaults: each skill's `overlays.md`. Background: `.claude/artifacts/research_model_capability_matrix.md` and `adr_tier_model_correlation.md` (both predate Opus 5 — where their per-tier tables disagree, this rule wins).

**worker-tester focus modes:**
- `specification`: write tests from design record BEFORE implementation. Tests = executable spec. Must fail against stubs.
- `validation` (default): write tests validating existing implementation, improve coverage

**worker-reviewer focus modes:**
- `quality` (default): code review checklist — naming, style, tests, patterns
- `security`: OWASP Top 10 scan, hardcoded secrets, auth/authz flows, input validation. Cite CWE IDs. See `quality-security.md`
- `performance`: N+1 queries, blocking I/O, allocations, pagination, caching. See `quality-core.md`
- `spec-compliance`: phase-aware design record consistency review. Orchestrator specifies phase: `post-stub` (stubs ↔ design), `post-specification` (tests ↔ design), `post-implementation` (full traceability). Early phases have no implementation yet.

**worker-doc-reviewer**: no focus modes — always full trigger matrix audit (CLI, env vars, metadata, user guide, installation, changelog).

**worker-doc-writer focus modes:**
- `reference`: flag tables, env var entries, schema fields — facts only, no narrative
- `narrative`: user guide sections, getting started — idea→problem→solution structure
- `changelog`: version entries with Added/Changed/Fixed/Removed sections

## Execution Patterns

Canonical contract-first TDD protocol (Stub → Verify → Specify → Implement → Review-Fix Loop): `.claude/rules/workflow-feature.md`. Detailed protocol incl. review-fix loop spec: `/hex-execute` skill.

## Review-Fix Loop

Canonical protocol used by `/hex-execute`, `/hex-review`, bug-fix workflow Phase 6, refactor workflow Phase 5. Byte-identical copies ship in `workflow-bugfix.md` and `workflow-refactor.md` so protocol auto-loads from all three worker-relevant path scopes.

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

Tier and overlay grammar (`low | auto | high | max`, per-skill flags): `.claude/skills/hex-core/references/protocol.md` § Tier grammar and each skill's `overlays.md`.

## Codex Plan Review (cross-model, plan-artifact scope)

Extends cross-model adversarial pass up the lifecycle. Same entry point (`/codex-adversary`), different scope:

| Scope | When fires | Target |
|---|---|---|
| `code-diff` (default) | `/hex-execute` final gate after Claude review loop converges; `/hex-review` cross-model pass after Claude panel converges | Git diff (`working-tree` / `branch` / `--base`) |
| `plan-artifact` | `/hex-plan` Phase 6 after Claude panel converges | Plan / ADR markdown file (via `--target-file`) |

Both one-shot (no looping — prevents two-family stylistic thrash). Gating by tier:

- `low`: skipped (Two-Way Door — cost > value); runs when user forces `--codex`
- `high`: **default ON** — one-shot `terra` pass; `--codex=off` or user override disables
- `max`: mandatory final gate

### Cross-model model tiers

Codex model scales with tier (mirrors the Claude `--reviewer` haiku→sonnet→opus ladder). `/codex-adversary` resolves aliases to slugs (see its "Model selection"):

| Tier | Codex model | Slug | Claude analogue |
|---|---|---|---|
| `low` (only when `--codex` forced) | `terra` (`luna` = explicit cheap override) | `gpt-5.6-terra` | Sonnet |
| `high` (default-on) | `terra` | `gpt-5.6-terra` | Sonnet |
| `max` | `sol` | `gpt-5.6-sol` | Opus |

Override per run with `--codex-model=luna|terra|sol` (hex skills) or `--model` (`/codex-adversary` direct); user value wins over tier default, like every other overlay.

Plan-artifact triage mirrors code-diff pass: Actionable → orchestrator edits plan, re-runs one `worker-reviewer` (spec-compliance) pass; Deferred → handoff; Stated-convention / Trivia → dropped with count. Unavailable (CLAUDE_PLUGIN_ROOT unset or companion non-zero): log `Cross-model plan review skipped: <reason>` and continue.

## Plan Status Tracking

Every `.claude/state/plans/plan_*.md` carries a `## Status` block at top (`Plan` / `Active phase` / `Step` / `Last update`); hex skills mutate it on phase entry, round entry, verdict, commit. Gitignored `.claude/state/current_plan.md` names the active plan. `/next` reads it as primary signal; `/finalize` refuses if any phase still active. Schema, mutation table, global pointer: [`meta-ai-config.md`](./meta-ai-config.md) "Plan Status Protocol".

## Coordination Protocol

1. **Orchestrator** decomposes task into clear assignments
2. **Workers** pick up assigned tasks, execute
3. **Workers** complete task per "Worker Completion Requirements" below
4. **Workers** report completion to orchestrator
5. **Orchestrator** integrates and verifies

### Worker Completion Requirements

On completing an assigned task, worker MUST:

1. File issues for remaining work
2. Run quality gates via `task verify:scoped --force` (if code changed) — never a local full `task verify`, finalize included (`workflow-git.md` § Verification Levels); `task --list` shows available commands
3. **Commit all changes** on feature branch
4. Report completion to orchestrator

**Critical**: NEVER push to remote — human decides when to push (CI has real cost).

## Parallel Worktree Execution

Plans MUST be parallel-capable by design when work packages (WPs) are file-disjoint. This section governs running WPs concurrently in separate git worktrees.

### Lifecycle

- One worktree per WP, at `.agents/worktrees/<wp-slug>` (gitignored)
- Worktree created from the **DAG-designated base tip** — NOT always main/feature-root; a WP may base on another WP's tip when the dependency DAG says so
- One branch per WP
- Merge back in DAG order with `--no-ff`, never `--squash`
- Run `cargo check` after **every** merge — catches cross-file interactions per-file verify misses
- Remove the worktree after its WP merges

**Merging:** `git merge --no-ff <wp-branch>` with `task verify:mark` (or a scoped run) before it — no full verify per merge or at finalize; CI is the full gate. Conflicted or hand-resolved merges: run what the resolution touches.

### Memory budget — build parallelism, not worktree count

Parallel worktrees are **not** the problem and must not be given up. Measured cause of two OOM kills on a 32-core / 31 GB + 32 GB-swap machine: **unbounded per-build parallelism, multiplied by concurrent worktrees**:

- `cargo` defaults `jobs` to core count: one cold build spawns ~32 rustc processes; codegen and linking are the memory-hungry phases.
- `nextest` defaults to one test thread per core; `pytest -n auto` likewise.
- Three worktrees doing that concurrently = ~96 rustc processes.

Language servers were *suspected* and largely exonerated: Serena starts **one MCP server per Claude session, not per worktree**, and starts rust-analyzer lazily on first Rust symbol call — three concurrent worktrees ran against a single rust-analyzer (~3.6 GB). Do not "fix" memory by disabling semantic tooling; it is ~87% of one server's cost and the highest-value tool in this repo.

Committed config bounds the real cause:

- `.cargo/config.toml` — `jobs = 4` caps concurrent rustc **per build**: N worktrees cost 4N, not 32N. CI overrides via `CARGO_BUILD_JOBS`.
- `.config/nextest.toml` — `test-threads = 8`; the `ci` profile keeps `num-cpus` (dedicated runner, no siblings).
- `.serena/project.yml` and `.vscode/settings.json` exclude `.agents/worktrees` so nothing indexes a scratch tree as a second workspace root.

Orchestrator rules:

- **Keep running work packages in parallel.** With `jobs = 4`, three concurrent worktrees peak around a dozen rustc processes.
- **Stagger the cold builds** rather than starting every loop's `task verify` at the same instant; the peak kills, not the average.
- **Do not raise the caps** to make one loop faster. The caps make parallelism safe.
- Collapse a worktree once its work merges — whoever creates one removes it.
- Session dies with no completion record → suspect OOM before suspecting the agent: checkpoint-commit every worktree's uncommitted work **first**, then diagnose. A rescue commit is titled `Checkpoint:` and must be rewritten into Conventional Commits before the branch lands.

### Plan Requirements

Per WP, plans define: name, owned files (disjoint across concurrently-running WPs), size, dependencies, base tip, merge order. See `hex-plan` "Parallelization" and `plan.template.md`.

### Anti-Patterns

| Anti-pattern | Why it breaks |
|---|---|
| Two concurrent WPs touch the same file | Merge conflicts, lost work, non-deterministic outcome |
| Branch from main when the DAG says branch from a WP tip | Missing the dependency's changes, broken build after merge |
| Reuse a worktree for a second WP | Stale branch state, cross-contamination between WPs |
| Skip the post-merge `cargo check` | Cross-file interactions surface only after merge — per-file verify misses them |

## Performance Tips

- Launch multiple explorers for broad searches
- worker-architect for decisions, worker-builder for execution
- Send all Agent calls in one message with multiple tool invocations → run concurrently (max 8 workers)
- Keep worker prompts under 500 tokens

## Anti-Patterns

- NO loading full context into workers
- NO sharing state between workers
- NO workers spawning workers (single-level only)
- NO long-running workers (timeout at 5 min)
- NO opus for genuinely mechanical tasks (renames, fixtures, doc fixes, codebase search)
- NO sonnet review on security, auth/credential, SSRF/network-policy, exit-code, or wire-format diffs
- NO pushing to remote (human decides when to push — CI has real cost)
