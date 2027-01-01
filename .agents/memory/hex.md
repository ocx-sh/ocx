# hex — swarm memory

Maintained by the hex skills. Small by contract: pointers and preferences,
not copies. Team-shared — commit it.

## Pointers

- Verification: `CLAUDE.md` › "Build & Development" — `task verify:scoped
  --force` never per step or per merge (steps run the narrowest test they
  touched; commits and merges use `--no-verify`); **no local full `task verify`,
  integration gate and `/hex-finalize` included** (owner, 2026-10-26: 20–30 min here) —
  run what the series touched, then `task verify:mark`; CI's sharded pipeline is the
  full gate. `task` = fast check.
- Research artifacts: `.claude/artifacts/research_<topic>.md` (project
  convention, per `.claude/templates/artifacts/adr.template.md`; committed).
  `hex-discuss` lanes default to `.agents/research/` (gitignored) — copy into
  `.claude/artifacts/` before an ADR cites them (re-pointed 2026-09-06).
- Plan / ADR conventions: `CLAUDE.md` › "Workflow" — planning flow
  ADR → Design Spec → Plan; artifacts in `.claude/artifacts/` (patterns
  `adr_<topic>.md`, `design_spec_<comp>.md`, `plan_<task>.md`), templates
  in `.claude/templates/artifacts/`. Plan Status protocol:
  `.claude/rules/meta-ai-config.md` › "Plan Status Protocol" (active plans
  in `.claude/state/plans/`, pointer in `.claude/state/current_plan.md`).
- Product knowledge: `.claude/rules/product-context.md` — canonical
  identity doc (positioning, users, competitors), indexed from `CLAUDE.md`.
- Key rules: catalog `.claude/rules.md` ("By concern" table); architecture
  boundaries + ADR index `.claude/rules/arch-principles.md`.
  Security-sensitive paths: `.github/workflows/**`, `.github/actions/**`
  (`.claude/rules/quality-security.md`), `crates/ocx_oci/**` and
  `crates/ocx_sign/**` (auth/SSRF/wire formats per the CLAUDE.md model
  policy), `crates/ocx_trust/**` (who may sign), `crates/ocx_config/**`
  (which registries may be reached over plain HTTP, which extra CA roots are
  trusted, which `[shell.consent]` grants stand) and `crates/ocx_store/**`
  (the on-disk layout every install writes through).
- Worktrees: default `.agents/worktrees/` (gitignored, `.gitignore:50`).
- Federation: this repo is the **lead**. Satellite keys, for plans carrying a
  `Repo` column:
  - `mirror-asciinema` → `/home/mherwig/dev/mirror-asciinema` (trunk `main`; no
    remote yet — the repository is owner-gated, see `.agents/owner-actions.md`)
  - `server-hetzner1` → `/home/mherwig/dev/server-hetzner1` (trunk `main`)
  - `indexbot` → `/home/mherwig/dev/ocx-indexbot` (trunk `main`; remote ocx-sh/indexbot)
  - `catalog` → `/home/mherwig/dev/ocx-catalog` (trunk `main`; remote ocx-sh/catalog)
  - `rules_ocx` → `/home/mherwig/dev/ocx-sh/rules_ocx` (trunk `main`; remote ocx-sh/rules_ocx). Grant for `plan_vendor_exec_alignment.md` (goal `.agents/goals/vendor-exec-alignment.md`; before it `plan_vendor_rules_ocx.md`, goal `.agents/goals/bazel-rbe-rules-ocx.md`): one branch, `hex/bazel-rbe-rules-ocx`, checked out in the worktree `.agents/worktrees/hex-bazel-rbe-rules-ocx` there; the rules_ocx pipelines of one wave are file-disjoint and share that worktree, workers make no git write there, and the meta-orchestrator commits and pushes (recorded decision; plan DP-43; re-pointed 2026-12-01).
  - `ocx-mirror` → `/home/mherwig/dev/ocx-sh/ocx-mirror` (trunk `main`; remote ocx-sh/ocx-mirror). Added 2026-12-03 for `plan_exec_child_env_removals.md` (its open question 3; the owner started `/hex-execute` on the plan with that recommendation standing). Normal satellite worktrees.
  - `ocx-sdk-python` → `/home/mherwig/dev/ocx-sh/ocx-sdk-python` (trunk `main`; remote ocx-sh/ocx-sdk-python). Grant from ruling 22 of `adr_interface_freeze.md` (2026-12-12, consumer grants) for the interface freeze: one branch, `hex/interface-freeze-0.7`, named in the grant. Normal satellite worktrees.
  - **Satellite worktree deviation.** Neither satellite creates a
    `.agents/worktrees/<wp>` tree (applies to `mirror-asciinema` and `server-hetzner1` only; `indexbot` and `catalog` use normal satellite worktrees): each is a single-writer checkout already on
    the branch its work belongs to, and the owner reviews those branches
    directly. Satellite WPs commit in place on that branch. Consequently the
    C-303 pre-flight's clause (vi) (`.agents/worktrees/` must be ignored) does
    not gate here — no such path is ever written.
- Constitution: `.claude/rules/arch-principles.md` (optional gate; plans
  checked against it when present).
- Discussions: `.agents/discussions/` (hex-discuss artifacts, one file per slug;
  the research they spawn lands in the research folder beside it).

## Preferences

```yaml
# hex config, vocabulary v2. Unknown keys warn once and are ignored.
models:
  fast-balanced: sonnet
  deep-reasoning: opus
  overrides:
    reviewer:security: deep-reasoning
adversary: codex:rescue
perspectives:
  always:
    - role: reviewer:security
      when: "{.github/workflows/**,.github/actions/**,crates/ocx_oci/**,crates/ocx_trust/**,crates/ocx_config/**,crates/ocx_store/**,crates/ocx_sign/**}"
    # Focus: IC-22 + adr_exit_code_taxonomy.md (a code names the caller's next action, never a feature).
    - role: reviewer:spec
      when: "{crates/ocx_exit/**,crates/ocx_exit_derive/**,crates/ocx_cli/src/exit/**,crates/ocx_cli/src/exit.rs,crates/ocx_schema/tests/golden/errors.json}"
research-axes:
  - registry ecosystems / OCI spec evolution
  - package-manager UX (mise, asdf, volta, proto)
  - shell integration mechanisms
```

- **Finalize series shape: squash a PR branch to one commit** (owner preference, 2026-10-04 —
  resolver B step 2, narrows the shipped bisectable default). The ruleset is rebase-only, so
  the merge button cannot squash; a 61-commit series reached the PR once because this line
  was missing. Breaking changes go in the body as a list; the subject carries `!`.
