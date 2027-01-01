# ADR: The 0.7.0 interface freeze

## Metadata

**Status:** Accepted
**Date:** 2026-12-12
**Deciders:** project owner
**Beads Issue:** N/A
**Related PRD:** N/A
**Tech Strategy Alignment:**
- [x] No new tool or runtime dependency. The second lint lane runs scripts the installed rule sets already ship.
**Domain Tags:** api | integration | devops
**Supersedes (in part):** see [Supersedes and amends](#supersedes-and-amends)
**Amends (made):** `AGENTS.md` § Stability tiers; `.claude/rules/subsystem-interface-contract.md` IC-04, IC-08, IC-15, IC-22. IC-22 was amended in P0.9; the `AGENTS.md` section and the other three rows were amended by the two phase 4 commits of pipeline RO (RO.1 for the rule file, RO.2 for `AGENTS.md`).
**Superseded By:** —

This file is a record. Every decision in it was ruled by the owner. It adds, weighs and reopens nothing. Where the inputs are silent it says "not ruled".

## Context

OCX 0.7.0 is the last feature batch. After the tag nothing on the machine interface may break before 1.0. So 0.7.0 carries one last breaking pass and the gates that hold the freeze ([`plan_interface_freeze.md`](./plan_interface_freeze.md) § 1).

| Part | Scope |
|---|---|
| JSON pass | One name per concept, one shape for shared things (identity, status, counts, lists). About 215 renames, 130 on names released in v0.6.8, across about 40 report roots. |
| CLI pass | Edge behaviour, tightenings that turn a silent success into a failure, the deprecation machinery. |
| Stability levels | stable, experimental, internal; a policy page; a generated reference table. |
| Rules | Project interface rules become an overlay on the installed `cli-essentials` and `ux-essentials` rule sets. |
| Gates | The Rust compatibility gate stays the authority. The rule sets' scripts run as a second lint lane. Every golden is baselined at the tag. |
| Consumers | Upgraded in the same series. |

## Decision Drivers

- Programs (setup actions, Bazel rules, SDKs, the mirror) branch on the JSON keys, exit codes and flags. A break after the tag costs every consumer twice.
- 0.8 takes fixes only. So a dual-emission window or a deprecation removal cannot fall inside 0.x.
- The installed rule sets confirm the earlier design's base. Each deviation needs one written pin so the lint stays quiet for a reason.
- A green gate must mean the whole surface was compared: reports, errors, `cli.json`, persisted documents, the index wire.

## Industry Context & Research

**Research artifacts:**
- [`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md): Part 1 is the agreed naming rule with every ruling. Part 2 compares the design with the `cli-essentials` and `ux-essentials` rule sets.
- [`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md): the rescan under the naming rule (192 planned rows) and consumer impact.

**Key insight:** none of the 192 planned renames is overturned by a MUST rule of the rule sets. They add work at the CLI's edges, in deprecation mechanics and in the gate (Part 2 § 1).

**Stale points in the research.** Part 2 predates the last rulings. Where it differs, this record wins: an alias is removed at 1.0.0; the level word is `experimental`; there is no runtime opt-in; pending work is exit 88; the field is `toolchain_tree`; C8 is dropped.

## Considered Options

Only the alternatives the owner was offered and declined.

| Offered | Declined in favour of | Ruling |
|---|---|---|
| Old and new JSON key side by side for one release | Hard break, root at baseline + 1, ledger row (R8, K1) | JSON breaks hard |
| Remove a deprecated alias in the next minor | Removal at 1.0.0 | Alias life, 2026-12-12 |
| A runtime opt-in for experimental commands (variable, flag or config key) | A label only; a follow-up issue proposes a feature-flag system | No runtime opt-in, 2026-12-12 |
| Invalid `OCX_*` value falls back to the default | Exit 78 | 2026-12-12 |
| Exact missing name on a list command exits 0 with a warning | Exit 79 with a `not_found` error document | 2026-12-12 |
| `--check` keeps exit 65 on pending work | One dedicated code, 88 | 2026-12-12, correction 12 |
| `_bytes` on every byte count, OCI rows included | `size` on OCI blob or layer rows only | 2026-12-12 |
| Shipped scripts replace the Rust gate | Rust gate stays; scripts are a second lane | 2026-12-12 |
| Pause file keeps `paused_until` (D-43) | `pause_ends_at`; old file discarded | 2026-12-12 |
| Lighter identity: rename the old key only | `identifier` + `pinned_identifier` + `digest` on every package row | Package identity |
| The renames listed under "Decided to stay" | Kept | Plan § 3 |
| The 8 low-confidence renames | Not taken | 2026-12-11 |

## Decision Outcome

**Chosen option:** freeze the machine interface at 0.7.0 after one breaking pass, under the naming rule, the stability levels, the exit freeze and the two-lane gate below.

### Rulings

| # | Ruling | Date |
|---|---|---|
| 1 | Naming rule R1 to R12, decided renames, decided to stay | not dated in the inputs (before 2026-12-11) |
| 2 | Exit freeze: the meaning of every exit code and of the 11 error kinds never changes; additions allowed; exit 1 may move to a specific code | not dated in the inputs |
| 3 | JSON breaks hard in 0.7.0; each touched root ends at exactly baseline + 1 with a ledger row | not dated in the inputs |
| 4 | Glossary wins where a name is renameable; published keys stay | not dated in the inputs |
| 5 | Package identity: `identifier`, plus `pinned_identifier` and `digest` when known; one shared type; on every report carrying a package | not dated; extended 2026-12-11 |
| 6 | Instants end `_at` everywhere, released or not (`built_at`, `committed_at`) | 2026-12-11 |
| 7 | Five more status values and vendor manifest `link_mode` to `link_modes` | 2026-12-11 |
| 8 | Launch record union tag `kind` to `type` | 2026-12-11 |
| 9 | The 8 low-confidence renames are not taken | 2026-12-11 |
| 10 | Alias life: removed at 1.0.0, then a tombstone | 2026-12-12 |
| 11 | Invalid `OCX_*` value exits 78 | 2026-12-12 |
| 12 | Exact missing name on a list command exits 79 | 2026-12-12 |
| 13 | Every `--check` gets one dedicated pending-work code (88, correction 12) | 2026-12-12 |
| 14 | Byte sizes: `size` on OCI rows, `_bytes` otherwise | 2026-12-12 |
| 15 | Gate: Rust gate is the authority; shipped scripts are a second lane with `vocabulary.toml` | 2026-12-12 |
| 16 | Stability levels stable, experimental, internal; experimental set at 0.7.0 | 2026-12-12 |
| 17 | No runtime opt-in for experimental commands | 2026-12-12 |
| 18 | Pause file key `pause_ends_at`; old file discarded | 2026-12-12 |
| 19 | Exit issues [#569](https://github.com/ocx-sh/ocx/issues/569) and [#276](https://github.com/ocx-sh/ocx/issues/276) settled in this series | 2026-12-12 |
| 20 | About 25 commits, one per user-facing change | 2026-12-12 |
| 21 | Integration branch pushed as a draft pull request after each phase | 2026-12-12 |
| 22 | Consumer grants: setup-ocx, www-setup, ocx-mirror-sdk, ocx-sdk-python; e2e-index and the pinned fleet stay with the owner | 2026-12-12 |
| 23 | `OCX_TELEMETRY` is no exception to ruling 11: an invalid value exits 78; unset or empty stays ignored | 2026-12-12 |
| 29 | Integer bounds: every integer node the schema lint flags gets an upper bound from one generator pass; a bound equal to the type's own limit is no change to the gate; the two hand-built nodes (exit code, bundle metadata version) get 255 | 2026-12-13 |
| 30 | Help text: every lint finding whose fix is help text is fixed in 0.7.0 (value names, summary wording, the `[env: ...]` and `[config: ...]` tags in flag help); the shrink-only findings file never holds one, and the 0.7.x list no longer names the env tags | 2026-12-13 |
| 31 | Unknown keys in a `[trust]` table of `ocx.toml`: a warning on stderr; the reader stays tolerant and the published schema stays open | 2026-12-13 |
| 38 | A managed config refuses a relative path in every path key: a relative `[records] dir` or `[shell] profiles` entry, in a payload or a chain layer, exits 78 and names the key. A path is absolute or starts with `~`. Ruled by the owner; breaking against 0.6.8, where such a value stayed as written | 2026-12-14 |
| 39 | A project trust key expands a leading `~` to the home directory, as in a `config.toml`. `~user`, or a host with no absolute home directory, fails and names the key; a relative reference keeps resolving beside the `ocx.toml`. Ruled by the owner; breaking against 0.6.8, where `~/k.pub` resolved to `<dir>/~/k.pub` | 2026-12-14 |

### Consequences

**Positive:**
- One name and one value type per concept across every report.
- Scripts can rely on exit codes, slugs and keys until 1.0.
- Each deviation from the rule sets has one anchor that the lint lane cites.
- The tag baselines every golden, so a later break is caught by a gate.

**Negative:**
- About 130 released keys break at once. Every JSON consumer needs an update in this series.
- Five released state files are discarded on upgrade. An active pause is lifted.
- `OCX_*` values that were silently ignored now fail with 78.
- After the tag a naming mistake stays until 1.0.

**Risks:**
- A root renamed by a package but missing from correction 1 reds the gate. Mitigation: derive root versions from the consolidated rename table.
- A lint finding left open at the tag becomes a break to fix. Mitigation: correction 15.
- The C13 redaction finding rests on one measurement. Mitigation: a reproduction test first (F7).

**Consumer impact.** ocx-mirror moves on a same-named branch and must be green before the pull request merges. setup-ocx exports `OCX_LOG_LEVEL` and is released before 0.7.0 is the latest release. www-setup and ocx-mirror-sdk switch `ocx run` to `ocx exec` before the tag. ocx-sdk-python updates parsers, exit 88, `retryable` and the slug enum, and releases with the tag. rules_ocx follows after the tag. e2e-index, find_ocx, e2e-mirror, conventions and devcontainer-features stay with the owner. Sibling tools keep their own exit 65 for `--check`.

## Release line

| Release | Rule |
|---|---|
| 0.7.0 | Last feature batch and the freeze. The last breaking pass lands here. |
| 0.7.x | Adds only. |
| 0.8 | Fixes only. |
| 1.0 | The next point where a stable item may break. |

**The interface:** `--format json` reports, the error document, the CLI grammar, exit codes, `OCX_*` variables, persisted files, the index wire and the OCI wire.

**Not the interface:** plain-text output, the disk layout under `OCX_HOME`, help text.

**Exit freeze.** The meaning of every exit code and of the 11 error kinds never changes. New codes may be added. A failure may move from exit 1 to a specific code.

**Breaks.** A stable item breaks only at 1.0. Each break is announced by its `!` commit subject; `CHANGELOG.md` is generated.

## Naming rule

Scope: names OCX writes or accepts on machine-facing surfaces.

- **R1** Thing first: the glossary term or the domain's word; a well-known spelling stays.
- **R2** One concept, one name; one name, one value type.
- **R3** Type words (`dir`, `file`, `path`, `url`, ...) only to disambiguate; the widest true word; none on a multi-form reference.
- **R4** Always on JSON OCX writes: `_at`, units on durations, `_bytes`, `_count`, plural lists, adjective booleans, `would_<verb>`, omit unset keys, tag `type`.
- **R5** Status vocabulary: `status`, `unchanged`, past participle or `succeeded`/`failed`, `skipped_<reason>`, `refused`, `would_<verb>`, `message`, `detail`, `reason`.
- **R6** A released name changes only when false, against R2, a glossary avoid form, or a count without `_count`.
- **R7** Package identity: `identifier`, plus `pinned_identifier` and bare `digest` when known; one shared type; no `tag` key.
- **R8** JSON breaks hard: no old and new key side by side.
- **R9** Flags and variables follow their own convention; no rename for style; env = `OCX_` + flag; a renamed spelling keeps a warning alias until 1.0.
- **R10** Authored documents (patch.v2, config.v2, `ocx.toml`) keep their keys; a report echoing one keeps its spelling.
- **R11** Published keys stay: package metadata (incl. `entrypoints`), `ocx.lock`, `ocx.toml`, the v0.6.8 index wire, OCI annotations.
- **R12** State files: renamed freely when unreleased; when released only if wrong, with a note on state already on disk.

**Always rules** (JSON OCX writes, released or not):

| Item | Rule |
|---|---|
| Counts | end `_count`; a group of counts is `<noun>_counts` |
| Instants | end `_at`; whole seconds, UTC, `Z` (`ocx_util::time::Timestamp`) |
| Digest values | end `_digest` (`<role>_digest`); the identity type keeps bare `digest` |
| Union tag | `type` |
| Booleans and counts | always emitted; other unset keys omitted, never `null` |
| Prune selection count | `keep_build_count` is always emitted; 0 means every build is selected |
| Dry run | a `would_<verb>` status value, never a boolean |

**Byte sizes.** `size` only on a row that describes an OCI blob or layer (`Layer`, `CandidateOut`, `ChainOut`, `WatchMember`). Every other byte count ends `_bytes`.

**Package identity shape.** `identifier` is the identifier as given, digest stripped. `pinned_identifier` and `digest` appear when the digest is known. A row whose digest is always known declares both as required; a row that never has one declares `identifier` only; only a row that may or may not have one declares them optional. `pinned_identifier` is always `identifier` + `@` + `digest`. `subject_digest` leaves the signature, attestation, verification and SBOM rows, because it repeated `digest` (owner ruling of 2026-12-13). The type lives in `crates/ocx_oci` (correction 3). A declaring-package provenance field may stay `package` (K6).

**dir, file, path.** Use `path` unless the value can only ever be a directory or a file. Existing accurate `_dir`, `_file`, `_path` names stay.

## Technical Details

### Stability levels

| Level | Meaning |
|---|---|
| stable | Frozen from 0.7.0; breaks only at 1.0 |
| experimental | Labelled in help, `cli.json` and the documentation. May change in any 0.7.x release. Becomes stable or is removed by 0.8.0 |
| internal | Plumbing that OCX calls on itself. Labelled in `cli.json`. No promise at all |

- A default level per command family, with per-command exceptions. Every family defaults to stable, except the `launcher` family, which is internal. The generated table on the command index lists each family.
- Experimental at 0.7.0: `vendor`, `export`, `import` and their `package` variants (6 leaves).
- Internal at 0.7.0: the `launcher` family and `shell state` (3 leaves in plan package STAB-HELP: `launcher exec`, `launcher shim`, `shell state`), and the `__OCX_*` variables.
- No runtime opt-in. The level is a label in help (`(experimental)` prefix), in `cli.json` (`stability`) and in the documentation.
- The policy page is `website/src/content/docs/stability.md` (C15).
- A follow-up issue proposes a feature-flag system. It is filed when the pull request leaves draft.

### Adopted JSON items

| Id | Adopted | Note |
|---|---|---|
| J1 | `error.retryable`, always present, from one function of kind and detail | true only for `temp_fail` |
| J2 | Booleans and counts always emitted | correction 9: a three-state field becomes an enum |
| J3 | No colour codes in JSON unless `--color always` | |
| J4 | Digest values under `<role>_digest` (5 rows) | |
| J5 | Whole-second UTC instants; state file key `pause_ends_at` | old pause file discarded |
| J6 | One ledger row per renamed root; root at exactly baseline + 1; `semantic` row on a meaning change | correction 1 sets the versions |
| J7 | No final key equals a key the same root had at v0.6.8 with another meaning | REPORT-INT test |
| J8 | Consumers check `schema_version` and refuse an unknown one | consumer repos |
| J9 | `self update` declares `report_then_fail` | offline exits 81 (correction 12) |
| J10 | No `null` in schemas of TOML documents | post-pass |
| J11 | `reports.json` rejects `null` and `{}` | correction 7: `type: object` + `required: [schema_version]` |
| J12 | Schema ids `config/v2.json` and `patch/v2.json` | |
| J13 | `x-extensible-enum: true` on open enums | |
| J14 | `tool-releases` comment, `minimum: 0`, description ratchet, `format: uri` | |
| J15 | Unreleased path keys take the rule's words | correction 8: `toolchain_tree`, `link_target` and `first_path` stay |
| J16 | `PushReport.annotations_written` becomes `annotations`, a list of `{key, value}` rows | correction 8: `StatusReport.package_settings` stays keyed; `platform_digests` stays (R10, R11) |

### Adopted CLI items

| Id | Adopted | Note |
|---|---|---|
| C1 | Root context flags work after the subcommand | correction 4: 7 global; `--config`, `--log-level`, `--global` root-only |
| C2 | `ocx --version` and `-V` | `version` command stays |
| C3 | A bare command group exits 64, error document in JSON mode | |
| C4 | Tombstones for removed spellings, before plugin lookup | 12 tombstones for the 0.7.0 removals |
| C5 | Plugin lookup reads absolute `PATH` entries only | |
| C6 | One fixed warning line for a deprecated spelling, on stderr | removal release 1.0.0 |
| C7 | A typo suggests the nearest built-in before the plugin hint | |
| C8 | Dropped | see [Recorded decision: `--json` with `--format`](#recorded-decision---json-with---format) |
| C9 | `index sign --expires-in <DURATION>` | unreleased flag |
| C10 | `package exec` usage shows `-- <COMMAND>...` (`last = true`) | |
| C11 | Positional ids are role words | correction 6: only unreleased ids and `launcher exec` `package_root` |
| C12 | `cli.json` gains `value_name`, `aliases`, `stability`, `deprecated`, `removed`, `config_key` | |
| C13 | Config dumps redact URL userinfo and query | reproduction test first |
| C14 | Level word `experimental`, help prefix `(experimental)` | |
| C15 | One stability policy page | `website/src/content/docs/stability.md` |
| C16 | `AGENTS.md` break wording gains tombstone, registry row, repository sweep | plan package D7 |

### Plan corrections

These override the research files. Numbers follow [`plan_interface_freeze.md`](./plan_interface_freeze.md) § 4.

| # | Correction |
|---|---|
| 1 | 7 roots at baseline 2 go to 3 (`PushReport`, `SignatureReport`, `AttestationReport`, `VerificationReport`, `SbomListingReport`, both `SweepReport`). `SelfSetupData`, `ShellStateReport`, `VerboseShellState` stay at 2. Roots absent from the baseline stay at 1. |
| 2 | The errors document goes from v1 to v2 once. Amended 2026-12-13: the bump landed in phase 1, with the move of `symlink_requires_tag` from exit 65 to 64 (the compat gate asks for it on a changed code of a released slug). The slug-rename package keeps the document at v2 and does not bump again. |
| 3 | The shared identity type lives in `crates/ocx_oci`. |
| 4 | 7 root flags become global; `--config`, `--log-level`, `--global` stay root-only (short-letter clashes). |
| 5 | `--json --format plain` keeps last-wins; C8 dropped and recorded as a pin. |
| 6 | Positional ids: only unreleased ids and `pkg_root` to `package_root` are renamed. |
| 7 | `reports.json` root: `type: object` plus `required: [schema_version]`, not `anyOf`. |
| 8 | `toolchain_tree`, `link_target`, `first_path`, keyed `StatusReport.package_settings`, `relaxing_policy`, `SupersededBase.successor`, `PruneOutcome.package` stay. |
| 9 | A boolean whose absence meant false is a plain boolean; a three-state one becomes an enum. Empty lists stay omitted. |
| 10 | `ClosureEdgeOut` is decoupled from the persisted launch record row. |
| 11 | Wire renames use `#[serde(rename)]` or `wire_words!`; Rust identifiers stay. |
| 12 | Pending work is exit 88 `PendingWork`: no `error.kind`, never in an error document. Offline `self update` exits 81. |
| 13 | `cascade check` and `cascade repair` exit 65 on an unrepairable finding, else 88. A tag filter with no match stays 0. Amended 2026-12-13: a `--check` that could not check fails with the code of its cause (see the check rule under Exit codes). |
| 14 | `config update --check` status `checked` becomes `would_update`; `integration_key` stands. |
| 15 | Every lint-lane finding is fixed or pinned before the tag. `known-findings.json` holds only findings whose fix changes no gated golden. |
| 16 | The vendor-manifest schema is served at `vendor-manifest/v1.json`. [#318](https://github.com/ocx-sh/ocx/issues/318) is closed; no `remediation` field. |

### Decided renames

The full list is in [`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md).

- Flag: `login --verify` / `--no-verify` to `--probe` / `--no-probe`. The only flag rename.
- Positional id: `launcher exec` `pkg_root` to `package_root`.
- Identity: the shared triple on every package row; `PackageInspect.pinned_digest` to `digest`.
- Maps keyed by identifier become `items` arrays in install, pull, which, warm and describe.
- `dry_run` booleans become `would_<verb>` status values.
- `BuildInfo.timestamp` to `built_at`; `CommitInfo.timestamp` to `committed_at`.
- Status values: `skipped_dry_run` to `would_copy`, `SelfSetupStatus.skipped` to `skipped_dirty`, `ConfigUpgradeStatus.offered` to `would_move`, `none` to `no_successor`, `checked` to `would_update`.
- `written_size` to `written_bytes`; `namespace` to `integration_key`.
- Launch record: `project_root` to `project_dir`, tag `kind` to `type`.
- Vendor manifest `link_mode` to `link_modes`.
- State files: config-chain `format` to `schema_version`; pause file `paused_until` to `pause_ends_at`; index catalog `expires` to `expires_at`.
- `index sign --expires-in-days` to `--expires-in`.
- 24 `error.detail` slugs, with errors document v2.

### Decided to stay

- Flags and variables: `--index`, `--index-repo`, `--export-file`, `--junit`, `package test --output`, `OCX_TOOLCHAIN_PINNED`, `OCX_TOOLCHAIN_DIR`, `OCX_CONSENT_PATHS`.
- `certificate_oidc_issuer` and `--certificate-oidc-issuer`.
- The dependency `identifier` key of package metadata: published, stays (R11).
- Every key of the patch.v2 and config.v2 documents; the metadata key `entrypoints`.
- The names in correction 8; `ClosureOut.deps`; `platform_digests`.

### On-disk notes

The layout under `OCX_HOME` is not an interface (R12). Each state file below changes a key. The new binary does not read the old form. The pause file, render marker and host capability record shipped in 0.6.8; the chain pointer and the catalog high-water mark are new in 0.7.0, so only a development build can have left an old-key copy of those two.

| State file | Change | Old file on disk |
|---|---|---|
| Chain pointer (new in 0.7.0) | keys, incl. `format` to `schema_version` (WS1) | read as torn: one warning per command until a refresh rewrites it |
| Pause file (`pause.json`) | `paused_until` to `pause_ends_at` (WS1) | discarded; an upgrade lifts a pause active on that host |
| Render marker | file and keys (WS2) | discarded and rebuilt |
| Index catalog high-water key (new in 0.7.0) | key (WS4) | discarded and rebuilt |
| Host capability record | key (WS6) | discarded and rebuilt |

The launch record (WS3) and the vendor manifest are unreleased, so they need no note. Each state package seeds an old-key file and asserts this behaviour, including that the next write rebuilds it.

### Deprecation

| Item | Rule |
|---|---|
| Alias | Hidden; the old spelling is honoured; registered in `deprecated.rs` and `cli.json` `deprecated` (P8) |
| Warning | `warning: <old> is deprecated and will be removed in 1.0.0; use <new>`, on stderr only, also in JSON mode |
| Removal | 1.0.0 |
| Tombstone after removal | `error: <old> was removed in 1.0.0`, then `help: use <new>` |
| 0.7.0 removals | 12 tombstones, for example `error: 'run' was removed in 0.7.0`, then `help: use 'exec'` |
| Lookup order | Tombstones are checked before clap and before plugin lookup |

The one alias in 0.7.0 is `login --verify`. A freed short letter is not rebound (CLI-JSON test).

### Exit codes

| Code | Name | Rule |
|---|---|---|
| 88 | `PendingWork` | A `--check` with pending work. No `error.kind`; never in an error document (correction 12). |
| 65 | `DataError` | `cascade check` and `cascade repair` with an unrepairable finding (correction 13). |
| 0 | `Success` | A `--check` with nothing to do, including `not_configured` and `no_successor`; a tag filter with no match (correction 13). |
| 78 | `ConfigError` | An invalid value in any public `OCX_*` variable with a grammar (`on_invalid = Error`); an invalid log filter. |
| 79 | `NotFound` | An exact name that does not exist on a list command (`ocx index list nosuch/pkg`). A filter with no match is 0 with `"items": []`. |
| 81 | `PolicyBlocked` | `ocx --offline self update`, like every other `--offline` refusal (correction 12). |
| 64 | `UsageError` | A bare command group (C3). A digest reference given to a command that works on tags (`symlink_requires_tag`), like every other wrong-reference-form refusal. |
| 82 | `Unsupported` | `config update --check` or `config upgrade --check` when the move needs a newer ocx; the report is still printed. |

**The check rule (owner ruling of 2026-12-13).** Every `--check` exits 0 when there is nothing to do, 88 when the plain run would do work, and otherwise the code the plain run would fail with. A check that could not be made is an error with the code of its cause and an error document: offline 81, a registry failure by its own classification (69, 75, 80), a missing repository or release 79, an unreadable version 65. It is never a status with exit 0. The statuses `skipped` (self update) and `check_unavailable` (config update) therefore leave the reports. `self update` without `--check` follows the same causes; `pulled` keeps exit 75. The background update notice still swallows every failure. `ocx self setup --managed-config` offline is the same refusal (exit 81), not a registry failure. A successor the root names that cannot be read or verified is a check that could not be made: it exits with the code of its cause (owner ruling of 2026-12-13). A stored chain this binary cannot use (missing, torn, or a newer pointer format) is pending work: the plain `config update` repairs it and exits 0, so the check exits 88.

`ocx self setup` follows the same causes when the registry probe of its bootstrap fails (80, 75, 69, 79, 65); it no longer exits 69 for all of them. A missing repository is the existing `repository_not_found` error on every path; `self update` has no slug of its own for it. `config upgrade --check` reads a damaged or newer stored pointer the way the move does (as no pointer), so both evaluate the seed. A legacy root whose payload cannot be fetched or read fails by cause on `config upgrade`, `config upgrade --check` and `config update`, with one error on all three. A successor the root names that cannot be read or verified fails the command by cause, in `config upgrade` and `config update`, plain and `--check`: the status `unreadable` leaves both reports (see the ruling of 2026-12-13 below). The background tick is not an explicit command and keeps its behaviour: a legacy root it cannot read is nothing to refresh, so the tick sets its throttle and leaves the host to the legacy probe.

**What a check reads.** A check is a preview. `config update --check` reads the header of each moved layer and of its bases, enough for the verdict and the `requires` gate. It also re-reads the root document and the successors the root names, to report an offered move. It fails with the plain update's error for what it reads: a missing document, a document of the wrong kind, a malformed header. It does not repeat the body parse, signature verification, the mirror gate or the size bounds, and it stops after 32 documents. A failure that only those steps find is reported by the plain run, so exit 88 means that something moved and nothing the check read blocks it.

**Redaction in config dumps (C13).** `config why` and `config test` print a URL value as scheme, host and path. Userinfo, the query and the fragment are dropped whole, a URL written inside them included, because a query value can itself be a secret-bearing URL. One wrapping pair around a URL (quotes, backticks, angle, round or square brackets) stays in the output. The redaction is a filter over free text, not a parser of every credential form. It does not catch prose before a URL that holds a space, a scheme-less `user:token@host/path`, a token glued before a scheme, or a token that is part of the path; a unit test pins the first of these so a change shows up.

**`index list` with several packages.** Any failure fails the whole command and prints no rows. A failure that is not a missing package (registry, authentication, usage) wins, the first one in request order. Only when every failure is a missing package does the command exit 79, and its message names every missing package in request order.

**Tag-only commands and digests.** `package uninstall`, `package deselect` and `package which --candidate` or `--current` work on install symlinks, which are named by tag. A digest has no single meaning there: several candidate tags can point at one package directory, a link target is keyed by the platform manifest digest while a reference may carry an image index digest, and for `current` a digest could only be an assertion. The refusal therefore stays and exits 64. Accepting `tag@digest` as an assertion is an addition a 0.7.x release can make. `package install` and `package select` accept a digest reference, and the digest wins: `install repo:tag@digest` installs that digest and names the candidate link by the tag without comparing the two, so a pinned identifier stays installable after its tag moved; `install repo@digest` names the link `latest`; `select repo@digest` points `current` at the digest and writes no candidate link. Acceptance tests record all three.

**Served schema of the errors document.** With the errors document at v2 the site serves `errors/v2.json` only. No frozen copy of `errors/v1.json` is kept, as the owner decision of 2026-10-10 in `adr_ocx_interface_contract.md` says for a retired `$id`.

[#569](https://github.com/ocx-sh/ocx/issues/569) and [#276](https://github.com/ocx-sh/ocx/issues/276) each get one classification change, because `error.retryable` freezes the 69 and 75 split.

**Owner rulings of 2026-12-13 on causes (R24 to R27).**

- R24: an unreadable successor fails `config upgrade` and `config upgrade --check` by cause (69, 75, 79, 80 or 65) with an error document. The status `unreadable` leaves `ConfigUpgradeStatus`. A blocked successor keeps exit 82.
- R25: a Sigstore endpoint (Fulcio, Rekor, OIDC issuer) whose host does not resolve exits 75, like a registry host that does not resolve, because a rerun can succeed. The slug `endpoint_unresolvable` moves from code 69 to code 75.
- R26: a proxy answer 407 exits 80 on every transport: registry, index, forge, and the Sigstore, OIDC and TUF clients. The match reads the tunnel error text of the HTTP library, kept in one helper with a test that names the library version it was read from.
- R27: an unreadable successor fails `config update` and `config update --check` by cause too, and `unreadable` leaves the `config update` successor object. That object is new after 0.6.8 (the released baseline holds no such node), so no ledger row is owed. The layer error is decided first and the successor is evaluated after it. When several successor candidates fail, the first one in list order decides the exit code. The accepted consequence is that while a named successor cannot be read, `config update` fails. The background refresh is not an explicit command and keeps logging and throttling.

**Environment variable labels (R28, owner ruling of 2026-12-13).** `OCX_MIRRORS`, `OCX_PATCHES`, `OCX_AUTH_<REGISTRY>_TYPE`, `OCX_LOG_LEVEL` and `OCX_LOG_CONSOLE` carry the label `on_invalid = error` in the declarations and in `cli.json`. The behaviour of the first three does not change: the command that reads the variable exits 78. `OCX_PATCHES` keeps its recorded exception, because a config tier that decides the patch setup makes the variable moot. The `on_invalid` field description says that `error` refuses at startup for simple values and otherwise when the variable is read. An invalid log filter is refused in the environment check at startup, so a static-bypass command exits 78 too. Each label flip needs a ledger row, which the integration step pastes.

### Gates

- **Authority.** The Rust gate in `ocx_sdkgen` decides breaks against the release baseline. It checks each root at baseline + 1 and the ledger rows.
- **Second lane.** `task contract:lint` (in `ci:lint`) runs the shipped `surface_lint.py` and `schema_lint.py` with `lane/vocabulary.toml` and `lane/exemptions.toml`. An exemption cites a pin anchor of this file.
- **Correction 15.** Every lane finding is fixed or pinned before the tag.
- **Persisted documents.** `schema_diff.py` compares each persisted golden at v0.6.8 with the head. Every difference is an addition or a listed post-pass effect.
- **Rotation.** Only a rotation commit touches `baseline/`. The first commit after the tag is `task contract:rotate TAG=v0.7.0`. Rotate-all baselines every golden, persisted documents and the index wire included.

### Decisions that follow rulings 38 and 39

Both follow from the rulings and rule nothing new.

| Subject | Decision |
|---|---|
| Managed path error | One error variant that names the key replaces the blob-only one: the variant and slug `managed_path_relative` replace `blob_path_relative`, which is new in 0.7.0 and was never released. A relative `toolchain_dir` in a payload keeps its own later refusal and slug. `ocx config push` gets no new check. |
| Project trust key | The project trust key is resolved by the command-line caller through the public config path rule, because the trust crate may not depend on the config crate. The failure for `~user` and for a missing home exits 78 with the slug `config_path_unexpandable`, and its message names the `ocx.toml` and the key. The `[env]` `path` values of `ocx.toml` are not changed. |

### Persisted documents against v0.6.8

Method: `schema_diff.py` ran over the six goldens at the `v0.6.8` tag against the head goldens, with the direction of each kind from `crates/ocx_schema/contract/contract.toml`. 229 findings on the six documents, no crash (the run prints 230: one more says the staging directory holds no `KNOWN-MISSES.md`, which is not a difference). The table below accounts for all 229. The removed properties of every kind are held by a second check, `test/lint/test_persisted_vs_tag.py`, which walks every `properties` map of both goldens beside the differ.

| Kind | Direction | Findings by class |
|---|---|---|
| `config` | input, tolerant, fleet-written | 132: 31 B11, 11 IN-03, 28 IN-04 arm removed, 3 IN-04 enum added, 1 IN-05, 10 IN-06: null strip. 32 IN-07, of which the additions are the new top-level `blobs`, `facts`, `sigstore`, `telemetry` and `PatchConfig.sources`, `RegistryConfig.index_expiry`, `index_publishers`, `index_signature`, `KeylessMatcher.sigstore`. Path keys moved to the shared `ConfigPath` reference. 16 D01 rewordings. |
| `project` | input, strict | 63: 7 B11, 7 IN-03, 16 IN-04 arm removed, 6 IN-04 enum added, 7 IN-06: null strip. 19 D01. One removal: IN-02 on `TrustConfig.sigstore` (below). |
| `project-lock` | both, OCX rewrites it | 6: 2 U03 (`generated_at` gained `format: date-time`, `declaration_hash_version` lost `format: uint8`), 1 B11 null strip on `LockedTool.declared`, 3 D01. No key removed or renamed. |
| `metadata` | input, tolerant | 20: 1 U05 addition (the `default` modifier arm), 3 IN-05 (two bounds on the single-arm `BundleMetadataVersion`, one on `EntrypointName.pattern`, see the artifacts below), 1 U03 on `strip_components`, 15 D01. |
| `patch` | input, tolerant | 1: one D01. The `$comment` addition is not a finding. No schema change. |
| `execution-record` | output | 7: 2 U03 on `pid` (`maximum 4294967295` replaces `format: uint32`), 5 D01. |

**Rule: every difference is an addition or a post-pass effect** (null strip, unsigned bounds, the `ConfigPath` reference, description wording), with one exception. No read-path break of package metadata exists: the `default` modifier is an addition and old packages still parse.

**The exception: `[trust.sigstore]` is retired.** A 0.6.8 `config.toml` that sets it is refused: exit 78, slug `trust_sigstore_retired`. The commit that makes the refusal carries the break in its subject; `adr_publisher_trust_distribution.md` decided it. `ocx.toml` still loads: `TrustConfig` has no `deny_unknown_fields` and the 0.6.8 reader already ignored the table for projects, so the schema lost a property the reader never read (established from the serde types, not by a parse).

**Differ artifacts** (three findings that are not differences): IN-05 on `EntrypointName.pattern` (in `metadata`; same pattern and `maxLength 64` in both goldens, same reader check), IN-05 on `ShellConfig.consent` (in `config`; the closed shape is the same in both; the `$ref` flattening shows it), and IN-07 on names that exist at the tag (`consent`, `profiles`, `dir`, `required`, `source`; the removed `anyOf [X, null]` wrappers). **The removal the differ misses:** `TrustConfig.sigstore` and `SigstoreTrust` are gone from `config.json` too, but the old `trust` property was `anyOf [$ref, null]`, and a removal in a tolerant document is rated safe, so only `project.json` reports it. The property walk names both documents: its recorded set is the `TrustConfig.sigstore` pointer and the five `SigstoreTrust` property pointers of `config.json` and `project.json`, and a deleted property of `config.json` or `project.json` turns it red.

**`index` is not comparable.** It has no golden at the tag; the v0.6.8 index wire is held by R11 only.

**Unreviewed `~` semantics.** Path-valued keys now say that a leading `~` expands. `toolchain_dir` expanded it at the tag; whether 0.6.8 expanded `~` for `extra_ca_certs` and `records.dir` is not established, and the differ cannot see it. Rulings 38 and 39 fix the rule for `records.dir`, `shell.profiles` and the project trust key from 0.7.0.

**Deferral line.** The input direction of the differ exists, with codes `IN-01` to `IN-07`; see the deferral below.

### Supersedes and amends

| Source | Section or row | Line | What changes |
|---|---|---|---|
| `adr_ocx_interface_contract.md` | § Env contract, "Retired names" | 336 (heading), 340 (sentence) | Supersedes in part: exit 78 on an invalid value applies to every public variable with a grammar, not only hardening variables. |
| `adr_ocx_interface_contract.md` | § Flag renames — the batched window | 424 (heading), 426 (text) | Supersedes in part: the removal release is 1.0.0, not the next minor window. |
| `adr_cli_plugin_pattern.md` | § Constraints, "Pre-1.0" | 39 | Superseded: plugin dispatch is CLI grammar and frozen from 0.7.0 ([Release line](#release-line)). |
| `adr_cli_plugin_pattern.md` | Phase 1, resolve and not-found hint | 184–185 | Amended: absolute `PATH` entries only (C5); tombstones first (C4); nearest built-in before the hint (C7). |
| `adr_cli_plugin_pattern.md` | Open question 1, "Resolved" | 248 | Amended: the hint follows the tombstone check and the nearest-built-in suggestion. |
| `adr_package_integrations.md` | D5 | 85 | Amended: the composed row key `namespace` is `integration_key`; the map/rows split stands. |
| `adr_package_integrations.md` | D16 | 96 | Amended: closure rows carry `{integration_key, package}` and the identity triple (R7). |
| `adr_exit_code_taxonomy.md` | § The resulting code set | 47 | Amends: gains 88 `PendingWork`, no `error.kind`. |
| `adr_exit_code_taxonomy.md` | Metadata Amends; § The one-time reuse of 82 | Metadata Amends; the error-document-stays-at-v1 bullet of § The one-time reuse of 82 | Superseded: the error document goes to v2 (correction 2). |
| `plan_ocx_interface_contract.md` | D-43 | 88 | Superseded: the pause file key becomes `pause_ends_at`; the old file is discarded. |
| `plan_ocx_interface_contract.md` | D-44, first half | 89 | Superseded: no root keeps a `dry_run` boolean (K10, R4). The `type` to `kind` half is not touched. |
| `adr_patch_config_v2.md` | § 7.8.2 table; § 7.8.3 table; § 9.7 prose naming the § 7.8.3 outcomes | 669; 682–687; 1464 | Amended: `none` becomes `no_successor`; `upgrade --check` `offered` becomes `would_move`, exit per the `--check` ruling. |
| `adr_patch_config_v2.md` | `requires.ocx` version examples | 578, 668 | Not ruled. |

Made: `AGENTS.md` § Stability tiers (release line, deprecation wording; RO.2); `subsystem-interface-contract.md` IC-04 (booleans and counts), IC-08 (`size`), IC-15 (open-enum marker) in RO.1, IC-22 (exemption for codes outside the error document), amended in P0.9. IC-13 and IC-20 were named in the step requirements; their amendment text is not ruled.

### Deferred to 0.7.x

- The input-direction differ for persisted documents exists (codes `IN-01` to `IN-07`); nothing of it is deferred.
- Differ codes for a stability demotion and an early tombstone removal.
- Rust identifier renames behind the wire-only renames (an optional `chore:`).
- A feature-flag system for experimental features (follow-up issue), `OCX_DEPRECATIONS`, an error `hint` field.
- Additive CLI work: `--no-offline` and siblings, countable `-v`, `--limit` and `--cursor` on list commands. No default limit is ever introduced.

## Pins

A pin keeps a deviation from the installed rule sets. The lint lane cites its anchor. "Lift" names what would remove it.

### Pin K1

**One-pass hard rename of released report fields**
- Kept: all renames land in 0.7.0, no dual emission. Against JDOC-EVO-08 (SHOULD).
- Why: ruled (R8). JDOC-EVO-05 allows a break with bump and ledger row. Dual emission needs a second release; 0.8 is fixes only.
- Lift: nothing to lift after the tag; the pin covers the 0.7.0 pass.

### Pin K2

**The 11 `error.kind` values and the exit codes**
- Kept: OCX's own kinds and codes. Against JDOC-SHAPE-26.
- Why: the rule's `[error_kinds]` list maps a tool's kinds to retry classes. It names no required kinds. OCX writes the map.
- Lift: never for meaning (exit freeze); additions only.

### Pin K3

**The execution record**
- Kept: camelCase envelope, string `schemaVersion`, millisecond `recordedAt`. Against JDOC-NAME-01, JDOC-NAME-12, JDOC-EVO-01.
- Why: released in v0.6.8, pinned by test, read by log shippers. Published keys stay.
- Lift: not ruled.

### Pin K4

**`ocx.toml` hyphen keys**
- Kept: `lazy-mode`, `lazy-report`, `no-patches`, `required-platforms`, `use-version`. Against JDOC-NAME-01, SEAM-03.
- New keys: a new key of `ocx.toml` uses hyphens too, and is spelled like its flag when it has one. Its values stay snake_case, and so do the keys of a block shared with `config.toml` (`[[trust.policy]]`). `config.toml`, `ocx.lock` and JSON stay snake_case.
- Why: the first three are in the v0.6.8 golden; published keys stay (R11). `use-version` (added 2026-12-30) and `required-platforms` (added 2026-12-31) follow their spelling. TOML itself prefers neither form, and the project files next to `ocx.toml` mostly use hyphens: Cargo, `pyproject.toml`, uv, Ruff, Poetry, Pixi and cargo-deny do, mise uses underscores (checked 2026-12-31).
- Lift: no. The owner ruled for hyphens on 2026-12-31, before the freeze of 0.7.0.

### Pin K5

**`kind` as a category field**
- Kept: `kind` in 12 report types; `type` stays the union tag. Against FAM-VOC-16 (SHOULD).
- Why: all tagged unions already use `type`. A category field is not a union tag.
- Lift: not ruled.

### Pin K6

**`package` and `reference` as provenance fields**
- Kept: `package` for the declaring package (8 types), `reference` (2 types). Against the FAM-VOC-14 term row.
- Why: the row is an optional template row; R7 covers provenance.
- Lift: not ruled.

### Pin K7

**`LockStatus.declaration_hash` and `ShellStateReport.pinned`**
- Kept: both names. Against the FAM-VOC-03 term row; the `declaration_hash` keys of the `status` sample, `/lock/declaration_hash` and `/lock/declaration_hash_expected`, also draw FAM-VOC-15 (a digest value under a key not named `digest`), kept by two exemption rows.
- Why: the first mirrors the `ocx.lock` key. The second is a boolean, not a digest; the term row is scoped.
- Lift: not ruled.

### Pin K8

**`advisories` as the warnings list**
- Kept: `advisories`. Against JDOC-SHAPE-13.
- Why: released, with richer rows than `{code, message}`.
- Lift: not ruled.

### Pin K9

**`x-ocx-enum` and `x-ocx-unknown-variant`**
- Kept: both extension keywords. Against JSCH-12.
- Why: they already match the prefix rule.
- Lift: nothing to lift.

### Pin K10

**Status values instead of `dry_run` booleans**
- Kept: `would_<verb>` statuses; no root `dry_run` boolean. Against JDOC-SHAPE-02.
- Why: the rule allows a root `dry_run` boolean and does not require one (R4).
- Lift: nothing to lift.

### Pin P1

**`package create --threads` with `-j`**
- Kept: `--threads`. Against FAM-VOC-03 (synonym of `--jobs`).
- Why: root `--jobs` is concurrent pulls; `--threads` is compression threads. One name would mean two things (FAM-VOC-02).
- Lift: not ruled.

### Pin P2

**Released short letters**
- Kept: `-f`, `-i`, `-l`, `-g` (two meanings), `-r`, `-p`, `-m`, `-s`, `-d`. Against FAM-VOC-04b, FAM-VOC-06, FAM-VOC-25.
- Why: all released. Each gets a registry row with its reason. They keep `-c`, `-l`, `-g` off the global flags (correction 4).
- Lift: not ruled.

### Pin P3

**`--frozen` and `OCX_FROZEN`**
- Kept: OCX's meaning (tags resolve from the local index). Against FAM-VOC-09.
- Why: released. The help line states the difference from Cargo.
- Lift: not ruled.

### Pin P4

**Env names derived from the flag**
- Kept: `OCX_DEFAULT_REGISTRY`, `OCX_CONSENT_PATHS` and about 10 more. Against SEAM-01, SEAM-02.
- Why: released; IC-13. Most other hits are foreign variables that only need listing.
- Lift: not ruled.

### Pin P5

**`patch freeze` and `index catalog`**
- Kept: both verbs. Against ARGS-CMD-06.
- Why: released; `catalog` is the OCI term.
- Lift: not ruled.

### Pin P6

**Switch sets, optional-value flags, comma lists**
- Kept: `--candidate`/`--current`, `--shell`, `--ci`, comma lists. Against ARGS-VAL-07, ARGS-VAL-11, ARGS-VAL-13.
- Why: released grammar. The rows bind new flags.
- Lift: not ruled.

### Pin P7

**`--no-tty` and orphan `--no-*` switches**
- Kept: five `--no-*` switches with no positive form: `--no-tty` (where the rule says `--no-input`), `--no-cache`, `--no-default-annotations`, `--no-libc-lint` and `--no-modify-path`. Against FAM-VOC-23, ARGS-VAL-04. The other `no`-names a first count listed (`--no-config`, `--no-project`, `--no-update-check`, `--no-config-refresh`, `--no-patches`) are environment variables or `ocx.toml` keys with no flag on the exported surface.
- Why: released; listed once.
- Lift: not ruled. Positive siblings may follow in 0.7.x.

### Pin P8

**The deprecation registry**
- Kept: `deprecated.rs` plus `cli.json` `deprecated` and `retired`, not `retirements.toml`. Against ARGS-EVO-07.
- Why: same content, already enforced by `test_deprecated_spellings.py`.
- Lift: not ruled.

### Pin P9

**Names the owner kept**
- Kept: `--export-file`, `--index`, `--index-repo`, `--junit`, `package test --output`, `OCX_TOOLCHAIN_PINNED`, `OCX_AUTH_{REGISTRY}_USER`. Against FAM-VOC-12, SEAM-01.
- Why: ruled (R9).
- Lift: not ruled.

### Pin K11

**Replaced by one config path rule**
- Kept: nothing. `toolchain_dir` and `cache_dir` are no longer a pin; the config path rule replaces it.
- Why: a leading `~` in a path-valued config key expands, and a relative value resolves against the file that declares it; the environment and flags keep their own rules.
- Lift: not applicable.
- Status: ruled by the owner on 2026-12-14 (R37), replaced by one config path rule.

### Pin K12

**One operand or value name per role: the residue**
- Kept: `--registry` as `REGISTRY` on `index sign` and `HOST/PATH` on `patch push` and `patch test`; `--tags` on `package announce`; the operands `PACKAGE` and `REGISTRIES` that differ in requiredness or repetition from the same role elsewhere. Against ARGS-CMD-02 (2 findings), ARGS-CMD-03 (2) and FAM-VOC-12 (1).
- Why: the value names are fixed in 0.7.0 wherever a name alone differs. These rows differ in grammar (required or repeatable, or two meanings of one flag name). The `--registry` of `patch test` is released, so a rename would break a script, and `patch push --legacy` takes the same value (`patch publish`, which it replaced on 2026-12-29, did too); `index sign` is new in 0.7.0, its operand is the index directory it signs and its `--registry` is written into the signed statement; `package announce PACKAGE` is required only since 0.7.0.
- Lift: not ruled.
- Status: ruled by the owner on 2026-12-14.

### Pin K13

**Commands without an inverse**
- Kept: `package create`, `direnv export`, `config push`, `patch push`, `pull` and `index sign` (no sibling inverse command), and `package export` and `package import` (the inverse exists, but the operands of the two are not a prefix of each other). Against ARGS-CMD-12. 8 findings.
- Why: for `package create`, `direnv export`, `config push`, `patch push` and `pull` an opposite command makes no technical sense. `index sign` has a follow-up request for `ocx index verify`, [ocx-sh/ocx#853](https://github.com/ocx-sh/ocx/issues/853). `package export` and `package import` are new in 0.7.0 and experimental: this pin is a note that their operand grammar may still change, not a freeze.
- Lift: an inverse command removes its row.
- Status: ruled by the owner on 2026-12-14.

### Pin K14

**`self setup --profile`**
- Kept: `--profile` for an explicit shell profile file of `self setup`, repeatable. Against FAM-VOC-24. 1 finding.
- Why: the name is released and means a shell profile file, not a build profile.
- Lift: not ruled.
- Status: ruled by the owner on 2026-12-14.

### Pin K15

**`package install --select`**
- Kept: `--select` as a switch that also sets the installed version as current. Against SEAM-24. 1 finding.
- Why: released; the rule reads the name as a query language, and here it names no query.
- Lift: not ruled.
- Status: ruled by the owner on 2026-12-14.

### Pin K16

**`package test --identifier` is required**
- Kept: the required flag `--identifier` on a command with no subject operand. Against ARGS-CMD-04. 1 finding.
- Why: released; the flag names the tag-form identifier under which the package is materialized, and the operands are the layers and the command.
- Lift: not ruled.
- Status: ruled by the owner on 2026-12-14.

### Pin K17

**`launcher exec` has no `x` alias**
- Kept: the hidden `launcher exec` without the alias its two twins carry. Against ARGS-CMD-13. 1 finding.
- Why: the command is plumbing that generated launchers call; an alias would add a spelling nobody types.
- Lift: not ruled.
- Status: ruled by the owner on 2026-12-14.

### Pin K18

**`ocx update --self` and `ocx upgrade --self`**
- Kept: `--self` as a switch that adds the project's OCX. Against FAM-VOC-02, because `ocx exec`, `ocx env` and others use `--self` for the private view of a package.
- Why: `self` is the word for OCX in `ocx self`, in the managed config and in `ocx.lock`. The value type is the same, so the surface check stays green.
- Lift: not ruled.
- Status: taken as decided in [`adr_ocx_version_selection.md`](./adr_ocx_version_selection.md); the owner can choose another name until 0.7.0 is released.

### Recorded decision: `--json` with `--format`

**C8 dropped (correction 5).** `--json --format plain` keeps last-wins. A wrapper that injects `--json` must stay overridable (`crates/ocx_console/src/options/format.rs:6`). Rule deviated from: SEAM-20. Lift: not ruled. The pin holds across positions: `ocx --json about --format plain` prints plain, and the argument order resolves it.

## Links

- [`plan_interface_freeze.md`](./plan_interface_freeze.md)
- [`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md)
- [`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md)
- [`adr_ocx_interface_contract.md`](./adr_ocx_interface_contract.md)
- [`plan_ocx_interface_contract.md`](./plan_ocx_interface_contract.md)
- [`adr_exit_code_taxonomy.md`](./adr_exit_code_taxonomy.md)
- [`adr_cli_plugin_pattern.md`](./adr_cli_plugin_pattern.md)
- [`adr_package_integrations.md`](./adr_package_integrations.md)
- [`adr_patch_config_v2.md`](./adr_patch_config_v2.md)

---

## Changelog

| Date | Author | Change |
|------|--------|--------|
| 2026-12-12 | Architect (Opus) | Initial record of the owner rulings, plan corrections and pins (plan package P0.10) |
| 2026-12-13 | Owner rulings | The check rule (a check that could not run fails by cause; a blocked config move exits 82), `index list` names every missing package, the digest refusal exits 64, `subject_digest` is dropped, required pin on always-pinned rows |
| 2026-12-13 | Owner rulings | Rulings 29 to 31 (integer bounds, help text, trust-table warning); pins K11 to K17 proposed for the script lint lane (K18 and K19 were exporter artefacts, fixed in `crates/ocx_schema/src`, and hold no pin); the env-tag phrase leaves the 0.7.x list |
| 2026-12-14 | Architect | K12 and K13 Why corrected: `index sign`, `package export` and `package import` are new in 0.7.0, not released, and `package announce PACKAGE` is required only since 0.7.0; the lane reasons say the same |
| 2026-12-14 | Owner rulings | K12 to K17 ruled (R33, R34, R36); K11 replaced by one config path rule (R37); no command, flag or operand changes in 0.7.0 |
| 2026-12-14 | Integration | The `AGENTS.md` section and the IC-04, IC-08 and IC-15 amendments are made (RO.2 and RO.1); the two amendment notes say so |
| 2026-12-14 | Integration | Pin K7 also covers FAM-VOC-15 on the two lock hash keys of the `status` sample; two exemption rows in the lane cite it |
| 2026-12-14 | Owner rulings | Ruling 38: a managed config refuses a relative path in every path key, exit 78 naming the key; breaking against 0.6.8 |
| 2026-12-14 | Owner rulings | Ruling 39: a project trust key expands a leading `~`, `~user` and a missing home fail naming the key; breaking against 0.6.8 |
| 2026-12-14 | Integration | The variant and slug `managed_path_relative` replace the unreleased `blob_path_relative` |
| 2026-12-14 | Integration | The project trust key is resolved by the CLI caller through the public config path rule; slug `config_path_unexpandable` |
| 2026-12-30 | Integration | `use-version` joins pin K4; new pin K18 (`ocx update --self`), both from [`adr_ocx_version_selection.md`](./adr_ocx_version_selection.md), "Constitution and interface check" |
| 2026-12-31 | Owner ruling | Pin K4: `ocx.toml` keeps its hyphen keys, and new keys of it use hyphens too |
| 2027-01-01 | Owner ruling | `ocx upgrade` takes the flag pair of `ocx update`; pin K18 covers both |
