# Research: vendor and site patches, codebase recon

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822), discussion `.agents/discussions/vendor-site-patches.md`
**Expires:** 2027-03-20 (code references are to branch `tri` at d0250e48c; re-check after any change to `tasks/resolve.rs`, `tasks/vendor.rs` or `patch/snapshot.rs`)

## Direct Answer

Vendor skips patches by construction, not by a switch. A patch needs three things to reach a vendored tree: the vendor lane must call the patch set builder, companion content must be copied into the tree, and the overlay must be written into the baked launcher record. Nothing in the snapshot file records which patches applied to which package, and the `[facts]` a rule matches on are not pinned.

## Findings

### 1. Vendor today

- `crates/ocx_package_manager/src/tasks/vendor.rs:759` `write_launchers` calls `manager.compose_vendor(&roots, keys)`.
- `crates/ocx_package_manager/src/tasks/resolve.rs:605-611` calls `composer::compose(packages, store, false, &ComposePaths::vendor(keys))`. No patch argument. The comment at `resolve.rs:600` reads "No patch overlay, no `--env` rows: a patch names a host path and a vendored directory has none."
- `ocx env` goes through `resolve_env_with_attribution` (`resolve.rs:647`), which calls `build_site_patch_set(..)` at line 675. Vendor never reaches it.
- Manifest (`crates/ocx_package/src/vendor.rs:24-113`): `schema_version`, a flattened `InspectReport` as `report`, optional `vendor` with `link_mode`, `packages[]` and `launchers[]`. A package row holds `identity`, `package_dir`, `content_dir`, `entrypoints_dir?`, `symlinks[]`, `hardlinks[]`. A launcher row holds `name`, `launcher_path`, `record_path`. No per-package patch list.
- Contracts a patch would touch: plan C-005, `environments[]` equals `ocx --format json env --pinned` for "an install in a home H with no patches configured" (`.claude/artifacts/plan_vendor_rules_ocx.md:365`); plan C-006 and V-20b, the manifest is byte-identical with and without a matching `[patches]` rule (`:366`, `:472`).
- One tree covers one platform (`-p`, `request.platform`). Launcher blobs come from `ocx_store::shim::blob_for(&request.platform)` (`tasks/vendor.rs:744`).

### 2. Patches on the exec path

- World selection: `build_site_patch_set` (`resolve.rs:734`). A v2 world runs `build_site_patch_set_v2` (`:943`); otherwise the v1 descriptor path from the `[patches]` table.
- v2 flow: each admitted package is matched under each identity it composes under; `compose_matches_v2` (`:986`) evaluates the rule sets; `project_matched` (`:1020`) projects each companion once through `compose_companion`.
- Overlay order: compose output, then the companion overlay, then scope `[env]` and `--env` (`resolve.rs:622-627`, `:711-721`).
- Opt-out per package: `scope.opt_out()`; `system_required` overrides it (`:810-815`).
- Effect of an applied patch: a companion package is pulled to disk and its env entries are overlaid with `PatchProvenance`. The companion's own entry-point launchers are not on `PATH` (`RootRole::Graft`, `crates/ocx_package_manager/src/composer.rs:129-137`).
- Selectors: `OCX_PATCHES` (`context.rs:506`), `OCX_PATCH_SNAPSHOT` (`context.rs:522`, sole selector while set), `config.v2` `patches.sources`.

### 3. Matcher inputs

`MatchSubject` (`crates/ocx_script/src/matching.rs:42-66`) has four fields.

| Matcher field | Reads | Fixed by the package digest |
|---|---|---|
| `package:identifier` | registry and repository the package composes under | no, aliases add names |
| `package:digest` | platform manifest digest | yes |
| `annotation:<key>` | platform manifest annotations | yes |
| `fact:<name>` | the folded `[facts]` table from config | no, varies by host and tier |

