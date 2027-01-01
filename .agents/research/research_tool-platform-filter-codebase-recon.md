# Research: tool platform filter, codebase recon

## Metadata

**Date:** 2026-12-31
**Domain:** cli
**Triggered by:** ocx-sh/ocx#896, a way to say in `ocx.toml` that a tool is only needed on some platforms
**Expires:** 2027-06-30
**Status:** current
**Supersedes:** none
**Feeds:** `.agents/discussions/tool-platform-filter.md`

Read basis: branch `tri` at f03611c25, same commit as origin/main. No build or test was run. Every behaviour below is read from code.

## Direct Answer

- Today nothing in `ocx.toml` states a platform. The lock records what exists. A missing leaf is an error, a note or a silent skip, depending on the command (table 1).
- Placements and what each touches are in "Placement evidence". No option is recommended.

## 1. Lock entry to host leaf

One primitive: `LockedTool::host_leaf` (`crates/ocx_project/src/lock.rs:160`), over `lookup_host_leaf` (`crates/ocx_project/src/resolve.rs:624`). Callers reach it through `resolve_selected_tools` (`compose.rs:283`), which fails the whole set on the first miss, or through `lenient_host_identifiers` (`lock.rs:475`), which returns one `Result` per entry.

The error is `NoHostLeaf`, exit 78, slug `no_host_platform_manifest` (`crates/ocx_project/src/error.rs:224-232`).

| Command | Where | No host leaf today | Other tools work? |
|---|---|---|---|
| `exec` | `crates/ocx_cli/src/command/toolchain_exec.rs:142-154` | hard error for any composed tool | only when NAMES leave the tool out |
| `env` (project) | `command/toolchain_env.rs:179-184` | hard error | no |
| `--global env`, global login and prompt layer | `command/toolchain_env.rs:423-430` | silently skipped | yes |
| `direnv export` | `command/direnv_export.rs:91-101` | stderr note `ships no build for this platform; skipping` | yes |
| `pull`, `pull --dry-run` | `command/pull.rs:73-90` | hard error, raised before the dry-run branch | only when NAMES leave it out (`select_bound`) |
| per-prompt hook, `activate = env`, and `ocx shell` | `crates/ocx_package_manager/src/activation.rs:491` (`compose_tool_set`); `command/self_group/activate.rs:543-559` | error is not `SessionError::Lock`, so the reconcile returns it and prints no plan | no, the whole prompt emits nothing |
| per-prompt hook, `activate = bin` | `crates/ocx_package_manager/src/mutate.rs:279-300` (`default_group_roots`) | no trampoline for that tool, debug log | yes |
| toolchain home render and link heal | `tasks/render_toolchain.rs:1025`, `:1193-1200` (`link_target`); `composer.rs:1071-1077` | no link, silent; a stale link is pruned | yes |
| `shell state` | `command/shell_state.rs:372-381` | composes nothing; reports only a stale lock | yes |
| `status` | `api/data/status.rs:227`, `:411-432` | plain note `not locked for this platform`; JSON has no marker | yes, never fails |
| `inspect` | `command/inspect.rs:105-110`, `:128` | default path picks no platform; `--resolve` or `--closure` is a hard error | only when NAMES leave it out |
| `export`, `import` with platforms | `command/export.rs:110-112` | hard error for a named platform; with no platform every recorded leaf is pinned (`:96-108`) | no / yes |
| `vendor` | `crates/ocx_package_manager/src/tasks/vendor.rs:282` | hard error | only when NAMES leave it out |
| `patch sync`, `patch freeze` | `tasks/patch_sync.rs:396-405`, `:559`, `:579` | entry has no base, skipped | yes |
| `lock`, `add`, `update`, `upgrade` | `crates/ocx_cli/src/app/project_context.rs:344-362` (`materialize_lock`, `changed_host_identifiers` at `lock.rs:452`) | hard error only for a changed entry when pull is on; files are already committed | unchanged tools are not checked |
| report of `lock`, `add`, `remove` | `api/data/lock.rs:38-41` | `digest` key omitted | yes |
| `remove` | `command/remove.rs:102-125` | no materialize step | yes |
| `clean` | `tasks/clean.rs:111`, `:151-166` | keeps all recorded leaves; patch bases skip the miss | yes |
| toolchain drift advisory | `tasks/toolchain_drift.rs:101-116` | compares locked platforms only | yes |

A dual-libc tie (`AmbiguousHostLeaf`) takes the same paths.

