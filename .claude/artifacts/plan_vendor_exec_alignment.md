# Plan: Vendored launchers follow `ocx exec`, and the manifest follows the report vocabulary

## Status

- **Plan:** plan_vendor_exec_alignment
- **State:** executing
- **Tier:** high
- **Tier-grammar:** 5
- **Updated:** 2026-12-02
- **Active phase:** 9 — fourth cycle (owner grant 2026-12-02): RV3-D merged (09aad01a, fix e12208fe), RV3-G merged (7c858545, fix df58825e); no integration gate or review call run in this cycle
- **Step:** awaiting /hex-finalize
- **Feature branch:** ocx `hex/bazel-rbe-rules-ocx` (pipelines on `hex/bazel-rbe-rules-ocx--<pipeline>`, worktrees under `.agents/worktrees/`); rules_ocx one branch `hex/bazel-rbe-rules-ocx`, worktree `/home/mherwig/dev/ocx-sh/rules_ocx/.agents/worktrees/hex-bazel-rbe-rules-ocx` shared by the rules_ocx pipelines of a wave
- **Last update:** 2026-12-02 (after df58825e: fourth cycle, RV3-D and RV3-G over 6563b5bf..df58825e)
- **Next:** /hex-finalize
- **Reviewed:** c27449a66cd687db598d9732c608ab7a3a689c63

---

## Overview

Implements the rulings of `.agents/discussions/vendor-exec-alignment.md` ("the source") for goal
`.agents/goals/vendor-exec-alignment.md` ("the goal"). The source's table "Agreed by the owner" is not re-decided here. Its
positions marked "Claude", its nine `[NEEDS CLARIFICATION]` markers (ten questions: the second marker asks two) and its "Not
checked" list are this plan's docket, each closed in § Docket by a recorded decision or a named step.

**Relation to the earlier plan.** `.claude/artifacts/plan_vendor_rules_ocx.md` (State `landing`) built `ocx vendor`, the unified
launcher and rules_ocx package locking on the same branch and the same two pull requests. This is a **new plan file that points at
it**, not a third run inside it, for three reasons: that file is 2,090 lines with two runs, one Status block and a red-proof log
already folded; this work has its own goal file, source and definition of done; and a third run would make its Status block
describe two goals at once. The earlier plan's Status block now names this plan as the owner of the landing. Its decisions on the
rules_ocx worktree (DP-43: one branch, one shared worktree, file-disjoint pipelines per wave, no worker git write, the
meta-orchestrator commits and pushes), on dev builds (§ How rules_ocx reaches the `ocx` of this branch) and on the launcher binary
round (§ Run 2 — the launcher binary round, DP-34, DP-40) carry over unchanged and are cited, not restated.

**Two repositories.** `.` = ocx (federation lead; this plan and its Status block live here only). `rules_ocx` = federation key
`rules_ocx` in `.agents/memory/hex.md › Pointers`, worked in the worktree above (head `a9c6ffe`).

**Classification.** Feature (`workflow-feature.md`), with one leading refactor (the crate rename). Scope medium in effort and wide in
files; reversibility two-way: nothing of `ocx vendor`, the launch record or the manifest is released, so every shape here changes
with no compatibility cost (goal § Emphasis). The two released surfaces it touches, `ocx inspect` and `ocx env` reports, change
additively. Run config: tier `high` (classifier; floor `high` from the caller), architect inline (the source is ratified), research
skipped (the source holds the 2026-12-01 research and two Bazel measurements), adversary off (no new one-way door). Discover ran one
architecture-explorer and four explorers, one of them on rules_ocx. Review: `reviewer:spec` on the decomposition, plus
`reviewer:security` (`hex.md › Preferences`: the plan edits `crates/ocx_store/**` and `crates/ocx_config/**`).

## Rules of the run (goal § Rules, verbatim; copied into every worker brief)

- These are the owner's standing rules for this work, carried from the discussion and from the 2026-11-26 goal file. Each one restricts; none permits an act.
- `manifest.json` is the only interface between `ocx vendor` and rules_ocx. rules_ocx runs no `ocx` command other than the two vendor commands.
- Owner: "do not re-implement any env/package content or other construction methods". The composer decides which packages and variables apply and in which order; the launcher never decides that again.
- Owner: "vendor != bazel". Nothing that only Bazel needs enters the manifest or the launch record.
- Launcher files are built complete in a staging directory and published with one rename or one link switch. Owner: "we solve this with atomic operations", "not yield intermediate broken state by design".
- Nothing writes into a launcher directory that an older `ocx` published. Owner: "we need to be very sure to not break existing windows installations".
- Every launcher blob stays at or under 640 KiB. A size measurement comes before any new dependency or module in the launcher or in `crates/ocx_launch`.
- A lock holds one platform manifest digest per platform and never the digest of an image index. Owner: "we cannot lock an index but only manifests".
- Credential and state removal does not change in this series.
- Never edit `CHANGELOG.md`. Never write a rollout or user count anywhere. `.serena/project.yml` stays out of every commit.
- Every Bazel call uses `--ignore_all_rc_files` and an output root in scratch. Every `ocx`, `task` and `grim` call uses a scratch `OCX_HOME` and a scratch `HOME`, or is reported as not run.

## Worker rules (bind every step)

- **Scratch.** `$SCRATCH` = `/tmp/claude-1000/-home-mherwig--herdr-worktrees-ocx-uno/884fced7-d8ab-48af-8366-591f3a7bc90b/scratchpad/vea/`,
  one subdirectory per pipeline. No other temp location.
- **Rust.** `CARGO_TARGET_DIR=$SCRATCH/target`; `cargo check -p <crate> --all-targets --locked`, `cargo test -p <crate>`, `cargo fmt`.
  `cargo test -p ocx_test_support --test workspace_structure` after any crate-map or manifest change. Two Hats: CW3.1 is a refactor
  and changes no test.
- **Bazel.** `ocx exec bazel -- --ignore_all_rc_files --output_user_root=$SCRATCH/bazel <cmd>` and nothing else; never a bare `task`
  target that reaches Bazel. A local red caused by the missing rc file is not a finding.
- **ocx / task / grim.** `OCX_HOME=$SCRATCH/<p>/home HOME=$SCRATCH/<p>/user OCX_NO_CONFIG=1`, or the call is reported as not run.
- **Acceptance.** `cd test && uv run pytest tests/<module>.py -v` against an `ocx` built from the worktree (`cargo build -p ocx --locked`,
  placed where `test/conftest.py` resolves it). No `task test`, no full `task verify`. Cases that start a vendored launcher are green
  only after act B; before B use DP-40 of the earlier plan (swap the host blob in the worktree, never stage it).
- **Docker.** Only compose projects the step names `vea-<pipeline>`, removed by the same step (`docker compose -p <name> down -v`).
- **Size watch.** A step that adds code to `crates/ocx_shim` or `crates/ocx_launch` ends with the measurement of § Launcher size
  protocol and records it in its evidence file. A projected blob above 655,360 bytes stops the step.
- **Commits.** Workers commit only in their own ocx pipeline worktree: `git add <explicit paths>`, `git commit --no-verify`,
  Conventional Commits, `chore:` for `.claude/**` and `.agents/**`, `refactor:` for CW3.1, no `Co-Authored-By`. Never
  `.serena/project.yml`, never `CHANGELOG.md`, no user or rollout count. In rules_ocx: **no git write at all**; report changed paths.
- **Boundary.** A step that needs a file outside its pipeline's Expected files stops and reports.
- **Evidence.** Each pipeline writes `.claude/artifacts/evidence/vendor_exec_alignment/<pipeline>.md` (rules_ocx pipelines: the
  orchestrator writes it from the final report).

## Launcher size protocol

The recipe is `task rust:shim:build TARGET=<triple>` (cargo-zigbuild, profile `shim`), run with scratch `HOME`/`OCX_HOME` and
`CARGO_TARGET_DIR=$SCRATCH/target`, for `x86_64-pc-windows-gnullvm` (largest today, 546,816 bytes) and `x86_64-unknown-linux-musl`.
Record bytes per target against the committed blob and the budget `SHIM_SIZE_BUDGET = 655,360` (`crates/ocx_store/src/shim.rs:19`).
If the toolchain cannot be installed under scratch, record "not run, reason" and the CI run of act A2 is the measurement; no step
claims a size it did not see. The six-target proof is `build-windows-shims.yml › build` on the pushed head (goal criterion 1).

## Decisions recorded by this plan (DE-n)

