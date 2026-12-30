# Plan: Cache limits, read-only caches and `ocx cache prune`

## Status

- State:   done
- Feature-branch: hex/adr-runner-cache-and-package-data
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-29
- Next:     none
- Reviewed: 72f78377b141289362ee22f11df0d9fe9d6cc7e7
- **Plan:** plan_cache_limits_and_prune
- **Active phase:** 1 - contract wave, seven pipelines, integration
- **Step:** awaiting /finalize
- **Last update:** 2026-12-30 (review approved, final gate green)

---

## Overview

**Status:** Draft
**Author:** hex-plan
**Date:** 2026-12-29
**Issue/Ticket:** closes [ocx-sh/ocx#760](https://github.com/ocx-sh/ocx/issues/760), prepares [ocx-sh/ocx#50](https://github.com/ocx-sh/ocx/issues/50)
**Related ADR:** [`adr_runner_cache_and_package_data.md`](./adr_runner_cache_and_package_data.md) (Accepted, with its amendment of 2026-12-29, called "the amendment" below)
**Related Spec:** [`system_design_runner_cache_and_package_data.md`](./system_design_runner_cache_and_package_data.md), called "the design" below, sections 5.1 to 5.9. It holds the full text of every contract. Where the amendment differs, the amendment is in force.

## Objective

```text
today   [cache] dir = "/var/cache/ocx"                      grows until the disk is full
after   max_age = "30 days", max_size = "20 GB"             each install prunes at most once a day
        $ ocx cache prune --dry-run --max-size 2GB          lists what would go and what remains

today   a machine that may only read the cache              warning: the cache "cannot be used"
after   read_only = true                                    no message, the cache is used

today   the network drops while a layer is read             the good entry is deleted for everybody
after   the same                                            the entry stays, the registry is next
```

## Scope

### In Scope

Phase 5 of the design with the amendment: C-001 to C-009, C-012 (addition), C-020 to C-037, C-080,
the anchors `#limits`, `#read-only-cache` and `#network-drives` of C-081; S-02, S-04, S-13.

### Out of Scope

- Limits for the OCX home. Only the shared parts of C-037 are built. `ocx clean` does not change.
- `min_free`, a variable or flag for `read_only`, `ocx cache size` (amendment, "Not taken").
- Network drives on Windows and macOS clients. The guide says that they are not tested.
- Phases 4 and 6 of the design, and changes in other repositories.

## Research

N/A for the design: the accepted decision record settles it. Prior art is in
[`cache-limits-interface-prior-art.md`](../../.agents/research/cache-limits-interface-prior-art.md), the
input tables for durations and sizes in
[`runner-cache-and-package-write-protection-duration-size-spelling.md`](../../.agents/research/runner-cache-and-package-write-protection-duration-size-spelling.md).

Four readers mapped the code for this plan. What they found, from reading and not from a run:

| Finding | Where | Consequence |
|---|---|---|
| A read error in a cached layer ends as a digest mismatch, and the entry is removed | `ocx_oci/src/client.rs:2035`, `ocx_package_manager/src/tasks/pull.rs:1430` | LKP.1 |
| The same for a manifest | `ocx_index/src/chained_index.rs:375` | LKP.1 |
| A hit never touches the file, so "last use" is the download today | `ocx_oci/src/blob_lookup/stream.rs` | LKP.2 |
| `reject` compares the time of the file with the time at open, so a refresh in between would leave a bad entry in place | `ocx_oci/src/blob_lookup/writer.rs:769` | LKP.2 refreshes first, then records the identity |
| `serde(flatten)` hides unknown keys from `ocx config test` and drops the position of an error | `ocx_package_manager/src/managed_config/preview.rs:45` | Key decision 2 |
| `LockedFile` creates a missing file, and its timeouts run on the blocking pool of the runtime | `ocx_util/src/fs/locked_file.rs`, `file_lock.rs:36` | PRN.2 |
| On Unix `ocx exec` replaces its own process, so nothing runs after it | `ocx_cli/src/command/exec.rs:213`, `toolchain_exec.rs:372` | Key decision 5 |

## Technical Approach

### Architecture Changes

```text
ocx_util             value_format         Duration, Size, PruneInterval: parse, schema, error text   new
                     retention            RetentionPolicy, Candidate, select                         new
                     detached             work on a thread that is never joined                      moved from ocx_telemetry
                     fs/locked_file       lock an existing file, never create it                     new function
                     fs/touch             set a file time to "now" of its file system                new
ocx_config           cache, retention     read_only, RetentionConfig                                 changed, new
                     refresh, update, managed    the shared duration parser                          changed
ocx_oci              blob_lookup          use time, read-only cache, read error is a miss             changed
                     blob_lookup/prune    list, select, lock, remove, report                         new
ocx_package_manager  tasks/pull           read error is a miss; "something was installed"            changed
ocx_cli              cache prune          command, report, slugs, prune after an install             new
```

```mermaid
sequenceDiagram
  accTitle: Install followed by a prune of the cache
  accDescr: After an install the command asks for the lock on a separate thread, lists the cache, selects entries, checks each one again and renames it away before deleting it.
  autonumber
  participant C as ocx command
  participant P as Prune
  participant S as ocx_util select
  participant D as Cache directory
  C->>C: install packages
  alt nothing installed, no limit, read_only or "never"
    C-->>C: exit
  else
    C->>P: prune after install, 10 s
    P->>D: open ocx-cache.json for writing, ask for the lock on its own thread
    alt lock held, or cache not writable
      P-->>C: skip, no message
    else no answer within 5 s
      P-->>C: skip, one warning
    else locked
      P->>D: read last_pruned_at through the locked handle
      P->>D: list blobs/, read size and time
      P->>S: entries, limits, now
      S-->>P: what goes, oldest use first
      loop each entry, until 10 s have passed
        P->>D: open data again, read its time
        alt used since the listing
          P->>P: keep
        else
          P->>D: rename into .tmp, delete
        end
      end
      P->>D: write last_pruned_at in place
      P-->>C: done, or one warning
    end
  end
  C-->>C: exit code of the install
```

### Key Decisions

| # | Decision | Rationale |
|---|----------|-----------|
| 1 | One small parser for durations and sizes in `ocx_util`, no new library | The design planned `bytesize` with a check of C-004 before it. That check already has to read the number and the unit and to know the overflow, which is the whole parser. `bytesize` caps `20 EB` and accepts `.5 GB`. No library accepts the duration forms of C-001. No effect on users. |
| 2 | `[cache]` is read into a private flat struct and then converted. `CacheConfig` holds `retention: RetentionConfig` | The owner asked for a shared flattened struct. `serde(flatten)` would hide typing mistakes under `[cache]` from `ocx config test`. With a flat struct for reading, users see the same keys, the schema shows them in `[cache]`, and unknown keys are still reported. |
| 3 | A limit with a wrong value is kept as "rejected" with its value and file, as `[update]` does | The config file still loads (C-032). A pull warns, `ocx cache prune` exits 78, other commands say nothing. |
| 4 | The refresh sets the time with the "now" of the kernel call, not with a time value | A second user with write permission may set "now", but not a chosen time. And on a network drive the server's clock counts (C-021). |
| 5 | `ocx exec` and `ocx package exec` prune after their install and before they start the tool. A deferred tool that installs itself on first use does not prune | C-023 says both "a command that installed" and "starting an installed tool never prunes". A deferred start is a start for the user. The next install prunes. |
| 6 | The check "older than one day" before a refresh uses the clock of this machine: refresh when the distance to the file time is more than one day, in either direction | No extra write per hit. With a wrong clock a use can go unrecorded while the entry's age is within a day of the clock error, so the recorded use is late by at most the clock error plus one day. The guide says to keep the clocks of machines that share a cache in step. The prune itself never uses this clock. |
| 7 | "Now" for a prune is the time of a new file in `blobs/.tmp/` | Works on every file system. `--dry-run` uses the clock of this machine when it cannot write there, or when `read_only` is set, and says so on stderr. |
| 8 | A layer that unpacks to more than its cap still removes the entry, as today | Its bytes were never compared with the digest. The amendment does not list the case, so nothing changes. |
| 9 | Sizes in the plain output use units of 1000 (`1.9 GB`) | The design's sample output does, and so does `max_size = "20 GB"`. |
| 10 | The network drive tests are a runner of their own with a job in `deep-repo.yml` | `verify-deep.yml` comes from a template with pinned jobs. The acceptance suite runs without rights to mount. |

## Component Contracts

The full text is in the design and the amendment under the same ID. Here is what a test must show.

**Value formats**

- **C-001**, **C-002** Durations: every row of the 77 inputs of the research file and of the design's two tables.
- **C-003**, **C-004** Sizes: every row of the 29 inputs and of the design's tables, `.5 GB`, `1 2 GB` and `20 EB` refused.
- **C-005** `always`, `never` in any letter case, or a duration. `0` and `0s` are `always`.
- **C-006** Integers in TOML as in the design's table. `max_age` and `max_size` refuse zero, as integer, text and flag. A float, a boolean, a table and a negative integer are refused.
- **C-007** `[update] interval`, `OCX_UPDATE_CHECK_INTERVAL`, `[managed] interval`, `ocx config update --pause` and `ocx index sign --expires-in` take the same forms, and keep their own limits and exit codes. Every value accepted today keeps its meaning, except a product above 64 bits.
- **C-008** The error quotes the value, shows one valid example, and names the page with its anchor.
- **C-009** One schema definition each for `Duration`, `Size`, `PruneInterval`. Every key of that type refers to it.

**Lookup**

- **C-012** Wrong bytes and a file that is too short: the entry is removed. A read error, also in the middle of a layer, and a stale handle: the entry stays. A link or a file that is too long: the entry stays. Each is one warning, and the pull goes on. `[blobs] dirs` does not change.
- **C-021** A hit refreshes the time when it is older than a day. A refresh that fails is silent. A user who does not own the file but may write it can refresh it. `[blobs] dirs` is never touched.
- **C-030** A cache that cannot be written: a hit is silent, a miss is one warning with "new blobs are not kept" and the reason, exit 0.
- **C-035** `read_only = true`: no file and no time below the directory changes. A miss is silent, a damaged entry warns and stays. A missing `<dir>/blobs` is one warning that names it. It also counts for a directory from `--cache-dir` or `OCX_CACHE_DIR`. A project file with the key exits 78.

**Prune**

- **C-020** Only `blobs/<registry>/<algorithm>/<2 hex>/<30 hex>/` with a registry name OCX could have written, and no link on the way. Everything else is neither counted nor deleted.
- **C-022** First what is too old, then the oldest until the size fits, equal times by path. The time is read again from the open file directly before the removal.
- **C-023** After an install: at most 10 s, never another exit code, at most one warning.
- **C-024** The lock is on `ocx-cache.json`, opened for writing, never created, never renamed. No answer within 5 s: the prune after an install skips with one warning, the command waits and exits 75 after 60 s. A request that hangs does not keep the process alive.
- **C-025** Flags override the config. Without a limit only abandoned files go, and stderr says so. `--dry-run` deletes nothing and takes no lock.
- **C-026** The JSON report with `remaining_count` and `remaining_bytes`, the table, and the line on stderr.
- **C-027** The eight situations in their order: 64, 78, 81, 78, 0, 78, 77 or 74, 75. An entry that cannot be removed: 77 or 74 after the report.
- **C-028** An entry that goes while another job needs it costs a download. Only `--offline` fails.
- **C-029** One rename moves an entry away. A killed prune leaves files only below `.tmp/`.
- **C-031** Files below `blobs/.tmp/` with a name OCX makes go after one day. Others stay.
- **C-032** An invalid limit: one warning on a pull with file, key and value. `ocx cache prune` exits 78. `ocx about` prints nothing.
- **C-033** The nine slugs `cache_not_configured`, `cache_limit_invalid`, `cache_dir_refused` (78), `cache_prune_locked` (75), `cache_entry_denied`, `cache_lock_denied` (77), `cache_entry_io`, `cache_lock_io` (74), `cache_read_only` (81).
- **C-034** A cache that is equal to, inside or around the home or a `[blobs] dirs` entry, or that has no regular file `ocx-cache.json`, is never pruned.
- **C-036** The smaller limit of two machines wins.
- **C-037** `select` has no file access. The two shared structs know nothing of a cache. The schema of `[cache]` shows the keys directly. A test shows that `ocx clean` is unchanged.

**Documentation**

- **C-080** `reference/value-formats.md` with `#duration`, `#size`, `#prune-interval`. Every config key, flag and variable of these types links to its anchor.
- **C-081** The guide gets `#limits`, `#read-only-cache` and `#network-drives`. It promises only what a test showed.

**Internal interfaces, fixed by the contract wave**

```rust
// ocx_util::value_format; the schema names are Duration, Size, PruneInterval
pub struct DurationValue(std::time::Duration);
pub struct SizeValue(u64);
pub enum PruneInterval { Always, Never, Every(DurationValue) }
// From<Duration> / From<u64> and get() work from the contract wave on, so nobody waits for the parser
// FromStr, Deserialize (text or integer) and JsonSchema for each: VAL
pub struct ValueFormatError { /* value, format */ }     // Display: C-008

// ocx_util::retention
pub struct RetentionPolicy { pub max_age: Option<Duration>, pub max_size: Option<u64> }
pub struct Candidate<Key> { pub key: Key, pub size: u64, pub last_used: SystemTime }
pub fn select<Key: Ord>(candidates: Vec<Candidate<Key>>, policy: &RetentionPolicy, now: SystemTime) -> Vec<Candidate<Key>>;

// ocx_util
pub mod detached { pub async fn run_within(..) -> Result<Output, DetachedError>; }    // moved
impl LockedFile { pub fn try_existing_exclusive_blocking(path: &Path) -> Result<Option<Self>, FileError>; }
pub fn fs::touch_now(file: &std::fs::File) -> std::io::Result<()>;

// ocx_config
pub struct RetentionConfig { pub max_age, pub max_size, pub prune_interval }          // each Option<Setting<_>>
pub struct CacheConfig { pub dir, pub read_only: Option<bool>, pub retention: RetentionConfig }

// ocx_oci::blob_lookup
pub struct CacheLocation { pub dir, pub home, pub blob_dirs, pub read_only: bool }
pub mod prune {
    pub enum Mode { DryRun, Remove }
    pub async fn prune(location: &CacheLocation, policy: &RetentionPolicy, mode: Mode) -> Result<PruneOutcome, PruneError>;
    pub async fn prune_after_install(location: &CacheLocation, policy: &RetentionPolicy, interval: PruneInterval) -> Option<PruneWarning>;
    pub struct PruneOutcome { pub removals: Vec<Removal>, pub remaining_count: u64, pub remaining_bytes: u64, pub local_clock: bool }
    pub struct Removal { pub kind: RemovalKind, pub result: RemovalResult, pub path: PathBuf, pub size: u64, pub last_used: SystemTime }
}

// ocx_cli, options/retention.rs
#[derive(clap::Args)] pub struct RetentionArgs { max_age: Option<DurationValue>, max_size: Option<SizeValue> }
```

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-02 | A job restores a cache, pulls, runs `ocx cache prune --max-size 2GB`, saves the directory | At most 2 GB remain, what was unused longest is gone | No directory yet: exit 0, empty report |
| S-04 | Ten pulls into empty homes while another process prunes in a loop with `--max-size 1B` | Every pull exits 0, every blob that is left matches its digest | A pull with `--offline` and a missing blob fails as today |
| S-13 | `[cache] dir = "~"` and `~/blobs` exists, `ocx cache prune --max-size 1B` | Nothing is deleted | Exit 78, slug `cache_dir_refused` |

## Interface changes

::::interface-change[Limits and read_only in the section cache]{#ic-cache-keys surface=config kind=added compat=compatible}
| Key | Type | Default | Merge |
|---|---|---|---|
| `cache.max_age` | duration since the last use | none, no limit | higher file wins |
| `cache.max_size` | size | none, no limit | higher file wins |
| `cache.prune_interval` | `"always"`, `"never"` or a duration | `"1 day"` | higher file wins |
| `cache.read_only` | boolean | `false` | higher file wins |

:::example[A runner that keeps its cache small]{#ex-cache-keys mode=pseudo side=after shape=config}
```toml
[cache]
dir            = "/var/cache/ocx"
max_age        = "30 days"
max_size       = "20 GB"
prune_interval = "1 day"
```
:::

:::example[A machine that only reads]{#ex-cache-read-only mode=pseudo side=after shape=config}
```toml
[cache]
dir       = "/mnt/ocx-cache"
read_only = true
```
:::
::::

::::interface-change[Command ocx cache prune]{#ic-cache-prune surface=cli kind=added compat=compatible}
| Flag | Meaning |
|---|---|
| `--max-age DURATION` | instead of `cache.max_age` for this run |
| `--max-size SIZE` | instead of `cache.max_size` for this run |
| `--dry-run` | list only, no lock |

:::example[List what would go]{#ex-prune-dry mode=pseudo side=after shape=cli}
```console
$ ocx cache prune --dry-run --max-size 2GB
Type  Status        Size    Last Used             Path
blob  would_delete  412 MB  2026-11-02T08:14:00Z  /var/cache/ocx/blobs/ghcr.io/sha256/ab/<hex>
1.9 GB in 310 entries would remain
```
:::

:::example[Report for programs]{#ex-prune-json mode=pseudo side=after shape=json}
```json
{
  "schema_version": 1,
  "items": [
    {
      "kind": "blob",
      "status": "deleted",
      "path": "/var/cache/ocx/blobs/ghcr.io/sha256/ab/<hex>",
      "size_bytes": 412000000,
      "last_used_at": "2026-11-02T08:14:00Z"
    }
  ],
  "remaining_count": 310,
  "remaining_bytes": 1900000000
}
```
:::

:::example[A cache that is only read]{#ex-prune-read-only mode=pseudo side=after shape=cli}
```console
$ ocx cache prune
error: /mnt/ocx-cache is not pruned, [cache] read_only is set
$ echo $?
81
```
:::
::::

::::interface-change[Durations in every setting]{#ic-durations surface=cli kind=changed compat=compatible}
| Setting | Before | After |
|---|---|---|
| `[update] interval`, `OCX_UPDATE_CHECK_INTERVAL`, `[managed] interval`, `--pause`, `--expires-in` | `90`, `30s`, `15m`, `12h`, `7d` | the same, and `7 days`, `1d 12h`, `2.5 hrs` |
| A value whose product does not fit in 64 bits | capped | refused |

:::example[Pause updates, before]{#ex-duration-before mode=pseudo side=before shape=cli}
```console
$ ocx config update --pause "2 days"
error: invalid value '2 days' for '--pause <DURATION>'
```
:::

:::example[Pause updates, after]{#ex-duration-after mode=pseudo side=after shape=cli}
```console
$ ocx config update --pause "2 days"
$ echo $?
0
```
:::
::::

::::interface-change[Warning for a cache that cannot be written]{#ic-cache-warning surface=cli kind=changed compat=compatible}
:::example[Before]{#ex-warning-before mode=pseudo side=before shape=cli}
```console
$ ocx package pull <package>
warning: blob cache '/mnt/ocx-cache' cannot be used: permission denied
```
:::

:::example[After]{#ex-warning-after mode=pseudo side=after shape=cli}
```console
$ ocx package pull <package>
warning: new blobs are not kept in the cache '/mnt/ocx-cache': permission denied
```
:::
::::

:::evidence[Limits remove by last use, in a fixed order]{#ev-limits level=black-box source=ran result=pass covers=ic-cache-keys at=c417ffdc2}
Test: test_the_size_limit_removes_the_longest_unused
Cmd: `cd test && uv run pytest tests/test_cache_prune.py::test_the_size_limit_removes_the_longest_unused`
:::

:::evidence[A read-only cache stays byte for byte as it was]{#ev-read-only level=black-box source=ran result=pass covers=ic-cache-keys at=c417ffdc2}
Test: test_every_command_on_a_cache_it_can_only_read
Cmd: `cd test && uv run pytest tests/test_cache_read_only.py::test_every_command_on_a_cache_it_can_only_read`
:::

:::evidence[Exit codes in their order]{#ev-prune level=black-box source=ran result=pass covers=ic-cache-prune at=c417ffdc2}
Test: test_the_first_refusal_in_order_wins
Cmd: `cd test && uv run pytest tests/test_cache_prune.py::test_the_first_refusal_in_order_wins`
:::

:::evidence[The same spelling in five settings]{#ev-durations level=black-box source=ran result=pass covers=ic-durations at=c417ffdc2}
Test: test_refused_duration_flag_quotes_the_value_and_names_the_page
Cmd: `cd test && uv run pytest tests/test_value_formats.py::test_refused_duration_flag_quotes_the_value_and_names_the_page`
:::

:::evidence[The warning names the real reason]{#ev-warning level=black-box source=ran result=pass covers=ic-cache-warning at=c417ffdc2}
Test: test_a_cache_that_cannot_be_written_warns_once
Cmd: `cd test && uv run pytest tests/test_blob_cache.py::test_a_cache_that_cannot_be_written_warns_once`
:::

:::not-verified{#nv-1}
- Nothing is built. Every test above is planned.
- Windows and macOS run in CI only. This host is Linux.
- That a hosted runner can mount NFS and SMB is not tried yet (NET.3).
- Network drives on Windows and macOS clients are not tested at all.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| VAL | C-001, C-002, C-003, C-004, C-005, C-006, C-007, C-008, C-009, C-032, C-035, C-037 | `crates/ocx_util/src/value_format.rs`, `crates/ocx_util/src/value_format/duration.rs`, `crates/ocx_util/src/value_format/size.rs`, `crates/ocx_config/src/cache.rs`, `crates/ocx_config/src/retention.rs`, `crates/ocx_config/src/refresh.rs`, `crates/ocx_config/src/update.rs`, `crates/ocx_config/src/managed.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/tests.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/command/index_sign.rs`, `crates/ocx_package_manager/src/tasks/update_check.rs`, `crates/ocx_package_manager/src/managed_config/preview.rs`, `crates/ocx_setup/src/lib.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `test/tests/test_value_formats.py`, `test/tests/test_env_received_policy.py` | 1 | — | | merged |
| LKP | C-012, C-021, C-030, C-035 | `crates/ocx_util/src/fs/touch.rs`, `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/blob_lookup/stream.rs`, `crates/ocx_oci/src/blob_lookup/writer.rs`, `crates/ocx_oci/src/blob_lookup/transport.rs`, `crates/ocx_oci/src/client.rs`, `crates/ocx_index/src/chained_index.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `test/tests/test_blob_cache.py` | 1 | — | | merged |
| PRN | C-020, C-021, C-022, C-023, C-024, C-029, C-031, C-034, C-037; S-13 | `crates/ocx_util/src/retention.rs`, `crates/ocx_util/src/detached.rs`, `crates/ocx_util/src/fs/locked_file.rs`, `crates/ocx_util/src/fs/file_lock.rs`, `crates/ocx_oci/src/blob_lookup/prune.rs`, `crates/ocx_oci/src/blob_lookup/prune/entries.rs`, `crates/ocx_oci/src/blob_lookup/prune/mark.rs` | 1 | — | hard | merged |
| DOC | C-036, C-080, C-081 | `website/src/content/docs/reference/value-formats.md`, `website/src/content/docs/guides/update-ocx.mdx`, `website/src/content/docs/explanation/managed-configuration.md`, `website/src/content/docs/explanation/signing.mdx`, `website/src/content/docs/guides/cache-on-ci-runners.mdx`, `website/src/content/docs/guides/clean-up.mdx`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `agentic/rules/arch-principles.md`, `agentic/rules/product-context.md`, `agentic/rules/subsystem-cli.md`, `agentic/rules/subsystem-cli-commands.md`, `agentic/rules/subsystem-oci.md`, `agentic/rules/subsystem-file-structure.md`, `agentic/rules/subsystem-tests.md` | 1 | — | | merged |
| CMD | C-023, C-025, C-026, C-027, C-032, C-033, C-034, C-037, C-080; S-02, S-13 | `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/app/boundary.rs`, `crates/ocx_cli/src/command/cache.rs`, `crates/ocx_cli/src/command/cache_prune.rs`, `crates/ocx_cli/src/command/leaf.rs`, `crates/ocx_cli/src/command/contract.rs`, `crates/ocx_cli/src/command/stability.rs`, `crates/ocx_cli/src/command/exec.rs`, `crates/ocx_cli/src/command/toolchain_exec.rs`, `crates/ocx_cli/src/options.rs`, `crates/ocx_cli/src/options/retention.rs`, `crates/ocx_cli/src/api.rs`, `crates/ocx_cli/src/api/data.rs`, `crates/ocx_cli/src/api/data/cache_prune.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/cache_limits.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/blob_settings.rs`, `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_cli/src/app/telemetry.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_console/src/human.rs`, `crates/ocx_oci/src/blob_lookup/prune.rs`, `crates/ocx_package_manager/src/lib.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/vocabulary.toml`, `website/src/content/docs/stability.md`, `test/tests/test_cache_prune.py` | 2 | VAL, LKP, PRN | | merged |
| ACC | C-022, C-023, C-024, C-028, C-029, C-030, C-031, C-035, C-036, C-037; S-02, S-04 | `test/tests/test_cache_processes.py`, `test/tests/test_cache_read_only.py`, `test/src/cache_fixtures.py`, `test/tests/test_clean.py` | 3 | CMD | | merged |
| NET | C-012, C-021, C-022, C-024, C-028, C-036, C-081 | `test/manual/network-drive/README.md`, `test/manual/network-drive/run.py`, `test/manual/network-drive/drives.py`, `test/manual/network-drive/cases.py`, `test/manual/network-drive/vm.sh`, `test/manual/network-drive/ruff.toml`, `test/manual/README.md`, `taskfiles/network-drive.taskfile.yml`, `taskfile.yml`, `.github/workflows/deep-repo.yml`, `agentic/rules/subsystem-ci.md`, `website/src/content/docs/guides/cache-on-ci-runners.mdx` | 3 | CMD, DOC | | merged |

```mermaid
graph TD
    accTitle: Contract wave, seven pipelines in three waves, integration
    accDescr: After the contract wave VAL, LKP, PRN and DOC run in parallel. CMD starts when VAL, LKP and PRN are complete. ACC and NET start when CMD is complete, NET also needs DOC. Integration follows ACC and NET.
    CW[Contract wave: names, signatures]
    subgraph W1["Wave 1, parallel"]
        VAL[VAL value formats and config]
        LKP[LKP lookup and read-only cache]
        PRN[PRN selection, lock, removal]
        DOC[DOC pages and rules]
    end
    subgraph W2["Wave 2"]
        CMD[CMD command, report, hook]
    end
    subgraph W3["Wave 3, parallel"]
        ACC[ACC several processes, read-only]
        NET[NET network drives]
    end
    INT[Integration: generated files, gate, review]
    CW --> VAL & LKP & PRN & DOC
    VAL & LKP & PRN --> CMD
    CMD --> ACC & NET
    DOC --> NET
    ACC & NET --> INT
```

**Critical path:** PRN → CMD → NET

**Shippable after wave:** 2 — limits, command and read-only cache work and are tested on one machine; the guide then keeps "not tested" for network drives.

**Parallelization justification:** CMD is alone in wave 2 because the command, its report, its error names and the hook change the same registration files.

## Implementation Steps

Each step writes its tests first and sees them fail. It then runs only the tests it touched. Commits on
these branches use `--no-verify`; the integration gate checks everything.

### Contract wave

- [ ] **Step CW.1:** Fix names and signatures in `ocx_util` and `ocx_config`
  - Files: `crates/ocx_util/src/lib.rs`, `crates/ocx_util/src/value_format.rs`, `crates/ocx_util/src/value_format/duration.rs`, `crates/ocx_util/src/value_format/size.rs`, `crates/ocx_util/src/retention.rs`, `crates/ocx_util/src/detached.rs`, `crates/ocx_util/src/fs.rs`, `crates/ocx_util/src/fs/touch.rs`, `crates/ocx_util/src/fs/locked_file.rs`, `crates/ocx_util/Cargo.toml`, `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/cache.rs`, `crates/ocx_config/src/retention.rs`, `crates/ocx_telemetry/src/detached.rs`, `crates/ocx_telemetry/src/lib.rs`, `crates/ocx_telemetry/src/client.rs`, `crates/ocx_telemetry/src/export.rs`, `crates/ocx_telemetry/src/identity.rs`, `crates/ocx_telemetry/src/failure.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`
  - Covers: C-009, C-021, C-024, C-035, C-037
  - Details: Bodies are `unimplemented!()`, except: `detached` moves with its tests and behaves as
    before, telemetry maps its error; the value types convert from and to plain numbers; `read_only`
    parses and merges. The three limit keys exist as fields and parse after VAL. `CacheConfig` is read
    through a private flat struct with `#[serde(from = …)]`, no `serde(flatten)`. `DetachedError` gets
    its row in `workspace_structure.rs`: callers map it, it never reaches an exit code.
    Test variables, refused by a normal build:
    `__OCX_TESTING_CACHE_LOCK` = `hang` (the request never returns) or `unsupported` (the file system has
    no locks); `__OCX_TESTING_CACHE_PRUNE_PAUSE` = a path, the prune appends one line to `<path>.reached`
    after the listing and after the first removal, and each time waits until `<path>.go-listed` or
    `<path>.go-removed` exists; `__OCX_TESTING_CACHE_CLOCK_OFFSET` = seconds added to the clock of this
    machine, in the one function through which the cache reads it.
  - Commit subject: `feat(config): [cache] accepts read_only`
- [ ] **Step CW.2:** Fix the signatures of lookup and prune, and pass `read_only` to them
  - Files: `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/blob_lookup/prune.rs`, `crates/ocx_oci/src/blob_lookup/prune/entries.rs`, `crates/ocx_oci/src/blob_lookup/prune/mark.rs`, `crates/ocx_oci/src/blob_lookup/writer.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/blob_settings.rs`
  - Covers: C-034, C-035
  - Details: `CacheLocation` gets `read_only`, resolved from the config also when the directory comes
    from the flag or the variable. The check for overlapping directories in `writer.rs` becomes a
    function that `prune` can call with a `CacheLocation`; it returns the reason. No behaviour changes.
  - Commit subject: `refactor(oci): the cache location says whether the cache is only read`

Check: `cargo check --workspace --all-targets`. Golden tests in `ocx_schema` and `ocx_sdkgen` are red
until integration.

### Pipeline steps

#### VAL: value formats and config

- [ ] **Step VAL.1:** Write the parsers for durations, sizes and the prune interval
  - Files: `crates/ocx_util/src/value_format.rs`, `crates/ocx_util/src/value_format/duration.rs`, `crates/ocx_util/src/value_format/size.rs`
  - Covers: C-001, C-002, C-003, C-004, C-005, C-006, C-008, C-009
  - Details: Integer arithmetic only, in 128 bits; no floating point. One scanner for `digits [ "." digits ]`
    serves both. The tables of the research file and of the design are the tests, row by row, with the
    count of rows asserted. The schema text describes the forms and links to the page, and names no
    plan ID.
  - Commit subject: `feat(util): durations such as "1d 12h" and sizes such as "20 GB"`
- [ ] **Step VAL.2:** Read the limits from config, and keep a wrong value as "rejected"
  - Files: `crates/ocx_config/src/cache.rs`, `crates/ocx_config/src/retention.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/update.rs`, `crates/ocx_package_manager/src/managed_config/preview.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `test/tests/test_env_received_policy.py`
  - Covers: C-006, C-009, C-032, C-035, C-037
  - Details: Reuse `Setting` and `Rejected` of `update.rs`. The origin is recorded for a managed payload
    too, which `[update]` does not do today. Guard test, seen failing once with
    `serde(flatten)`: `ocx config test` still reports an unknown key under `[cache]`. Red first: `max_age = 0`, `= true` and `= "3 dayz"` keep the file loading and name file,
    key and value; the schema shows the four keys directly in `[cache]` and refers to the three
    definitions; a project file with each key exits 78.
  - Commit subject: `feat(config): a wrong cache limit is named with its file, key and value`
- [ ] **Step VAL.3:** Use the one parser in every duration setting
  - Files: `crates/ocx_config/src/refresh.rs`, `crates/ocx_config/src/update.rs`, `crates/ocx_config/src/managed.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/tests.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/command/index_sign.rs`, `crates/ocx_package_manager/src/tasks/update_check.rs`, `crates/ocx_setup/src/lib.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`, `test/tests/test_value_formats.py`
  - Covers: C-007, C-008
  - Details: `parse_interval` and `IntervalError` go. A table test first records what today's parser
    returns for its accepted values, then the new parser must return the same. `--expires-in` still
    needs a unit. `workspace_structure.rs` names `IntervalError` today and gets the row of
    `ValueFormatError` instead. Help texts, the variable's published pattern and its doc name the new forms.
  - Commit subject: `feat(cli): every duration setting takes forms such as "7 days" and "1d 12h"`

#### LKP: lookup and read-only cache

- [ ] **Step LKP.1:** A read error is a miss and keeps the entry
  - Files: `crates/ocx_oci/src/client.rs`, `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/blob_lookup/stream.rs`, `crates/ocx_oci/src/blob_lookup/transport.rs`, `crates/ocx_index/src/chained_index.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`
  - Covers: C-012
  - Details: Regression tests first, seen failing on today's code: a reader that fails in the middle of a
    layer, one that fails after the last archive member, and one for a manifest. The layer pipeline keeps
    the first error of its source in a shared slot and checks it before the digest. Only a local source
    fills the slot; a download keeps its errors. `extract_layer_from_stream` returns
    `Result<LocalExtraction, ClientError>` with `LocalExtraction::{Extracted, SourceUnreadable(io::Error)}`:
    no new `ClientError` variant and no new slug, since the pull goes on. `pull.rs` warns and takes the
    next source without `reject`. A bad digest and a file that is too short still remove the entry. The error for a blob
    directory stays as it is.
  - Commit subject: `fix(oci): a read error on a cached blob no longer deletes the good entry`
- [ ] **Step LKP.2:** Record the last use
  - Files: `crates/ocx_util/src/fs/touch.rs`, `crates/ocx_oci/src/blob_lookup/stream.rs`, `crates/ocx_oci/src/blob_lookup/writer.rs`, `crates/ocx_oci/src/blob_lookup.rs`
  - Covers: C-021
  - Details: `touch_now` sets both times with the "now" of the kernel on Unix (key decision 4) and with
    the system time on Windows. The order at a hit is: open, refresh, read the identity. Red first: a
    hit on a two days old entry refreshes it, on an hour old one it does not; a bad entry that was
    refreshed is still removed; a file time in the future; a clock 30 days behind refreshes a fresh entry; a blob directory
    keeps its times.
  - Commit subject: `feat(oci): the cache records when a blob was last used`
- [ ] **Step LKP.3:** Say why nothing is kept, and leave a read-only cache alone
  - Files: `crates/ocx_oci/src/blob_lookup/writer.rs`, `crates/ocx_oci/src/blob_lookup/stream.rs`, `crates/ocx_oci/src/blob_lookup.rs`, `test/tests/test_blob_cache.py`
  - Covers: C-030, C-035
  - Details: With `read_only`: no writer, no mark, no refresh, no removal, and one warning when
    `<dir>/blobs` is missing. Without it, a cache that cannot be written still opens for reading. Red
    first: the warning text with its reason and the count of one; a hit in an unwritable cache prints
    nothing; a snapshot of names, bytes and times before and after with `read_only = true`.
  - Commit subject: `feat(oci): [cache] read_only uses a cache without writing to it`

#### PRN: selection, lock and removal

- [ ] **Step PRN.1:** Select what goes
  - Files: `crates/ocx_util/src/retention.rs`
  - Covers: C-021, C-022, C-037
  - Details: Pure function. Up to one day in the future counts as now, later counts as oldest. Sums
    saturate. Red first: age, then size, then path; no limit selects nothing; input order has no effect.
  - Commit subject: `feat(util): choose what a store keeps by age and size`
- [ ] **Step PRN.2:** Lock the mark file without creating it, on a thread that may hang
  - Files: `crates/ocx_util/src/fs/locked_file.rs`, `crates/ocx_util/src/fs/file_lock.rs`, `crates/ocx_util/src/detached.rs`, `crates/ocx_oci/src/blob_lookup/prune/mark.rs`
  - Covers: C-024
  - Details: Opens for reading and writing, never creates, refuses a link. Outcomes: locked, held, no
    locks on this file system, denied, other error, no answer. A read that fails because of the lock of
    another process counts as held. The document is read and written through the locked handle: write
    from the start, cut to length, sync. An empty or damaged document counts as never pruned. Unknown
    fields survive. Red first: a held lock in a second process, an absent file stays absent, the inode
    stays the same, the hanging request does not stop the process from ending.
  - Commit subject: `feat(oci): one prune at a time, by a lock on ocx-cache.json`
- [ ] **Step PRN.3:** List and remove entries
  - Files: `crates/ocx_oci/src/blob_lookup/prune.rs`, `crates/ocx_oci/src/blob_lookup/prune/entries.rs`
  - Covers: C-020, C-022, C-029, C-031, C-034, S-13
  - Details: The walk follows no link and takes only names OCX writes. "Now" is the time of a new file in
    `.tmp`. Directly before a removal the file is opened again and its time compared with the listed one.
    One rename into `.tmp` with a name of its own form, then `remove_tree`. Abandoned files: both name
    forms, older than one day. `DryRun` removes nothing. With `read_only` it creates no file either and takes the clock of this
    machine. Red first: a snapshot of names and times around a dry run with `read_only`, a tree with every kind of stranger beside entries, each refused directory, an entry used after
    the listing, a removal that is denied and the next one that still runs.
  - Commit subject: `feat(oci): remove cache entries by age and size without half entries`
- [ ] **Step PRN.4:** Prune after an install
  - Files: `crates/ocx_oci/src/blob_lookup/prune.rs`, `crates/ocx_oci/src/blob_lookup/prune/entries.rs`, `crates/ocx_oci/src/blob_lookup/prune/mark.rs`
  - Covers: C-023, C-024
  - Details: Due check, 5 s for the lock, 10 s for the work, and the one warning per situation of C-024,
    the overdue one included. A stop after 10 s writes the time; a failure does not. The whole work runs
    outside the async workers. Durations are parameters, so tests use milliseconds.
    When the time of a finished prune cannot be written, `ocx cache prune` still reports what it removed
    and warns.
    Red first: a `last_pruned_at` in the future or not readable counts as never pruned; a file system
    without locks (`unsupported`): the prune after an install skips with one warning, the command runs.
  - Commit subject: `feat(oci): keep the cache within its limits after an install`

#### DOC: pages and rules

- [ ] **Step DOC.1:** Write the page on value formats
  - Files: `website/src/content/docs/reference/value-formats.md`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `website/src/content/docs/guides/update-ocx.mdx`, `website/src/content/docs/explanation/managed-configuration.md`, `website/src/content/docs/explanation/signing.mdx`
  - Covers: C-080
  - Details: Units, joining words, decimals, accepted and refused examples from the design. It says that
    `[managed] interval` keeps `1d` while older releases read the same file. Sidebar rows for this page
    and for the generated page of `ocx cache`.
    The three pages that still give the old grammar `\d+[smhd]?` (or call `1w` invalid) say the new one
    and link to the page.
  - Commit subject: `docs(website): how to write durations and sizes`
- [ ] **Step DOC.2:** Extend the guide for runners
  - Files: `website/src/content/docs/guides/cache-on-ci-runners.mdx`, `website/src/content/docs/guides/clean-up.mdx`
  - Covers: C-036, C-081
  - Details: `#limits`: the keys, the command, that age counts from the last use, that a restore which
    drops file times makes every entry look new, `prune_interval = "never"` for everybody who shares a
    directory with offline jobs, limits on one machine only, clocks in step, prune as the owner and never as root.
    `#read-only-cache`: the key, and `max_size` alone when most machines only read. `#network-drives`:
    keeps "not tested" until NET.4 replaces it. The sentence "Nothing removes old cache entries yet" goes.
  - Commit subject: `docs(website): limit the size of a cache on CI runners`
- [ ] **Step DOC.3:** Update the agent rules
  - Files: `agentic/rules/arch-principles.md`, `agentic/rules/product-context.md`, `agentic/rules/subsystem-cli.md`, `agentic/rules/subsystem-cli-commands.md`, `agentic/rules/subsystem-oci.md`, `agentic/rules/subsystem-file-structure.md`, `agentic/rules/subsystem-tests.md`
  - Covers: C-081
  - Details: The command, the keys, the lock on the mark file as a stable inode, the utility catalog
    (`value_format`, `retention`, `detached`, `touch_now`). Renders are made at integration.
  - Commit subject: `chore: agent rules name the cache limits and ocx cache prune`

#### CMD: command, report and hook

- [ ] **Step CMD.1:** Resolve limits and give the errors their names
  - Files: `crates/ocx_cli/src/options.rs`, `crates/ocx_cli/src/options/retention.rs`, `crates/ocx_cli/src/app/cache_limits.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/blob_settings.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_oci/src/blob_lookup/prune.rs`
  - Covers: C-006, C-027, C-032, C-033, C-037
  - Details: One function turns flags and config into a policy or the invalid limit. The error types
    derive their code and slug where they are declared.
  - Commit subject: `feat(cli): name each reason why a cache is not pruned`
- [ ] **Step CMD.2:** Add `ocx cache prune`
  - Files: `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/cache.rs`, `crates/ocx_cli/src/command/cache_prune.rs`, `crates/ocx_cli/src/command/leaf.rs`, `crates/ocx_cli/src/command/contract.rs`, `crates/ocx_cli/src/command/stability.rs`, `crates/ocx_cli/src/api.rs`, `crates/ocx_cli/src/api/data.rs`, `crates/ocx_cli/src/api/data/cache_prune.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/boundary.rs`, `crates/ocx_cli/src/app/cache_limits.rs`, `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_cli/src/app/telemetry.rs`, `crates/ocx_console/src/human.rs`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/vocabulary.toml`, `website/src/content/docs/stability.md`, `test/tests/test_cache_prune.py`
  - Covers: C-025, C-026, C-027, C-033, C-034, C-080, S-02, S-13
  - Details: Follow `package_prune.rs`: report first, then the error, and no second JSON document. The
    order of C-027 is one test with every pair of neighbours true at the same time. The help of
    `--max-age` says "since last use". Names from the cache are escaped in the table. `config_keys.rs` binds
    `--max-age` and `--max-size` to their keys. One test carries
    the marks `smoke` and `command`. The renderer links every key, flag and variable of the three types
    to its anchor, and a test over the rendered pages finds a missing link.
    The place where every error is printed also prints the `help:` line of a refusal, escaped like the
    error, on stderr below it.
  - Commit subject: `feat(cli): ocx cache prune removes what the limits do not keep`
- [ ] **Step CMD.3:** Prune at the end of a command that installed something
  - Files: `crates/ocx_package_manager/src/lib.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/cache_limits.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/command/exec.rs`, `crates/ocx_cli/src/command/toolchain_exec.rs`, `test/tests/test_cache_prune.py`
  - Covers: C-023, C-032
  - Details: The package manager's clones share one flag, set where a package was really set up and not
    reused. Red first: an install prunes, a second one within the interval does not, an install of
    something present does not, `ocx exec` prunes before the tool starts, `ocx shell` too, a failed prune keeps exit 0, `"never"`, a wrong limit warns once on a pull and never on
    `ocx about`. The hook asks one function whether a command may prune, and the launcher commands may
    not. That function has a unit test, because on Linux the launcher replaces its process and an
    acceptance test would pass without the rule.
  - Commit subject: `feat(cli): an install keeps the cache within its limits`

#### ACC: several processes and read-only caches

- [ ] **Step ACC.1:** Prove several processes on a local disk
  - Files: `test/src/cache_fixtures.py`, `test/tests/test_cache_processes.py`, `test/tests/test_clean.py`
  - Covers: C-022, C-023, C-024, C-028, C-029, C-031, C-036, C-037, S-02, S-04
  - Details: Real processes, released together, each with its own home: ten pulls against a prune loop
    with `--max-size 1B`; two prunes at once, the second exits 75 after 60 s; an install beside a held
    lock is not delayed; a prune killed between listing and removal and in the middle, then the next one
    finishes; a prune while a large layer is read; an entry used between listing and removal; a hanging
    lock request, and `ocx` ends; abandoned files and a running download; two limits, the smaller wins;
    ten simultaneous installs prune once, counted by the lines in
    `<path>.reached`. Each case is first seen failing with its guard taken out, and
    the commit body says which guard. `test_clean.py` shows that `ocx clean` ignores the cache.
    The same entries go when the clock of the pruning process is one year ahead or behind.
    The 60 s case is one test and has its own time limit.
  - Commit subject: `test: pulls and prunes of several processes on one cache`
- [ ] **Step ACC.2:** Prove read-only caches
  - Files: `test/src/cache_fixtures.py`, `test/tests/test_cache_read_only.py`
  - Covers: C-030, C-035
  - Details: Two kinds: a directory without write permission, and a real read-only mount in a container.
    For each a full, a half full and an empty cache, `--offline`, an install with limits, `ocx cache
    prune`, `--dry-run`; all again with `read_only = true`; a path that does not exist; a nested `ocx`
    under `--clean`; one writer and one reader with a prune between. Each checks the exit code, the
    number of warnings and a snapshot of names, bytes and times. Root skips the permission cases and
    says so. Two users on one cache run in the same container with two `--user` ids and a directory both
    may write: the second one refreshes the time of an entry of the first. In CI a missing container
    runtime fails these cases, it does not skip them.
  - Commit subject: `test: a cache that a machine can only read`

#### NET: network drives

- [ ] **Step NET.1:** Build the runner for network drives
  - Files: `test/manual/network-drive/README.md`, `test/manual/network-drive/run.py`, `test/manual/network-drive/drives.py`, `test/manual/network-drive/vm.sh`, `test/manual/README.md`, `taskfiles/network-drive.taskfile.yml`, `taskfile.yml`
  - Covers: C-036
  - Details: One server, two clients with their own mounts, connections and file caches. Drives: NFS 4,
    NFS 3, SMB, and NFS 3 with `nolock`. It runs as root on a throwaway machine and refuses any other
    without `--throwaway-machine`. `vm.sh` starts such a machine in a container without special rights,
    for use on a developer host. Before the first case each drive proves its set-up: a file written by
    client 1 is seen by client 2, and a lock of client 1 is seen by client 2, or not seen with `nolock`.
    `.claude/artifacts/research_network_drive_locks.md` has a set-up that worked, and the traps: two network
    namespaces with their own `rpc.statd`, and on NFS 4 the second client must hold a file open, or the
    first one gets a delegation and locks without asking the server.
  - Commit subject: `test: two clients on one NFS or SMB drive`
- [ ] **Step NET.2:** Write the cases
  - Files: `test/manual/network-drive/cases.py`, `test/manual/network-drive/run.py`
  - Covers: C-012, C-021, C-022, C-024, C-028, C-036
  - Details: The cases of ACC.1 spread over both clients. In addition: client 1 removes an entry while
    client 2 reads it; client 2 uses an entry between listing and removal of client 1; client 1 is
    killed while it holds the lock; the server stops during a pull and comes back, and good entries
    survive; client clocks one year apart, with `libfaketime` installed on the throwaway machine; with `nolock` two prunes at once, no damaged entry and no
    failed pull; two processes on one SMB client publish the same blob while it is read, because SMB deletes
    a file that is replaced while its client has it open: no failed pull and no damaged entry, a miss is
    allowed. On SMB the client's clock sets the time of use, and a new time shows after some seconds, so the
    case of the use between listing and removal waits 5 s there.
    A result table per drive and case is printed and written as JSON. A case that did not
    run is a failure.
  - Commit subject: `test: pulls and prunes of two machines on a network drive`
- [ ] **Step NET.3:** Run them in the deep verification
  - Files: `.github/workflows/deep-repo.yml`, `agentic/rules/subsystem-ci.md`
  - Covers: C-036
  - Details: One job on a hosted Linux runner with the test binary of the job `cross`. No secret, no
    write permission. The table goes into the job summary.
  - Commit subject: `ci: test the cache on network drives before a release`
- [ ] **Step NET.4:** Promise in the guide what passed
  - Files: `website/src/content/docs/guides/cache-on-ci-runners.mdx`
  - Covers: C-081
  - Details: From the result table of NET.2: which drives work, what differs with `nolock`, that a server
    which does not answer can make a pull wait without an end, that Windows and macOS clients are not
    tested.
  - Commit subject: `docs(website): which network drives can hold a shared cache`

### Integration and review

- [x] **Step INT.1:** Regenerate, one commit: goldens in `crates/ocx_schema/tests/golden/` and
  `crates/ocx_sdkgen/tests/golden/`, `surface.json`, `cli.json`, the generated reference pages
  (`task website:reference:generate`), agent rules (`task agentic:check`) with `grimoire.lock`. Raise
  `test/SUITE_FLOOR`, `test/CASE_FLOOR`, the floors in `test/limits/`, and in `scripts/bazel_gate_proofs.py`
  `ACCEPTANCE_MODULE_TARGETS`, the stage floors and the literals of its self-test, by the 4 new test modules, with rows in `test/BUILD.bazel` where a
  module reads more files. The design's section 10 gets a pointer to key decision 1.
- [x] **Step INT.2:** Measure a prune of a 20 GB cache with 5000 entries on a local disk, three runs.
  Longer than 10 s: the prune after an install may never reach the limit. That goes to the owner as a
  question with the numbers.
  Result, 2026-12-29, debug build, local disk, three runs: 5000 entries of 4 MB, a prune to 10 GB removed
  2501 entries in 0.74 to 0.80 s, a second one the other 2499 in 0.59 to 0.63 s, a dry run took 0.2 s. No
  question for the owner. The blocks were allocated and not written, and the directory was still in the
  file cache, so a cold disk is slower.
- [ ] **Step INT.3:** Integration gate, concurrent with the review, as separate calls:
  `task verify:scoped --force`; `task contract:lint`; `task claude:tests`; `task website:build` with
  `task website:check`; the five parts of the pull request job `lint`; `task satellite:verify` after a
  fetch; the network drive runner.
- [ ] `/hex-review` over the landed range.
- [ ] Windows and macOS: smoke tests in the pull request, the full suites in the deep run.

## Follow-ups

Not part of this plan.

| Where | What |
|---|---|
| [ocx-sh/ocx#50](https://github.com/ocx-sh/ocx/issues/50) | Limits for the OCX home with `RetentionConfig`, `RetentionArgs` and `select`. Needs a record of last use in the home |
| `ocx-sdk-python`, `setup-ocx` | The new command and keys, after 0.7.0 |

## Dependencies

No new library (key decision 1).

| Depends on | Status |
|---|---|
| A throwaway Linux machine with NFS and SMB for NET | A virtual machine in a container on this host; hosted runners in CI, not tried yet |
| Windows and macOS runners | CI only |

## Rollback Plan

1. For one machine: remove `max_age` and `max_size`, or set `prune_interval = "never"`.
2. For the release: revert the merges of NET, ACC and CMD. VAL, LKP and PRN work without them, but the
   three limit keys must then leave the schema, because they would do nothing.

## Risks

| Risk | Mitigation |
|------|------------|
| A prune deletes something that is not a cache entry | C-020 and C-034 are allow lists. PRN.3 tests a tree full of strangers. Security review of `ocx_oci` and `ocx_config` |
| A hosted runner cannot mount NFS or SMB | NET.1 works in a virtual machine too. Then the job uses that, or the test stays manual and the guide says when it last ran |
| The refresh of the file time hides a damaged entry from its removal | LKP.2 reads the identity after the refresh, with a test |
| The prune before `ocx exec` starts its tool delays it by up to 15 s | Only after a real install, once per interval, and only with a limit set. The guide says so |
| Tests with real processes are flaky | They wait for files and states, never for a time, except the 60 s case |
| New interface files are missed | INT.1 list, `task contract:lint`, golden tests |

## Checklist

### Before Starting

- [x] ADR and amendment accepted
- [x] Branch `hex/adr-runner-cache-and-package-data` holds no unrelated work

### Before PR

- [ ] Integration gate green
- [x] INT.2 measured
- [ ] Every ID above has a green test, or stands under "not verified" with a reason

### Before Merge

- [ ] Code review approved
- [ ] Release gate, `/hex-finalize`
- [ ] Deep run green on Windows, macOS and the network drives
