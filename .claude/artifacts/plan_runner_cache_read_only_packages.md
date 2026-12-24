# Plan: Runner cache and read-only packages

## Status

- State:   done
- Feature-branch: duo
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-24
- Next:     /hex-finalize
- Reviewed: bd249af680f5c76b6d55a03460c73e1da7c6f3d3
- **Plan:** plan_runner_cache_read_only_packages
- **Active phase:** 1 - contract wave, seven pipelines, integration
- **Step:** /hex-execute → integration gate green
- **Last update:** 2026-12-23 (written, reviewed once with 12 findings, all fixed)
- Finalize: 2026-12-24, result in the pull request

---

## Overview

**Status:** Approved
**Author:** hex-plan
**Date:** 2026-12-23
**Issue/Ticket:** none for the whole; closes [ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801) (step CFG.2)
**Related ADR:** [`adr_runner_cache_and_package_data.md`](./adr_runner_cache_and_package_data.md) (Accepted)
**Related Spec:** [`system_design_runner_cache_and_package_data.md`](./system_design_runner_cache_and_package_data.md), called "the design" below. It holds the full text of every contract.

## Objective

```text
today   $ echo x >> ~/.ocx/packages/…/content/bin/node     ok, and every package that shares the file changes
after   $ echo x >> ~/.ocx/packages/…/content/bin/node     permission denied

today   ocx --blob-cache-dir /c package pull …              /c/<registry>/…
after   ocx --cache-dir /c package pull …                   /c/ocx-cache.json, /c/blobs/<registry>/…
```

Both must be in 0.7.0: the first changes a default, and the second changes names that 0.7.0 freezes.

## Scope

### In Scope

Phases 1 to 3 of the design, section 12:

- Phase 1: one removal helper and the check that nobody goes around it.
- Phase 2: read-only packages, `[packages] read_only` and `writable`, output of `ocx vendor` and
  `ocx package test`, the home passed on to children, the troubleshooting page.
- Phase 3: `[cache] dir`, `--cache-dir`, `OCX_CACHE_DIR`, the new layout, `ocx-cache.json`, cache
  entries that cannot fail a pull, no trust in the "complete" mark of a cache, the guide for runners.

### Out of Scope

- Phase 4, compiled files in Python packages (C-052, S-08, S-09). It is work in other repositories.
- Phase 5, value formats, limits and `ocx cache prune` (C-001 to C-009, C-020 to C-034, C-080, S-02,
  S-04, S-13). The guide of this plan must not name a limit or a prune command as existing.