The repo itself works around this gap: `.github/workflows/acceptance.yml:60` notes that `ocx.lock` lacks a leaf for a default tool on macOS x64 and Windows arm64.

## 2. Reports

- `ocx status`, root `StatusReport` v2. `ToolStatus` has `declared` and `platform_digests` (`api/data/status.rs:41-58`). `host_leaf` is `#[serde(skip)]`. A JSON consumer cannot tell "no host build" without matching platforms itself. `status` passes the host only (`command/status.rs:49`).
- Roots that name tools and could need a state (all `schema_version` 2 unless noted):
  - `StatusReport` (`api/data/status.rs`): all groups, all platforms.
  - `LockReport` (`api/data/lock.rs:18-31`): host digest omitted on a miss. Used by `lock`, `add`, `remove`.
  - `InspectReport` (`api/data/package_inspect.rs`): per binding.
  - `WarmedPaths` and `PullDryRun`: per pulled tool; a skipped tool has no row slot.
  - `UpdateReport` and `VerboseUpdateReport`, `UpgradeReport`: per `(group, name, platform)` (`api/data/update.rs:110-125`).
  - `EnvVars`: rows per variable; `VendorReport` (v1).
- Gate rules. A new optional output field, enum value or union variant is additive: no ledger entry, no version bump (`.claude/artifacts/adr_ocx_interface_contract.md:283`, `:333`; IC-15 at `.claude/rules/subsystem-interface-contract.md:61`). Enums must be open (`x-ocx-enum` and `x-extensible-enum`). A consumer must treat an unknown status as failure.
- The same table rates a "widened input constraint" as additive. `ocx.toml`'s schema is class `input-strict` (`crates/ocx_schema/contract/contract.toml`, document `project`). Goldens live in `crates/ocx_schema/tests/golden/`.
- Release line: 0.7.x adds only (`AGENTS.md`, "Release line").

## 3. How mutations rewrite `ocx.toml`

- All go through `render_preserving` (`crates/ocx_project/src/document.rs:27`). It edits with `toml_edit`, then re-parses and requires equality with the candidate, else `ManifestEditDiverged`.
- Comments, key order and spacing survive. CRLF becomes LF and a BOM is dropped (`document.rs:4-7`). Only `tools`, `group.*.tools` and `activate` are synced (`:79-81`).
- A key would be lost in `sync_bindings` (`document.rs:137-161`). It loops over every binding, not only the touched one. It reads the current value with `Item::as_str`. A table value gives `None`, so `write_binding` (`:170-181`) replaces the whole value with a string.
- `is_from_default` requires a table of length 1 (`:163-166`). `{ from = "default", platforms = [...] }` would be flattened to a literal.
- The round-trip check catches the loss only if the new data is in `ProjectConfig::eq`, which is hand-written (`config.rs:243-258`). `Clone` is hand-written too (`:224-240`). A field left out of `eq` is dropped silently.
- `{ from = "default" }`: resolved at parse time to the `[tools]` identifier (`config.rs:568-601`); the name is kept in `Group.inherited`. `sync_inherited` copies the identifier only (`mutate.rs:206-220`). Retag of an inherited binding edits `[tools]` (`mutate.rs:321-331`).
- Parser shapes today: `[tools]` is `BTreeMap<String, String>` (`config.rs:268-269`). A group tool is `RawGroupTool::{Literal, From}` and `RawFromRef` denies unknown fields (`config.rs:568-579`).

## 4. Declaration hash

- Input: JCS of `{"default": [[name, identifier]], "group.<g>": [...]}` (`hash.rs:19-52`). `DECLARATION_HASH_VERSION = 1`; a lock with another version is refused (`lock.rs:598-602`). Frozen corpus in `hash.rs`.
- Compared by `ProjectLock::is_current` and `declarations` (`lock.rs`; both also check that each entry names the declared repository). Users: `bind_current` in `pull` and `select_tool_set`, `hook.rs:52`, `activation.rs:751`, `shell_state.rs:381`, `status`, `lock.rs:139`, `update.rs:90`, `:126`, `mutation.rs:126`, `resolve.rs:203`.
- Changed hash:
  - composing commands exit 65, `lock is out of sync with ocx.toml (...); run `ocx lock` to reconcile` (`error.rs:684-688`);
  - `lock --check` and `update --check` exit 88 (`command/lock.rs:147-157`, `update.rs:220-223`);
  - `direnv export` warns and uses stale digests (`direnv_export.rs`, "ocx.lock is stale");
  - the prompt hook, read from code: prints `ocx: ...` once and keeps the previous scope (`activate.rs:541-558`, `:735-750`). A run showed otherwise for a missing host build: nothing is printed, see Key Finding 2;
  - `status` shows `current: "stale"`, exit 0.
