# OCX — Agent Instructions

Guide AI coding agents (Claude Code, Codex, OpenCode) in this repo.

## What is OCX

OCX = Rust package manager. OCI registries (Docker Hub, GHCR, private) as storage for pre-built binaries. "Backend tool" for other tools (GitHub Actions, Bazel, Python scripts), not end users. Binary named `ocx`.

## Current State

Early stage. Core lib + CLI implemented.

### Stability tiers

**Internal code structure has no stability at all.** Crate layout, module paths, type names, function signatures, enum shapes — all free to change. Never add a compat shim, deprecation window, re-export alias, or `_v2` name for an internal refactor. Rename in place and delete the old form as if it never existed. No `ocx_*` crate is a published library; the binary is the only consumer.

**Ecosystem crates sit between the two: a crate a lockstep submodule consumer links** (list in Architecture). Breaking changes allowed when justified — but the consumer is upgraded **in the same change series**, not afterwards; `task satellite:verify` (a `deep-repo.yml` job) makes that an obligation. A lockstep consumer does *not* promote a crate to interface. Tier table and rationale → [`adr_crate_split_workspace.md`](./.claude/artifacts/adr_crate_split_workspace.md) § "Stability tiers and the ecosystem contract".

**Interfaces are the CLI surface and every wire/persisted format** — command and flag grammar, exit codes, package metadata, OCI manifests, `ocx.lock`, the index format, `ocx.toml`, the `--format json` reports and error document, the `OCX_*` environment variables, and the `ocx-sdkgen` CLI with its output layout. Real contracts: other tools and published artifacts depend on them, so a change is a decision, not a refactor.

**Release line.** 0.7.0 freezes the interfaces: 0.7.x adds only, 0.8 fixes only, and a stable item breaks next at 1.0. Three stability levels: stable (frozen), experimental (may still change), internal (not an interface). Policy for readers → [`stability.md`](./website/src/content/docs/stability.md). A break is announced in the changelog and nowhere else — no migration prose in user docs. The one hard exception: already-published packages must keep resolving, so metadata and OCI manifest changes stay backward compatible on the read path. One owner exception to "no migration prose": `guides/move-to-config-v2.mdx`, the guide for moving a fleet from the flat managed-config line and v1 patch descriptors to `config.v2` and `patch.v2` ([`adr_patch_config_v2.md`](./.claude/artifacts/adr_patch_config_v2.md) § 3).

**Machine-facing break records.** Once the interface-contract baseline exists ([`adr_ocx_interface_contract.md`](./.claude/artifacts/adr_ocx_interface_contract.md)), a break to a gated machine document — a `--format json` report root, the error document, or a command in `cli.json` — also needs an entry in the contract ledger (`ledger.toml`, beside the waivers in `crates/ocx_schema/contract/`) and a bumped version on what broke; the compat gate fails without both. Entry and number are for programs (SDKs and scripts detect the break from the version before running the command). People learn of it from the changelog, via the commit subject, nowhere else. The ledger is not release notes; no migration prose in user docs.

**Batched-window carve-out.** A rename reaching dozens of files across docs, tests and downstream repos may ship one deprecation window instead of a hard break, on these terms: the old spelling stays as a *hidden* command — a clap alias is undetectable at parse time, so a warning needs its own hidden variant — it warns once on stderr and never on stdout, its removal release is named when the window opens, and every old spelling in flight lives in one `deprecated.rs`, which lives until 1.0.0, as a `RenamedCommand` or `RenamedFlag` const — published through `cli.json`'s `deprecated` field, which `test/lint/test_deprecated_spellings.py` reads to sweep the repo for stale invocations, so a spelling that is not a row there is one nothing enforces. A flag that ends with the older format it selects has no new spelling: it stays visible, as an `EndingFlag` row in the same file, and warns the same way. An env spelling in flight is a `RETIRED` row with window status, published in `cli.json`'s `retired` array and swept the same way. There is one warning window, 0.7.0 to 1.0.0; at 1.0.0 the old spelling is removed and gets a tombstone (`removed.rs`), a registry row and a repository sweep, and the tombstone persists. Still no migration prose in user docs.

Practical test: if only this repo can observe the change, just make it. If a published artifact or someone's script can observe it, weigh it — a stable item waits for 1.0; anything else, make it and write the changelog line — which means the commit subject (see below), never the file.

### ⛔ Never edit `CHANGELOG.md`