- Phase 6, the data directory (design, section 14).
- The integrity check, [ocx-sh/ocx#885](https://github.com/ocx-sh/ocx/issues/885).
- Changes in `rules_ocx`, `ocx-sdk-python`, `setup-ocx` and `ocx-mirror`: see [Follow-ups](#follow-ups).

## Research

N/A. The accepted decision record settles the choices. Four readers mapped the code for this plan.
Nothing of the change was built.

Measured for this plan on 2026-12-23, Linux 6.8 with `fs.protected_hardlinks=1`:

| Question | Result |
|---|---|
| Can a second user of the group hard-link a file with mode 664? | yes |
| The same with mode 444 | no, "Operation not permitted" |
| The same with mode 644 | no, "Operation not permitted" |
| `git clean -ffdx` over a home with a read-only package | exit 1, the package stays |

## Technical Approach

### Architecture Changes

```text
ocx_util             fs/protected_tree.rs   protect_tree, grant_dirs, remove_tree        new
ocx_config           [cache], [packages]    sections, merge, stripped in a project       new
ocx_oci              blob_lookup            blobs/ level, ocx-cache.json, problem = miss changed
ocx_store            hardlink, assemble     link refused → private copy; writable copy   changed
ocx_package_manager  protection.rs          which package is protected, writable, plain  new
                     tasks/pull.rs          protect after assembly, before the rename    changed
ocx_cli              package test, vendor   output a user can delete                     changed
```

How an install runs after the change:

```mermaid
sequenceDiagram
  accTitle: Install of a package with protection
  accDescr: The package manager picks the mode from the requested name, the store assembles the content, the content is protected and only then the package root is renamed into the store.
  autonumber
  participant C as ocx command
  participant M as Package manager
  participant S as Store
  C->>M: pull ghcr.io/acme/tool:3
  M->>M: decide(requested name)
  alt already installed
    M-->>C: reuse, warn if listed but shared
  else Protected or Plain
    M->>S: assemble with hard links
    S-->>M: content/ in the temporary directory
    opt Protected
      M->>S: protect_tree(content/)
    end
    M->>S: rename package root into packages/
  else Writable
    M->>S: assemble with writable copies
    M->>S: rename package root into packages/
  end
  M-->>C: installed
```

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| `remove_tree` first deletes as today, and gives directories their write permission back only after "permission denied" | A package from an older release costs nothing extra. |
| Protection runs after `assemble_layers` (`crates/ocx_package_manager/src/tasks/pull.rs:749`) and before the rename | Every install goes through `setup_owned_impl`. Later steps write only beside `content/`. Signing on macOS is already done. |
| A hard link that is refused with "permission denied" becomes a private copy of that one file | C-065 promises that an install works when a layer file belongs to another user. The link itself fails there (measured above), before any mode is set. The copy already exists as `LinkMode::place_or_copy`. |
| A cross-volume link still fails loudly | It is today's rule for a split home, and it is not a permission problem. |
| The name is decided once per install, from the name the caller asked for | `writable` lists names, and the store knows only digests. The first install decides (C-069). |
| `ocx package test --keep` and `--output` start the tool as a child and wait | Today they replace the process, so nothing could give the directories back afterwards (C-072). The call without flags already works this way. |
| `ocx patch test` uses the removal helper too | Its scratch store holds a protected package. The design does not name it. Without this, each run would leave a directory behind without a message. |
| Old names go without a tombstone | No release had them (C-015). |

## Component Contracts

The full text is in the design under the same ID. Here is what a test must show.

**Cache**

- **C-010** Precedence: `--cache-dir`, then `OCX_CACHE_DIR`, then `[cache] dir`. An empty variable counts as unset.
- **C-011** Layout: a pull writes `ocx-cache.json` first, then `blobs/…`. The mark is `{"schema_version": 1}` and is never written into a directory that is equal to, inside or around the home or a `[blobs] dirs` entry. `--blob-dir <cache>/blobs` reads the directory.
- **C-012** Any problem with one cache entry is one warning and a miss: wrong bytes, no read permission, a link, a file in place of a directory. The pull goes on with the registry and exits 0.
- **C-013** `[cache]` or `[packages]` in a project `ocx.toml` is an unknown section: exit 78, as for `[blobs]` today. A project tier in the config loader drops both with one warning each. (Corrected during execution, step CFG.1.)
- **C-014** `dir` is a file, or a link sits below it: one warning, the pull exits 0. Today this exits 74.
- **C-015** `--blob-cache-dir` exits 64. `OCX_BLOB_CACHE_DIR` and `[blobs] cache_dir` have no effect.
- **C-016** A nested `ocx` uses the same cache, also under `--clean`.
- **C-017** A list of signatures in the cache, and its "complete" mark, are not read. The home, a `[blobs] dirs` entry and the registry still count.

**Removal**

- **C-054** Parts 1 and 2: deleting follows no link, and giving permission back opens each directory without following a link. A target outside keeps content and mode. Parts 3 and 4 belong to the prune, phase 5.
- **C-073** After `ocx clean`, `uninstall --purge`, `exec --rm`, a repeated pull after a failed one, and `ocx clean` after a killed install: no directory of the package is left, exit 0. Files get no write permission back.
- **C-075** A direct `remove_dir_all` in `ocx_store`, `ocx_package_manager`, `package_test.rs` or `patch_test.rs` fails a test, unless a written reason stands beside it.

**Read-only packages**

- **C-058** A child resolves the home of its parent, also when `OCX_HOME` is unset and under `--clean`. An `OCX_HOME` in the child's environment wins.
- **C-060** Files and directories below `content/` lose every write bit. Other bits stay.
- **C-061** The time of the install decides, not the time of publishing.
- **C-062** Pulling installed content changes no directory mode and prints nothing about it.
- **C-063** A file shared with a new install becomes read-only in the old package too. Its directories stay writable.
- **C-064** Package root, `refs/`, `launchers/`, `install.json` and layer directories stay writable.
- **C-065** A file stays writable because the file system has no modes, or because it belongs to another user: the install exits 0 with one warning. A refused hard link becomes a private copy. That copy is protected, so it causes no warning.
- **C-066** `writable` entries are names without tag, digest or pattern. A bad entry exits 78 with slug `writable_package_invalid`, only in commands that install. A listed package shares no inode, and its dependencies are not writable.
- **C-068** A changed list or switch touches no installed package. Pulling a listed package that was installed before it was listed prints one warning with both commands and says what else can hold the package.
- **C-069** Two names with one digest share one content. The first install decides.
- **C-071** Output of `ocx vendor`: files 0644 or 0755, directories 0755.
- **C-072** `ocx package test`: protected while the tool runs. Nothing left without a flag, on every way out. With `--keep` or `--output` the directories are writable afterwards.
- **C-074** Windows: only files, by the read-only attribute. Removal works, and another package that shares the layer stays protected.
- **C-076** Root still writes. Documentation only.
- **C-077** `read_only = false` installs as 0.6.8 does, and `writable` has no effect. A bad entry in `writable` is then no error either.
- **C-078** The documented command removes a home and changes nothing outside it.
- **C-079** Protecting and copying follow no link. On macOS `codesign --verify` accepts a protected binary.

**Documentation**

- **C-081** `guides/cache-on-ci-runners.mdx`, without the anchor `#limits`. It says that nothing removes old entries yet, and that the directory can be deleted at any time.
- **C-082** `troubleshooting/read-only-packages.mdx`, without the anchor `#slow-python`, which belongs to phase 4.

**Internal interfaces, fixed by the contract wave**

```rust
// ocx_util::fs::protected_tree
pub enum Protection { Full, Partial { first: FileError } }
pub fn protect_tree(content: &Path) -> Result<Protection, FileError>;   // clears write bits, enters no link
pub fn grant_dirs(root: &Path) -> Result<(), FileError>;                // u+w on directories only
pub async fn remove_tree(root: &Path) -> Result<(), FileError>;         // a missing root keeps io NotFound
pub fn remove_tree_blocking(root: &Path) -> Result<(), FileError>;

// ocx_package_manager::protection
pub enum Placement { Protected, Writable, Plain }
pub struct PackageProtection { /* read_only: bool, writable: Vec<String> */ }
impl PackageProtection {
    pub fn decide(&self, requested: &PackageRef, default_registry: &str) -> Result<Placement, WritablePackageInvalid>;
}

// ocx_oci::blob_lookup
pub struct CacheLocation { pub dir: PathBuf, pub home: PathBuf, pub blob_dirs: Vec<PathBuf> }
impl BlobCacheDir { pub async fn open(location: CacheLocation, locks: PathBuf) -> Option<Self>; } // None: warned
```

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-01 | Two jobs, a new home each, one cache, `read_only = false` | Job 2 sends no blob request for the same digests. Plain `rm -rf` empties the home | Cache not writable: one warning, exit 0 |
| S-03 | Ten pulls of one package start together on an empty cache | All exit 0, each blob is there once | A pull killed while writing leaves no entry under a digest name |
| S-05 | A home filled by the previous release is used by the new one | `exec` works offline, no mode changes. After a new pull only that package and the files it shares are read-only | — |
| S-06 | The previous release runs `clean` on a home with read-only packages | It fails there. The new `ocx clean` then finishes, exit 0 | — |
| S-07 | A tool writes into itself | Permission denied. After listing it, `ocx pull` prints the commands, and after them the tool works | Bad list entry: exit 78 |
| S-14 | Job A overwrites one blob in the cache, takes read permission from another, plants a "complete" mark | Job B downloads both blobs, copies every signature, exits 0 | — |
| S-17 | A project sets `HOME=/tmp/x`, `OCX_HOME` is unset, a tool runs `ocx about` | It prints the outer home. `/tmp/x/.ocx/config.toml` is not read | — |
| C-056 | A job sets `OCX_HOME="$JOB_TEMP/ocx" OCX_CACHE_DIR=/var/cache/ocx` | Clean home each time, downloads from the cache | — |

## Interface changes

::::interface-change[Installed packages are read-only]{#ic-read-only surface=cli kind=changed compat=breaking}
| What | Before | After |
|---|---|---|
| File in `content/` | `-rwxr-xr-x` | `-r-xr-xr-x` |
| Directory in `content/` | `drwxr-xr-x` | `dr-xr-xr-x` |
| `rm -rf ~/.ocx` | works | fails, documented command works |

:::example[A tool changes itself, before]{#ex-ro-before mode=pseudo side=before shape=cli}
```console
$ echo x >> <home>/packages/<digest>/content/bin/node
$ echo $?
0
```
:::

:::example[A tool changes itself, after]{#ex-ro-after mode=pseudo side=after shape=cli}
```console
$ echo x >> <home>/packages/<digest>/content/bin/node
permission denied
```
:::
::::

::::interface-change[Section packages in config.toml]{#ic-packages-section surface=config kind=added compat=compatible}
| Key | Type | Default | Merge |
|---|---|---|---|
| `packages.read_only` | boolean | `true` | higher file wins |
| `packages.writable` | list of names | empty | union |

:::example[One package that may change itself]{#ex-packages-config mode=pseudo side=after shape=config}
```toml
[packages]
writable = ["ghcr.io/acme/flutter"]
```
:::

:::example[A bad entry]{#ex-packages-bad mode=pseudo side=after shape=cli}
```console
$ ocx pull
error: [packages] writable: "acme/flutter:3" has a tag, write the name only
$ echo $?
78
```
:::
::::

::::interface-change[Cache directory names and layout]{#ic-cache-dir surface=cli kind=changed compat=breaking}
| Before | After |
|---|---|
| `--blob-cache-dir` | `--cache-dir` |
| `OCX_BLOB_CACHE_DIR` | `OCX_CACHE_DIR` |
| `[blobs] cache_dir` | `[cache] dir` |
| `<dir>/<registry>/…` | `<dir>/ocx-cache.json`, `<dir>/blobs/<registry>/…` |
| field `blob_cache_dir` in `ocx shell state` | `cache_dir` |

No release had the old names.

:::example[A pull through the cache]{#ex-cache-layout mode=pseudo side=after shape=cli}
```console
$ ocx --cache-dir /c package pull <package>
$ ls /c /c/blobs
/c:        blobs  ocx-cache.json
/c/blobs:  <registry>  ocx-export.json
```
:::
::::

:::evidence[A file and a directory refuse a write]{#ev-ro level=black-box source=planned result=not-run covers=ic-read-only step=RO.1}
Test: test_installed_content_refuses_writes
:::

:::evidence[A listed package shares no file]{#ev-writable level=black-box source=planned result=not-run covers=ic-packages-section step=RO.2}
Test: test_writable_package_shares_no_inode
:::

:::evidence[A bad entry exits 78 in a pull and not in about]{#ev-writable-bad level=black-box source=planned result=not-run covers=ic-packages-section step=RO.2}
Test: test_bad_writable_entry_fails_only_installs
:::

:::evidence[Mark first, blobs one level down]{#ev-cache level=black-box source=planned result=not-run covers=ic-cache-dir step=CA.1}
Test: test_cache_layout_and_mark
:::

:::not-verified{#nv-1}
- Nothing is built. Every test above is planned.
- Windows (C-074) and macOS (C-060, C-079) run in CI only. This host is Linux.
- Protection makes an install of 12 000 small files 8.9 percent slower (1.10 s against 1.01 s).
- That a job of GitLab fails when `git clean` fails is an assumption. Only the exit code of `git clean` was measured.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| CFG | C-010, C-013, C-015, C-016, C-058; S-17 | `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/cache.rs`, `crates/ocx_config/src/packages.rs`, `crates/ocx_config/src/home.rs`, `crates/ocx_config/src/exec_state/policy.rs`, `crates/ocx_config/src/exec_state/policy/tests.rs`, `crates/ocx_config/tests/config_paths.rs`, `test/tests/test_exec_clean_home.py`, `test/tests/test_env_received_policy.py`, `test/tests/test_exec_env_compat.py` | 1 | — | | merged |
| FS | C-054, C-073, C-075 | `crates/ocx_util/src/fs.rs`, `crates/ocx_util/src/fs/protected_tree.rs`, `crates/ocx_store/src/file_structure/temp_store/temp_dir.rs`, `crates/ocx_store/src/file_structure/vendor_layout.rs`, `crates/ocx_package_manager/src/tasks/garbage_collection.rs`, `crates/ocx_package_manager/src/tasks/clean.rs`, `crates/ocx_package_manager/src/tasks/render_toolchain.rs`, `crates/ocx_package_manager/src/tasks/layer_staging.rs`, `crates/ocx_package_manager/src/tasks/patch_discovery.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_package_manager/src/patch/admit.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`, `crates/ocx_test_support/BUILD.bazel` | 1 | — | | merged |
| CA | C-011, C-012, C-014, C-017; S-03, S-14 | `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/blob_lookup/writer.rs`, `crates/ocx_oci/src/blob_lookup/stream.rs`, `crates/ocx_oci/src/blob_lookup/markers.rs`, `crates/ocx_oci/src/blob_lookup/transport.rs`, `crates/ocx_oci/src/copy.rs`, `crates/ocx_package_manager/src/tasks/export.rs`, `crates/ocx_package_manager/src/tasks/auto_verify.rs`, `test/tests/test_blob_cache.py` | 1 | — | | merged |
| DOC | C-056, C-076, C-078, C-081, C-082 | `website/src/content/docs/guides/cache-on-ci-runners.mdx`, `website/src/content/docs/troubleshooting/read-only-packages.mdx`, `website/src/content/docs/explanation/storage.mdx`, `website/src/content/docs/integration/unattended-ci.mdx`, `website/src/content/docs/integration/gitlab-ci.md`, `website/src/content/docs/integration/github-actions.mdx`, `website/src/content/docs/guides/update-ocx.mdx`, `website/src/content/docs/guides/clean-up.mdx`, `website/src/content/docs/guides/vendor.mdx`, `website/src/content/docs/guides/export-and-import.mdx`, `website/src/content/docs/guides/project-toolchain.mdx`, `website/src/content/docs/guides/roll-out-config-changes.mdx`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `agentic/rules/arch-principles.md`, `agentic/rules/product-context.md`, `agentic/rules/subsystem-cli.md`, `agentic/rules/subsystem-cli-commands.md`, `agentic/rules/subsystem-oci.md`, `agentic/rules/subsystem-tests.md`, `agentic/rules/subsystem-file-structure.md` | 1 | — | | merged |
| RO | C-060, C-061, C-062, C-063, C-064, C-065, C-066, C-068, C-069, C-077, C-079 | `crates/ocx_store/src/hardlink.rs`, `crates/ocx_store/src/file_structure/assemble.rs`, `crates/ocx_package_manager/src/protection.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_package_manager/src/tasks/pull_local.rs`, `test/tests/test_read_only_packages.py` | 2 | FS | hard | merged |
| PT | C-071, C-072, C-075, C-077 | `crates/ocx_store/src/file_structure/vendor_layout.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`, `test/tests/test_package_test.py`, `test/tests/test_package_vendor.py`, `test/tests/test_vendor.py` | 2 | FS | | merged |
| ACC | C-054, C-056, C-060, C-071, C-072, C-073, C-074, C-078, C-079; S-01, S-05, S-06, S-07 | `test/tests/test_read_only_removal.py`, `test/tests/test_runner_cache.py`, `test/tests/test_clean.py`, `test/tests/test_purge.py`, `test/tests/test_exec_rm.py`, `test/tests/test_project_env.py`, `test/tests/test_toolchain_offline_after_pull.py`, `test/tests/test_toolchain_render.py`, `test/tests/test_execution_records.py`, `test/tests/test_offline_portability.py`, `test/tests/test_managed_config.py`, `test/tests/test_patches.py`, `test/tests/test_vendor.py`, `test/tests/test_vendor_parity.py`, `test/tests/test_vendor_launcher.py`, `test/tests/test_package_test.py`, `test/tests/test_entrypoints.py`, `test/src/toolchain_fixtures.py`, `test/bench/harness.py`, `test/manual/README.md`, `test/tests/test_compat_v06_patches.py`, `test/scenarios/offline/reinstall-after-clean-and-purge.sh`, `test/scenarios/offline/reinstall-after-purge.sh`, `test/scenarios/offline/reinstall-after-purge-multi-layer.sh`, `test/scenarios/offline/reinstall-after-purge-with-deps.sh`, `test/scenarios/offline/reinstall-fails-when-cache-purged.sh`, `test/manual/scripts/teardown.sh`, `test/manual/scripts/teardown-integrations.sh`, `test/manual/scripts/teardown-patches.sh`, `test/manual/scripts/show-shims.sh`, `test/manual/completions-testing.md` | 3 | CFG, CA, RO, PT | | merged |

```mermaid
graph TD
    accTitle: Contract wave, seven pipelines in three waves, integration
    accDescr: After the contract wave CFG, FS, CA and DOC run in parallel. RO and PT start when FS is complete. ACC starts when CFG, CA, RO and PT are complete. Integration follows ACC and DOC.
    CW[Contract wave: names, signatures]
    subgraph W1["Wave 1, parallel"]
        CFG[CFG config and home]
        FS[FS removal helper]
        CA[CA cache directory]
        DOC[DOC pages and rules]
    end
    subgraph W2["Wave 2, parallel"]
        RO[RO protection at install]
        PT[PT vendor and package test]
    end
    subgraph W3["Wave 3"]
        ACC[ACC black-box tests]
    end
    INT[Integration]
    CW --> CFG
    CW --> FS
    CW --> CA
    CW --> DOC
    FS --> RO
    FS --> PT
    CFG --> ACC
    CA --> ACC
    RO --> ACC
    PT --> ACC
    ACC --> INT
    DOC --> INT
```

**Critical path:** contract wave → FS → RO → ACC → integration.

**Shippable after wave:** 1, after a regeneration of the generated files: the cache with its final
names, the home passed on, and a removal helper that has nothing to do yet. Wave 2 alone is not
shippable, because old tests still expect writable packages.

**Parallelization justification:** RO and PT wait for FS because their tests delete protected trees.
ACC is one pipeline because its two new modules and the repaired old ones share fixtures.

## Implementation Steps

> Each step writes its failing tests first, then the code. It runs only the tests it touched. The full
> gate runs once, at integration. Never `task verify`.

### Contract wave

One chain, committed before any pipeline starts. It touches files that pipelines own later.

- [x] **Step CW.1:** Rename the cache setting everywhere, without new behaviour
  - Files: `crates/ocx_env/src/vars.rs`, `crates/ocx_config/src/blobs.rs`, `crates/ocx_config/src/cache.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/exec_state/types.rs`, `crates/ocx_config/src/exec_state/types/tests.rs`, `crates/ocx_config/src/exec_state/types/field_names.golden.json`, `crates/ocx_config/src/exec_state/decode.rs`, `crates/ocx_config/src/exec_state/decode/tests.rs`, `crates/ocx_config/src/exec_state/policy.rs`, `crates/ocx_config/src/exec_state/policy/tests.rs`, `crates/ocx_cli/src/app/blob_settings.rs`, `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/app/env_flags.rs`, `crates/ocx_cli/src/api/data/shell_state.rs`, `crates/ocx_cli/src/exit/ocx_config.rs`, `crates/ocx_config/tests/config_paths.rs`, `crates/ocx_schema/contract/lane/vocabulary.toml`, `test/tests/test_config_paths.py`, `test/tests/test_blob_cache.py`
  - Covers: C-010, C-015
  - Details: The flag goes to `--cache-dir`, the variable to `OCX_CACHE_DIR`, the key to `[cache] dir`,
    the field in the execution state and in `ocx shell state` to `cache_dir`. `cache.dir` uses the
    shared `ConfigPath` definition. The exception for the old variable in `vocabulary.toml:605` goes.
    No tombstone, no ledger entry. The text of the generated page `reference/configuration.md` comes from
    the doc comments of the keys, so it is written here and in CW.2.
  - Commit subject: `feat(cli)!: the blob cache is set with --cache-dir, OCX_CACHE_DIR or [cache] dir`
- [x] **Step CW.2:** Add the section `[packages]` and hand it to the package manager
  - Files: `crates/ocx_config/src/packages.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_package_manager/src/lib.rs`, `crates/ocx_package_manager/src/protection.rs`, `crates/ocx_package_manager/src/error.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/exit/ocx_package_manager.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`
  - Covers: C-066
  - Details: Both keys parse and merge. `decide` returns `unimplemented!()`, and nobody calls it yet.
    `PackageManager::with_protection` follows `with_patches` (`crates/ocx_package_manager/src/lib.rs:729`);
    the struct literal at `lib.rs:996` must carry the value. The slug
    `writable_package_invalid` maps to `ConfigError`.
  - Commit subject: `feat(config): [packages] read_only and writable are accepted in config.toml`
- [x] **Step CW.3:** Fix the signatures of the removal helper and of the cache root
  - Files: `crates/ocx_util/src/fs.rs`, `crates/ocx_util/src/fs/protected_tree.rs`, `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/blob_lookup/writer.rs`, `crates/ocx_cli/src/app/context.rs`
  - Covers: C-011, C-054
  - Details: The helper bodies are `unimplemented!()`. `BlobCacheDir::open` takes a `CacheLocation` and
    returns an `Option`: an error of today becomes one warning and `None`. CA.1 owns the test of that.
    The layout stays as it is.
  - Commit subject: `refactor(oci): the cache root knows the home and the blob directories`
- [x] **Step CW.4:** Let test homes be deleted, and write the contract tests
  - Files: `test/conftest.py`, `crates/ocx_util/src/fs/protected_tree.rs`, `crates/ocx_package_manager/src/protection.rs`, `crates/ocx_config/src/loader.rs`
  - Covers: C-013, C-054, C-066
  - Details: The fixture `ocx_home` gets a teardown that gives directories below the test's temporary
    directory their write permission back. Pytest ignores a failed removal, so without it every home
    would stay on disk. The contract tests pin the signatures of "Internal interfaces" above: a link to
    an outside directory, a missing root, the union merge, each kind of bad entry, an
    entry without a registry.
  - Commit subject: `test: contract tests for read-only packages and the cache directory`

Check: `cargo check --workspace --all-targets`. The contract tests of CW.4 are red until their
pipeline lands. The golden tests in `ocx_schema` and `ocx_sdkgen` are red until integration.

### Pipeline steps

#### CFG: config tiers and the home

- [x] **Step CFG.1:** Strip both sections from a project, and keep precedence and nesting
  - Files: `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/cache.rs`, `crates/ocx_config/src/packages.rs`, `crates/ocx_config/tests/config_paths.rs`, `test/tests/test_env_received_policy.py`
  - Covers: C-010, C-013, C-015, C-016
  - Details: `fold_project_tier`, `resolve_payload_paths` (absolute paths only in a managed payload),
    `resolve_paths`, and the ambient arm of `retain_system_locked_sections` in `loader.rs`. Red first:
    a project `ocx.toml` with both sections gives two warnings and no effect; three different
    directories; an empty variable; `--blob-cache-dir` exits 64; the old key and variable do nothing;
    a nested `ocx` under `--clean` uses the cache of the outer one.
  - Commit subject: `feat(config): a project cannot set the cache directory or lift the protection of packages`
- [x] **Step CFG.2:** A child always gets the home of its parent
  - Files: `crates/ocx_config/src/exec_state/policy.rs`, `crates/ocx_config/src/exec_state/policy/tests.rs`, `crates/ocx_config/src/home.rs`, `test/tests/test_exec_clean_home.py`, `test/tests/test_exec_env_compat.py`, `test/tests/test_env_received_policy.py`
  - Covers: C-013, C-058, S-17
  - Details: `to_write` fills a missing or relative home with the resolved one, in both write modes.
    That covers child tools and plugins alike. Tests that expect no home in the state when `OCX_HOME`
    is unset change, because the contract changes. Red first: S-17 as a black-box test.
    Also one test for C-013: `[cache]` and `[packages]` in a project file exit 78.
  - Commit subject: `fix(config): a nested ocx uses the home of the ocx that started it, also when HOME changes`

#### FS: one way to remove a package

- [x] **Step FS.1:** Write the helper
  - Files: `crates/ocx_util/src/fs/protected_tree.rs`, `crates/ocx_util/src/fs.rs`
  - Covers: C-054, C-073
  - Details: `protect_tree` clears the write bits of files and directories, and skips a file that has
    none already, so a file of another user gives no false warning. Directories come after their
    content. On Unix a directory is opened with `O_NOFOLLOW | O_DIRECTORY` and changed through the
    handle. On Windows only files change, and `remove_tree` never clears the attribute.
    `move_dir` uses `remove_tree` for an existing target.
    Red first: a link to an outside directory keeps its target; a tree of 0555 directories goes away;
    files keep 0444 through another hard link; a missing root still reports "not found"; a refused mode
    change on several files gives `Partial` with the first error, and the walk goes on. The function that
    changes a mode is a private parameter, so a test can refuse it.
  - Commit subject: `feat(util): remove a directory tree whose directories are read-only`
- [x] **Step FS.2:** Send every removal of a package through it, and guard that
  - Files: `crates/ocx_package_manager/src/tasks/garbage_collection.rs`, `crates/ocx_package_manager/src/tasks/clean.rs`, `crates/ocx_package_manager/src/tasks/render_toolchain.rs`, `crates/ocx_store/src/file_structure/temp_store/temp_dir.rs`, `crates/ocx_store/src/file_structure/vendor_layout.rs`, `crates/ocx_package_manager/src/tasks/layer_staging.rs`, `crates/ocx_package_manager/src/tasks/patch_discovery.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_package_manager/src/patch/admit.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`, `crates/ocx_test_support/BUILD.bazel`
  - Covers: C-073, C-075
  - Details: Use the helper at `garbage_collection.rs:182`, `clean.rs:583`, `temp_dir.rs:30` and
    `render_toolchain.rs:1710`. Every other call outside tests gets the comment
    `// not a package tree: <reason>` on the line above. The scan reads both crates and the two
    command files, skips test code, asserts a minimum number of files read, and is shown red by a
    planted call. Its name goes into `_SKIPPED` in `BUILD.bazel`, because it walks crates that the
    test target does not depend on; the isolated target there runs it.
  - Commit subject: `refactor(package-manager): packages are removed through one helper`

#### CA: the cache directory

- [x] **Step CA.1:** Write the mark and the `blobs/` level
  - Files: `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/blob_lookup/writer.rs`, `test/tests/test_blob_cache.py`
  - Covers: C-011, C-014
  - Details: `open` joins `blobs` once, so entries and `.tmp` move together. The mark appears by one
    atomic rename before `blobs/`, only when `blobs/` does not exist and the real path does not overlap
    the home or a blob directory. An existing mark is never rewritten. An unusable directory is one
    warning and no cache. `_stray_files` in the test module must accept `ocx-cache.json`. Red first:
    `test_cache_layout_and_mark`, the overlap cases, `dir` as a file (exit 74 today),
    and a pull with `--blob-dir <cache>/blobs` from an unreachable registry.
  - Commit subject: `feat(oci): the cache directory carries ocx-cache.json and keeps blobs one level down`
- [x] **Step CA.2:** A bad entry is a miss
  - Files: `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/blob_lookup/stream.rs`, `crates/ocx_oci/src/blob_lookup/markers.rs`, `crates/ocx_oci/src/blob_lookup/transport.rs`, `crates/ocx_oci/src/copy.rs`, `test/tests/test_blob_cache.py`
  - Covers: C-012, S-03, S-14
  - Details: Sites that end the command today: `stream.rs:121`, `blob_lookup.rs:195` and `:246`,
    `transport.rs:504`, `copy.rs:440`. Only the cache becomes tolerant. The home and `[blobs] dirs`
    keep their errors. Red first: one test per kind of problem, and ten parallel pulls. The permission
    test skips itself as root and says so.
  - Commit subject: `fix(oci): a broken cache entry is downloaded again and never fails a pull`
- [x] **Step CA.3:** Ignore the "complete" mark of a cache
  - Files: `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/blob_lookup/transport.rs`, `crates/ocx_oci/src/copy.rs`, `crates/ocx_package_manager/src/tasks/export.rs`, `crates/ocx_package_manager/src/tasks/auto_verify.rs`, `test/tests/test_blob_cache.py`
  - Covers: C-017, S-14
  - Details: Two independent readers must change: `blob_lookup.rs:254` and `listing_complete` in
    `transport.rs:171`. The callers in `copy.rs:489`, `export.rs:598` and `auto_verify.rs:281` follow.
    Red first: a planted mark with one signature missing, then `package copy` copies all of them; an
    offline export with the list only in the cache fails and names `--no-referrers`. Counter-test: the
    same mark in the home and in a blob directory still counts.
  - Commit subject: `fix(oci): a shared cache cannot hide signatures from package copy`

#### DOC: pages and rules

- [x] **Step DOC.1:** Write the troubleshooting page and correct pages that remove or describe a home
  - Files: `website/src/content/docs/troubleshooting/read-only-packages.mdx`, `website/src/content/docs/explanation/storage.mdx`, `website/src/content/docs/guides/update-ocx.mdx`, `website/src/content/docs/guides/clean-up.mdx`, `website/src/content/docs/guides/vendor.mdx`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`
  - Covers: C-076, C-078, C-082
  - Details: Anchors of the design except `#slow-python`. `update-ocx.mdx:136` replaces its plain
    `rm -rf` by the command of C-078. The page also names a home that several users share: with
    protection, one user cannot remove a package of another, so such a home sets `read_only = false`.
  - Commit subject: `docs(website): what to do when a tool cannot write into its package`
- [x] **Step DOC.2:** Write the guide for runners and correct the pages that cache a home
  - Files: `website/src/content/docs/guides/cache-on-ci-runners.mdx`, `website/src/content/docs/integration/unattended-ci.mdx`, `website/src/content/docs/integration/gitlab-ci.md`, `website/src/content/docs/integration/github-actions.mdx`, `website/src/content/docs/guides/export-and-import.mdx`, `website/src/content/docs/guides/project-toolchain.mdx`, `website/src/content/docs/guides/roll-out-config-changes.mdx`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`
  - Covers: C-056, C-081
  - Details: `gitlab-ci.md:42` puts the home into the project directory and caches it. On a runner that
    keeps its checkout, `git clean` then fails on read-only packages (measured). The page caches
    `OCX_CACHE_DIR` below the project directory and puts the home outside of it. The guide says the same
    for every home inside a checkout, and that an archive must not be unpacked over an existing home.
    It does not mention limits or a prune command.
  - Commit subject: `docs(website): cache packages on CI runners`
- [x] **Step DOC.3:** Update the agent rules
  - Files: `agentic/rules/arch-principles.md`, `agentic/rules/product-context.md`, `agentic/rules/subsystem-cli.md`, `agentic/rules/subsystem-cli-commands.md`, `agentic/rules/subsystem-oci.md`, `agentic/rules/subsystem-tests.md`, `agentic/rules/subsystem-file-structure.md`
  - Covers: C-081, C-082
  - Details: New names in flag lists and layouts. One line each for the removal helper, the modes and
    the home fixture. The renders are made at integration.
  - Commit subject: `chore: agent rules name the cache directory and read-only packages`

#### RO: protection at install

- [x] **Step RO.1:** Protect new installs
  - Files: `crates/ocx_package_manager/src/protection.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_store/src/hardlink.rs`, `crates/ocx_store/src/file_structure/assemble.rs`, `test/tests/test_read_only_packages.py`
  - Covers: C-060, C-061, C-062, C-063, C-064, C-065, C-077, C-079
  - Details: `decide` gives `Protected` or `Plain`. A `Partial` result is one warning, exit 0. A hard
    link refused with "permission denied" becomes a private copy; any other error still fails.
    Rust tests need no second user: an injected refused link is copied, protected and gives no warning,
    and the function that turns a `Partial` value into a result gives success and exactly one warning.
    Red first: `test_installed_content_refuses_writes`, the paths of C-064 stay writable, a second pull
    changes no mode, the shared file of an older package, `read_only = false`, an outside link target.
    Rust tests with their own temporary directories need `grant_dirs` at their end.
  - Commit subject: `feat(package-manager)!: installed packages are read-only, so rm -rf on an OCX home needs its directories made writable first`
- [x] **Step RO.2:** Install a listed package as a private, writable copy
  - Files: `crates/ocx_package_manager/src/protection.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_package_manager/src/tasks/pull_local.rs`, `crates/ocx_store/src/hardlink.rs`, `crates/ocx_store/src/file_structure/assemble.rs`, `test/tests/test_read_only_packages.py`
  - Covers: C-066, C-069, C-079
  - Details: The requested name travels from `setup_impl` to `setup_owned_impl`. Only `package` holds
    it; `pinned` does not. Dependencies use the name in their declaration. `copy_private` keeps the mode
    of its source, so a copy from a protected layer must get the owner's write bit back. Red first:
    `test_writable_package_shares_no_inode`, `test_bad_writable_entry_fails_only_installs`, a listed
    package with an unlisted dependency, two names with one digest in both orders.
  - Commit subject: `feat(package-manager): a package listed in [packages] writable may change its own files`
- [x] **Step RO.3:** Warn when a listed package was installed before
  - Files: `crates/ocx_package_manager/src/protection.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `test/tests/test_read_only_packages.py`
  - Covers: C-068
  - Details: Two places reuse content: `reuse_installed` and the branch that waits for another task.
    One warning per package and command. "Shared" means that a regular file in `content/` has more than
    one link; the search stops at the first. Red first: the warning with both commands, no warning with
    `read_only = false`, no warning after the commands ran.
  - Commit subject: `feat(package-manager): a pull says how to reinstall a package that was listed as writable later`

#### PT: vendor output and package tests

- [x] **Step PT.1:** Give vendored files their normal modes
  - Files: `crates/ocx_store/src/file_structure/vendor_layout.rs`, `test/tests/test_vendor.py`, `test/tests/test_package_vendor.py`
  - Covers: C-071
  - Details: `normalise_tree` also sets files to 0755 when the owner may execute them, else 0644. Red
    first: a layer file set to 0444 or 0555 by the test. `StagedTree` removal keeps its written reason,
    because its directories are writable.
  - Commit subject: `feat(vendor): vendored files stay writable when the installed package is read-only`
- [x] **Step PT.2:** Leave nothing behind after `ocx package test` and `ocx patch test`
  - Files: `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`, `test/tests/test_package_test.py`
  - Covers: C-072, C-075, C-077
  - Details: One guard owns the directory, and its drop calls `remove_tree_blocking`, or `grant_dirs`
    for `--keep` and `--output`. All ways out go through it: passed, failed, refused, no script, an
    error after the install. `--keep` and `--output` start the tool as a child and wait, and its exit
    code is passed on. The scratch manager of `ocx patch test` (`patch_test.rs:165`) gets the protection
    settings too; without them it ignores `read_only = false`. The scan of FS.2 learns to refuse a plain
    `tempfile` directory in the two command files, because its implicit removal is no call the scan sees.
    Red first: each way out with a directory set to 0555 by the test.
  - Commit subject: `feat(cli): package test runs against a read-only package and leaves nothing behind`

#### ACC: black-box proof

- [x] **Step ACC.1:** Repair the tests and helpers that write into packages or copy homes
  - Files: `test/tests/test_project_env.py`, `test/tests/test_toolchain_offline_after_pull.py`, `test/tests/test_toolchain_render.py`, `test/tests/test_execution_records.py`, `test/tests/test_offline_portability.py`, `test/tests/test_managed_config.py`, `test/tests/test_patches.py`, `test/tests/test_vendor.py`, `test/tests/test_vendor_parity.py`, `test/tests/test_vendor_launcher.py`, `test/tests/test_package_test.py`, `test/tests/test_entrypoints.py`, `test/src/toolchain_fixtures.py`, `test/bench/harness.py`, `test/manual/README.md`
  - Covers: C-060, C-071, C-072
  - Details: A test that plants a file in a package first gives that one directory its permission back,
    through a helper. No test switches protection off to become green, except where 0.6.8 behaviour is
    its subject. `test_toolchain_offline_after_pull.py:407` ignores a failed removal today and must
    assert that the directory is gone.
  - Commit subject: `test: acceptance tests work with read-only packages`
- [x] **Step ACC.2:** Prove every removal and the upgrade
  - Files: `test/tests/test_read_only_removal.py`, `test/tests/test_clean.py`, `test/tests/test_purge.py`, `test/tests/test_exec_rm.py`, `test/tests/test_compat_v06_patches.py`, `test/scenarios/offline/reinstall-after-clean-and-purge.sh`, `test/scenarios/offline/reinstall-after-purge.sh`, `test/scenarios/offline/reinstall-after-purge-multi-layer.sh`, `test/scenarios/offline/reinstall-after-purge-with-deps.sh`, `test/scenarios/offline/reinstall-fails-when-cache-purged.sh`, `test/manual/scripts/teardown.sh`, `test/manual/scripts/teardown-integrations.sh`, `test/manual/scripts/teardown-patches.sh`, `test/manual/scripts/show-shims.sh`, `test/manual/completions-testing.md`
  - Covers: C-054, C-072, C-073, C-074, C-078, C-079, S-05, S-06, S-07
  - Details: One case per way of C-073, each checking that no directory is left. The killed install is
    a protected directory planted below `temp/`. `ocx package test` with a tool that writes into its own
    package fails with permission denied, and nothing is left; the same with `--keep`, and the directory
    can then be removed. The previous release comes from
    `test/src/previous_release.py`. C-078 runs the documented command with a link to an outside file.
    Smoke marker on: refuse a write, clean, purge with a shared file, `codesign --verify` on macOS, so
    that they run on Windows and macOS in the pull request.
    Found by ACC.1: the scripts below `test/scenarios/` and `test/manual/` that delete a home or its
    packages use the documented command of C-078. The case in `test_compat_v06_patches.py` is about
    recovery after a 0.6.8 `clean`, so it gives the package directories write permission before it.
  - Commit subject: `test: every way to remove a read-only package`
- [x] **Step ACC.3:** Prove the runner setups
  - Files: `test/tests/test_runner_cache.py`
  - Covers: C-056, S-01
  - Details: Two homes, one cache, a counting registry proxy; plain `rm -rf` with `read_only = false`;
    the command of C-078 with the default.
  - Commit subject: `test: two jobs with new homes share one cache`

### Integration and review

- [x] **Step INT.1:** Regenerate, one commit: goldens in `crates/ocx_schema/tests/golden/` and
  `crates/ocx_sdkgen/tests/golden/`, reference pages (`task website:reference:generate`), agent rules
  (`task agentic:check`), `grimoire.lock`. Raise `test/SUITE_FLOOR`, and `ACCEPTANCE_MODULE_TARGETS` in
  `scripts/bazel_gate_proofs.py` by the 3 new test modules, with their rows in `test/BUILD.bazel` and
  the floors in `test/limits/`. `crates/ocx_schema/tests/schema_outputs.rs:648` names the old
  key and expects `("CacheConfig", "dir")` now.
- [x] **Step INT.2:** Sweep: `git grep -nE 'blob[-_]cache[-_]dir|BLOB_CACHE_DIR|blobs\.cache_dir|\[blobs\] cache_dir'` finds
  nothing outside `.claude/artifacts/` and the tests of C-015. The type `BlobCacheDir` keeps its name.
- [x] **Step INT.3:** Integration gate, concurrent with the review, as separate calls:
  `task verify:scoped --force`; `task contract:lint`; `task claude:tests`; `task website:build` with
  `task website:check`; the five parts of the pull request job `lint`; `task satellite:verify` after a
  fetch.
- [x] **Step INT.5:** Two follow-ups found by PT.2: `crates/ocx_cli/src/exit.rs` needs a rung for
  `WritablePackageInvalid` (test `every_utility_error_reaching_the_cli_is_armed`), and `package test`
  with `--keep` or `--output` no longer replaces its process, so it sends its telemetry record like
  every other command. That removes `replaces_process()` in `crates/ocx_cli/src/app/telemetry.rs` for
  it and corrects `test/tests/test_telemetry_commands.py`, `reference/telemetry-settings.md` and
  `troubleshooting/telemetry.mdx`.
- [x] **Step INT.6:** Question for the review, found by CA.3: someone who can write to the cache plants a
  well-formed manifest that names the subject, but not the blobs it lists. `package export` then fails,
  and `package copy` probably too (not tested). Decide whether C-017 covers it, and fix or record it.
  **Answer:** it violated C-017; OCX now reads no referrer list from a cache.
- [x] **Step INT.7:** Two defects of the C-068 warning, found by RO.3. (1) It never appears on Windows:
  add a link-count helper to `ocx_util::fs` beside `same_dir.rs`, which already calls
  `GetFileInformationByHandle`, and use it in `has_second_name` in `protection.rs`. (2) A request by
  digest alone prints a by-name command that would install `latest`. Questions for the review: the
  by-name command does not free a package that `current`, another tag or a parent package still holds.
  **Answer:** both fixed; the warning also says that a selected or shared package stays.
- [x] **Step INT.4:** Measure the install of a package with at least 10 000 small files, with
  `read_only` true and false, ten runs each, medians. **More than 10 percent slower: stop and ask the
  owner** (design, section 8).
- [x] `/hex-review` over the landed range (call 1, three rounds; call 2 over the last commits, three rounds).
- [ ] Windows and macOS: smoke tests in the pull request, the full suites in the deep run that every
  finalize starts. C-074 and C-079 are open until that run is green.

## Follow-ups

Not part of this plan. Each needs the owner's word, because it changes another repository. They fit
after a canary build with this change exists.

| Repository | What moves |
|---|---|
| `rules_ocx` | `e2e/rbe/tests/test_offline.py` uses the old cache flag and layout. Two cleanups ignore a failed removal and would leave homes behind |
| `ocx-sdk-python` | regenerated flags, variables and the field `cache_dir`; `docs/reference/environment.md` |
| `setup-ocx` | caches `layers/` and `packages/` today. It should cache the cache directory (design, section 7.1) |

## Dependencies

No new library.

| Depends on | Status |
|---|---|
| Previous release binary for S-05 and S-06 | pinned in `ocx.toml` as `ocx-previous` |
| Windows and macOS runners | CI only |

## Rollback Plan

1. For one machine: `[packages] read_only = false`. Installed packages stay as they are.
2. For the release: revert the merges of ACC, PT and RO. FS, CA and CFG work without them.
3. Homes that already hold read-only packages need the command of C-078, or a release that has FS.

## Risks

| Risk | Mitigation |
|------|------------|
| A home inside a checkout: `git clean` fails on read-only packages, so the next job on that runner can fail. Our own GitLab page recommends that layout | DOC.2 changes the page. The commit subject of RO.1 is the changelog line |
| An archive of a home is unpacked over an existing home: `tar` cannot replace files in read-only directories, exit 2 (measured) | The guide says to unpack into an empty place. Follow-up for `setup-ocx` |
| Several users share one home through a group: a second user can install, but cannot remove packages of the first | The link falls back to a copy (RO.1). DOC.1 names `read_only = false` for such a home |
| A removal that ignores errors leaves directories behind without a message | The scan of FS.2, the guard of PT.2, and tests that assert on the directory and not on the exit code |
| Windows removes or unprotects a shared file | ACC.2 with the smoke marker. Nothing before the pull request can show it |
| Many small files make an install slower | INT.4, with a limit |
| CW.1 touches 23 files, and a moving `main` can conflict | It lands first and in one commit |

## Checklist

### Before Starting

- [x] ADR approved
- [ ] Branch `duo` holds no unrelated work

### Before PR

- [x] Integration gate green (`bd249af68`, 24 December 2026)
- [x] INT.4 measured: 1.10 s against 1.01 s for 12 000 files, 8.9 percent slower (medians of 20 runs, release build)
- [x] Every ID above has a green test, or stands under "not verified" with a reason

Not verified, or proven only in part:

| ID | What is open | Reason |
|---|---|---|
| C-074, C-079 (code signature) | everything on Windows and macOS | runs in CI only |
| C-054 | links of the kind Windows calls junctions | no test on any platform |
| C-065 | that the install itself falls back to a copy when a link is refused; the parts are tested | needs a file system that refuses links |
| C-078 | the PowerShell command on the page | no test runs it |
| S-03 | a pull killed while it writes a cache entry | only a failed write is tested |

### Before Merge

- [x] Code review approved (call 2, round 3)
- [ ] Release gate, `/hex-finalize`
- [ ] Deep run green on Windows and macOS