Kinds: `literal`, `glob`, `version`, `present`, `always`, `script`. The Starlark `ctx` exposes `ctx.package.identifier`, `ctx.package.digest`, `ctx.package.annotations` and `ctx.facts` (`matcher.rs:299-318`). It has no OCX version, time, host, environment or filesystem access. The code detects no host facts; `facts` are config-declared strings only, although `.claude/artifacts/adr_patch_config_v2.md:87` (C3) says "host facts".

### 4. Freeze

- `ocx patch freeze` (`patch_freeze.rs`) writes `patches.snapshot.json` beside `ocx.lock`, for the host platform.
- Version 2 (`crates/ocx_package_manager/src/patch/snapshot.rs:61-74`): `version`, `companions` (`registry/repo:tag` to digest), `descriptors` (`registry/repo` to manifest digest).
- Version 3 (`:85-95`): `version`, `companions`, ordered `rule_sets[{source, digest}]`. Written only when a rule set is pinned.
- Not pinned: `[facts]`, the identity names, the matcher semantics of the running binary.
- No per-package outcome is recorded. `.agents/discussions/patch-system-v2.md:166` says "freeze pins inputs, not the outcome per package".
- Under an active snapshot, companion pins come from the snapshot alone and nothing is written. Version 3 rule sets are fetched by digest and still matched at run time against the live subject and facts.

### 5. Launcher path

- Vendor writes `NAME.launch` records of kind `direct` (`tasks/vendor.rs:766`, `crates/ocx_launch/src/launch.rs:36`). `DirectRecord` carries `packages: Vec<PackageRow>` and `env: Vec<EnvVarAttribution>` (`:64-66`). The env is baked at vendor time; a vendored launcher evaluates no patch at run time.
- A home launcher of kind `package` re-enters `ocx launcher exec`, where the patch overlay runs.
- [ocx-sh/ocx#803](https://github.com/ocx-sh/ocx/issues/803) is open: vendored launchers do not apply the `[env]` table of `ocx.toml` (`vendor-manifest.md:40`).

### 6. Consumers

- `/home/mherwig/dev/ocx-sh/rules_ocx` has no patch attribute and no `patch_snapshot` string today.
- `.claude/artifacts/system_design_vendor_rules_ocx.md:349-350` and `.claude/artifacts/plan_vendor_rules_ocx.md:596` record `patch_snapshot` as removed from the `ocx.project` and `ocx.package` tag classes.
- `rules_ocx/ocx/private/facts.bzl` already hashes `index_lookups` files into the lock fact. A snapshot file would become a declared input there or as a new `ocx.project` attribute.
- `crates/ocx_cli/src/command/export.rs:62` already tells the user to freeze and set `OCX_PATCH_SNAPSHOT` before an export.

### 7. Prior rulings

- OQ-31 (`.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md:267`) and DV-8 (`:299`) keep patches out. The record is in the architect's voice; no owner ruling on these rows was found.
- Owner, 2026-12-04 (`.agents/discussions/patch-system-v2.md`, vendor entries): "the patches should go into the vendor package and also impact its environment. This seems to be a gap and actually kind of important", possibly behind `--patches` / `--no-patches`. The owner had assumed vendoring already covered patches because companions are packages.
- Owner, 2026-12-04: "Yes, we can clarify all that in a follow up issue", which became #822.
- `.claude/artifacts/adr_infrastructure_patches.md:62` (C8): "Opt-in determinism. A consumer may freeze the whole site tier (companion digests) into a snapshot".

## negative

- The earlier note `vendor.rs:833` is stale; the statement lives at `resolve.rs:600`.
- No code computes host facts.
- No snapshot field records applied patches per package.
- Not traced: `resolve_rule_set_companions`, the `config.v2` fact-folding code, how `mode = "strict"` failures surface.

## leads

- `DirectRecord` and `PackageRow` in `crates/ocx_launch/src/launch.rs:45-139`: does a baked overlay fit without a record format change.
- `compose_matches_v2` and `evaluate.rs`: how strict and `required` failures would surface in a vendor run.