| ID | Decision | Reason |
|---|---|---|
| DE-1 | New plan file; `plan_vendor_rules_ocx.md` keeps its history and points here for landing. | § Overview |
| DE-2 | The launch record's `env` rows come from the **composer's vendor lane**, in composition order, grouped by package in the order of the record's `packages` table. They are not copied from the inspect surface. | Explorer: surface order ≠ composer order (synthetic entry-point rows, cross-root dedup by `seen`, reserved `OCX_*` keys dropped by the composer, per-root surfaces). The composer is the one decider (owner's rule). Rows of one package are contiguous per root by construction (`compose_gated`, `composer.rs:204`, `:259`; vendor has no patches). |
| DE-3 | The decoder refuses a `direct` record whose `env` rows are not grouped in `packages` order, or whose rows or entry points name a package absent from `packages`. | Guards DE-2's invariant at the reader; cheap. |
| DE-4 | The vendor lane keeps the author's `${installPath}`, `${self.installPath}` and `${deps.NAME.installPath}` (with modifiers and `$${`) in each row's `value`, and expands `${self.env.KEY}` when the directory is written; a literal `${` inside the substituted text is re-escaped to `$${`, so the launcher never evaluates it a second time. | Source: agreed direction; `${self.env.KEY}` may name a private variable absent from the record (grammar D8). |
| DE-5 | The launcher renders keys with **one shared render function** in `ocx_launch` that `ocx_package`'s `TemplateResolver` also calls: the substituted path is native; `:posix` flips only the substituted path; the author's literal text is never flipped. The launcher's whole-value flip of `path` values (`apply_record`, `crates/ocx_shim/src/direct.rs:833`) goes. | Explorer: the home pushes the literal rest verbatim (`template.rs:139`, `:219`); a `${installPath}:posix` value is wrongly flipped today. One implementation, one behaviour. |
| DE-6 | One lookup: the bodies of `Env::resolve_command_in`, the lookup half of `resolve_command_excluding`, `resolve_command_windows` and `pathext_extensions` move into `ocx_launch::lookup` as free functions over explicit inputs (PATH, PATHEXT, cwd, excluded directories), built on `which`. The trampoline predicate (`is_ocx_trampoline`/`record_signal`, `env.rs:501-507`: a candidate with a sibling `NAME.launch` record) moves too and is applied by every caller with today's outcome (65 `command_trampoline_refused` in `ocx`, 65 in the launcher). `ocx_config::Env` keeps its signatures and delegates; logging, `package_path` handling of `resolve_test_command` and `CommandResolutionError` stay in `ocx_config`. Relative `PATH` entries and `~` keep `ocx exec`'s behaviour (resolved by `which`), pinned by table rows and stated in the DOC-1 rule. | Owner: one lookup on `which` in the slim crate. Keeps `ocx_launch` free of `ocx_*` edges. Security review B1: without the gate a vendored launcher can loop through another launcher on `PATH`. |
| DE-7 | `l/NAME` looks its command up on the applied `PATH`, excluding the launcher's own directory (`<root>/l`) — the replay of `resolve_command_excluding`. `p/<HEX16>/e/NAME` looks up on the applied `PATH` with no exclusion — the replay of `resolve_test_command`, whose package-first order is what the applied `PATH` already holds; the home's fallback warning is not printed by the launcher. Both apply the trampoline predicate of DE-6, and refuse with 78 an answer whose file identity equals the running launcher image. | Source "Claude" position, kept; the launcher has no logging channel and the order is identical. The identity check ends the loop of an entry point whose command is its own name (security review B1). |
| DE-8 | A command not found exits **65**, one stderr line naming the command (`ocx exec`'s `command_not_found`). The launcher's own refusals stay 78. | Docket marker 8 recommendation. |
| DE-9 | Vendor drops `ensure_binary_targets_exist` and `resolve_program`, and prints no warning for a `binaries` claim the content lacks. | Docket marker 8; checked: `ocx package create` accepts a declared name absent from disk (`bin_scan.rs:259`), and `ocx exec` reports 65 at start, which the launcher now does too. `mark_declared_binaries_executable` stays. Security review S1 (a stderr note at vendor time) is deferred to the owner: DE-9 rests on a "Claude" position. |
| DE-10 | No clean mode; the launcher applies rows on top of the caller's environment. | Docket marker 6. |
| DE-11 | `find_on_path` (`crates/ocx_shim/src/core.rs:314`) stays as it is. | Docket marker 7: it is the home kinds' `ocx` lookup, a different function; changing it touches every home installation. |
| DE-12 | `ocx_launch` takes `which` and the scanner core; no second crate. `ocx_launch` gains an optional `schema` feature (schemars derive) that only `ocx_package` enables; the launcher build (`-p ocx_shim`) never enables it. | Docket marker 9; feature unification does not reach the blob build, which builds `ocx_shim` alone. |
| DE-13 | The scanner core (closed key set, `$${` escape, token shapes as `&str`) and `render` move to `ocx_launch::template`; `TemplateError`, `UnknownTokenHint`, `DependencyName` validation and `strsim` hints stay in `ocx_package`, which wraps the core. Existing `ocx_package` template tests pass unchanged. | Architecture explorer: the scanner imports four `ocx_package` types; only the pure part moves. |
| DE-14 | Record `schema_version` stays **1**; manifest `schema_version` goes back to **1**: the ledger `[[break]]` for `vendor-manifest` (`crates/ocx_schema/contract/ledger.toml:338-343`) is deleted and `crates/ocx_schema/src/lib.rs:190`, `:204` move to v1. | Docket marker 5. Goal criterion 2 names "its ledger entry": the evidence is the deletion diff of that entry plus the v1 golden, because a document the baseline does not hold needs no entry at version 1 (`subsystem-interface-contract.md`). No release ever wrote either; the baseline holds no `vendor-manifest`, so the gate reads the document as additions. The record's generation key still changes, because the blob bytes change. |
| DE-15 | The record's `platform` is the OCI object, the exact serialization of `ocx_oci::Platform` for the run's selected platform (never a package's `any`). `ocx_launch` holds it as an opaque JSON object checked to carry `architecture` and `os` strings; the launcher never interprets it. | Owner: record names `platform`; one word, one shape. Closes the one case `vendor_id` covered. |
| DE-16 | `vendor_id` goes from record and manifest. The search for the set stays. Stage 0 of `locate_with` (`direct.rs:314-328`, `:727`) accepts a candidate root only when every `packages[].content_dir` of the record is a directory under it; otherwise it falls through to stage 1. | Explorer confirmed the `/l` false hit by code; this is the minimal fix that needs no new field. The second derived defect (an action that runs a launcher at its path inside the external repository) is reached by no rules_ocx rule today; recorded, not fixed. |
| DE-17 | Shared wire types: the report row types move to a new module `ocx_package::report` with names and `schema_name` unchanged (reports golden byte-identical after the move); the builders stay in `ocx_package_manager`, `Printable` impls and tree rendering stay in `ocx_cli` (`Printable` is `ocx_cli`'s trait, `api.rs:60`). The closure-surface env row (`EnvVarAttribution`) and the `{name, package}` row of `binaries`/`entrypoints` are defined once in `ocx_launch` (feature `schema`) and re-exported by `ocx_package::report`; the record uses the same types. | Goal § Emphasis "one Rust type and one schema definition". `ocx_package` is the only crate below `ocx_cli` that can hold the manifest and the report together (`VendorManifest` lives there; `crate_map.toml:36`). |
| DE-18 | The record's package table rows are `{identifier, content_dir, entrypoints_dir?, dependencies}`; `dependencies` rows are `{identifier, visibility, name}`, the report's `ClosureEdgeOut` shape. In `ocx_launch` the edge is a struct of three strings; a contract test asserts its serialization equals `ClosureEdgeOut`'s for every visibility. | `Visibility` is an `ocx_package` type with logic, which `ocx_launch` cannot link; the launcher reads only `name` and `identifier`. Same word, same shape, held by a test. |
| DE-19 | `ocx env` and inspect top-level `env` rows gain optional `package` (absent for project `[env]` and `--env` rows). Closure-surface rows gain `value` (the author's text, `var.value()`). Both additive. | Docket marker 3; owner "should be the same for inspect". |
| DE-20 | Vendored launchers do **not** apply the project's `[env]` / group `env` entries; the manifest still reports them in the inspect report's top-level `env`, as `ocx inspect` does, and the vendor guide states the difference. A follow-up issue asks the owner whether to change it (hand-back I3). | Checked: vendor never applied them (`resolve.rs:202`, `vendor.rs:833`); a `path` value there is joined to the vendoring host's project root (`crates/ocx_project/src/env.rs:130-147`), which a moved directory does not have. Not a refusal, so outside the "refuses nothing" requirement, but a known difference from `ocx exec`. |
| DE-21 | Vendor calls `reconcile_list_separators` (`crates/ocx_package/src/metadata/env/apply.rs:86`) on the vendor-lane rows before it writes records, as `ocx exec` does. | Bug found by discovery: vendor never reconciles, so a `list` row can carry `separator: None` where `ocx exec` settles one. |
| DE-22 | Closed top level: the output directory holds exactly `manifest.json`, `l`, `p`; `RESERVED_SEGMENTS` (`vendor_layout.rs:67`) and its refusal go. Refusals that stay: a name ending `.launch`, a 16-hex package-key clash, the list separator in a directory path, the Windows file-name rules, a non-empty output. | Docket marker 4; rules_ocx moves reserved names aside itself (`set_repo.bzl:126-147`). |
| DE-23 | The `vendor` object is named `vendor`. Fields: `link_mode {symlink, hardlink}` (values `keep`/`copy`/`skip`), `packages[] {identifier, package_dir, content_dir, entrypoints_dir?, symlinks[], hardlinks[]}`, `launchers[] {name, launcher_path, record_path}`. A symlink row is `{path, target}` (target = the link text). A hard-link row is `{paths: [..]}`, every name of one file, sorted, two or more. | Docket marker 2. Names checked: object `vendor` (vs `layout`, which excludes link modes; `tree`, the removed field; `output`, which `VendorReport` uses for the directory). Hard-link row: `target` would mean "link text" for symlinks and "another name" for hard links, two meanings for one word; a group has no privileged member. |
| DE-24 | Link modes: `--link-mode keep|copy|skip` (default `keep`), `--symlink-mode` and `--hardlink-mode` override it per kind. Every symlink, in every mode, must resolve physically, hop by hop, inside its own package's content directory; one that dangles or escapes (to `l/`, `manifest.json`, another package or outside) is refused, 65 `vendor_path_unrepresentable`. Symlink `keep` writes links; `copy` writes what the link resolves to, through `copy_private`, a directory link copied recursively with a visited set that refuses a cycle and an entry and byte ceiling equal to the package content's own size; `skip` writes no link. Hard-link `keep` copies the first name of a group into staging and hard-links the other names to that staged copy, so no output file shares an inode with the store (`layers/`, `packages/`); `copy` writes each name as its own file; `skip` writes the first name of each group only. Both lists are written in every mode. `--manifest-only` with any link flag is a usage error (64). `--omit-links` is removed with no alias. | Requirements; no shim for an unreleased flag. Explicit conflict over silent ignore. Containment and store integrity: security review B2, B3, W5. |
| DE-25 | Hard-link groups are detected by file identity inside one package's content (Unix `(dev, ino)`; Windows the file index). The VA step picks the Windows primitive from what `Cargo.lock` already holds (`windows-sys` or `same-file`) and adds no dependency without the deps skill. | Explorer: assembly copies every name with `copy_private` and keeps no identity (`assemble.rs:581-596`, `hardlink.rs:40`); the layer tar's hard-link entries become real hard links in `layers/`, so identity is the signal. |
| DE-26 | Under `--manifest-only` the manifest is the inspect report plus `schema_version`; the `vendor` object is absent. Presence of `vendor` replaces `content`. | Source "Claude" position; nothing is on disk. |
| DE-27 | `ocx vendor -p <platform>` for a platform without a build exits 78 before any download and names the requested platform, on both the project path (`NoHostLeaf`, `ocx_project/src/error.rs:222-232`) and the package path (traced and aligned by VT). It does not list the platforms that have a build: that needs the index read DE-28 removes. | Docket "what `ocx vendor -p` prints"; rules_ocx shows this text. |
| DE-28 | `available_platforms`, `index_platforms` (one index read per root in `ocx package vendor`), `index_lookups`, `ocx_index::LookupRecorder`, its `context.rs` set-up and `PackageManager::index_lookups` go. | Agreed; recorder has no other reader. |
| DE-29 | The slug `vendor_value_unrepresentable` is retired in this series if, after VT, no raise site remains (sites today: `vendor.rs:782`, `:871`, `:1206`, `:1301`); VT decides by grep and IN regenerates the error registry. `vendor_path_unrepresentable` stays. | Unreleased slug; IC-22 keeps ≥ 3 slugs on 65 anyway. |
| DE-30 | The crate rename lands first, alone, as `refactor:` (CW3.1), with every live reference: Cargo manifests, BUILD files, `crates/TEST_TARGET_MAP.toml`, `test/scoped_rows.toml`, `scripts/crate_map.toml`, `crates/ocx_test_support/tests/workspace_structure.rs` (incl. `ADR_MAP`), `scripts/shim_inputs.py` (`LAUNCHER_CRATES`) and its tests, `.github/workflows/build-windows-shims.yml` (paths and recency pathspec), `taskfiles/rust.taskfile.yml`, READMEs, `AGENTS.md`, `.claude/rules/arch-principles.md`, `.claude/rules/subsystem-ci.md`, comments. Decision records, plans, discussions and `.claude/artifacts/evidence/**` are history and keep the old name; DOC amends the two ADRs. | Two Hats; a 90-file mechanical change kept apart so later pipelines stay file-disjoint. The rename alone leaves `shim_inputs.sha256` unchanged (registry closure only); adding `which` changes it (act B rewrites it). |
| DE-31 | ocx-mirror: no deferral. Its manifest and sources name none of `ocx_env_apply`, `LookupRecorder`, `index_lookups`, `ocx_package::vendor`, the scanner or the `Env` lookup (grep at mirror `0cb959a`, 2026-12-01); its `Cargo.lock` holds no `ocx_env_apply`. `task satellite:verify` adds a git worktree in ocx-mirror, which no grant covers: hand-back M1. | Brief: record a deferral only if the rename breaks the mirror. |
| DE-32 | Windows proof on the pull request: `ocx_launch` lookup and render tests and `ocx_shim`'s `tests/batch_spawn.rs` under `basic-repo.yml › unit-native (windows-latest)`, and the six `launcher-blobs.yml` legs. The full Windows acceptance suite (the batch-file parity case) runs only in `deep-repo.yml`, whose dispatch this run does not make (hand-back W1). | `basic-repo.yml` runs Linux acceptance and Windows/macOS smoke only (`:211-216`, `:527-529`); `hex.md › Preferences` and the brief: no deep dispatch. |
| DE-33 | Records carry no `@VENDOR_DIR@`; `VENDOR_DIR_TOKEN`, `DIR_TOKEN`, `RecordError::TokenOutsideDirect`, the `PathLane::Vendor` token root and the refusal of the token text in values and arguments go. | Agreed. |
| DE-35 | `unset_keys` and `unforwarded_keys` stay byte-identical (`launcher/direct.rs:78`, `exec_env.rs:258`); VT-2 adds a unit test that every written record (`l/` and `e/`) has `unset == unset_keys()`, and TS-4 a case where a credential-class variable the caller sets is absent in the vendored child. | Goal rule "credential and state removal does not change"; security review W6. |
| DE-34 | No launcher input (`crates/ocx_shim/**`, `crates/ocx_launch/**`, the launcher closure in `Cargo.lock`) is edited after act B. A later fix there costs a second B round, named as such. | Carried from DP-34. |
| DE-36 | One kind type: `ocx_launch::ApplyKind` carries the published `ModifierKind` schema (name and doc text) and `ocx_package` re-exports it as `ModifierKind`; its `Display`/`FromStr` move with it, and the `From` into `ocx_config`'s `ValueKind` becomes the free function `value_kind` (both types foreign to `ocx_package`). | Run 1, CW3.3a: DE-17's shared env row needs one `kind` type in a crate with no `ocx_*` edge; two types with one schema name would give the reports golden a second `$def`. |
| DE-37 | The shared rows keep the report's optionality: `EnvVarAttribution.package` and `NameAttribution.package` are `Option`, `EnvVarAttribution.value` is `Option` and `#[schemars(skip)]` until CR publishes it (C-008). The record's `validate` refuses an absent `package` or `value`. `deny_unknown_fields` guards the record; a schema transform keeps the published object open, so the reports golden stays byte-identical. | Run 1, CW3.3a: one type for report and record (DE-17) without a wire change outside CR. |
| DE-39 | `TemplateResolver::resolve_keeping_path_keys` expands `${self.env.KEY}` from a self-env scope whose entries the same keep mode produced, and inserts them unchanged: their path keys stay keys and their literal `${` is already `$${`. The vendor lane (CR-1) builds that scope from keep-mode values, never from home-lane values. | Run 2, TP-2: DE-4's re-escape holds by construction; a home-lane scope would bake host paths into the record and a re-escape of a kept value would turn `${installPath}` into a literal. |
| DE-40 | `validate` refuses a `direct` record whose `packages` holds one `identifier` twice (writer 65, launcher 78). | Run 2, LR-1 question: with a duplicate, a row's package and a `${deps.NAME}` target are ambiguous and the reader would pick the first silently; the composer never emits a duplicate, so the refusal costs nothing. LR-2 adds it. |
| DE-41 | In the launcher, the lookup for an `l/NAME` record also refuses (65, as a trampoline) a candidate whose sibling record is of kind `direct`; an `e/` record's lookup and every `ocx` caller keep DE-6's predicate (kind `toolchain` only). `ocx_launch::lookup` exposes the sibling record's kind once; `is_trampoline` and the launcher both read it. | Run 2, LR-3 question (security B1): `is_trampoline` matches `toolchain` only, so two vendored `l/` directories on one `PATH` bounce `l/NAME` → other set's `l/NAME` → back, each excluding only its own `l/`. An `l/NAME` command is its own name, so a `direct` candidate is exactly that other set's launcher; refusing it ends every chain at the first `l/` hop. `ocx exec` and `e/` lookups keep parity (an entry point may name a tool another vendored set provides, S-004). Residual, recorded not fixed: an `e/`→`e/` cycle across two sets whose `e/` directories are both on the caller's `PATH`. |
| DE-42 | The inspect-report builders move from `ocx_cli` into `ocx_package_manager` (a new `report` module): `package_inspect` and its helpers (`crates/ocx_cli/src/api/data/package_inspect.rs`), `binary_attributions` (`api/data/env.rs`) and `env_entries` (`conventions.rs`); `ocx_cli` calls them and keeps `Printable` and rendering. `VendorRequest` gains the project `[env]`/group and `--env` entries so the manifest's top-level `env` equals `ocx inspect`'s (DE-20). Landed as its own `refactor:` commit before the manifest. | Run 2, VT-1 boundary stop: DE-17 says the builders sit in `ocx_package_manager`, but CW3.3b and CR left them in `ocx_cli`, which the vendor task cannot call; C-010.3 needs one builder for both. Splitting the task around the CLI (the alternative) would change C-012's API and leave two report paths. |
| DE-43 | `vendor.launchers` lists the launchers written. A target platform with no launcher blob (one outside the six embedded targets) writes none, so the array is empty and the names stay readable in the report's `closure.surface.interface`; C-010.2 holds for every platform that has a blob. | Run 2, VT-1 question: `launcher_path` is a required field, and today's vendor writes no launcher there rather than refusing; refusing would break vendoring content for such a platform, which works today. |
| DE-44 | `ocx vendor` gets no `--env` flag; `VendorRequest.env` carries the project `[env]` and group rows only, so the manifest's top-level `env` equals `ocx inspect`'s for the same selection without `--env`. | Run 2, VT-1 question: a flag is a CLI and `cli.json` change C-011 does not list, and DE-20 already makes these rows reported, not applied. |
| DE-45 | Bazel's `//crates/ocx_launch` builds with `crate_features = ["schema"]` (library, test and doc test). | CI on 3cd756b9: Cargo unifies `schema` on for the workspace, Bazel compiled the derive out and `ocx_package` failed (`ApplyKind: JsonSchema` unsatisfied). Every crate above `ocx_package` shares these types, so one crate with the feature is what Cargo builds; the 640 KiB budget binds the committed blobs, which are cargo `-p ocx_shim` builds and never enable it. A second library target would also need its own doc test and target-map row. |
| DE-46 | Amends C-006.3: `command` and `args` render against the declaring package, the `packages` row whose `entrypoints_dir` is the directory of `self` (`DirectRecord::declaring_package`, used by `validate` and the launcher), never `packages[0]`. An `l/NAME` record has none, so any key in its `command` or `args` is refused. LR-5 implements it; VT-2's stopgap refusal goes once it is merged. | Run 2, VT-2 question: the composer lists dependencies before the package and DE-3 keeps `env` grouped in that order, so `packages[0]` of an entry-point record is a dependency and `${installPath}` in an entry-point argument would render the wrong directory. Position cannot carry the role; the launcher's own location can. |
| DE-47 | Refines DE-41: an `l/NAME` lookup accepts a `direct` sibling whose directory is `<root>/<entrypoints_dir>` of a package in the same record; another set's `l/` or `e/` launcher is still refused (65). | Run 2, VT-2 question: an entry-point name also gets `l/NAME`, whose composed `PATH` holds the set's own `e/` directory, so DE-41 as written made `l/<entry-point name>` unstartable. `e/NAME`'s own lookup excludes nothing and the running-image check (78) stops a command that names itself, so no loop opens. |
| DE-48 | An `e/` record composes on the declaring package's private surface (its self view), as `ocx launcher exec` composes an entry point; an `l/` record composes the selection's interface surface. | Run 2, VT-2 question: the plan named no surface for `e/` records; parity with the home entry point decides. |
| DE-49 | A dependency that a `${deps.NAME.installPath}` key names but the composition did not admit is listed in the record's `packages` after the composed packages, with no `env` rows. | Run 2, VT-2 choice, accepted: without the row a value `ocx exec` resolves would be refused, and a row with no `env` rows leaves DE-3's grouping intact. |
| DE-50 | Narrows DE-27 and S-010 to the project path (`ocx vendor`, 78 naming the platform). `ocx package vendor` for a platform without a build exits 79 before any download, as `ocx package install` and `pull` do. | Run 2, VT-3 trace: the package path selects through `tasks/common.rs` `select_platform`, shared with install and pull, and `SelectResult::NotFound` answers a missing tag and a missing platform alike. 78 there would move install's and pull's exit code and need a new slug; a vendor-only check would bring back the index read DE-28 removed. |
| DE-51 | Narrows S-004's exit for a host program the composed `PATH` cannot start: the launcher exits 65 (DE-8); `ocx exec` keeps its OS-lookup fallback and exits 1 (S-014: `ocx exec` unchanged). The parity tests assert each. | Run 2, IN-2: S-004 said "65, as `ocx exec`", which `ocx exec` never did; S-014 forbids changing it in this series. |
| DE-52 | Finding, not fixed: `resolution.chain[0].size` (the image index size) is absent from a cold-home resolve and present from a warm one, in `ocx package inspect` and the vendor manifest alike; C-010.3's equality holds at equal cache state, and the acceptance comparison warms the index first. | Run 2, IN-3 evidence: shown both ways with the branch `ocx`. An inspect-report property older than this series; a follow-up for the owner. |
| DE-53 | Corrects DE-47: its "no loop opens" was wrong. Two loops open within one vendored set: `l/NAME` → its own `e/NAME` whose command is its own name, the binary absent (legal under DE-9) and `<root>/l` on the caller's `PATH` → `l/NAME`; and `e/A` → `e/B` → `e/A`. The direct path takes the home launchers' existing depth guard: it reads `__OCX_LAUNCHER_DEPTH` from the inherited environment, refuses at 32 or more with 78, and passes the value plus one to the child. No new environment key; `unset_keys` and `unforwarded_keys` unchanged (DE-35). A vendored child therefore carries `__OCX_LAUNCHER_DEPTH`, as a home entry point's child does and an `ocx exec` child does not; the parity tests compare keys one by one and name none of it. | Review call 1, security seat (class: re-launch without a bound). The guard is the one every home launcher already carries, so a loop that mixes home and vendored launchers is bounded by one counter. |
| DE-54 | Narrows DE-7's running-image refusal: the lookup answer is refused (78) only when its sibling record is the running launcher's own record, not when the file merely has the running image's identity. | Review call 1 (class: false refusal): hard-linked identical launcher copies (`cp -al`, a deduplicating store) share one inode, so the identity check refused a different launcher. A self-naming entry point still finds its own record; DE-53 bounds every other loop. |
| DE-55 | Windows lookup reads only the `PATHEXT` it is given (C-002): no candidate is formed from the process `PATHEXT`. | Review call 1: `which::which_in` appends the process `PATHEXT` on Windows, so the launcher (child `PATHEXT`) and `ocx exec` could disagree with C-002's "never reads the process environment". |
| DE-56 | Three narrowings of S-014 ("`ocx exec` unchanged") that the shared lookup brings to `ocx exec`, kept: a toolchain trampoline found at a non-UTF-8 path is refused (65) as at any other path; on Windows the lookup reads only the given `PATHEXT` and tries no extension on top of a given one (DE-55); a `PATHEXT` entry holding `/`, `\`, `:` or `..` is dropped, so no candidate leaves the directory being searched. | RV-L security re-check (Warn: an undocumented change to `ocx exec`; Warn, class path traversal: a `PATHEXT` entry with a separator let a candidate escape its `PATH` directory and pass the `l/` exclusion and the own-record check). Each closes a gap of the shared lookup; one lookup for both callers is the owner's rule. |
| DE-57 | Recorded, not changed: the own-record check of DE-54 compares path text, so a `PATH` entry that spells the running launcher's own directory differently (a symlink, a Windows short name) is not refused at once; DE-53 stops it at depth 32 with 78. | RV-L security re-check (Suggest). Comparing record file identity instead would refuse hard-linked copies again, since `cp -al` links the records too (DE-54's case); only a crafted record's `env` rows reach this spelling. |
| DE-58 | `rustdoc_diagnostics.bzl` passes every non-test entry of a rule's `crate_features` to rustdoc as `--cfg feature=`, instead of refusing the crate; `schema` is not added to `_UNDOCUMENTED_FEATURES`. | RV2-G-1: `cargo doc --no-deps` over the workspace documents `ocx_launch` with `schema` on (feature unification through `ocx_package`), so leaving it out would check less than cargo did. The unblocked ratchet then read one entry above baseline (`ocx_package_manager` `tasks/resolve.rs`, a private intra-doc link added in this series), fixed in the same commit. |
| DE-59 | `test/SKIP_CEILING` stays 285. The "288 skipped" of the merged JUnit summary on 98003211 (and on f0fc8452) counts three strict `xfail` cases; `scripts/accept_floor.py` counts 285 skipped and 3 xfailed (ceilings 285 and 5), and that job's only red was the failed copy case. | RV2-G-5, measured on the per-case reports of runs 46817038037 and 46808397622: the skip lists of the two runs are identical, so no skip is new. |
| DE-60 | RV2-L-2 is left out whole. (a) the own-record compare as `OsStr` needs `ocx_launch::launch::record_path_for` and the launcher's `fold`/`candidate_record_path`, which take `&str`, to change, outside the step's files and with no Linux test red today; (b) the Windows-only hoist cannot be tested on this host; (c) naming the command in the loop refusal changes a message only and would cost a size round. | Brief: an optional launcher item lands only with a Linux red-first test and a Windows cross-check, in the last fix pass. |
| DE-61 | Refines DE-24's hard-link `skip`: a non-first name of a group that a kept symbolic link resolves to (directly or through a chain, by the same `resolve_inside` the symlink containment uses) is kept as its own file; every other non-first name is still not written. The kept name is a file assembly already wrote inside the package, so it adds no bytes beyond the package and shares no inode with the store; the manifest's `hardlinks` lists are unchanged. | RV2-V-3: DE-24 also says every symlink, in every mode, resolves; `skip` removed a name a kept link pointed at, so the published link dangled. |
| DE-62 | Recorded, not changed: under `--hardlink-mode skip` a kept name is matched to a link's target by path spelling; on a case-insensitive or normalising file system (APFS, NTFS, 8.3 names) a link spelled differently from its target can miss, so the name is not kept and the link dangles with no refusal. Nothing leaves the package. Matching by file identity (`FileId`) would close it. | Inner review of this pass, containment seat (Warn). Not provable on this host (Linux, case-sensitive) and no fix pass follows; the macOS and Windows unit legs run the Linux-equal cases only. Follow-up for the owner. |
| DE-63 | RV3-D's help-text items change no rendered help. clap renders the variant `long_about` in `command/package.rs` and `command.rs`, so the `Exec` and `ToolchainExec` struct docs are rustdoc only: the long Windows sentence is split in the `Exec` struct doc, and the generated reference, `cli.json` and the SDK goldens do not move (regenerated, no diff; `ocx_schema docs --check` ok). The root `ocx exec` help already names the same lookup rules as `ocx package exec` (one shared paragraph: looked up once, composed `PATH` only, an OCX launcher refused), so it gets no edit. Neither rendered help names the Windows `PATHEXT` narrowings; adding them is left to the owner. | Fourth cycle, measured: `ocx package exec --help` and `ocx exec --help` on this tree each print the lookup paragraph once and `PATHEXT` zero times; a struct-doc edit to `ToolchainExec` did not reach `--help` and was reverted. |
| DE-38 | The vendor manifest schema is generated and published like the reports (`Shape::Published` in `crates/ocx_schema/src/lib.rs`), so the flattened report types bring no `null`; the manifest's `x-ocx-absent-when-none` markers go. `VendorManifest` derives `Serialize` and `JsonSchema` only, because the report types have no `Deserialize`; C-010's example is checked by serializing. | Run 1, CW3.3c: `vendor_manifest_schema_admits_no_null` went red once the manifest flattened the report. |

## Docket (every item ends in a decision or a step)

### The nine `[NEEDS CLARIFICATION]` markers of the source

| # | Question | Closed by |
|---|---|---|
| 1 | Launcher reads a finished list, does not re-decide packages and variables | Yes: DE-2, DE-3, DE-4; the launcher only renders, adds entry-point dirs, folds, looks up (C-006) |
| 2 | Names of the `vendor` object and fields; hard-link row | DE-23 |
| 3 | `ocx env` rows gain `package` | Yes: DE-19, step CR-2, TS-5 |
| 4 | Closed top level replaces `_ocx_reserved` | Yes: DE-22, steps VA-1, TS-2 |
| 5 | `schema_version` back to 1 | Yes for the manifest, record stays 1: DE-14, step CW3.5 |
| 6 | No clean mode | Yes: DE-10 |
| 7 | `find_on_path` onto the shared lookup | No: DE-11 |
| 8 | Exit code for not found; warning for an absent `binaries` claim | 65, no warning: DE-8, DE-9 |
| 9 | `which` and scanner in `ocx_launch` or a crate of their own | `ocx_launch`: DE-12, DE-13; size first: step CW3.2 |

### Positions marked "Claude" in the source's current draft

| Position | Closed by |
|---|---|
| Each vendored launcher replays one home lookup | DE-7 |
| 65 for not found | DE-8 |
| Rows on top of the caller's environment | DE-10 |
| No `ensure_binary_targets_exist`, no warning | DE-9 |
| Fixed composition order in the record | DE-2, DE-3 |
| Entry-point rule as one function both call | C-004 |
| Package table in the record | DE-18, C-005 |
| `${self.env.KEY}` resolved when written | DE-4 |
| `vendor` object absent under `--manifest-only` | DE-26 |
| Closed top level | DE-22 |
| `ocx env` rows gain `package` | DE-19 |
| One Rust type, one schema `$def` per shared concept | DE-17, DE-18; contract test C-010.4 |
| Lists of both link kinds in every mode | DE-23, DE-24 |
| `find_on_path` stays | DE-11 |
| Launch record in the new shape is cheap to parse | Measured in LR-4 |

### The source's "Not checked" list

| Item | Closed by |
|---|---|
| `p/<HEX16>/e` on the vendored `PATH` in a real manifest | TS-4 case `entrypoint_dir_on_launcher_path`; IN-3 records one real record |
| Lookup under a Bazel sandbox or runfiles manifest | rules_ocx rig `test_remote_exec.py` (RE, X3) |
| `ocx package create` validates a `binaries` claim | Checked: no, an absent declared name is legal (`bin_scan.rs:259-260`); DE-9 |
| Vendor task holds the resolution chain at manifest write | Checked: only `index_digest` survives (`vendor.rs:363-367`); VT-1 keeps the whole inspect entry |
| `ocx inspect --resolve --closure` covers every vendor selection, groups included | Checked: yes; vendor's `read_closures` calls `inspect_all` with `resolve` and `closure` over the same selection prologue (`vendor.rs:329-342`, `command/vendor.rs:38-39`) |
| Vendored launcher applies the project's `[env]` | Checked: no; DE-20, hand-back I3 |
| Windows rows of the interpolation table | DE-5; TP-2 table runs under `unit-native (windows-latest)`; DE-32 |
| How the home spells the author's rest of a `path` value on Windows | Checked: verbatim, substituted path native (`template.rs:139`, `:219`); DE-5 |
| Size of the scanner in the launcher | CW3.2, LR-4 |
| Bazel keeps an empty directory inside a directory label | Moot: `link_free_dirs` and directory labels go; empty directories are no `srcs` entry, as with today's file list. No step. |
| Unix exec bit when a Windows host vendors Linux content | Checked: lost except declared binaries (`bin_scan.rs:255`, `hardlink.rs:59`); outside scope, hand-back I2 |
| Nested signing through `ocx exec -- task` | Docket of the credential follow-up issue (hand-back I1); this series changes no removal |
| Outer flags that travel in the state | Same issue I1 |
| Vendor honours a declared trusted root | Checked: yes, through `[sigstore."<host>"]` and the home root (`auto_verify.rs:99-120`); `OCX_SIGSTORE_TRUSTED_ROOT` is read by `package verify`/`sbom` only, by design of d11efad6 |
| Rows of one package adjacent in composer output | Checked: yes per composition (DE-2); guarded by DE-3 |
| Inspect surface order equals composer order | Checked: no; DE-2 takes the record from the composer |
| Size of the last-step functions in the launcher | CW3.2 projection, LR-4 measurement |
| How a repository-rule walk reports a symbolic link | RA-1 spike (one Bazel 9.2.0 run in scratch); rules_ocx passes `--symlink-mode skip`, so none is on disk |
| Size and parse time of the new record | LR-4 (largest selection of the suite, before/after) |
| Record `platform` as OCI object or string | Object: DE-15 |
| Module extension walks and watches the snapshot with `readdir` on 9.2.0, and its cost | RF-1 spike |
| What `ocx vendor -p` prints for a platform without a build | Checked for the project path; DE-27, VT-3 aligns the package path |
| Exec bit, file list gone, Windows host vendoring Linux content | Same as above: I2 |
| Walk measured on a busy Linux machine only | Accepted as measured; rules_ocx CI legs on macOS and Windows run the walk (RE, X3) |
| `ocx inspect` reports `candidates` for every vendor selection | Checked: `--resolve` never emits `candidates`; moot once `available_platforms` goes (DE-28) |

## Component contracts

IDs are the coverage keys. Paths after CW3.1 use `crates/ocx_launch`.

### `ocx_launch` (renamed `ocx_env_apply`; ecosystem tier; deps `serde`, `serde_json`, `which`; optional `schemars` behind feature `schema`; no `ocx_*` edge)

- **C-001 Crate.** Directory, package, lib name `ocx_launch`; `crate_map.toml` node comment says "std + serde + which, no ocx_* edge"; every
  edge of `ocx_env_apply` kept. `RecordError`'s `UNARMED_AT_THE_BOUNDARY` reason (`workspace_structure.rs:2750`) re-worded for the new
  dependency set.
- **C-002 Lookup** (`ocx_launch::lookup`):
  `pub struct LookupInput<'a> { pub path: Option<&'a OsStr>, pub pathext: Option<&'a OsStr>, pub cwd: &'a Path, pub exclude: &'a [PathBuf] }`,
  `pub fn resolve_command(command: &OsStr, input: &LookupInput) -> Option<PathBuf>`, `pub fn pathext_extensions(Option<&str>) -> Vec<String>`
  (moved). Behaviour equals today's `ocx_config::Env` lookup: a command with a separator is tested as given against `cwd`; empty `PATH`
  entries skipped (CWE-426); excluded directories skipped (ASCII case and separators folded on Windows); Unix regular file with
  `X_OK` via `which::which_in` per directory; Windows per directory in order, a name with an extension accepted as is, else each
  `PATHEXT` extension of the *given* environment (default list when absent). Acceptance: `crates/ocx_config/src/env.rs` tests
  (`:1066-1684`) and `crates/ocx_package/src/metadata/env/apply.rs:543-918` pass unchanged; a new table in `ocx_launch` covers
  separator, empty entry, exclusion, Unix exec bit, Windows `PATHEXT` from input, `.bat`/`.cmd` found, case fold, a relative entry and `~` (pinned as `ocx exec` resolves them), the trampoline predicate (DE-6), `PATHEXT` listing `.CMD` before `.EXE`. The functions take `PATHEXT` as input and never read the process environment.
- **C-003 Template core** (`ocx_launch::template`): `pub enum Modifier { Native, Posix }`,
  `pub enum Key<'a> { InstallPath, SelfInstallPath, Dep(&'a str), SelfEnv(&'a str) }`,
  `pub enum Segment<'a> { Text(Cow<'a, str>), Key(Key<'a>, Option<Modifier>) }`,
  `pub fn scan(value: &str) -> Result<Vec<Segment<'_>>, ScanError>` (closed key set, `$${` yields literal `${`, unknown key is an error),
  `pub fn render_path(path: &str, modifier: Option<Modifier>, windows: bool) -> Cow<'_, str>` (native path; `:posix` on Windows maps every
  `\` of the *substituted* path to `/`). `ocx_package::metadata::template::{scanner, render}` delegate; `TemplateError` mapping, hints,
  `DependencyName` validation stay there. Acceptance: `ocx_package` template tests unchanged; a table in `ocx_launch` covers each key,
  each modifier on both OS values, `$${`, unknown key, unterminated `${`, and single-pass rendering (a substituted path holding `${` or `$${` is never expanded again).
- **C-004 Entry-point rule** (`ocx_launch::entrypoints_path`): `pub fn entrypoints_path(dir: &str) -> (&'static str, ApplyKind, String)`
  returning `("PATH", ApplyKind::Path, dir)`. The composer's `synth_entrypoints_path_for` (`composer.rs:794`) and the launcher call it;
  the visibility gate stays in the composer (`emit_root_path_block`/`emit_dep_path_block`). Implemented and unit-tested in CW3 (five lines).
- **C-005 Record** (`ocx_launch::launch`), `SCHEMA_VERSION = 1`, kinds unchanged except `direct`:
  ```rust
  #[serde(deny_unknown_fields)]
  pub struct DirectRecord {
      pub kind: LaunchKind, pub schema_version: u32,
      pub platform: serde_json::Map<String, serde_json::Value>,      // DE-15
      #[serde(rename = "self")] pub self_path: String,
      pub command: String, pub args: Vec<String>, pub unset: Vec<String>,
      pub packages: Vec<PackageRow>,                                 // composition order
      pub env: Vec<EnvVarAttribution>,                               // DE-2, grouped by package
      pub entrypoints: Vec<NameAttribution>,                         // always present, may be empty
  }
  #[serde(deny_unknown_fields)]
  pub struct PackageRow { pub identifier: String, pub content_dir: String,
      #[serde(default, skip_serializing_if = "Option::is_none")] pub entrypoints_dir: Option<String>,
      pub dependencies: Vec<DependencyRow> }
  #[serde(deny_unknown_fields)]
  pub struct DependencyRow { pub identifier: String, pub visibility: String, pub name: String }   // DE-18
  #[serde(deny_unknown_fields)]
  pub struct EnvVarAttribution { pub key: String, pub kind: ApplyKind,
      #[serde(default, skip_serializing_if = "Option::is_none")] pub separator: Option<String>,
      pub package: String, pub value: String }                       // DE-17; field order = reports golden
  pub struct NameAttribution { pub name: String, pub package: String } // the `binaries`/`entrypoints` row
  ```
  Validation (`validate`, writer 65 / launcher 78): today's key rules (`launch.rs:484`); `platform` holds string `architecture` and `os`;
  `self` and every `content_dir`/`entrypoints_dir` pass `relative_path_ok`; `command` non-empty, no NUL; every `env[].package` and
  `entrypoints[].package` is a `packages[].identifier`; `env` grouped in `packages` order (DE-3); every value and arg `scan`s; a
  `${deps.NAME.installPath}` names a `dependencies[].name` of the row's package whose identifier is in `packages`; `${self.env.*}` is
  refused (writer expanded it); `command` scans like the args; a key in `command` or `args` with an empty `packages` is refused; the
  NUL scan covers `packages`, `dependencies`, `env[].package` and the string values of `platform`; `MAX_RECORD_BYTES` (1 MiB) applies. `vendor_id`, `program`, `VENDOR_DIR_TOKEN`, `TokenOutsideDirect` removed. Acceptance: the source's two
  record examples (with real placeholders filled) decode and re-encode byte-identically; one refusal case per rule.

### `ocx_shim` (the launcher)

- **C-006 Start of a `direct` record**, in order:
  1. Locate the root as today without `vendor_id`; stage 0 accepts only when every `packages[].content_dir` is a directory under the
     candidate (DE-16).
  2. Environment = inherited minus `unset`; then for each package in `packages` order: its `env` rows in order, each `value` rendered
     (`${installPath}` and `${self.installPath}` → `<root>/<content_dir>` of the row's package; `${deps.NAME.installPath}` → the
     `content_dir` of that package's dependency `NAME`; through C-003 `render_path`; text segments verbatim) and applied with
     `apply_one`; then, if `entrypoints` names that package and it has `entrypoints_dir`, `entrypoints_path(<root>/<entrypoints_dir>)`.
  3. `command` and `args` rendered the same way against `packages[0]` (the declaring package of an entry-point record; a `l/NAME`
     record has no keys in them).
  4. `command` looked up with C-002 on `PATH`/`PATHEXT` read from the built child environment (Windows key fold, so an inherited `Path`
     counts), never from the launcher's own process environment, and the current directory, excluding `<root>/l` for a record
     whose `self` starts with `l/` (DE-7); the trampoline predicate applies (65); an answer that is the running image is refused (78).
     Not found: exit 65 (DE-8).
  5. Start as today: Unix `exec`; Windows `CreateProcessW`; batch detection (`.bat`/`.cmd`, trailing dots and spaces included) runs on
     the lookup result, and a batch target goes through `spawn_batch` with its `%` refusal.
- Unchanged: kinds `package`, `deferred`, `toolchain`; `find_on_path`; exit codes other than C-006.4.

### Composer, reports, CLI (`ocx_package`, `ocx_package_manager`, `ocx_cli`)

- **C-007 Composer.** `ocx_package::metadata::env::entry::Entry` gains `pub package: Option<PinnedPackageRef>` (CW3 adds it with `None`
  at every literal; CR sets it for every package-declared row and every synthetic entry-point row). The vendor lane returns
  `pub struct VendorComposition { pub packages: Vec<PinnedPackageRef>, pub rows: Vec<Entry>, pub entrypoint_packages: Vec<PinnedPackageRef> }`
  (packages in composition order; rows with `package` and template `value` per DE-4, grouped in `packages` order; the packages whose
  entry-point directory the composer's gate admits). Property: rendering each vendor-lane row's `value` with the home's install paths
  gives the home lane's `value` for the same fixture (unit test across the composer's existing fixtures).
- **C-008 Reports.** Closure-surface rows gain `value` (DE-19); `EnvEntry` gains optional `package`. Reports golden changes only by those
  two properties; `ocx_sdkgen` compat gate green with no ledger entry (additive); if the gate calls either a break, IN adds the ledger
  entry and bumps that root's version per `subsystem-interface-contract.md`.
- **C-009 Shared types move.** `ocx_package::report` holds the wire types of `InspectReport` (`InspectReport`, `PackageInspect`, `Body`,
  `ClosureOut`, `ClosureDepOut`, `ClosureEdgeOut`, `SurfacesOut`, `SurfaceOut`, `NamespaceAttribution`, `ConflictsOut`, `Resolution`,
  `ChainOut`, `CandidateOut`, `Layer`, `EnvEntry`, `EntrySource`, `BinaryAttribution`/`IntegrationAttribution`) with unchanged names and
  `schema_name`; `EnvVarAttribution` and the `{name, package}` row re-exported from `ocx_launch` (DE-17). Every field `pub`. Acceptance: reports golden byte-identical after CW3.3b.
- **C-010 Manifest** (`ocx_package::vendor`, `SCHEMA_VERSION = 1`):
  ```rust
  pub struct VendorManifest { pub schema_version: u32,
      #[serde(flatten)] pub report: InspectReport,
      #[serde(default, skip_serializing_if = "Option::is_none")] pub vendor: Option<VendorTree> }
  pub struct VendorTree { pub link_mode: LinkModes, pub packages: Vec<VendorPackage>, pub launchers: Vec<VendorLauncher> }
  pub struct LinkModes { pub symlink: LinkMode, pub hardlink: LinkMode }
  pub enum LinkMode { Keep, Copy, Skip }                 // snake_case
  pub struct VendorPackage { pub identifier: String, pub package_dir: String, pub content_dir: String,
      pub entrypoints_dir: Option<String>, pub symlinks: Vec<SymlinkEntry>, pub hardlinks: Vec<HardlinkGroup> }
  pub struct SymlinkEntry { pub path: String, pub target: String }
  pub struct HardlinkGroup { pub paths: Vec<String> }
  pub struct VendorLauncher { pub name: String, pub launcher_path: String, pub record_path: String }
  ```
  1. Gone: `tools`, `kind`, `target_path`, `environments`, `selections`, `dir_token`, `content`, `names_declared`, `vendor_id`,
     per-package `digest`/`index_digest`, `tree.*`, `available_platforms`, `index_lookups`, `IndexLookup`, `vendor_id()`.
  2. `vendor.launchers` holds one row per name on the interface surface, after the case fold (`exposed_names`, `vendor.rs:559`).
  3. `--manifest-only`: `vendor` absent; the JSON equals `ocx inspect --resolve --closure --format json` for the same selection with
     `schema_version` removed from both.
  4. Familiarity check: every `$def` name present in both `golden/vendor-manifest.json` and `golden/reports.json` has an identical
     definition (a test in `crates/ocx_schema/tests/`).
- **C-011 Flags.** `ocx vendor` and `ocx package vendor`: `--link-mode <keep|copy|skip>` (default `keep`), `--symlink-mode <…>`,
  `--hardlink-mode <…>`; a clap `ValueEnum` in `crates/ocx_cli/src/options/vendor_output.rs`, mapped to C-010 `LinkMode`. `--omit-links`
  gone. `--manifest-only` conflicts with all three (64). Help text in `command.rs:335`, `command/package.rs:426`.
- **C-012 Vendor task.** DE-9, DE-21, DE-22, DE-24, DE-26, DE-27, DE-28, DE-29, DE-33 applied in `tasks/vendor.rs`; records written by
  `launcher/direct.rs` in the C-005 shape (`command` = the name for `l/NAME`, the dispatch command for `p/<HEX16>/e/NAME`); manifest
  `report` equal to what `ocx inspect --resolve --closure` reports for the same selection (C-010.3); staged and published atomically as today
  (`StagedTree`, `vendor.rs:924-964`).
- **C-013 Index.** `LookupRecorder`, `with_lookup_recorder`, `lookup_recorder`, the recorder test cases, `PackageManager::index_lookups`
  and `context.rs:383-387` removed; `ocx --index DIR vendor …` still resolves from `DIR`.

### Layout and assembly (`ocx_store`)

- **C-014 Link modes in assembly.** The vendored copy (`pull.rs:487-529` `setup_vendored`, `assemble.rs`, `hardlink.rs`) takes
  `LinkModes` and returns `pub struct VendoredLinks { pub symlinks: Vec<SymlinkEntry>, pub hardlinks: Vec<HardlinkGroup> }` per package
  (C-010 row types, paths relative to the vendored root), writing per DE-24 inside the staging directory only. Acceptance: unit tests per
  mode and kind; a dangling link, an escape through a chain of links, a directory cycle and a directory link under `copy`; a `keep`
  link that points outside its package refused; under hard-link `keep` no output inode equals a store inode; a two-name and a
  three-name group; on Windows a `keep` symlink keeps today's behaviour.

### rules_ocx (Repo `rules_ocx`)

- **C-015 Parser.** `ocx/private/vendor_manifest.bzl` reads C-010: `schema_version == 1`; root `platform` object rendered to the
  rules_ocx platform key by one helper and compared with the requested `-p`; roots from `packages[].pinned_digest`; index digest from
  `resolution.chain[role == "index"].digest` of the root; `[name, kind]` rows from `closure.surface.interface.{binaries,entrypoints}`;
  the vendor object as `VendorTree`. Refuses an unknown `schema_version`, a missing `vendor` in a full run, a symlink path or target
  that escapes its package, and (unchanged rule) a Windows set that lists symlinks.
- **C-016 Set repository.** Argv `--symlink-mode skip --hardlink-mode copy` replaces `--omit-links`; files found by an iterative
  `readdir(watch = "no")` walk of `l/` and `p/`; reserved names (`BUILD`, `BUILD.bazel`, `MODULE.bazel`, `REPO.bazel`, `WORKSPACE*`, matched
  without regard to ASCII case, at every depth) found by that walk and moved aside before the build file is written; symlinks declared from `vendor.packages[].symlinks`; launchers
  from `vendor.launchers`; no directory labels.
- **C-017 Facts.** Fact `v` 3: no `available_platforms`; the snapshot is tracked by walking the `--index` directory and hashing every
  file (no `index_lookups`); `same_index_check` and `root_digest` from C-015's fields; a declared platform without a build surfaces
  ocx's exit-78 text from the `--manifest-only` run (no `hub_platform_error` second input). Observable: changing one file of the
  snapshot makes the next `bazel mod deps` resolve the declaration again (fact miss), and an unchanged snapshot is a fact hit.

## User-experience scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | Vendor a package whose declared binary is not in its first `PATH` directory; run `l/NAME --version` | Same output and exit as `ocx exec -- NAME --version` | — |
| S-002 | Windows: declared binary is `tool.bat`; run `l\tool.exe` | Runs through the batch path, as `ocx exec` | `%` in the path: 78, as today |
| S-003 | Package sets `PATHEXT`; run `l\NAME.exe` | Finds the file the package `PATHEXT` names | — |
| S-004 | Entry point whose command is a host program (`sh`) | Found on the caller's `PATH`, runs | Not on `PATH`: 65, as `ocx exec` |
| S-005 | Name absent everywhere | Exit 65, one stderr line naming the command | — |
| S-006 | Copy a vendored directory elsewhere and run a launcher | Works; `${installPath}:posix` value on Windows has `/` only in the substituted path | — |
| S-007 | Package value holds `$${HOME}` | The tool sees the literal `${HOME}`; vendor does not refuse | — |
| S-008 | `ocx vendor --link-mode skip`, `copy`, `keep`; `--symlink-mode skip --hardlink-mode copy` | Disk per DE-24; manifest lists both link kinds in every mode; `vendor.link_mode` names what was applied | Dangling or escaping symlink, any mode: 65 `vendor_path_unrepresentable` |
| S-009 | `ocx vendor --manifest-only` | Manifest = inspect report + `schema_version`; no `vendor` object; nothing else written | `--manifest-only --link-mode copy`: 64 |
| S-010 | `ocx vendor -p <platform without a build>` | 78 before download; message names the platform; no output directory | — |
| S-011 | `ocx vendor --omit-links` | 64, unknown flag | — |
| S-012 | `ocx inspect --resolve --closure --format json`; `ocx env --format json` | Surface rows carry `value`; env rows carry `package` where a package declared them | — |
| S-013 | Upgrade `ocx`, then use home launchers | A new generation directory is written; directories an older `ocx` published are untouched | — |
| S-014 | `ocx exec`, `ocx package exec`, `ocx launcher exec`, `ocx launcher shim` | Behaviour unchanged; their existing tests pass unchanged | as today |
| S-015 | Bazel `ocx_tool` in a package whose path ends in `/l` | The launcher finds its real set in runfiles | No set found: 78 listing candidates, as today |
| S-016 | rules_ocx hub over a vendored set; change a file of the index snapshot; declare a platform without a build | Builds from the walk; the declaration resolves again; the platform error shows ocx's exit-78 text | — |
| S-017 | List the output directory of a full run | Exactly `manifest.json`, `l`, `p` | A package path with `_ocx_reserved` now vendors |

## Error taxonomy

| Case | Where | Exit / slug | Remedy text |
|---|---|---|---|
| Command not found at start | launcher | 65 | names the command; "not found on PATH" |
| Record refused (shape, grouping, unknown package, bad key) | launcher | 78 | "launch record refused: <reason>" |
| Record refused at write | vendor | 65, the existing `LauncherRecordRefused` variant (`launcher/direct.rs:36-42`) | — |
| Dangling or escaping symlink, in any link mode | vendor | 65 `vendor_path_unrepresentable` | names the link |
| Package-key clash, `.launch` name, separator in path, Windows name | vendor | 65 `vendor_path_unrepresentable` (unchanged) | unchanged |
| Output not empty | vendor | 64 `vendor_output_not_empty` (unchanged) | unchanged |
| Platform without a build | vendor | 78 | names the platform (DE-27) |
| Link flag with `--manifest-only`, `--omit-links` | CLI | 64 | clap usage |
| Unknown manifest `schema_version` | rules_ocx | `fail()` | names the version and the expected 1 |

## Contract wave CW3 (ocx, wave 0, serial; one worktree, one branch `hex/bazel-rbe-rules-ocx--cw3`)

1. **CW3.1 — rename** (`refactor:`; mechanical). `git mv crates/ocx_env_apply crates/ocx_launch` and every live reference of DE-30. No
   behaviour, no test edited except paths in `scripts/tests/test_shim_inputs.py:24` and `test_shim_recency_gate.py:66`. Gate:
   `cargo check --workspace --all-targets --locked`, `cargo test -p ocx_test_support --test workspace_structure`,
   `cargo test -p ocx_launch`, `python3 scripts/shim_inputs.py --check` (expected: unchanged digest; a change is reported, not fixed),
   `uv run --directory scripts pytest tests/test_shim_inputs.py tests/test_shim_recency_gate.py`, `rg -n ocx_env_apply` lists only
   history paths.
2. **CW3.2 — size spike** (scratch copy, nothing committed but the evidence). Add `which` (workspace pin `8.0.6`), a port of the scanner
   core and `render`, a decoder for the C-005 struct and the trampoline predicate to a scratch copy of `ocx_launch`/`ocx_shim`; build per
   § Launcher size protocol; record bytes per target. Gate: largest projected blob ≤ 622,592 bytes (32 KiB margin under 655,360).
   Above it: stop, run the goal's § Issue resolution (research what to cut), do not proceed.
3. **CW3.3a — crate stubs.** Cargo: `which` and optional `schemars` (feature `schema`) on `ocx_launch`; `ocx_package` enables
   `ocx_launch/schema`; `Cargo.lock`. `ocx_launch`: C-002, C-003 signatures with `unimplemented!()`, C-004 implemented with its unit
   test, C-005 types and a `validate` stub, `EnvVarAttribution`/`NameAttribution` with schemars renames keeping today's `$def` text.
   Gate: `cargo check --workspace --all-targets --locked`; `cargo tree -p ocx_shim -e features` shows no `schemars` (DE-12).
4. **CW3.3b — report move** (`refactor:`). C-009: wire types into `ocx_package::report`; `ocx_cli` keeps builders' call sites,
   `Printable` and rendering. Gate: reports golden byte-identical (`cargo test -p ocx_schema`), `cargo test -p ocx`.
5. **CW3.3c — remaining stubs.** `Entry.package` (C-007) with `None` at every literal; `VendorComposition` type; `ocx_package::vendor`
   C-010 types; `VendoredLinks` (C-014) signature in `ocx_store`; `tasks::vendor::build_manifest` and the record writer become
   `unimplemented!()` where old fields no longer exist; CLI C-011 options and `VendorRequest` fields. Gate: `cargo check --workspace
   --all-targets --locked`.
6. **CW3.4 — contract tests** (red against the stubs, recorded): C-005 round-trip and refusal table (`ocx_launch`), C-002 and C-003
   tables, C-010 `example.json` for the new shape (replaces `crates/ocx_package/src/vendor/example.json`), C-010.4 `$def` equality test,
   DE-18 `DependencyRow` ≡ `ClosureEdgeOut` serialization test.
7. **CW3.5 — schema version and ledger.** DE-14: `SCHEMA_VERSION = 1`, `lib.rs` asserts on v1, ledger entry deleted, compat corpus
   `crates/ocx_sdkgen/tests/compat_corpus/vendor_manifest_property_*` updated to the v1 id. Gate: `cargo test -p ocx_schema --lib`.

## Contract wave CW-R3 (rules_ocx, wave 0, after CW3)

1. **CW-R3.1** — copy CW3's `example.json` into `ocx/tests/testdata/vendor_manifest_example.json` and its `.bzl` twin; parser entry
   point `parse_manifest` returns the C-015 struct shape as a stub that `fail()`s; `ocx/tests/BUILD.bazel` parity target unchanged.
   Gate: `bazel test //ocx/tests:vendor_manifest_example_parity_test` (scratch flags). Meta-orchestrator commits it (act A1).

## Pipelines and steps

ocx pipelines branch from CW3's tip; rules_ocx pipelines share the one worktree, file-disjoint per wave.

### LK — lookup (wave 1)

1. LK-1: implement C-002 in `ocx_launch::lookup`, the trampoline predicate included (DE-6); make the CW3.4 table green.
2. LK-2: `ocx_config::Env` delegates (DE-6); `cargo test -p ocx_config` and `cargo test -p ocx_package` pass with no test edited. Size
   protocol for `x86_64-unknown-linux-musl`.

### TP — template core (wave 1)

1. TP-1: implement C-003 `scan`, `render_path`; CW3.4 table green (Windows rows under `#[cfg(windows)]` plus a `windows: bool`
   parameter table that runs on Linux).
2. TP-2: `ocx_package` scanner and render delegate (DE-13); `TemplateResolver` keep-path-keys mode for DE-4 (expand `${self.env.KEY}`,
   re-escape a substituted `${`, keep path keys and `$${`); `cargo test -p ocx_package` with no existing test edited plus mode tests.

### VA — vendored assembly and link modes (wave 1, mark `review`)

1. VA-1: C-014 symlink modes and containment in `crates/ocx_store` assembly and `pull.rs` `setup_vendored`; DE-22 in `vendor_layout.rs`
   (drop `RESERVED_SEGMENTS`, its tests at `:408-415`, `:457-459`, `:482`).
2. VA-2: DE-25 hard-link detection and the three hard-link modes with the store-inode test.

### TS — acceptance tests, red first (wave 1)

1. TS-1: `test/src/vendor_fixtures.py` and `test/fixtures/vendor/**` for C-010.
2. TS-2: `test_vendor.py`: new manifest, flags (S-008, S-011, S-017), DE-27 (S-010), `--manifest-only` comparison (C-010.3, S-009),
   `ocx --index DIR vendor` (C-013), an absent `binaries` claim vendors with no warning and its launcher exits 65 (DE-9), the project
   `[env]` reported and not applied (DE-20).
3. TS-3: `test_package_vendor.py` to the new manifest and flags.
4. TS-4: `test_vendor_parity.py`: the four goal cases (S-001; S-002 Windows-only; S-003; S-004), `entrypoint_dir_on_launcher_path`,
   S-005, S-006, S-007 (also a value holding the text `@VENDOR_DIR@` reaches the tool verbatim, DE-33), a caller variable visible in the
   child (DE-10), a caller-set credential-class variable absent in the child (DE-35), an `e/NAME` whose command is its own name exits 78 (DE-7); `test_vendored_links_follow_omit_links_flag`
   becomes the link-mode case.
5. TS-5: `test_vendor_launcher.py` hand-written records to C-005; S-012 in `test_package_inspect_closure.py`, `test_inspect.py`
   (`value`) and `test_env.py` (`package`). Red recorded against CW3 stubs per module.

### DOC — records, docs, AI config (wave 1)

1. DOC-1 (`chore:`): new rule `.claude/rules/subsystem-launcher.md`, `paths:` `crates/ocx_shim/**` and `crates/ocx_launch/**` (strings
   used by no other rule): the 640 KiB budget and where it is enforced, allowed dependencies (`serde`, `serde_json`, `which`; `libc`;
   `windows-sys`, `dunce`; `schemars` only behind `schema`), the measure-before-adding rule, no `ocx_*` edge in `ocx_launch`, no logging
   in the launcher, record invariants (C-005), the lookup's search behaviour (DE-6). Catalog rows in `.claude/rules.md` ("By concern",
   "By subsystem", "By auto-load path"); `AGENTS.md` subsystem table row and crate-table text for `ocx_launch` ("std + serde + which");
   `arch-principles.md` rows (`:24`, `:30`, `:106`, `:217`, `:255-256`). Gate: `task claude:tests` (scratch `HOME`/`OCX_HOME`).
2. DOC-2: amend `adr_unified_launcher.md` (§ 3.1-3.5: C-005, DE-5…DE-8, DE-14, DE-16, DE-33, path `crates/ocx_launch`) and
   `adr_vendor_rules_ocx_remote_execution.md` (chosen decision, R-7, OQ-09, OQ-14, OQ-22, file list, `index_lookups`, `vendor_id`; the
   "two vendor commands" rule kept), each as a dated amendment section.
3. DOC-3: `website/src/content/docs/reference/vendor-manifest.md` (hand-written) and `guides/vendor.mdx` to C-010, C-011, DE-20, DE-24;
   `.claude/rules/subsystem-interface-contract.md` counterparts row (`:60`) and slug list. Docs quality per `docs-quality.md`.

### CR — composer and reports (wave 2, after TP)

1. CR-1: C-007 in `composer.rs` (package on every row; `entrypoints_path` from C-004), vendor lane per DE-2/DE-4 in `tasks/resolve.rs`
   and `composer.rs`; the C-007 property test.
2. CR-2: C-008: `value` on surface rows (`tasks/inspect.rs` `project_surface`, `tasks/common.rs` `ClosureEnvVar`), `package` on
   `EnvEntry` (`ocx_cli/src/conventions.rs:400`); builders in `ocx_cli/src/api/data/{package_inspect,env}.rs`. `cargo test -p
   ocx_package_manager -p ocx`.

### LR — the launcher (wave 2, after LK and TP; mark `hard`)

1. LR-1: C-005 decode and `validate` in `ocx_launch::launch` (DE-3, DE-15, DE-33); CW3.4 record tests green.
2. LR-2: C-006 steps 2-3 in `crates/ocx_shim/src/direct.rs` (render via C-003, `entrypoints_path`, DE-5: delete the whole-value flip);
   fixtures and `tests/direct_launch.rs`, `tests/batch_spawn.rs` to the new record.
3. LR-3: C-006 steps 1, 4 and 5: DE-16 stage-0 fix with a `self = "l/x"`, started `/out/pkg/l/x` test; lookup via C-002 on the child
   environment (an inherited `Path` key on Windows), the `l/` exclusion, the trampoline predicate, the running-image refusal (an
   `e/NAME` whose command is its own name); exit 65; a package `PATHEXT` listing `.CMD` before `.EXE`; `candidate_b_skips_…`
   (`direct.rs:1866`) re-based on a `platform` difference; `scripts/launcher_blob_check.sh:76`.
4. LR-4: size protocol on both targets; `cargo tree -p ocx_shim -e features` shows no `schemars`; record size and parse time (largest
   suite selection) before/after; `cargo test -p ocx_store launcher_generation` unchanged (S-013); evidence file.

### VT — vendor task and manifest (wave 3, after CR, VA and LR; mark `hard`)

1. VT-1: C-012 manifest: `report` from the same inspect result (full chain kept); `vendor` object from VA's `VendoredLinks` and the
   launcher list; DE-26; DE-28 removals in `tasks/vendor.rs`, `ocx_index/src/store.rs`, `ocx_index/src/lib.rs`,
   `ocx_cli/src/app/context.rs`, `ocx_package_manager/src/lib.rs`, chained-index tests.
2. VT-2: records via `launcher/direct.rs` in C-005 shape from `VendorComposition` (DE-2), list separators reconciled with a unit test
   (DE-21); entry-point records; DE-9, DE-33 removals; `unset_keys` byte-identical and the `unset == unset_keys()` test (DE-35); DE-29
   slug decision.
3. VT-3: CLI wiring (`command/vendor.rs`, `command/package_vendor.rs`, help texts, `VendorReport.tool_count` from `vendor.launchers`);
   DE-27 on the package path; if that message lives outside VT's files, the step stops and reports the file for the orchestrator to
   add to VT's set. `cargo test -p ocx_package_manager -p ocx_package -p ocx_index -p ocx`.

### IN — ocx integration (wave 4, after VT and TS, DOC; IN-2 after act B)

1. IN-1: hub files (§ Hub files) regenerated once; compat gate; `task website:reference:check`; `cargo test -p ocx_schema`; CW3.4 tests
   green; `TEST_TARGET_MAP.toml` case counts.
2. IN-2 (after act B): TS modules against the branch `ocx` on Linux (`test_vendor.py`, `test_package_vendor.py`,
   `test_vendor_launcher.py`, `test_vendor_parity.py`, `test_package_inspect_closure.py`, `test_inspect.py`, `test_env.py`) and the
   home-launcher modules unchanged (`test_launcher_exec.py`, `test_entrypoints.py`; S-013, S-014); `test/SUITE_FLOOR`. A skipped case
   (S-002 on Linux) is reported as skipped, never as passed.
3. IN-3: proofs for the goal into the evidence file: one real `l/NAME.launch` of a vendored set with entry points (criterion 1); a grep
   showing `ocx exec`, `ocx package exec`, `ocx launcher exec`, `ocx launcher shim` and the launcher reach `ocx_launch::lookup`; the
   `--manifest-only` vs `ocx inspect --resolve --closure` comparison (criterion 2); a link-mode manifest (criterion 3); the diff showing
   `unset_keys`/`unforwarded_keys` unchanged (criterion 6). Then `task verify:mark` with the deferral named.

### RA — rules_ocx parser and set repository (Repo `rules_ocx`, wave 1 after CW-R3)

1. RA-1 spike: one Bazel 9.2.0 repository rule in scratch that `readdir`s a tree holding a symlink; record what the walk reports.
2. RA-2: C-015 in `ocx/private/vendor_manifest.bzl`; `ocx/tests/vendor_manifest_test.bzl`; the shared manifest fixtures under
   `ocx/tests/testdata/**` (RA owns them; RF reads them).
3. RA-3: C-016 in `ocx/private/set_repo.bzl` (and `set_rules.bzl` if the link contract needs it); `ocx/tests/set_repo_test.bzl`;
   `ocx/tests/testdata/set/**`; `scripts/check_ocx_interface.py` argv allow-list. Gate: `bazel test //ocx/tests/...` (scratch flags).

### RF — rules_ocx facts, extension, hub (Repo `rules_ocx`, wave 2 after RA)

1. RF-1 spike: in a scratch module extension on 9.2.0, `readdir` and watch an index snapshot directory of ~1,000 files; record whether
   it works and the cost; if watching fails, record the fallback (hash on every evaluation) and its cost.
2. RF-2: C-017 in `ocx/private/facts.bzl`, `ocx/extensions.bzl`, `ocx/private/hub.bzl`; `facts_test.bzl`, `hub_test.bzl`. Gate as RA.

### RD — rules_ocx docs (Repo `rules_ocx`, wave 2 after RA)

1. RD-1: `AGENTS.md`, `.agents/adr/adr_0002_vendor_tool_sets.md` and `adr_0003_package_locking.md` (dated amendments: MR-2, MR-7,
   MR-8, MR-9, MR-11), `docs/concepts/*`, `README.md`, `CONTRIBUTING.md`, `agent-config/` source of `starlark.md`.

### RE — rules_ocx e2e and pin (Repo `rules_ocx`, wave 4, after RF and act D1)

1. RE-1: `e2e/rbe/ocx-under-test.txt` to D1's identifier with digest; `e2e/rbe/tests/conftest.py` fault injectors on `packages[]` and
   `resolution.chain`; `test_package_lock.py`, `test_remote_exec.py`, `test_registry.py` to C-015 fields and DE-27 text (S-016).
   `versions.bzl` and `dist/dist.json` are not touched (the released pin is the owner's).

### RI — rules_ocx integration (Repo `rules_ocx`, wave 5)

1. RI-1: `MODULE.bazel.lock` re-locked for fact `v` 3 (scratch flags, `--lockfile_mode=update`); `docs/defs.md` regenerated (stardoc;
   if it fails in the worktree, per rules_ocx `hex.md`, hand-back M2); unit suite and the rig against D1 (`taskfiles/rig.taskfile.yml`,
   compose project `vea-ri`).

### X3 — cross-repository integration (wave 6, after IN, RI and act D2)

1. X3-1: pin D2; rules_ocx unit suite, rig, `e2e/bzlmod` against D2; record per goal criterion 4.

### RV-L — review call 1: launcher inputs (convergence gap of LR, LK; mark `hard`; needs a second act B)

1. RV-L-1 (C-006, DE-7, DE-47 contradicts "no loop opens"; class: unbounded re-launch within one vendored set): the direct path
   takes the home launchers' existing depth guard (`crates/ocx_shim/src/core.rs` depth check, exit 78) instead of a new key;
   a case for `l/NAME` → own `e/NAME` → `l/NAME` and for `e/A` → `e/B` → `e/A`, each red first.
2. RV-L-2 (C-006 running-image refusal; class: false refusal): `crates/ocx_shim/src/direct.rs` running-image check refuses only
   when the answer's sibling record is the running launcher's own record, so hard-linked identical launcher copies start.
3. RV-L-3 (C-002 parity, Unix): a resolved non-UTF-8 command path reaches `exec` as `OsString` (`direct.rs`), as `ocx exec` does.
4. RV-L-4 (C-005 validate): refuse a duplicate `entrypoints_dir` and the target's `PATH` list separator in `content_dir` and
   `entrypoints_dir`; the CR/LF refusal gets its test; plan IDs leave `crates/ocx_launch/src/launch.rs` comments; the published
   `EnvVarAttribution` description stops saying values are absent.
5. RV-L-5 (optional, same round): `decode` parses the record once for kind and version; every candidate stage applies the
   content-directory check of DE-16. Then the size protocol on both targets and act B.
6. RV-L-6 (CI on f0fc8452, `Unit Test (Windows)`, not in the review): `crates/ocx_shim/tests/batch_spawn.rs` 6 of 8 red, its
   fixture record keys `command` (`${installPath}\probe.cmd`) on a record with no declaring package (DE-46); fixtures to the
   entry-point shape. DE-55's Windows `PATHEXT` fix in `crates/ocx_launch/src/lookup.rs`.

### RV-V — review call 1: vendor writer and store (convergence gap of VA, VT)

1. RV-V-1 (C-014, DE-24 partial; class: unbounded output under `--link-mode copy`): one entry and byte budget shared by every link
   of a package (`crates/ocx_store/src/file_structure/vendor_symlinks.rs`); a two-link test.
2. RV-V-2 (C-014, S-008 partial): `--hardlink-mode skip` applies after symlink containment, so a link to a skipped name is not
   refused (`crates/ocx_package_manager/src/tasks/pull.rs` `setup_vendored`, `vendor_hardlinks.rs`); `hard_link` through
   `hardlink::create`; a poisoned mutex is an error; a Windows `keep` case.
3. RV-V-3 (DE-49 contradicts): `RecordWriter::base` (`tasks/vendor.rs`) appends only dependencies a written value or argument names
   through `${deps.NAME…}`, with `entrypoints_dir: None`; tests for DE-49 and the DE-46 refusal of a key in an `l/` record.
4. RV-V-4 (DE-29): retire `VendorError::ValueUnrepresentable` and its slug (no raise site remains), or name its raise site.
5. RV-V-5: the clippy lint ratchet red on f0fc8452 (`clone_on_copy` after `ApplyKind` became `Copy`, `too_many_arguments` in
   `composer.rs` and `pull.rs`, `collapsible_if` in `vendor_hardlinks.rs`); stale `#[allow]` at `pull.rs` and `report.rs`; unused
   `hex` dependency in `ocx_package` and `which` in `ocx_config`; plan IDs in `ocx_package` comments.
6. RV-V-6 (CI on f0fc8452, `Unit Test (Windows)`, not in the review): `composer::tests::vendor_rows_render_to_the_home_rows`
   red on Windows (`MANPATH` `${installPath}/share/man`: vendor render `content/share/man`, home row `content\share/man`);
   root-caused before a fix. The `SurfaceOut.env` description in `crates/ocx_package/src/report.rs` and the
   `vendor_path_unrepresentable` slug doc (`tasks/vendor.rs`) move here from RV-D-3 (file ownership).

### RV-T — review call 1: acceptance and limits (convergence gap of TS, IN-2)

1. RV-T-1: `test/tests/test_toolchain_env.py` (four cases red on f0fc8452: env rows now carry `package`, DE-19);
   `test_vendor.py::test_launcher_of_a_declared_binary_the_content_lacks_exits_65_naming_it` names a tool the CI runner has
   (`corepack`) — use a name no host has.
2. RV-T-2: `test/SKIP_CEILING` (285 > 282 on f0fc8452), the macOS and Windows ceilings and `test/SUITE_FLOOR` from measured counts.
3. RV-T-3 (S-006 partial): the Windows-only `${installPath}:posix` parity case runs a `.bat` probe; plan IDs leave test comments
   and `test/fixtures/vendor/README.md`; the `hostsh` stderr assertion names the command as its own word.

### RV-D — review call 1: records and docs (convergence gap of DOC)

1. RV-D-1: `guides/vendor.mdx` and `reference/vendor-manifest.md` state 79 for `ocx package vendor` (DE-50) and the launcher's own
   65 (DE-51); `launchers` empty for a platform without a blob (DE-43); the reference page keeps reference shape.
2. RV-D-2: dated 2026-12-02 amendments of `adr_unified_launcher.md` and `adr_vendor_rules_ocx_remote_execution.md` for DE-40…DE-52.
3. RV-D-3: `.claude/rules/subsystem-launcher.md` lookup order ("each extension, then the bare name"; `which` consults the process
   `PATHEXT` on Windows), the `schema` feature sentence after DE-45 (Bazel's `ocx_shim` links `schemars`); `SurfaceOut.env`
   description in `crates/ocx_package/src/report.rs`; the `vendor_path_unrepresentable` slug description; link-flag help text.

### RV-R — review call 1: rules_ocx (Repo `rules_ocx`; convergence gap of RF, RD)

1. RV-R-1 (C-017, S-016 partial): the exit-78 hint in `ocx/private/repo_utils.bzl` names a platform without a build, not only
   managed config; a `run_ocx` case for it. RI's file set gains `docs/extensions.md` (stardoc, stale "schema version 2").

### RV2-V — review call 2: copy budget and skipped hard-link names (convergence gap of RV-V; C-014, S-008, DE-24)

1. RV2-V-1 (RV-V-1 contradicts; class: refusal of a legitimate package, the bound itself stays): `Budget` in
   `crates/ocx_store/src/file_structure/vendor_symlinks.rs:88-96` = 8 x the package's own entry and byte totals, each
   separately, `saturating_mul`; one budget per package as now. Red-first unit tests in that file: (a) a `libfoo.so ->
   libfoo.so.1 -> libfoo.so.1.2.3` chain holding most of the bytes plus `current -> 1.2.3` and `lib64 -> current/lib` copies;
   (b) a directory holding all bytes plus 8 links to it copies, 9 links are refused; (c) 1000 empty files plus 9 links are
   refused on entries. `test_vendor_parity.py::test_vendored_links_follow_link_mode[copy]` goes green with no test edit.
2. RV2-V-2: the refusal texts (`vendor_symlinks.rs:282`, `:307`) say the copies of the package's links exceed 8 times the
   package and name `--symlink-mode keep` or `skip`; the `vendor_path_unrepresentable` slug description (`tasks/vendor.rs`)
   names the copy limit, the cycle and the loop beside dangling and escaping links.
3. RV2-V-3 (DE-24, S-008 contradicts: "every symlink, in every mode, resolves"): under `--hardlink-mode skip` a name that a
   kept symbolic link resolves to is written too (as a copy of the group's first name), so no published link dangles; the
   test `a_symlink_to_a_skipped_hardlink_name_is_not_refused` (`vendor_hardlinks.rs:283-300`) asserts the target exists.
   Record the refinement as a DE row.

### RV2-L — review call 2: launcher tests on macOS (convergence gap of RV-L; mark `hard`; forces act B3)

1. RV2-L-1 (CI red 5): the non-UTF-8 fixtures `crates/ocx_launch/src/lookup.rs:~295-303` and
   `crates/ocx_shim/tests/direct_launch.rs:~801-805` skip where the file system refuses the name (macOS, `EILSEQ`), checked at
   fixture creation, never by swallowing a later failure. Any test edit under `crates/ocx_shim/` or `crates/ocx_launch/` reds the
   recency gate (`build-windows-shims.yml:359`), so act B3 (six blobs, `RECORDED_SHA256`) follows.
2. RV2-L-2 (optional, same round only because B3 is due anyway): the own-record check compares a non-UTF-8 answer as `OsStr`
   (`crates/ocx_shim/src/direct.rs:~1011`); hoist `cwd` and `dirs` out of the Windows probe loop (`lookup.rs:~88`); the loop
   refusal (`crates/ocx_shim/src/core.rs:187`) names the command. Then the size protocol on both targets.

### RV2-G — review call 2: integration gate reds and test honesty (gaps of DE-45, RV-L, RV-T)

1. RV2-G-1 (CI red 1, DE-45): `rustdoc_diagnostics.bzl:35` lets `schema` through to rustdoc (pass the feature, or add it to
   `_UNDOCUMENTED_FEATURES` if `cargo doc` builds it); `rust:doc:ratchet` green in a scratch Bazel run.
2. RV2-G-2 (CI red 4): `crates/ocx_test_support/tests/workspace_structure.rs` pinned residue gains
   `"crates/ocx_launch/tests/lookup.rs": 1` (the test file stays as it is: an edit there is a launcher input).
3. RV2-G-3 (DE-56 item 1 untested on the `ocx exec` side): a `#[cfg(unix)]` test in `crates/ocx_config/src/env.rs` that a
   toolchain record beside a non-UTF-8 `bin-\xff/tool` is `TrampolineRefused`.
4. RV2-G-4 (RV-T-1 partial): `test/tests/test_toolchain_env.py:1146-1153` asserts each row's `package` equals the contributing
   identifier, not only a non-empty string.
5. RV2-G-5 (CI red 3, RV-T-2): `test/SKIP_CEILING` from the per-case JUnit of the next `verify-basic` run (name the three new
   skips of 98003211: 288 vs 285); never raised blind.
6. RV2-G-6 (goal § Emphasis, launcher start time): `hyperfine --warmup 20 --runs 500` of a vendored `l/NAME` (24 packages,
   96 rows, 24 entry points) with launchers built at 9aef8857 and at the fix head, Linux musl, plus `strace -c -f`; rows in the
   Schedule log. Measurement only.

### RV2-D — review call 2: docs and AI config (gap of RV-D, DOC)

1. RV2-D-1 (DE-56, `ocx exec` is an interface): the `exec` long help (`crates/ocx_cli/src/command/exec.rs`, and
   `toolchain_exec.rs` if it carries the lookup text) names the three narrowings; generated reference and `cli.json`/SDK goldens
   regenerate (hub). The finalize commit subject carries them; `!` is the owner's call (deferred).
2. RV2-D-2: `.claude/rules/subsystem-launcher.md:47` adds "a name that already ends in a given extension is the only
   candidate"; `.claude/rules/subsystem-cli-commands.md:82`, `:108` drop `--omit-links` for the three link-mode flags.
3. RV2-D-3: `website/src/content/docs/reference/vendor-manifest.md:80-86` and `guides/vendor.mdx:78` state the `copy` limit
   (8 times the package, summed over its links) and its 65 refusal, after RV2-V-1.

### RV2-R — review call 2: rules_ocx tests (Repo `rules_ocx`; gap of RE, RV-R; S-016 partial)

1. RV2-R-1: plan IDs (`DE-24`, `DE-50`, `DE-4`, `DE-33`) leave the comments of `e2e/rbe/tests/{conftest,test_package_lock,
   test_registry}.py`.
2. RV2-R-2: `test_package_lock.py:~131-134` asserts the 79 line in ocx's own stderr for the requested platform, not anywhere in
   the Bazel output, and restores the resolve-count assertion or says in the commit body why it no longer holds; a hub-tier
   case for `ocx vendor`'s 78 naming the platform.
3. RV2-R-3: `test_registry.py:~81` fixture reads `ENVTPL_HOME` and the file `ENVTPL_CONF` names and the test asserts both.
4. RV2-R-4 (Suggest): the 79 hint in `ocx/private/repo_utils.bzl:~145` carries the same remediation as the 78 hint.
5. RV2-R-5 (rules_ocx CI on b24db6b, `verify-basic` run 46826425965, job `lint`, `task lock:check` exits 65: `agent-config/starlark.md`
   changed since `grimoire.lock` was written, by 6bb4b23): refresh the lock with `ocx exec -g lint -- grim lock` under scratch homes;
   `task lock:check` red before, green after; then the lint task's other steps once.

### RV2-X — review call 2: third dev build and pin (wave 8; after RV2-V, RV2-L + act B3, RV2-G, RV2-R)

1. Act D3 at the fix head; pin `e2e/rbe/ocx-under-test.txt`; rules_ocx unit suite, rig, `e2e/bzlmod`; `RESULTS.md`; evidence.

### RV3-D — review call 3: docs of the hard-link `skip` refinement (gap of DOC; DE-61 contradicts the published text)

1. RV3-D-1: `website/src/content/docs/reference/vendor-manifest.md:83` (`skip` row: "Only the first name of each group is
   written") and `guides/vendor.mdx:78` state DE-61: under `--hardlink-mode skip` a name a kept symbolic link resolves to is
   written too, as its own file. Split the 28-word sentence at `vendor-manifest.md:87` and the Windows sentence of the
   `exec` long help (`crates/ocx_cli/src/command/exec.rs:24-26`, about 38 words) under the 25-word limit. The root `ocx exec`
   help (`toolchain_exec.rs`) names the same lookup narrowings, since it calls the same lookup (Suggest).

### RV3-G — review call 3: env row attribution test (RV2-G-4 partial)

1. RV3-G-1: `test/tests/test_toolchain_env.py:1155-1171` compares the repository part of `package` on `*_HOME` rows only;
   RV2-G-4 asks for the contributing identifier. Compare the full identifier the project lock pins for every fixture row, or
   record the narrowing as a DE row.

## Parallelization

| Pipeline | Repo | Scope | Expected files | Wave | Depends on | Marks | Status |
|---|---|---|---|---|---|---|---|
| CW3 | . | C-001, C-004, contract stubs of C-002…C-014, DE-12, DE-14, DE-17, DE-18, DE-23, DE-30 | DE-30 list; `Cargo.toml`, `Cargo.lock`, `crates/*/Cargo.toml`; `crates/ocx_launch/src/**`; `crates/ocx_package/src/{report.rs,report/**,vendor.rs,vendor/**}`; `crates/ocx_package/src/metadata/env/entry.rs` and every `Entry {` literal; `crates/ocx_cli/src/api/data/{package_inspect,env}.rs` (move); `crates/ocx_cli/src/options/vendor_output.rs`; `crates/ocx_package_manager/src/{tasks/vendor.rs,launcher/direct.rs}` (stub bodies only); `crates/ocx_store/src/` (the `VendoredLinks` signature only); `crates/ocx_schema/src/lib.rs`, `contract/ledger.toml`, `tests/*.rs` (new `$def` test); `crates/ocx_sdkgen/tests/compat_corpus/vendor_manifest_property_*` | 0 | — | | merged (4c6a1876) |
| CW-R3 | rules_ocx | C-015 stub | `ocx/tests/testdata/vendor_manifest_example.{json,bzl}`, `ocx/private/vendor_manifest.bzl` (stub only) | 0 | CW3 | | done, uncommitted (act A1) |
| LK | . | C-002, DE-6, S-014 | `crates/ocx_launch/src/lookup.rs`, `crates/ocx_config/src/env.rs` | 1 | CW3 | | merged (80c488ed) |
| TP | . | C-003, DE-4, DE-5, DE-13 | `crates/ocx_launch/src/template.rs`, `crates/ocx_package/src/metadata/template.rs`, `crates/ocx_package/src/metadata/template/{scanner,render}.rs` | 1 | CW3 | | merged (b3e79bc1) |
| VA | . | C-014, DE-22, DE-24, DE-25, S-008, S-017 | `crates/ocx_store/src/**` except `shims/**`, `shim.rs` and `shim_inputs.sha256` (act B's); `crates/ocx_package_manager/src/tasks/pull.rs` | 1 | CW3 | review | merged (0dda6ee4) |
| TS | . | S-001…S-012, S-017, C-013, DE-9, DE-10, DE-20, DE-33, DE-35 (tests) | `test/tests/test_{vendor,package_vendor,vendor_launcher,vendor_parity,package_inspect_closure,inspect,env}.py`, `test/src/vendor_fixtures.py`, `test/fixtures/vendor/**` | 1 | CW3 | | merged (d8f11142) |
| DOC | . | goal criterion 5; DE-11, DE-20 (documented) | `.claude/rules/subsystem-launcher.md`, `.claude/rules.md`, `AGENTS.md`, `.claude/rules/{arch-principles,subsystem-interface-contract}.md`, the two ADRs, `website/src/content/docs/reference/vendor-manifest.md`, `website/src/content/docs/guides/vendor.mdx` | 1 | CW3 | | merged (5650b733) |
| RA | rules_ocx | C-015, C-016 | `ocx/private/{vendor_manifest,set_repo,set_rules}.bzl`, `ocx/tests/{vendor_manifest,set_repo}_test.bzl`, `ocx/tests/testdata/**`, `scripts/check_ocx_interface.py` | 1 | CW-R3 | | done, uncommitted (act A1/A3) |
| CR | . | C-007, C-008, DE-2, DE-19, S-012 | `crates/ocx_package_manager/src/{composer.rs,tasks/inspect.rs,tasks/common.rs,tasks/resolve.rs}`, `crates/ocx_cli/src/conventions.rs`, `crates/ocx_cli/src/api/data/{package_inspect,env}.rs`, `crates/ocx_package/src/metadata/env/resolver.rs`; run 2 added `crates/ocx_package/src/report.rs` (`EnvEntry.package` only), `crates/ocx_cli/src/command/{env,toolchain_env}.rs` | 2 | TP | | merged (a305911f) |
| LR | . | C-005, C-006, DE-3, DE-5, DE-7, DE-8, DE-15, DE-16, S-005, S-006, S-007, S-013, S-015 | `crates/ocx_launch/src/launch.rs`, `crates/ocx_shim/**`, `scripts/launcher_blob_check.sh` | 2 | LK, TP | hard | merged (845a4a30; LR-5 for DE-46/DE-47 merged ce2a3346) |
| RF | rules_ocx | C-017 | `ocx/private/{facts,hub}.bzl`, `ocx/extensions.bzl`, `ocx/tests/{facts,hub}_test.bzl` | 2 | RA | | done, uncommitted (act A3) |
| RD | rules_ocx | docs of C-015…C-017 | `AGENTS.md`, `.agents/adr/**`, `docs/concepts/**`, `README.md`, `CONTRIBUTING.md`, `agent-config/**` | 2 | RA | | done, uncommitted (act A3) |
| VT | . | C-010, C-011, C-012, C-013, DE-9, DE-21, DE-26…DE-29, DE-33, DE-35, S-009, S-010, S-011 | `crates/ocx_package_manager/src/{tasks/vendor.rs,launcher/direct.rs,lib.rs}`, `crates/ocx_index/src/{store.rs,lib.rs,chained_index.rs}`, `crates/ocx_cli/src/{app/context.rs,command/vendor.rs,command/package_vendor.rs,command.rs,command/package.rs,api/data/vendor.rs}`; run 2 added the old-shape record fixtures in `crates/ocx_package_manager/src/{launcher/generate.rs,tasks/render_toolchain.rs}` (tests only); for DE-42 `crates/ocx_package_manager/src/report.rs` (new) and `crates/ocx_cli/src/{api/data/package_inspect.rs,api/data/env.rs,conventions.rs}` plus their callers in `ocx_cli` | 3 | CR, VA, LR | hard | merged (57625832) |
| IN | . | hub files; goal criteria 1-3, 6 evidence | § Hub files; evidence | 4 | VT, TS, DOC (+ act B for IN-2) | | IN-1, IN-2, IN-3 done (74ce2667, 6f988115, e7740baf); `task verify:mark` not run |
| RE | rules_ocx | S-016 | `e2e/**` | 4 | RF (+ act D1) | | done, uncommitted (act A3) |
| RI | rules_ocx | hub files of rules_ocx | `MODULE.bazel.lock`, `examples/**/MODULE.bazel.lock`, `docs/defs.md`, `docs/extensions.md`; `e2e/**` fixes the rig shows | 5 | RE, RD, RV-R | | done, uncommitted (act A3); one rig case due at D2 |
| X3 | . + rules_ocx | goal criterion 4 | `e2e/rbe/ocx-under-test.txt`; evidence | 6 | IN, RI (+ act D2) | | done against D2, uncommitted (act A5) |
| RV-L | . | C-002, C-005, C-006, DE-7, DE-47, DE-53…DE-55 (review call 1 gaps) | `crates/ocx_shim/**`, `crates/ocx_launch/**` (then act B: `crates/ocx_store/src/shims/**`, `shim.rs` rows, `shim_inputs.sha256`) | 5 | LR, LK, IN | hard | merged (54beda87); act B2 due |
| RV-V | . | C-014, DE-24, DE-29, DE-49 (review call 1 gaps) | `crates/ocx_store/src/file_structure/{vendor_symlinks,vendor_hardlinks}.rs`, `crates/ocx_package_manager/src/{tasks/pull.rs,tasks/vendor.rs,composer.rs,report.rs}`, `crates/ocx_package/{Cargo.toml,src/report.rs,src/metadata/env/modifier.rs,tests/dependency_row.rs}`, `crates/ocx_config/Cargo.toml`, `crates/ocx_cli/src/{api/data/status.rs,command/patch_test.rs}`, `crates/ocx_project/src/env.rs`, `crates/ocx_shell/src/shell/reconcile/plan.rs`, `crates/ocx_cli/src/exit/ocx_package_manager.rs` (DE-29 test row), hub files if DE-29 retires the slug (orchestrator) | 5 | VA, VT, IN | | merged (981c9b1f; hub files 23063d93) |
| RV-T | . | S-006, IN-2 (review call 1 gaps) | `test/tests/{test_toolchain_env,test_vendor,test_vendor_parity,test_package_vendor,test_vendor_launcher}.py`, `test/fixtures/vendor/README.md`, `test/src/vendor_fixtures.py`, `test/SUITE_FLOOR`, `test/SKIP_CEILING`, `test/limits/**` | 5 | TS, IN | | merged (f1304388) |
| RV-D | . | goal criterion 5 (review call 1 gaps) | the two ADRs, `website/src/content/docs/{guides/vendor.mdx,reference/vendor-manifest.md}`, `.claude/rules/subsystem-launcher.md`, `crates/ocx_cli/src/options/vendor_output.rs` (the slug's doc block and `SurfaceOut.env` moved to RV-V) | 5 | DOC, IN | | merged (e3ab905d) |
| RV-R | rules_ocx | C-017, S-016 (review call 1 gaps) | `ocx/private/repo_utils.bzl`, `ocx/tests/**` | 3 | RF, RD | | done, uncommitted (act A3) |
| RL | rules_ocx | rules_ocx CI `lint` red on de5c8cc (run 46816297870): three buildifier findings (convergence gap of RA, RF) | `ocx/private/{vendor_manifest,set_repo}.bzl`, `ocx/tests/set_repo_test.bzl` | 6 | RI | | done, uncommitted (act A5) |
| RV2-V | . | C-014, S-008, DE-24 (review call 2: copy budget contradicts, dangling link under hard-link skip) | `crates/ocx_store/src/file_structure/{vendor_symlinks,vendor_hardlinks}.rs`, `crates/ocx_package_manager/src/tasks/{pull,vendor}.rs` | 7 | RV-V | | merged (318141e4, f47739ae) |
| RV2-L | . | CI red 5 (macOS non-UTF-8 fixtures); optional launcher Suggests | `crates/ocx_launch/src/lookup.rs`, `crates/ocx_shim/{src/direct.rs,src/core.rs,tests/direct_launch.rs}` (then act B3: `crates/ocx_store/src/shims/**`, `shim.rs` rows, `shim_inputs.sha256`) | 7 | RV-L | hard | merged (d92085da; L-2 left out, DE-60) |
| RV2-G | . | CI reds 1, 3, 4; DE-56 item 1 test; RV-T-1; start-time measurement | `rustdoc_diagnostics.bzl`, `crates/ocx_test_support/tests/workspace_structure.rs`, `crates/ocx_config/src/env.rs` (tests), `test/tests/test_toolchain_env.py`, `test/SKIP_CEILING` | 7 | RV-T, RV-L | | merged (541936de, 3d89a04c, e57c785a; G-5 no change, DE-59) |
| RV2-D | . | DE-56 docs; RV-D-3; DOC (`--omit-links` rows); copy limit docs | `crates/ocx_cli/src/command/{exec,toolchain_exec}.rs` (help text), `.claude/rules/{subsystem-launcher,subsystem-cli-commands}.md`, `website/src/content/docs/{reference/vendor-manifest.md,guides/vendor.mdx}`; hub regeneration by the orchestrator | 7 | RV-D, RV2-V (D-3 only) | | merged (d5b4fe26, be09f8ae) |
| RV2-R | rules_ocx | S-016 partial; RE test honesty | `e2e/rbe/tests/{conftest,test_package_lock,test_registry}.py`, `ocx/private/repo_utils.bzl`, `ocx/tests/repo_utils_test.bzl` | 7 | RV-R, RE, RL | | done, committed and pushed by act A6 (d807ab2, 37e2ed4, 484faa0); R-3 tool read of the conf file done in RV2-X (`e2e/rbe/fixtures/seed.py` added) |
| RV2-X | . + rules_ocx | goal criterion 4 at the final head | `e2e/rbe/ocx-under-test.txt`, `e2e/rbe/RESULTS.md`, `e2e/rbe/fixtures/seed.py`, `e2e/rbe/tests/test_registry.py`; evidence | 8 | RV2-V, RV2-L (+ act B3), RV2-G, RV2-D, RV2-R (+ act D3) | | done against D3, uncommitted in rules_ocx (act A7) |
| RV3-D | . | DOC, DE-61, goal criterion 5 (review call 3: published `skip` text contradicts DE-61; two sentences over 25 words) | `website/src/content/docs/{reference/vendor-manifest.md,guides/vendor.mdx}`, `crates/ocx_cli/src/command/exec.rs` (help text; hub regeneration if it reaches a golden) | 9 | RV2-V, RV2-D | | merged (09aad01a; fourth cycle; root `exec` help unchanged, DE-63) |
| RV3-G | . | RV2-G-4 partial (review call 3); issue 812 items 1-3 | `test/tests/test_toolchain_env.py`, `crates/ocx_store/src/file_structure/vendor_hardlinks.rs` (tests only) | 9 | RV2-G | | merged (7c858545; fourth cycle) |

DE-31, DE-32 and DE-34 are rules of the run, not deliverables; DE-1 is this file.

```mermaid
graph TD
  subgraph W0
    CW3
    CWR3[CW-R3]
  end
  subgraph W1
    LK
    TP
    VA
    TS
    DOC
    RA
  end
  subgraph W2
    CR
    LR
    RF
    RD
  end
  subgraph W3
    VT
  end
  subgraph W4
    IN
    RE
  end
  subgraph W5
    RI
  end
  subgraph W6
    X3
  end
  CW3 --> CWR3
  CW3 --> LK & TP & VA & TS & DOC
  CWR3 --> RA
  TP --> CR
  LK --> LR
  TP --> LR
  RA --> RF
  RA --> RD
  CR --> VT
  VA --> VT
  LR --> VT
  VT --> IN
  TS --> IN
  DOC --> IN
  RF --> RE
  RE --> RI
  RD --> RI
  IN --> X3
  RI --> X3
  LR -. acts A2, B .-> IN
  VT -. act D1 .-> RE
  IN -. act D2 .-> X3
```

**Critical path:** CW3 → TP → LR → VT → act D1 (after act B, whose CI round A2 → B starts once LR merges and runs beside VT) → RE → RI
→ act D2 → X3. The A2 → B chain holds one CI round; when it outlasts VT, it is the critical link.
**Shippable after wave:** 2 — the shared lookup and template core with `ocx exec` unchanged and the launcher reading the new record.
`ocx vendor` is non-functional on the branch from CW3.3c (stub bodies) until VT (wave 3) merges.
LR and VT are not split further: each is one contract (the record's reader; the vendor task's writer) whose steps share one file.

## Hub files (regenerated by IN only)

ocx: `crates/ocx_schema/tests/golden/{cli,cli-schema,reports,errors,vendor-manifest}.json`, `crates/ocx_sdkgen/tests/golden/rust/**`,
`website/src/content/docs/reference/command-line/**` and `reference/exit-codes.md` (`task website:reference:generate`),
`crates/ocx_cli/src/exit/detail_rows.txt` if DE-29 retires the slug, `test/SUITE_FLOOR`, `test/limits/**`, `crates/TEST_TARGET_MAP.toml`
case counts, `MODULE.bazel.lock` if `bazel mod deps --lockfile_mode=error` reds. `crates/ocx_schema/contract/baseline/**` is never
edited. `Cargo.lock` belongs to CW3. `crates/ocx_store/src/shims/**`, `RECORDED_SHA256` rows in `shim.rs`, and
`crates/ocx_store/src/shim_inputs.sha256` belong to act B only. rules_ocx: RI's files.

## Hand-backs for the meta-orchestrator (in order; never a worker's)

- **A1** — after CW-R3: commit the rules_ocx CW-R3 files on `hex/bazel-rbe-rules-ocx` (no push).
- **A2** — after LK, TP and LR merge: push `hex/bazel-rbe-rules-ocx` (PR 784). `build-windows-shims.yml` builds six artifacts and its
  size gate reads them (goal criterion 1 evidence: all six ≤ 655,360 bytes); recency and digest gates are red by design.
- **B** — the launcher binary round (earlier plan § Run 2, act B): six artifacts into `crates/ocx_store/src/shims/` (mode 100755),
  `RECORDED_SHA256` rows, `python3 scripts/shim_inputs.py --print > crates/ocx_store/src/shim_inputs.sha256`, commit
  `build(shim): …`, push; watch `build-windows-shims.yml` and `launcher-blobs.yml` green. Then IN-2 may run.
- **D1** — after VT and B merge: dispatch `release.yml` with `mode=dev` on the branch; hand the identifier and digest to RE and RI.
- **A3** — after RI (RD's and RA/RF's files included): commit and push the rules_ocx branch (PR 36 stays a draft); its CI runs against D1.
- **A4** — after IN: push ocx; watch the pull request's checks; rerun an infrastructure red once.
- **D2** — after the last review/execute cycle: `release.yml` `mode=dev` at the final ocx head; hand to X3.
- **A5** — after X3: commit and push rules_ocx; dispatch its verification workflows (granted).
- **A7** — after RV2-X: commit and push the rules_ocx files `e2e/rbe/ocx-under-test.txt`, `e2e/rbe/RESULTS.md`,
  `e2e/rbe/fixtures/seed.py`, `e2e/rbe/tests/test_registry.py`; rules_ocx CI then runs against D3.
- **I1** — open the follow-up issue for credential and state removal (goal criterion 6), from the source's § "Environment a launcher
  sees; credentials and state" and its docket; add the two "not checked" items on nested signing and travelling flags.
- **I2** — open a follow-up issue: a Windows host vendoring Linux content loses the exec bit of undeclared executables.
- **I3** — open a follow-up issue: vendored launchers do not apply `ocx.toml` `[env]` (DE-20), for the owner's ruling.
- **M1** — `task satellite:verify` writes a git worktree into ocx-mirror; no grant covers it. Run it under a grant or skip it with
  DE-31's evidence.
- **M2** — if stardoc fails in the rules_ocx worktree, regenerate `docs/defs.md` in a checkout where it builds.
- **W1** — the Windows acceptance row (S-002 parity case) runs only in `deep-repo.yml`; the brief forbids that dispatch. A skip of
  S-002 on Linux is never counted as a pass. Decide whether goal criterion 1 takes DE-32's evidence for Windows (the C-002 table's
  `PATHEXT`/batch rows, which also run on Linux through the `windows: bool` table, `tests/batch_spawn.rs` under `unit-native
  (windows-latest)`, and the six `launcher-blobs.yml` legs), or ask the owner for the deep run.

## Goal coverage

| Goal criterion | Delivered by | Evidence produced by |
|---|---|---|
| 1 Launchers match `ocx exec` | LK, TP, LR, VT, TS-4 | IN-2 parity run; IN-3 record; act A2/B `build-windows-shims` run; LK-2 commit |
| 2 Manifest follows the inspect report | CW3.3a-c, CW3.5, CR, VT, TS-2 | IN-1 v1 golden and the ledger-entry deletion (DE-14 says why no entry remains); IN-3 comparison; C-010.4 test |
| 3 Link-mode flags | CW3.3c (C-011), VA, VT-3, TS-2 | IN-1 generated reference; IN-2 acceptance; IN-3 manifest |
| 4 rules_ocx follows | CW-R3, RA, RF, RD, RE, RI | X3-1 against D2; RV2-X against D3 |
| 5 Records, docs, AI config | DOC | DOC commits; `task claude:tests` |
| 6 Follow-up issue | DE-35 | act I1; IN-3 diff and VT-2's `unset == unset_keys()` test |
| 7-9 (DONE block only) | — | meta-orchestrator |

## Open questions

None open. The one point that needs an act outside this run's grants is W1.

## Review record

/hex-plan high, 2026-12-01, plan-artifact scope, one round plus one re-validation.

- **reviewer:spec** (standard): approve with fixes. Fixed: 3 Block (VT depended on CR and VA but needs LR's `validate`; RE sat in
  wave 2 while waiting for act D1, now RD wave 2 and RE wave 4; S-013 had no scope or test), and the Warn findings (named tests for
  C-004, C-013, DE-9, DE-10, DE-20, DE-21, DE-33; DE IDs into Scope cells; signatures for C-007, C-014, C-009; observable C-017; goal
  criterion 2 ledger note; RF after RA with RA owning the fixtures; VA excludes act B's files; TS modules named; CW3.3 and TS split;
  S-002 skip never counted as a pass). Suggestions taken: two-chain critical path, `cargo tree` schemars check, IN-3 lookup grep.
- **reviewer:security** (deep, `hex.md › Preferences`): needs work. Fixed: B1 (launcher lookup loop: trampoline predicate moved into
  `ocx_launch::lookup`, running-image refusal), B2 (symlink containment physical per hop, cycle and size ceilings), B3 (hard-link
  `keep` never shares a store inode), W2-W7 (child-environment `PATH` with key fold, record validation gaps, `${` re-escape after
  `${self.env.KEY}`, `keep` links contained, DE-35 for credential removal, case-insensitive reserved names in rules_ocx), S2, S3.
  W1 (relative `PATH` entries and `~` resolved as `ocx exec` resolves them) is kept for parity, pinned by tests and documented.
- **Re-validation** (spec, standard): approve; four nits fixed (error-taxonomy wording, the "shippable" line, an acceptance case for
  the running-image refusal, VT-3's file boundary).
- **Deferred to the owner:** security S1 — a stderr note at vendor time for a `binaries` claim the content lacks (DE-9 rests on a
  "Claude" position).
- Cross-model review: off (tier baseline; no new one-way door).

## Schedule log

- 2026-12-01, /hex-execute run 1. CW3.1 landed on the CW3 branch (9625a91b, rename; shim input digest unchanged). CW3.3b runs
  before CW3.3a while the CW3.2 size spike measures: the report move takes every wire type into `ocx_package::report`, and
  CW3.3a (which adds `which`, so it waits on the measurement) relocates `EnvVarAttribution` and the name row into `ocx_launch`.
  Size toolchain: zig 0.16.0 (PyPI `ziglang`) and cargo-zigbuild 0.22.3, both in the run's scratch.
- 2026-12-02, run 1. LK-2 size row: x86_64-unknown-linux-musl 499,040 B at the LK tip (lookup not yet reachable from the launcher).
  rules_ocx after RA/RF: `bazel test //ocx/tests/...` 118-119/119 green in scratch; the unmodified tree fails analysis until RI re-locks
  `MODULE.bazel.lock` for fact `v` 3 with an `ocx` ≥ 0.6.8 (D1). The orchestrator removed the dead `expected_available_platforms`
  attr from `set_repo.bzl` after RF.
- 2026-12-02, run 1. CW3.2 size spike: x86_64-pc-windows-gnullvm 582,144 B (committed 546,816), x86_64-unknown-linux-musl
  548,448 B (committed 510,272); old code paths kept, so an upper bound; gate 622,592 passed. CW3.3b landed (8cdffc59). Two CW3.3a
  workers stalled mid-edit in `vea-cw3`; the orchestrator finished CW3.3a inline on a fresh branch `hex/bazel-rbe-rules-ocx--cw3x`
  from 8cdffc59 (1da5c70c), which replaces `--cw3` as the contract-wave branch; `--cw3` and `vea-cw3` are abandoned.
- 2026-12-02, /hex-execute run 2 (a fresh sub-orchestrator after the first froze). TP-2 finished inline: three keep-mode tests
  added, `cargo test -p ocx_package` 1059 passed; c1036025; TP merged (b3e79bc1), `cargo check --workspace --all-targets --locked`
  green. DE-39 recorded. LR and CR worktrees created from b3e79bc1. Workers in this run carry the no-heredoc rule at the top of
  `brief_common.md` (every frozen agent's last call was a Bash command with file content).
- 2026-12-02, run 2. TS-4 finished (03b5a321; parity module 16 failed, 4 skipped against the stub build, red as expected) and
  TS-5 (39fb5af9; launcher 2 failed 9 errors, env/inspect/closure 1 new failure each); TS merged (d8f11142). LR-1 landed on the LR
  branch (ad6c84f4, `cargo test -p ocx_launch` green); its open question became DE-40. rules_ocx: six stale "schema version 2"
  strings in `versions.bzl`, `download.bzl`, `extensions.bzl` fixed to 1; its unit suite cannot run until the branch `ocx`
  vendors (the stub exits 101 inside the module extension), so it reruns after VT against a fresh build.
- 2026-12-02, run 2. CR merged (a305911f): CR-1 318b6903, `EnvScope::Vendor` removed (bfc16b5a; `ComposePaths::vendor` kept,
  `compose_vendor` calls it), CR-2 ae6c2a0c + b4eaaa5b (two test literals outside CR's set gained `package: None`:
  `command/self_group/activate.rs`, `ocx_package/tests/vendor_example.rs`). `cargo test -p ocx_package_manager -p ocx`: ocx 1892
  passed; ocx_package_manager 1628 passed, 9 red on the `launch.rs` validate stub (LR implements it). Reports schema vs golden in
  scratch: exactly `value` and `package` added. Post-merge `cargo check --workspace --all-targets --locked` green. LR-3 landed
  (f7a548c3); its security question became DE-41.
- 2026-12-02, run 2. LR merged (845a4a30): LR-1 ad6c84f4, DE-40 d232c6e7, LR-2 a6a4e61e, LR-3 f7a548c3, DE-41 f7a93560, and
  b1def848 (orchestrator: `peek_kind` read only 64 KiB, so a direct record of a closure past ~45 packages hid its kind from the
  DE-41 refusal; bound is now the 1 MiB record ceiling, `MAX_PEEK_BYTES` removed). LR-4 size rows (rustc 1.95.0, zig 0.16.0,
  cargo-zigbuild 0.22.3, `task rust:shim:build` command line, LR tip before b1def848, which changes a constant only):
  x86_64-pc-windows-gnullvm 593,920 B, x86_64-unknown-linux-musl 561,656 B; budget 655,360; `cargo tree -p ocx_shim -e features`
  holds no `schemars`. Record decode+validate, 24 packages / 96 rows / 24 entry points: old shape 11,535 B 73.5 µs, new shape
  33,801 B 184.7 µs. `cargo test -p ocx_launch -p ocx_shim -p ocx_config` green; post-merge `cargo check --workspace
  --all-targets --locked` green; `cargo test -p ocx_package_manager` 1634 passed, 3 red on old-shape record fixtures in
  `launcher/generate.rs` and `tasks/render_toolchain.rs` (moved into VT's set). LK, TP and LR merged: A2 due.
- 2026-12-02, run 2. A2 sent (b3bbc448). On the meta-orchestrator's request origin/main (082c6764) merged into the feature branch
  (3cd756b9; SKIP_CEILING macOS 535/559/542 → 566, Windows 1873/1898/1928 → 1953; shim inputs digest unchanged; `cargo check`
  green); A2b sent. VT-1 first half landed on the VT branch (83423547: DE-28/C-013 removals; `cargo test -p ocx_package -p
  ocx_index` green); its boundary stop and launcher question became DE-42 and DE-43. Lesson: a cargo target dir shared by two
  checkouts of the workspace gives false results (dep-info paths); every check runs in the worktree that owns its target.
- 2026-12-02, run 2. CI on 3cd756b9 folded in. G1: DE-45 (2e75b39f); the scratch Bazel build (`--ignore_all_rc_files`, scratch
  output root, `OCX_HOME`/`HOME` in scratch) of `//crates/ocx_launch/...`, `//crates/ocx_package:ocx_package` and
  `//crates/ocx_schema:schemas` green (6 targets). The run's Bazel form is `ocx exec bazel -- bazel --ignore_all_rc_files …`; the
  bare `ocx exec bazel -- --ignore_all_rc_files` does not resolve. `workspace_structure_isolated`: `VendorLinkError` had no
  boundary row (bfa55775; `cargo test -p ocx_test_support --test workspace_structure` 49 passed). `compat_gate`: the
  `vendor-manifest` golden is still at `schema_version` 2 against baseline 1, which IN-1's v1 golden closes; `shared_defs`
  (C-010.4) is red the same way until VT's manifest and IN-1's golden. G2: reference shape and real-package lints (1a9f484c),
  LEN-03 (61e79432), bare IDs in this series' tests (90ab2582); lint tier 820 passed (pytest direct with scratch homes; `task
  test:lint:structure` itself not run, `uv` is a launcher bound to the real home).
- 2026-12-02, run 2. VT-2 a2f41fa0 (`cargo test -p ocx_package_manager` 1659 passed); its questions became DE-46…DE-49. LR-5
  (5744dd89, merged ce2a3346; `ocx_launch` 174 and `ocx_shim` 208 tests green, each new case red first) for DE-46/DE-47; sizes
  x86_64-unknown-linux-musl 563,624 B, x86_64-pc-windows-gnullvm 595,456 B (budget 655,360). VT-3: 5e25160f (dead vendor token
  root), 22535b71 (CLI help, flags tests); `cargo test -p ocx_package_manager -p ocx_package -p ocx_index -p ocx` green; its DE-27
  trace became DE-50. VT merged (57625832); the DE-46 stopgap removed (e0b5d817); DE-50 test (6e2f3f88). Shim workflow gate
  locally: `cargo nextest run -p ocx_shim -p ocx_store -p ocx_package_manager -p ocx_launch --locked` 2456 passed, 2 skipped;
  shim inputs digest `ac636f50…7618`. A2c sent (6e2f3f88). VT-3's smoke: a vendored `l/shfmt` exits 78 on the old embedded
  launcher ("unknown field `platform`"), which act B's blobs replace.
- 2026-12-02, run 2. IN-1 74ce2667 (goldens, Rust SDK golden, generated reference; compat gate green with no ledger entry;
  `cargo test -p ocx_schema -p ocx_sdkgen` green). Scratch `bazel test //crates/...` 81 of 81; `bazel_test_floor.py` all 57 targets
  at or above `TEST_TARGET_MAP.toml`, so no map change. M1: `task satellite:verify` against a scratch clone of ocx-mirror green
  (build and closure). Act B merged (6dfbe383; shim inputs `ac636f50…` unchanged); the blob check's direct record moved to the
  entry-point shape (75a537ee; x86_64 musl blob 9 of 9); B sent (75a537ee). E2E: vendored `l/shfmt` starts, also after a move.
  rules_ocx unit suite against the post-B branch `ocx`: 120 of 120. IN-2: 6f988115 and e7740baf (test-only); the nine modules
  220 passed, 10 skipped; DE-51 and DE-52 recorded. IN-3 evidence in the run's scratch (`in/evidence_in3.md`).
- 2026-12-02, /hex-execute run 3 (review-fix pass 1, outer cycle 2 of 3). CI on f0fc8452 (`verify-basic` 46808397622) read in
  full: beside the review's list, `Unit Test (Windows)` is red in `ocx_shim:batch_spawn` (6 of 8, fixtures key `command` on a
  record with no declaring package) and `composer::tests::vendor_rows_render_to_the_home_rows` (separator mix), now RV-L-6 and
  RV-V-6. Linux merged: 4842 cases, 285 skipped (ceiling 282). macOS and Windows smoke merged green. DE-53…DE-55 recorded.
  Pipelines RV-L, RV-V, RV-T, RV-D from c1d61e83; RV-R in the rules_ocx worktree. Act D1 arrived
  (`ghcr.io/ocx-sh/dev/cli:0.6.8-pr784_20261202041458`, built from f0fc8452, index `sha256:94e360f1…51e0`): RE started beside
  RV-R (disjoint files: `e2e/**` vs `ocx/private/repo_utils.bzl`, `ocx/tests/**`).
- 2026-12-02, run 3. RV-R done (hints 78 and 79 name the platform without a build; hint table test red with a broken
  expectation and green with the edit, scratch copy, 120 of 120, branch `ocx` as `OCX_INSTALL_BINARY`). RE done (pin to D1 in
  `e2e/rbe/ocx-under-test.txt` only; fault injectors and tests to the report-shaped manifest; collect 58, rig not run). RV-T
  merged (f1304388: env rows assert `package`, an absent tool name, the batch probe, `SUITE_FLOOR` 4842, `SKIP_CEILING` 285;
  three of the 285 skips are the Windows-only parity cases; macOS/Windows full ceilings due after a deep run). RI started.
- 2026-12-02, run 3. RV-D merged (e3ab905d); AI-config tests (`test_ai_config.py test_hooks.py test_workflows.py`, scratch
  homes) 30 failed / 669 passed before and after the merge, the same 30 (telemetry gate attributes, workflow canaries, one
  commit-msg call site: they need the real home's tools), so RV-D adds none. RV-L merged (54beda87): each loop of DE-53 ran
  until killed before the fix and exits 78 after it; hard-linked copy started after DE-54; Unix non-UTF-8 command path starts
  (and `sibling_record_kind` now sees a non-UTF-8 candidate, so a toolchain trampoline there is refused in `ocx exec` too);
  DE-55 and the batch fixtures are Windows-only (compiled and clippy-clean for gnullvm, run in CI); RV-L-4 and RV-L-5 done.
  Size rows (shim profile, zig 0.16.0, cargo-zigbuild 0.22.3): x86_64-pc-windows-gnullvm 597,504 B (+2,048 on LR-5),
  x86_64-unknown-linux-musl 565,496 B (+1,872); budget 655,360. `scripts/shim_inputs.py --print` still `ac636f50…7618`: it
  hashes the dependency closure and tool pins, not source, so the blob re-cut (act B2) is due on source change alone.
  Post-merge `cargo check --workspace --all-targets --locked` green.
- 2026-12-02, run 3. RV-L security re-check (opus, read-only): Warn ×2, Suggest ×1, no Block; the depth guard holds (counter
  read before `unset`, written after every `env` row, Windows key fold, every start path). The two Warns became DE-56 and the
  `PATHEXT` entry filter (b9eb2dee, test red first), the Suggest DE-57 (recorded, not changed). RV-V merged (981c9b1f): one copy
  budget per package (red first), `--hardlink-mode skip` after containment (red first), DE-49 as decided (red first),
  `vendor_value_unrepresentable` retired (200 `DataError` slugs remain), the nine ratchet keys of f0fc8452 cleared, `hex` and
  `which` edges dropped from `Cargo.lock`; RV-V-6 root cause: the home row joins a relative `path` value to the package with
  the native separator, the vendor row keeps the author's `/` after `${installPath}`; both name one file and DE-5 holds, so
  the test folds separators on that row only (Windows: CI only). Shim inputs digest after the merge still `ac636f50…7618`.
  Hub files (23063d93): goldens `cli`, `errors`, `reports`, `vendor-manifest`, the Rust SDK golden (from `--contract` on the
  new goldens), generated reference, `detail_rows.txt`; the compat gate asked for two `doc` ledger entries
  (`EnvVarAttribution`, `SurfaceOut.env` rewordings), which bump nothing. `cargo test -p ocx_schema -p ocx_sdkgen` 274 passed
  (`SDK_TEST_OCX_BINARY` set); `cargo test -p ocx --lib exit` 344 passed. Docs: f033ae38 (entry-points page dropped the
  removed vendor token).
- 2026-12-02, run 3. Gate at bec48347 before A2d: `cargo nextest run -p ocx_shim -p ocx_store -p ocx_package_manager -p
  ocx_launch --locked` 2474 passed, 2 skipped; `cargo check --workspace --all-targets --locked` and `cargo fmt --all -- --check`
  green; a cargo clippy proxy (`--workspace --all-targets -- -W unreachable_pub --cap-lints warn`, keyed `<file>::<lint>`
  against `clippy-warn-baseline.json`) read 39 keys, none above baseline, and is red against an empty baseline; the Bazel
  `rust:clippy:check` action itself not run. Sizes at bec48347: gnullvm 597,504 B, musl 565,496 B. A2d sent. RI done (rules_ocx,
  uncommitted): `MODULE.bazel.lock` re-locked (one fact line, `v` 2 → 3, `available_platforms` gone; `--lockfile_mode=error`
  green), unit suite 120 of 120 with D1 as `OCX_INSTALL_BINARY`, `docs/defs.md` and `docs/extensions.md` regenerated by stardoc
  in a scratch copy (M2 not needed), rig against D1 55 passed / 3 failed: two e2e cases fixed (the removed vendor token, the
  dangling-symlink refusal; filtered re-run green), `test_entry_point_without_ocx` red on D1 because the vendor output
  hard-links `l/NAME` and `e/NAME` and D1 refuses by file identity — DE-54 (81d251e1) fixes it, due at D2.
- 2026-12-02, /hex-execute run 4 (X3, plus RL and EV; head 98003211, act B2 and A3 landed). RL done in the rules_ocx
  worktree, uncommitted: `parse_manifest`/`read_manifest` lose the unused `index_name` parameter (and its one caller in
  `set_repo.bzl`), the dead test helper `_mutated` goes from `set_repo_test.bzl` (every test impl there is registered; its
  callers left with the walk-based design), the continuation line is re-indented. `task buildifier:check` (scratch homes) red
  before the indent fix, green after; `ci:lint`'s other steps green (hawkeye, `dist:check`, `guard:check`, `guard:test`,
  bump guards 45/45, `ocx_under_test.sh --guard` and its test) with `/usr/bin` first on `PATH` (the `python3` on `PATH` is
  the real home's toolchain trampoline); lychee red only on `https://ocx.sh/` (this host's `/etc/hosts` override).
- 2026-12-02, run 4. Act D2 arrived (`ghcr.io/ocx-sh/dev/cli:0.6.8-pr784_20261202052644`, index
  `sha256:751e0a5b…6997`, built from 98003211); the meta-orchestrator committed RL as rules_ocx 0ec1a95. X3-1: pin moved to D2
  in `e2e/rbe/ocx-under-test.txt` (uncommitted); D2 pulled signature-verified into the run's scratch (`ocx version`
  `0.6.8-pr784+20261202052644`). rules_ocx unit suite against D2 120 of 120 executed (`--nocache_test_results`);
  `e2e/bzlmod` `build //...` green (its `ocx_tool` repository fetched with the D2 binary). EV: acceptance with the D2 binary
  (`test/.venv` pytest, `OCX_COMMAND`, `OCX_TEST_RELEASE_BINARY=1`, scratch homes) over `test_vendor_parity`, `test_vendor`,
  `test_package_vendor`: 98 passed, 1 failed, 4 skipped. The red is an ocx defect, reported and not fixed:
  `test_vendored_links_follow_link_mode[copy]` exits 65 "its copy is larger than the package" — the shared copy budget of
  RV-V-1 (dc6db372, `vendor_symlinks.rs` `Budget`) starts at the package's own totals, so links covering most of a
  small package exceed it. AI-config tests (direct pytest, scratch homes) 699 passed, 21 skipped.
- 2026-12-02, run 4. X3-1 done: the rig against D2 (compose project `vea-x3`, Buildbarn) 58 passed,
  `test_entry_point_without_ocx` included; project removed, this run's Bazel servers shut down. `e2e/rbe/RESULTS.md` moved to
  the D2 numbers (uncommitted). EV written to the run's scratch (`x3/evidence.md`): a live vendored set from a scratch zot with
  the D2 binary; its `--manifest-only` manifest is byte-identical to `package inspect --resolve --closure` (the report root
  carries `schema_version` 1 too); the full manifest differs from it in `vendor` and the DE-52 cold-cache index size only.
  Finding outside scope: `.claude/rules/subsystem-cli-commands.md:82`, `:108` still list `--omit-links`.
- 2026-12-02, /hex-execute run 5 (review-fix pass 2, outer cycle 3 of 3, from 14b0a671). Stage 1: RV2-L-1 fba57fbe (skip on
  `EILSEQ` at fixture creation; Linux: both cases run, no skip line, a forced `EILSEQ` skips and a forced `EACCES` fails),
  RV2-G-2 541936de (red, then 49 passed), RV2-G-1 3d89a04c (DE-58: scratch Bazel 9.2.0, red on `//crates/ocx_launch`, then
  `//crates/...` built and the ratchet read 61 diagnostics within baseline after one hidden entry was fixed), RV2-V-1
  f19fc156 (tests a, b red first; c passed before and after, it pins the entry bound), RV2-G-5 DE-59, RV2-L-2 DE-60.
  `cargo nextest run -p ocx_shim -p ocx_store -p ocx_package_manager -p ocx_launch -p ocx_test_support` 2584 passed;
  `test_vendored_links_follow_link_mode` 3 passed with the branch `ocx`. B3 ready sent at 93413fe3 (inputs digest
  `ac636f50…7618`); nothing under `crates/ocx_shim/` or `crates/ocx_launch/` changed after it.
- 2026-12-02, run 5, stage 2. RV2-V-2 70b08316, RV2-V-3 6414f4d3 (DE-61), RV2-G-3 54513a2a, RV2-G-4 027690cb then b1b0b0d9
  (repository equality), RV2-D-1/3 41e863a5, 380282df, d7094b1c, RV2-D-2 cfb7a19d; hubs be09f8ae (the exec long help is in
  neither `cli.json` nor the command reference). RV2-G-6 start time, Linux musl `l/p00` of 24 packages, 96 rows, 24 entry
  points, child `#!/bin/sh` exiting 0, 600 starts per series after 20 warm-up, load 8-10 (other agents building): 9aef8857
  blob median 3131.9 / 3129.8 µs, p95 8378.6 / 7433.2 µs; fix-head blob (98003211 cut, unchanged launcher sources) median
  3086.5 / 2990.9 µs, p95 7929.7 / 8461.5 µs; difference within run-to-run noise. `strace -c -f`: 324 vs 314 syscalls, same
  top five. Inner review (spec, quality, opus containment): no Block; fixed the RV2-G-4 equality, a Linux test for the
  canonical-root match and two hard-link skip cases (be59e2af, red under a spelling mutation), the factor in the refusal text;
  DE-62 recorded. The workspace nextest run filled the disk (the checkout's `target/` reached 67 GB): its incremental cache was
  removed and the final run narrowed to the touched crates.
- 2026-12-02, run 5. CI on 93413fe3 (`verify-basic` 46829801143) red: `//crates/ocx_shim:direct_launch` did not compile under
  Bazel (`libc` is not a dependency of that test target). b0dd8b08 decides the skip with `cfg!(target_os = "macos")` and the
  raw error 92; scratch Bazel red before, then `//crates/ocx_shim/...` and `//crates/ocx_launch/...` 5 of 5, clippy over
  `//crates/...` within baseline (167 diagnostics, 39 keys), `//crates/{ocx_store,ocx_config,ocx_package_manager,
  ocx_test_support}/...` 12 of 12. "Stage 1 fixed" sent. Lesson: `cargo check` does not see a Bazel target's narrower deps.
- 2026-12-02, run 5. RV2-R in the rules_ocx worktree (uncommitted): plan IDs out of the e2e comments; the 79 case scoped to
  ocx's failure text with the resolve count restored (2 calls); a hub-tier 78 case naming the platform; `ENVTPL_HOME` and
  `ENVTPL_CONF` asserted in the manifest (that the tool reads the conf file is not asserted: deferred); the 79 hint names
  the remedy (unit row added); `grimoire.lock` refreshed by `grim lock`, which also rewrote the client outputs
  `.claude/rules/starlark.md` and `.opencode/rules/starlark.md` (stale since 6bb4b23). Unit suite against D2 120 of 120
  (`--nocache_test_results`); rig on `vea-r2` 58 passed (rerun after the disk-full window), project removed; lint steps
  (buildifier, hawkeye, `dist:check`, `guard:check`, `guard:test`, bump guards, `ocx_under_test.sh --guard`) green;
  `task lock:check` passes `ocx lock --check` and `grim install` (all unchanged) and reds only on the uncommitted client
  files, so it goes green when the three files land in one commit. Round 2 of the inner review: no Block.
- 2026-12-02, run 5, RV2-X. D3 = `ghcr.io/ocx-sh/dev/cli:0.6.8-pr784_20261202074834@sha256:f1107f46…` (`release.yml` 46835649168,
  from b0dd8b08), pulled signature-verified into scratch; pin moved. RV2-R-3 finished: the `envtpl` fixture tool (`seed.py`) prints
  `ENVTPL_HOME` and reads the file `ENVTPL_CONF` names; the rig case asserts both against the vendored content directory, red
  once under a mutated expectation (`conf=conf` seen), green after; no ocx defect. Against D3: rules_ocx unit suite 120 of 120,
  rig on `vea-x4` (Buildbarn) 58 passed in 1144 s, project removed, `e2e/bzlmod` build green; `RESULTS.md` updated. ocx side
  with D3: `test_vendor_parity`, `test_vendor`, `test_package_vendor` 99 passed, 4 skipped (Windows-only and the Bazel-only
  schema case), `test_vendored_links_follow_link_mode[copy]` green; `--manifest-only` manifest byte-identical to the inspect
  report; `every_written_record_unsets_the_writers_keys` ok; AI-config tests 699 passed, 21 skipped with a clean `PATH` (the fix
  pass's 30 failures come from the inherited `PATH`: the real home's toolchain launchers exit 74 under a scratch `OCX_HOME`).
  Rig harness finding: a reused run directory keeps `lockhome`, so a re-seeded fixture is locked at its old digest (retro
  inbox). The rules_ocx worktree's `.ocx/toolchain` link points into a deleted scratch home; bazelisk was taken from the same
  package digest. Evidence: scratchpad `vea-exec/x4/evidence.md`.
- 2026-12-02, fourth cycle (owner grant), inline on the feature branch from 6563b5bf: RV3-D merged 09aad01a (fix e12208fe),
  RV3-G merged 7c858545 (fix df58825e). Each strengthened test red on a planted break, green on the real code: the two skip
  inode assertions under assembly hard-linking staged files to the store, the escaping-link case under `link_targets`
  following links with `dunce::canonicalize`, the `ocx env` row check under `package` printed without its digest (4 of 13
  selected cases red). Inner review: docs seat 3 findings fixed, round 2 clean; tests seat clean, 2 Suggests taken. Final
  tree: fmt, `cargo check --workspace --all-targets`, `ocx_store` lib 428 passed, the four acceptance modules 159 passed 4
  skipped, lint tier 820, AI-config 699 passed 21 skipped. Evidence: scratchpad `vea-exec/f4/`.