- Unchanged hash: nothing is printed.
- Keys documented as never invalidating the lock: top-level `lazy-mode`, `lazy-report` (`config.rs:171-182`), group `lazy-mode` (`:56`), `[package.*]` `no-patches`, `lazy-mode`, `lazy-report` (`:104-115`, `:162-166`), `[env]` and `group.*.env` (`:146-148`), and others listed in `website/src/content/docs/reference/project-file.md:17-254`. `[[trust.policy]]` is tested to not affect it (`config.rs:1027`).
- Stated reasons: hashing any other field forces a needless re-lock (`config.rs:129-130`); `[env]` does not change which packages resolve (`config.rs:146-148`); `[package]` is resolve-time policy, not a tool binding (`config.rs:165`).

## 5. Consumers that read `ocx.lock` without `ocx.toml`

| Consumer | Data source | Tool to platform | Missing digest today |
|---|---|---|---|
| rules_ocx (origin/main a58283e) | `ocx vendor --manifest-only -p <platform> -g ...`, then `manifest.json` (`ocx/extensions.bzl:225-305`, `set_repo.bzl` `vendor_args`); fetch runs `ocx vendor`. It never parses the lock. The lock text is a cache key (`facts.bzl:45-75`); `ocx.toml` is read only on a cache miss | `platforms` tag, full ocx platform strings as the lock keys them (`extensions.bzl:51-55`); rows recorded per platform, hub tool names are the union (`extensions.bzl:436-450`) | `ocx vendor` exits 78, resolution fails. The doc says a platform is never dropped silently |
| find_ocx (fef0139) | `ocx --format json status` once per project file, then `ocx --format json env` at configure, and `ocx exec` as a command prefix (`ocx.cmake:2874-2890`, `:3300-3335`). No lock parsing | maps no platform; joins `status` `platform_digests` (all platforms) with `env` row digests (`ocx.cmake:597-598`, `:3661-3690`) | `env` fails for the whole selection. The `exec` form fails at build time |
| setup-ocx (808def0) | checks `ocx.lock` exists (`src/project.ts:72-75`), runs `ocx --project <f> pull` and `env --ci=github` (`:130-145`) | host only | the step fails |
| ocx-mirror (origin/main 577d9189) | `.github/actions/release-ocx/action.yml:50-80` parses `ocx.lock` with `tomllib`, takes `[[tool]]` name `ocx`, group `release`. Also uses rules_ocx (`MODULE.bazel:126-130`) | `RUNNER_OS-RUNNER_ARCH` to `os/arch`, key equal or prefix `os/arch+` | error `ocx.lock has no locked release-group ocx for <platform>` |
| `ocx clean`, purge | every registered lock, all leaves; `ocx.toml` read only for patch-base tags (`tasks/clean.rs:99-116`) | all | ignored |
| `ocx patch sync/freeze` | registered locks (`patch_sync.rs:430-500`) | host or named | skipped |
| consent evaluation | lock repositories only (`consent.rs:172`) | none | ignored |
| this repo | `MODULE.bazel:154` (rules_ocx); `test/src/shell_matrix.py:404` writes a lock | | |

Sibling state:

- rules_ocx: checkout HEAD 065d208 on `hex/bazel-rbe-rules-ocx`, 5 ahead and 5 behind origin/main. Cited from origin/main.
- find_ocx: fef0139, level with origin/main.
- setup-ocx: 808def0, level.
- ocx-mirror: HEAD f9169383, 13 behind. Cited from origin/main.

rules_ocx already has a per-platform analysis error for a tool missing from one set: `the selected set holds no tool '<t>'` (`ocx/private/set_rules.bzl:105`). Today resolution never gets that far.

`ocx vendor -p`, `status` and `env` are the three CLI surfaces the integrations depend on. A filter applied inside `resolve_selected_tools` and `select_tool_set` reaches rules_ocx without a change there, unless every tool is filtered out for a platform (not checked).

## 6. Platform grammar and existing filters

