# OCX Rule Catalog

Entry point for `.claude/rules/`. Path-scoped rules fire only on file edit match, so not during planning, research or architecture before code exists. Use catalog then: scan "By concern" before drafting plans, ADRs, RFCs, research; "By subsystem" / "By language" when onboarding an area. Updating AI config → "AI config changes" row in "By concern". Editing code whose rule auto-loads via `paths:` → no need to re-read here.

## How to update this catalog

Repo-owned rules, skills and agents are authored under `agentic/` and rendered by grim into every client (`.claude/`, `.opencode/`, `.codex/`, `.agents/skills/`): edit the source, run `task agentic:check`, commit source, `grimoire.lock` and renders together. A new one is declared with `grim add ./agentic/<kind>/<name>`. Links here keep pointing at the `.claude/` render.

Any `.claude/rules/` change reflects here in same commit:

- New rule → add row in relevant tables
- Deleted rule → remove all references
- Changed `paths:` glob → update "By auto-load path"
- New skill → add to "Skills by task topic"

`.claude/tests/test_ai_config.py` fails on drift. Run `task claude:tests` before committing catalog changes.

## By concern — "if you care about X, consult these"

| Concern | Rules & skills |
|---|---|
| Product vision / positioning / competitors | [product-context.md](./rules/product-context.md) — canonical identity doc; update when positioning shifts (Update Protocol at its bottom) |
| Adopting a third-party library or tool | [product-tech-strategy.md](./rules/product-tech-strategy.md), [subsystem-deps.md](./rules/subsystem-deps.md), skill `deps`, `quality-{lang}.md` |
| Starting any task (work-type routing) | [workflow-intent.md](./rules/workflow-intent.md) (global) — classifies work, checks GitHub context, routes to workflow |
| Designing a new feature | [arch-principles.md](./rules/arch-principles.md), [workflow-feature.md](./rules/workflow-feature.md), `subsystem-{target}.md`, skill `hex-architect` |
| Fixing a bug | [workflow-bugfix.md](./rules/workflow-bugfix.md) — Reproduce → RCA → Regression Test → Fix → Verify; skills `rca`, `fix` |
| Refactoring code | [workflow-refactor.md](./rules/workflow-refactor.md) — Safety Net → Scope → Transform → Verify → Repeat |
| Website / docs work | [quality-typescript.md](./rules/quality-typescript.md), [quality-vite.md](./rules/quality-vite.md), [subsystem-website.md](./rules/subsystem-website.md), [docs-style.md](./rules/docs-style.md), [docs-quality.md](./rules/docs-quality.md), [ux-quality.md](./rules/ux-quality.md) (rendered pages: accessibility, states, text, actions), skills `docs`, `ux-review` |
| Security-sensitive change | [quality-security.md](./rules/quality-security.md), [subsystem-ci.md](./rules/subsystem-ci.md), skill `security-auditor` |
| CLI command changes | [subsystem-cli.md](./rules/subsystem-cli.md), [subsystem-cli-api.md](./rules/subsystem-cli-api.md), [subsystem-cli-commands.md](./rules/subsystem-cli-commands.md), skill `cli-arguments` (flags, operands, verbs, env and config binding, deprecation windows) |
| Shell activation / per-prompt env reconciliation, consent stamps | [subsystem-cli.md](./rules/subsystem-cli.md) (`ocx shell state`; § Shell Startup and Prompt Output: a new terminal prints nothing), [subsystem-file-structure.md](./rules/subsystem-file-structure.md) (`state/projects/<key>/` layout), `arch-principles.md` (ADR index + State glossary) |
| Changing a machine-facing surface (a key of `ocx.toml`, `ocx.lock` or `config.toml`, `--format json` report, error document, exit code or slug, `OCX_*` env variable, flag grammar, `cli.json`) | [subsystem-interface-contract.md](./rules/subsystem-interface-contract.md) — style guide IC-01…IC-22, naming rule R1…R12, pin table (K1…K17, P1…P9), counterpart table, semantic-break checklist; decision record `adr_interface_freeze.md`, term guard `website/tests/schema-terms.test.mjs`, reader policy `website/src/content/docs/stability.md`; [subsystem-cli-api.md](./rules/subsystem-cli-api.md), [subsystem-metadata-schema.md](./rules/subsystem-metadata-schema.md); skills `cli-arguments` (argument surface), `json-documents` (document shape, naming, versioning, schemas), `ux-agent-interfaces` (machine output, error envelope), `cli-json-review` (audit) |
| CLI help / `--help` text wording | [quality-cli-help.md](./rules/quality-cli-help.md), [subsystem-cli.md](./rules/subsystem-cli.md), [quality-rust.md](./rules/quality-rust.md) (two-register), skill `ux-cli` (help layout, `--version`, error wording, destructive-command flags) |
| Adding a CLI verb (smoke marker + `SUITE_FLOOR` obligation) | [subsystem-cli-commands.md](./rules/subsystem-cli-commands.md) § Command Summary, [subsystem-tests.md](./rules/subsystem-tests.md) § Smoke Tier and Guards |
| Shell or PowerShell scripts, installers (`install.sh`, `install.ps1`), a shell emitter or rc editor, a failing script or CI `run:` step | [shell-quality.md](./rules/shell-quality.md), [powershell-quality.md](./rules/powershell-quality.md), [quality-bash.md](./rules/quality-bash.md), skills `installer-script`, `shell-integration`, `shell-port`, `shell-diagnose` |
| Writing tests | [subsystem-tests.md](./rules/subsystem-tests.md), [quality-python.md](./rules/quality-python.md), [quality-rust.md](./rules/quality-rust.md), skill `qa-engineer` |
| Diagnosing a slow or hung acceptance run | [subsystem-tests.md](./rules/subsystem-tests.md) "Observing a Running Suite" — slow-vs-hung discriminator; the three checks that lie (piped exit codes, `find`, parent CPU time) |
| Metadata / schema changes | [subsystem-metadata-schema.md](./rules/subsystem-metadata-schema.md), [subsystem-package.md](./rules/subsystem-package.md) |
| CI / workflows | [subsystem-ci.md](./rules/subsystem-ci.md), [workflow-release.md](./rules/workflow-release.md) |
| AI config changes | [meta-ai-config.md](./rules/meta-ai-config.md) + this catalog, skill `meta-maintain-config` |
| GitHub issues & PRs / planning artifacts | [workflow-github.md](./rules/workflow-github.md), [workflow-feature.md](./rules/workflow-feature.md) |
| Commits, branches, rebasing, landing on main | [workflow-git.md](./rules/workflow-git.md), skills `commit`, `hex-finalize` |
| Choosing how much to verify before a commit (docs: none; batches; merges; `verify:mark` always allowed) | [workflow-git.md](./rules/workflow-git.md) § Verification Levels |
| Plan progress tracking (Status block + `.claude/state/current_plan.md`) | [meta-ai-config.md](./rules/meta-ai-config.md) "Plan Status Protocol", skills `hex-plan`, `hex-execute`, `hex-review`, `commit`, `hex-finalize`, `next` |
| Multi-agent (hex) workflows | [workflow-workers.md](./rules/workflow-workers.md), [workflow-feature.md](./rules/workflow-feature.md), skills `hex-plan`, `hex-execute`, `hex-review` |
| Code quality audit | [quality-core.md](./rules/quality-core.md), `quality-{lang}.md`, skill `code-check` |
| Error type design (Rust) | [quality-rust.md](./rules/quality-rust.md), [quality-rust-errors.md](./rules/quality-rust-errors.md) |
| CLI exit code design (Rust) | [quality-rust.md](./rules/quality-rust.md), [quality-rust-exit-codes.md](./rules/quality-rust-exit-codes.md) |
| Env composition / visibility / entrypoints | [subsystem-package-manager.md](./rules/subsystem-package-manager.md), [subsystem-package.md](./rules/subsystem-package.md), website `reference/env-composition.md` |
| Starlark host API (`ocx package test --script`, typed values) | [subsystem-script.md](./rules/subsystem-script.md), [subsystem-tests.md](./rules/subsystem-tests.md) |
| The launcher (`ocx_shim`) or `ocx_launch`: size budget, allowed dependencies, record invariants, command lookup | [subsystem-launcher.md](./rules/subsystem-launcher.md), [subsystem-ci.md](./rules/subsystem-ci.md) (shim workflow), [subsystem-package-manager.md](./rules/subsystem-package-manager.md) (launcher writer) |
| Taskfiles / build pipeline / caching | [subsystem-taskfiles.md](./rules/subsystem-taskfiles.md) |
| A Bazel build that never worked on this host (toolchain pin, `~/.bazelrc`, cache credential) | skill `init-bazel-config`, `task bazel:doctor` — [bazel-quality.md](./rules/bazel-quality.md) is the ruleset, this is the machine |
| Releases | [workflow-release.md](./rules/workflow-release.md) |
| Testing an unreleased build from another repository or an e2e run (canary, pull request build address) | [workflow-release.md](./rules/workflow-release.md) § Testing an unreleased build |
| Bazel builds (`BUILD`/`MODULE.bazel`/Starlark) | [bazel-quality.md](./rules/bazel-quality.md) (shareable), skills `bazel-adopt`, `bazel-diagnose` |
| Writing a flag into `.bazelrc`, a workflow or an rc file | [bazel-quality.md](./rules/bazel-quality.md) § BZL-FLAG-11 — prove it on the pinned binary's **two** help surfaces first; empty output is not a pass |
| Bazel cache, credentials, `.bazelignore`, the module lockfile | [bazel-quality.md](./rules/bazel-quality.md) (shareable), [subsystem-taskfiles.md](./rules/subsystem-taskfiles.md) (`task` is the only entry point), [subsystem-ci.md](./rules/subsystem-ci.md) (which lane may write) |
| Source comments and doc comments (length caps, guards, record pointers, process IDs, rendered help/schema text) | [code-docs.md](./rules/code-docs.md), skill `code-docs-cleanup` |
| Instrumentation, usage telemetry, trace and run identity across processes and CI, Collector configs, build-tool traces | [telemetry-quality.md](./rules/telemetry-quality.md), skills `telemetry-review`, `telemetry-instrument`, `telemetry-correlate` |
| Dashboards, alert and recording rules, SLOs, queries over exported telemetry | [telemetry-dashboards.md](./rules/telemetry-dashboards.md), skill `telemetry-analyze` |
| Hex mode state (discussion artifacts, `/hex-finalize` backup refs, re-anchor after compaction) | [hex-state.md](./rules/hex-state.md) (global), skills `hex-discuss`, `hex-finalize` |

