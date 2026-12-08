# Plan: variant mismatch cause (840) and drive-relative `--project` (837)

## Status
- State:   done               <!-- planning → plan-approved → executing → review → done -->
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-08
- Next:    none: the owner merges the pull request from `qui`
- Finalize: 2026-12-08, three `fix` commits on `qui` (issues 839, 840, 837); the pull request's CI and the dispatched `verify-deep.yml` run are the full gate, and the pull request body carries their results.

## Overview

- Sources: [ocx-sh/ocx#840](https://github.com/ocx-sh/ocx/issues/840) and [ocx-sh/ocx#837](https://github.com/ocx-sh/ocx/issues/837). Root-cause analysis of both ran in the planning session (2026-12-08); its findings are restated under each fix.
- Base: branch `qui` at [2f927d87d](https://github.com/ocx-sh/ocx/commit/2f927d87d), which is `origin/main` plus the fix for [ocx-sh/ocx#839](https://github.com/ocx-sh/ocx/issues/839).
- Scope: small. Reversibility: two-way door. One exit code moves for one case (840), recorded in the contract ledger (C-010); no new code, slug, flag or report field.
- Research: skipped. No external question is open; the two std facts 837 rests on are quoted below.
- Design: inline. `adr_exit_code_taxonomy.md:60` fixes exit 79 as "Name something that exists"; `adr_platform_model_unification.md:136-140` fixes the variant rule. Neither is changed.

### Owner ruling (2026-12-08): landing shape

One pull request from `qui` to `main`. Linear history, no merge commit, exactly one `fix` commit per issue, in this order:

1. [2f927d87d](https://github.com/ocx-sh/ocx/commit/2f927d87d) `fix(verify): …` (exists, closes 839, not rewritten beyond the rebase)
2. `fix(platform)!: an architecture-variant mismatch exits 79 as a platform that is not offered instead of 65, and the message lists the offered platforms` (body ends `Closes #840`)
3. `fix(config): a drive-relative --project or OCX_PROJECT path becomes absolute on Windows` (body ends `Closes #837`)

This ruling overrides the `hex.md › Preferences` hint "squash a PR branch to one commit" for this plan only. `/hex-finalize` shows it at its gate.

## Fix A: issue 840

### Cause

`ocx_oci::platform::feature_mismatch` (`crates/ocx_oci/src/platform.rs:343-374`) keeps every candidate with the request's os and arch and never reads `variant`. A request that fails selection only because of the variant gate (`platform.rs:279`) is therefore classed as a feature mismatch whenever it carries `os_features`. Both callers inherit this: `Index::select` (`crates/ocx_index/src/lib.rs:706`) for install, `resolve_sign_target` (`crates/ocx_oci/src/resolve_target.rs:61`) for sign and verify.

Observed at function level: request `linux/arm64+libc.glibc`, offer `linux/arm64/v8`, result `Some((["libc.glibc"], ["linux/arm64/v8"]))`.

### Design

The variant gate is asked before a miss is called a feature mismatch. A miss that the gate alone explains is a platform that is not offered (exit 79). Install's platform miss gains the list of offered platforms, which sign and verify already print.

| Option | Verdict |
|---|---|
| **A1. Gate `feature_mismatch` on the variant rule; install's platform miss becomes `NoBuildForPlatform` with the offered list** | chosen: reuses exit 79, the two existing slugs and the existing kind whose text is already "no build for {platform}" |
| A2. Same gate, list carried in a new field on `PackageErrorKind::NotFound` | rejected: about 40 construction sites unrelated to platforms would carry an empty platform list |
| A3. A new slug under exit 65 that names the variant | rejected: new slug, baseline and golden edits, ledger entry, for a case exit 79 already describes |

Cost of A1: a platform miss on install no longer has the kind `NotFound`. The compiler does not find the sites that tell the kinds apart; contract C-005 names them.

### Component contracts

- **C-001 Variant gate, one definition.** `crates/ocx_oci/src/platform.rs` holds one private function for the rule "an offer with a variant matches only a request with the same variant; an offer without one matches any request". `is_compatible` calls it. Its truth table does not change and its existing tests are not edited.
- **C-002 `feature_mismatch`.** Signature unchanged. Returns `Some((host_features, available))` only when `requested` is `Specific` with non-empty `os_features` **and** at least one `Specific` candidate has the same os and arch **and** passes C-001 against `requested`. `available` keeps its definition: every candidate with the same os and arch, sorted by `Display`, deduplicated.

  | Request | Offers | Result |
  |---|---|---|
  | `linux/arm64+libc.glibc` | `linux/arm64/v8` | `None` |
  | `linux/arm64/v7+libc.glibc` | `linux/arm64/v8+libc.glibc` | `None` |
  | `linux/arm64/v8+libc.glibc` | `linux/arm64/v8+libc.musl` | `Some`, one platform |
  | `linux/arm64+libc.glibc` | `linux/arm64/v8+libc.musl`, `linux/arm64+libc.musl` | `Some`, both platforms listed |
  | `linux/amd64+libc.glibc` | `linux/amd64+libc.musl` | `Some` (as today) |
  | `linux/arm64` (no features) | `linux/arm64/v8` | `None` (as today) |

- **C-003 `SelectResult::PlatformNotFound { available: Vec<ocx_oci::Platform> }`** in `crates/ocx_index/src/lib.rs`. `Index::select` returns it when candidates were fetched, `select_best` found none and C-002 returned `None`. `available` is every candidate platform, sorted by `Display` and deduplicated: exactly what `resolve_sign_target` computes today at `resolve_target.rs:66-73`. That code moves into one function, `ocx_oci::platform::offered_platforms<T>(candidates: &[(T, Platform)]) -> Vec<Platform>`, which both callers use. `SelectResult::NotFound` remains and now means only that the package is absent (`fetch_candidates` returned `None`).
- **C-004 Install mapping.** `select_platform` (`crates/ocx_package_manager/src/tasks/common.rs:305-324`) maps `PlatformNotFound { available }` to `PackageErrorKind::NoBuildForPlatform { platform: <request as Display>, available }`. The kind gains the field `available: Vec<ocx_oci::Platform>`. Its message is `no build for {platform}` followed by `ocx_oci::resolve_target::available_platforms_suffix(&available)`, which is empty for an empty list. Exit code (79), slug (`package_not_found`) and summary do not change. `name_platform` (`tasks/patch_discovery.rs:759`) passes an empty list.

  The list is registry-supplied text: a variant is copied from the index unfiltered (`platform.rs:480-492`), and `escape_platform_component` (`platform.rs:617-620`) escapes only `% / + ,`. An error that reaches the `main.rs` boundary is escaped there (`ocx_cli/src/app/boundary.rs:18`); a `log::warn!` is not. Every `warn!` that can print a `NoBuildForPlatform` passes its text through `ocx_config::terminal::escape_for_terminal`. Known site: the optional-companion warning at `tasks/patch_discovery.rs:2432`. Step 2 greps for the others.
- **C-005 No behaviour drift from the kind change.** Every other consumer of `SelectResult` handles `PlatformNotFound` exactly as it handles `NotFound` today (`tasks/resolve.rs:1370`, `:2218`, test arms in `ocx_index/src/ocx_index.rs:1859` and `lib.rs`). Every site that tests an error for `PackageErrorKind::NotFound` and can receive an error from `select_platform` gives `NoBuildForPlatform` the same handling, by a pattern that accepts both kinds. Sites the plan review found, each with what a miss would change:

  | Site | Today on a platform miss | If missed |
  |---|---|---|
  | `crates/ocx_cli/src/command/which.rs:116` | "not found" (`None`) | an error |
  | `crates/ocx_package_manager/src/tasks/find_or_install.rs:37` | falls through to `pull` | returns the error early |
  | `crates/ocx_package_manager/src/tasks/materialize_lazy.rs:78` | falls through | returns the error early |
  | `crates/ocx_package_manager/src/tasks/import.rs:871` | `Error::ExportNotFound("platform … of …")` | a different error type |
  | `crates/ocx_package_manager/src/tasks/export.rs:342`, `:897` | the offline mapping and the advisory-tag staging path | both skipped |

  The list is a floor, not the audit. The audit is by grep: the step report lists each of the 70 `PackageErrorKind::NotFound` sites in `crates/` with one of three verdicts: construction (no change), cannot receive a `select_platform` error (reason), or changed. Each changed site gets a unit test where one is cheap; the report names the sites left without one.
- **C-006 Sign and verify.** No change to error variants, messages or the content of the list; the list now comes from `offered_platforms` (C-003). A variant-only miss reaches `ResolveTargetError::PlatformNotFound`, then `SignErrorKind` / `VerifyErrorKind::TargetNotFound` (exit 79, slug `target_not_found`), whose message already lists the offered platforms.
- **C-010 Ledger record (owner ruling 1).** Compared with the v0.6.8 baseline:
  - `package verify`, `package sign`: no entry and no edit. Exit 65 for a feature mismatch arrived with [e081afbc0](https://github.com/ocx-sh/ocx/commit/e081afbc0), which no tag contains, so the released exit for a variant-only miss is 79 and stays 79. The entries at `crates/ocx_schema/contract/ledger.toml:494` and `:508` remain true as written.
  - The seven commands that carry a `semantic` entry in this window (`exec`, `package exec`, `pull`, `package pull`, `package install`, `env`, `package env`, `ledger.toml:515-560`): the released exit for a variant-only miss is 65 (`feature_mismatch` shipped in v0.6.6), and it becomes 79. Each entry's reason gains the clause "an architecture-variant mismatch exits 79 (package_not_found) instead of 65 (feature_mismatch)". They are already at baseline + 1, so no version or golden moves.
  - Revised during execution (2026-12-08): no new entry for the other commands that reach `select_platform` indirectly (about 18, among them `package which`, `package select`, `add`, `vendor`, `export`, `import`, `shell`). Each would need a version bump in `command/contract.rs` and a golden update, for one corner case. The window's own precedent records a selection-wide change on the same seven commands only (the auto-verification entries at `ledger.toml:515-560`). The commit subject carries the break for every command.

### Error taxonomy

| Case | Install | Verify, sign |
|---|---|---|
| Package absent | 79 `package_not_found`, "package not found" (as today) | as today |
| No offer for the os and arch | 79 `package_not_found`, "no build for P; available platforms: …" (was "package not found") | 79 `target_not_found` with the list (as today) |
| Offer for the os and arch, variant differs | 79 `package_not_found`, same message (was 65 `feature_mismatch`) | 79 `target_not_found` with the list (was 65 `feature_mismatch`) |
| Offer passes the variant gate, `os_features` differ | 65 `feature_mismatch` (as today) | 65 `feature_mismatch` (as today) |

Remediation is in the message: the listed platforms are what `--platform` accepts.

### Edge cases

- Candidates fetched but the list is empty: `PlatformNotFound` with an empty list; the message is `no build for P` with no suffix.
- Both the variant and the features differ: the variant gate decides first, so the case is exit 79.

## Fix B: issue 837

### Cause

`anchor_in` (`crates/ocx_config/src/exec_state/policy.rs:41-52`) returns an absolute path unchanged and otherwise returns `cwd.join(path)`. On Windows `C:ocx.toml` has a prefix and no root. It is not absolute (`is_absolute` needs both), and `PathBuf::push` replaces the base when the argument has a prefix, so the join returns `C:ocx.toml` unchanged. The relative root is written into the child's execution state, and the child's decoder refuses it (`exec_state/decode.rs:205-211`, `invalid("inherited_scopes.root")`). The nested `ocx` prints one warning and recomposes; its exit code is not affected.

Not reproduced: this host has no Windows. The two std facts were read in the std source during the analysis.

### Design

On Windows only, and only for a path with a prefix and no root, `anchor_in` calls `std::path::absolute`, which asks the OS for that drive's current directory. Every other input, on every platform, takes the existing join.

| Option | Verdict |
|---|---|
| **B1. A Windows-only branch for the drive-relative form** | chosen: the join-only rule of issue 808 stays byte-identical everywhere else |
| B2. `std::path::absolute` for every relative path | rejected: on Windows it collapses `..` for all relative input, which changes paths issue 808 pinned |
| B3. Refuse drive-relative input with a usage error | rejected: a new slug, and the ticket asks for the path to work |

For the drive-relative form the OS collapses `..` (`C:..\x`). That is how Windows itself reads such a path, and the symlink-then-`..` order the join-only rule protects is a POSIX concern.

### Component contracts

- **C-007 `anchor_in(path, cwd)`.**
  - Absolute input: returned unchanged; `cwd` is not read (as today).
  - Windows, prefix and no root: `std::path::absolute(path)`. The result is absolute, keeps the drive of the input and ends with the input's relative components. A failure maps to `Error::Io` with the same `path` and `tier` as the existing branch. `cwd` is not read.
  - Any other input: `cwd().map(|cwd| cwd.join(path))`, unchanged. No component is collapsed and no symlink is resolved.
- **C-008 Callers.** The five callers of `absolutize` are not edited: `--project` and `OCX_PROJECT` (`loader.rs:1550`), `--blob-dir` (`policy.rs:482`), `--blob-cache-dir` (`policy.rs:485`), `anchored` (`policy.rs:57`) and `policy.rs:503`. With C-007 the execution state a child receives holds absolute paths for drive-relative input, so the child's decoder accepts it.
- **C-009 Reference text.** The `OCX_PROJECT` declaration in `ocx_env` (the source of `website/src/content/docs/reference/environment.md:629-631`) gains this sentence: "On Windows, a drive-relative value such as `C:ocx.toml` resolves against that drive's current directory." The page is regenerated with `task website:reference:generate`.

Excluded, with reason:

- `crates/ocx_cli/src/app/blob_settings.rs:89,103,122,124` (`cwd.join`): these paths are read by the process that joined them, and a drive-relative path stays valid for that process. What a child receives goes through C-008.
- `crates/ocx_shim/src/direct.rs:287` (`absolutize`): a separate string helper; its input was not traced to operator data.
- UNC and verbatim paths: already absolute (ticket).

### Edge cases

- Windows, root and no prefix (`\ocx.toml`): takes the join, which keeps the drive of the working directory (as today).
- Windows, drive-relative path on a drive other than the working directory's: resolved by the OS against that drive's own current directory.
- The test working-directory override of `ocx_env::current_dir` does not reach `std::path::absolute`. The unit test asserts the drive, absoluteness and the trailing components, never the parent directory.

## User-experience scenarios

- **S-001** `ocx package install -p linux/arm64+libc.glibc <pkg>`, the package offers only `linux/arm64/v8`: exit 79; stderr holds `no build for linux/arm64+libc.glibc; available platforms: linux/arm64/v8` and not `feature mismatch`; with `--format json` the error detail is `package_not_found`.
- **S-002** `ocx package verify -p linux/arm64+libc.glibc <pkg>` on the same package: exit 79, detail `target_not_found`, the message lists `linux/arm64/v8`.
- **S-003** `ocx package sign` with the same request: `SignErrorKind::TargetNotFound`, exit 79.
- **S-004** A libc mismatch still exits 65 with `feature_mismatch` on install, verify and sign.
- **S-005** `ocx package install <pkg>` for a package with no build for the host's os and arch: exit 79 as before; the message is now `no build for <host platform>; available platforms: …`.
- **S-006** Windows: `ocx --project C:ocx.toml exec -- ocx exec -- true` and the `OCX_PROJECT=C:ocx.toml` form exit 0 with empty stderr.
- **S-007** POSIX and Windows: a plain relative `--project` (`ocx.toml`, `./ocx.toml`, `../x/ocx.toml`, `link/../ocx.toml`) resolves exactly as before.

## Contract wave

None. The plan has one pipeline. Each fix starts with its own red regression tests (step 1 and step 3).

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|---|---|---|---|---|---|---|
| `fixes` | C-001 … C-010, S-001 … S-007 | `crates/ocx_oci/src/{platform,resolve_target}.rs`; `crates/ocx_index/src/{lib,ocx_index}.rs`; `crates/ocx_package_manager/src/error.rs`; `crates/ocx_package_manager/src/tasks/{common,resolve,patch_discovery}.rs`, plus the sites C-005 marks "changed"; `crates/ocx_cli/src/exit/ocx_package_manager.rs`; `crates/ocx_schema/contract/ledger.toml`; `crates/ocx_config/src/exec_state/policy.rs`; `crates/ocx_config/src/exec_state/policy/tests.rs`; the `OCX_PROJECT` declaration file in `crates/ocx_env/src/`; `website/src/content/docs/reference/environment.md` (generated); `website/src/content/docs/troubleshooting/platform-selection.mdx`; `.claude/rules/subsystem-oci.md`; `test/tests/{test_install_libc,test_exec_layering}.py`; `test/SUITE_FLOOR`, and `test/SKIP_CEILING` and `test/limits/<os>/*` only by the delta `scripts/accept_floor.py` measures | 1 | — | | merged |

Under-parallelization: the two fixes are file-disjoint and could be two pipelines. One pipeline is used because builds on this host run one at a time (`hex.md › Memory`, the 31 GB host), and because serial steps leave the two commits the landing shape asks for, already linear.

```mermaid
graph TD
  subgraph "wave 1"
    P["fixes: steps 1-4"]
  end
  P --> I1["I1: integration gate"]
  I1 --> R["/hex-review"]
  R --> F["/hex-finalize: 3 commits, 1 pull request"]
```

Critical path: `fixes` → I1 → review → finalize.

Shippable after wave: 1 — both fixes. After step 2 alone, fix A is shippable.

## Pipeline steps

The pipeline works in one worktree on a branch cut from `qui`. Steps 2 and 4 each end with one commit carrying the subject from the landing shape, so the branch is two commits ahead of `qui` and fast-forwards onto it.

1. **Fix A, stubs and red tests** (C-001 … C-006, S-001 … S-005).
   - Stub: add `SelectResult::PlatformNotFound` and the `available` field on `NoBuildForPlatform`; every new match arm keeps today's behaviour. `cargo check --workspace` passes.
   - Unit tests, written from the contracts:
     - `platform.rs`: one case per row of the C-002 table.
     - `resolve_target.rs`: a variant-only miss gives `PlatformNotFound` whose list holds `linux/arm64/v8`; a libc mismatch still gives `FeatureMismatch`.
     - `ocx_index/src/lib.rs`: `select` gives `PlatformNotFound` with the sorted list for a variant-only miss and for a foreign-os index; `NotFound` for an absent package; `FeatureMismatch` for the existing libc fixture. The two existing tests whose names end `returns_not_found` for a present package are renamed and assert the new variant.
     - `tasks/common.rs` or `error.rs`: the C-004 mapping and both message forms (with and without a list).
     - A mapping test that `ResolveTargetError::PlatformNotFound` becomes `SignErrorKind::TargetNotFound` for a variant request (S-003), beside the existing mapping tests in `ocx_sign`. If this needs a file under `crates/ocx_sign/`, the step adds it to its report as an expected-files extension.
   - Acceptance tests in `test/tests/test_install_libc.py`, with an explicit `-p` so they run on every host: `test_install_reports_a_variant_mismatch_as_not_offered` (S-001) and `test_verify_reports_a_variant_mismatch_as_not_offered` (S-002, same fixtures as `test_verify_names_the_offered_platforms_on_a_libc_mismatch`). The package is published with `make_package(..., platform="linux/arm64/v8", cascade=False)`. First check that `ocx package push -p` accepts a variant and that the index records it; if it does not, stop and report.
   - Red evidence: the C-002 rows 1 and 2, the `select` and mapping tests, and both acceptance tests fail on the stubbed tree; record the failing assertion of each. Run `cargo test -p ocx_oci -p ocx_index`, the narrowest `cargo test -p ocx_package_manager <filter>`, and `task test:parallel --force -- tests/test_install_libc.py`.
2. **Fix A, implement** (C-001 … C-006, C-010).
   - C-001, C-002, the shared list function of C-003, `Index::select`, C-004.
   - C-005 audit with its three-verdict list in the step report.
   - The C-004 escape at each `warn!` site, with a unit test whose offered variant holds `\u{1b}` and whose logged text does not.
   - `troubleshooting/platform-selection.mdx:21`: the `target_not_found` entry also covers an offer whose architecture variant differs; one sentence, with the variant spelling `os/arch/variant`. `.claude/rules/subsystem-oci.md`: the `SelectResult` shape.
   - `test/SUITE_FLOOR`: raised by the number of acceptance cases step 1 added. `test/SKIP_CEILING` and `test/limits/<os>/*` move only if `scripts/accept_floor.py` reports a delta.
   - Green: the step-1 commands, plus `tests/test_verify.py tests/test_sign_platforms.py tests/test_cross_platform_materialize.py` in the same `task test:parallel` call, plus `task website:reference:check`.
   - C-010: the ledger clauses and entries, then the contract tests of `ocx_schema` (`cargo test -p ocx_schema`) and `task website:reference:check` green.
   - Commit with the `fix(platform)!` subject. Body: the cause, the S-005 message change, and that an architecture-variant miss moves from exit 65 to exit 79 on every command that selects a platform (79 was already the released code on verify and sign). `Closes #840`.
3. **Fix B, red tests** (C-007, S-006, S-007).
   - `policy/tests.rs`, `#[cfg(windows)]`: `a_drive_relative_path_is_anchored_on_its_drive` calls `anchor_in(Path::new("C:ocx.toml"), <a cwd reader that fails>)` and asserts `Ok`, `is_absolute()`, a `C:` prefix and the file name `ocx.toml`. The failing reader proves the branch does not take the join.
   - `policy/tests.rs`, every host: a relative path with a `..` component is returned as `cwd.join(path)` with the component kept (pins S-007 at the helper).
   - `test/tests/test_exec_layering.py`: `test_a_relative_project_path_works_through_a_nested_ocx_with_empty_stderr` gains a Windows-only parameter `flag-drive-relative` (`f"{Path.cwd().drive}ocx.toml"`, skipped elsewhere with `pytest.mark.skipif`, as `_POSIX_ONLY` is in that module). `test/SUITE_FLOOR` plus one. The parameter is one more skip on Linux and macOS: `test/SKIP_CEILING` and `test/limits/<os>/*` move by the delta `scripts/accept_floor.py` measures.
   - Red evidence for the Windows test (owner ruling 2): commit step 3 alone, push that commit to a scratch branch `scratch/837-red`, dispatch `verify-basic.yml` on it, and read the Windows `unit-native` job red on `a_drive_relative_path_is_anchored_on_its_drive`. Quote the failing assertion in the step report, then delete the remote branch. If the job is green or does not run the test, stop and report: the test does not prove C-007. The step-3 commit is folded into the step-4 commit, so the branch still ends two commits ahead.
4. **Fix B, implement** (C-007 … C-009).
   - The `#[cfg(windows)]` branch in `anchor_in`, with a one-line comment that says why the join cannot serve this form.
   - C-009 and the regenerated page.
   - Compile proof for the Windows-only code and test: `cargo xwin check -p ocx_config --tests` through the `xwin` taskfile (`task --list` names the entry; `rust:check:windows` is the whole-workspace form). State in the report which command ran.
   - Green: `cargo test -p ocx_config exec_state::policy`, `task test:parallel --force -- tests/test_exec_layering.py tests/test_hardening_input.py`, `task website:reference:check`.
   - Commit with the `fix(config)` subject. Body: the cause, and that the Windows unit test is proven by the pull request's `unit-native` Windows job, not locally. `Closes #837`.

**I1, integration gate (orchestrator).** `task verify:scoped --force` is not the gate here: `crates/ocx_oci/**` and `crates/ocx_config/**` sit in `[security].escalate` (`test/scoped_rows.toml:217,219`), which escalates to the full verify this host does not run. Run instead, one build at a time:

- `cargo fmt --all -- --check`, `task rust:clippy:check`, `task bazel:test:unit`
- `task ci:lint`, `cargo test -p ocx_test_support --test workspace_structure` and `cargo test -p ocx_schema`
- `task test:parallel --force --` with every module of the `ocx_package_manager` row of `test/scoped_rows.toml` (lines 125-145), plus `tests/test_verify.py tests/test_sign.py tests/test_sign_platforms.py tests/test_cross_platform_materialize.py tests/test_hardening_input.py tests/test_error_document.py` and the modules that cover `which`, `package export` and `package import` (the C-005 sites), and the trust and companion paths that reach `select_platform`: `tests/test_auto_verify.py tests/test_publisher_trust.py tests/test_patches.py tests/test_patch_rule_sets.py tests/test_package_import_verify.py`. The gate report names the modules that ran. This set is a subset of what `[security].escalate` asks for; the pull request's full CI run is the gate.
- `task satellite:verify` (`ocx_index` and `ocx_oci` are ecosystem crates and gain public items; `ocx-mirror` does not name `SelectResult`, checked by grep on 2026-12-08)
- `task website:reference:check`, then `task verify:mark`

**Review.** One `/hex-review`. The security seat fires on the `crates/ocx_oci/**` and `crates/ocx_config/**` paths.

**Finalize.** `/hex-finalize` with the landing shape above: rebase onto current `origin/main`, three commits, push `qui`, open one pull request that closes 839, 840 and 837, dispatch `verify-deep.yml` on the pushed head, and read both runs to green. The Windows `unit-native` job of `verify-basic` is the proof of C-007. The Windows `acceptance-native` job of the deep run is the proof of S-006. A green job is not that proof by itself: the finalize report quotes `a_drive_relative_path_is_anchored_on_its_drive` as passed from the `unit-native` Windows output, and `flag-drive-relative` as passed, not skipped, from the `acceptance-native` JUnit report. If the unit bundle does not run `ocx_config` tests on Windows, say so and treat C-007 as unproven.

## Testing strategy

| ID | Test |
|---|---|
| C-001 | existing `is_compatible` tests, unedited and green |
| C-002 | `platform.rs` table cases (step 1) |
| C-003 | `ocx_index/src/lib.rs` `select` cases; `resolve_target.rs` list case |
| C-004 | mapping and message tests in `ocx_package_manager`; the `\u{1b}` escape test; S-001 acceptance |
| C-005 | step-2 audit list and its per-site unit tests; the I1 acceptance set (install, `which`, materialize, export, import, sign, verify) |
| C-006 | `resolve_target.rs` variant case; sign mapping test; S-002 acceptance |
| C-007 | `a_drive_relative_path_is_anchored_on_its_drive` (Windows job); the `..` pin (every host) |
| C-008 | `flag-drive-relative` acceptance parameter (Windows deep job) |
| C-009 | `task website:reference:check` |
| C-010 | `cargo test -p ocx_schema` (compat gate and goldens) |
| S-001, S-002 | the two new acceptance tests |
| S-003 | sign mapping unit test |
| S-004 | install and verify: existing `test_install_errors_when_no_compatible_entry` and `test_verify_names_the_offered_platforms_on_a_libc_mismatch`, unedited and green. Sign: the step-1 `resolve_target.rs` case "a libc mismatch still gives `FeatureMismatch`" (sign and verify share `resolve_sign_target`) and the existing `exit/ocx_sign.rs` slug test |
| S-005 | `select` foreign-os case plus the C-004 message test |
| S-006 | C-007 unit test and the `flag-drive-relative` parameter |
| S-007 | existing `loader.rs` `project_path` tests and the four existing acceptance parameters, unedited and green |

Red states: every fix-A test is seen red in step 1 on the stubbed tree. The fix-B Windows unit test is seen red on a scratch branch in CI (step 3); the `flag-drive-relative` acceptance parameter has no red run.

## Risks

- **C-005 is not compiler-checked.** A site that treats `NotFound` as "skip this platform" and is missed turns a skip into an error. Six such sites are known (C-005 table). Mitigation: the grep audit with its verdict list, the per-site unit tests, the I1 acceptance set, and the full suite in the pull request's CI.
- **Publishing a variant** has no precedent in `test/`. Step 1 checks it first.
- **No Windows host.** Fix B's behaviour is proven only in CI. A red Windows job after the push is fixed on the branch and pushed again.
- **Scoped-gate defect** (retro entry of 2026-12-08, `test:scoped: no glob named`): I1 lists its commands instead of relying on the scoped gate.

## Owner rulings (2026-12-08)

No open question remains.

1. **Exit code and ledger.** The owner's words: "if it is the better exit code move otherwise not". Exit 79 is the better code: `adr_exit_code_taxonomy.md:60` gives it the next action "Name something that exists", and the next action of exit 65 ("Fix or replace the input data") is one no caller can take for a platform that is not offered. The move is made. How it is recorded was left to the project's rules and is this plan's reading of them: C-010 and the `!` subject.
2. **Windows red state.** Yes: the scratch-branch CI run of step 3.
3. **Install message.** Yes: every platform miss on install prints `no build for P; available platforms: …` (S-005).
4. **Platform strings outside the grammar** (plan review, security seat): ignored by the owner. No issue is opened and nothing is deferred.

## Deferred

- Variant compatibility rules (an `arm64` host accepting an `arm64/v8` offer): excluded by the ticket and owned by `adr_platform_model_unification.md`.
- `blob_settings.rs` and `ocx_shim` path helpers (see fix B, excluded).
- The summary text of `package_not_found` ("The package does not exist") for a platform miss: it is a slug-registry text shared by three kinds.

## Spec Deltas

Target: unresolved (the project documents no spec home). No decision record changes.

## Schedule log

- 2026-12-08 execution: steps 1 to 4 ran serially on `qui`. Red states seen: fix A unit and acceptance tests on the stubbed tree; the Windows unit test `a_drive_relative_path_is_anchored_on_its_drive` on scratch branch `scratch/837-red`, run 48138396928, `Unit Test (Windows)`: "anchors without the working directory: Io { path: \"C:ocx.toml\", ... \"cwd must not be read\" }", 1051 passed, 1 failed. The branch is deleted.
- 2026-12-08 integration gate: round 1 red on the clippy ratchet (two keys) and `task ci:lint` (code-docs length cap, suite census); round 2 green on every command of I1, with `OCX_MIRROR_DIR` set for `task satellite:verify`. Acceptance subset: 57 modules, 1298 passed, 10 skipped.
- 2026-12-08 review (tier high, one call, one fix pass, delta re-review): verdict Approve at the pre-finalize tip 24032c524. Cross-model pass ran (codex): one finding applied, two dropped as contrary to C-005. Converged; C-007 and S-006 are proven green only by the pull request's Windows jobs. Fold-back not performed: no spec home, no deltas.
- Deferred to the owner: no variant-only test for `tasks/import.rs:871` (the export fixture hardcodes `linux/amd64`); `tasks/export.rs` (two sites), `tasks/find_or_install.rs` and `tasks/patch_discovery.rs:2419` have no unit test and rest on the acceptance set; the `package_not_found` summary text; a Windows note on the `--project` help text; the cross-model reviewer's wish to report a platform miss instead of the offline refusal in export and the install hint in lazy shims.