- **Integration and release gates add what `task verify` cannot see** (2026-10-04 — PR #580's
  first deep run went red on all three after a green `task verify NOCACHE=1`):
  (1) `task satellite:verify` when a branch changes any ecosystem-tier crate's API — the
  ocx-mirror consumer is upgraded in the same series, before finalize, not after CI says so;
  (2) a native Windows `cargo test --workspace` staged on `C:` (global CLAUDE.md § Windows
  checks) when a branch touches Rust — it also runs the testcases `bazel:test:unit` `--skip`s;
  (3) **Deep dispatch at finalize** (owner, 2026-12-02; replaces the 2026-10-25 line "No deep
  dispatch"): `verify-deep.yml` is a documented release-grade workflow of this repository.
  `/hex-finalize` always dispatches it on the pushed head
  (`gh workflow run verify-deep.yml --ref <branch>`) and reads its result beside the PR's own
  `verify-basic`. No grant from the owner is needed, in a goal loop too, and a branch that
  edits `.github/workflows/` does not withhold it. A red run is fixed and dispatched again
  at the new head. A run that is watched is watched **fail-fast**,
  and never cancelled or superseded before its failed jobs are read.
- Review runs on fast-balanced (sonnet) per the CLAUDE.md model policy;
  only the security seat, which fires on the auth/credential paths above,
  stays deep-reasoning.
- Fable/Mythos is the session orchestrator only, never a spawn target
  (CLAUDE.md model policy; matches models.md Rule 4).
- **`adversary: codex:rescue` is the configured name, not the seat that has run.** Codex has been
  quota-exhausted since the B4 batch of the crate split (to 2026-09-19), and the gate has been
  standing up under `copilot`, invoked per-file and read-only from a throwaway worktree, argv-bound
  at the kernel's 128 KiB cap. It has produced findings no Claude seat reached in every batch it ran.
  A gate that runs under a substitute is `ran`; a gate that does not run is **`absent`**, never
  `skipped` — the two words carry different weight in a verdict and the reader cannot recover which
  one was meant.
- **`perspectives.always.when` grows one crate per extraction, in the commit that extracts it.**
  A path-scoped rule whose subject migrates stops firing and nothing reports it — same class as
  the plan's DEC-30 item 1 and the B5 review's B5-22, one level up. WP-24 added `crates/ocx_oci/**`
  and **kept** the monolith's own `src/oci/**`: DEC-34 calls that tree the one WP-24 empties, but it
  does not — `index/`, `sign/`, `attest/`, `verify/` and `simplesigning.rs` stay behind, so a
  re-point that dropped the old glob would have silently un-guarded the signing tier. The rule is
  *add the new crate*, and drop a glob only once its tree is genuinely empty. Still owed, each in
  its own extraction commit. WP-25 added `crates/ocx_trust/**` — trust policy decides *who may
  sign*, so it belongs in an always-on security perspective even though its old home,
  the monolith's `src/trust.rs`, was never matched by any path-scoped rule. WP-26 added
  `crates/ocx_config/**` on the same ground: the config tier decides which registries may be
  reached over plain HTTP (`insecure`), which extra CA roots are trusted (`tls`), and which
  `[shell.consent]` grants stand — and, like the trust tree, its old home was matched by no
  path-scoped rule at all, so this is a property the glob gains rather than one it keeps. WP-27
  added `crates/ocx_store/**`. WP-31 added `crates/ocx_sign/**` and, for the first time, **dropped**
  a glob: the monolith's `src/oci/**` is the one tree the rule above says may go, because the
  extraction took the last four submodules and the `oci.rs` that declared them, so the directory is
  gone rather than merely thinner. Nothing is owed here now; C-075's WP-38 sweep is the backstop,
  not the schedule.

## Memory

- **Discussion handed off → plan (2026-12-31): `.agents/discussions/tool-platform-filter.md`** — [ocx-sh/ocx#896](https://github.com/ocx-sh/ocx/issues/896), platforms in `ocx.toml`. Decided: a tool entry may be `{ package = "…", platforms = ["linux+libc.glibc", "darwin"] }`, which skips the tool on every other platform even when a build exists; a root `required-platforms` with full platforms never skips, and ocx never writes a changed lock that misses a build for one (exit 78, checked in the commit in `crates/ocx_project/src/mutation.rs`); both are part of `declaration_hash` when set; `ocx.lock` still records every platform; both ship in 0.7.0. Out of scope: exclude list, project-wide default filter, another version per platform, the silent prompt hook ([ocx-sh/ocx#906](https://github.com/ocx-sh/ocx/issues/906)). Open for the plan: rules_ocx when every tool is skipped for a platform. `config.rs` and `lock.rs` overlap with [ocx-sh/ocx#905](https://github.com/ocx-sh/ocx/pull/905). Research: `.agents/research/research_tool-platform-filter-{codebase-recon,prior-art,competitive,community}.md`. Next: `/hex-plan "Declare the platforms a tool is needed on in ocx.toml, per .agents/discussions/tool-platform-filter.md"`.
- **Plan (hex-plan high, 2026-12-30, State: done — executed, reviewed in three calls, finalized 2026-12-31; next: the owner merges [ocx-sh/ocx#905](https://github.com/ocx-sh/ocx/pull/905)): `.claude/artifacts/plan_ocx_version_selection.md`** — executes `adr_ocx_version_selection.md`, [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897), on `feat/use-version`. Contract wave, 14 pipelines in four waves, critical path TM → TF → SW → UPD. The handover, the strict readers, the option, the variable and `[self]` in the lock commands are switched on in one pipeline (SW); the tests of lists E and F are written red before it, forwarding in three files. A trial built two different `ocx` programs in one tree for Bazel and for pytest. The owner allowed the edit of `test/taskfile.yml` (OWN.2) and wants no release preparation in this work. C-016 makes the six launcher binaries stale (INT.2). Expects `hex/adr-runner-cache-and-package-data` to land first; the plan lists the files where the merge needs thought. Windows and macOS are proven in CI only.
- **ADR (hex-architect xhigh, 2026-12-30, Status: Proposed): `.claude/artifacts/adr_ocx_version_selection.md`** with `system_design_ocx_version_selection.md` — [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897), the OCX version per project and per call, input for `/hex-plan`. 26 contracts, nine items frozen from 0.7.0 on, test lists E and F, steps P1.1 to P4.1. Five divergences are listed, among them: drift of `[self]` acts like a stale tool lock, and the prompt hook needs consent for the `[self]` digest. Freeze item 8 binds every later `ocx/cli` release to a form that 0.7.0 can install. Reviewed once by four seats and Codex, Block fixes re-checked. No code exists; Windows, macOS and the time of a real handover are not measured.
- **Discussion handed off → architect (2026-12-30): `.agents/discussions/ocx-version-selection.md`** — [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897), the OCX version per project and per call, on `feat/use-version`. Decided: `use-version` in `ocx.toml` (a tag, a digest or both of `ocx.sh/ocx/cli`, may float), locked in a `[self]` block of `ocx.lock` with `lock_version` staying 4; `--use-version` and `OCX_USE_VERSION` for a call, `none` for the installed OCX; the installed OCX reads only this value and hands over before it parses arguments or the rest of the files, silently, and downloads a missing version; `ocx update` moves OCX with the tools; key and handover ship in 0.7.0. Open for the ADR: the flag name `--[no-]self` and five more questions. The signature check of locked installs is its own issue, [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902). Research: `.agents/research/research_ocx-version-selection-{codebase-recon,prior-art}.md`. Next: `/hex-architect .agents/discussions/ocx-version-selection.md`.
- **Plan (hex-plan high, 2026-12-29, State: plan-approved): `.claude/artifacts/plan_cache_limits_and_prune.md`** — phase 5 of the runner cache design with its amendment: limits by last use, `ocx cache prune`, `read_only`, one parser for durations and sizes. Branch `hex/adr-runner-cache-and-package-data`; goal `.agents/goals/adr-runner-cache-and-package-data.md`.
- **ADR (hex-architect xhigh, 2026-12-23, Status: Accepted): `.claude/artifacts/adr_runner_cache_and_package_data.md`** with `system_design_runner_cache_and_package_data.md` — `[cache]` with limits by last use, read-only packages with `[packages] writable` and `read_only`, compiled Python files shipped in the package. The data directory `${ocx.dataPath}` is NOT in 0.7.0; design section 14 keeps its contracts for a later 0.7.x. Phases 1 to 3 must be in 0.7.0. Reviewed once by three seats and Codex, fixes re-checked. Windows and macOS behaviour unverified. **Amendment 2026-12-29 (Accepted)** refines the cache limits: `[cache] read_only`, no default limit, retention parts shared with a later `ocx clean` (issue 50). Phase 5 is not planned in detail yet.
- **Plan (hex-plan high, 2026-12-21, State: done: executed and review-approved 2026-12-21 at `02efe5713`): `.claude/artifacts/plan_sdkgen_argument_shapes.md`** — the argument classes `ocx-sdkgen` generates: one optional boolean per `--X` / `--no-X` pair, a typed value per choice flag, a bare form for a flag with an optional value. One contract wave (the lowering in `ir.rs` and `shape.rs`), three pipelines (JV, PY, RS), one integration step that regenerates the goldens, three consumer work orders (`ocx-sdk-java`, `ocx-sdk-python`, `ocx-sdk-rust`) and step ISS.1, which creates one issue in each SDK repository. `cli.json` and the runtime templates do not change. Three open questions carry a recommendation (type name `<FlagId>Choice`, Rust setter `with_<id>_bare()`, no compat gate change). One spec review, three blocking findings fixed in the plan. Executed on `hex/plan-sdkgen-argument-shapes`; the three consumer orders and step ISS.1 are deferred to [ocx-sh/ocx#875](https://github.com/ocx-sh/ocx/issues/875), [ocx-sh/ocx#876](https://github.com/ocx-sh/ocx/issues/876) and [ocx-sh/ocx#877](https://github.com/ocx-sh/ocx/issues/877). Next: `/hex-finalize`
- **Discussion handed off → plan (2026-12-21): `.agents/discussions/sdkgen-paired-flag-tristate.md`** — the argument classes `ocx-sdkgen` generates. Decided: a `--X` / `--no-X` switch pair becomes one optional boolean, derived from `overrides` in `cli.json` with no new field; choice flags are typed as their closed value set; the seven optional-value flags get a bare form; hard replace with no alias, since nothing is released; the three SDK repositories regenerate in the same change series, each with its own GitHub issue. Out of scope: `--profile` / `--no-profile`, relation checks in SDK types, field renames, the six lone `--no-X` switches. Four naming and gate questions are carried in the artifact. Research (expires 2027-03-21): `.agents/research/research_sdkgen-{double-check,paired-flag-prior-art,paired-flag-codebase-recon,cli-json-census,call-site-reading,argument-mapping-audit}.md`; the double-check note overrides the others where they disagree. Next: `/hex-plan "sdkgen: paired flags as one optional boolean, typed choice flags and a bare form, per .agents/discussions/sdkgen-paired-flag-tristate.md"`.
- **Plan (hex-plan high, 2026-12-20, State: landing — executed in the lead and in `rules_ocx`, reviewed in one call over three rounds, verdict Approve on a green gate; awaits the two merges): `.claude/artifacts/plan_vendor_site_patches.md`** — from `.agents/discussions/vendor-site-patches.md`, resolves [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822). A vendor run bakes site patches on opt-in: a flag pair and a variable on `ocx vendor` and `ocx package vendor`, a `patches` list per package in the vendor manifest, a `patches` attribute in rules_ocx, and `ocx config update` in the rules' scratch home. Contract wave (the whole command-line surface, the manifest type, goldens, red acceptance tests), then P1 (package manager, `hard`) ∥ P2 (docs, records) → I1 (ocx gates, satellite check) ∥ P3 (rules_ocx on top of [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36), `review`) → I2; critical path CW → P1 → P3 → I2. Reviewed once by a spec reviewer and once across models (codex through `nox-review`); all findings applied. Three open questions wait for the owner, each with a recommended answer: the names, whether `optional` mode fails an opted-in run, and when rules_ocx syncs a managed config. Execution needs the owner's grant for a rules_ocx branch. The plan file and this row are not committed.
- **Discussion handed off → plan (2026-12-20): `.agents/discussions/vendor-site-patches.md`** — [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822), site patches in vendored environments. Decided: no patches unless asked, on `ocx vendor`, `ocx package vendor`, `ocx.project` and `ocx.package` alike; one switch with three states (a flag pair plus an `OCX_*` variable on the command line, a `patches` attribute plus the environment in rules_ocx, the attribute wins); an opted-in run bakes what `ocx exec` would apply, once, at vendor time, and fails when a patch cannot be applied; the managed config address reaches a Bazel build through the environment (a bazelrc file), rules_ocx syncs it itself and never reads the config the machine adopted; `ocx patch freeze` is unchanged and the vendor manifest lists the applied patches; the behaviour is documented, with the shared remote cache case named. Open for the plan: the names of the flag, variable and attribute (`--patches` gives `OCX_PATCHES`, which exists with another meaning, and `ocx.toml` has a per-package `no-patches` key), whether `ocx config update` works in a scratch home from `OCX_MANAGED_CONFIG` alone, and the tree layout for companions. The rules_ocx side is planned on top of [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36). Rows OQ-31 and DV-8 of `adr_vendor_rules_ocx_remote_execution.md` were written by an unattended goal loop and are revisited. Research: `.agents/research/research_vendor_site_patches_{codebase_recon,prior_art,archaeology,competitive_community,council}.md`. Next: `/hex-plan "Vendored environments carry site patches on opt-in, per .agents/discussions/vendor-site-patches.md"`.
- **Plan (hex-plan high, 2026-12-14, State: done — executed in five pipelines and four consumer work orders, reviewed in one call over three rounds, verdict Approve on a green gate): `.claude/artifacts/plan_interface_freeze_p5.md`** — phase 5 (sweep and consumers) of `plan_interface_freeze.md`, on `hex/interface-freeze-0.7`: the stale-spelling lints, the two path rules of owner rulings R38 and R39, the carry-overs, the persisted-document record against v0.6.8, and the satellite check at ten sites with both mirror jobs blocking. Decisions O79 to O105 are in the plan. Consumer work is on local branches of ocx-mirror (`hex/interface-freeze-0.7`, pin included), ocx-sdk-python and rules_ocx (`chore/ocx-0-7-0`), setup-ocx (`fix/ocx-log-level`) and www-setup (`chore/ocx-0-7-lock-gate-exit`); none is pushed. No fold target (no spec deltas). The local gate was `task verify:scoped --force`, the five parts of the pull request lint job, the website checks and the two satellite tasks; the full acceptance suite, Windows and macOS are proven by the pull request checks and the deep workflow. Next: `/hex-finalize` on the parent plan, after the owner has pushed the mirror branch (the deep workflow's `satellite-verify` job builds the mirror branch named like this one).
- **Plan (hex-plan high, 2026-12-14, State: done — executed in six pipelines, reviewed in two calls over five rounds, verdict Approve on a green gate): `.claude/artifacts/plan_interface_freeze_p4.md`** — phase 4 (coverage, recapture, the config path rule, rules) of `plan_interface_freeze.md`. Owner rulings R33 to R37 and decisions O43 to O78 are in the plan.
- **Plan (hex-plan high, 2026-12-13, State: done — executed, reviewed in one call over three rounds, verdict Approve on a green gate): `.claude/artifacts/plan_interface_freeze_p3.md`** — phase 3 (gates on the final surface, glossary tie, document sweeps) of `plan_interface_freeze.md`. Owner rulings R29 to R31, decisions O18 to O42 and the pins K11 to K17 are in the plan.
- **Plan (hex-plan high, 2026-12-13, State: done — executed in five pipelines, reviewed in one call over three rounds, verdict Approve on a green gate): `.claude/artifacts/plan_interface_freeze_p2.md`** — phase 2 (cross-cutting second wave) of `plan_interface_freeze.md`, on `hex/interface-freeze-0.7`: slug renames and the exit triage of issues 569 and 276, stability labels, the successor ruling, the `cli.json` fields, the stability page and level table, the log filter and env labels, the index golden and the report integrity tests. Owner rulings R24 to R28 and the decisions O1 to O15 made during execution are in the plan; R24 to R28 are in `adr_interface_freeze.md` too. No fold target (no spec deltas). The local gate was `task verify:scoped --force` plus the five parts of the pull request lint job and the website checks; the full acceptance suite, Windows and macOS are proven by the pull request checks. The errors document stays at v2. Carried to phase 3: the candidate fetch of the project resolver still maps an authentication failure and a proxy refusal to exit 69; one doc line on `resolve_sigstore_url_with_rules`; the two Rekor call sites that share one helper. Next: a plan for phase 3 (surface file, lint lane, glossary tie, documentation sweeps).
- **Plan (hex-plan high, 2026-12-12, State: done — executed in seven pipelines, reviewed in three calls, verdict Approve on a green gate): `.claude/artifacts/plan_interface_freeze_p1.md`** — phase 1 (renames, exit codes, CLI edges, state keys) of `plan_interface_freeze.md`, on `hex/interface-freeze-0.7`. The rulings made during execution (R18 to R23) are in the plan and in `adr_interface_freeze.md`. No fold target (no spec deltas). The local gate was `task verify:scoped --force` plus the five parts of the pull request lint job. The full acceptance suite, the Bazel acceptance lane, Windows and macOS are proven by the pull request checks. The errors document is at v2 since this phase, so phase 2 must not bump it again. Next: a plan for phase 2 (slug renames, exit issue triage, stability help, `cli.json` fields).
- **Plan (hex-plan high, 2026-12-12, State: done — executed in five pipelines, reviewed in one call over three rounds, verdict Approve at `0cdead143` on a green gate; nothing pushed): `.claude/artifacts/plan_interface_freeze_p0.md`** — phase 0 (record, stubs, groundwork) of the owner-approved `plan_interface_freeze.md`, the 0.7.0 interface freeze, on `hex/interface-freeze-0.7`. Decision record `adr_interface_freeze.md` (Accepted); research `research_interface_freeze_{alignment,renames,p0_steps}.md`. No fold target (no spec deltas). The local gate was eleven cargo, lint and acceptance lanes; the Bazel lanes and the full acceptance suite are proven by the pull request checks after the push. Next: the owner pushes the branch as a draft pull request; the launch record keys are committed on top, the three consumer fixes sit on local branches of their repositories, and phase 1 has its own plan (entry above). The series is finalized once, after phase 5.
- **Plan done, awaiting `/hex-finalize` (2026-12-09): `.claude/state/plans/plan_layers_from.md`** — resolves ocx-sh/ocx issue 847. `ocx package test` and `ocx package push` read more layers with `--layers-from <PATH|->`; a list that does not parse exits 65 (`layer_list_invalid`), an unreadable one 74. Executed and reviewed on branch `qui` (review call 1, two rounds, Approve; `task verify:scoped` green at 496f11d2b). Not yet proven: the Windows leg of the acceptance suite, which is the first run past the 32,767-character command line. The plan file is gitignored (`.claude/state/`), so it is not in the branch.
- **Plan (hex-plan high, 2026-12-08, State: done — executed, reviewed in one call and finalized 2026-12-08 as three `fix` commits on `qui`; next: the owner merges the pull request from `qui` that closes ocx-sh/ocx issues 839, 840 and 837): `.claude/artifacts/plan_fix_variant_mismatch_and_drive_relative_project.md`** — issue 840: an architecture-variant miss is exit 79 with the offered platforms listed, not `feature_mismatch`; install's platform miss is `NoBuildForPlatform` with a list; the ledger clause sits on the seven commands that already carried a `semantic` entry. Issue 837: a Windows drive-relative `--project` becomes absolute in `anchor_in`; its unit test was seen red on a scratch branch in CI. No spec home, so nothing was folded back.
- **Active plan (hex-plan high, 2026-12-06; executed 2026-12-07, state review): `.claude/artifacts/plan_verify_trust_fixes_807_808.md`** — nine fixes for ocx-sh/ocx issues 807 and 808 (verify and sbom fall back to key signers when the Sigstore trust root is unavailable; committed `publishers` count where no index source is built; moved exit codes for trust-root fetch, keyless catalog against a keys-only list, libc mismatch on verify and sign; wheel-filter message; relative `--project`; root-option position in docs with a lint), on `hex/plan-verify-trust-fixes-807-808` under goal `.agents/goals/plan-verify-trust-fixes-807-808.md`, with an `ocx-mirror` pipeline. Contract wave CW, then P1–P9, M1, I1; critical path CW → P1 → P5 → M1 → I1. Three open questions wait for the owner. Executed: all pipelines merged but M1, which is prepared only (no grant for ocx-mirror; wording patch plus the `external/ocx` pin move). Next: `/hex-finalize`. Learned: pipeline-level `verify:scoped` never ran `bazel:build:drift`, `bazel:lint` or the workspace-structure test for a crate that gained a dependency or a `families!` role — run `task ci:lint` and `cargo test -p ocx_test_support --test workspace_structure` at the integration gate before review.
- **Plan (hex-plan high, 2026-12-06, State: review — executed, reviewed in three calls and finalized 2026-12-07 as two commits on `qui`; next: the owner merges [ocx-sh/ocx#842](https://github.com/ocx-sh/ocx/pull/842)): `.claude/artifacts/plan_env_default_modifier.md`** — ocx-sh/ocx issue 690, a fourth env modifier type `default` that sets a variable only when the caller has not set it; owner rulings in the plan (a `constant` always wins; any present value blocks). The six launcher blobs were re-cut locally with the Zig tarball `launcher-build.yml` pins. Open after the merge: a follow-up issue for a structured "default skipped" row in `ocx env --format json`, not filed.
- **Discussion handed off → dropped (2026-12-06): `.agents/discussions/index-as-oci-artifact.md`** — publishing and versioning the index as OCI artifacts instead of a static tree over HTTPS. Decided: do not build it now — feasible and coherent, but no problem today needs it, and adding it later as one more index transport costs the same as adding it now. Git stays the source of truth for a published index, so an OCI-served index only swaps the deploy target. Shape if reopened: the catalog is one OCI manifest with a custom `artifactType`, each package root one blob, served through a third `IndexTransport`; an `oci://` index base is a new scheme and needs an ADR. Reopen when a private operator has a registry and cannot run a static host, when the deferred air-gap item (`adr_public_index_registry_indirection.md:376`) is picked up, or when mixed-generation reads of the public index hurt in practice. Two side findings carried as open questions: the Bunny upload of `index.ocx.sh` is not atomic, and decision D13's conditional GET is not in the client. Research (re-verify, expires 2027-06-05; the codebase recon 2027-03-05): `.agents/research/research_{index-as-oci-artifact-prior-art,index-publication-codebase-recon,registry-manifest-limits-and-pages-hosting}.md`. No next command.
- **Active plan (hex-plan xhigh, 2026-12-04, plan-approved): `.claude/artifacts/plan_patch_config_v2.md`** — executes `adr_patch_config_v2.md` (Accepted under goal-loop authority; plan-time corrections in its Appendix A) on `hex/patch-system-v2`, goal `.agents/goals/patch-system-v2.md`. 65 pipelines: contract wave CW0 → CW-×6 → CW-REGEN (goldens, `detail_rows.txt`, ledger: snapshot tests red otherwise), spike SPK-COMPAT (P2, local, wave 0), 30 implementation, T-HELP, 10 acceptance-authoring (proved at I1), 7 docs drafts + 5 final passes + D-SCRIPTS, I1, I2; then user waves UW1/UW2(+) with regression-test-first fixes, then `/hex-review`. Critical path CW0 → CW-SCRIPT → CW-REGEN → P-MATCH → P-RULES → P-ADMIT → P-COMPOSE → P-CLI-PATCH → I1 ∥ DF → D-SCRIPTS → I2 → UW1 → UW2 → R. Decisions DP-1…DP-18 (hub files to I1/I2; `PublishOptions` signature in the contract wave; P1 takes the no-evidence outcome). Meta-orchestrator acts M-1…M-5 (mirror lockstep branch, pointer bump, deep dispatch). Next: `/hex-execute .claude/artifacts/plan_patch_config_v2.md`.
- Learned (2026-12-04, patch-system-v2 plan): `verify-deep.yml` is template-owned and only calls `deep-repo.yml` — new deep legs go there. Snapshot tests (`exit.rs` `detail_rows_snapshot_matches_the_registry`, `ocx_schema/tests/golden_schemas.rs`) and `scoped_gate.py`'s unnamed-command check red the moment a contract wave adds a slug, report field or command file, so goldens, `detail_rows.txt`, ledger rows and `[verbs]` rows land in the contract wave, not at integration. GitHub release tags are `v0.6.N`; `ocx.sh` is overridden on this host, and `ocx index list` answers from the local index, hiding that.
- **Discussion handed off → loop (2026-12-04): `.agents/discussions/patch-system-v2.md`** — second generation of managed config and patches. Decided: two own OCI types (`config.v2`, `patch.v2`) with the TOML document as config blob and no layers; config documents extend each other; rule sets match the annotations of the resolved platform manifest and config facts, never tags; Starlark matchers and `mode` (`strict`/`required`/`optional`) in the first version; `ocx package push` writes well-known annotations on the platform manifest by default; signing supported and tested, not required; the old package line names a successor that 0.6.x ignores. Open: which modes fail a command when a rule cannot be evaluated. Research: `.agents/research/patch-system-v2-{codebase-recon,community,competitive,prior-art,repo-archaeology}.md` (gitignored; copy what the ADR cites into `.claude/artifacts/`). Follow-ups filed: ocx-sh/ocx-mirror#130, ocx-sh/ocx#821, ocx-sh/ocx#822. Next: `/hex-loop .agents/discussions/patch-system-v2.md` with the owner's extras; its first step is the ADR via `/hex-architect`. For this run only, by the owner: one Fable subagent at maximum reasoning reviews the ADR before planning.
- **Active plan (hex-plan high, 2026-12-03, executing): `.claude/artifacts/plan_exec_child_env_removals.md`** — from `.agents/discussions/exec-child-env-removals.md` (handed off → plan 2026-12-03), resolves ocx-sh/ocx issue 801. Child processes of `ocx exec`, launchers, plugin dispatch and `ocx.run` inherit the five credential variables; the vendored launcher keeps the caller's `OCX_BINARY_PIN`; its `unset` list is the three `__OCX_ENV_*` names. Branch `hex/exec-child-env-removals` (ocx and ocx-mirror); contract wave, then P1 (Rust) ∥ P2 (docs, records) → P3 (ocx-mirror) → I1 (goldens, gates).
- **Active plan (hex-plan high, 2026-12-01, plan-approved): `.claude/artifacts/plan_vendor_exec_alignment.md`** — from `.agents/discussions/vendor-exec-alignment.md`, goal `.agents/goals/vendor-exec-alignment.md`, same branch and pull requests as the entry below (784, rules_ocx 36), which it supersedes for landing. Contract waves CW3 (ocx: `ocx_env_apply` → `ocx_launch` rename first as a refactor, a launcher size spike, stubs, report types moved to `ocx_package::report`) then CW-R3; 17 pipelines in waves 0-6; critical path CW3 → TP → LR → VT → D1 (after the A2 → B launcher blob round) → RE → RI → D2 → X3; marks hard on LR, VT, review on VA. Decisions DE-1…DE-35 close the source's docket (record rows from the composer, not the inspect surface; one render and one lookup in `ocx_launch`; manifest and record `schema_version` 1; project `[env]` not applied by vendored launchers, issue I3). Meta-orchestrator acts A1-A5, B, D1, D2, issues I1-I3, M1, M2, W1 in the plan's § Hand-backs. Next: `/hex-execute .claude/artifacts/plan_vendor_exec_alignment.md`.
- **Plan, second run (hex-plan high, 2026-11-26; landing handed to the 2026-12-01 entry above): `.claude/artifacts/plan_vendor_rules_ocx.md` § Second run** — executes `adr_unified_launcher.md` (ocx) and rules_ocx ADR 0003 (package locking) on the same branch and pull requests (784, rules_ocx 36). Contract waves CW2 (ocx) then CW-R2; 25 pipelines in waves 0-6; critical path CW2 → VF → EP → TR → I2 → PF → X2, with LA → act M2 → launcher binary round B joining before PF; marks hard on LA, VF, TR, RL, review on PB. Decisions DP-33…DP-48 (record rename in the contract wave; no launcher input edited after round B; TR after EP for `launcher/body.rs`; IC-15 makes `CleanKind::Launchers` additive; `task verify:scoped` only when it routes no Bazel lane; two dev builds D1 and D2; the junction proof picks the Windows switch before TR). Meta-orchestrator acts M1-M9, B, D1, D2 in the plan's § Run 2 — the launcher binary round. The first-run plan entry below is superseded by this one. Next: `/hex-execute .claude/artifacts/plan_vendor_rules_ocx.md`.
- **ADR (hex-architect high, 2026-11-26, Proposed): rules_ocx `.agents/adr/adr_0003_package_locking.md` + amendment of `adr_0002_vendor_tool_sets.md`** (rules_ocx worktree `.agents/worktrees/hex-bazel-rbe-rules-ocx`, uncommitted there) — rules_ocx issue 37 and the manifest-derived paths of ocx issue 785, goal `.agents/goals/bazel-rbe-rules-ocx.md` (second run). One fact per declaration keyed `<tier>|<hub>` (`v` 2), `pins` = bare platform manifest digests, `tag` and `pinned` sets vendor `<declared repo>@<pin>`; update = `bazel run @HUB//:update` / `@rules_ocx//:update` writing `ocx.lock`/snapshot then a nested `bazel --noblock_for_lock mod deps --lockfile_mode=update --repo_env=RULES_OCX_UPDATE=…`; MR-1…MR-14 are the manifest/behaviour requirements to reconcile with the parallel `adr_unified_launcher.md`. Research `.agents/research/research_bazel-extension-facts-lock.md`; prototype evidence in the session scratchpad `run2-arch-b/proto/EVIDENCE.md` (T1-T11). Review: spec, quality, security (opus), SOTA, codex via nox-review (**ran**, staged copy), one fix pass, one spec re-validation. One marker (trust of a lock pin). Next: `/hex-plan` extends `.claude/artifacts/plan_vendor_rules_ocx.md`. Axis worth a Preferences hint: Bazel module-extension facts and lockfile behaviour.

- **Plan, first run (hex-plan high, 2026-11-26, landed; superseded by the second-run entry above): `.claude/artifacts/plan_vendor_rules_ocx.md`** — executes the vendor ADR below across ocx and rules_ocx (Repo column; federation key `rules_ocx`). Contract waves CW (ocx) then CW-R; 21 pipelines in waves 1-6 (incl. I1 for hub files); critical path CW → P1 → P5 → P7 → I1 → P10 → X; spec review applied (3 Block + 2 re-validation Blocks fixed); marks hard on P5, P7, R3, R4, review on P3. Decisions DP-1…DP-12 (no hand-made vendor-manifest baseline, no shipped test seams, mutations for seam rows, Bazel only with `--ignore_all_rc_files`). External acts for the meta-orchestrator in the plan's § External acts (verify-deep dispatch, release.yml mode=dev, rules_ocx push/PR). Next: `/hex-execute .claude/artifacts/plan_vendor_rules_ocx.md`.
- **ADR (hex-architect high, 2026-11-26, second run, Proposed): `.claude/artifacts/adr_unified_launcher.md`** — one native launcher and one `NAME.launch` record (kinds `direct`, `package`, `deferred`, `toolchain`; `peek_kind` then one struct per kind in `ocx_env_apply`) on every OS, the short vendored layout (`l/`, `p/<HEX16>/{c,e}`), launcher generation `G` in directory names (packages `launchers/<G>/`, deferred `deferred/<G>/`, toolchain `shells/default-<random>` + v2 stamp), render deletes nothing and `ocx clean` retires, home kinds read the record beside the kernel's image path, the launcher resolves `ocx` itself, runfiles manifest root stage for kind `direct`, `vendor-manifest` v2 with `index_digest` and `index_lookups`, consumer requirements MR-1…MR-14 of rules_ocx ADR 0003. Rulings R-U1…R-U10. Seven older records amended (§ 14 there); `system_design_vendor_rules_ocx.md` kept whole. Research `.agents/research/research_launcher-platform-primitives.md`. Review: spec, quality, security (opus), SOTA, codex via nox-review (**ran**, from a scratch clone), one fix pass, one spec re-validation. Next: `/hex-plan` extends `plan_vendor_rules_ocx.md`. Research axis worth a Preferences hint: platform primitives (runfiles manifest, junctions, image paths).
- **ADR (hex-architect high, 2026-11-26, Accepted under goal-loop authority): `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md` + `system_design_vendor_rules_ocx.md`** — from `.agents/discussions/bazel-rbe-rules-ocx.md` (goal `.agents/goals/bazel-rbe-rules-ocx.md`, branch `hex/bazel-rbe-rules-ocx`), covering ocx and rules_ocx. `vendor-manifest` v1 becomes a fourth gated document of the compat gate; the launcher is `ocx_shim` built for every OS, with a JSON `.direct` sidecar parsed by serde_json; the env functions move into a new std-only crate `ocx_env_apply`; facts carry the full `ocx.lock` text for exact identity; the tag's `platforms` is required. Orchestrator rulings R-1…R-8, divergences DV-1…DV-13; two `[NEEDS CLARIFICATION]` markers are left to the rig (NativeLink silo, empty and nested-BUILD directories under a directory label). Discovery `discover_bazel_rbe_rules_ocx.md`; spikes and the round-1 review record are under `.agents/research/` (`research_{vendor-content-reproducibility,bazel-remote-repo-cache-rig,bazel-hub-fetch-and-facts-size,launcher-runfiles-lookup}-spike.md`, `research_launcher-lookup-prior-art.md`, `research_launcher-sidecar-json-size.md`, `review_vendor_adr_round1.md`). Review: spec, quality and security panel, plus codex through nox-review (**ran**, from a staged copy), one fix pass, one spec re-validation. Planned: `plan_vendor_rules_ocx.md` (entry above).
- Learned (2026-11-26, same run): background general-purpose spike workers can stall silently, with the transcript frozen and nothing in the scratch directory, and a sub-orchestrator cannot TaskStop them. Watch each worker's transcript mtime and redo the work inline once 10 minutes pass with no change. `linux-sandbox` is unavailable on this host, so use `processwrapper-sandbox`. Declared symlinks put into `root_symlinks` from another repository crash Bazel 9.2.0 for exec-config tools; declare them from the set repository's own BUILD file. Research axis worth a Preferences hint: launcher and runfiles discovery prior art.

- **Discussion handed off → loop (2026-12-01): `.agents/discussions/vendor-exec-alignment.md`** — the owner's review of `ocx vendor` before [ocx-sh/ocx#784](https://github.com/ocx-sh/ocx/pull/784) merges. A vendored directory behaves like `ocx exec` for the same selection, and `manifest.json` is the `ocx inspect --resolve --closure` report plus one `vendor` object. Decided: launchers find their command at start through one lookup on the `which` crate, shared with `ocx exec`, in `crates/ocx_env_apply` renamed `crates/ocx_launch`; launch records use the `${…}` grammar of package metadata, name their `platform` and drop `@VENDOR_DIR@` and `vendor_id`; the entry-point directory reaches `PATH` by the composer's rule in one shared function; `--link-mode keep|copy|skip` with `--symlink-mode` and `--hardlink-mode` replaces `--omit-links`; the file list, `available_platforms`, `index_lookups` and the lookup recorder go, and rules_ocx walks the directory and tracks the index snapshot itself; one AI config rule for launcher size; one follow-up issue for credential removal. Lands in the two existing pull requests, [ocx-sh/ocx#784](https://github.com/ocx-sh/ocx/pull/784) and [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36). Research is inside the discussion file (two Bazel measurements, 2026-12-01). Its Open questions and "Not checked" list are the loop's docket. Goal file `.agents/goals/vendor-exec-alignment.md`, run on branch `hex/bazel-rbe-rules-ocx`.
- **Discussion handed off → loop (2026-11-26): `.agents/discussions/bazel-rbe-rules-ocx.md`** — rules_ocx under Bazel remote execution, through a new ocx command. Read its "As handed off on 2026-11-26" block first. `ocx vendor -o DIR` and `ocx package vendor -o DIR` write a movable directory (packages with dependencies as plain files, a native launcher per tool) and `DIR/manifest.json`, a versioned published specification; `--manifest-only` writes the manifest alone. rules_ocx runs the command in a repository rule and reads only the manifest. Supersedes Track 2 of the entry below: extraction in a build action, one repository per package and the rule running `ocx package export` are reversed. Two repositories (`ocx-sh/ocx`, `ocx-sh/rules_ocx`), one pull request each; merges, releases and the BCR publish stay the owner's. Research: `.agents/research/`, listed in the discussion's Research section. Goal file `.agents/goals/bazel-rbe-rules-ocx.md`, run on branch `hex/bazel-rbe-rules-ocx`; the notes are committed there.

- **Active plan (hex-plan xhigh, 2026-12-01, plan-approved): `.claude/artifacts/plan_signing_dogfood_mirror.md`** — goal `.agents/goals/signing-dogfood-mirror.md`, on `hex/signing-dogfood-mirror` in every repository touched (ocx, ocx-mirror, ocx-mirror-sdk, new e2e-mirror). P-OCX (built-in index signer → `ocx_trust`, catalog judgement → `ocx_sign`) + A0 → wave 1 (M-SBOM, M-SBOMJOB, M-SUBSET, M-INDEXCHECK, M-SERVE hard, M-RESIGN, M-DOCS, M-ACCEPT, P-SDK, X-E2E) → I1 → E1 (meta acts M-1…M-9) → B1 → R. Start-here step 3 answered no (sync re-serializes roots and derives the catalog); D-1 adds a verbatim copy-over mode. Docket 9 overturned in part (ocx refactor PR; mirror pins its head until merged). Next: `/hex-execute .claude/artifacts/plan_signing_dogfood_mirror.md`.
- **Plan (hex-plan xhigh, 2026-11-25, State: landing — executed, reviewed in three rounds, finalized 2026-11-25 as one commit on `hex/signing-dogfood-index-signing`; next: the owner merges the five pull requests in the plan's § "PR order and release constraint"): `.claude/artifacts/plan_signing_dogfood_index_signing.md`** — goal `.agents/goals/signing-dogfood-index-signing.md`, on `hex/signing-dogfood-index-signing`. Six repositories; ADR `adr_publisher_trust_distribution.md` item 4 amended in the design phase (§ Amendment: slice 4 as planned carries the names for the mirror loop). A0 → wave 1 (P-CONFIG, P-SIGN, P-INDEX, P-SBOM, P-ACCEPT, X-SCHEMA, X-ALERT, X-CATALOG) → wave 2 (P-TRUST-WIRE, P-CLI, P-DOCS) → wave 3 (I1, X-MIRROR, X-SIGNJOB, X-E2E) → E1 → B1 → R. Docket 6 (PR order) overturned: the client merges before the signing job, which runs a dev build of `main`. Satellite paths: plan § Parallelization (the `indexbot`/`catalog` federation rows below are stale). Next: `/hex-execute .claude/artifacts/plan_signing_dogfood_index_signing.md`.
- **Discussion handed off → loop (2026-11-25), first of two: `.agents/discussions/signing-dogfood-index-signing.md`** — index signing: `ocx index sign` (key and keyless, the flags of `ocx package sign`), the client check (`index_publishers`, `index_signature`, `expires`), `[sigstore."<host>"]` tables replacing `[trust.sigstore]` as a break with no registry-level `sigstore` key, the `ocx.sh` signing job and expiry alert by pull request, `ocx package sbom --dependencies`. Proven in `ocx-sh/e2e-index`. Departs from `adr_publisher_trust_distribution.md` item 4 in two places. Follow-ups outside it: the Sigstore TUF mirror (`[mirrors]` role `trust_root`, designed) and a signature on the managed configuration. Next: `/hex-loop .agents/discussions/signing-dogfood-index-signing.md` with the grants its Decisions list, in the owner's words.
- **Discussion handed off → loop (2026-11-25), second of two, starts after the first is on `ocx-sh/ocx` `main`: `.agents/discussions/signing-dogfood-mirror.md`** — SBOMs for mirrored packages (upstream, a free-form command, a minimal generator; PyPI through a scanner), backfill as a dispatch mode, `registry sync` with tag and platform subsets, opt-in re-signing, a signed mirror index, the new fixture `ocx-sh/e2e-mirror`. Read its "Start here" block first. Research: `.claude/artifacts/research_{mirror_signature_practice,sbom_generator_contracts,multi_instance_sigstore_config,artifactory_generic_remote_caching}.md`. `.agents/discussions/signing-dogfood-index-catalog.md` (index bot, catalog) stays parked.
- **Plan (hex-plan high, 2026-11-22, State: done — executed, reviewed, finalized 2026-11-23 as one commit on `hex/patch-refresh-745`; next: the owner merges its pull request): `.claude/artifacts/plan_patch_refresh_745.md`** — fix for [ocx-sh/ocx#745](https://github.com/ocx-sh/ocx/issues/745) (open shells and the background refresh miss patch changes; one sync installs a shared companion several times), on `hex/patch-refresh-745` cut from `duo`. One pipeline, ten serial steps, then I1. Decisions D-1…D-9: one watched zero-byte `state/patch-state.stamp` moved by every changing `PatchTagMap` write; the `apply` tick revalidates descriptors on the tier the managed payload declares only; a patch snapshot makes the automatic syncs skip; companion installs keyed on `(companion reference, leaf digest)`. Spec and security review applied; the security Block (effective-tier fallback after a config change re-contacting a retired patch registry) is fixed in C-013. Q1…Q3 default to their recommendations; Q2 (is the corrected `companions_installed` a `semantic` contract break) is the owner's call. This worktree's `.claude/state/current_plan.md` pointed at `plan_otel_telemetry.md` before this run and now points here.

- **Active plan (hex-plan high, 2026-11-23, plan-approved): `.claude/artifacts/plan_secret_references.md`** — ocx-sh/ocx#756 (goal `.agents/goals/auth-token-file.md`), on `hex/auth-token-file`. `SecretVar::get`/`get_slot` return `Result<Option<Sensitive>, ReferenceError>`; new `ReferenceVar` for the two opted-in user variables; `accepts_reference` derived for secret+Public. A0 + P-ENV/P-DOCS + P-AUTH(review)/P-CONS + I1; critical path A0 → P-ENV → P-AUTH → I1. Recorded divergences: telemetry fails closed (D-7), no authenticated registry fixture (D-8), `!` subject with no ledger entry (D-Q2). M-1 (needs a grant): upgrade four ocx-mirror read sites, then `OCX_MIRROR_DIR=/home/mherwig/dev/ocx-sh/ocx-mirror task satellite:verify`. Next: `/hex-execute .claude/artifacts/plan_secret_references.md`.
- **Discussion handed off → dropped (2026-11-23): `.agents/discussions/rekor-v2-sigstore-rust.md`** — [ocx-sh/ocx#107](https://github.com/ocx-sh/ocx/issues/107), Rekor v2 together with a switch from the `sigstore` fork to `sigstore-rust`. Decided: wait — no v2 work and no library switch now; Rekor v1 has no sunset date and still accepts both entry kinds OCX writes. Reopen on a Rekor v1 freeze notice, the public `SigningConfig` defaulting to v2, or a real package carrying a v2 entry. When reopened, `sigstore-rust` is the route (the only Rust library found with v2 write and verify; it also verifies v1), in two steps: swap the verifier at v1 parity, then add v2. Code reduction is not a reason to switch: about 1,080 of about 9,000 non-test lines in `crates/ocx_sign` have a counterpart. Signing against v2 was never library-blocked — OCX owns its Rekor client. Research (re-verify, expires 2027-02-23): `.agents/research/research_{sigstore_dependency_surface,rust_sigstore_clients_2026-11,rekor_v1_entry_type_hardening_2026-11,sigstore_rust_dependency_fit,sigstore_rust_sign_mapping,sigstore_rust_verify_mapping}.md`. No next command.
- **Discussion handed off → plan (2026-11-23): `.agents/discussions/auth-token-file.md`** — ocx-sh/ocx#756, secrets from a file or another variable. Decided: every OCX-owned secret variable, plus the user half of a credential pair (`OCX_AUTH_{REGISTRY}_USER`, `OCX_ANNOUNCE_GIT_USERNAME`), accepts a literal, `file://<path>`, `env://<NAME>` or `plain://<text>` (the self-escaping literal form), resolved at `SecretVar` in `crates/ocx_env`; resolution is one step and references do not chain (documented, no error); a fixed set of checks on path and name; an unresolvable reference is a hard error, never the anonymous fallback. No `_TOKEN_FILE` suffix, no command source (deferred, spelling reserved as a separate variable), no `--env-file`, no age, no new crate; index authentication reuses `Auth` later. The file read is a std-only bounded read inside `ocx_env`. Six open questions carried. Research: `.agents/research/research_auth_token_file_{codebase_recon,prior_art,vendor_credential_providers,community_threads,dual_transport_credential_models,value_reference_vs_suffix}.md`. Next: `/hex-plan "Secrets from a file or another variable, per .agents/discussions/auth-token-file.md"`.
- **Active plan (hex-plan xhigh, 2026-11-19, executed 2026-11-19, review-fix pass 1 executed 2026-11-19, State: review, Reviewed 3329a102): `.claude/artifacts/plan_otel_telemetry.md`** — OpenTelemetry export (goal `.agents/goals/otel-telemetry.md`), on `hex/otel-telemetry`; P-OTELCOL unlanded pending owner act M-1 (publish `otelcol` 0.165.0 to ocx.sh). Next: `/hex-finalize`.
- Proposal for the next `/hex-init` (from the otel-telemetry execution): add `crates/ocx_telemetry/**` to the security perspective's paths — it carries header secrets, the endpoint query, TLS roots and the resolver floor.
- Learned (2026-11-19, otel-telemetry review-fix pass): `task satellite:verify OCX_MIRROR_DIR=<dir>` does not reach the included taskfile; pass it as an environment variable (`OCX_MIRROR_DIR=<dir> task satellite:verify`). A pipeline worktree starts with empty `external/` submodule dirs: seed them (rsync without `.git`) with the warm `target/` copy, or cargo cannot resolve the patched crates.
- Learned (2026-11-19, otel-telemetry I1): the `duo` host is native Linux with no Windows interop (`/mnt/c` absent), so `task test:windows-local` cannot run there; `task cross:build TARGET=x86_64-pc-windows-gnullvm` is the local Windows compile check, CI the Windows test gate.
- Learned (2026-11-19): a "pre-existing" failure must be reproduced on the merge base with `main`, never on a feature-branch commit that already carries merged pipelines (P-D-9 of the otel plan).. ADR `adr_otel_telemetry.md` Accepted under goal-loop authority (OBS-12 exemption, conditions 1–10, D-1…D-25, OQ-1…OQ-13, § Amendment 2026-11-19 R-1…R-30) + `system_design_otel_telemetry.md` (C-001…C-038, S-001…S-026); new research `research_telemetry_collector_and_sdk.md`, discovery `discover_otel_telemetry.md`. A0 + 9 pipelines + I1 + P-OTELCOL in 6 waves; critical path A0 → P-TEL → P-CLI → P-ACC2 → I1. Round 1 panel + codex (ran) applied; notable calls the owner may revisit: a layer setting `endpoint` drops inherited headers (R-1), `OCX_TELEMETRY_HEADERS` is `Credential` (R-13), `env --shell`, `status`, `config test` never send (R-18, R-23). M-1 (owner): publish core `otelcol` 0.165.0 to `ocx.sh`; until then P-OTELCOL waits and goal criterion 12 reads not met. Satellite check needs `OCX_MIRROR_DIR=/home/mherwig/dev/ocx-sh/ocx-mirror` from herdr worktrees (default `../ocx-mirror` resolves to nothing). Note for next `/hex-init`: add `crates/ocx_telemetry/**` to the security always-on perspective. Next: `/hex-execute .claude/artifacts/plan_otel_telemetry.md`.
- **Discussion handed off → loop (2026-11-18): `.agents/discussions/otel-telemetry.md`** — usage export from `ocx` to an operator's OpenTelemetry collector, bootstrapped on Grimoire's implementation. Decided: off by default with an explicit switch; a `[telemetry]` section at every config tier, the managed tier included, token allowed; `OCX_CONFIG` becomes a path list; OCX config beats `OTEL_EXPORTER_OTLP_*`, the OCX off switch and the opt-outs beat config; one OTLP/HTTP logs request per command, ported into a new crate, with the `opentelemetry*` crates pinned (needs an ADR recording the OBS-12 exemption, the loop's first requirement); records answer usage, failures, packages (plain `pkg:oci` purl) and performance; `ocx exec` and the per-prompt commands send nothing, launches stay in execution records; records relate through a detected CI run id plus pid and parent pid; tests run against a ported capture server and one real collector binary. Owner's step before the loop starts: publish a collector package to `ocx.sh` for `[group.test.tools]`. Research (gitignored; copy into `.claude/artifacts/` before an ADR cites one): `.agents/research/research_telemetry_{codebase_recon,prior_art,repo_archaeology,admin_enforced_config,council_precedence}.md`. Goal file: `.agents/goals/otel-telemetry.md`.
- **Active plan (hex-plan high, 2026-11-16, State: review — executed, reviewed and finalized 2026-11-16): `.claude/artifacts/plan_user_file_publish.md`** — fix for ocx-sh/ocx#734 (user-owned files lose symlink, mode and owner on rewrite), executed on `sion` itself (no `hex/user-file-publish` branch was cut). New `ocx_util::fs::replace_user_file` + `resolve_user_file`, `write_bytes_atomic` → `write_private_file_atomic`, clippy `disallowed-methods` seam, matrix test `test/tests/test_user_file_publish.py`. Owner rulings D-1…D-5 (follow links incl. `ocx.toml`; docker `config.json` mode kept, no forced chmod; residual risk accepted and documented); D-11 (follow only links owned by the user or root) is the security reviewer's addition, owner may veto. A0 + P-UTIL/P-LINT/P-DOCS + P-SETUP/P-PROJECT/P-AUTH + I1; critical path A0 → P-UTIL → P-PROJECT → I1. Q1 (read-side symlink guards) and Q2 (low rows) default to follow-up issues, not filed. Deferred from review: the mutation lock keys on the resolved `ocx.toml` while the commit writes the named path, so a link retargeted mid-mutation splits them. `/hex-review` (low, 2026-11-16) appended P-GROUP (C-006: group-only chown retry, docs clause); the owner then replaced its bit drop with C-007 (write in place when owner or group cannot be carried). Next: the owner merges the pull request from `sion`.
- **Discussion handed off → architect (2026-11-23): `.agents/discussions/bazel-hermetic-package-bundles.md`** — ratified again after the 2026-11-22 reopening; read its "Track 1 as it stands on 2026-11-22" block first. Two tracks, both to `/hex-architect` at tier `high` or above.
  - Track 1, first, as goal loop `.agents/goals/adr-package-export-import.md`: rework `.claude/artifacts/adr_package_export_import.md` and its system design, then plan and build. An export is an index directory plus a blob directory in OCX's own layouts (the OCI image layout decision is reversed, no `fetch_plan`); ordered read-only blob directories and one opt-in cache directory on one lookup chain; import is a pull with the export attached plus a home index update, and roots nothing. Out of scope and filed: ocx-sh/ocx#759 (`ocx exec` leaves project tools unrooted), ocx-sh/ocx#760 (shared cache volume and eviction).
  - Track 2 → `/hex-architect` (tier `high` or above), new ADR: rules_ocx under remote execution on any REAPI backend. The fetch is an ordinary action on the package's own platform, keyed by digest; metadata is cached as facts in `MODULE.bazel.lock`; tools are exposed as a provider or through one unified launcher (`crates/ocx_shim` made portable, direct-exec and environment-wrapper modes, replacing ocx's POSIX shell launchers, under a size gate); `ocx lock` gates the write on signature verification; a public `ocx package` verb writes one content tree by digest; Bazel 9.x only.
  - Carried spikes: macOS signing byte stability, symlink survival as action inputs per backend, the launcher finding its trees inside an action.
  - Research: `.agents/research/research_{bundle-rules-ocx-current-state,bazel-rbe-prebuilt-tool-delivery,bazel9-mechanics-fact-check,ocx-extraction-tree-env,ocx-patches-dist-shim,reapi-symlinks-tooldata-network-facts,ocx-lock-verification-libc,bazel-facts-fresh-machine-experiment,reapi-backends-test-rig,local-sources-cache-config-prior-art,ocx-config-and-blob-seams}.md` (committed with the notes on `uno`, 2026-11-23).
- **Active plan (hex-plan high, 2026-11-13, plan-approved): `.claude/artifacts/plan_signing_dogfood.md`** — loop A of the signing dogfood (goal `.agents/goals/signing-dogfood.md`), on `hex/signing-dogfood`. Own dispatched `release.yml` (release|candidate|dev) on stamped Bazel cross builds (ocx-mirror's `release/` stamping ported to `bazel/release/`), per-platform signed manifest + SBOM, `backfill.yml`, local publish task, prune `--forge`, `sbom`/`verify` host default, locked `--no-verify` refusal, #694 + #402 fixes, docs. Decisions D-1…D-20 (msvc asset names kept over gnullvm binaries; fixture ocx built from source pushed to `ocx-sh/e2e-index`; fixture announce via `--output` + direct commit, never a merge). A0 + 11 pipelines + I1a/I1b, EU, H; critical path A0 → P-STAMP → P-WF → P-FIX → I1 → EU → H → finalize push → M-11 → P-MIRROR. Remote acts M-1…M-17 are the meta-orchestrator's. Mirror worktree is `.agents/worktrees/sat-ocx-mirror-release` (the existing `sat-ocx-mirror` holds unlanded `hex/publisher-trust-lockstep`, untouched). Next: `/hex-execute .claude/artifacts/plan_signing_dogfood.md`.
- **Active plan (hex-plan xhigh, 2026-11-13, plan-approved): `.claude/artifacts/plan_publisher_trust_client.md`** — slice 1 of the discussion below, on `hex/release-signing-trust-default-2026-11-12`. ADR `adr_publisher_trust_distribution.md` Accepted under goal-loop authority (D-1…D-14) + `system_design_publisher_trust.md` (C-001…C-020, S-001…S-017); new research `research_fulcio_claim_oids.md`. A0 + 11 pipelines in 4 waves; critical path A0 → P-SIGN → P-PM → P-ACC → I1. Round 1 panel + codex (ran) applied as R-1…R-14 (notably: no "skip when installed", origin gate on the find fast path; read-time publishers intersection; per-document AND for attestations; refusals in `ocx_package_manager::RoundsError`). Remote acts M-1…M-9 belong to the meta-orchestrator; M-9 (ocx-mirror push) is outside the goal's grants. Next: `/hex-execute .claude/artifacts/plan_publisher_trust_client.md`.
- **Discussion handed off → loop (2026-11-13): `.agents/discussions/signing-dogfood.md`** — loop A of the signing dogfood: ocx and ocx-mirror sign their own releases. Own dispatched release on Bazel cross builds replacing cargo-dist, per-platform SBOM attestation and signature, backfill workflow, GHCR dev channel and local publish, release candidates announced ephemeral, `ocx package prune` on GHCR through `--forge`, two client carry-overs, the registry rows of `snapshot-tracks.md`; proven in `ocx-sh/e2e-package` and `ocx-sh/e2e-index`. Production release, tag, backfill and `publishers` in `ocx-sh/index` stay the owner's. Parked for later, each resumable with `/hex-discuss <slug>`: `.agents/discussions/signing-dogfood-index-catalog.md` (loop B) and `.agents/discussions/signing-dogfood-mirror.md` (loop C). Research: `.claude/artifacts/research_signing_dogfood_{archaeology,codebase,competitive,dev_channel,prior_art,theme}.md`. GitLab registry decision deferred in [ocx-sh/ocx#480](https://github.com/ocx-sh/ocx/issues/480). Next: `/hex-loop .agents/discussions/signing-dogfood.md`.
- **Discussion handed off → loop (2026-11-13): `.agents/discussions/release-signing-trust-default-2026-11-12.md`** — the client checks a package's signature against `publishers` declared in its index entry; first slice only (client, plus the `ocx-sh/e2e-package` and `ocx-sh/e2e-index` fixtures). Supersedes `.agents/discussions/release-signing-trust-default.md` and, where they conflict, the Decision Outcome of `.claude/artifacts/adr_publisher_trust_distribution.md` (TUF metadata over the index is dropped). Goal file: `.agents/goals/release-signing-trust-default-2026-11-12.md`.
- **Active plan (hex-plan high, 2026-11-23, plan-approved): `.claude/artifacts/plan_package_export_import.md`** — implements the ADR below on `hex/adr-package-export-import` under goal `.agents/goals/adr-package-export-import.md`. 25 pipelines in 8 waves: three spike pipelines and P-FIX759 (ocx-sh/ocx#759, own `fix:` commit) in wave 0, then the A0 contract wave; critical path SPK-* → A0 → P-LOOKUP → P-LAYER/P-CHAIN → P-PULL → P-IMPORT → P-PROOF → I1. Divergences DV-1…DV-17 recorded (verify through a release-build `Client::with_blob_overlay`, blob settings in `__OCX_ENV_STATE` like `--index`, import writes home markers only for verified referrers, two-commit finalize). Evidence per pipeline in `.claude/artifacts/evidence/package_export_import/`. Next: `/hex-execute .claude/artifacts/plan_package_export_import.md`.
- **ADR (hex-architect xhigh, reworked 2026-11-23, Accepted 2026-11-23 under goal-loop authority): `.claude/artifacts/adr_package_export_import.md` + `system_design_package_export_import.md`** — Track 1 of `.agents/discussions/bazel-hermetic-package-bundles.md`, goal `.agents/goals/adr-package-export-import.md`. Replaces the 2026-11-08 OCI-layout design (withdrawn with `LayoutTransport`, `sh.ocx.bundle.version`, `fetch_plan`).
  - Decided: an export is `index/` + `blobs/` in the home layouts plus a root marker `ocx-export.json` (`format_version`, registry map); lookup home → `--blob-dir`/`OCX_BLOB_DIR`/`[blobs] dirs` → `--blob-cache-dir`/`OCX_BLOB_CACHE_DIR`/`[blobs] cache_dir` → network, only blobs chain; one `ocx_oci::blob_lookup::BlobLookup` keyed by the logical registry serves pull, index metadata, verify and copy (copy by tag ships); `ocx package export|import`, root `ocx export|import`; import adds pins only (named packages may move theirs), content before pins, never dials, roots nothing; no origin marker from a local hit; #759 rides as its own work package (`ocx exec` only).
  - Review: panel spec/quality/SOTA (sonnet) + security (opus) + codex via `nox-review` (**ran**, both files), one fix pass, one spec re-validation, applied. Discovery `discover_package_export_import.md`; new research `research_concurrent_blob_cache_writes.md`.
  - Next: `/hex-plan` on the ADR. Spikes listed per work package in system design § 16.
  - Next: owner reviews Proposed ADR → `/hex-plan` (Phase 0 spikes S1/S2 gate Phase 2).

- **Active plan addendum (hex-plan high, 2026-11-07, plan-approved): `.claude/artifacts/plan_exec_env_model.md` § Addendum A2** — the goal's open criteria 10–13 (follow-ups #611, #682–#687; owner decisions on the decoder, the deleted secret classifier and PowerShell ASCII literals; ocx-mirror and ocx-sdk-python lockstep). 9 pipelines in 2 waves (W1 SEC, PS, HSIG, HARN, HCAP, HCEIL, SATS, SATM; W2 NU), then I2 + review R3; decisions D-28..D-44. Satellites are cloned into `.agents/worktrees/sat-ocx-{mirror,sdk-python}` on `hex/exec-env-model-lockstep`, with local commits only. The mirror's pointer moves to the finalized SHA after the lead pushes. Next: `/hex-execute high .claude/artifacts/plan_exec_env_model.md` (A2 only).
- **Active plan (hex-plan xhigh, 2026-11-07, plan-approved): `.claude/artifacts/plan_exec_env_model.md`** — implements `adr_exec_env_model.md` on `hex/adr-exec-env-model` under the `/hex-loop` goal `.agents/goals/adr-exec-env-model.md`. 22 pipelines, 57 implementation steps (A0 contract wave; W1 ENV/CODEC/POLICY/PROJ/PIN/SDK; W2 CTX/SPAWN/HOOK/EXPORT/DUMP; W3 SEAM/E2E/DOCS/RULES; I1 gate + review R1; W4 hardening H1–H5; W5 HFIX; HR report + review R2). Critical path A0 → PROJ → HOOK → SEAM → I1 → H2 → HFIX → HR. Landing gate: ocx-mirror lockstep upgrade (F-1) + `task satellite:verify` before the branch lands. Decisions D-01..D-07 accepted under goal-loop authority (owner may revisit); old and new seams coexist until SEAM (D-08); two exit slugs deleted (D-09); the nested-exec owner rule is green today for a plain chain, red only under a hook layer (D-10). `satellite:verify` absent locally (no ocx-mirror checkout); mirror upgrade is follow-up F-1. Next: `/hex-execute .claude/artifacts/plan_exec_env_model.md`.
- **ADR (hex-architect xhigh, 2026-11-07, Accepted 2026-11-07 under goal-loop authority): `.claude/artifacts/adr_exec_env_model.md`** + `system_design_exec_env_model.md`, built from the exec-env-model dossier below.
  - Decision: Option A, two variables with one rule each. Re-scored matrix: A 49, D 46, B 45, C 37. The margins are within noise; the choice rests on the owner's rule-count priority and the frozen on-disk surface.
  - What the panel added:
    - a frozen plaintext header carrying narrowing policy and home, honoured when the payload is unreadable;
    - major/minor versioning;
    - a session token (pid plus start time);
    - secret priors withheld;
    - `--no-verify` kept to one command;
    - Pinned stores names and a digest only;
    - exporters write a minimal state;
    - the precedence split: relaxing fields let ambient beat received.
  - The claim diff corrected the dossier in four places: today's default exec already reverts the hook's values; #678 is caused by `OCX_GLOBAL`; the ledger's v-1 revert arm was never built; the trampoline's `unset OCX_PROJECT` is still needed.
  - Inputs: `discover_exec_env_model.md`, `research_env_state_encoding.md` and the six dossier research files, copied as `.claude/artifacts/research_*.md`.
  - Second fix pass (2026-11-07): owner decision O-1 (the hook never reloads an inherited scope; `cd` into another project layers it on top; an exec'd shell is a snapshot, so `ocx.toml` edits refresh only `ocx shell`), modelled as `inherited_scopes` (at most 16). Also the 4 codex fixes (cmd.exe cap now 8,169) and all 10 re-validation leftovers. A spec check passed; its 3 wording warns were fixed inline. Open: OQ-1 to OQ-3 (Windows junction, SDK strip, credential-helper spawn).
  - Owner must confirm: rewording product principle 4 (`product-context.md` in the same change); relaxing fields letting ambient beat received; global staying out inside an inherited project (the architect's reading of O-1); `__OCX_CREDENTIAL_HELPER=1` kept as a third variable in the helper spawn until 0.7.
  - Cross-model review: absent during the run, because the host's AppArmor blocked codex's sandbox (see the note below). It was re-run on 2026-11-07 against the post-fix ADR and system design, after the owner loaded the AppArmor profile and the docs were staged outside `.claude/`. Verdict needs-attention, 5 findings, none overlapping the panel:
    - actionable: the cmd.exe cap arithmetic (it ignores the variable name); S-6 constant coalescing erasing a user change made between two ocx writes; a pinned refresh overwriting `--env` overrides; field names unstable within a major;
    - dropped (stated convention): the system design delegates to the ADR.
  - Accepted 2026-11-07 under goal-loop authority: OQ-1..OQ-3 take their Recommended answers, the four owner confirmations take the ADR's positions (plan D-01..D-07; owner may revisit). Planned in `plan_exec_env_model.md`.
- **Note for the next `/hex-init`:** `adversary: codex:rescue` names a skill that is not installed; `nox-review --harness codex --exclude claude` is the installed hex adversary and works. Its earlier refusals (`unsupported`, C-1007) came from the host, not from nox. codex-cli 0.166.0 sandboxes through its bundled bubblewrap, which Ubuntu 24.04's `kernel.apparmor_restrict_unprivileged_userns=1` blocked (`bwrap: loopback: Failed RTM_NEWADDR`). The owner fixed it on 2026-11-07 with an AppArmor profile, `/etc/apparmor.d/codex-bwrap` (`userns` for `~/.codex/packages/standalone/releases/*/codex-resources/bwrap`). After a codex or OS update, re-check with `codex sandbox -c sandbox_mode=read-only -- true`. Second trap: in `--scope plan-artifact`, nox neutralizes the target itself when it sits under `.claude/`, and every ADR here does. Stage a copy in a throwaway git repo in the scratchpad and pass `--repo` there, or the reviewer gets an empty checkout (`neutralized=1 of 1`). Candidate checklist item, raised by three seats: state an ocx process inherits must never supply a value or path it applies unvalidated, and session state must be bound to the shell that owns it.
- **Discussion (2026-11-06, handed-off → architect → ADR drafted): `.agents/discussions/exec-env-model.md`** —
  Simplify the exec-environment model, triggered by grimoire#297 and ocx#678.
  - Two transported variables:
    - `__OCX_ENV_STATE`: ocx-only, format-versioned, fail-safe. It holds flag policy, applied values tagged session or inherited, and the session selection.
    - `OCX_BINARY_PIN`: frozen name, now written with the stable install path.
  - Exec modes: layer by default, `--isolate`, `--clean`.
  - Removed: the `OCX_GLOBAL` env form, `--stack` and `__OCX_EXEC_SCOPE`.
  - `ocx shell` opens a pinned session.
  - Nothing generated files on disk read may change. Refreshing them is deferred to ocx#679.
  - 10 open questions carry recommendations. The Verification section includes an exploratory hardening session.
  - Research: `.agents/research/research_{ocx-exec-env-transport-inventory,nested-env-state-prior-art,ocx-env-transport-history,env-leak-community-reports,inherited-state-adjacent-fields,env-transport-shape-council}.md`.
  - Consumed by `/hex-architect` on 2026-11-07 → `.claude/artifacts/adr_exec_env_model.md` (see the ADR entry above). After the ADR is accepted, the owner intends `/hex-loop <adr>` with the hardening session in the extras.

- **Active plan (hex-plan high, 2026-10-22, plan-approved): `.claude/artifacts/plan_pr637_round2.md`** —
  PR #637 round 2 (findings 1-17 of `.agents/batches/pr637-batch2.md`; issues #631-#636, #638). Phase 1 = cache
  (P1) then a measured D-CROSS gate; then tiers (conventions adoption), test tooling, platform, cleanups, release
  readiness. 15 pipelines + contract wave A0, 11 waves; satellites S1 (ocx-sh/conventions) and S2
  (ocx-sh/grimoire-lore) released once at G7. Research: `research_pr637_round2.md`.
  Next: `/hex-execute .claude/artifacts/plan_pr637_round2.md`.
- **Note for the next `/hex-init`:** plans now carry two more satellites — `conventions` →
  `/home/mherwig/dev/ocx-conventions` and `lore` → `/home/mherwig/dev/grimoire-lore`. Unlike the two in Pointers,
  both checkouts sit on owner branches, so their WPs use a separate worktree under this repo's
  `.agents/worktrees/sat-<repo>` from `origin/main` (plan D12), never commit in place.
- **ADR (hex-architect xhigh, 2026-10-25, Proposed): `.claude/artifacts/adr_publisher_trust_distribution.md`** + `system_design_publisher_trust.md` — publisher trust for the ocx.sh index: C1 minimal TUF over the index (offline root, one online key, `tough`, root chaining) beat B "index vouches" 418/370 after round-1 review; gated on owner Q1 (long-lived keys for the index anchor), else Fallback B. Phase 1: each publishing run keyless-signs its own digest. Research: `.claude/artifacts/research_publisher_trust_{package_ecosystems,frameworks,oci_policy,gapcheck}.md`; reviews + triage: `.agents/research/review_publisher_trust_{round1_*,revalidation}.md` (11 actionable left after revalidation, escalated). Next: owner Q1–Q3, then `/hex-plan`.
- **Discussion (2026-10-25, handed-off → architect): `.agents/discussions/release-signing-trust-default.md`** —
  phase 1 sign own OCI releases keyless + manual backfill + self-verify, no policy; phase 2 ADR: npm-style
  self-service signer onboarding for the ocx.sh index without an ocx release, rotation-safe, offline, operator
  override. Owner mandate: derive from established prior art, four improvised designs rejected. Research:
  `.agents/research/research_{release_signing_prior_art,signer_binding_ecosystems,trust_metadata_distribution,
  stable_signer_identity,release_signing_codebase}.md`. Next: `/hex-architect .agents/discussions/release-signing-trust-default.md`.
- **Active plan (hex-plan high, 2026-10-24, plan-approved): `.claude/artifacts/plan_issue_639_index_closure.md`** —
  federated ocx#639 closure: P1 ocx 7 steps, P2 indexbot 12, P3 catalog 8, P4 cross-repo gate; one serial pipeline
  per repo, repos parallel; critical path P2 → P4; landing catalog → ocx → indexbot.
- **Active plan (hex-plan xhigh, 2026-10-11, plan-approved): `.claude/artifacts/plan_docs_next_level.md`** —
  from the ratified `docs-next-level` discussion; contract wave P0 + 18 pipelines / 7 waves, critical path
  P0 → P2 → P5 → P9 → P12 → P13b → P14. Theme pinned to npm `@ocx-sh/theme@0.1.1` (on website main); theme gaps
  ship ocx-local, upstream patch for the owner (I4 divergence, no website push grant); production switch = repo
  changes, Bunny acts owner-side. Research/architect/adversary skipped (ratified discussion + 5 persisted lanes).
  Next: `/hex-execute .claude/artifacts/plan_docs_next_level.md`.
- **Discussion (2026-10-11, handed-off → loop): `.agents/discussions/docs-next-level.md`** —
  ocx docs to Starlight + `@ocx-sh/theme` (theme PR, SHA pin, D13 waived), generated
  CLI/env/config reference (one page per command group), reference rule enforced via
  docs-quality gate, `/docs-plan` task-first IA, production switch to Bunny `/docs/`,
  phase 7 deletes everything moved to ocx-website (VitePress tree, landing/team, CF Pages
  workflows, stale AI config). Every page reviewed vs docs-quality, non-regression
  baseline (grade + content inventory), final parallel haiku completeness sweep until dry.
  Fully autonomous. Research: `.agents/research/research_{reference-vs-explanation,
  docs-reference-recon,starlight-reference-generation,theme-gap-ocx-docs,
  docs-use-case-inventory}.md`. Next: `/hex-loop .agents/discussions/docs-next-level.md`.

- **Plan (hex-plan high, 2026-10-05, plan-approved): `.claude/artifacts/plan_update_family.md`** — #405, #42, #479,
  #548, #310, #590; 6 pipelines / 2 waves, one squashed commit per issue on `goat`; critical path P2→P5. Research:
  `research_update_upgrade_ux.md`. Owner rulings: frozen push skips refresh; `ocx upgrade` same-major unless `--major`; managed tier ignores `[update]`; `[update]` never fails a command.
  Next: `/hex-execute .claude/artifacts/plan_update_family.md`.
- **Active plan (hex-plan high, 2026-10-04, plan-approved): `.claude/artifacts/plan_typed_contract_registries.md`** —
  from the Accepted `adr_typed_contract_registries.md` (D1–D17); contract wave P0 + 5 pipelines / 3 waves, critical path P0 → P1 (D2 bottom-up,
  serial by static delegation) → P4. Subplan of `plan_ocx_interface_contract` (that one resumes at `/hex-finalize`). Research/architect/adversary
  skipped (accepted ADR); 1 spec reviewer on the decomposition. D2 fallback (ADR option 2) is K-12.
  `Next: /hex-execute .claude/artifacts/plan_typed_contract_registries.md`.
- **Parent plan (hex-plan xhigh, 2026-10-03; awaiting /hex-finalize after the subplan above): `.claude/artifacts/plan_ocx_interface_contract.md`** —
  40 in-repo WPs / 17 waves + X1–X5 (needs other-repo grant: ocx-mirror, ocx-sdk-python, ocx-sdk-rust). ADR now Accepted
  (validation B1 + 9 Warns applied). Panel spec/architect/researcher + codex (ran, not quota-exhausted); 1 spec re-validation: pass.
  `Next: /hex-execute .claude/artifacts/plan_ocx_interface_contract.md`.
- **Plan (hex-plan xhigh, 2026-09-29, done — review approved at 6b2163a23): `.claude/artifacts/plan_snapshot_lifecycle.md`** (
  7 in-grant WPs / 3 waves; next is `/hex-finalize`). No active plan. Out of grant: fork push (ocx-sh/rust-oci-client, blocks CI),
  ocx-indexbot, ocx-sh/index schema, ocx-mirror. Codex quota exhausted at plan review; copilot substitute ran.
- **ADR (hex-architect xhigh, 2026-09-29): `.claude/artifacts/adr_snapshot_lifecycle.md` (Proposed)** +
  `system_design_snapshot_lifecycle.md`, from `.agents/discussions/snapshot-lifecycle.md`. Research:
  `.claude/artifacts/research_snapshot_{registry_delete,index_format,deletion_security,ux_prior_art,multistage_promotion}.md`,
  `discover_snapshot_lifecycle.md`. Owner redesign (slim: prune registry-only + safeguard, announce sole index writer, not a linter) + rulings A–C applied; 2 open Qs left.
  Axis worth a Preferences hint: multi-stage promotion / release engineering.
- **Discussion handed off (hex-discuss, 2026-09-29): `.agents/discussions/snapshot-lifecycle.md`
  → architect.** First-class snapshot lifecycle: announce-time ephemeral marker, `ocx package prune`
  (retain N per channel / whole-channel teardown via GitLab `environment:on_stop`), index removal of
  marked tags only, no tombstones. Research: `.agents/research/snapshot-lifecycle-{codebase-recon,prior-art}.md`.
  `Next: /hex-architect .agents/discussions/snapshot-lifecycle.md` (floor: high).
- **Discussion handed off (hex-discuss, 2026-10-03): `.agents/discussions/ocx-interface-contract.md`
  → architect.** OCX machine-interface contract in three phases: (0) interface vocabulary + lints, typed `EnvVar`
  registry with a clippy `disallowed-methods` ban and two-way doc-coverage tests, plus a path-scoped sync rule;
  (1) a coherence pass over reports/flags/env/errors; (2) a compat baseline taken from the last release tag after the pass, a clap grammar
  spec in OCX-owned JSON, an in-workspace Rust generator, the Rust SDK pilot, and ocx-mirror as first consumer. Research:
  `.agents/research/research_{ocx_interface_recon,cli_interface_contracts_prior_art,zero_dep_sdk_codegen,interface_coherence_inventory}.md`.
  `Next: /hex-architect .agents/discussions/ocx-interface-contract.md` (floor: high).
- **ADR Proposed (hex-architect xhigh, 2026-10-03): `.claude/artifacts/adr_ocx_interface_contract.md`** +
  `system_design_ocx_interface_contract.md`, from the ocx-interface-contract dossier. Option D (hybrid; owned `cli.json`,
  bare roots with `schema_version`, errors stay on stdout, never-null, new `ocx_env` leaf crate). Re-score puts E (typify for
  Rust) ahead, 81 to 77; decided at phase-2 go/no-go. Panel spec/quality/security/sota + codex (ran, 12 Block), 1 fix pass, validation: 18/20 Block
  resolved, 1 Block left (mirror consumer gate cannot go red: `SweepEnvelope` `#[serde(default)]`), 9 Warn → escalated to owner.
  Reviews: `.claude/artifacts/review_adr_interface_contract_*.md`. Spin-offs ocx-sh/ocx#571, #572.
  Axis worth a Preferences hint: data model / compatibility (machine-output conventions).
- Retro candidate (project-context): "One build at a time host-wide; fan out edit workers freely (31 GB host OOM-rebooted)" — ledger hex-execute-parallel-build-oom, .agents/retro/reports/2026-09-28.md.
- Retro candidate (project-context): "Shared-checkout commits race prek's stash of all unstaged files" — ledger project-prek-stash-shared-checkout, .agents/retro/reports/2026-09-28.md.
- Retro candidate (project-context): "Build/verify time dominates loops (2,409 tool-busy min mined)" — ledger project-slow-builds, .agents/retro/reports/2026-09-28.md.
- Retro candidate (project-context): "bazel_tag_guard --self-test re-parses test modules ~34x (>300s)" — ledger project-bazel-tag-guard-selftest-slow, .agents/retro/reports/2026-09-28.md.
- Retro candidate (project-context): "Gitignored Cargo.bazel.lock.json goes stale; bootstrap repins only when absent" — ledger project-cargo-bazel-lock-stale, .agents/retro/reports/2026-09-28.md.
- Retro candidate (project-context): "Fresh worktree: cargo-bazel splice refuses TMPDIR under $HOME" — ledger project-fresh-worktree-bazel-splice, .agents/retro/reports/2026-09-28.md.
- Retro candidate (project-context): "worker-researcher lacks Write; cannot persist its research artifact" — ledger worker-researcher-no-write-tool, .agents/retro/reports/2026-09-28.md.
- Retro candidate (checklist-item): "Proxied grep/find/cat results are not evidence; decide via /usr/sbin/git and rtk proxy grep" — ledger project-shell-read-failures, .agents/retro/reports/2026-09-28.md.
- Retro candidate (project-context): "rm/pkill denials retried; decide the allowed cleanup path" — ledger project-rm-denied, .agents/retro/reports/2026-09-28.md.
- Retro candidate (checklist-item): "worker-builder must not git stash in a worktree shared with another writer" — ledger worker-builder-stash-shared-worktree, .agents/retro/reports/2026-09-30.md.
- Retro candidate (project-context): "Take .agents/build.lock with flock -o; a bazel server inherits the fd and wedges the lock" — ledger project-build-lock-bazel-fd-inherit, .agents/retro/reports/2026-09-30.md.
- Retro candidate (project-context): "Free-disk preflight before a build wave; cargo fmt truncated files at 0 bytes free" — ledger project-disk-full-fmt-truncation, .agents/retro/reports/2026-09-30.md.
- Retro candidate (checklist-item): "A gate worktree's TMPDIR lives outside every checkout; project-discovery tests walk up into ocx.toml" — ledger project-gate-tmpdir-inside-checkout, .agents/retro/reports/2026-10-24.md.
- Retro candidate (project-context): "zot-missing hint should name `ocx exec -- task …`; `ocx exec zot --` leaks OCX_GLOBAL=1" — ledger project-zot-hint-global-trampoline, .agents/retro/reports/2026-10-24.md.
- Retro candidate (checklist-item): "rtk `ok`/`identical` summaries are not evidence for push or diff; decide from the remote SHA and difflib" — ledger rtk-proxy-false-success, .agents/retro/reports/2026-11-13.md.
- Retro candidate (checklist-item): "verify:scoped omits test_exit_codes.py; run it for any CLI behaviour change before a finalize gate" — ledger project-scoped-gate-misses-suites, .agents/retro/reports/2026-11-13.md.
- Retro candidate (project-context): "`task test:parallel --force -- <path>` takes paths relative to test/ (`tests/x.py`); `test/tests/x.py` collects 0" — ledger project-test-parallel-path-relative, .agents/retro/reports/2026-11-13.md.
- Retro candidate (project-context): "Foreign-repo clones live outside the ocx tree; under .agents/worktrees/ cargo walks into ocx's workspace (exit 101)" — ledger project-nested-clone-cargo-workspace, .agents/retro/reports/2026-11-13.md.
- Retro candidate (project-context): "ocx-previous pins 0.6.5, not the last release 0.6.6 (D-31 follow-up)" — ledger project-ocx-previous-pin-stale, .agents/retro/reports/2026-11-13.md.
- Retro candidate (project-context): "Wall-clock-budgeted gates red under host contention while every test passes; re-run alone before investigating" — ledger project-wall-clock-budget-contention, .agents/retro/reports/2026-11-13.md.
- Retro candidate (project-context): "Run `ocx exec -- task …` from the repo root; from test/ it resolves the test/ocx.toml fixture (exit 75)" — ledger project-exec-cwd-resolves-test-fixture, .agents/retro/reports/2026-11-13.md.
- Retro candidate (project-context): "Local Windows runs need go-task on the Windows PATH; check `where task` before the cold cross-build" — ledger project-windows-local-task-missing, .agents/retro/reports/2026-11-13.md.

- **Plan (hex/patch-lock-advisory-tag, 2026-09-29, review): `.claude/artifacts/plan_patch_lock_advisory_tag.md`** — tag-scoped patch rules vs `ocx.lock`; WP1+WP2 merged, L2 fixed; hex-review (high) round-2 findings applied (one lock-currency predicate); next `/hex-review`.
- **Plan (hex/code-docs-cleanup, 2026-09-28, plan-approved): `.claude/artifacts/plan_code_docs_cleanup.md`** —
  code-docs cleanup, 22 WPs in 4 waves (adopt checks → per-crate sweeps → schemars text → baseline
  lock-in). Next: `/hex-execute` on it. Pointer also in `.claude/state/current_plan.md`.
- **Discussion (2026-09-28, handed-off → loop): `.agents/discussions/code-docs-cleanup.md`** —
  code-docs cleanup of prod Rust (1:4–1:6 reported, not gated), ADR/issue refs to pointers,
  log-string asserts to behaviour; ratchet over prod + Rust tests + Python suite. Next: `/hex-loop`.

- **Plan (goat, 2026-09-25, done — reviewed and approved at c3e6ad672): `.claude/artifacts/plan_bazel_cargo_port.md`** — port the
  remaining `task verify` cargo compiles (schema, clippy, doc ratchet, doctests) to cached Bazel
  actions on `refactor/bazel-test-binary` (PR [ocx-sh/ocx#527](https://github.com/ocx-sh/ocx/pull/527)).
  `/hex-execute` high, 4 serial WPs run in place on the branch; pointer in `.claude/state/current_plan.md`.
  Executed and approved 2026-09-25, `State: done`. Lessons: (1) a serial chain whose WPs all need the
  checkout's gitignored Bazel state runs best in place, one collapsed opus builder + opus L1 per WP;
  (2) the L2 cross-WP seat found real gaps no leaf saw (a new BEP producer outside the CWE-532
  proof's file set); (3) `dead_path_sweep` reds a spelled Bazel output path — derive it.
- **Plan `plan_test_speed_tiers.md` executed 2026-09-22…24 (goat checkout, `hex/test-speed-tiers`)** —
  14 WPs merged, `State: review`, `Next: /hex-review`. Lessons: (1) a *resumed* subagent's final
  report is delivered to the session lead, not to the sub-orchestrator that resumed it — ask every
  resumed worker to write its report to a file and poll that; (2) from WP-07 on, every WP merge is
  `git merge --no-ff --no-commit -m "Merge WP-…"` → stage the plan → `task verify --force` → commit
  (`.tmp/hex-tiers/merge.sh` shape); shape-(e) ported-from ranges can only be guarded AFTER the
  merge commit exists (tip must be an ancestor of HEAD, clean tree); (3) any `Cargo.toml` edit
  stales each checkout's gitignored `Cargo.bazel.lock.json` — repin before the merge verify
  (`TMPDIR=/var/tmp/ocx-splice CARGO_BAZEL_REPIN=1 bazel fetch --repo=@crates --repo_env=…`);
  (4) the cross-model adversary found four holes all seven opus leaf seats missed — keep it.
- **Active plan (sion): `.claude/artifacts/plan_bazel_build_adoption.md`** — the Bazel
  adoption ([ADR](../../.claude/artifacts/adr_bazel_build_adoption.md) Accepted 2026-09-21).
  `/hex-plan high`, 2026-09-21. **31 WPs, 12 waves, 4 repos** (ocx, rules_ocx,
  mirror-asciinema, server-hetzner1). Discover wave of 5 + 1 research axis; review panel
  (spec/architect/SOTA, all opus) + `codex:rescue` **ran** — 30 findings, 6 Block, one fix
  round, re-validation converged.
  **Three sibling pre-works landed mid-plan and were folded in (R2):** rules_ocx on Bazel
  9.2.0 done and pushed (branch `bazel-9` @ `9ced5ffb`, `ocx-sh/rules_ocx` PR #15, 80/80) →
  WP-00b **withdrawn**; the `agg` mirror spec built and validated (`~/dev/mirror-asciinema`
  @ `02e5fd1`, 6 platforms) → WP-29 resized to publication-only and **WP-33b split out** so
  the owner gate blocks one S-sized WP instead of the cast stage; the server reader realm
  implemented and tested (`bazel-cache-reader-realm`, `b469ae1`/`8667a34`) → WP-25 resized.
  Their common consequence is **C-029 — no red/green proof may depend on the owner-gated
  remote realm**; the whole corpus runs on `--disk_cache`, so every gate is demonstrable
  before the owner applies anything. Measured tool-path contract worth keeping: the tool
  digest lives in the **launcher text**, so actions re-key on a tool change (ADR ruling
  2(c) is green by construction) but the absolute-path launcher makes **RBE structurally
  impossible**, and only executables are exposed — no filegroups for package data.
  Research: `.claude/artifacts/research_bazel_mechanism_verification.md`.
  `Next: /hex-execute .claude/artifacts/plan_bazel_build_adoption.md`.
  **Lessons.**
  (1) **The ADR's stage-2 design rested on a premise one `sed` of the live taskfile
  refutes.** `rust:test:floor` (`taskfiles/rust.taskfile.yml:591-614`) runs
  `cargo nextest list --message-format json` — a **declaration** check that never reads a
  run, so moving *execution* to Bazel does not touch it. The ADR and this plan's first draft
  both specified a BEP + libtest-output reader, an L-sized WP, and a Block-tier "Don't Own
  Non-Domain Code" deviation, to rebuild a gate that did not need rebuilding. The architect
  seat found it. **Read what a gate actually executes before designing its replacement** —
  the discover report had quoted the exact command and nobody drew the conclusion.
  (2) **A measurement can fill a signal row and still not answer it.** `verify-deep`'s
  largest job is `Build & Unit Test (Windows)` (1250/1456/1487 s), not acceptance — which
  reads like go/no-go clause 4 firing. But the lane is Linux-only and a 3-OS matrix stage
  costs `max(legs)`, so **stage 2's contribution to `verify-deep` is structurally zero**.
  The ADR asked "which job is largest **and how much of it is compile**"; only the first
  half was measured. A verdict written off half a signal leaves the row empty.
  (3) **The plan dropped the ADR's own WP-1c and thereby deleted A2's abort.** Two seats
  caught it independently. An abort with no work package that can fire it is a decorative
  gate — the failure the ADR wrote a subsection against. Re-added as WP-30, gating the swap.
  (4) `--remote_instance_name` is **inert over an HTTP remote cache** (Bazel's HTTP client
  never puts it in the URL), so the ADR's "abandoning a poisoned generation costs one string
  bump" exit did not exist. Needs a URI path prefix + `--enable_ac_key_instance_mangling`
  server-side. A cheap-sounding mitigation nobody priced against the actual deployment.
  (5) `--local_test_jobs=1` is **global, never per-target-pattern** — the ADR scoped it "for
  the `//test/...` package", which would have serialised the Rust tests too and deleted the
  win. The per-target mechanism is the `exclusive` tag.
  (6) **`external/` are mode-160000 submodules**, so `external/*/BUILD.bazel` cannot simply
  be committed in the parent repo. Only the cross-model seat raised it.
  (7) The cross-model gate earned its keep an **eighth** time: 3 of its Blocks were net-new,
  including (6) and a semantic dependency cycle (WP-32 gated WP-34 while needing WP-34's
  rule as its subject) that four opus seats missed.
  (8) Preference hint for the next `/hex-init`: the seat that paid here was **SOTA /
  known-pitfall**, which produced a flag-existence table for a binary the repo does not yet
  have. BZL-FLAG-11's "prove it on the pinned binary's two help surfaces" is unrunnable
  before adoption, so a documentation-sourced table is the only pre-flight available — and
  it found six wrong flag positions.
- **Design record (hex-architect high, 2026-09-21, dossier fast path): `.claude/artifacts/adr_bazel_build_adoption.md`
  (Status Proposed), on `sion`.** From `.agents/discussions/bazel-full-adoption.md`. Bazel 9.2.0 /
  rules_rust 0.74.0 under Taskfile, four staged surfaces, `ocx.lock` as pin authority. Amended
  `adr_crate_split_workspace.md:19` in place (**not** superseded — the crate split stands in full;
  only its Bazel clause reopens). ADR index row added to `arch-principles.md`. Discover:
  `discover_bazel_full_adoption.md` (claim diff: 1 WRONG, 3 contradictions). Research axes
  security&compliance / technology-verification: `research_bazel_cache_trust_boundary.md`,
  `research_bazel_toolchain_verification.md`; operability&cost and design-precedent skipped on
  unexpired dossier citations. Panel (spec, quality, security — all opus) + Codex `nox-review`:
  **10 Block / 16 High**, one fix round, re-validation 30/30 closed.
  **Lessons.**
  (1) **A dossier's own `## Decisions` can rest on a premise a landed sibling record already
  refuted — and the root cause was a stale README.** The steelman duty found it and I verified it:
  `bazel-adoption-timing.md:50` ("Anonymous 403; bazel-cache reads now 401", 2026-09-20, server work
  *landed*) contradicts the next day's dossier asserting anonymous reads — and this file's own
  Memory row agreed with the 401 all along. Settled by measurement on hetzner1:
  `nginx/.../ocx-sh-10-bazel-cache.conf:29-33` puts `auth_basic` on `location /` with **no
  `limit_except`**, so GET is 401; `/srv/sh.ocx/bazel-cache/README.md:7-8` still says "reads are
  anonymous" and **that stale line is what the discussion rested on**. `bazel-cache.ocx.sh` **is
  not anonymously readable** — fix the README before it misleads a third decision.
  **Two-party agreement between an owner and one discussion agent is unexamined.** Read the
  *preceding* decision in the same series, and the live config, not the dossier's own citations.
  (2) **`nox-review` on a path under `.claude/` reviews NOTHING and still returns `status: ok`.**
  Its neutralizer strips agent-config paths by pattern: `counts: neutralized=1 of 1`, empty
  checkout, `verdict: needs-attention` about the missing document. Copy the artifact to a path
  outside `.claude/` first, then delete the copy. A `status: ok` whose `counts:` line says the
  subject was neutralized is the textbook unchecked green.
  (3) The re-run gate earned its keep a **seventh** time — 3 of its 4 Highs were net-new, including
  a hermeticity check that was *inverted* (it demanded a cache miss after touching an **undeclared**
  file, which a correctly isolated action legitimately survives as a hit, so it could never
  discriminate). No opus seat caught it.
  (4) **The fix round introduced a new wrong number beside a correct fix** — `54` (all
  `//crates/...` targets) substituted for `34` (test targets) at four sites, making its *own* floor
  contract unsatisfiable. Budget a re-validation for every correction pass; this is the second
  dataset for that rule.
  (5) A count nobody questioned was off by an order of magnitude: the ADR and all three reviewers
  carried "~15 acceptance modules"; `ls test/tests/test_*.py` is **172**, which moves the stage-4
  target count to ~274 and all but reaches BZL-CI-01's tripwire on day one. Re-derive counts,
  never inherit them.
  (6) **Measured 2026-09-21, supersedes what this file and the dossier carried.** CI medians over
  the last 50 successful runs: **verify-basic 1731 s, verify-deep 3407 s** — the `3347 s` in the
  2026-09-20 row below is stale, and the narrower fix has shown **no demonstrated movement** (the
  controlled before/after is still owed). `ocx.sh/bazelbuild/bazel` publishes 9.0.0…9.2.0 over five
  platforms (no linux/arm64 musl). `agg` has **no mirror sibling at all** — the prerequisite is a
  new `mirror-asciinema` repo on the `../mirror-bazelbuild/bazel/mirror.yml` pattern, not a tag
  bump. **`rules_ocx` is v0.4.0, not the 0.1.0 the dossier claimed** — clean on `main` @ `825f20b`,
  `ocx.project()` already live in `//ocx:extensions.bzl` and dogfooding its own lock; "outdated"
  is the 8.7.0 pin and being unverified on 9.x, nothing missing. Host envelope: 32 GB / 32 cores,
  `/tmp` tmpfs 76 % full.
  `Next: /hex-plan high "Bazel build adoption, per .claude/artifacts/adr_bazel_build_adoption.md"`
  — WP-0 is `bazel-adopt`'s 11 steps. Two orchestrator rulings were taken in autonomous mode and
  are recorded in the ADR **pending owner ratification**: the read-credential branch for the 401
  cache, and the ≥ 4 min / < 150 ms p50 performance threshold with WP-1a/WP-1c budgets.
  Preference hint for the next `/hex-init`: the axes that carried this ADR were
  **security & compliance** (shared-cache trust boundary) and **technology verification**
  (converting a prior lane's `UNVERIFIED` markers into primary-source facts) — the second is a
  *reusable shape*, not a topic: when a dossier cites research that flagged its own gaps, that axis
  is not covered.
- **Active plan: `.claude/artifacts/plan_test_speed_tiers.md`** (hex-plan, tier high,
  2026-09-22), implementing `.claude/artifacts/adr_test_speed_tiers.md` (+ Amendment AM-1…AM-8).
  State `plan-approved`, 14 WPs in 9 waves; pointer in `.claude/state/current_plan.md`.
  Stage 7 porting waves need a follow-up plan after the pilot's GO. Cross-model plan review was
  PARTIAL (Codex quota; thread `01a0ca87-0ca8-7052-b3a9-c054a282d4fa`). Deferred owner calls:
  B2 (diff-guard shapes opt-in via `--tiered-shapes` vs default; DEC-10 untouched); D-2 (one
  Deploy Dev dispatch for WP-04's `--exec` green). Research: `.claude/artifacts/research_cargo_dist_prehost_scan.md`
  (`global-artifacts-jobs` gates `host`; `host-jobs` does not).
  `Next: /hex-execute .claude/artifacts/plan_test_speed_tiers.md`
- **ADR written (hex-architect xhigh, 2026-09-22): `.claude/artifacts/adr_test_speed_tiers.md`
  (Status Proposed) + `.claude/artifacts/system_design_test_tiers.md`, from dossier
  `.agents/discussions/test-suite-speed-tiers.md`.** Option A: test-build placeholder provenance
  (the measured cause of the ~1.5% action-cache hit rate), a lint tier, verb markers + a
  `[security]` escalation list, T2 enforced by a full mark on `--no-ff` WP merges, local-only
  acceptance cache (no remote writer; any writer needs its own ruling), under-declared modules
  tagged `external`, port-down pilot-gated. Research: `.claude/artifacts/research_test_tier_{tooling,patterns,operability}.md`.
  Preference hint for the next `/hex-init`: research axis "operability & cost" mattered most
  (Prometheus/Tempo measurement overturned the dossier's assumptions).
  `Next: /hex-plan high "Tiered, cache-driven verification, per .claude/artifacts/adr_test_speed_tiers.md"`
- **Discussion handed off (hex-discuss, 2026-09-22): `.agents/discussions/test-suite-speed-tiers.md`
  → architect (tier high), on `goat`.** Test architecture for a fast AI loop, with Bazel caching
  as the lever: a lint tier for the 12 structural sweeps; an inner loop of cached `rust_test` +
  lint + smoke; verb-level `SCOPED_ROWS` with a coverage guard; full acceptance at WP merge and
  finalize; a dedicated fan-out port-down to `rust_test` (originals deleted after a mutation
  proof); agent files fixed to name the tiered gate; test builds carry placeholder provenance
  (`build.rs` bakes in describe/SHA/`GITHUB_*`, which invalidates all 181 acceptance targets on
  every commit). cucumber-rs rejected. Findings inlined under the artifact's `## Research`.
  `Next: /hex-architect .agents/discussions/test-suite-speed-tiers.md`
- **Discussion handed off (hex-discuss, 2026-09-21): `.agents/discussions/bazel-full-adoption.md`
  → architect (tier high), on `sion`.** Bazel 9 at all four stages (Rust unit tests per crate,
  casts, website, acceptance), existing bazel-cache.ocx.sh + otel.ocx.sh, no RBE, rules_ocx as
  the sole tool path via worktree/branch/`git_override`. Supersedes the 2026-09-20
  `bazel-adoption-timing` deferral: the narrower fix landed and per-crate test caching is the
  pain cargo cannot address. Research: `.agents/research/bazel_*.md` (six lanes).
  `Next: /hex-architect .agents/discussions/bazel-full-adoption.md` — reopens
  `adr_crate_split_workspace.md` "Bazel parked".
- **Discussion handed off (hex-discuss, 2026-09-20): `.agents/discussions/bazel-adoption-timing.md`
  → plan, applied inline on `evelynn`.** Verdict: Bazel deferred until the narrower fix is
  measured; server half landed (sccache.ocx.sh → Garage, bazel-cache reads closed,
  herwig-systems/server-hetzner1 #1–#3); ocx half = parallel acceptance in verify-deep,
  `CARGO_BUILD_TARGET` so schema-generate reuses the build dir, sccache-action with org
  secrets, the 210 s / 4×30 s unit tests. Research: `.agents/research/research_build_time_recon.md`,
  `research_build_cache_prior_art.md`, `research_graph_tools_middle_ground.md`. Re-measure
  verify-deep median (was 3347 s) before running the bazel-adopt gate.
- **Active plan (evelynn): `.claude/artifacts/plan_crate_split_workspace.md`** — the
  crate split ([ADR](../../.claude/artifacts/adr_crate_split_workspace.md) Accepted
  2026-09-16). **Batch B1 (phase 0 tooling) executed 2026-09-16 by sub-orchestrator
  `exec-b1`: WP-01, WP-03, WP-02, WP-04, WP-06, WP-05, WP-09 merged on `evelynn`; batch-end
  `/hex-review xhigh 3538b755..evelynn` (review-b1) returned **Needs Work** (0 Block / 8 High
  / 28 Warn, cross-model ran) and appended **WP-40**, which sub-orchestrator `exec-b1-fix`
  executed on 2026-09-16: six file-disjoint sub-WPs (rust, scripts, hooks, taskfiles, docs,
  ci) + an L2 aggregate fix pass in two more, every H1–H8 / W1–W28 fixed or recorded, owner
  rulings D1–D11 folded, D12–D18 raised; the cross-model gate was **partial** (Codex usage
  limit; its five leads reproduced and fixed by an opus seat, DX-43). `State: review`; the `B1-review` token is still
  HELD. `Next: /hex-review xhigh 0f54991e..evelynn` (B1 delta); only its Approve releases the
  token and starts B2.** Execution deviations DX-1…DX-42 live in the plan's
  "## Execution deviations" table; § Schedule log carries every merge SHA and gate quote.
  Owner questions open: D12–D18 in § Deferred findings. Cap 3 worktrees (2 under 16 GB free);
  full verifies one at a time (integration and release gates only); `task verify:scoped --force` escalates to full whenever a root
  manifest changed (taskfile and `scripts/**` edits route cheap since 2026-10-04), or a crate in `scoped_gate.py`'s
  `TABLE_ESCALATES` (`ocx_test_support`, `ocx`; `ocx_lib`'s row left with the crate at
  WP-37) — ≈ 10 min on this
  host, the scoped path ≈ 2 min.
  - Lessons from WP-40 (2026-09-16): (1) the pre-commit hook reads the Bash command TEXT,
    so a command that merely QUOTES a release-commit example (a heredoc writing docs, a grep
    pattern) is judged as that commit and refused — write such text through a file, never a
    heredoc; (2) a regex that decides whether a gate fires at all must match by SHAPE, never
    by an allow-list of options: `git <any-option> commit` bypassed both commit hooks
    entirely until the L2 seat probed 16 spellings; (3) `.claude/tests/**` ran under no CI
    job — every pin an owner ruling rested on was a check CI never executed; grep `.github/`
    for the task name before believing a structural test guards anything; (4) replacing a
    hand-rolled parser with a real one (tokenizer → `syn`) is only done when a DIFFERENTIAL
    over the live tree reports "old-only: 0" — the first cut silently dropped ~30 reaches on
    a one-token precedence bug; (5) a corpus union hides its members: "> 1 file walked" over
    21 crates passes with 20 of them gone — assert per subtree; (6) a needle list erodes
    silently unless the witness carries every needle; (7) `task claude:tests` run from inside
    `.agents/worktrees/` is half-blind (`test_all_markdown_refs_resolve` skips any path
    containing `worktrees`) — the post-merge run from the main checkout is the real one.
  - Perspective hint for the next `/hex-init`: `perspectives.always.when` should
    be `crates/ocx_{oci,sign,trust,config,store}/**` — the five security-sensitive
    trees, matching the Pointers line above, which WP-38 rewrote to agree with it.
    All five crates exist; `ocx_lib` is gone, so no pre-split glob remains to keep
    beside them.
  - Lessons from B1 (2026-09-16): (1) the L1 seat fires at every leaf join — three
    merges ran before their seat and every one came back "needs work" (a real SSRF
    ratchet bypass, a hook that missed `--message=`/`-F`/`--amend`, a gate that never
    ran `test_hooks.py`); review before merge, not after; (2) a 130-file `use`-line
    rewrite dropped the blank line after the SPDX header in two files and the full gate
    caught it only at hawkeye — audit `-U0 | grep '^-$'` hunks of any sed-shaped WP;
    (3) a guard's per-WP diff range and its release-base range see different things
    (in-series files are status `A` forever over the release base): run both, and name
    the plan-owned structural tests as the only line-check exemption (DX-17); (4) a
    `TMPDIR` under the repo reds `project_path_walk_without_git_or_ceiling_returns_none`
    on any tree — builder scratch lives in `~/.cache/`; (5) the plan's literal
    log directive `ocx_cli=debug` could never discriminate — the CLI's target is its package
    name `ocx`; measure the tool before believing the plan about it; (6) `codex:rescue`
    can die on the Codex usage limit mid-review — a skip is not a review, say so in the
    handoff; (7) `task claude:tests` listed one file — the hook and workflow tests were
    guards nobody ran until an L1 seat asked "which gate runs this?" (DX-13, F2).
  - Lessons from the plan run: (1) a cross-model adversary on a *plan* found the
    two defects the three-seat panel missed (an uncompilable two-commit move shape,
    a sealed trait with out-of-crate test impls) — both were code-path facts the
    plan had taken from research without opening the file; (2) `/hex-execute`
    has no batch concept, so a batch boundary must be a non-WP dependency token,
    never a table column; (3) a "scoped" verify default on a migration whose
    every WP touches `.claude/**` or `ocx_lib` is full-cost in practice — count the
    real full runs in a DEC rather than let the label imply savings; (4) a
    `codex:rescue` adversary spawned as a subagent returns its findings in the
    conversation and writes no file — the orchestrator writes the triage artifact.

- **Finalized (goat → `feat/extra-ca-certs`): `.claude/artifacts/plan_extra_ca_certs.md`** — extra CA roots for [ocx#448](https://github.com/ocx-sh/ocx/issues/448); `/hex-finalize` on 2026-09-14 recomposed 20 commits into 5 (tree-equality vs `backup/feat/extra-ca-certs-2dcad4ba`, rebased clean onto `main` @ `2cc0f172`), `task verify` 8027/8027 unit + 3435/3436 acceptance (known push-mount red), PR [ocx-sh/ocx#465](https://github.com/ocx-sh/ocx/pull/465) + Deep Verify dispatched; residual findings filed as #466–#471; installer contract on [ocx-sh/www-setup#23](https://github.com/ocx-sh/www-setup/issues/23). Merge is the owner's. Lessons: (1) a "reaches every client" contract is reviewed by enumerating construction sites, not by opinion — the Codex pass found three the four opus leaf seats missed; (2) recompose on the merge-base first and prove tree equality there, then rebase the short series — 5 commits rebase clean where 20 with merges would not, and `git merge-tree origin/main backup` gives a byte-exact proof of the rebase; (3) a helper used only by a `#[cfg]`-gated test must carry the same gate — local Linux green cannot show the `dead_code` red, and the first non-Linux build a series ever gets is the PR's smoke job (cost: one CI round + a series rewrite); per-commit `cargo check --all-targets` remains the cheap bisectability proof. No active plan on `goat`.
- Review pending: `.claude/artifacts/plan_ci_integration_review_fixes.md` — the
  `/hex-execute` run for #449–#453 finished 2026-09-13 at `sion` @ `df8d33bb`
  (`State: review`, not pushed). Every Block/High from the prior `/hex-review`
  and both cross-model gates is fixed and mutation-proven; three owner
  decisions are listed in its last Schedule entry. `Next: /hex-review` on that
  path. Pointer left beside the toolchain plan below rather than replacing it —
  both live on `sion`.
- Active plan: `.claude/artifacts/plan_toolchain_tree_layout.md` (toolchain tree
  layout — the closed depth-1 set). **Moved out of `.claude/state/plans/` on
  2026-09-08 — that tree is gitignored (`.gitignore:39`) and this plan must ship
  with the branch.** ADR addendum in
  `.claude/artifacts/adr_toolchain_activation.md`; research in
  `research_toolchain_tree_doc_surface.md` and
  `research_toolchain_tree_corrupt_states.md`; plan reviews in
  `review_toolchain_tree_plan_{spec,adversary}.md`. All four owner questions
  answered 2026-09-08: hold 0.6.1, **option B** (`active` + `links/` + `shells/`),
  C-082 carried as WP-0 rather than filed, Windows verification ignored by
  decision. Origin discussion parked at
  `.agents/discussions/shell-multi-activation.md`.
  State: `plan-approved` → executing on `feat/toolchain-tree-layout`.
- **A structural check whose failure message renders the pattern it forbids seeds its own
  corpus (2026-09-06).** C-062's repo-wide `--package` sweep prints the offending command line
  when it fails; that message lands in the verify log, which sat inside its own "repo-wide"
  scan scope. The **first true positive therefore made every later run red**, against its own
  previous output, with no code defect anywhere. Prune every tree the project writes logs and
  scratch to — gitignored ones especially — and prove the prune by **discrimination**, not by a
  green: one byte-identical probe file must red at the repository root and stay green inside
  the pruned tree. A green alone cannot separate "pruned correctly" from "the walker now
  reaches nothing". Sibling trap on the same check: a probe wrapped in backticks does not red,
  because the prose exemption strips backtick spans first — a probe that fails to red means
  the probe was wrong before it means the check is weak.
- **`git log` under the rtk proxy silently drops merge commits (2026-09-05).** `git log --graph`,
  `git log --first-parent` and `git log <range>` all render a history with every merge commit
  removed, so a feature branch integrating work packages reads as if nothing had been merged — and
  a resume that derives state from `git log` concludes the opposite of the truth. `git diff` is
  worse: it returns **empty**, even redirected to a file. Use `git rev-list --parents`,
  `git diff-tree -r --name-status <base> <ref>`, `git show --stat` and `git rev-parse`. Same family
  as the known `grep -c` / `rg` alternation defects; the failure is always a silent negative.
- **No worker-side locks; pipelines share one build's budget (v5, 2026-10-04).** The build-slot
  `flock` serialized every worktree to parallelism 1.0 (builders spent ~36 % of their lifetime
  waiting) and is retired. Rule: live pipelines x `CARGO_BUILD_JOBS` <= the single-build `jobs`
  in `.cargo/config.toml` (12), so RAM stays at about one build; workers never wait on a lock, a
  gate or a poll. Steps run the narrowest `cargo test -p x` and commit with `--no-verify`. Bazel
  and the docker acceptance suite are gate-only (orchestrator, background).
- **An orchestrator killed mid-run leaves its workers' commits but loses its own plan edits
  (2026-09-05).** Worker commits then cite `DX-` rows that exist nowhere, and renumbering is
  impossible because the commits cannot be rewritten. Keep the number allocation the commits already
  used, allocate the gap below it, and record the discontinuity as its own row. Corollary: write the
  plan's Status and Schedule-log mutation **per merge**, not per wave — the artifact is the only
  state that survives the session.
- **Discussion handed off (hex-discuss, 2026-09-04): `.agents/discussions/index-claim-command.md`
  → architect** — `ocx package claim` for [ocx#410](https://github.com/ocx-sh/ocx/issues/410) +
  the GitLab git transport of [ocx#411](https://github.com/ocx-sh/ocx/issues/411), owner-ratified.
  Nine decisions: `ocx package claim` beside announce; claim is its own command; owners written
  `login`/`id` only, no `format_version` bump, indexbot gets its own emit-drop ADR; ocx 0.6.1
  ships claim + git transport together; transport = one `GitLabForge`, REST reads / git writes,
  orchestration transport-blind (council 2/3; separate writer rejected); owner detection when
  `--owner` omitted, explicit list replaces, bots refused; credentials: `OCX_ANNOUNCE_TOKEN` =
  API token, `OCX_ANNOUNCE_GIT_TOKEN`/`_USERNAME` override the push, job token picked up under
  `git` only. Research: `.claude/artifacts/research_index_claim_{recon,prior_art,archaeology,council_transport}.md`.
  Fact corrections found: ocx's `forge/gitlab.rs:148-157` and `environment.md:128` overstate the
  job-token block (it reads files/branches/commits/MRs; cannot write); the indexbot owners ADR
  wrongly says the catalog omits `owners` (it renders them with a `github.com` href).
  **Promotion candidate for the next `/hex-init`:** convention "PR/MR author = the credential's
  identity, owners = the explicit list; the two never substitute" — the doc use-case page the
  discussion asked for. **Lane note:** `worker-researcher` has no Write tool (fourth run) — every
  lane returned inline and the orchestrator persisted; brief that role inline-only.
  Next: done 2026-09-05 — design record below.
- **Design complete (hex-architect high, 2026-09-05): `.claude/artifacts/adr_index_claim_command.md`
  (Status Proposed) + `system_design_index_claim_command.md`**, from the dossier
  `.agents/discussions/index-claim-command.md`. Discover: `discover_index_claim_map.md` (claim diff
  7 HOLDS). Research axes security / tooling / operability:
  `research_index_claim_{security,git_tooling,operability}.md`. Panel (spec, quality, security,
  sota — opus) r1: 5 Blocks; spec r2 found the round-1 ADR fixes never reached the design (B1) and
  an exit-86 rule whose second signal had no classifier arm (B2); Codex terra found 2 Blocks the
  panel missed — an unconditional fetch of a branch a first claim does not have, and an `ExitCode`
  variant without its arm in the wildcard-free `ErrorCategory` match — triage in
  `review_adr_index_claim_adversary.md`; reviews `review_adr_index_claim_{spec,spec_r2,spec_r3,quality,security,sota}.md`.
  Three fix rounds → 0 Block / 0 High; open questions zero (live `root.schema.json` read).
  **Lessons:** a fix brief names BOTH artifacts as edit targets and the re-validation checks
  cross-artifact, or the ADR moves while the design stays; a structural fix (moving the version
  gate across a phase boundary) re-opens producer/consumer and step-order checks — re-validate
  after every such fix, not only after the round; `codex-companion task --help` runs a real task.
  Deferred human questions: ADR § "Deferred to handoff".
  Next: `/hex-plan high "Index claim command, forge write transports, and forge-neutral owners, per .claude/artifacts/adr_index_claim_command.md"`.
- **Executing (hex-execute high, 2026-09-05): waves 1-2 of `.claude/artifacts/plan_index_claim_command.md` merged on `feat/index-claim-command`** — WP-1 exit code 86, WP-2 shared announce clock, WP-3 register amendments, WP-4 git-over-HTTP fixture + recording git shim, WP-5 forge write-transport surface. Resume at wave 3 (WP-6 onward); the plan's `## Schedule log` carries each merge SHA and its gate. **Twenty-six execution deviations recorded (DX-1..DX-26)** — the plan is the living design record, so read that table before wave 3: five are rulings the WP-5 edge-case hunt forced, and DX-24's `Redacted` newtype changes a field type WP-12 and WP-13 construct.
  **Lessons.** *A builder that goes silent has usually done the work* — two did (WP-4 stub, WP-5 stub, ~2h each); both trees were nearly complete and the right move was a fresh agent told to assume nothing and verify item by item, not to redo it. *Hand a gate that can discriminate*: I gave WP-4 `pytest --collect-only` as its non-regression check and the builder proved it passes in BOTH polarities — `conftest.py` loads `fake_forge` by path inside the fixture body, while collection does an ordinary import that registers the module in `sys.modules`, which is exactly the state where the fault cannot occur (DX-17). *Measure the tool before believing the plan about it*: three plan-named tests were wrong about git 2.54.0 — it exports `GIT_PUSH_OPTION_COUNT=0` with no push-options negotiation, so the absence assertion was satisfiable only by the fabricating hook it existed to forbid; a chunked push is always two receive-pack POSTs because of the `probe_rpc`; and a `HOME`-side `postBuffer` at or below `LARGE_PACKET_MAX` aborts every protocol-v2 fetch (DX-19). *The undefended-guard shape repeats within one package*: WP-4 round 2 cured it for one knob and round 3 found the same hole in the skip round 2 had just added. *Close a one-way door while it is open* — `Redacted` could only be introduced at WP-5's merge, since WP-5 is the sole writer of `forge/error.rs` while two later packages construct its variants.
  Next: `/hex-execute .claude/artifacts/plan_index_claim_command.md` — wave 3.
- **Waves 5-6 executed (hex-execute high, 2026-09-06): WP-14..WP-17 merged on `feat/index-claim-command`** —
  the `ocx package claim` CLI, the announce `--package` → positional window, and both acceptance suites.
  **Thirty-seven more deviations, DX-51..DX-87.** Two review rounds per panel package; every reviewer opus.
  **The suites are the whole story.** WP-16 ran against an already-implemented command, so it *validated*
  rather than specified — and three of forty-four tests reddened on arrival, including a duplicate-owner
  refusal whose exit code depended on whether the users API happened to be reachable. WP-17 then found two
  defects that make the headline feature dead: `claim --transport git` cannot succeed on **any** input (the
  multi-line request body reaches `render_push_options`, which refuses LF), and C-043's retry does not
  converge under `git`. Every unit suite in waves 3 and 4 was green over all five. The plan's own
  "shippable after wave 5" line was wrong, and only the end-to-end package could say so.
  **Lessons.** *A contract can have no carrier* — C-060 contracted an `author` key that nothing on
  `ClaimOutcome` could hold; three packages and four review rounds missed it because each checked only its
  own half. Ask, per contracted field, *which struct holds this?* *clap renders the **variant** doc comment,
  not the args struct's* — both write commands' long help was dead text, so a round-1 Block was "fixed" into
  text nobody could read; pin help by reading the **built** `Command`. *A required `ArgGroup` renders every
  member regardless of `Arg::hide`*, so a deprecation window's hidden flag reappears in `--help` without
  `override_usage`. *The sweep count was wrong a second time* — 99 across **fourteen** files, not fifteen,
  and one hit was a docstring; reproduce a count, never inherit it. *A stalled worker is a fourth failure
  mode* beside idle, terminated and delivered: 40 minutes with no writes and no reply. The salvage commit is
  what made it recoverable, and the fresh worker's first act — assume nothing, re-verify item by item —
  found the salvaged tests **red on arrival**.
  **Two mechanics worth carrying.** `git merge --squash` re-bases each step against the wrong parent: a
  second squash of a successive commit conflicts, because the commit you just made is not the old one's
  parent. Use `git cherry-pick -n` per commit, group them into the subjects the changelog needs, and prove
  the result by **tree identity** against the branch tip. And the hourly `/tmp` reaper deletes
  `forge::git_workspace`'s shim directory mid-run, producing up to 20 spurious failures — `TMPDIR=~/.cache/<wp>tmp`
  fixes it, while a **repo-local** `TMPDIR` does not (two config-walk tests expect no `ocx.toml` above them).
  Next: WP-18 (docs) and WP-19 (release gates), plus the two production fixes above.
- **A hermetic fixture can red a path the old suite only passed via the public internet
  (proxy-aware SSRF guard, ocx#407/#323).** The stdlib forward-proxy fixture made acceptance A
  fail with exit 75 AFTER the proxied pull had succeeded: `ChainedIndex`'s manifest/blob walks
  fell through from an authoritative miss to the registry-backed `ocx.sh` source, and the twin
  test was green only because that dial reached the public ocx.sh and got a 404. Grep the trace
  for external dials before blaming the fixture; fixing the walk (four sibling walks already
  honoured the authoritative stop) was right, aliasing the fixture would have hidden a contract
  violation. Same run: three reviewers missed that a textual host check must judge the SAME
  normalised form the transport dials (`0x7f000001`, `[::1]` slipped a raw `IpAddr` parse);
  the security perspective caught it, the researcher confirmed the class. Codex's one-shot
  then found the remaining route-blind spot in the resolver hook (destination named like the
  proxy on a direct route) — deferred with a pin-map design, since its fix would reopen #323.
- **The cross-model gate earned its keep a SIXTH time, and this run makes the pattern
  unambiguous.** Eight Claude reviewers on the shell-env branch (spec, test-coverage,
  security, escaping, performance, docs, architect, SOTA) produced 6 Block findings between
  them. Codex then found two more that every one of them had missed, both in the revert
  planner and both requiring the same setup nobody had constructed: *two scopes declaring the
  same key, retiring in the same prompt*. Its stated mechanism was wrong on one of them
  (it blamed restore ordering; the real cause was that the global scope carries no priors at
  all), which is the point — **a cross-model finding is a lead, not a verdict.** Opening
  `reconcile.rs` is what turned a wrong explanation into the right fix. Never treat the
  adversary as the optional last layer, and never relay its diagnosis unopened.
- **File-disjoint decomposition is what made a 26-finding fix round parallelisable, and the
  refusals were the most valuable worker output.** Six workers, one worktree each, disjoint
  file sets. Three of them correctly REFUSED items that crossed their boundary rather than
  reaching into another worker's file: W2 refused R1 with a compile-level argument (every
  carrier shape that could hold a global prior is built by exhaustive struct literal in
  `activate.rs`, so Rust has no partial-literal escape), W3 refused P2 because `Verdict`
  lives in W2's file, and W5 refused three register rows needing Rust tests. Each refusal
  came with the exact patch the next worker should apply. A seventh "cross-file follow-up"
  worker then landed all of them in one commit series. **Brief for the outcome and say a
  reasoned refusal with evidence is an acceptable answer** — otherwise the agent reaches
  across the boundary and the merge conflicts.
- **A worker can die on an API error and report nothing.** W5 (the vacuous-check pass) came
  back as `Agent terminated early due to an API error: 403 Unable to verify organization
  membership` having done zero work. That is a *third* failure mode alongside "idle without
  reporting" and "delivered": **terminated without starting**. The tell is that the result is
  an error string rather than a report or silence. Re-spawn it; do not assume the work
  happened. Its worktree was still at the base commit, which is the cheap check.
- **`task --force` skips `preconditions:` on go-task 3.52** (found by the re-spawned W5 while
  writing a guard against a silent degrade). Any guard that must survive the `--force` this
  repo's own conventions recommend belongs in `cmds:`, never `preconditions:`. A guard that
  evaporates under the flag everyone passes is the same class as an unreachable red state.
- **`task verify` exceeds the 10-minute foreground bash cap on this repo.** Backgrounding it
  from a subagent gets it killed at the turn boundary (the exit-143 lesson above). What works
  from an orchestrator: `nohup … > log 2>&1 &` with `disown`, then a `Monitor` until-loop on
  the PID. Full run here: ~25 min wall (5959 unit + 2664 acceptance), exit 0.
- **A red CI leg can be fixed by a change aimed at something else — check before investigating.**
  `test_a_real_pwsh_prompt_hook_applies_on_cd` was red on the PR before this round. The fix
  round never targeted it; W4's unrelated refactor of `power_shell_registration` (extracting
  `function global:__ocxReconcile` so the wrapper and the prompt share one guarded entry
  point) made it pass. Re-run the failing leg against the new tip before opening an
  investigation into it.

- **A doc comment that states a guarantee the code does not have is this codebase's
  most repeatable defect — caught THREE times in one wave.** A serde paragraph claimed a
  truncated stamp "cannot deserialize into a valid-looking one" while an `Option` field
  read a dropped key as a valid tier; a floor doc claimed "every caller passes one of the
  named constants" when there were zero callers and the file's own test passed arbitrary
  floors; a join doc claimed "no failure mode at all — none of them can contain the
  separator" when Windows `split_paths` reads `"` as a quote and can emit a segment
  containing `;`. Each was written by a careful worker and each survived one review round.
  **Add "read your doc comments back against the code" to every builder brief**, and have
  reviewers treat a doc-asserted invariant as a claim to falsify, not as context.
- **My own instruction caused a Block.** Round 1 told a builder to delete `std::env::join_paths`
  for a manual `PATH_SEPARATOR` join; that tore quoted Windows segments and widened the
  search path in the one function whose subject is narrowing it. The reviewer caught it.
  **Orchestrator instructions are a defect source with no review stage of their own** — when
  a brief tells a worker to replace a stdlib call with a hand-rolled one, that is exactly
  the `quality-core.md` *Don't Own Non-Domain Code* case, and the brief should have to
  justify it the way a diff would.
- **The cross-model gate is not the only adversarial layer that earns its keep — the
  *researcher* perspective did, decisively.** Six reviewers ran on one work package; four
  independently found the same Block (a `Err(_)` arm swallowing a security guard's refusal).
  The researcher was the one that made it un-arguable, with three projects that shipped the
  identical loop: asdf#2166, opencodex#1439 (same PID, `execve` in place, ~31 h CPU over
  3.7 days) and claude-code#47978 (2,171 processes, kernel OOM). It also found that pyenv
  *proposed and rejected* the exact marker-in-file identity check this design adopted, and
  that the directory-list alternative pyenv chose instead is what pyenv#2696 reports as a bug.
  Ecosystem evidence turns "I think this is a defect" into "three projects shipped it".
- **Two concurrent `task rust:verify` runs are not a trustworthy gate on this host.** The
  same single `shell::tests::live_*` test failed in two **file-disjoint** worktrees in one
  concurrent pair, with `pwsh` SIGABRT and a .NET `FileLoadException` naming a *truncated*
  PublicKeyToken — while an earlier concurrent pair of the same two trees was fully green.
  Discriminated, not assumed: passes 3/3 alone on base and in both trees, and both full
  verifies pass **serially** (6826/6826, 6843/6843), as does the merged branch (6890/6890).
  Run verifies one at a time. And note the shape: `task rust:verify --force > log 2>&1; echo $?`
  reports the **`echo`'s** status — the verdict is `Failed to run task` inside the log, the
  same wrapper-exit-code trap the CI lesson already records.
- **A `pub fn` in a library crate that is never called triggers no `dead_code` lint**, so a
  security predicate can ship fully written, fully documented, fully tested — and wired to
  nothing. Two reviewers had to read the call graph to find it. When a contract says
  "X refuses", the review question is *where is X called*, not *does X exist*.

- **Design record (hex-architect, 2026-09-06, tier xhigh, dossier fast path):**
  `.claude/artifacts/adr_crate_split_workspace.md` (Status Proposed) +
  `.claude/artifacts/system_design_crate_workspace.md`. Dissolves `ocx_lib` into
  15 library crates + `ocx_test_support`; Option A (layer in place, then extract,
  weighted 83 vs 66/68/52); `resolve_tiered` stays in `ocx_trust`; exit-code
  classification in `crates/ocx_cli/src/exit/`; `layer_layout` in `ocx_oci`;
  `ocx_sign` extracts ninth after store/index/package. Research this run:
  `research_crate_split_{data_model,performance,operability}.md`; discover
  `discover_crate_split_workspace.md`. Review: 4 seats + Codex terra → 6 Block /
  14 High fixed in one pass, spec re-validation pass. Owner-deferred: `ocx_console`
  below libraries (OQ3), `--cfg ocx_testing` vs feature, deep-suite per-PR trigger
  (OQ1, `merge_group` recommended), `native_transport` escape hatch for grimoire,
  pre-existing opt-in SSRF guard (3/4 builders unguarded; relates to PR #409).
  Follow-ups outside the write surface: ADR index row in `arch-principles.md`;
  CLAUDE.md "Stability tiers" gains the ecosystem tier (named in the ADR).
  Lessons: a single-line grep undercounts multi-line `impl` blocks (37 vs 58) —
  count with a comment-stripped multi-line scan; the Codex job's `status --json`
  nests under `.job.status`, so a flat parse reads "?" and false-stalls.
  Preference hint for the next `/hex-init`: research axes "data model /
  compatibility" and "operability & cost" carried this ADR — worth listing.
- **Discussion hand-off (hex-discuss, 2026-09-06):**
  `.agents/discussions/crate-split-and-verify-tiers.md` → `/hex-architect`
  (tier floor `high`). Decided: dissolve `ocx_lib` into responsibility-derived
  `ocx_*` crates, layer in place first (boundary tests, then extraction);
  satellites link library-shaped ops, CLI for workflows; three stability tiers
  (internal / ecosystem / interface); scoped WP gate ≤ 5 min with full gate at
  `/hex-review` + `/hex-finalize`; Bazel parked. Addendum: grimoire is a
  second lockstep consumer (signing stack incl. trust policy, generic OCI);
  map first, order later, no crate column pre-named. Research index:
  `.agents/research/research_crate_split_{recon,prior_art,archaeology}.md`,
  `research_test_impact_adjacent.md`, `research_crate_decomposition_patterns.md`.
- **Design record (hex-architect, 2026-08-24/25):**
  `.claude/artifacts/adr_shell_env_overhaul.md` — tier high, Status `Proposed`,
  supersedes `adr_live_env_reload.md`. Replaces direnv with a native per-prompt
  reconciler; consent model, `[shell.trust]` whitelist, `__OCX_ENV_STATE` carrier,
  one project key + one per-project state root, `--[no-]hook` symmetric with
  completions. Scope brief `.claude/artifacts/brief_env_overhaul.md` (authoritative);
  Discover map `discover_shell_env_map.md`; research
  `research_{project_state_layout,trust_whitelist_grammar,shell_integration_rollout,private_env_state_vars}.md`;
  panel findings `review_adr_env_{spec,security,quality,sota}.md`.
  Converged in 3 rounds: opus panel (spec/quality/security) + SOTA → 9 Block fixed →
  Codex cross-model gate → 3 net-new (2 Block) fixed.
  **Key reversal from the predecessor**: the phase-1/phase-2 dependency on
  `adr_project_toolchain_links.md` ([#189](https://github.com/ocx-sh/ocx/issues/189))
  is NOT real — the reconciler works against digest paths, links are an optimization
  plus the frozen-process class. The two are independent tracks.
  **Owner gates**: 3 open questions (whitelist key shape, default-on blast radius,
  WinPS 5.1 fidelity) and the flip to `Accepted`.
  Research axes worth keeping as `hex.md › Preferences` hints: per-project state
  layout; trust/whitelist config grammar; generated-shell-integration rollout lag.

- **Active plan (hex-plan high, 2026-08-25):**
  `.claude/artifacts/plan_shell_env_overhaul.md` — the shell env overhaul, State
  `plan-approved`, 19 file-disjoint work packages in six waves. Spine
  `.claude/artifacts/design_spec_shell_env_overhaul.md` (C-001..C-052, S-001..S-045).
  Research `research_{shell_hook_cast_recording,prompt_hook_ci_testing,shell_env_sota_gap_check}.md`.
  Next: `/hex-review .claude/artifacts/plan_shell_env_overhaul.md` — waves 0-5 all
  merged except WP-12b (spike-gated nushell leaf, nothing depends on it).
  **Execution lesson, waves 4-5:** every defect this run found came from running the
  suite somewhere the author could not, never from reading the code. The host has no
  nushell or elvish, so those arms skipped silently and shipped broken; a uid-0
  container ignores the `chmod` three tests staged their premise with, so they were
  green without checking anything; and `coexistence::detect` passed CI for a whole
  wave against a `DIRENV_DIR` spelling real direnv never emits. **Run the fixture
  against the real thing before believing a green.**
  **Plan lives in `.claude/artifacts/`, not `.claude/state/plans/`** — the latter is
  gitignored (`.gitignore:39`) and the plan had to be committable.
  **Review lesson, third dataset:** the panel's single highest-value finding was a
  *false* claim in its own input — the architect worker asserted `project/hook.rs` had
  zero call sites and scheduled it for deletion in the sequential commit gating all 18
  other packages; it is live (`direnv_export.rs:11,94,96,102`). Two other Block-tier
  findings were the same shape: a gate homed at a seam that does not reach the surface
  it defends (`emit_lines` never routes through `Env::apply_entries`), and a security
  property asserted against a shipped mechanism that implements the opposite
  (`ScopeSpec`'s deserializer *drops* unknown keys). **A "zero call sites" or
  "X already does Y" claim is not evidence until you grep excluding the defining file.**
  **Cross-model gate caveat:** `codex:rescue` ran but `--model gpt-5.3-codex` (the
  `terra` mapping) was rejected — *"not supported when using Codex with a ChatGPT
  account"* — so the run used Codex's account-default model. It still found two real
  Blocks the opus panel missed (the `resolve_env*` seam is `tasks/resolve.rs:724`, not
  `composer.rs`; WP-14's DAG was missing two edges). Fix the `terra` model string.

- **Active plan (hex-plan, 2026-08-09):**
  `.claude/state/plans/plan_interpolation_token_grammar.md` — ocx#303, tier high,
  State `plan-approved`. Design record
  `.claude/artifacts/adr_interpolation_token_grammar.md`; research
  `.claude/artifacts/research_interpolation_token_grammar.md`.
  Next: `/hex-execute .claude/state/plans/plan_interpolation_token_grammar.md`.
  Review converged at the round-3 cap: panel (spec/architect/SOTA) → 29 fixes → cross-model
  Codex gate + re-validation → 13 more → final check, one block-tier defect closed.
  **Then the owner reversed the central decision** (2026-08-09, after review): OCX claims
  every `${…}`; no foreign-token pass-through, no reserved-root set, `$${…}` the only escape.
  Reason: pass-through makes OCX's namespace hostage to other tools' vocabularies. Plus D14 —
  refusal scoped to resolve/publish, read-only paths (incl. `pull`/`install`) stay permissive.
  ADR + plan rewritten; #221 amended on GitHub. **D14 and the reversal are unreviewed** — the
  panel ran against the superseded design.
  **`.claude/state/current_plan.md` deliberately NOT repointed** — it still names
  `plan_servable_index_snapshot.md`, which is mid-execution with a dirty worktree at
  `.agents/worktrees/wp8`. Repointing would hijack that run's `/next`. The owner decides
  which plan owns the pointer.
- **A correction pass overshoots into a new false claim — budget a check for the fix, not
  only for the defect.** The 2026-08-31 consent round found that the record's premise about
  git (`safe.directory` "has no glob support") was simply wrong. The fix pass corrected it
  and then asserted *exact* parity at six sites, including a doc comment that feeds the
  published JSON schema. Measured with controls, git's `/*` **refuses** the named directory
  and allows only what is nested under it; ours grants it. A fix-round reviewer caught it —
  the same failure class the round existed to close, one layer later. Two rules fell out:
  when a claim about an external tool is load-bearing, **run the tool** (a five-line probe
  with a positive and a negative control beats any man-page paraphrase), and always spend
  one reviewer on the fix diff itself, never assume a fix round is self-verifying.
- **A codex-companion job's `status` stays `running` after its worker dies.** The
  2026-08-31 consent review's gate job froze at minute 1; its pid was gone while the state
  JSON still read `"status": "running"`, and the agent polling it reported "long reasoning
  turn" for two hours. Liveness is `ps -p <pid>` on the pid in the job's own JSON plus log
  mtime growth — never the status field, and never the shared broker process, which stays
  alive with CPU burn across all jobs and so returns the same answer in every state. Brief
  every Codex-driving agent with this and give it a time budget; a skip with a reason is a
  valid gate result.
- **Note for the next `/hex-init`:** a worker went idle without delivering its report and
  had to be pulled with `SendMessage`; treat "idle" as "not reported" and pull, do not
  assume completion.
- Plan `.claude/state/plans/plan_package_integrations.md` — package
  `integrations`, [ocx-sh/ocx#221](https://github.com/ocx-sh/ocx/issues/221),
  branch `soraka`. **Complete, awaiting merge.** Two review rounds
  (`/swarm-review` max, then `/hex-review` high) plus two fix rounds; Codex `sol`
  returned `approve, no material findings` on the final state. `task verify`
  exit 0 (2011 acceptance). Deferred, filed as
  [ocx-sh/ocx#306](https://github.com/ocx-sh/ocx/issues/306): the patch overlay
  re-emits a shared dependency's *env* entries, because base roots and companions
  are composed by separate `compose` passes that share no `seen` set. The
  `integrations` carrier was fixed surgically (merge-site dedup keyed on the
  **stripped** identifier); unifying the two passes needs its own ADR.
- **The single highest-value review lesson of this feature:** the cross-model
  (Codex) pass found the one defect the entire 8-worker Claude panel missed — a
  duplicate-row regression the fix round had just introduced. Twice now the
  adversary has produced the run's most valuable finding. Never treat it as the
  optional last layer.
- **Corollary, learned the same run:** a reviewer that "confirms" a finding is
  not evidence. Round 2's architect asserted D16 ratified the shipped wire key;
  it ratified the opposite, and only opening the ADR settled it. Round 1's spec
  reviewer marked the merge-site dedup CLOSED while the architect found it broken
  on the advisory-tag axis. Open the file before relaying a claim either way.
- **Dead gate (repo finding, 2026-08-09, unfixed):**
  `.claude/tests/test_ai_config.py::TestPlanStatusBlock` filters candidates to
  git-tracked files, but `.gitignore:39` ignores all of `.claude/state/` — so
  the set is always empty and its three real assertions skip in every worktree,
  reporting "fresh checkout where no plans exist", a cause never observed.
  29 plan files on disk, 0 tracked. Plan Status blocks are effectively
  hand-verified. Out of scope when found; owner notified.
- **Protocol drift:** `meta-ai-config.md` "Plan Status Protocol" enumerates only
  `/swarm-*` values for the `Step` field; hex plans write `/hex-plan → …`.
  Accurate but outside the enumeration `/next` and `/finalize` read.
- **Perspective gap for the next `/hex-init` — reproduced across two rounds:**
  7 review-shaped workers produced 1 full report (researcher) and 1 partial
  (the Codex adversary, which nonetheless found the single most valuable
  defect of the run). reviewer:spec / reviewer:security / architect returned
  nothing in round 1, and re-spawning security + architect in round 2 with
  explicit "your final message IS the deliverable" briefs reproduced the
  failure exactly. Two SendMessage pulls each changed nothing.
  **The pattern:** workers whose output is a *file* deliver through the file
  (all 5 Discover explorers delivered; the ADR author wrote 1287 lines but
  never returned a summary); workers whose only output is a *report* go idle.
  Practical consequence for an orchestrator: verify load-bearing claims
  yourself and treat review-panel delivery as unreliable — in this run the
  necessity of the constitution deviation, the DoS bound, the traceability
  coverage and a CWE-451 finding in C-005 all had to be established directly.
  **FIX CONFIRMED (2026-08-09, execute phase):** give the reviewer a *file* as
  its deliverable — "write findings to `<path>`, append each the moment you
  confirm it, reply with just the path and a one-line verdict". An 8th
  review-shaped worker, same opus model and same task as one that had just
  idled twice, produced a full 16-contract sweep this way: 1 blocking gap and
  4 notes, including five acceptance scenarios that were Unchecked Green
  because the stub threads `Vec::new()` instead of `unimplemented!()`. The
  incremental-append instruction is load-bearing — it makes a partial run still
  worth something. Make this the default shape for every review spawn.
- **Session-outage recovery (2026-08-09, proven):** a killed session loses every
  subagent *process* but keeps their *file edits* — the working tree is the
  durable artifact. Recover by re-running the phase gate and reading what
  actually compiled, never by re-spawning the original brief blind: the stub
  worker died ~90% done, and a blind re-spawn would have redone finished work.
  Checkpoint the instant a gate goes green (`task checkpoint`); this run went
  through two outages with the stub uncommitted.
- **The command proxy fabricates line numbers and collapses grep output.**
  Observed repeatedly this run: `grep -n` returning `"N matches in 1F"` with
  mangled bodies instead of matching lines, and — worse — an `awk` call
  reporting a match at line 2092 of a file that is 1767 lines long. A
  verification step that trusts that output is worse than no verification,
  because it reads as evidence. When a line number or match count is
  load-bearing, cross-check it (`wc -l`, a second tool, or the Read tool,
  which is not proxied) before acting on it.
- **`git grep` is blind to untracked files.** During a stub phase the newest
  file is untracked by definition, so `git grep -c '<symbol>'` reports zero and
  reads as "the worker did nothing". Cost one false accusation and one wasted
  worker spawn here. Use plain `grep -rn` to verify anything a stub phase
  created, and prefer the compiler's own output over a text search.
- Displaced pointer: `.claude/state/current_plan.md` previously named
  `plan_testing_hardening.md` (branch `testing-hardening`, phase 4 complete,
  awaiting PR #287 which was closed unmerged — its fixes are unlanded, so that
  plan is stale-but-unfinished, not done).
- **A silent subagent is not a failed one — and not a finished one either**
  (execution session, 2026-08-11; sharpens the older "treat idle as not
  reported" note above with a second dataset). `wincheck`, `winfix`,
  `pubreview`, `conflict-core` and `conflict-cli` all signalled idle and never
  delivered, including after explicit pulls naming the exact output contract;
  `conflict-docs` delivered a first-rate report unprompted. Same models, same
  session — so delivery is not a model property and cannot be planned around.
- **So audit the refs, not the report.** `winfix` had produced two sound
  commits; reading its diff directly — rather than waiting on a report it never
  sent — is what surfaced a defect *that diff introduced*. `conflict-core`
  resolved its last hunk correctly in the window between one grep and the next.
  The work is observable without the agent's cooperation: `git log`,
  `git status`, marker counts, and a compile. Check those first, pull second.
- **Corollary — the orchestrator's own checks lie the same way.** Three in one
  session returned a passing result while being structurally incapable of
  failing: `${PIPESTATUS[0]}` (zsh uses `$pipestatus`, expands empty),
  `find -newermt '-75 seconds'` (`find` is `bfs` here and rejects it — error to
  stderr, empty stdout read as "settled"), and `for f in $FILES` (zsh does not
  word-split unquoted parameters, so `stat` got one giant filename and the
  sentinel survived as "settled"). Each was caught only because it contradicted
  something directly observed seconds earlier. Make the failure loud — guard
  every watcher with an explicit failure branch rather than inferring success
  from empty output.
- **PARKED (owner decision, 2026-08-11): `/hex-plan high` for ocx-sh/ocx#183**
  (zip layer media type). Discover + Research complete (7 workers); Design never
  started and no plan artifact or ADR exists. Research rejected the issue's stated
  digest-identity rationale, so #183 is parked pending a vendor-checksum metadata
  field rather than reframed as ordinary archive-format support. Do not resume it
  as a media-type feature — a resume starts from the checksum field.
  - Research persisted: `.claude/artifacts/research_zip_layer_oci_precedent.md`,
    `research_zip_artifact_classes.md`, `research_zip_streaming_constraints.md`.
  - Key constraints for whoever resumes: media-type legality is settled and cheap
    (artifact manifests impose no layer-format rule; Sylabs/WASM precedent).
    Streaming zip is disqualified — buffer→verify→parse via central directory
    only, PLUS local-vs-central cross-validation, because CVE-2025-54368 (uv)
    shows one digest can parse two ways. Port `read_entry_capped` from
    ocx-mirror `crates/ocx_python/src/repack.rs` for bomb caps. Zip cannot carry
    the exec bit reliably (protobuf#10301) so a post-extract mode policy is
    mandatory. `adr_layer_layout_config.md` binds: existing tar publishes must
    stay byte-identical.
  - Related landed work: "package test refuses a layer archive it cannot name a
    media type for" made unrecognized layer extensions a hard error in
    `pull_local::stage_layers`; its regression test pins "zip is refused" and
    must be deliberately flipped if the decision is ever revisited.
  - Note for next `/hex-init`: `worker-researcher` has no Write tool, so
    "persist a research artifact" instructions cannot be followed by that role —
    the orchestrator must persist, or the role needs Write.
- **2026-08-19 `/hex-architect` lesson (tier high, `adr_sbom_attestations.md`):** the
  cross-model adversary caught a wire-format directive error the whole panel had
  propagated (rekor `dsse:0.0.1` payloadHash covers the DECODED payload bytes, not the
  PAE) — keep the adversary ON for wire-format ADRs regardless of overlay defaults.
- **SBOM attestations milestone: done.** `.claude/state/plans/plan_sbom_attestations.md`
  finalized; landed as [ocx-sh/ocx#325](https://github.com/ocx-sh/ocx/pull/325)
  (merged 2026-08-20). No active plan.
- 2026-08-20 execution lesson: running a wave-landing or history-writing git operation
  with an inherited working directory landed it on the fixed `soraka` branch (repaired
  same turn; `soraka` moved back to its prior tip). Every git call in an orchestrator
  turn carries `-C <worktree>` or a leading `cd &&` — no exceptions.
- **2026-08-21 `/hex-review high` on `ocx package copy` (branch `evelynn`, 33 files, +3757).**
  Verdict Request Changes. 8-worker panel + Codex gate; 73 severity-tagged findings.
  - **The adversary produced the run's best finding for the THIRD time.** Codex found a
    Block the entire 8-worker Claude panel missed: `fetch_manifest_raw_bytes_addressed`
    (`oci/client.rs:2060-2062`) verifies bytes against the **registry-supplied**
    `Docker-Content-Digest`, never against the **requested** digest, and
    `oci/copy.rs:125` never compares the two. A registry answering `GET /manifests/A`
    with self-consistent bytes for B gets B pushed while `publisher/copy.rs:240` merges
    **A** into the target index — pointing it at a manifest that was never copied. The
    re-run reports `Unchanged` (`:188` compares source-vs-target, both A) over a
    permanently broken index. Never treat the cross-model pass as the optional layer.
  - **A read-site audit table is worth more than a security narrative.** Asking
    reviewer:security for "every read: file:line, addressing, does it decide a write,
    verdict" produced 15 rows and found **4** Invariant #5 violations where Stage 1 had
    found 1 — proving the obvious one-line fix was insufficient. Ask for the enumeration,
    not the opinion.
  - **`worker-researcher` still has no Write tool** (confirmed again). It returned inline;
    the orchestrator persisted `.claude/artifacts/review_r1_sota_package_copy.md`. Its
    outside-in lens found the mount auth-scope gap all seven Claude reviewers missed.
  - **File-first delivery defeats the idle-worker failure.** Every worker was told to write
    its artifact BEFORE returning a summary. Five of eight then went idle without a
    summary — and lost nothing, because the file was on disk. Make this the default brief.
  - **Two workers disagreed on a fix direction and the file settled it.** spec said "amend
    the ADR to match the code" on the canonical-tag phase; architect said "fix the code".
    Reading `client.rs:642-682` showed the merged index is used for one digest lookup the
    copy path already has — architect right. Open the file; do not pick the confident one.
- **2026-08-21/22 `/hex-execute high` on `ocx package copy` (branch `evelynn`).** Applied every
  finding from the round-1 panel, ran a second 5-worker panel plus the Codex `terra` gate, and
  converged. `task verify` exit 0. Plan at `review`; nothing pushed.
  - **The adversary earned its keep a FOURTH time — but differently.** It found nothing blocking
    in the diff and instead surfaced two *pre-existing* defects in a file the diff merely touched:
    an unbounded description-layer ingestion path (`client.rs:1819`, no size pre-check, no stream
    cap, `fs::read` of the whole blob) and a lost-update RMW on the target index (`:531`, no
    conditional PUT). Both verified byte-identical at the base commit. This is exactly the class
    `quality-core.md` calls invisible to diff-scoped review: the file already existed, so nobody
    reviewing the *change* was prompted to question it. Ask the cross-model pass for that class
    explicitly — it is the one thing the Claude panel structurally cannot produce.
  - **"My verification was wrong" happened twice, both times in my own work.** I verified a retry
    *helper* red/green and reported the Block closed; a round-2 reviewer found the warm-primary
    path still emptied the suite green. And I claimed the addressing inversion closed the cascade
    Block "for every caller"; security showed push's blocker *list* was still mirrored. Both times
    the mistake was verifying the mechanism rather than the path that reaches it.
  - **A `#[error(transparent)]` variant forwards `source()` PAST the wrapped error.** A worker's
    `classify()` returned `None` expecting the chain walker to reach the cause; exits 79/80/84 all
    collapsed to 1. Its own test — "the failure kind is reachable by a chain walk" — passed
    throughout, because reachability and classification are different properties. When a test and
    a behaviour disagree, check whether the test asserts the property you actually care about.
  - **`task test:build` does not exist.** It silently no-op'd, I read the following `ls` as proof
    of a rebuild, and re-ran the acceptance suite against a six-minute-stale binary. The real
    command is `cargo build --release -p ocx --features ocx/__testing --locked` then `cp` to
    `test/bin/ocx`. A task runner's unknown target is not an error here.
  - **Two more silently-empty checks, same session as the three already logged above.** A
    tolerance-band grep died on a regex parse error and printed `0 matches`, which reads as a
    clean result; and `find -newermt '-90 minutes'` was rejected by `bfs` with the error on stderr
    and nothing on stdout, so "no Codex artifact was written" was an unfounded conclusion until I
    re-checked with `ls -t`. Both were caught only by deliberately falsifying the check. Make the
    canary explicit: prove the pattern can match before trusting that it did not.
  - **Never edit the tree while `task verify` runs.** I fixed a CLI message mid-gate; the release
    binary the acceptance suite would have used no longer matched HEAD. Killed the run, committed,
    re-ran clean. A gate result against a tree that moved under it is not evidence.
  - **`--theirs` on a test-file conflict silently drops coverage.** Taking one WP's side removed
    another's two assertions. Graft the dropped assertions back and anchor each with an
    asserted-once check rather than trusting the merge.
  - **Idle-worker failure reproduced again, and the file-first fix worked again.** The Codex gate
    went idle three times delivering nothing; the third pull replaced its deliverable with "write
    findings to `<path>`, append each as you confirm it, reply with just the path" and it
    delivered a full report immediately. Make the file the deliverable in the first brief, not the
    third.
- **2026-08-23 `/hex-execute high` on the ocx#272 review set (branch
  `fix/oci-cross-host-upload-auth-272`).** Rebased onto a `main` that had moved 9 commits, then
  applied the `/hex-review` actionable set across three parallel work packages.
  - **`worker-researcher` has no Write tool — THIRD run in a row I briefed it with a file
    deliverable.** It routed around the gap by pasting the whole report into its reply, which
    works but defeats the file-first rule that exists precisely because workers go idle holding
    their output. Stop writing "write your findings to `<path>`" for this role: either brief it
    to reply inline, or spawn `worker-explorer`/`general-purpose` when the deliverable must
    land on disk. The orchestrator persists its output by hand.
  - **The `Cargo.lock` inside `external/rust-oci-client` is gitignored.** A review finding read
    it as a committed second lockfile pinning `reqwest 0.13.2` against the workspace's 0.13.4
    and graded it High. It is a local artefact — but the real consequence survived the regrade:
    every mutation proof ever run *inside* the fork executed against a dependency graph that is
    not what ships. Any fork work package must `cargo update` and assert the resolved version
    before producing evidence. Check whether a lockfile is tracked before grading a lockfile
    finding.
  - **`rtk` rewrites `cargo test` output into its own summary line.** `cargo test | grep
    '^test result'` returns silently empty — a passing-looking gate that never ran. Same class
    as the greps already logged above; the tell was an empty section where a number belonged.
    Run the command unfiltered, or match `rtk`'s own `cargo test: N passed` line.
  - **A mutation that fails to red is a lead, not a weakness — and reading the dependency
    settled it.** A 307-shaped redirect test stayed green when the guard was removed. The cause
    was in `tower-http`'s `follow_redirect`: the body is *moved* into the inner service and
    `reqwest::Body::wrap_stream` is not cloneable, so a 307 is never followed at all. A 303
    zeroes the body before the take and IS followed, so only that shape discriminates. The
    worker root-caused it out of the vendored source rather than concluding the guard was fine.
  - **Ask the research axis "does refusing this break anyone?" before shipping a hard refusal.**
    A behaviour change (any 3xx on an upload `PUT`/`PATCH` is now fatal) looked like a
    compatibility risk worth deferring to review. One sonnet researcher retired it instead, and
    turned up the strongest evidence in the run: `distribution` computes the blob digest
    server-side as bytes stream past, so a registry *structurally cannot* delegate an upload via
    redirect; and oras-go shipped CVE-2026-50151 for this exact function shape. Prior art beat
    a review round.
  - **The cross-model gate earned its keep a FIFTH time, and this was its clearest win yet.** Seven
    Claude reviewers — including a security pass that enumerated all 24 sites where a
    registry-supplied URL reaches a request builder — produced two Blocks between them. Codex
    then found two more that every one of them had missed:
    - **A zero-padded port defeated the system lock.** The round had just fixed the *case* axis
      of the same comparison and nobody asked what else two spellings of one authority could do.
      `OCX_INSECURE_REGISTRIES=registry.corp:05000` misses a lock on `:5000` at every string
      compare, and `url::parse_port` accumulates `port*10+digit`, so the socket lands on 5000
      anyway. Lesson: when you normalise one axis of an identity comparison, enumerate the other
      axes in the same sitting — case, port spelling, default-port elision, trailing dot.
    - **The read-site audit marked the session-opening POST "clean" for the same reason the
      implementer did**: its `Location` is vetted afterwards. Both true, both missing that the
      *request itself* gets relocated before any `Location` exists. Two independent reviewers
      agreeing is not corroboration when they share the premise. Codex proved it pre-existing
      with a `git diff` against the fork base rather than asserting it.
  - **A fix round can staledate its own reviewers.** Two agents fixed the same seam from opposite
    sides in one round: the fork replaced `attempt.stop()` with `attempt.error(...)` while the ocx
    side was documenting `attempt.stop()`. The resulting comment described neither tree. When
    parallel work packages share a seam, re-read the other side before accepting a comment about
    it — and sequence the gitlink bump before, not after, the dependent write-up.
  - **"Not on either branch" does not mean "unlanded".** An auditor reported the hawkeye-7 work
    lost because its commit was on neither branch; `main` had done the same migration
    independently and the effect was live. The decisive test is whether the *effect* is present
    (one `git show` plus one gate line), never commit ancestry alone.
  - **The best worker output of the run refused the task as briefed.** Told to close a finding,
    wp1-fork instead proved the defended branch unreachable and fixed the *comment* that claimed
    otherwise; told to wire `ssrf_guard`, wp2-crates refused with the caller list that would break
    (56 acceptance files on loopback, every air-gapped registry) and the subsystem rule already
    documenting it as design. Brief for the outcome, and say that a reasoned refusal with evidence
    is an acceptable answer — otherwise the agent implements the wrong thing well.

- **Shell-env overhaul, waves 2-3 execution (2026-08-25, branch `feat/shell-env-overhaul`,
  tip `5089ccdf`, `task verify` exit 0 / 2285 acceptance).** WP-10, WP-12a, WP-13, WP-11
  merged. Both plan open questions closed by spike, not reasoning: nushell `hide-env
  --ignore-errors` DOES reach the caller from inside an `env_change.PWD` hook (full
  parity, WP-12b ungated; re-runnable harness `test/manual/nushell-hide-env-spike.sh`),
  and the C-047 dispatcher ceilings are measured per family with an
  `INLINED_LOGIC_FLOOR = 500` assertion so the constants cannot go vacuous by drift.
  - **One Docker registry serves every worktree.** All `.agents/worktrees/*` share compose
    project `test_default` on `localhost:5000`, and `test_patches.py` holds a
    registry-wide, non-UUID-scoped slot — so three concurrent `task verify` runs produced
    three different failures, none of them real. Per-WP gates must be `task rust:verify`;
    exactly one serialized `task verify` on the integration branch, after
    `docker compose down -v` and after pre-building the release binary so the suite run
    cannot be killed mid-module (a kill mid-`test_patches.py` poisons the slot).
  - **`${PIPESTATUS[0]}` expands EMPTY under zsh** (it is `$pipestatus`), so a piped gate
    yields no exit code at all while its output still scrolls past looking green. Never
    pipe `task verify`; redirect to a log and capture `$?` on the next line. Compounding
    trap: a background wrapper that *echoes* the exit code exits 0 itself, so the task
    notification says "completed (exit code 0)" for a red gate — read the logged
    `VERIFY_EXIT=`, never the notification.
  - **Four worker checks were vacuous, and all four were caught only by insisting on a
    red.** A shim-body denylist whose needle was a literal in the file it scanned; a
    `$PWD` grep mis-escaped so it matched identically in both states; a fake-binary
    fixture that emitted no carrier, so the empty-carrier term fired every prompt and the
    named term was never reached; a headline test whose precondition fired before its
    assertion. A worker reporting "red demonstrated" is a claim, not evidence — ask for
    the `grep -c` of the mutated token and the two exit codes.
  - **Rust privacy is module-scoped, so a unit proof-struct proves nothing.** C-028 was
    made compile-time by a `ConsentProof` the consent gate alone can mint — but the first
    attempt used a *unit* struct and the hoist it was meant to forbid still compiled. A
    private `()` field fixed it. The injection caught it; review had not.
  - **Merging a sibling's stale SHA costs a content conflict.** A worker amended after I
    merged; the amended tip then conflicted with my own merge of its predecessor.
    `--theirs` is only defensible because both sides were the same author's drafts, and
    only after proving the result byte-identical to the amended tip
    (`git diff --stat <amended> -- <files>` empty). Re-read a worker's tip immediately
    before merging.
  - **A pty driver named after the stdlib module it imports shadows it.** The nushell
    spike wrote its driver to `${workdir}/pty.py`, so `import pty` found itself,
    `pty.fork` did not exist, no output was produced — and the harness concluded
    "hide-env did not propagate", the opposite of the truth. A harness that can only
    report one outcome is the failure mode; gate on the mutation being present.
  - **The headline use case was broken on 4 of 5 shells and invisible.** The prompt
    guard had no `$PWD` term and the watch set is fixed at shell start, so `cd` alone
    never re-reconciled — nushell was unaffected, which is exactly why nothing caught it.
    `shell/hook.rs` was unowned by any work package. **Assign every file the feature's
    headline scenario traverses**, not only the files the contracts name.

- **`adversarial-review --background` is a no-op in this codex-companion.mjs version** (2026-08-30,
  issue-sweep plan gate). Only `handleTask` checks `options.background`, so the review ran in the
  foreground and was SIGTERM'd by the 2-minute Bash call timeout after ~15 tool calls, before
  emitting a verdict. **Use the Bash tool's own `run_in_background`, never the script's flag.**
  - The tell is a stale job file: `"status":"running"` with a dead pid and a log whose last entry
    is minutes old. That reads as *pending* and is actually *failed* — the same silent-negative
    class as an empty grep. Treat "running + dead pid" as FAIL, and check the pid, not the status
    field.
  - Costs nothing to survive: the adversary's deliverable must be an incrementally-appended FILE.
    A gate killed at 90% leaves a full report on disk instead of nothing. This is the third
    distinct failure mode for review-shaped workers here, alongside "idle without reporting" and
    "terminated on an API error before starting".

- **rustc exempts leading-underscore identifiers from `dead_code`, so an underscore-named probe
  red-proofs nothing** (2026-08-30, WP-7 fork deletion). A worker's first mutation probes were
  named `__wp7_*` and came back green even under `RUSTFLAGS="-D dead_code"` — the canary was
  structurally incapable of firing. Renaming them without the underscore produced the expected
  `function ... is never used` at both lib level and inside `#[cfg(test)] mod test`. Two
  compounding traps in the same check: `cargo build` never compiles `#[cfg(test)]` mods at all,
  and the `rtk` hook replaces compiler output with its own summary, hiding warnings entirely.
  **A zero-warning claim needs `cargo check --all-targets`, run unfiltered, with a probe whose
  name rustc will actually complain about.**
- **A submodule gitlink bump can cross a merge without carrying a foreign change — prove it by
  tree, not by log.** WP-7 branched off `origin/ocx/integration` (`609d3f7`), one merge past the
  pinned `21ded5e`. Commit ancestry says a change rode along; `git rev-parse <sha>^{tree}` on both
  says the trees are identical (`253279661d64c…`), so nothing did. Same lesson shape as
  "not on either branch does not mean unlanded": compare the *effect*, never the graph.

- **Prove the mutation changed the BINARY, not just the file** (2026-08-30, WP-9, issue sweep).
  Gate an acceptance mutation on the release binary's **sha256 changing**, not only on a
  file-level `grep -c`: the grep proves the edit landed on disk, which is *not* the same as
  proving the binary under test contains it.
  - **But do NOT gate on the rebuilt binary hashing back to the baseline** — `vergen-gix` stamps
    build metadata into `ocx`, so a rebuild is not byte-identical and that assertion is luck, not
    a check. It reported three correct proofs as BROKEN when run against a stale baseline. The
    sound gates are: **mutated ≠ baseline, restored ≠ mutated, source byte-identical, green run
    passes.** (WP-9 shipped the wrong form first and corrected it — carry the corrected form.)
  - **Restore on abort.** The same harness aborted mid-mutation and left the mutation on disk when
    a mutation broke the compile under `-D warnings`; only the *next* run's anchor gate
    (`anchor hits=0`) stopped it silently measuring a mutated tree. Write mutations that revert
    behaviour without breaking the build, and restore in a trap.
  Two sibling packages in the same run hit the weaker form: one measured the previous mutation's
  binary after `cargo fmt` silently staledated its needle, another had two mutations come back
  **build-broken rather than red** ("a build break is not a red").
- **Keep a control leg that passes UNDER the mutation.** WP-9's acceptance test carried a
  bare-path leg beside the `file://` leg; the bare leg stayed green while the mutated `file://`
  leg reddened, which is what proves the test discriminates *the spelling* rather than the whole
  rung. A red alone only shows something broke.
- **A guard that cannot red on this host is a platform guard, not a weak test.** WP-9 could not
  red the rooted rows of `anchored_at`: Unix `Path::join` already replaces the base for an
  absolute argument, so the `has_root()` branch is Windows-only. It mutated the branch
  *condition* instead and recorded which rows are load-bearing only on Windows. Correct reading
  of the "a mutation that fails to red means you have not found every guard" corollary.
- **The recurring defect shape of this run: a widening that lands at some doors and not others.**
  Three separate packages found a third or fourth reader of the thing they were fixing —
  `append_to_tags_file` (third unbounded `--tags-file` caller), `read_unverified_referrer`
  (second `.first()` site), `context.rs:1099` + `managed_config/publish.rs:316` (third and fourth
  readers of `OCX_SIGSTORE_TRUSTED_ROOT`). **Every one was found by the implementer, none by
  either review pass.** Brief work packages to enumerate every reader/caller of the seam they
  touch, and grant the scope extension when they do — a contract honoured at two of four doors
  is a worse contract than the one before it.
- **Scenario lists do not get regenerated when a contract is corrected.** S-023 kept specifying
  the probe-only-when-empty optimisation that C-094 had explicitly deleted; a tester working from
  it would have pinned the defect as the spec. Second instance in one plan. The only reader
  forced to reconcile a contract with its scenario is the implementer — so when a review corrects
  a contract, re-read its scenarios in the same edit.
- **Worker idle-notifications race the orchestrator's reply.** Two packages committed "awaiting
  your decision" while the grant was already in their inbox, costing a round trip each. When a
  worker parks on a decision, assume the next message it sends crossed yours and re-state the
  answer in one short paragraph rather than referring back to it.
- **2026-09-04/05 `/hex-architect high` — toolchain activation** (branch `goat`). Artifacts:
  `.claude/artifacts/adr_toolchain_activation.md` (Proposed), `system_design_toolchain_activation.md`
  (Draft), amended `adr_project_toolchain_links.md`, research `research_toolchain_activation_{competitive,shell_session,security}.md`.
  Panel: spec/quality/security (opus) + SOTA (sonnet) → 5 Block, 12 High, ~19 Warn/Suggest, all
  applied; spec re-validation raised 6 precision items, applied without a further pass (disclosed
  in handoff). Cross-model gate: Codex `sol`, plan-artifact scope.
  - **`hex.md › Preferences` names `adversary: codex:rescue`, which is a rescue delegate, not a
    reviewer.** The project's cross-model review skill is `codex-adversary` (`--scope plan-artifact`).
    Propose at the next `/hex-init`: `adversary: codex-adversary`.
  - **Agents addressed the orchestrator as `team-lead` and their full reports never arrived** —
    only the idle summary did. Pull with `SendMessage` asking for a resend to `main` in numbered
    parts; long reviews truncate at ~6k chars in the idle notification.
  - **The federation `Federation lead:` bullet was removed on owner instruction** (mirror-signing
    merged); the lead's plan file still said `landing` — the plan state, not the bullet, was stale.

- **Active plan: `.claude/state/plans/plan_toolchain_activation.md`** (hex-plan, tier high,
  2026-09-05). State `plan-approved`; `Next: /hex-execute` on that path. Pointer also written
  to `.claude/state/current_plan.md` (gitignored, per-worktree). 19 work packages, 6 waves,
  critical path WP-1 → WP-5 → WP-7 → WP-8 → WP-12a → WP-12d. Consumes the Accepted
  `adr_toolchain_activation.md` and `system_design_toolchain_activation.md`; the plan does not
  re-design and records nine divergences (D-V1…D-V9) with reasons.

- **The two structural gates over `.claude/state/plans/` are both vacuous there, and both look
  green.** `TestPlanStatusBlock` enforces only on **git-tracked** plans, and `.claude/state/` is
  gitignored (`.gitignore:39`) — so all three of its tests SKIP, not pass, on every plan in that
  directory. `task claude:lint:links` likewise never scans the directory (675 links checked, zero
  from the plan). A reviewer read the test's assertion and reported "PASS"; the test had not run.
  For any plan artifact, re-run the assertion directly against the file and show it red on a
  mutated copy — the field-removal and the past-line-30 mutations both red cleanly.

- **A same-family review panel found the two defects that would have shipped, and both were in
  the ORCHESTRATOR's own judgment calls, not the ADR's.** hex-plan high on toolchain activation:
  the spec reviewer found an ADR shipping break (`ocx env` emitting link paths) with a commit
  subject but no contract, no test and no file in any work package — `composer.rs` appeared in no
  Expected Files cell, so no package could have implemented it. The architect reviewer refuted the
  orchestrator's own loop-guard deferral with a concrete two-project scenario the guard could not
  see: the exclusion set names only *this* invocation's homes, so two projects each carrying a
  stale trampoline loop A → B → A forever. Both findings were in text the orchestrator wrote after
  the ADR, which is where to look first — the Accepted record had been reviewed four times.
- **Active plan (hex-plan tier `high`, 2026-09-05): `.claude/artifacts/plan_index_claim_command.md`**
  — `ocx package claim`, the `--transport api|git` forge write seam, forge-neutral `owners[]`.
  19 work packages / 7 waves, 75 contracts, 40 scenarios, 7 ADR deviations. `State: plan-approved`,
  shippable after wave 5. Reviews beside it: `review_plan_index_claim_{spec,quality,security,sota,adversary}.md`
  plus `_spec_r2` / `_spec_r3` (each carrying its own applied-fix disposition). Research:
  `research_plan_index_claim_{git_fixture,cli_patterns,gitlab_verification}.md`, `Expires: 2027-03-05`.
  Next: `/hex-execute`.
- **A ratified ADR's premise can be stale against HEAD — check the file it names before planning to
  it.** `adr_index_claim_command.md` put the capturing subprocess helper in
  `utility/child_process.rs`; the spawn primitives had since moved to a private
  `launch/child_process.rs` behind a structural firewall (`SPAWN_TOKENS` / `SPAWN_ALLOWED`, whose own
  module doc says the searches "are not proofs — privacy is what actually holds"). The plan records
  it as a deviation with an allowlist row rather than following the ADR off the cliff. Verify each
  ADR file anchor at plan time; ratified decisions stay ratified, ratified *premises* do not.
- **The defect class that survived three review rounds: a symbol or file the change must touch whose
  owner and whose dependents sit in different work packages.** It reappeared four times in one plan,
  never twice in the same shape — module-declaration hubs no package declared (`command.rs`,
  `api/data.rs`, `forge.rs`, `config.mts`); a widened constructor with one caller three waves
  downstream; a contract's ownership left behind when its implementation moved; a parity test owned
  one wave before the second half it asserts exists. **Same-wave file-set disjointness does not
  catch any of them.** Add a decomposition check that asks, per symbol whose signature changes and
  per file the change requires: *who owns it, and can every dependent still be finished by someone?*
- **The cross-model gate earns its cost on exactly that class, and its own fix is usually too
  heavy.** Codex found the stranded constructor (1 High after the panel had absorbed 8 Blocks / 18
  Highs) and proposed moving a hub file into a later wave plus a new edge. Opening `kind.rs` showed
  `client` is a factory over field-storing constructors, so a two-sentence contract amendment sufficed.
  Take the adversary's *premise*, re-derive the *remedy* from the source.
- **A widened check scope needs the sweep re-run, not just the wording changed.** "89 across six
  acceptance modules" became "repo-wide" without re-sweeping; the real total was 99 across fifteen
  files, four of them **user-facing remediation strings ocx prints at operators** telling them to run
  the deprecated form. Also state the check's *predicate*, not only its scope — a check whose scope is
  contracted and whose predicate is not gets written to whatever makes it green.
- **`~/.cache/claude-hex/` was wiped mid-session**, so a durable-scratch path chosen to dodge the
  hourly `/tmp` wipe still lost the adversary prompt between Write and `cat`. `.tmp/` inside the
  repo (gitignored, `.gitignore:126`) held. Prefer in-repo scratch for anything a background job
  reads back.

### Wave 7 (WP-18, WP-19) — lessons

- **A repo-wide structural check can poison itself.** C-062's `--package` sweep
  prints the offending command line in its failure message; that message lands in
  the verify log, which was inside its "repo-wide" scan scope. First true positive
  → red forever. Exclusion set now prunes `.tmp` (DX-92). Prove such a fix by
  *discrimination* — one byte-identical probe reds at the root, stays green inside
  the pruned tree — never by a bare green.
- **A probe that fails to red may be a bad probe.** The same check exempts prose by
  stripping backtick spans first, so a probe written as `` `ocx package announce
  --package …` `` is correctly ignored. Read the matcher before concluding the check
  is weak.
- **A package's own gate can be red at its merge base.** `task website:build` is
  WP-18's Implement gate and `task verify` does not run it, so three dead relative
  links from 2026-07-26 sat unnoticed. The package that owns the gate is the only
  one that can clear it — accept the out-of-set file and record it (DX-94).
- **"Documented" is half of a doc contract.** `cli-contract.md`'s EXIT-10 needs the
  public row *and* a machine-readable assertion. WP-18 landed the row; all three
  exit-86 acceptance rows asserted only the integer and stderr, with the JSON
  envelope already in hand and never read (DX-93). A gate package that only reports
  would have shipped it red — check both halves at the terminal gate.
- **The cross-model seat found what the panel missed in SIX consecutive batches of the crate split,
  and every time it landed on the INSTRUMENTS rather than the code.** B1 through B5 ran six to eight
  Claude seats apiece — spec, test-coverage, quality, security, performance, docs, architect, SOTA —
  and in each batch the one-shot cross-model pass returned at least one finding none of them reached:
  a `--check` that drops unresolved references and still prints a zero; a scan scope that walks the
  tree the refactor is emptying; a needle list that forbids nothing; an assertion whose expected value
  is also the fallback. **This is not a general-competence result — it is a blind-spot result.** The
  Claude panel reads the diff and asks whether the code is right; it inherits the harness's own frame
  and therefore trusts the harness. A reviewer that did not build the instruments does not inherit that
  trust, and the defect class it keeps finding is exactly the one the panel is structurally worst at:
  a check whose green state is indistinguishable from never having run. **Brief the cross-model seat at
  the instruments explicitly** — guards, ratchets, baselines, gates, allowlists — rather than at the
  diff, and it will out-earn a seventh Claude seat every time.
  Two corollaries the same six batches settled: **a cross-model finding is evidence, not a verdict** —
  B5-28 was reported as a vacuous test and was downgraded after deleting the registration reddened the
  test on a *different* assertion, so verify by property before recording; and **never relay its
  diagnosis unopened**, since its stated mechanism has been wrong while its conclusion was right.
- **Rebase, don't squash, to land a wave on a moved tip.** `git merge --squash`
  re-bases against the branch base and three-way-merges both sides. `git rebase
  --onto <new-tip> <old-base> <branch>` then `merge --ff-only` preserved all three
  wave-6 subjects, which are the changelog entries.

### Cross-model substitute: `copilot` can die producing zero bytes

While Codex is quota-exhausted, `copilot` substitutes. It is argv-bound at 128 KiB, but it can die
**well below that** producing zero bytes on stdout *and* zero on stderr — no banner, no non-zero
message, indistinguishable from a model with nothing to say. Observed dying at 69 KB and succeeding
at 39 KB in the same batch.

**Count invocations against responses.** An uncounted dead seat reports `absent` as `ran`, which is a
finding *against* the report rather than in it. Go per-file and keep each call under ~40 KB.

Strip `CLAUDE.md`, `.claude/`, `AGENTS.md` and `.mcp.json` from the extract, and confirm with
`copilot instruction list` printing `No instruction sources found.` — otherwise the second harness
inherits the first harness's frame, which is the entire reason the seat exists.

**patch-system-v2 ADR (2026-12-04).** `.claude/artifacts/adr_patch_config_v2.md` (xhigh, Proposed) records
the second generation of managed config and patches; research lanes are
`.claude/artifacts/research_patch_system_v2_*.md`. The cross-model seat ran as `nox-review --harness codex`
in `plan-artifact` scope: nox neutralizes a target under `.claude/`, so the ADR was staged in a throwaway
git repo and nox was run from inside it (retro entry filed). Research axis worth a `/hex-init` hint:
"0.6.x release-tag archaeology" (`git show <tag>:<path>` per released tag) — it decided the compatibility
design twice.