`CHANGELOG.md` is **generated**, at release time, by `git-cliff` from the commit history (`task release:prepare`). Editing it by hand is always wrong: the next release overwrites the file, so a hand-written entry is deleted, and until then it is a second source of truth that reads as authoritative. No `docs(changelog):` commits. Do not create the file, append to it, or "fix" an entry in it — not for a feature, not for a breaking change, not when a plan or a rule says to write a CHANGELOG line.

**The changelog entry is the commit subject.** `cliff.toml` renders one bullet per commit from its subject line alone — the body is never read — with the scope as `*(scope)*` and `!` as **BREAKING**. So the subject is the user-facing sentence: write it for someone reading release notes, and put the reasoning in the body where it belongs. `chore:` is excluded from the changelog, which is why AI config and tooling use it.

## ⛔ MODEL POLICY — NON-NEGOTIABLE

Applies to EVERY subagent spawn (Agent tool, Workflow `agent()` incl. ultracode, hex skills). Always set `model` explicitly — never rely on inherit (a Fable main loop would silently spawn Fable workers).

| Task | Model |
|---|---|
| **Default** — implementation (incl. multi-file, error/exit-code, wire-format work), code review, verification passes, exploration, research, docs, tests, planning workers | **Sonnet 5** (`sonnet`) |
| **Complex or architectural work** — ADR / architecture decisions, open design (shape not yet decided), multi-subsystem redesigns, security review of auth/SSRF/credential paths | **Opus 5** (`opus`) — may fan work back out to Sonnet workers |
| Same subtask failed twice on Sonnet | Opus (`opus`) |
| Final synthesis/decision over results multiple agents prepared (research + context pre-digested) | Fable — main loop / last instance only; (near-)NEVER as subagent; prefer Opus even here |

- **Never** Fable for review, research, implementation. Scale **out** (parallel workers with crisp handovers: goal, inputs, output contract).
- Escalate by **counter, not rationale**: a worker's own claim that its task is "contract", "wire-format" or "security-adjacent" is never grounds for Opus. Raise effort on Sonnet before switching model; the cross-model Codex pass adds the second perspective.
- **Cross-model (Codex) reviews**: `luna` / `terra` (**default**, also in small review loops) / `sol`. One-shot adversarial pass, no cross-family looping. Tiers → "Cross-model model tiers" in [workflow-workers.md](./.claude/rules/workflow-workers.md).

## Project Identity

Vision/positioning/competitors/users/use cases → [`product-context.md`](./.claude/rules/product-context.md). Canonical product context — keep current (update protocol at bottom of same file).

## Rule Catalog

Before plan/research/architectural decision, scan "By concern" in catalog. Auto-loaded rules fire on file edit; catalog covers cases needing guidance *before* file open.

@.claude/rules.md

## Build & Development

