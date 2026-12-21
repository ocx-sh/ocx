# Plan: Vendored environments carry site patches on opt-in

## Status
- State:   landing
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-21
- Next:     the human merges the ocx pull request, then the rules_ocx one (after its pin is removed); then `/hex-execute .claude/artifacts/plan_vendor_site_patches.md` confirms the landing
- Reviewed: eea513fdad5be1699052d3d1dd14cbdf88fc135b
- Feature-branch: hex/vendor-site-patches
- Repos:   <!-- frozen at execution start; bases are never re-resolved -->
  - `.`         /home/mherwig/.herdr/worktrees/ocx/tri  trunk `main` base `6425d4371fe2c5d3d0f0ff42dc39242253690a6e` (origin/main `d0250e48cf1b0c6c189cb68537a2ba876ac8953b` plus the discussion commit)  landed: no
  - `rules_ocx` /home/mherwig/dev/ocx-sh/rules_ocx  trunk `hex/bazel-rbe-rules-ocx` (pull request 36; the repository's trunk is `main`) base `29f59800c6eb8f91dfe7b1cf1d4c46a4580b09bc`  landed: yes (`065d208` on the pull request branch, 2026-12-21; the merge to `main` waits for an ocx release and the pin removal)

## Overview

- Source: `.agents/discussions/vendor-site-patches.md`, ratified by the owner on 2026-12-20. Resolves [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822).
- Scope: medium (1–2 weeks). Reversibility: one-way door, medium. A flag pair, a variable and a manifest field join the interface that 0.7.0 freezes; all three are additive.
- Design: inline. The owner ratified the design in the discussion; this plan amends rows OQ-31 and DV-8 of `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md`. Those rows were written by an unattended goal loop ([5db928650](https://github.com/ocx-sh/ocx/commit/5db928650)) and no owner ruling stood behind them.
- Research, not repeated: `.agents/research/research_vendor_site_patches_{codebase_recon,prior_art,archaeology,competitive_community,council}.md` (2026-12-20).
- Review: one spec reviewer and one cross-model pass (codex, through `nox-review`) on 2026-12-20; every finding of both is applied below.
- Base, ocx: a new branch `hex/vendor-site-patches`, checked out in the `tri` worktree, from `origin/main` plus the one commit that holds the discussion and its research ([6425d4371](https://github.com/ocx-sh/ocx/commit/6425d4371), local).
- Base, rules_ocx: a new branch `hex/vendor-site-patches` from the head of [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36) (`hex/bazel-rbe-rules-ocx`, 29f5980 on 2026-12-20). The owner asked for the rules_ocx work "on top of the existing pr" and on 2026-12-20 granted the branch, the push on top of that pull request and its finalize later; the local branch lands by fast-forward of the pull request's branch.
- ocx 0.7.0 is not released (latest release v0.6.8). rules_ocx already requires 0.7.0 (`ocx/private/versions.bzl:23`), so the flag needs no version gate of its own when it lands before that release.

## Objective

A site writes certificates, license servers and endpoints as patches. `ocx exec` applies them; a vendored directory does not, so tools that Bazel vendors fail under remote execution. After this plan a vendor run can bake the patches into the tree, on request, and rules_ocx can ask for it.

```console
$ ocx vendor -o out/                      # unchanged: no patches, same bytes as today
$ ocx vendor -o out/ --vendor-patches     # bakes what `ocx exec` would apply
$ OCX_VENDOR_PATCHES=1 ocx vendor -o out/ # the same, from the environment
$ OCX_VENDOR_PATCHES=1 ocx vendor -o out/ --no-vendor-patches   # off again
```

```python
ocx.project(lock = "//:ocx.lock")                   # "auto": the environment decides
ocx.project(lock = "//:ocx.lock", patches = "on")   # always
ocx.project(lock = "//:ocx.lock", patches = "off")  # never
```

```sh
# /etc/bazel.bazelrc, shipped by the site next to its managed config
common --repo_env=OCX_VENDOR_PATCHES=1
common --repo_env=OCX_MANAGED_CONFIG=registry.example/ocx/config/build:1
```

The names above are the recommended answer to the first open question. A plain approval accepts them.

## Scope

### In scope

- The switch on `ocx vendor` and `ocx package vendor`: positive flag, `--no-` form, variable.
- The patched tree: companion content, patched launcher environments, the failure rule.
- The manifest field that lists applied patches per package.
- rules_ocx: the `patches` attribute on `ocx.project` and `ocx.package`, the managed config sync in the scratch home, the guard and invariant that forbid it today.
- Documentation in both repositories, with the shared remote cache case named.

### Out of scope

- `ocx patch freeze` and both snapshot formats. They do not change.
- Patch evaluation when a vendored launcher runs. A vendored tree has no `ocx`.
- The `[env]` table of `ocx.toml` in vendored launchers ([ocx-sh/ocx#803](https://github.com/ocx-sh/ocx/issues/803)).
- Reading the config a machine adopted with `ocx config setup` from a repository rule. Row R-4 stays.
- `inspect --closure`, a toolchain render and `prepare_lazy`. They keep describing the declared closure without companions.
- The `--format json` report a vendor run prints on stdout (`VendorReport`). It lists the selection as today and no companion.
- A promise that two machines with different configuration vendor the same patched tree.

## Technical Approach

### What exists and is reused

- The patch set for an invocation is built in one place, `build_site_patch_set` (`crates/ocx_package_manager/src/tasks/resolve.rs:734`, v2 at `:943`), and both patch worlds end in `project_matched` (`:1020`). It already takes a platform and an opt-out set.
- A vendor run stages into a sibling directory and renames it onto the target last (`crates/ocx_store/src/file_structure/vendor_layout.rs:225-289`). An error before `publish` leaves the target untouched with no new code.
- A launcher record already has the shapes a companion needs: a `PackageRow` and `EnvVarAttribution` rows (`crates/ocx_launch/src/launch.rs:74-108`). No record field and no `schema_version` change. `ocx_launch` and `ocx_shim` stay untouched, so no launcher blob is cut again.
- A package key is a pure function of the digest set (`vendor_layout.rs:147`). A package gets a key when its digest joins the set `package_keys_of` receives (`tasks/vendor.rs:535`).
- `VendorPackage.entrypoints_dir` is optional (`crates/ocx_package/src/vendor.rs:78-79`), so a companion row needs no entry-point directory.
- `ocx config update` needs no seed: a bare `OCX_MANAGED_CONFIG` activates the managed tier (`crates/ocx_config/src/managed.rs:358-359`), and `OCX_NO_CONFIG_REFRESH` stops only the background check (`crates/ocx_env/src/vars.rs:208-217`). With no source configured the command reports that and exits 0 (`crates/ocx_cli/src/command/config_update.rs:94-109`). Read in code, not run; contract C-014 runs it.
- The paired switch pattern exists: `options/consent.rs:7-43` and `options/completion.rs:6-47` (`overrides_with`, `explicit() -> Option<bool>`, the variable read once).

### What is new

- `compose_companion` (`composer.rs:181-201`) always writes host paths of the store. A vendor run needs the same projection under `ComposePaths::vendor(keys)`.
- The patch set must be known before keys are computed and the manifest is built. Today `build_manifest` runs before `compose_vendor` (`tasks/vendor.rs:132-157`).
- The skip branches of `project_matched`, `apply_dispositions` and `install_v2_companions` need a posture in which nothing is skipped.
- The project tier's opt-out set (`no-patches` of `ocx.toml`) has no route into a vendor run today; `command/vendor.rs` never reads it.

### Key decisions

| Decision | Rationale |
|---|---|
| No patches unless asked, on both tiers and in rules_ocx | Owner, settled 2026-12-20. The acceptance test V-20b keeps pinning the default. |
| One switch with three states | Owner, settled. The `--no-` form is allowed by ARGS-VAL-04 because the variable can turn patches on. |
| An opted-in run bakes what `ocx exec` would apply for the target platform | Owner, settled. Same selector: an active `OCX_PATCH_SNAPSHOT` decides alone, otherwise the configuration. |
| A patch that cannot be applied fails the run, in every mode | Owner, settled for "a matched patch cannot be vendored or a rule cannot be evaluated". Whether `optional` is included is the second open question. |
| The manifest lists the companions applied to each package; freeze is unchanged | Owner, settled. Two manifests can be compared to find a cache split. |
| The request carries an enum, not a boolean | `VendorPatches::Off` or `Baked { no_patches }`. The project tier needs a carrier for its opt-out set, and a bare boolean could not hold it. |
| `--manifest-only` ignores the switch | The `vendor` object, the only place a companion and `patches` appear, is not written under `--manifest-only` (`tasks/vendor.rs:397-417`). No patch set is resolved and no companion is fetched. rules_ocx therefore passes no flag at module resolution and keeps working with an `ocx` that lacks it. |
| An opted-in run adds no launcher, no entry point and no root | Keeps the fact rules_ocx records at module resolution independent of the environment, so its cross-check (`ocx/private/set_repo.bzl:178-214`) holds for a patched tree. |
| A companion appears only in `vendor.packages`; the report side of the manifest is the unpatched run's | The report side is the declared closure, which stays without companions (non-goal). rules_ocx reads roots from it (`ocx/private/vendor_manifest.bzl:390`). |
| An opted-in run in which no patch applies writes the same bytes as a run without the switch | The switch is then safe to set for every repository of a site. |
| rules_ocx runs `ocx config update` in its scratch home | Owner, settled ("rules_ocx syncs it itself"). It overrules invariant 5 of rules_ocx `AGENTS.md:157-160` and the guard `scripts/check_ocx_interface.py`. Where and when it runs is the third open question. |
| An opted-in Bazel vendor run bakes whatever patch configuration the scratch home's config chain holds | That chain is the system and user config files, the `OCX_CONFIG` files and the synced managed config, which rules_ocx already watches or tracks; `no_config` removes them all. This is the discussion's recommended answer to an open item, not an owner ruling. |
| The rules_ocx attribute is a string with three values | A Bazel `attr.bool` has no unset state, and the existing translucent rows can only turn a variable on (`ocx/private/repo_utils.bzl:592-612`). |
| A companion fetch may write the machine's package store and `state/patch-companions/`, as under `ocx exec` | Same selector, same side effects. In rules_ocx the home is a scratch directory. |

### Options considered

- Default on in rules_ocx, reading the machine's adopted config. Rejected by the owner on 2026-12-20: explicit is cleaner, row R-4 stays, and no release of rules_ocx breaks existing trees.
- A declared snapshot file per repository. Rejected by the owner: it puts work on every developer, and one snapshot cannot serve several sites.
- Pinning facts or the applied patches in the snapshot. Rejected after the council (`research_vendor_site_patches_council.md`): two of three seats keep the snapshot unchanged.
- `--manifest-only` that lists companions. Rejected: it would need a second place for them in the manifest and a companion fetch at module resolution.

### Error taxonomy

| Case | Outcome |
|---|---|
| `OCX_VENDOR_PATCHES` holds a value that is not a boolean | exit 78 on every command, the message names the variable and not the value. A variable declared `on_invalid = Error` is checked at start-up; the test at `crates/ocx_cli/src/app/seam.rs:765-810` loops over every such variable. |
| A matched companion has no build for the target platform, or cannot be fetched | the run fails through `RequiredCompanionFailed` (`crates/ocx_package_manager/src/error.rs:555-564`), exit code of the cause; offline is 81 |
| A matched rule cannot be evaluated | the existing `PatchError` variant for the cause (`patch/error.rs:270-333`): 65, 78 or the unsupported code |
| A rule source is not synced | `patch_source_unsynced`, 78; the message already names `ocx config update` |
| rules_ocx: the managed config cannot be fetched | the fetch fails with the exit code of `ocx config update` and a hint naming `OCX_MANAGED_CONFIG` |
| rules_ocx: `patches = "on"` or `"off"` with an `ocx` that lacks the flag | exit 64 with a hint naming the `ocx` version that has it |

No new exit code. A new slug only where no existing one fits, under an existing code (IC-22).

### Edge cases

- One companion matched by two packages: placed once, one record row, listed in `patches` of both packages.
- A package of a companion's closure that the base closure already holds is placed once, at its base position, as under `ocx exec` (`resolve.rs:6201`). A package only the companion's closure holds gets its own key, its own placement and its own record row.
- A companion's own launchers stay off `PATH` and unclaimed, as under `ocx exec` (`resolve.rs:6693`). A companion dependency's binaries reach `PATH` as an environment row, never as a new launcher in `l/`.
- A project package with `no-patches = true` in `ocx.toml` is left out, as under `ocx exec`, also when a snapshot is active; a patch the system tier marks required overrides that. The package tier reads no `ocx.toml` and has no exclusion.
- A reserved `OCX_*` key in a companion's environment is dropped, as under `ocx exec`.
- `--offline`: a companion that is in the store, or whose layers are cached, is applied from it; one that is absent fails the run (81, `offline_mode`).
- `OCX_NO_CONFIG=1`: the config files contribute no patch configuration. With nothing else configured the run succeeds and is unpatched, as `ocx exec` would be.
- Both tiers read the same patch configuration `ocx exec` and `ocx package exec` read; the vendor commands add no source of their own.
- rules_ocx with `no_config = True`: no sync, and `OCX_NO_CONFIG` leaves no patch configuration, so the tree is unpatched whatever `patches` says.
- rules_ocx with `patches = "on"`, no address and no patch configuration: the build succeeds with an unpatched tree.
- A tag that moves behind an unchanged address: Bazel does not fetch again. The docs say to use a versioned or digest-pinned address.

## Component Contracts

ocx:

- **C-001** Flag pair and carrier — `--vendor-patches`, `--no-vendor-patches` on `ocx vendor` and `ocx package vendor`, value-less, each overrides the other, last one wins. One shared option struct with `explicit() -> Option<bool>`: `None` when neither is typed. The request carries `VendorRequest.patches: VendorPatches`, an enum of `Off` and `Baked { no_patches }`. `ocx vendor` fills `no_patches` from the project's `no_patches_repositories()`; `ocx package vendor` passes an empty set.
- **C-002** Variable `OCX_VENDOR_PATCHES` — boolean, public, `on_invalid = Error`. Its value takes effect in the two vendor commands only: flag if typed, else the variable, else off. A value that is not a boolean ends any command with exit 78, as for every variable of that class.
- **C-003** Switch off — `VendorPatches::Off` writes the bytes today's binary writes, also when a patch rule matches. `test_matching_patch_rule_leaves_manifest_byte_identical` passes unchanged.
- **C-004** Switch on, environment — each launcher's baked environment equals the environment `ocx exec` composes under the same configuration for the target platform: composed rows, then the companion overlay in admitted order, reserved keys dropped, with every package path under the vendor token. Test oracle: for the project tier `ocx --format json env --pinned` in a project that declares no `[env]` table; for the package tier `ocx --format json package env <identifier>`; both after token replacement. The project tier honours `no-patches` of `ocx.toml` and the system-required override. The project `[env]` table is not applied. Amended 2026-12-21 (review round 1): an entry-point launcher (`e/` record) of a base package is a launcher too; its baked environment equals what `ocx launcher exec` composes for the installed entry point, the patch overlay of the private surface included.
- **C-005** Switch on, tree — the key set is computed over one deduplicated digest set: the selection's closure, every applied companion and every package of each companion's closure. Each of them that the base closure does not already hold is placed under `p/<key>` with the bytes, executable bit and link handling of any other vendored package. A companion matched by several packages is placed once.
- **C-006** Launcher record — unchanged format, `schema_version` 1. A companion and each package of its closure is a `PackageRow`; the overlay is `EnvVarAttribution` rows that name those rows; `DirectRecord::validate` accepts every written record. No file under `crates/ocx_launch/` or `crates/ocx_shim/` changes.
- **C-007** Same launcher set — the launchers in `l/`, the entry points and the roots of an opted-in run equal those of a run without the switch. The companion root carries no `entrypoints_dir`, and no `e/` directory or `l/` launcher is written for it. Amended 2026-12-21 (review round 1): a package of a companion's closure is treated as any dependency, so it gets an `e/` directory exactly when `ocx exec` puts its entry points on `PATH`; C-004 decides.
- **C-008** Failure — with the switch on, a matched rule that cannot be evaluated and a matched companion that cannot be resolved for the target platform each end the run with an error, in every mode (`strict`, `required`, `optional`). The error carries the slug of its cause. It is raised before the tree is published: an absent target stays absent, an empty one stays empty. `ocx exec` keeps its skip rules.
- **C-009** Manifest — `vendor.packages[].patches`: the list of companions applied to that package, each as package identity (`identifier`, `pinned_identifier`, `digest`), omitted when empty. Companion packages have rows in `vendor.packages` and nowhere else: the report side of the manifest (`packages`, the roots) equals the unpatched run's. `schema_version` stays 1. An opted-in run in which no patch applies writes the same manifest bytes as a run without the switch. The stdout `VendorReport` equals the unpatched run's except `written_bytes`, which counts the bytes really written.
- **C-010** `--manifest-only` ignores the switch — with the flag or the variable on, a `--manifest-only` run writes the bytes it writes with the switch off, resolves no patch set and fetches no companion.
- **C-011** Patch worlds — C-004 holds under a v1 `[patches]` descriptor and under a `config.v2` rule set; an active `OCX_PATCH_SNAPSHOT` decides alone. `ocx patch freeze` writes the same bytes as before.
- **C-012** Platform — the patch set is built for the platform of the request (`-p`), not for the host.
- **C-013** Other consumers — `ocx exec`, `ocx env`, `inspect --closure`, the toolchain render, `prepare_lazy` and `write_entrypoints` behave as before; the existing overlay tests of `tasks/resolve.rs` pass unchanged.
- **C-014** Sync in an empty home (existing behaviour, pinned here) — in an `OCX_HOME` with no `config.toml`, `OCX_MANAGED_CONFIG=<reference> OCX_NO_CONFIG_REFRESH=1 ocx config update` exits 0 and stores the config; a second run reports it as current. With no source configured the command exits 0 and stores nothing.
- **C-015** Vendor from a synced home — a vendor run with the switch on, in a home whose only configuration is the config C-014 stored and with the environment of that sync (`OCX_MANAGED_CONFIG` and `OCX_NO_CONFIG_REFRESH=1`), applies that config's patches. Without `OCX_MANAGED_CONFIG` the stored config is not active, for `ocx exec` as well.

rules_ocx:

- **C-101** Attribute `patches` on the `ocx.project` and `ocx.package` tags and on `ocx_set_repo` — `attr.string(values = ["auto", "on", "off"], default = "auto")`.
- **C-102** Argv and environment of the vendor run — `"on"` adds `--vendor-patches`, `"off"` adds `--no-vendor-patches`, `"auto"` adds neither and forwards `OCX_VENDOR_PATCHES` read with `getenv`, so a changed value makes Bazel fetch again. The attribute wins because a flag wins over the variable in `ocx`.
- **C-103** Module extension — the argv of its `--manifest-only` run does not change: no patch flag for any value of `patches`. `patches` is not part of a fact, and the extension reads no new environment variable (invariant 3, rules_ocx `AGENTS.md:143-150`).
- **C-104** Sync — unless `no_config` is set, `ocx config update` runs in the scratch home before each `ocx` run that loads configuration: the vendor run of `_ocx_set_repo_impl` and the `--manifest-only` run at module resolution, each with that run's environment. With no managed source configured it does nothing. A failure fails the fetch with a hint. Nothing is read from the client's own home. This is the recommended answer to the third open question.
- **C-105** Reproducibility — `repo_metadata(reproducible = True)` is not returned when `patches` is `"on"`, when it is `"auto"` and `OCX_VENDOR_PATCHES` is non-empty, or when the sync reported a configured source.
- **C-106** Guard and invariant — `scripts/check_ocx_interface.py` allows the `config update` argv in the one helper that builds it and in that helper's test, and still refuses `config setup` everywhere. Invariant 5 and the argv list in `AGENTS.md` state the new rule.
- **C-107** Reader — `parse_manifest` accepts a manifest with `patches` and companion package rows that carry no `entrypoints_dir`, and `cross_check` passes for a patched tree.
- **C-108** Old `ocx` — `"on"` or `"off"` against a binary without the flag fails with a hint that names the needed version; `"auto"` runs unchanged against such a binary.

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | `ocx vendor -o out/ --vendor-patches` in a home whose configuration patches a package | A launcher from `out/`, run with no `ocx` on `PATH`, sees the patched variable; the companion's files are in the tree | The companion has no build for the platform: exit is not 0 and `out/` is as before |
| S-002 | `OCX_VENDOR_PATCHES=1 ocx vendor -o out/ --no-vendor-patches` | The tree a run without the switch writes | `OCX_VENDOR_PATCHES=maybe`: exit 78, the message names the variable |
| S-003 | `ocx package vendor -o out/ --vendor-patches <identifier>` | As S-001 for one package | A rule that cannot be evaluated: exit is not 0 and `out/` is as before |
| S-004 | `ocx vendor -o out/` with a matching patch rule and no switch | Bytes identical to a home without the rule | — |
| S-005 | A Bazel build with the variable and the address in a system rc file, in a repository that declares nothing about patches | An action that runs the tool sees the patched variable; the same holds when a config file requires a managed source, from module resolution on | The address cannot be fetched: the fetch fails and the message names the variable |
| S-006 | The same environment, `patches = "off"` in `MODULE.bazel` | A tree without patches, with the bytes of today's tree | The address cannot be fetched: the fetch fails, because the address is still synced; `no_config` is the switch that ignores it |
| S-007 | `patches = "on"`, no address, no patch configuration | The build succeeds with today's tree | — |
| S-008 | The variable or the address changes between two builds | The second build vendors again without a manual step | A tag moves behind an unchanged address: no new fetch; documented |

## Interface changes

Five surfaces change. Four are additions; the rules_ocx sync changes what a supplied address does.

::::interface-change[Vendor patch switch]{#ic-vendor-flag surface=ocx-cli kind=added compat=compatible}
| Flag | Effect | Default |
|---|---|---|
| `--vendor-patches` | bake the patches into the tree | off |
| `--no-vendor-patches` | leave them out, also when the variable is set | — |

:::example[Opt in on the command line]{#ex-vendor-flag mode=pseudo shape=cli}
```console
$ ocx vendor -o out/ --vendor-patches
$ ocx package vendor -o out/ --vendor-patches <identifier>
```
:::
::::

:::evidence[Flag pair parses and resolves]{#ev-vendor-flag level=unit source=planned result=not-run covers=ic-vendor-flag step=CW.1}
Test: vendor_patches_flag_pair_resolves_neither_on_and_off
Step CW.1 writes it.
:::

::::interface-change[Vendor patch variable]{#ic-vendor-env surface=ocx-env kind=added compat=compatible}
| Variable | Values | Takes effect in |
|---|---|---|
| `OCX_VENDOR_PATCHES` | boolean | `ocx vendor`, `ocx package vendor` |

:::example[Opt in from the environment]{#ex-vendor-env mode=pseudo shape=cli}
```console
$ OCX_VENDOR_PATCHES=1 ocx vendor -o out/
$ OCX_VENDOR_PATCHES=1 ocx vendor -o out/ --no-vendor-patches
```
:::
::::

:::evidence[Variable turns patches on and the flag overrides it]{#ev-vendor-env level=black-box source=planned result=not-run covers=ic-vendor-env step=CW.3}
Test: test_vendor_patches_variable_opts_in_and_the_no_flag_overrides
Step CW.3 writes it.
:::

::::interface-change[Vendor manifest patches field]{#ic-manifest-patches surface=vendor-manifest kind=added compat=compatible}
`vendor.packages[].patches` lists the companions applied to a package. It is omitted when empty. Companion packages get rows of their own in `vendor.packages`.

:::example[A patched package row]{#ex-manifest-patches mode=pseudo shape=config}
```pseudo
vendor.packages[]:
  identifier: <base package>
  package_dir: p/<key>
  patches:
    - identifier: <companion>
      pinned_identifier: <companion>@<digest>
      digest: <digest>
```
:::
::::

:::evidence[Manifest names the applied companions]{#ev-manifest-patches level=black-box source=planned result=not-run covers=ic-manifest-patches step=CW.3}
Test: test_vendor_patches_manifest_lists_the_applied_companions
Step CW.3 writes it.
:::

::::interface-change[rules_ocx patches attribute]{#ic-rules-attr surface=rules-ocx kind=added compat=compatible}
| Value | Vendor run |
|---|---|
| `"auto"` (default) | the environment decides |
| `"on"` | `--vendor-patches` |
| `"off"` | `--no-vendor-patches` |

:::example[Three states in MODULE.bazel]{#ex-rules-attr mode=pseudo shape=config}
```pseudo
ocx.project(lock = "//:ocx.lock", patches = "on")
ocx.package(name = "<name>", package = "<identifier>", patches = "off")
```
:::
::::

:::evidence[Four states of attribute and variable]{#ev-rules-attr level=unit source=planned result=not-run covers=ic-rules-attr step=P3.2}
Test: vendor_args_patches_four_states_test
Step P3.2 writes it.
:::

::::interface-change[rules_ocx syncs a managed config]{#ic-rules-sync surface=rules-ocx kind=changed compat=unknown}
Before: `OCX_MANAGED_CONFIG` is forwarded and no snapshot exists in the scratch home, so the address has no effect, or `ocx` exits 78 when a config file requires a managed source. After: `ocx config update` runs in the scratch home first, at module resolution and in the repository rule, unless `no_config` is set.

:::example[Address in an rc file]{#ex-rules-sync mode=pseudo shape=config}
```pseudo
# bazelrc
common --repo_env=OCX_MANAGED_CONFIG=<reference>
```
:::
::::

:::evidence[Sync runs before the vendor run]{#ev-rules-sync level=unit source=planned result=not-run covers=ic-rules-sync step=P3.4}
Test: sync_step_test
Step P3.4 writes it.
:::

:::not-verified{#nv-1}
- Nothing in this plan was run. Every example is a sketch.
- `ocx config update` in a home without a seed was read in code only; C-014 runs it in the contract wave.
- Whether an optional additive manifest field needs a row in the contract ledger; step I1.1 runs the compat gate to settle it.
- Whether a Bazel repository rule can read a user-defined flag. The discussion inferred that it cannot from the Bazel documentation.
- Whether ocx-mirror builds a `VendorPackage` value; step I1.3 runs the satellite check before the ocx side may ship.
- Compatibility of the sync for a build that sets `OCX_MANAGED_CONFIG` today: it gains one fetch and the config's mirrors and registries, and an unreachable address fails the build. Marked `unknown` until the third open question is answered.
- Whether `--repo_env` values reach the process a module extension starts; step P3.5 shows it with the required-source case.
- Windows and macOS hosts and a real remote execution cluster: proven by CI only.
:::

## Contract wave

Committed once on the feature branch before any pipeline starts. It holds the complete command-line surface, the manifest type, the stubbed core, the regenerated goldens and the acceptance tests.

- [x] **Step CW.1 — switch, variable, carrier (complete, not a stub).** New `crates/ocx_cli/src/options/vendor_patches.rs` after the pattern of `options/consent.rs`; register it in `crates/ocx_cli/src/options.rs`; flatten it into `Vendor` (`command/vendor.rs:15-30`) and `PackageVendor` (`command/package_vendor.rs:13-24`). Declare `OCX_VENDOR_PATCHES` in `crates/ocx_env/src/vars.rs` (boolean, public, `on_invalid = Error`); its first doc line is the summary `cli.json` shows. Add the row for the flag and its variable to `NON_ROOT` in `crates/ocx_cli/tests/help_surface.rs:223`. Define `VendorPatches` beside `VendorRequest` (`crates/ocx_package_manager/src/tasks/vendor.rs:55-68`), replace nothing else, and set the field in both `execute` functions and in the struct literals of that file's tests; `ocx vendor` reads `no_patches_repositories()` as `command/direnv_export.rs:190` does. Unit tests: `vendor_patches_flag_pair_resolves_neither_on_and_off`, last one wins, both commands accept both flags, the help of each flag carries its env tag.
  - Covers: C-001, C-002
- [x] **Step CW.2 — manifest type and stubbed core.** Add `patches` to `VendorPackage` (`crates/ocx_package/src/vendor.rs:70-82`) as a list of `PinnedIdentity`, skipped when empty; extend `crates/ocx_package/src/vendor/example.json` with one patched package and one companion row and keep `crates/ocx_package/tests/vendor_example.rs` green; raise the floor in `crates/ocx_cli/src/api/data/identity_rows.rs:453` if its test counts the new rows. In `PackageManager::vendor`, a request with `VendorPatches::Baked` that is not `--manifest-only` returns an error with a message of its own ("not built yet"). Extend `VendorComposition` (`composer.rs:866`) with the companion placements and overlay rows as empty fields.
  - Covers: C-009 (shape), C-003, C-010
- [x] **Step CW.3 — acceptance tests, red.** In `test/tests/test_vendor_parity.py`, beside the test at `:214` and with its fixtures: the patched environment equals the oracle of C-004 for each tier; the companion's files are in the tree; a launcher run shows the patched variable; `test_vendor_patches_variable_opts_in_and_the_no_flag_overrides`; `test_vendor_patches_manifest_lists_the_applied_companions`, which also asserts that the report side of the manifest equals the unpatched run's; the same manifest bytes when no patch applies; a companion with a dependency of its own whose binary reaches `PATH` through the launcher; a project package with `no-patches = true`; the launcher set and the absence of an `e/` directory for companions (C-007); `--offline` with the companion in the store; one case under a `config.v2` rule set (helpers `push_rule_set`, `push_config_v2` in `test/src/documents.py`); a vendor run in the home of step CW.4 (C-015). Failure cases, once per mode: a companion with no build for the platform and a rule that cannot be evaluated each fail and leave the target as it was; each asserts the slug of its cause in the error document, so the stub's error does not satisfy it. Each new case is shown red on the contract-wave binary before the wave is committed. `test_matching_patch_rule_leaves_manifest_byte_identical` is not edited.
  - Covers: C-003…C-009, C-011, C-012, C-015, S-001…S-004
- [x] **Step CW.4 — characterization, green.** In `test/tests/test_managed_config.py`: `ocx config update` in a home with no `config.toml`, with `OCX_MANAGED_CONFIG` and `OCX_NO_CONFIG_REFRESH=1`, exits 0 and a second run reports the config as current; with no source it exits 0 and stores nothing. In `test/tests/test_vendor_parity.py`: `--manifest-only` writes the same bytes with the switch on and off. These are green on the contract-wave binary. If the first is red, stop: contract C-104 has no base and the plan goes back to the owner.
  - Covers: C-014, C-010
- [x] **Step CW.5 — goldens and generated pages.** Regenerate the goldens under `crates/ocx_schema/tests/golden/` (`cli.json`, `cli-schema.json`, `surface.json`, `vendor-manifest.json`; the command is at `golden_schemas.rs:7-24`), the SDK goldens under `crates/ocx_sdkgen/tests/golden/`, and the reference pages with `task website:reference:generate`. Read each diff: only the flag pair, the variable and the `patches` property may appear. Run `task contract:lint`; add a case to `crates/ocx_schema/contract/lane/cases.toml` only if it asks for one; the file is in this wave's set for that case, and the ledger of the same gate belongs to I1. The commit subject names the schema change.
  - Covers: C-001, C-002, C-009 (published shape)

Check: `cargo test -p ocx vendor`, `cargo test -p ocx --test help_surface`, `cargo test -p ocx_package`, `cargo test -p ocx_schema`, `cargo test -p ocx_sdkgen`, `task website:reference:check`, and the new acceptance cases by name.

## Parallelization

| Pipeline | Repo | Scope | Expected Files | Wave | Depends on | Marks | Status |
|---|---|---|---|---|---|---|---|
| CW | . | C-001, C-002, C-003, C-009 (shape), C-010, C-014; red tests for C-004…C-009, C-011, C-012, C-015, S-001…S-004 | `crates/ocx_cli/src/options/vendor_patches.rs`, `crates/ocx_cli/src/options.rs`, `crates/ocx_cli/src/command/vendor.rs`, `crates/ocx_cli/src/command/package_vendor.rs`, `crates/ocx_cli/src/api/data/identity_rows.rs`, `crates/ocx_cli/tests/help_surface.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/vars/tests.rs`, `crates/ocx_package/src/vendor.rs`, `crates/ocx_package/src/vendor/example.json`, `crates/ocx_package/tests/vendor_example.rs`, `crates/ocx_schema/tests/golden/cli.json`, `crates/ocx_schema/tests/golden/cli-schema.json`, `crates/ocx_schema/tests/golden/surface.json`, `crates/ocx_schema/tests/golden/vendor-manifest.json`, `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_sdkgen/tests/golden/`, `website/src/content/docs/reference/environment.md`, `website/src/content/docs/reference/command-line/commands.md`, `website/src/content/docs/reference/command-line/index.md`, `website/src/content/docs/reference/command-line/package-publishing.md`, `test/tests/test_vendor_parity.py`, `test/tests/test_managed_config.py` | 1 | — | | merged |
| P1 | . | C-004, C-005, C-006, C-007, C-008, C-009, C-010, C-011, C-012, C-013, C-015 | `crates/ocx_package_manager/src/tasks/resolve.rs`, `crates/ocx_package_manager/src/tasks/vendor.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_package_manager/src/tasks/patch_discovery.rs`, `crates/ocx_package_manager/src/composer.rs`, `crates/ocx_package_manager/src/error.rs`, `crates/ocx_package_manager/src/patch/evaluate.rs`, `crates/ocx_package_manager/src/patch/error.rs`, `crates/ocx_store/src/file_structure/vendor_layout.rs` | 2 | CW | hard | merged |
| P2 | . | prose for S-001…S-004, S-008; records | `website/src/content/docs/guides/vendor.mdx`, `website/src/content/docs/reference/vendor-manifest.md`, `website/src/content/docs/explanation/patches.mdx`, `website/src/content/docs/guides/patch-packages.mdx`, `website/src/content/docs/guides/manage-config-centrally.mdx`, `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md`, `.claude/artifacts/plan_vendor_rules_ocx.md`, `agentic/rules/subsystem-package-manager.md`, `.claude/rules/subsystem-package-manager.md`, `.opencode/rules/subsystem-package-manager.md`, `grimoire.lock` | 2 | CW | | merged |
| I1 | . | the ocx gates and the satellite check; C-001…C-015 end to end | `crates/ocx_schema/contract/ledger.toml`, `test/SUITE_FLOOR` | 3 | P1, P2 | | merged |
| P3 | rules_ocx | C-101…C-108, S-005…S-008 | `ocx/extensions.bzl`, `ocx/private/repo_utils.bzl`, `ocx/private/set_repo.bzl`, `ocx/private/vendor_manifest.bzl`, `ocx/tests/repo_utils_test.bzl`, `ocx/tests/set_repo_test.bzl`, `ocx/tests/policy_test.bzl`, `ocx/tests/vendor_manifest_test.bzl`, `scripts/check_ocx_interface.py`, `scripts/tests/test_check_ocx_interface.py`, `AGENTS.md`, `docs/concepts/config-chain.md`, `docs/concepts/design.md`, `docs/reference/environment.md`, `docs/guides/remote-cache.md`, `docs/extensions.md`, `e2e/patches/MODULE.bazel`, `e2e/patches/BUILD.bazel`, `e2e/patches/run.sh`, `scripts/ocx_under_test.sh`, `scripts/ocx_under_test_test.sh`, `.github/actions/ocx-under-test/action.yml`, `taskfile.yml`, `e2e/rbe/ocx-under-test.txt` | 3 | P1 | review | merged |
| I2 | . | integration of both repositories; S-005…S-008 against the branch build | `.claude/artifacts/plan_vendor_site_patches_integration.md` | 4 | I1, P3 | | merged |

The contract wave's stub edits in `crates/ocx_package_manager/src/tasks/vendor.rs` and `crates/ocx_package_manager/src/composer.rs` are listed under P1, the pipeline that owns those files afterwards; step CW.1 and CW.2 name them.

```mermaid
graph TD
    accTitle: Pipeline waves
    accDescr: The contract wave comes first. The core and the docs run in parallel. The ocx gates and the rules_ocx pipeline follow the core. The integration of both repositories is last.
    subgraph W1["Wave 1"]
        CW[CW switch, manifest, goldens, tests]
    end
    subgraph W2["Wave 2 — parallel"]
        P1[P1 patched tree in the package manager]
        P2[P2 docs and records]
    end
    subgraph W3["Wave 3 — parallel"]
        I1[I1 ocx gates and satellite check]
        P3[P3 rules_ocx]
    end
    subgraph W4["Wave 4"]
        I2[I2 both repositories together]
    end
    CW --> P1
    CW --> P2
    P1 --> I1
    P2 --> I1
    P1 --> P3
    I1 --> I2
    P3 --> I2
```

**Critical path:** CW → P1 → P3 → I2 (bounds wall-clock time)

**Shippable after wave:** 3 — the `ocx` side lands alone once I1 is green, the satellite check included: the switch is off by default and rules_ocx at the head of pull request 36 keeps working unchanged.

**Parallelization justification:** P1 is one pipeline, not four. The compose overlay, the tree writer, the failure rule and the manifest fill all edit `tasks/resolve.rs`, `tasks/vendor.rs` or `composer.rs`, so no file-disjoint cut exists between them.

## Pipeline steps

Each step is a brief for a fresh agent. Read this plan's contracts and `.agents/discussions/vendor-site-patches.md` first. Run the narrowest test the step touches; never `task verify`.

### P1 — the patched tree in the package manager

Rules to read: `.claude/rules/subsystem-package-manager.md`, `.claude/rules/subsystem-launcher.md`, `.claude/rules/quality-rust-errors.md`.

- [x] **Step P1.1 — patch set for a vendor run.** Lift the patch-set build out of `resolve_env_with_attribution` (`tasks/resolve.rs:647-724`) so `compose_vendor` (`:605-620`) can call it with the request's platform and the `no_patches` set of `VendorPatches::Baked`. Add the vendor-lane projection of a companion: the logic of `compose_companion` (`composer.rs:181-201`) under `ComposePaths::vendor(keys)` in place of host paths. Return, per companion, its install information, its closure, its overlay rows with provenance and the packages that matched it, in `VendorComposition`. Remove the "No patch overlay" sentence from the doc of `compose_vendor`. Unit tests beside `vendor_rows_render_to_the_home_rows` (`composer.rs:5170`) and the v2 test at `resolve.rs:9879`. The existing overlay tests of `resolve.rs` pass unchanged.
  - Files: `crates/ocx_package_manager/src/tasks/resolve.rs`, `crates/ocx_package_manager/src/composer.rs`
  - Covers: C-004, C-011, C-012, C-013
- [x] **Step P1.2 — keys, tree and record.** Resolve the patch set in `select` (`tasks/vendor.rs:237`), before `build_manifest`, only when the request is `VendorPatches::Baked` and not `--manifest-only`; `select` runs for every request (`:134`), so under `--manifest-only` it resolves no patch set and fetches no companion (C-010). Pass one deduplicated digest set to `package_keys_of` (`:535`): the selection's closure, each companion and each package of each companion's closure. Place every package of that set that the base closure does not hold with the writer other packages use (`place_package`, `:685`; `setup_vendored`, `tasks/pull.rs:480`). In `write_launchers` (`:736-781`) add a `PackageRow` for each of them and the overlay `EnvVarAttribution` rows after the base rows; one row per package. Skip them in the entry-point loop (`write_entrypoints`, `:961-1016`): no `entrypoints_dir`, no `e/` directory, no launcher. Unit tests: a companion for two packages is placed once; a companion dependency the base closure lacks has its own key and row; every written record passes `DirectRecord::validate`; the launcher set equals the unpatched run's; a `--manifest-only` request with `Baked` resolves no patch set.
  - Files: `crates/ocx_package_manager/src/tasks/vendor.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_store/src/file_structure/vendor_layout.rs` (only if a key helper is missing)
  - Covers: C-005, C-006, C-007, C-010
- [x] **Step P1.3 — nothing is skipped.** Give the patch-set build a vendor posture in which every `Skip` and `SkipWithWarning` outcome is an error: `project_matched` (`tasks/resolve.rs:1020-1241`), `apply_dispositions` (`tasks/patch_discovery.rs:1838`), `install_v2_companions` (`:2372`), with the mode table of `patch/evaluate.rs:474-498` as the reference. `ocx exec` keeps its posture. Reuse `RequiredCompanionFailed` and the `PatchError` variants; `VendorError::Package` already delegates the exit code (`tasks/vendor.rs:98-123`). Unit tests per mode and per patch world; one test that the error is returned before `publish`.
  - Files: `crates/ocx_package_manager/src/tasks/resolve.rs`, `crates/ocx_package_manager/src/tasks/patch_discovery.rs`, `crates/ocx_package_manager/src/patch/evaluate.rs`, `crates/ocx_package_manager/src/patch/error.rs`, `crates/ocx_package_manager/src/error.rs`
  - Covers: C-008
- [x] **Step P1.4 — manifest fill and the stub's removal.** In `build_manifest` (`tasks/vendor.rs:397-417`) add a `VendorPackage` row without `entrypoints_dir` for each placed companion package and fill `patches` on each package a companion was applied to. Leave the report side of the manifest as it is. Remove the "not built yet" error of step CW.2 and its slug, and regenerate the goldens and reference pages that held the slug (the list is in the report of step CW.5). Unit test: the report side equals the unpatched run's. Run the acceptance cases of step CW.3 by name; all are green now. Run `cargo test -p ocx_schema`: the manifest golden of step CW.5 must not move, because this step changes no type.
  - Files: `crates/ocx_package_manager/src/tasks/vendor.rs`
  - Covers: C-009, C-003, C-015

### P2 — docs and records

Rules to read: `.claude/rules/docs-style.md`, `.claude/rules/docs-quality.md`, `.claude/rules/subsystem-website.md`. No migration prose.

- [x] **Step P2.1 — website prose.** `guides/vendor.mdx`: a section on patches with the three forms of the switch, the failure rule, that `--manifest-only` ignores the switch, and one paragraph on Bazel: local use works as expected; a remote cache shared by clients and CI needs one managed config address and one switch for all of them, for example in the repository's checked-in `.bazelrc`. `reference/vendor-manifest.md`: the `patches` field, two sentences. `explanation/patches.mdx`: what a vendor run does with a patch world, beside the list at line 89. `guides/patch-packages.mdx` and `guides/manage-config-centrally.mdx`: one pointer each. Do not edit `reference/environment.md` or `reference/command-line/**`; the contract wave generated them.
  - Covers: S-001…S-004, S-008
- [x] **Step P2.2 — records and rule source.** In `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md` amend rows OQ-31 (line 267) and DV-8 (line 299) inline with `(amended 2026-12-20, #822)`: a vendored environment carries patches on opt-in; row R-4 (line 225) gains one clause: the rule may run `ocx config update` into the scratch home. In `.claude/artifacts/plan_vendor_rules_ocx.md` annotate C-006 (line 107) and line 475 the same way. Edit the statement that the overlay is execution-time only in `agentic/rules/subsystem-package-manager.md`, then run `task agentic:check` and commit the source, `grimoire.lock` and the renders it writes together.
  - Covers: records of C-004, C-104

### I1 — the ocx gates and the satellite check

- [x] **Step I1.1 — compat gate.** Run the contract gate on the manifest and `cli.json`. Add a row to `crates/ocx_schema/contract/ledger.toml` only if the gate asks for one; an additive optional field is expected to pass without.
- [x] **Step I1.2 — floors and gates.** Raise `test/SUITE_FLOOR` by the number of new cases. Run `task verify:scoped --force`, then the five parts of the pull request lint job.
- [x] **Step I1.3 — satellite check.** `OCX_MIRROR_DIR=/home/mherwig/dev/ocx-sh/ocx-mirror task satellite:verify`, because `ocx_package` is an ecosystem crate and `VendorPackage` gained a field. Green is a condition for shipping the ocx side. If it is red, stop and add an ocx-mirror pipeline to this plan; the fix lands in the same series.

### P3 — rules_ocx

Checkout `/home/mherwig/dev/ocx-sh/rules_ocx`, in its own worktree, on `hex/vendor-site-patches` from the head of `hex/bazel-rbe-rules-ocx`. Read that repository's `AGENTS.md` first. The `ocx` binary under test is the build of the ocx feature branch, given through `OCX_INSTALL_BINARY` and `OCX_INSTALL_BINARY_SHA256` (`scripts/ocx_under_test.sh:5-13` shows the pin-file route CI uses).

- [x] **Step P3.1 — invariant and guard.** Rewrite invariant 5 and the argv list (`AGENTS.md:157-176`): a rule may run `ocx config update` into its scratch home; `ocx config setup` stays forbidden; the client's home is never read. Let `scripts/check_ocx_interface.py` (`:74`, `:91-93`) allow `config update` in the one helper that builds that argv and in its test; extend the guard's own test with one allowed and one refused case.
  - Covers: C-106
- [x] **Step P3.2 — attribute, argv, environment.** Add `patches` to `CONFIG_ATTRS` (`ocx/private/repo_utils.bzl:348-376`) and to the `_project` and `_package` tag classes (`ocx/extensions.bzl:62-160`); pass it at `extensions.bzl:457`. In `vendor_args` (`ocx/private/set_repo.bzl:216-277`) add the flag for `"on"` and `"off"` and nothing for `manifest_only`. Add `OCX_VENDOR_PATCHES` to `OCX_ENV_CLASSES` as a site row and update the pinned counts: site 10 to 11 in `ocx/tests/policy_test.bzl:24`, the passthrough list in `ocx/tests/repo_utils_test.bzl:248-268`, the numbers in `AGENTS.md:269-300`. Keep `patches` out of the fact inputs (`ocx/private/facts.bzl:53-72`). Unit tests after `_vendor_args_test_impl` (`ocx/tests/set_repo_test.bzl:247-300`): `vendor_args_patches_four_states_test`, and `manifest_only_args_carry_no_patches_flag_test` for every value of `patches`.
  - Covers: C-101, C-102, C-103
- [x] **Step P3.3 — reader and reproducibility.** Add a case to `ocx/tests/vendor_manifest_test.bzl` with a `patches` field and a companion row without `entrypoints_dir`; `parse_manifest` and `cross_check` accept it. In `_ocx_set_repo_impl` (`ocx/private/set_repo.bzl:445-449`) do not return `reproducible = True` under the conditions of C-105; unit test.
  - Covers: C-105, C-107
- [x] **Step P3.4 — sync step.** One helper in `ocx/private/repo_utils.bzl` builds the `config update` argv and runs it through `execute_ocx`; it returns whether a source was configured, read from the JSON report. Call it unless `no_config` is set, in `_ocx_set_repo_impl` between `make_isolated_ocx_env` (`set_repo.bzl:386`) and the vendor run (`:387`), and in the extension before its `--manifest-only` run (`extensions.bzl:272-289`), each with that run's environment and home. Add a hint for its failure, and a hint for exit 64 on an unknown vendor flag (`SYSEXIT_HINTS`, `repo_utils.bzl:124-135`; the table is pinned by `repo_utils_test.bzl:575`). Unit tests: `sync_step_test` for a configured source, no source and `no_config`; `sysexit_hint_unknown_vendor_flag_test`. If the third open question is answered the other way, the helper runs in `_ocx_set_repo_impl` only, and only when the switch is effectively on.
  - Covers: C-104, C-108
- [x] **Step P3.5 — end to end.** A new module `e2e/patches` after `e2e/install_binary`: a local registry holds a tool, a companion and a managed config that patches the tool. Runs: nothing set gives the unpatched tree; variable and address in `--repo_env` give a tool that sees the patched variable; `patches = "off"` with the variable set gives a tree without patches; `patches = "on"` with no address builds; a changed variable shows a new fetch; a config file, given through the `config` attribute, that requires a managed source builds from module resolution on when the address is supplied.
  - Covers: S-005, S-006, S-007, S-008
- [x] **Step P3.6 — docs.** `docs/concepts/config-chain.md:52-63` and `docs/concepts/design.md:16`: patches reach a vendored set on opt-in, and the rules sync a managed config. `docs/reference/environment.md`: the new variable and the changed counts. `docs/guides/remote-cache.md:52-60`: a patched tree depends on the environment and on a remote document; a lane that writes the shared contents cache uses a digest-pinned address or `patches = "off"`. Name the shared-cache rule: one address and one switch for clients and CI. State the two pins: `patches = "off"` keeps patches out, `no_config` keeps all site configuration out. Regenerate `docs/extensions.md` with `bazel run //docs:update`. Run `task verify`.
  - Covers: S-008, C-105 (prose)

- [x] **Step P3.7 — a pull request build as the ocx under test, and the new module in CI.** Owner goal, 2026-12-21: the rules_ocx CI runs against a deployed pull request build of the ocx branch. Today `scripts/ocx_under_test.sh` accepts only `ghcr.io/ocx-sh/ocx/cli[:tag]@sha256:<hex>` signed by `release.yml@refs/heads/main`. A pull request build is published to `ghcr.io/ocx-sh/dev/cli` and signed by `release.yml@refs/heads/<branch>`. Let the pin file carry an optional second line `signer-ref: refs/heads/<branch>`; with it the script accepts the dev package and builds the trust policy for exactly that ref, anchored, with every regex character of the ref escaped. Without the line nothing changes. The digest stays mandatory and the refusal on the default branch and in a merge group stays. Extend `scripts/ocx_under_test_test.sh`: a dev address without the line is refused; a ref with a regex character is escaped; a release address with the line is refused. Wire `e2e/patches` into the task the pull request CI runs (`taskfile.yml`), beside `e2e/install_binary`. The pin file itself is written in step I2.1, after the build exists.
  - Covers: S-005 (in CI)

### I2 — both repositories together

- [x] **Step I2.1 — rules_ocx against the branch build.** Locally first: build `ocx` from the feature branch and run the rules_ocx `task ci:test` and `e2e/patches` against it through `OCX_INSTALL_BINARY`. Then, with the ocx pull request open: dispatch `release.yml` with `mode=dev` on the branch, write the build's digest address and the `signer-ref` line into rules_ocx `e2e/rbe/ocx-under-test.txt`, push, and see the rules_ocx pull request checks green. Record the head SHAs, the build address and both results in `.claude/artifacts/plan_vendor_site_patches_integration.md`.
- [x] **Step I2.2 — review.** `/hex-review` over both ranges. The security seat reads P3: a rule now fetches a remote document that changes the environment of every action.

## Testing strategy

- Unit: the flag pair, variable and carrier (CW.1), the vendor-lane projection and the posture (P1.1, P1.3), keys and records (P1.2), the Starlark argv, sync and reader tests (P3.2 to P3.4).
- Acceptance: the cases of CW.3 in `test/tests/test_vendor_parity.py`, both patch worlds, both tiers; C-014 in `test/tests/test_managed_config.py`.
- End to end: `e2e/patches` in rules_ocx (P3.5), run against the branch build in I2.1.
- Unchanged and still green: `test_matching_patch_rule_leaves_manifest_byte_identical`, the overlay tests of `tasks/resolve.rs`, the schema goldens from step CW.5 on.
- Not run locally: the full acceptance suite, Windows, macOS and a real remote execution cluster. The pull request checks cover the first three.

## Rollback

1. The switch is off by default, so reverting the P1 merge leaves a flag that reports "not built yet" and no changed tree.
2. A full revert removes the flag pair, the variable and the manifest field. This is free before 0.7.0 is released and a breaking change after it.
3. rules_ocx: reverting the branch restores invariant 5 and the guard; `"auto"` with no variable set never changed a tree.

## Risks

| Risk | Mitigation |
|---|---|
| The names freeze with 0.7.0 | The first open question is answered at plan approval, before the contract wave. |
| A rule fetches a remote document that changes every action's environment | Patches are opt-in; `patches = "off"` pins a repository against patches and `no_config` against all site configuration; `reproducible` is not claimed; the docs tell cache-writing lanes to pin the address by digest; P3 carries the `review` mark and the security seat reads it. |
| An unreachable address fails a build that set `patches = "off"` | Named in S-006 and the docs; it is the cost of the recommended answer to the third open question, which the owner may turn down. |
| A variable in one developer's shell splits the remote cache without an error | Documented; `patches = "off"` is the pin; two manifests can be compared through `patches`. |
| `tasks/resolve.rs` is large and its overlay tests are dense | P1 carries the `hard` mark; step P1.1 changes no behaviour of `ocx exec`, and the existing tests prove it. |
| A moved tag behind an unchanged address is not fetched again | Documented in both repositories. |
| ocx 0.7.0 is released before this lands | Then rules_ocx raises `MIN_OCX_VERSION` to the release that has the flag for `"on"` and `"off"`; `"auto"` and module resolution pass no flag and keep working. |

## Open Questions

- [NEEDS CLARIFICATION: which names do the flag pair, the variable and the rules_ocx attribute values get?] Recommended: `--vendor-patches`, `--no-vendor-patches`, `OCX_VENDOR_PATCHES`, and `patches = "auto" | "on" | "off"` — the variable is global and takes effect in two commands only, so its name must say "vendor"; rule IC-13 then fixes the flag. Checked and rejected: `--patches` (its variable `OCX_PATCHES` exists as a JSON document, `crates/ocx_env/src/vars.rs:188`, and `ocx.toml` has a per-package `no-patches` key); `--apply-patches`, `--include-patches`, `--site-patches` (their variables read as if they also governed `ocx exec`, where patches always apply; `--include` is a name the vocabulary lint already knows, `crates/ocx_schema/contract/lane/vocabulary.toml:283`); `--patched` (its `--no-patched` form does not read); `--with-patches` (the `--with-*` flags take a value: `--with-tags`, `--with-description`). No existing flag starts with `--vendor-`.
- [NEEDS CLARIFICATION: does an opted-in vendor run fail on a rule or companion in `optional` mode too?] Recommended: yes, in every mode — the settled wording has no exception, and a vendored tree is permanent, so a skip nobody sees stays in the remote cache. A platform that lacks a companion is vendored with `--no-vendor-patches`. The cost: one optional companion without a build for one platform blocks patched trees for that platform.
- [NEEDS CLARIFICATION: when does rules_ocx run `ocx config update`: before every `ocx` run that loads configuration, or only in the repository rule when patches are on?] Recommended: before every such run, at module resolution too, unless `no_config` is set — a fleet whose config file requires a managed source otherwise fails at module resolution with exit 78 before any patch is baked; the rule needs no copy of the boolean grammar of `ocx`; and "a managed config the build can see is used" is one rule. The cost, raised by the cross-model review: a build with `patches = "off"` still syncs, so it gains the config's mirrors and registries and fails when the address cannot be reached; `no_config` is then the only switch that ignores the address. The other answer keeps `patches = "off"` builds exactly as today and leaves the required-source case failing at module resolution.

## Notes

- Grant (owner, 2026-12-20, typed during `/hex-execute`): "all required permissions granted, including pushing on top of the existing PR and finalizing it later". It covers the rules_ocx branch and worktree. This run still pushes nothing; the push is `/hex-finalize`'s.
- The owner started `/hex-execute` without answering the three open questions, so the run proceeds on the three recommendations.
- Review (2026-12-21): one call, three rounds, verdict Approve on a green scoped gate (ledger `plan_vendor_site_patches/.`). Round 1 found two blocking defects, both fixed: patch discovery failed open for an optional tier, and companions skipped the trust check a vendor run gives every base package. Rounds 2 and 3 closed the offline case (a root whose patches were never looked up fails with exit 81), the PATH order of a companion dependency that only adds entry points, and entry-point launchers without the private patch overlay. Rejected with evidence: discovery scope (equals `ocx install`), two names for one digest (a parity test holds both root orders). rules_ocx: no blocking finding; the pin for an unreleased build is now refused on main for every event.
- Integration record (step I2.1, 2026-12-21): the rules_ocx module `e2e/patches` ran 8 of 8 green, locally and in CI (rules_ocx `verify-basic` run 50822897944 on `065d208`), against `ghcr.io/ocx-sh/dev/cli:0.7.0-pr873_20261221134316`, the signed build of ocx pull request 873 made by `release.yml` in `dev` mode. ocx: pull request checks green on the pushed head, `verify-deep.yml` run 50830597445 green except `Satellite Contract (ocx-mirror)`, which fails the same five cases on `main`. After review round 3 three fixes went in (a reference page over the DOM gate, the Windows skip ceiling, two fence languages in rules_ocx); one more read-only review pass over that delta returned Approve with one wording correction in `test/limits/README.md`.
- Open for the owner: (1) a non-root Bazel module can set `patches` for its own tools, and its `config` file can name a managed source the sync fetches; documented in rules_ocx `docs/concepts/config-chain.md`, not restricted. (2) No failure message of a patched run names `--no-vendor-patches`; adding a hint changes published error text. (3) The vendor lane revalidates descriptors (as a fresh install does) instead of reading recorded pins. (4) A module extension that failed on the managed config stays failed until `bazel shutdown`, because the extension reads no environment variable.
- Owner goal (2026-12-21): after execution a review and fix loop of at most three rounds, then a pull request for ocx and the push onto rules_ocx pull request 36, both finalized, with the rules_ocx CI run against a deployed pull request build of the ocx branch. Step P3.7 and the second half of I2.1 exist for it.
- `crates/ocx_package_manager/src/lib.rs` and one literal in `tasks/resolve.rs` changed in the contract wave (the re-export of `VendorPatches`, two empty fields); both belong to P1 afterwards.
- The stub of step CW.2 added the error slug `vendor_patches_not_built`; the goldens of step CW.5 hold it until step P1.4 deletes the stub and regenerates them.
- Contract wave done on 2026-12-21: `8af7a8b1d`, `54cc1c0f2`, `ce68e8a67`, `346969826`, `32020425a`, `466db649d` (all local). Outside the declared set: `crates/ocx_sdkgen/src/python.rs` and `crates/ocx_sdkgen/src/java/tables.rs` (two pinned counts of public variables, 57 to 58) and the generated page `website/src/content/docs/reference/exit-codes.md` (the stub slug).
- Found by the test writer: `ocx --offline env` reports exit 79 `package_not_found` for a companion that is not in the store, where the error taxonomy says 81. Step P1.4 settles the code by running it and aligns the one test.
- Amended during execution (2026-12-21): C-009 (`written_bytes`), C-015 (the environment of the sync) and the offline edge case (cached layers count as present), each after the implementation showed the first wording could not hold.
- Hand path of this run: the contract wave, P1 and I1 are one sequential chain and commit on the feature branch in the `tri` worktree, which keeps one build cache; their file sets are checked per commit range. P2 and P3 have worktrees and branches of their own.
- rules_ocx walks `p/` itself and needs no new manifest field to find a companion's files.
- Scenarios S-007 and S-008 and the decision on what an opted-in Bazel run bakes rest on items the discussion holds as tentative, proposed by the assistant. Approving this plan accepts them.
- The discussion's other tentative items are assumptions of this plan: both site models are supported; a patched tree follows the machine that vendored it; a patched tree enters a shared repository contents cache only from a lane whose address is pinned.
