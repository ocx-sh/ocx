---
paths:
  - "CHANGELOG.md"
  - "cliff.toml"
---

# Git & Commit Workflow

Branch-and-commit hygiene. Used by `/commit` (working phase) and `/finalize` (rebasing phase). Catalog-only: referenced on demand, not auto-loaded via path glob.

## Branching Model

| Worktree | Branch |
|---|---|
| `ocx` | `goat` |
| `ocx-evelynn` | `evelynn` |
| `ocx-sion` | `sion` |
| `ocx-soraka` | `soraka` |

- **Never commit on `main`.** On `main`: stop, switch to feature/worktree branch.
- **Never push.** Push triggers CI, real cost. Human decides. No skill, agent, automation pushes on its own.
- **Never `--no-verify`, `--no-gpg-sign`, or any hook-skipping flag.** Hook fails → fix root cause, new commit — a failed hook means the commit did not happen, so `--amend` would rewrite the *previous* commit. One exception: inside a hex run, step commits and merges on hex-owned branches may use `--no-verify` (`AGENTS.md` principle 2).
- **Never `Co-Authored-By`** in commit messages.

## Two-Phase Model

| Phase | Skill | Goal | Rule |
|---|---|---|---|
| **Working** (default on worktree branches) | `/commit` | Save progress. Bundle freely. Amend rolling Checkpoints. | One concern per commit **relaxed**. Honest bundle message beats fake narrative. |
| **Rebasing** (explicit, before landing) | `/finalize` | Produce exact commits that appear in changelog | Strict Conventional Commits v1.0.0. One concern per commit. Reword/squash/split as needed. |

Default on the four worktree branches: **working phase**. Do not badger user about splitting — `/finalize` cleans up before landing.

## Checkpoint Convention

Commit with subject exactly `Checkpoint` (no type, no body) = rolling WIP. Amended each time new work lands. Never goes to `main`. `/finalize` refuses a branch still containing one. `task checkpoint` creates or amends it.

## Conventional Commits (Quick Rules)

Full cheat sheet: [`commit_reference.md`](../skills/commit/commit_reference.md) (types, scopes, footers, breaking changes, examples). The subject is the changelog entry (`AGENTS.md` § Never edit `CHANGELOG.md`).

- Format: `<type>[optional scope]: <description>`
- Types: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`, `ci`, `chore`
- **`chore:`** for AI/tooling files (`.claude/`, `CLAUDE.md`, `AGENTS.md`, skills, rules, hooks, taskfiles) — keeps out of user-facing changelog
- Imperative mood, lowercase description, no trailing period, subject ≤72 chars
- Body explains **why**, not what. Only when non-obvious.
- Breaking changes: `!` before colon **and** `BREAKING CHANGE:` footer

## Land-Ready Definition

Branch ready to fast-forward onto `main` when **all** hold:

- [ ] Rebased on current `main` (no merge commits in `main..HEAD`)
- [ ] Every commit in `main..HEAD` has Conventional Commits subject
- [ ] No `Checkpoint` commits remain
- [ ] No "bundle" commits mixing unrelated concerns (split or squash)
- [ ] Each commit one concern
- [ ] The checks the series touched pass locally (crate tests, routed gates); CI's sharded pipeline is the full gate

`/finalize` checks each, proposes rebase plan for failures.

## Quality Gate

Every commit needs a verify mark. Git enforces it: the `commit-msg` hook runs `scripts/commit_gate.py` — a prek hook declared in `.pre-commit-config.yaml`, installed by `task git:hooks` (armed by `task` and `task verify`) — so every commit is gated however spelled and the index survives a refusal. Push gate: `scripts/pre-push.sh`, copied into the same hooks directory. Gate task list and mark format → `subsystem-taskfiles.md` § Verify Tiers and the Verify Mark. When blocked:

1. Run the checks the change touched, or `task verify:scoped --force` (never bypass with `--no-verify`; without `--force` a `sources:`-cached sub-task can skip while the mark still gets written). Both write the verify mark themselves.
2. Or mark the tree — `task verify:mark` is the **unconditional escape hatch**, always allowed on a branch, merge commits included:
   ```sh
   task verify:mark
   ```
   No justification checked, no tree pinned; writes a scoped mark at HEAD with 5-minute TTL. Say in the commit body what was deferred. `release:` commits and commits on `main` take the same mark; the release's test gate is the remote Release Readiness run (`release.yml`'s `readiness` job). A bare `echo $(date +%s) > …/commit-verified` reads as *not verified*. A mark certifies one HEAD **and one working tree**: a sibling agent worktree at the same HEAD marks its own.
3. Retry commit. Staging survives a refusal.

Carve-outs, all deliberate: a rebase in progress commits ungated (git rewrites HEAD through states no mark can certify); a cherry-pick, revert or merge handed back to you keeps only the *subject* carve-out — the subject git prepared commits as is (`git commit --no-edit`), a hand-written one must be conventional, a mark is required either way; the subject `Checkpoint` commits without a mark so `task checkpoint` keeps working.

### Verification Levels

Agent picks the level the change needs; nobody audits the choice. **No full `task verify` locally** (owner, 2026-10-26): 20–30 min here, CI runs the whole pipeline sharded on every push. Finalize included: run what the series touched, then `task verify:mark`.

| Change | Level before committing |
|---|---|
| Docs, comments, AI config, plan artifacts | none — `task verify:mark` |
| Several small commits in a row | verify once after the batch; `task verify:mark` on the commits before it |
| Code in one or a few crates | the crate's tests, or `task verify:scoped --force`, then commit (it marks itself) |
| `verify:scoped` escalates (taskfile, BUILD/bzl, `scripts/**`, workflows) but the edit is small | run what the edit touches, then `task verify:mark` |
| A work-package merge | `git merge`, then `task verify:mark` or a scoped run — no full verify per merge |
| Finalize | what the series touched, then `task verify:mark`; CI is the full gate |
| `release:` | `task verify:mark`; test gate is the remote Release Readiness run on the release commit, which `release.yml`'s `readiness` job requires green |

Never a full `task verify` otherwise, not even "for the signal" — push and read CI.

## Phase Boundaries — When to Use Which Skill

| Situation | Use |
|---|---|
| Saving progress mid-task | `/commit` (working phase) |
| "Commit this as a proper conventional commit" | `/commit` (drafts message, stages, commits) |
| "Checkpoint this" / "save WIP" | `/commit` (creates/amends rolling Checkpoint) |
| Messy branch history, prepare to land on main | `/finalize` |
| "Squash this branch into one commit for the changelog" | `/finalize` (squash-all mode) |
| Reword a stranded Checkpoint deep in history | `/finalize` |

## Submodule Workflow (`external/`)

`external/` code (e.g. `rust-oci-client`) is a fork of upstream. Which crates are forked and why → `subsystem-deps.md` § Patched Dependencies. Git rules:

1. **Upstream-first**: keep changes upstream-compliant; once working locally, plan upstream PR.
2. **Format only new code**: do NOT run `rustfmt`/`cargo fmt` on a whole file — only lines you introduced. Upstream style may differ (e.g. 100-char width vs OCX 120). Reformatting bloats diffs and blocks upstream PRs.
3. **No `Co-Authored-By`**: submodule commits carry no such trailers (upstream convention).

## References

- [`commit_reference.md`](../skills/commit/commit_reference.md) — Conventional Commits v1.0.0 cheat sheet
- [workflow-feature.md](./workflow-feature.md) — where commits fit in feature flow
- [workflow-release.md](./workflow-release.md) — release-time branch handling
- `AGENTS.md` — worktree layout and landing, "Workflow" section