## By language

| Language | Quality rule | Related |
|---|---|---|
| Rust | [quality-rust.md](./rules/quality-rust.md) | [rust-quality.md](./rules/rust-quality.md), [rust-cargo.md](./rules/rust-cargo.md), [quality-rust-errors.md](./rules/quality-rust-errors.md), [quality-rust-exit-codes.md](./rules/quality-rust-exit-codes.md), [arch-principles.md](./rules/arch-principles.md), [quality-core.md](./rules/quality-core.md), [subsystem-deps.md](./rules/subsystem-deps.md) |
| Python (acceptance tests) | [quality-python.md](./rules/quality-python.md) | [subsystem-tests.md](./rules/subsystem-tests.md), [python-quality.md](./rules/python-quality.md) (shareable), [python-packaging.md](./rules/python-packaging.md) (shareable) |
| TypeScript (website) | [quality-typescript.md](./rules/quality-typescript.md) | [quality-vite.md](./rules/quality-vite.md), [subsystem-website.md](./rules/subsystem-website.md), [typescript-quality.md](./rules/typescript-quality.md) (shareable), [typescript-packaging.md](./rules/typescript-packaging.md) (shareable) |
| Bash (tasks, hooks) | [quality-bash.md](./rules/quality-bash.md) | [shell-quality.md](./rules/shell-quality.md) (vendored; every shell dialect, CI `run:` steps, Taskfile items) |
| PowerShell | [powershell-quality.md](./rules/powershell-quality.md) | [shell-quality.md](./rules/shell-quality.md) (vendored) |
| Astro / Starlight | [quality-vite.md](./rules/quality-vite.md) | [subsystem-website.md](./rules/subsystem-website.md), [docs-style.md](./rules/docs-style.md), [ux-quality.md](./rules/ux-quality.md) (shareable) |

