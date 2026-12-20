# Research: OQ-31 and DV-8, repo archaeology

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822), discussion `.agents/discussions/vendor-site-patches.md`
**Expires:** 2027-06-20

## Direct Answer

Rows OQ-31 and DV-8 were written by the architect worker of an unattended goal loop, not ruled by the owner. No earlier attempt to make a render model companions exists. One acceptance test pins today's behaviour, and rules_ocx carried a `patch_snapshot` attribute from 2026-08-02 until 2026-11-26.

## Findings

### 1. Who decided

- Both rows first appear in [5db928650](https://github.com/ocx-sh/ocx/commit/5db928650) (2026-11-26). The record names its deciders at line 7: "architect worker of a `/hex-architect` run (tier high), inside an unattended goal loop … the owner rules on the result", status "Accepted (goal-loop authority, 2026-11-26)".
- The overruled recommendation is in `.agents/discussions/bazel-rbe-rules-ocx.md:687-688`, committed in [2da6befa5](https://github.com/ocx-sh/ocx/commit/2da6befa5): "The composer returns patch provenance, so the same composer brings patches in when the client configures them. … Not read: how the patches tier reaches the composer." It was agent-written, and its caveat has no recorded answer.
- No owner sentence endorses OQ-31. The owner's only recorded words are of 2026-12-04 in `.agents/discussions/patch-system-v2.md:674`: "the patches should go into the vendor package and also impact its environment. This seems to be a gap and actually kind of important".

### 2. Reasons given, and what each rests on

- "a vendor is a render and renders do not model companions" (`.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md:267`). The phrase comes from `.claude/artifacts/adr_infrastructure_patches.md:156`, which describes the metadata-only paths (`inspect --closure`, a toolchain render, `prepare_lazy`). `compose_vendor` does not take that route today: it calls `composer::compose` with `ComposePaths::vendor` (`crates/ocx_package_manager/src/tasks/resolve.rs:605-611`).
- "a vendored directory must not depend on site overlays; `patch_snapshot` goes" (DV-8, `:299`).
- "a patch names a host path and a vendored directory has none" (`resolve.rs:600`). `ComposePaths::vendor(keys)` (`crates/ocx_package_manager/src/composer.rs:939`) maps only the selected packages' digests to `p/<HEX16>` keys; a companion is outside that key set. Not traced: what a companion path renders to in that lane.
- Contract C-006: "Patches never reach `environments[]`… byte-identical [V-20b]" (`.claude/artifacts/plan_vendor_rules_ocx.md:107`, step at `:475`).

### 3. rules_ocx `patch_snapshot`

- Added in rules_ocx `41d1652` (2026-08-02) as an `attr.label` on the `ocx.project` and `ocx.package` tag classes: "A committed patches.snapshot.json (`ocx patch freeze`…) … sets OCX_PATCH_SNAPSHOT". `no_config` blanked an ambient `OCX_PATCH_SNAPSHOT`.
- Removed in rules_ocx [9d802d7](https://github.com/ocx-sh/rules_ocx/commit/9d802d7) (2026-11-26), "feat!: repositories are built from the ocx vendor manifest alone, on Bazel 9", as a planned consequence of DV-8.
- `isolated_home` was replaced by ADR R-4: rules_ocx "always runs ocx with an isolated scratch `OCX_HOME`… deleted before return".

### 4. Earlier attempts

None found. `adr_package_integrations.md:702` records "`inspect --closure` has no companion path" as a limitation.

### 5. Tests that pin today's behaviour

- `test/tests/test_vendor_parity.py:214` `test_matching_patch_rule_leaves_manifest_byte_identical` (V-20b). It vendors a project, adds a `[patches]` rule with `required = true` that matches `*`, asserts the companion's variable appears in `ocx env --pinned`, then asserts the vendored manifest bytes are unchanged.
- No Rust unit test pins the patch-free vendor lane.

### 6. Issues and pull requests

- [ocx-sh/ocx#803](https://github.com/ocx-sh/ocx/issues/803) and [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822) are open. No pull request references #822.

## negative

- The goal-loop transcript behind 5db928650 is not in the repository, so the reasoning beyond the two table cells is lost.
- No revert or abandoned branch about companions in renders.
