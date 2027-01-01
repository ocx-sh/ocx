# Plan: Declare the platforms a tool is needed on in ocx.toml

## Status

- State:   done
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-31
- Next:     none
- Reviewed: b1bf590cba47c88a45e85467a7460a852ff28080
- Finalize: 2026-12-31, result in the pull request
- Feature-branch: hex/tool-platform-filter

---

## Overview

**Date:** 2026-12-31
**Issue/Ticket:** https://github.com/ocx-sh/ocx/issues/896
**Related ADR:** [adr_tool_platform_filter](../adrs/adr_tool_platform_filter.md)
**Source:** [discussion](../discussions/tool-platform-filter.md); its Decisions bind, its Verification section lists the test cases.

## Objective

A project can say on which platforms a tool is used, and which platforms its lock must have builds for.
The first skips, the second refuses.

## Scope

### In Scope

- `platforms` on an entry of `[tools]` and `[group.<g>.tools]`; `required-platforms` at the root of `ocx.toml`
- The skip in every command that builds a set of tools for a platform
- The refusal in the commit of a changed lock, and in `ocx lock --check`
- `ocx pull` names skipped tools, `ocx status` marks them; schema, SDK goldens, reference pages, guides

### Out of Scope

- An exclude list, a project-wide default filter, a version per platform, an `ocx add` flag
- The silent prompt hook (ocx-sh/ocx#906); any change to rules_ocx; the new keys in this repository's own `ocx.toml`

## Research

**Research artifact:** `.agents/research/research_tool-platform-filter-codebase-recon.md` lists every path that picks
a build for a platform. No further research runs.

## Technical Approach

```
ocx.toml ──parse──> ProjectConfig { tools, platforms, groups[g].{tools, platforms}, required_platforms }
                        │                                             │
      skip              │                                             │  refuse
ProjectLock ──for_platform(config, target)──> PlatformLock   ProjectLock ──ensure_required_builds(config)
   render, links, healing take only PlatformLock               MutationGuard::commit · ocx lock --check
select_tool_set(config, lock, groups, positionals, target) ──> ToolSelection { tools, skipped }
   exec, env, vendor, shell hook
```

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| Lists live in a map beside `tools`, as `inherited` does | `tools: BTreeMap<String, PackageRef>` has about 160 uses; none of them changes |
| `PlatformLock` is a type of its own | a renderer cannot be handed a lock that still holds skipped tools |
| The refusal is one function with two callers | the rule names no command, so a new command cannot miss it |
| One Rust pipeline | 48 GB of disk are free and each worktree needs its own cargo `target` |

## Component Contracts

- **C-001** `ocx_oci::PlatformFilter { os: OperatingSystem, arch: Option<Architecture>, os_features: Vec<String> }`
  in `crates/ocx_oci/src/platform/filter.rs`, re-exported beside `Platform`. `FromStr` reads `os[/arch][+feature[,feature]]`;
  `Display` prints the canonical spelling (features sorted, no duplicates) and round-trips. Refused with a
  `PlatformError`: a third `/` part (a variant), `any`, an unknown system or architecture, a pair absent from
  `SUPPORTED_PAIRS`, an empty part, a feature other than `libc.glibc` and `libc.musl`, a feature on a system other than
  Linux, a leading `!`. `macos` is answered with a hint to `darwin`, and `x86_64` / `aarch64` with `amd64` / `arm64`.
  `admits(&self, target: &Platform) -> bool`: `Any` is never admitted; the system must match; the architecture must match
  when given; every named feature must be among the target's features. The target's variant is ignored.
- **C-002** `ProjectConfig` gains `platforms: BTreeMap<String, Vec<PlatformFilter>>` and
  `required_platforms: Vec<Platform>`; `Group` gains `platforms`. A map holds only tools with a list, and an inherited
  tool carries the list of its `[tools]` entry. A tool value is a string or `{ package = "…", platforms = […] }`;
  `platforms` is optional, and a table without it equals the string. In a group `{ from = "default" }` stays; `platforms`
  or `package` beside `from`, any other key, an empty list, a value that is not a string and a value C-001 refuses are
  errors (exit 78) that name table, tool and value. `required-platforms` takes `Platform` strings; refused are `any`, a
  value without an architecture (the message suggests `os/arch`), an unknown feature as in C-001, and an empty list
  (the message says to remove the key). `[tools] x = { from = … }` stays an
  error. `ProjectConfig::needs(group, name, target) -> bool` is true without a list and else true when one value admits.
  `Clone` and `PartialEq` are written by hand and must cover the new fields; the project schema describes both forms.
- **C-003** `declaration_hash`: a tool with a list is hashed as `[name, identifier, [values]]` and a root list as
  `"required-platforms": [values]`; values are canonical strings, sorted and unique. Without either key the bytes are
  those of today: the frozen corpus is unchanged and `DECLARATION_HASH_VERSION` stays 1.
- **C-004** `ProjectLock::for_platform(&self, config: Option<&ProjectConfig>, target: &Platform) -> PlatformLock`, with
  `PlatformLock { tools: Vec<LockedTool>, skipped: Vec<SkippedTool> }` and `SkippedTool { group, binding }`; no
  config, nothing skipped; a stale lock is filtered all the same. `select_tool_set` takes `Option<&Platform>` (`None`
  skips nothing) and returns `ToolSelection { tools, skipped }`: each entry is filtered before groups are compared, and
  `skipped` lists only bindings that no selected entry and no positional provides. `changed_host_identifiers` leaves
  skipped tools out. `lenient_host_identifiers` does not: `patch_sync::lock_bases` feeds garbage collection, `patch
  sync` and `patch freeze` from it, and the companions of a skipped tool must keep their root; its callers that compose
  an environment filter with `needs`. A tool that is needed and has no build keeps `NoHostLeaf`.
- **C-005** `ensure_required_builds(config: &ProjectConfig, lock: &ProjectLock) -> Result<(), ProjectErrorKind>` in a new
  `crates/ocx_project/src/required_platforms.rs`. For every locked tool in every group and every required platform for
  which `needs` is true, one recorded platform must satisfy `is_compatible(required, offered)`; an `any` build covers
  all. A gap is `RequiredPlatformMissing` (exit 78, slug `required_platform_missing`) that lists every gap once: tool,
  declared identifier, platform. When a build exists that only adds a libc, the message proposes the value with that
  libc. `MutationGuard::commit` calls it right after the hash check, before anything is written, so `ocx lock` refuses a gap
  even when the lock would not change. A command that commits nothing, such as an `add` of a tool that is already
  there, does not check.
- **C-006** Rewrites: `add`, `remove`, `update` and `upgrade` leave a tool's table, its comments and its list alone and
  change only `package`. A binding that loses its `[tools]` source keeps its identifier and list as a literal table.
- **C-007** `ocx_package_manager`: rendering, link healing, `ToolchainLinks`, `default_group_roots` and the `bin` mode
  of the shell hook take a `PlatformLock` built from the project's config. A trampoline or link of a tool that became
  skipped is pruned by the next render. Garbage collection, purge, `patch sync` and `patch freeze` keep walking the whole lock.
- **C-008** `ocx_cli`: `pull`, `exec`, `shell`, `env` (project and global), `vendor`, `import`, `export -p`,
  `direnv export`, `inspect --resolve`, `inspect --closure` and the pull after a mutation skip silently, except that `pull` prints
  one stderr line through `ui().status`, which reaches stderr at the default log level in scripts too; `--quiet` covers
  only the payload and does not hide it. `export` without `-p` still takes every platform; with several `-p`
  each one is filtered by itself. `export` and `import` succeed with an empty set when every selected tool is skipped;
  the usage error (exit 64) stays for a selection that names nothing. Plain `inspect` chooses no platform and lists
  every binding.
  A tool asked for by name that is skipped, in every selected group that has it, is `ToolSkippedOnPlatform` (exit 78,
  slug `tool_skipped_on_platform`), naming tool, platform and `ocx.toml`. A command that is not found keeps exit 65 and
  slug `command_not_found`, and the message adds the skipped tools when there are any. `status` marks the tool:
  plain `skipped on this platform`, JSON `skipped: true|false` per tool, for the host. `lock --check` answers 88 for a
  stale lock first and else runs C-005; its help text names the new exit 78.
- **C-009** Published documents: the project schema with both keys, the `status` report with `skipped`, the two error
  slugs, the generated reference pages, and one place in the guides that says which key skips and which one refuses.

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | `ocx pull`, `ocx env`, `ocx exec -- <other>` with a tool listed for another platform | exit 0, other tools work, `pull` names the skipped tool | the tool has no list and no build: exit 78 `no_host_platform_manifest` as today |
| S-002 | `ocx exec <skipped tool> -- …`, `ocx pull <skipped tool>` | exit 78, slug `tool_skipped_on_platform` | an unknown name keeps exit 64 |
| S-003 | `ocx status` | the skipped tool is marked in plain and JSON output | no lock: the mark still shows |
| S-004 | the list in a group, through `from`, and one tool in two selected groups | each entry is filtered first; one that needs the tool is enough | `platforms` beside `from`: exit 78 |
| S-005 | `ocx lock`, `add`, `update`, `upgrade` with a required platform without a build | exit 78, `ocx.toml` and `ocx.lock` byte-identical | `ocx remove` of the tool with the gap succeeds |
| S-006 | `ocx lock --check`, and `ocx lock` after a list was added | 0 complete, 88 after an edit of either list, 78 on a gap with a matching hash, offline; the new lock differs only in `declaration_hash` | a reordered list gives 0 |
| S-007 | `-p linux/amd64+libc.musl` with a tool listed for `linux+libc.glibc` | skipped; used with `+libc.glibc` | — |
| S-008 | `macos`, `linux/x86_64`, `[]`, `linux` in `required-platforms` | exit 78 with a hint | — |
| S-009 | `ocx add`, `remove`, `update`, `upgrade` in a file with tool tables | tables and comments are kept | — |
| S-010 | `ocx export -p`, `ocx import`, `ocx vendor` with every selected tool skipped | exit 0 with an empty set | a selection that names nothing: exit 64 as today |

## Interface changes

::::interface-change[ocx.toml: platforms and required-platforms]{#ic-toml surface=ocx-toml kind=added compat=compatible}
| Key | Value | Effect |
|---|---|---|
| `tools.<name>.platforms`, `group.<g>.tools.<name>.platforms` | list of `os[/arch][+feature,…]` | skips the tool on every other platform |
| `required-platforms` | list of full platforms | refuses a lock that misses a build |

:::example[Both keys]{#ex-toml mode=pseudo shape=config}
```toml
required-platforms = ["linux/amd64+libc.glibc", "darwin/arm64"]

[tools]
jq = "ocx.sh/jqlang/jq:1.8.1"
agg = { package = "ocx.sh/asciinema/agg:1.7.0", platforms = ["linux", "darwin"] }
```
:::
::::

::::interface-change[Skipped tools in pull, exec and status]{#ic-skip surface=ocx-cli kind=added compat=compatible}
| Command | Before | After |
|---|---|---|
| `ocx pull` with a tool listed elsewhere | not expressible | exit 0 and one stderr line |
| `ocx exec <skipped> -- …` | not expressible | exit 78, `tool_skipped_on_platform` |
| `ocx status --format json` | no field | `skipped` per tool |

:::example[Pull and exec on windows]{#ex-skip mode=pseudo shape=cli}
```console
$ ocx pull
Skipped agg (not used on windows/amd64, see `platforms` in ocx.toml)
$ ocx exec agg -- agg --version
error: tool 'agg' is not used on windows/amd64: its `platforms` in ocx.toml are linux, darwin
```
:::
::::

::::interface-change[A lock without a required build is refused]{#ic-refuse surface=ocx-cli kind=added compat=compatible}
| Command | Before | After |
|---|---|---|
| any command that writes a changed `ocx.lock` | writes it | exit 78, `required_platform_missing`, nothing written |
| `ocx lock --check` with a matching hash and a gap | exit 0 | exit 78 |

:::example[Refused update]{#ex-refuse mode=pseudo shape=cli}
```console
$ ocx update bazel
error: ocx.lock would miss a build for a required platform:
  bazel (ocx.sh/bazelbuild/bazel:9.3.0) has none for darwin/arm64
```
:::
::::

:::evidence[Skip, by name, groups, status, libc, values, rewrites]{#ev-skip level=black-box source=planned result=not-run covers="ic-toml,ic-skip" step=P2.1}
Test: test_pull_skips_a_tool_listed_for_another_platform
Step P2.1 adds it to `test/tests/test_project_groups.py`.
:::

:::evidence[Refusal, stale, narrowing]{#ev-refuse level=black-box source=planned result=not-run covers=ic-refuse step=P2.2}
Test: test_lock_refuses_a_required_platform_without_a_build
Step P2.2 adds it to `test/tests/test_lock.py`.
:::

:::not-verified{#nv-1}
- Windows and macOS hosts: covered in CI only, this machine is Linux.
- rules_ocx with every tool skipped for one platform: checked by hand on a scratch copy, no test is added there.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| P1 | C-001, C-002, C-003, C-004, C-005, C-006, C-007, C-008; S-001, S-002, S-003, S-004, S-005, S-006, S-007, S-008, S-009, S-010 | `crates/ocx_oci/src/platform.rs`, `crates/ocx_oci/src/platform/**`, `crates/ocx_oci/src/lib.rs`, `crates/ocx_project/src/**`, `crates/ocx_package_manager/src/**`, `crates/ocx_cli/src/**`, `crates/ocx_schema/src/**` | 1 | — | | merged |
| P2 | C-009; S-001, S-002, S-003, S-004, S-005, S-006, S-007, S-008, S-009, S-010 | `test/tests/test_project_groups.py`, `test/tests/test_lock.py`, `test/tests/test_project_toml_preservation.py`, `website/src/content/docs/guides/**`, `website/src/content/docs/explanation/**` | 1 | — | | merged |

```mermaid
graph TD
    accTitle: Pipeline waves
    accDescr: The Rust pipeline and the tests-and-docs pipeline run side by side and meet at the integration
    subgraph W1["Wave 1 — parallel"]
        P1[P1 Rust]
        P2[P2 acceptance tests and docs]
    end
    P1 --> I[integration, gate, review]
    P2 --> I
```

**Critical path:** P1 (bounds wall-clock time)

**Shippable after wave:** 1 — the whole feature, once the generated files are written.

**Parallelization justification:** `ocx_package_manager` and `ocx_cli` could run beside `ocx_project`, but each Rust
worktree needs its own cargo `target` and 48 GB of disk are free.

## Implementation Steps

### Pipeline steps

- [ ] **Step P1.1:** `PlatformFilter` with parse, print, `admits`, and unit tests for every refusal of C-001
  - Files: `crates/ocx_oci/src/platform.rs`, `crates/ocx_oci/src/platform/filter.rs`, `crates/ocx_oci/src/platform/error.rs`, `crates/ocx_oci/src/lib.rs`
  - Covers: C-001
  - Test: `cargo nextest run -p ocx_oci platform`
- [ ] **Step P1.2:** both keys in the project config, their errors, `needs`, the schema and the declaration hash
  - Files: `crates/ocx_project/src/config.rs`, `crates/ocx_project/src/error.rs`, `crates/ocx_project/src/hash.rs`
  - Covers: C-002, C-003, S-008
  - Test: `cargo nextest run -p ocx_project config hash`
  - Details: every struct literal of `ProjectConfig` and `Group` in the crate gets the new fields; new error variants carry
    `#[exit(ConfigError, slug, summary)]`; add hash cases beside the frozen corpus and leave its literals alone; the doc
    comments on both keys state which one skips and which one refuses, because they render into the reference page; the
    comments that say only the tool maps feed the hash (`config.rs`, `hash.rs`) are corrected
- [ ] **Step P1.3:** mutations and the format-preserving writer keep tables, lists and comments
  - Files: `crates/ocx_project/src/mutate.rs`, `crates/ocx_project/src/document.rs`
  - Covers: C-006, S-009
  - Test: `cargo nextest run -p ocx_project mutate document`
  - Details: `sync_inherited` copies the list, `remove_binding_in_memory` drops it; a `[tools.<name>]` sub-table and an
    inline table behave the same
- [ ] **Step P1.4:** the coverage check and the refusal in the commit
  - Files: `crates/ocx_project/src/required_platforms.rs`, `crates/ocx_project/src/mutation.rs`, `crates/ocx_project/src/error.rs`, `crates/ocx_project/src/lib.rs`
  - Covers: C-005, S-005, S-006
  - Test: `cargo nextest run -p ocx_project required_platforms mutation`
  - Details: one test on `commit` proves that neither file is written, without naming a command
- [ ] **Step P1.5:** the lock as one platform sees it, the selection with its target, and every caller in the package manager
  - Files: `crates/ocx_project/src/compose.rs`, `crates/ocx_project/src/lock.rs`, `crates/ocx_project/src/lib.rs`, `crates/ocx_package_manager/src/**`
  - Covers: C-004, C-007, S-001, S-004, S-007
  - Test: `cargo nextest run -p ocx_project compose lock && cargo nextest run -p ocx_package_manager`
  - Details: `RenderRequest.lock`, `heal_links`, `ToolchainLinks.lock`, `render_home` and `default_group_roots` take
    `PlatformLock`; the test helper `lock_of` returns one, so the test bodies stay; `clean` and `purge` are not touched, and a unit test proves that
    `lock_bases` still returns a skipped tool
- [ ] **Step P1.6:** every command that builds a set of tools, the message of `pull`, names, `status`, `lock --check`
  - Files: `crates/ocx_cli/src/**`, `crates/ocx_schema/src/**`
  - Covers: C-008, S-001, S-002, S-003, S-006, S-010
  - Test: `cargo nextest run -p ocx`
  - Details: the callers are listed in the codebase recon; `grep` for `host_leaf`, `lookup_host_leaf`, `lenient_host_identifiers`,
    `lock.tools` and account for every hit; `pull` filters in `select_bound`, which also refuses a skipped name;
    `lock_pins` filters per platform; new slugs go into `crates/ocx_cli/src/exit/detail_rows.txt`
- [ ] **Step P2.1:** acceptance tests for the skip, seen red on the binary of the base commit
  - Files: `test/tests/test_project_groups.py`, `test/tests/test_project_toml_preservation.py`
  - Covers: S-001, S-002, S-003, S-004, S-007, S-008, S-009, S-010
  - Test: `cd test && uv run pytest tests/test_project_groups.py tests/test_project_toml_preservation.py -q`
  - Details: P2 builds nothing; the new cases are expected to fail on the base binary (`OCX_COMMAND`), each for the
    reason it names, and turn green at the integration; existing modules are used because a new one changes the counts
    pinned in `scripts/bazel_gate_proofs.py`, a gate file the goal does not allow
- [ ] **Step P2.2:** acceptance tests for the refusal, seen red on the binary of the base commit
  - Files: `test/tests/test_lock.py`
  - Covers: S-005, S-006
  - Test: `cd test && uv run pytest tests/test_lock.py -q`
  - Details: red and green as in P2.1; one case compares two locks and finds only `declaration_hash` different
- [ ] **Step P2.3:** guides and explanation pages
  - Files: `website/src/content/docs/guides/lock-and-reproduce.mdx`, `website/src/content/docs/guides/project-toolchain.mdx`, `website/src/content/docs/explanation/project-groups.mdx`
  - Covers: C-009
  - Details: which key skips and which one refuses, one example each, what to do when an update is refused

### Integration and review

- [ ] Both pipelines merged
- [ ] Generated files once: `crates/ocx_schema/tests/golden/{project,reports,errors}.json`, the SDK goldens, `website` reference pages (`cli.json` help included), `test/SUITE_FLOOR`
- [ ] Integration gate: `cargo fmt --check`, clippy and unit tests of the touched crates, `test_project_*`, `test_lock`, `test_status`, `test_vendor`, `test_toolchain_*`, `test_patches`, the structure lint, `task satellite:verify`
- [ ] A scratch copy of this repository with both keys: `ocx pull --dry-run -p darwin/amd64` exits 0
- [ ] rules_ocx on a scratch copy with every tool skipped for one platform
- [ ] `/hex-review` over the landed range, one fix round

## Rollback Plan

1. Revert the squashed commit. A file that uses the keys is then refused as an unknown key; no lock is damaged,
   because `ocx.lock` keeps its format.

## Risks

| Risk | Mitigation |
|------|------------|
| A reader of the lock keeps composing a skipped tool | `PlatformLock` in every signature that renders or links; the recon's list is checked hit by hit in P1.6 |
| The hash of a project without the keys changes | the frozen corpus runs in P1.2 |
| ocx-sh/ocx#905 lands first and touches the same files | rebase before the finalize, then rerun the gate |
| The disk fills up during the builds | one Rust worktree; its `target` is removed with the worktree |

## Checklist

### Before PR

- [ ] All tests passing
- [ ] Documentation updated
- [ ] Self-review complete

### Before Merge

- [ ] Code review approved
- [ ] The release gate passes