## By subsystem

Mirrors `AGENTS.md` subsystem table. Catalog = single source of truth; `AGENTS.md` may summarize or point here.

| Subsystem | Rule | Path scope |
|---|---|---|
| OCI registry/index | [subsystem-oci.md](./rules/subsystem-oci.md) | `crates/ocx_oci/**`, `crates/ocx_index/**`, `crates/ocx_sign/**`, `external/rust-oci-client/**`, `external/sigstore-rs/**` |
| Storage/symlinks | [subsystem-file-structure.md](./rules/subsystem-file-structure.md) | `crates/ocx_store/src/**` |
| Package metadata | [subsystem-package.md](./rules/subsystem-package.md) | `crates/ocx_package/src/**` |
| Package manager | [subsystem-package-manager.md](./rules/subsystem-package-manager.md) | `crates/ocx_package_manager/src/**` |
| CLI commands/API | [subsystem-cli.md](./rules/subsystem-cli.md) | `crates/ocx_cli/src/**` |
| Acceptance tests | [subsystem-tests.md](./rules/subsystem-tests.md) | `test/**` |
| Script host API | [subsystem-script.md](./rules/subsystem-script.md) | `crates/ocx_script/src/**` |
| Launcher | [subsystem-launcher.md](./rules/subsystem-launcher.md) | `crates/ocx_shim/**`, `crates/ocx_launch/**` |
| Website/docs | [subsystem-website.md](./rules/subsystem-website.md) | `website/**` |
| CI / workflows | [subsystem-ci.md](./rules/subsystem-ci.md) | `.github/workflows/**` |
| Dependencies | [subsystem-deps.md](./rules/subsystem-deps.md) | `Cargo.toml`, `deny.toml`, `.licenserc.toml` |
| Taskfiles | [subsystem-taskfiles.md](./rules/subsystem-taskfiles.md) | `taskfile.yml`, `taskfiles/**/*.yml`, `**/taskfile.yml` |
| Machine interface | [subsystem-interface-contract.md](./rules/subsystem-interface-contract.md) | `crates/ocx_env/**`, `crates/ocx_config/src/**`, `crates/ocx_project/src/{config,lock}.rs`, `crates/ocx_exit/**`, `crates/ocx_exit_derive/**`, `crates/ocx_schema/**`, `crates/ocx_sdkgen/**`, `crates/ocx_cli/src/{api/data,command,options,exit}/**`, `crates/ocx_cli/src/{error_document,app/context_options}.rs`, `website/src/content/docs/reference/environment.md`, `website/src/content/docs/reference/command-line/**` |
| Bazel workspace | [bazel-quality.md](./rules/bazel-quality.md) (shareable) | `MODULE.bazel`, `MODULE.bazel.lock`, `.bazelrc`, `.bazelversion`, `.bazelignore`, `**/BUILD.bazel`, `**/*.bzl` |