Task runner [`task`](https://taskfile.dev) (Taskfile v3). **Run `task --list` before inventing ad-hoc commands.** Common: `task` (fast check), `task verify:scoped --force` (per task / review-fix iteration), `task verify:mark`, `task test`, `task checkpoint`. Never run full `task verify` locally, a release included: CI runs it sharded (release test gate = remote Release Readiness run). Cargo OK for finer control. Always `cargo fmt` before commit. Gate list, tiers, verify mark → [subsystem-taskfiles.md](./.claude/rules/subsystem-taskfiles.md) § Verify Tiers and the Verify Mark; level → `workflow-git.md` § Verification Levels; conventions → subsystem-taskfiles.md.

Single acceptance test:
```sh
cd test && uv run pytest tests/test_install.py::test_install_creates_candidate_symlink -v
```

**Project toolchain.** `ocx.toml` pins every tool to an exact version equal to `ocx.lock`. `[tools]`: `actionlint`, `agg`, `bazel`, `cosign`, `git-cliff`, `lychee`, `node`, `pnpm`, `prek`, `python` (CPython 3.14, which uv prefers through root `uv.toml` and the Bazel acceptance runner pins), `shellcheck`, `shfmt`, `task`, `uv`, `zot`. Role groups: `[group.lint.tools]` (`prek`, `gitleaks`, `grim`, `uv`, `actionlint`), `[group.test.tools]` (`zot`; `ocx-previous`, last published `ocx` the nesting tests drive — `test/src/previous_release.py`; `otelcol`, collector the telemetry export test sends to — `test/src/otelcol.py`; `nu` and `pwsh`, live shells `test/src/shell_matrix.py` falls back to when not on `PATH`, so those acceptance cases run instead of skipping — only shells with a build for all six platforms can live here, since a bare `ocx pull` resolves every group on every host: fish and elvish stay `PATH`-or-skip), `[group.docs.tools]` (`cargo-cyclonedx`, SBOM page), `[group.release.tools]` (`git-cliff`). `gitleaks`, `grim`, `cargo-cyclonedx` exist only in groups: reach with `ocx exec -g <group> -- <tool>`. `build` is declared empty because CI installs `default,<role>` and ocx rejects an undeclared group. `ocx self setup` wires a per-prompt hook that puts the default set on `PATH` on `cd` in and removes it on leave (bash, zsh, fish, PowerShell, elvish, nushell; `ocx.toml`/`ocx.lock` reconciled each prompt). CI bootstraps the same set via the `setup-ocx` action. darwin/amd64 and windows/arm64 are not supported development hosts: several pinned tools have no build for them, so the default group cannot be composed there; CI legs on those hosts install the `test` group only. Repo taskfiles call tools directly — no `ocx package exec` wrapping; only template-owned `taskfiles/baseline.taskfile.yml` goes through `ocx exec -g lint --`. One-off overrides (freshly built ocx, shell with no hook): prefix `ocx exec -- <cmd>`. Details → [project-toolchain.mdx](./website/src/content/docs/guides/project-toolchain.mdx) § Shell activation.

Lint tooling setup (one-off): first `ocx pull` (or `task`) materializes symlinks under `~/.ocx/`. Toolchain resolves from `ocx.lock` alone — no committed index copy; tool bumps go through `ocx add` / `ocx lock`.

**Bazel.** Bazel 9.2.0 is the graph over the same crates cargo sees (`rules_rs` resolves them from `Cargo.lock`, hermetic `@llvm` C/C++ toolchain, `task cross:build TARGET=<triple>` cross-builds every platform from Linux). In `task verify` cargo remains only for fmt, deny and about/metadata; clippy (`rust:clippy:check`), rustdoc ratchet (`rust:doc:ratchet`), schema generation, build, unit tests and doctests are Bazel actions. Besides `rust:clippy:check`, `rust:doc:ratchet` and `rust:build`, `task verify` runs eight Bazel gates — `bazel:pin:check` in phase 1, then `bazel:build:nobuild` → `bazel:build:drift` → `bazel:tag:guard` → `bazel:lint` → `bazel:mod:check` → `bazel:test:unit` (doctests included) → `bazel:test:accept` in phase 2. `bazel:test:accept` runs the acceptance suite as one cached `sh_test` per `test/tests/test_*.py` module (live list: `ACCEPTANCE_MODULE_TARGETS` in `scripts/bazel_gate_proofs.py`), concurrently (`--local_test_jobs` on the task's command line, never an rc file), each on its own zot registries (the toolchain's `@tools//:zot` is a `data` input of every target). Results cached: an unchanged tree runs only the uncached residual (`tests/test_windows_shim.py` on `UNCACHED_MODULES`); an edited module re-runs itself plus importers (`module_data`); an edit to `//test:suite_inputs` (`test/pyproject.toml`, `test/uv.lock`, `test/ocx.toml`/`ocx.lock`, `docker-compose.yml`, `test/sigstore/**`, `test/src/**`, `test/tests/` helpers) or a Rust edit changing the bytes of `//crates/ocx_cli:ocx` (a `data` input of every target; `test/bin/ocx` is a copy for the xdist path, cargo no longer builds it) re-runs every target. A file only some modules read goes in their `module_data`, not `:suite_inputs`. Structural sweeps live in the uncached T0 tier (`test/lint/`, `task test:lint:structure`). `test/SUITE_FLOOR` and skip/xfail ceilings are read from per-case JUnit reports in `target/bazel/accept/`; `task test:parallel` remains the local xdist convenience. Caching, `//test:suite_inputs`, `UNCACHED_MODULES`, `SUITE_FLOOR`, `HAND_DECLARED_READS` → [subsystem-tests.md](./.claude/rules/subsystem-tests.md) § Verification tiers; ruleset → [bazel-quality.md](./.claude/rules/bazel-quality.md). `bazel` is the one tool a plain shell cannot reach: every call goes through `ocx exec bazel -- <cmd>`, a bare `bazel query` included, or gates exit 1 on their reader floors (DX-42). `.bazelversion` and `MODULE.bazel` are pinned; `bazel:pin:check` is the authority. No gate reads the *host*, where a first build fails: `task bazel:doctor` does (toolchain pin, `~/.bazelrc` host block, cache reader credential, caches); `/init-bazel-config` is the same script plus prompts. Host state belongs in `~/.bazelrc`, never `.bazelrc.user` — one worktree per agent task would need the file re-created in each. Decision: [`adr_bazel_build_adoption.md`](./.claude/artifacts/adr_bazel_build_adoption.md).

## Architecture

26 workspace members (`members = ["crates/*"]`), Rust 2024, resolver v3. `scripts/crate_map.toml` = dependency map and only allowed-edge table; per-crate ownership → [arch-principles.md](./.claude/rules/arch-principles.md) § Crate Layout; split → [`adr_crate_split_workspace.md`](./.claude/artifacts/adr_crate_split_workspace.md). Tiers:

- interface: `ocx_exit` (`ExitCode`, `error.detail` slug, classification traits)
- internal: `ocx_exit_derive`, `ocx_store`, `ocx_shell`, `ocx_project`, `ocx_package_manager`, `ocx_announce`, `ocx_telemetry`, `ocx_script` (Starlark host API and the `patch.v2` matcher vocabulary), `ocx_setup`, `ocx_test_support` (dev-dependency only)
- ecosystem: `ocx_env`, `ocx_util`, `ocx_launch`, `ocx_console`, `ocx_oci`, `ocx_trust`, `ocx_sign`, `ocx_config`, `ocx_index`, `ocx_package`, `ocx_python`
- `ocx_sdkgen` [internal; its CLI is an interface]: published-document contract (schema subset for `reports`, `errors`, `cli.json`, and its lint) and the generator that turns it into an SDK per language

Three are not tier crates: `ocx_cli` [interface] is the application layer (argv, context, commands, reports, and the error-to-exit-code chain walk plus the foreign and CLI-local error types it classifies, pkg `ocx`); `ocx_schema` [internal] generates JSON Schema at build time; `ocx_shim` [interface] is the Windows `.exe` launcher and its wire ABI.

The mirror tool lives in its own repo: [ocx-sh/ocx-mirror](https://github.com/ocx-sh/ocx-mirror) (vendors ocx as submodule). Three deps patched to submodules under `external/`: `oci-client` (`rust-oci-client`), `docker_credential`, `sigstore` (`sigstore-rs`).

Subsystem rules auto-load on path match. Read the relevant one before work on that area: table → [.claude/rules.md](./.claude/rules.md) § By subsystem.

## Environment Variables

Canonical reference → [`website/src/content/docs/reference/environment.md`](./website/src/content/docs/reference/environment.md).

## Deep Context

- [`product-context.md`](./.claude/rules/product-context.md) — vision, competitors, use cases
- [`arch-principles.md`](./.claude/rules/arch-principles.md) — design principles, glossary, ADR index (auto-loads on Rust)
- [`website/src/content/docs/explanation/storage.mdx`](./website/src/content/docs/explanation/storage.mdx) — three-store architecture; versioning, locking and auth live in `explanation/versioning.mdx`, `guides/lock-and-reproduce.mdx` and `guides/authenticate.mdx`

## Core Principles

Eight principles distill every rule, skill, standard. Deep dive: [`quality-core.md`](./.claude/rules/quality-core.md) (SOLID/DRY/KISS/YAGNI).

### 1. Understand First
Read before write. Grep before create. Never modify unread code — grep all callers before change function.

### 2. Prove It Works
Tests for customer use case first. Run before commit. Regression test per bug fix. All gates pass — tests, linter, types, build. Inside a hex run, step commits and merges on hex-owned branches skip verification (`--no-verify` allowed); the run's integration and release gates satisfy this rule.

### 3. Keep It Safe
No secrets in code — env vars / secret managers. Validate external input. Parameterized queries only. Least privilege. Flag vulnerabilities immediately.

### 4. Keep It Simple
Small functions, single responsibility. No premature abstraction — three similar lines beat bad helper. Delete dead code. Avoid `any` types. Fix warnings. Comments explain *why*, never *what*.

### 5. Don't Repeat Yourself
Check `.claude/skills/` before ad-hoc gen. Follow existing patterns. Single source of truth for business logic. Extract on real duplication, not incidental.

### 6. Ship It
Work on branch, never main. Commit iteratively. **Never push to remote** — human decides. Push triggers CI, real cost.

### 7. Leave a Trail
Planning artifacts → `./.claude/artifacts/`. ADRs for architectural decisions. Name things so next person understand.

### 8. Learn and Adapt
On user feedback or corrections, evaluate if insight should persist as AI config update (rules/skills/agents) — not just memory.

## Tech Stack

@.claude/rules/product-tech-strategy.md

## Workflow

**Worktrees**: Four git worktrees, fixed branches:

| Directory | Branch |
|-----------|--------|
| `ocx` | `goat` |
| `ocx-evelynn` | `evelynn` |
| `ocx-sion` | `sion` |
| `ocx-soraka` | `soraka` |

**Parallel Agents**: Implementation agents run in git worktrees under `.agents/worktrees/<slug>` (gitignored). Plans MUST be parallel-capable by design: file-disjoint work packages, explicit dependency DAG, contract-first stubs. Details → [workflow-workers.md](./.claude/rules/workflow-workers.md) "Parallel Worktree Execution".

Commits: [Conventional Commits](https://www.conventionalcommits.org/); no `Co-Authored-By` trailers; `chore:` for AI settings/AGENTS.md/tooling (no changelog). Format → [workflow-git.md](./.claude/rules/workflow-git.md).

Dev cycle: `task checkpoint` (amends single "Checkpoint" commit). **Before finalize, a conventional commit does not need the full `task verify`:** run the checks the change needs — none for docs, one run after a batch of commits — then `task verify:mark`, the unconditional escape hatch (merge commits included; name the deferral in the commit body). CI is the full gate, finalize included. Landing: `/hex-finalize` (clean → conventional commits → fast-forward onto main). Full → [workflow-git.md](./.claude/rules/workflow-git.md).

Planning flow: ADR → Design Spec → Plan → Implementation. Artifacts → `./.claude/artifacts/`; templates → `./.claude/templates/artifacts/`. Filename patterns: `adr_<topic>.md`, `system_design_<comp>.md`, `design_spec_<comp>.md`, `plan_<task>.md`, `security_audit_<date>.md`.

## Skills & Personas

Source of truth for repo-owned rules, skills and agents is `agentic/`; grim renders it into `.claude/`, `.opencode/`, `.codex/` and `.agents/skills/`, and `task agentic:check` (lint tier) fails on drift. Never edit a render.

Persona skills (`/builder`, `/qa-engineer`, `/security-auditor`, `/code-check`) + `/init-bazel-config` (host setup for a first Bazel build) + ticket triage (`/rca` bugs, `/assess` features, `/fix` RCA → plan, `/sweep-issues` many small issues → one pull request) + the vendored hex multi-agent bundle (`/hex-discuss`, `/hex-architect`, `/hex-plan`, `/hex-execute`, `/hex-review`, `/hex-finalize`) + task skills in `.claude/skills/`. Map → "Skills by task topic" in [.claude/rules.md](./.claude/rules.md). Check before ad-hoc gen.

## Starting Work

Every task starts with [workflow-intent.md](./.claude/rules/workflow-intent.md) — classify (feature/bugfix/refactor), check GitHub for related issues/PRs, route to [workflow-feature.md](./.claude/rules/workflow-feature.md) / [workflow-bugfix.md](./.claude/rules/workflow-bugfix.md) / [workflow-refactor.md](./.claude/rules/workflow-refactor.md).

## Adversarial Review

When an adversarial review is delegated to you (`/codex:adversarial-review`, `/nox-review`): read this file and the subsystem rules for the touched paths first, since the author worked against them. Challenge design choices, not style (`cargo fmt` owns formatting): the assumptions the approach depends on and where it fails in practice, especially CLI types leaking into a library crate. Do not critique the load-bearing decisions here or in `product-tech-strategy.md` (Tokio, Rust 2024, OCI-backed storage, never push, commit format). Attack surfaces → [quality-security.md](./.claude/rules/quality-security.md). Report concrete paths and lines, grouped Block / Warn / Suggest as defined in [quality-core.md](./.claude/rules/quality-core.md).

## Non-interactive Shell

Aliases may make `cp`, `mv` and `rm` prompt and hang an agent: use `cp -f`, `mv -f`, `rm -f`, `rm -rf`, `cp -rf`, and `ssh -o BatchMode=yes`, `scp -o BatchMode=yes`, `apt-get -y`.