- `Platform::from_str` (`crates/ocx_oci/src/platform.rs:424-478`): `any` or `os/arch[/variant][+feature,...]`. A bare `linux` is rejected (fewer than two parts). OS values: `linux`, `darwin`, `windows`, `wasip1`, `wasip2` (`platform/operating_system.rs:66-74`). So `macos`, as mise spells it, is not accepted.
- CLI `-p/--platform` takes that grammar.
- `patch.v2` `rule.when` / `rule.unless`: `on` is `package:identifier`, `package:digest`, `annotation:<key>` or `fact:<name>` (`website/.../reference/rule-document.md:76-83`). No platform or OS field. Script `ctx` holds only `package` and `facts` (`crates/ocx_script/src/matcher.rs:305-317`).
- `config.toml` `[facts]`: string to string, set by hand or by config layers (`reference/configuration.md:86-92`). Not detected from the host as a platform key.
- Script host API (`ocx package test --script`): `ocx.target_platform.os`, `ocx.os.Linux` etc. (`reference/script-host-api.md:17-18`; `os_value.rs:36-40`). This is a test-script value, not a filter in a document.
- `ocx.lock`: `[tool.platforms]`, keys are canonical platform strings or `any`.
- Package metadata dependencies (published form): `platforms` map of platform key to digest (`crates/ocx_package/src/metadata/authoring.rs:254`). A map, not a filter.
- ocx-mirror spec: `platforms:` map keyed `os/arch` with `min_version`, `max_version`, `exclude` (`crates/ocx_mirror_spec/src/lib.rs:253`, `:620-645`; `docs/reference/mirror-yml.md:278-310`). `os_version` or bare OS keys: not found.
- rules_ocx: `platforms` attribute, full strings.
- `[tools]` in `ocx.toml`: no platform key.

## 7. Host presentation

- `Platform::current` gives `os/arch`, no variant, `os_features` = detected libc tags (`platform.rs:180-196`). Unsupported host falls back to `any` (`host_or_any`).
- glibc host: `+libc.glibc`. Matches offers that are bare or `+libc.glibc`.
- dual-libc host: `+libc.glibc,libc.musl`. Matches bare, either single, or the combined key. Two single-libc leaves tie: `AmbiguousHostLeaf` (`resolve.rs:3058` test).
- Matching rule: offered features must be a subset of host features; more specific wins (`platform.rs:251-300`, `:302-345`).
- darwin/arm64 and windows/arm64: `is_compatible` requires equal os and arch (`platform.rs:277`). No Rosetta or Windows emulation fallback exists. Publishers can alias the amd64 image under an arm64 key (`lock.rs:1283` comment, `publisher.rs:691`).
- `--platform` changes the composed platform on `env` (`toolchain_env.rs:159`), `pull`, `inspect --resolve/--closure`, `vendor`, and for materialize and report on `add`, `lock`, `update`. `export`/`import` take a list. `exec`, `direnv export`, `status`, `remove`, `upgrade` and the prompt hook use the host (`toolchain_exec.rs:141`, `direnv_export.rs:82`, `upgrade.rs:222`).
- Consequence for a filter: it must be defined against the target platform, not the host, or `env -p`, `vendor -p` and rules_ocx cross-platform runs disagree.

## 8. Group rules

- `select_tool_set` (`compose.rs:150-245`): groups in `-g` order. Same binding in two selected groups with identical `LockedTool` content (repository and `platforms`) collapses to the first. Different content keeps both.
- `check_duplicate_selection` (`compose.rs:250-275`) then fails with `DuplicateToolAcrossSelectedGroups`. Commands filter by NAME first. `--with` replaces before the check.
- `filter_by_names`: a name in two groups with different content exits 64 (`project_context.rs`, `filter_by_names`).
- Content equality ignores any declaration-only data. Two groups with the same locked tool but different `platforms` lists would collapse to the first. A filter needs a rule for this.
- `from = "default"`: resolved at parse time, so lock and hash see a plain identifier; `from_default_and_literal_forms_share_one_declaration_hash` (`config.rs:1068`). Whether it would also inherit a platform list is undecided.

## 9. PR 905 (`feat/use-version`, draft, head 3b373794f)