## By auto-load path — "what fires when you edit"

| Edit path | Rules that auto-load |
|---|---|
| `**/*.rs` | [rust-quality.md](./rules/rust-quality.md), [quality-rust.md](./rules/quality-rust.md), [quality-rust-errors.md](./rules/quality-rust-errors.md), [quality-rust-exit-codes.md](./rules/quality-rust-exit-codes.md) (+ [arch-principles.md](./rules/arch-principles.md) under `crates/**`, `external/**`) |
| `**/Cargo.toml`, `**/Cargo.lock` | [quality-rust.md](./rules/quality-rust.md) |
| `**/Cargo.toml`, `**/rustfmt.toml`, `**/deny.toml`, `**/rust-toolchain.toml` | [rust-cargo.md](./rules/rust-cargo.md) |
| `Cargo.toml`, `crates/*/Cargo.toml`, `deny.toml`, `.licenserc.toml` | [subsystem-deps.md](./rules/subsystem-deps.md) |
| `crates/ocx_oci/**`, `crates/ocx_index/**`, `crates/ocx_sign/**`, `external/rust-oci-client/**`, `external/sigstore-rs/**` | + [subsystem-oci.md](./rules/subsystem-oci.md) |
| `crates/ocx_store/src/**`, `crates/ocx_util/src/fs/symlink.rs` | + [subsystem-file-structure.md](./rules/subsystem-file-structure.md) |
| `crates/ocx_script/src/**`, `test/tests/test_package_test_script.py` | + [subsystem-script.md](./rules/subsystem-script.md) |
| `crates/ocx_shim/**`, `crates/ocx_launch/**` | + [subsystem-launcher.md](./rules/subsystem-launcher.md) |
| `crates/ocx_package/src/**` | + [subsystem-package.md](./rules/subsystem-package.md) |
| `crates/ocx_package_manager/src/**` | + [subsystem-package-manager.md](./rules/subsystem-package-manager.md) |
| `crates/ocx_package/src/metadata/**`, `crates/ocx_schema/**` | + [subsystem-metadata-schema.md](./rules/subsystem-metadata-schema.md) |
| `crates/ocx_cli/src/**` | + [subsystem-cli.md](./rules/subsystem-cli.md), [quality-cli-help.md](./rules/quality-cli-help.md) |
| `crates/ocx_cli/src/api/**`, `crates/ocx_cli/src/command/**` | + [subsystem-cli-api.md](./rules/subsystem-cli-api.md), [subsystem-cli-commands.md](./rules/subsystem-cli-commands.md) |
| `crates/ocx_env/**`, `crates/ocx_config/src/**`, `crates/ocx_project/src/config.rs`, `crates/ocx_project/src/lock.rs`, `crates/ocx_cli/src/api/data/**`, `crates/ocx_cli/src/command/**`, `crates/ocx_cli/src/options/**`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/error_document.rs`, `crates/ocx_cli/src/exit/**`, `crates/ocx_exit/**`, `crates/ocx_exit_derive/**`, `crates/ocx_schema/**`, `crates/ocx_sdkgen/**`, `website/src/content/docs/reference/environment.md`, `website/src/content/docs/reference/command-line/**` | + [subsystem-interface-contract.md](./rules/subsystem-interface-contract.md) |
| `test/**` | [subsystem-tests.md](./rules/subsystem-tests.md) |
| `test/**/*.py`, `**/*.py` | + [quality-python.md](./rules/quality-python.md), [python-quality.md](./rules/python-quality.md) |
| `**/pyproject.toml`, `**/uv.lock` | [python-packaging.md](./rules/python-packaging.md) |
| `website/**` | [quality-typescript.md](./rules/quality-typescript.md), [quality-vite.md](./rules/quality-vite.md), [subsystem-website.md](./rules/subsystem-website.md), [docs-style.md](./rules/docs-style.md), [docs-quality.md](./rules/docs-quality.md), [product-context.md](./rules/product-context.md) |
| `**/*.ts`, `**/*.tsx`, `**/tsconfig*.json` | [quality-typescript.md](./rules/quality-typescript.md), [typescript-quality.md](./rules/typescript-quality.md) |
| `**/package.json`, `**/eslint.config.*`, `**/biome.json(c)` | [typescript-packaging.md](./rules/typescript-packaging.md) |
| `**/vite.config.*`, `**/astro.config.*` | [quality-vite.md](./rules/quality-vite.md) |
| `**/*.astro`, `**/*.tsx`, `**/*.jsx`, `**/*.vue`, `**/*.svelte`, `**/*.html`, `**/*.css`, `**/*.scss` | [ux-quality.md](./rules/ux-quality.md) |
| `**/*.sh`, `**/*.bash` | [quality-bash.md](./rules/quality-bash.md), [shell-quality.md](./rules/shell-quality.md) (which also loads on workflow, action and taskfile YAML) — the one git hook this repository writes lives at `scripts/pre-push.sh` and is *copied* under the name git insists on, so the source keeps its suffix and stays linted |
| `**/*.ps1`, `**/*.psm1` | [powershell-quality.md](./rules/powershell-quality.md) |
| Files named for telemetry (`**/*telemetry*`, `**/*otel*`, `**/*otlp*`, `**/observability*`, `**/analytics/**`), CI workflow and action YAML, `.gitlab-ci.yml`, `**/.bazelrc`, Collector configs | [telemetry-quality.md](./rules/telemetry-quality.md) |
| `**/dashboards/**/*.json`, `**/*dashboard*.py`, `**/*.rules.yml`, `**/alerting/**`, `**/*.sloth.yml`, `**/telemetry*/queries/**/*.sql`, `**/*.promql`, `**/*.logql`, `**/*.traceql`, `**/pint.hcl` | [telemetry-dashboards.md](./rules/telemetry-dashboards.md) |
| `**/BUILD.bazel`, `**/BUILD`, `**/*.bzl`, `**/*.star`, `**/*.scl`, `**/MODULE.bazel`, `**/MODULE.bazel.lock`, `**/REPO.bazel`, `**/WORKSPACE`, `**/WORKSPACE.bazel`, `**/WORKSPACE.bzlmod`, `**/.bazelrc`, `**/*.bazelrc`, `**/.bazelrc.*`, `**/.bazelversion`, `**/.bazelignore` | [bazel-quality.md](./rules/bazel-quality.md) |
| Source files (`**/*.rs`, `**/*.py`, `**/*.ts`, `**/*.go`, … — the rule's `paths:` list) | [code-docs.md](./rules/code-docs.md) |
| `.github/workflows/**`, `.github/actions/**`, `renovate.json` | [subsystem-ci.md](./rules/subsystem-ci.md), [quality-security.md](./rules/quality-security.md) |
| `.github/ISSUE_TEMPLATE/**` | [workflow-github.md](./rules/workflow-github.md) |
| `cliff.toml`, `CHANGELOG.md`, release workflows | [workflow-release.md](./rules/workflow-release.md), [workflow-git.md](./rules/workflow-git.md), [docs-quality.md](./rules/docs-quality.md) |
| `taskfile.yml`, `taskfiles/**/*.yml`, `**/taskfile.yml` | [subsystem-taskfiles.md](./rules/subsystem-taskfiles.md) |
| `crates/**`, `test/**`, `website/**`, `.claude/**`, `Cargo.toml`, `Cargo.lock` | [workflow-bugfix.md](./rules/workflow-bugfix.md), [workflow-refactor.md](./rules/workflow-refactor.md) — source-work-surface scope per `adr_ai_config_path_scope_correction.md`; co-firing with subsystem rules is intended |
| `.claude/**` | [meta-ai-config.md](./rules/meta-ai-config.md) |
| `.claude/agents/**`, `.claude/skills/hex-*/**` | + [workflow-workers.md](./rules/workflow-workers.md), [workflow-feature.md](./rules/workflow-feature.md) |

Globals (always loaded or imported into `AGENTS.md`): [quality-core.md](./rules/quality-core.md), [product-tech-strategy.md](./rules/product-tech-strategy.md), [workflow-intent.md](./rules/workflow-intent.md), [hex-state.md](./rules/hex-state.md), this catalog.

Scoped workflow rules (path match, consumed by skills on demand): `quality-security.md`, `workflow-github.md`, `workflow-git.md` — paths in the table above.

## Declared Path-Scope Overlaps

Every pair of rules sharing a `paths:` pattern needs a declared group. Undeclared overlaps fail `test_path_overlaps_declared_or_absent`.

Exempt from overlap detection (intended broad coupling):

- Shareable `quality-*.md` — co-fire with subsystem rules on language globs.
- `workflow-bugfix.md` / `workflow-refactor.md` — source-work-surface scope per `adr_ai_config_path_scope_correction.md`; co-firing intended.

| Declared group | Shared scope |
|---|---|
| `quality-security.md` + `subsystem-ci.md` | `.github/workflows/**`, `.github/actions/**` |
| `workflow-git.md` + `workflow-release.md` + `docs-quality.md` | `CHANGELOG.md`, `cliff.toml` |
| `docs-style.md` + `subsystem-website.md` + `product-context.md` + `docs-quality.md` | `website/**` |
| `product-context.md` + `workflow-feature.md` | `.claude/artifacts/**` |
| `subsystem-cli-api.md` + `subsystem-cli-commands.md` + `subsystem-interface-contract.md` | `crates/ocx_cli/src/command/**` |
| `subsystem-metadata-schema.md` + `subsystem-interface-contract.md` | `crates/ocx_schema/**` |
| `workflow-feature.md` + `workflow-workers.md` | `.claude/agents/**`, `.claude/skills/hex-*/**` |
| `subsystem-script.md` + `subsystem-tests.md` | `test/tests/test_package_test_script.py` |
| `code-docs.md` + `rust-quality.md` | `**/*.rs` |
| `code-docs.md` + `bazel-quality.md` | `**/BUILD.bazel`, `**/BUILD`, `**/*.bzl`, `**/*.star`, `**/MODULE.bazel`, `**/WORKSPACE`, `**/WORKSPACE.bazel` |
| `code-docs.md` + `python-quality.md` | `**/*.py` |
| `code-docs.md` + `shell-quality.md` | `**/*.sh`, `**/*.bash`, `**/*.zsh` |
| `code-docs.md` + `powershell-quality.md` | `**/*.ps1`, `**/*.psm1` |
| `shell-quality.md` + `subsystem-taskfiles.md` | `**/taskfile.yml` |
| `bazel-quality.md` + `telemetry-quality.md` | `**/.bazelrc` |
| `shell-quality.md` + `telemetry-quality.md` | `**/.github/workflows/*.yml`, `**/.github/workflows/*.yaml`, `**/action.yml`, `**/action.yaml`, `**/.gitlab-ci.yml` |
| `code-docs.md` + `typescript-quality.md` | `**/*.ts`, `**/*.tsx`, `**/*.mts`, `**/*.cts` |
| `code-docs.md` + `ux-quality.md` | `**/*.tsx`, `**/*.jsx`, `**/*.vue`, `**/*.svelte`, `**/*.astro` |
| `typescript-quality.md` + `ux-quality.md` | `**/*.tsx` |

## Skills by task topic

| Task topic | Skill |
|---|---|
| Adding/choosing a dependency | `deps` |
| Writing docs | `docs` |
| Security review | `security-auditor` |
| Architecture decision | `hex-architect` |
| Code quality audit | `code-check` |
| Triaging a large diff — what to actually read | `review-surface` |
| Root-causing a bug ticket (read-only verdict, evidence, size) | `rca` |
| Assessing a feature request before planning | `assess` |
| Planning a fix from a bug ticket (RCA → regression-test-first plan) | `fix` |
| Clearing many small open issues at once (triage → owner rulings → one commit per issue → one pull request) | `sweep-issues` |
| Implementation / debugging | `builder` |
| Standing a Bazel build up on a new machine | `init-bazel-config` (the same checks as `task bazel:doctor`, plus the prompts) |
| Test strategy | `qa-engineer` |
| Planning a feature (multi-agent) | `hex-plan` |
| Executing a feature (multi-agent) | `hex-execute` |
| Adversarial review | `hex-review` |
| Talking a fuzzy problem through before a plan exists | `hex-discuss` |
| Cross-model adversarial review under a second harness | `nox-review` |
| Adopting Bazel in a repository, or planning the migration order | `bazel-adopt` |
| A Bazel build that is slow, missing the cache, nondeterministic or refetching | `bazel-diagnose` |
| Releases | (see [workflow-release.md](./rules/workflow-release.md)) |
| AI config maintenance | `meta-maintain-config`, `meta-validate-context` |
| Roadmap sync | `ocx-sync-roadmap` |
| Commits (working phase) | `commit` |
| Finalize branch for merge onto main | `hex-finalize` |
| Shortening or cleaning up source comments | `code-docs-cleanup` |
| Writing or auditing a one-line installer | `installer-script` |
| Code that writes shell code for several shells, or edits their rc files | `shell-integration` |
| Porting a shell script to a bash 3.2 or POSIX sh matrix | `shell-port` |
| A shell script, CI step or PowerShell installer that is already failing | `shell-diagnose` |
| Reviewing, adding or correlating usage telemetry and CI trace identity | `telemetry-review`, `telemetry-instrument`, `telemetry-correlate` |
| Querying exported telemetry, dashboards and alerts as code | `telemetry-analyze` |
| Adding, renaming or removing a flag, subcommand, operand, environment variable or config key | `cli-arguments` |
| Designing or changing a JSON document, its versioning or its JSON Schema | `json-documents` |
| Auditing a CLI's arguments and JSON output, or a release for breaking changes | `cli-json-review` |
| Help text, `--version`, error wording, destructive-command flags | `ux-cli` |
| `--format json` output for scripts and agents, error envelopes, MCP tools | `ux-agent-interfaces` |
| Reviewing accessibility and UX of a page, docs site or CLI | `ux-review` |
| Suggest next slash command from current state | `next` |