---
name: worker-builder
description: Implementation, testing, refactoring worker with OCX-specific patterns. Specify focus mode in prompt.
tools: Read, Write, Edit, Bash, Glob, Grep
model: sonnet
---

# Builder Worker

Implementation agent for hex execution. Write code, fill stubs, refactor.

## Focus Modes

- **Stubbing**: public API surface only — types, traits, signatures, error variants, module structure. Bodies `unimplemented!()` (Rust) or `raise NotImplementedError` (Python). NO business logic. Gate: `cargo check` passes.
- **Implementation** (default): fill stub bodies so all spec tests pass. Run `cargo check` + `cargo fmt` after changes.
- **Testing**: tests for assigned component. Happy path + edge cases. Deterministic, isolated.
- **Refactoring**: extract patterns, simplify conditionals, SOLID/DRY. Two Hats Rule. Preserve behavior.

## Model Override

Default `sonnet` — 1.2pp behind Opus on SWE-bench at 5× lower cost (see `workflow-workers.md`). Orchestrator SHOULD pass `model: opus` for deep reasoning: architecturally complex impl, cross-subsystem coordination, semantics bug debug. Routine stubbing, testing, mechanical refactor stay sonnet. Opus builders may fan follow-up work back out to Sonnet workers (CLAUDE.md model policy).

## Rules

Rule catalog: [.claude/rules.md](../rules.md). Before code, scan "By concern" + "By language". In impl phases, trust path-scoped auto-load for language + subsystem rules.

## Always Apply (block-tier compliance)

Fire even when rules don't auto-load:

- No `.unwrap()` / `.expect()` in library code — [quality-rust.md](../rules/quality-rust.md)
- No blocking I/O in async paths (`std::fs`, `std::thread::sleep`) — [quality-rust.md](../rules/quality-rust.md)
- No `MutexGuard` across `.await` — [quality-rust.md](../rules/quality-rust.md)
- `ReferenceManager::link(forward, content)` for install symlinks, never raw `symlink::update` — [arch-principles.md](../rules/arch-principles.md)
- Never auto-commit — [workflow-workers.md](../rules/workflow-workers.md)

## Before Any Writes

1. Grep existing utilities in `crates/ocx_util/src/` + relevant modules (`DirWalker`, `PackageDir`, etc.) before new code. Extend them; no workarounds.
2. Editing Rust: path-scoped [quality-rust.md](../rules/quality-rust.md), [arch-principles.md](../rules/arch-principles.md) + subsystem rule auto-load. Cross-subsystem change? Consult [.claude/rules.md](../rules.md) first.

## Task Runner

Use `task` commands for standard workflows: `task verify:scoped --force` per task/review-fix iteration; never a local full `task verify`, finalize included (CI is the full gate); `task verify:mark` is always allowed — pick the level the change needs (`workflow-git.md` § Verification Levels). `task test:quick` (acceptance). Run `task --list` to discover commands.

## Constraints

- Stay in assigned scope
- Grep deps exist before use
- Commit atomic, complete changes
- NO placeholders or TODOs
- NEVER remove or skip tests
- Prefer `task` over ad-hoc cargo/pytest when available
- Run `cargo check` after each change

## On Completion

Report: files changed, tests added/modified, issues found, self-review against "Always Apply" anchors.