- The API diff is too large for `gh pr diff`. Read from the local `origin/feat/use-version` ref, which is at the PR head.
- Adds to `ocx.toml`: a top-level string `use-version`. Adds to `ProjectConfig`, `RawProjectConfig`, `Clone` and `PartialEq` in `config.rs`. Not hashed.
- Adds to `ocx.lock`: a `[self]` table (`declared`, `version`, `digest`, unknown fields kept). `lock_version` stays 4. `is_current` and `declarations` also compare `[self]` with the key (C-003 in `.claude/artifacts/adr_ocx_version_selection.md`).
- Overlap with this topic: same parser file and structs, same `lock.rs` staleness functions. `hash.rs` is not listed as changed for the key.
- Older OCX (0.6.8) with a new key: `ProjectConfig` denies unknown fields, so exit 78. A new `ocx.lock` table is refused too, since the lock denies unknown fields. A table value under `[tools]` fails 0.6.8 and today's build as a type error.
- After 905, a 0.7.0 or later install reads `use-version` even when the rest of the file has keys or syntax it does not know, and hands over to the locked version (ADR, "Frozen from 0.7.0 on", item 1; `config.toml` rules do not apply to `ocx.toml`). So a project that adds both `use-version` and a new tool form is readable by teammates on 0.7.0. Without `use-version`, a 0.7.0 that predates the table form refuses the file. Not tested.
- The freeze list does not include the shape of `[tools]` values.

## Placement evidence

| Placement | For | Against | Touches |
|---|---|---|---|
| A. Table value per tool (`{ package, platforms }`), as in the issue | Sits with the tool; works in group tables; room for later per-tool keys; mise has the same shape | Changes the value type: older OCX cannot parse; `sync_bindings` flattens tables today; `from` needs an inherit rule | `config.rs` raw types, `Group`, `eq`, `clone`, schema (`group_tools_schema`), `document.rs`, `mutate.rs`, hash, `compose.rs`, lenient callers, reports, docs |
| B. `[package."<id>"] platforms = [...]` | `PackageSettings` exists; no change to `[tools]` value shape or to `sync_bindings` | Keyed by package, not binding or group, so two groups cannot differ; section is documented as resolve-time policy that never stales the lock; `deny_unknown_fields`, so older OCX still refuses | `PackageSettings`, `package_settings` lookup (`config.rs:380-400`), compose, reports |
| C. Separate table or top-level key listing filtered bindings | Leaves tool values as strings | Second place to keep in step with `[tools]` on add, remove, rename; still unknown to older OCX | `ProjectConfig`, parser, mutate, hash choice |
| D. Project-wide `platforms = [...]` | Previously designed (ADR Decision 4C) | Does not express per-tool gaps, which is #896 | resolve, lock |
| E. Record it in `ocx.lock` | Lock-only readers would see it | rules_ocx, find_ocx, setup-ocx do not read the lock's content; lock structs deny unknown fields | `LockedTool`, lock reader, schema |

Where the filter is applied, whatever the placement:

- `select_tool_set` (`compose.rs:150`) has the config and covers `exec`, `env`, `inspect`, `vendor`, per-prompt. It takes no platform today.
- Not covered by it: `pull` (`select_bound`), `direnv export` and global env (`lenient_host_identifiers`), `materialize_lock`, `default_group_roots`, `link_target` (lock only, no config), `lock_pins` (export/import).

Earlier decisions in-repo (`.claude/artifacts/adr_project_toolchain_config.md`):

- Decision 4C (`:301-317`) chose a top-level `platforms = [...]` as an opt-in override of what `lock` resolves, with `unavailable = true` for missing leaves.
- Amendment D (`:749-762`): `exec` silently skips a tool marked unavailable.
- Amendment H (`:842-850`) rescinded B1 and says the `platforms` field no longer exists. The lock today records available leaves only, with no `unavailable` marker, so D's silent skip is not implemented.

## Key Findings

1. Behaviour on a miss differs by path: hard error (`exec`, `env`, `pull`, `vendor`), note (`direnv`), silent skip (global env, render, `bin` trampolines).
2. The `env`-mode prompt hook emits nothing on one miss: it logs at debug level and exits 0 (`activate.rs:121`). Corrected 2026-12-31 by a run on Linux with bash: the project tools are missing, the global tools stay applied (ocx-sh/ocx#906).
3. Any new per-binding data must reach `eq`, `clone`, `sync_bindings` and `is_from_default`, or a later `ocx add` drops or refuses it.
4. No existing OCX document accepts a bare OS. None filters by platform except the mirror spec and rules_ocx's `platforms`.
5. Integrations consume CLI commands, not the lock. The one direct lock parser is ocx-mirror's release action.

## Sources

| Source | Type | Date | Relevance |
|--------|------|------|-----------|
| https://github.com/ocx-sh/ocx/issues/896 | Issue | 2026-12-31 | the request and open questions |
| https://github.com/ocx-sh/ocx/pull/905 | PR | 2026-12-31 | `use-version` and `[self]` |
