# System Design: Runner Cache, Read-Only Packages and Data Directory

## Metadata

**Status:** Accepted
**Author:** architect worker
**Date:** 2026-12-23
**Beads Issue:** N/A
**Related PRD:** N/A
**Related ADRs:** [adr_runner_cache_and_package_data.md](./adr_runner_cache_and_package_data.md)
(the decisions, options and trade-offs)

**Tech Strategy Alignment:**

- [x] Rust 2024, no new language or service
- [x] Deviations are named in the decision record, section "Deviations from the constitution"
- Not applicable: database, infrastructure tier, OpenTelemetry (a local command line tool)

**Reading rules.** Output marked *proposed* does not exist yet. Output marked *measured* was run by
the owner's session on Linux. "Unverified" means nobody ran it. Every `C-` and `S-` item can be
tested without reading code. A number that is missing here was removed (C-067, C-070) or is in
section 14.

## Executive Summary

```text
A  cache       ocx keeps downloads in one directory and keeps that directory small
C  read-only   tools no longer change an installed package by accident
D  python      packages bring their compiled files, so read-only does not make them slow
B  data dir    a place for tools to write; comes when a package needs it
```

A, C and D are complete without B. Everything about B is in section 14 and is not built in 0.7.0. The letters are those of the decision record.

OCX checks every blob in the cache by its digest. It does not check the unpacked files of a home
again. So jobs of different trust may share the first and never the second (section 7.1). A command
that checks them on request comes later: [ocx-sh/ocx#885](https://github.com/ocx-sh/ocx/issues/885).

---

## 1. Context (C4 Level 1)

```mermaid
flowchart LR
  accTitle: System context
  accDescr: Jobs and developers start tools through OCX, which reads a registry and a cache that several machines may share.
  U["Developer or CI job"]:::human
  P["Package publisher"]:::human
  O["OCX<br/>[command line tool]"]
  R["Registry<br/>[external: OCI]"]
  C["Cache directory<br/>[file system]"]
  T["Started tool<br/>[process]"]
  U -->|"runs pull, exec, clean"| O
  P -->|"pushes packages"| R
  O -->|"downloads blobs"| R
  O -->|"reads, writes, prunes"| C
  O -->|"starts"| T
```

The cache directory belongs to one job, one host, or several hosts. The registry stays the source of
truth for every blob.

---

## 2. Containers (C4 Level 2)

```mermaid
flowchart TB
  accTitle: Directories and who writes them
  accDescr: Only OCX writes the store and the cache, and a tool cannot write into its own package.
  subgraph HOME ["OCX_HOME"]
    L["layers<br/>[files read-only]"]
    K["packages<br/>[content read-only]"]
  end
  subgraph CACHE ["Cache directory"]
    B["blobs<br/>[download copies]"]
    S["ocx-cache.json<br/>[mark, lock, time]"]
  end
  X["ocx<br/>[Rust binary]"]
  T["Tool started by ocx<br/>[process]"]
  X -->|"extracts, protects"| L
  L -->|"hard links"| K
  X -->|"copies, prunes"| B
  X -->|"locks, stamps"| S
  X -->|"starts"| T
  T -->|"write is refused"| K
```

| Container | Kind of storage | Who removes entries | What a lost entry costs |
|---|---|---|---|
| `<cache>/blobs/` | cache | `ocx cache prune`, or the prune after a pull | one download |
| `$OCX_HOME/{blobs,layers,packages}` | store | `ocx clean`, only when nothing refers to it | an install |
| `$OCX_HOME/index/` | snapshot | nobody | a pinned version choice |

---

## 3. Components (C4 Level 3)

| Component | Responsibility | Crate |
|---|---|---|
| Value types `Duration`, `Size`, `PruneInterval` | One parser and one schema definition per type | `ocx_config` |
| `[cache]` and `[packages]` sections | Keys, merge, tier rules | `ocx_config` |
| Home passed to children | The resolved home, always (C-058) | `ocx_config` |
| Cache pruner | Finds entries, picks victims, removes them | `ocx_oci`, beside the blob cache writer |
| `ocx cache prune` | Flags, report, exit code | `ocx_cli` |
| Protection step | Removes write permission from files and directories | `ocx_store` |
| Removal helper | Gives directories their write permission back, then deletes | `ocx_util::fs` |
| Python composer | Compiled files in one more layer | `ocx_python`, `ocx-mirror` |

An installed package is in one of three states: read-only, a private copy (its name is listed), or
shared as today (the switch is off, or an older release installed it). It leaves its state
only by being removed and installed again. Files it shares with a new install are the exception (C-063).

---

## 4. Key Design Decisions

Options, weights and reasons are in the [decision record](./adr_runner_cache_and_package_data.md).
This design builds: A limits by file time, B later, C read-only files and directories, D compiled
files shipped in the package. The owner accepted answer 1 for B and D (section 13).

---

## 5. API Design

### 5.1 Configuration keys

```toml
# config.toml of the machine (proposed)
[cache]
dir            = "/var/cache/ocx"
max_age        = "30 days"
max_size       = "20 GB"
prune_interval = "1 day"

[packages]
read_only = true                        # the default; false installs as today
writable  = ["ghcr.io/acme/flutter"]    # only these get a writable private copy
```

| Key | Type | Default | Merge across `config.toml` files |
|---|---|---|---|
| `cache.dir` | path | none, no cache | higher file wins |
| `cache.max_age` | `Duration` | none | higher file wins |
| `cache.max_size` | `Size` | none | higher file wins |
| `cache.prune_interval` | `PruneInterval` | `"1 day"` | higher file wins |
| `packages.read_only` | boolean | `true` | higher file wins |
| `packages.writable` | list of package names | empty | union |

- Every key may be set by the machine and by a managed payload. A project file with one of them
  is refused (C-013).
- `OCX_NO_CONFIG=1` drops both sections, like every other config section.
- Both follow the "ambient host config" arm of system-locked loading, as `[blobs]` does today
  (`crates/ocx_config/src/loader.rs:2142-2143`).
- `cache.dir` uses the shared `ConfigPath` definition: a leading `~` expands, and a relative value
  resolves against the declaring file. A managed payload may only use an absolute path.

### 5.2 Flags and variables

| Name | Replaces | Precedence |
|---|---|---|
| `--cache-dir PATH` | `--blob-cache-dir` | 1 |
| `OCX_CACHE_DIR` | `OCX_BLOB_CACHE_DIR` | 2 |
| `[cache] dir` | `[blobs] cache_dir` | 3 |
| `ocx cache prune [--dry-run] [--max-age D] [--max-size S]` | new | flag before `[cache]` key |

The retention limits have no variables. A script passes the flags. The field `blob_cache_dir` in the
report of `ocx shell state` (`crates/ocx_cli/src/api/data/shell_state.rs:1246`) becomes `cache_dir`.

### 5.3 Value formats

**C-001 Duration, accepted.** ASCII only, letter case ignored, at most 100 characters.

```text
duration = number                          seconds; only as the whole value
         | part { join part }              parts in any order, each unit at most once
part     = number unit
number   = digits [ "." digits ]
join     = nothing | "," | word with an optional "," before and after it
word     = "and" | "with" | "plus"
```

- White space between these pieces never matters. Inside a number or a word it is refused.
- Each part, and a bare number, must be a whole number of seconds. So `1.5 days` is valid, `0.5 s` and
  `2.5` are not.
- A part or a sum above 64 bits is refused.

| Unit | Spellings | Seconds |
|---|---|---|
| second | `s` `sec` `secs` `second` `seconds` | 1 |
| minute | `m` `min` `mins` `minute` `minutes` | 60 |
| hour | `h` `hr` `hrs` `hour` `hours` | 3600 |
| day | `d` `dy` `day` `days` | 86400 |
| week | `w` `wk` `wks` `week` `weeks` | 604800 |
| month | `mo` `mos` `month` `months` | 2592000 (30 days) |
| year | `y` `yr` `yrs` `year` `years` | 31557600 (365.25 days) |

```text
"42" = "42 seconds"                                              42
"1d" = "1 Day" = "  1   day  " = "1 dy"                          86400
"30 days" = "30DAYS" = "1 month"                                 2592000
"12h 1d" = "1d 12h" = "1.5 days"                                 129600
"3 weeks, plus 2 days" = "3 weeks and, 2 days" = "3weeksand2days"  1987200
"0" = "0s" = "0 days"                                            0
```

**C-002 Duration, refused.**

| Value | Why |
|---|---|
| `""` `"day"` `"-1 day"` `"+1 day"` `".5 h"` `"1. h"` `"1,5 days"` | no valid number |
| `"2.5"` `"0.5 s"` `"0.5s and 0.5s"` | no whole number of seconds in each part |
| `"1 day 5"` `"days 1"` | a number without a unit is only valid alone |
| `"1 2 days"` | white space inside a number |
| `"1d 1d"` `"5m 5 min"` | a unit twice |
| `"1 day and"` `"1 day,"` `"and 1 day"` | a joining word or comma with nothing to join |
| `"1:30:00"` `"P1D"` `"5 ms"` `"three weeks"` | another format or unit |
| `"300000000000000d"`, 101 characters | too large, too long |

The test for C-001 and C-002 is the table of 77 inputs in the [spelling research][spelling] plus the
rows above.

**C-003 Size, accepted.** One number and at most one unit. Letter case and white space between them
are ignored. A bare number is bytes. A fraction of a byte is rounded down.

| Counts in | Units |
|---|---|
| 1000 | `k` `kB`, `M` `MB`, `G` `GB`, `T` `TB`, `P` `PB`, `E` `EB` |
| 1024 | `Ki` `KiB`, `Mi` `MiB`, `Gi` `GiB`, `Ti` `TiB`, `Pi` `PiB`, `Ei` `EiB` |

```text
"20GB" = "20 gb" = "20G"     20000000000
"20 GiB" = "20Gi"            21474836480
"1.5 GB"                     1500000000
"1.1 GiB"                    1181116006
"1024" = "1024 B"            1024
```

**C-004 Size, refused.** `""`, `"GB"`, `"-1 GB"`, `"1,5 GB"`, `".5 GB"`, `"1 2 GB"`,
`"20 gigabytes"`, `"20 GB 5 MB"`, `"20 XB"`, `"20 EB"` (above 64 bits), and more than 100 characters.
The table of 29 inputs in the same research file is part of the test.

**C-005 PruneInterval.** `"always"`, `"never"` (any letter case), or a `Duration`. `"0s"` and `"0"`
mean `"always"`.

**C-006 Integers in TOML.** A negative integer, a float, a boolean and a table are invalid everywhere.

| Key | An integer means | Zero |
|---|---|---|
| `cache.max_age` | seconds | refused, also as text and as a flag |
| `cache.max_size` | bytes | refused, also as text and as a flag |
| `cache.prune_interval` | seconds | `"always"` |
| `update.interval` | seconds, as today | check on every command, as today |
| `managed.interval` | refused, as today: text only | `"0"` as today |

```console
$ ocx cache prune --max-age 0              # proposed
error: invalid value '0' for '--max-age <DURATION>': must be more than zero
```

Exit 64 for a flag. For a config file see C-032.

**C-007 One parser for all durations.** These also take the C-001 spellings:

| Setting | Extra rule that stays | Invalid value |
|---|---|---|
| `[update] interval` | — | one warning, default applies |
| `OCX_UPDATE_CHECK_INTERVAL` | — | exit 78 |
| `[managed] interval` | — | exit 78 |
| `ocx config update --pause` | at most 7 days | exit 64 |
| `ocx index sign --expires-in` | needs a unit, at most 366 days | exit 64 |

Every value accepted today keeps its meaning (digits and an optional `s`, `m`, `h`, `d`), with one
exception. A value whose product does not fit in 64 bits is capped today
(`crates/ocx_config/src/refresh.rs:118`) and refused after this change, for example
`300000000000000d`.

**C-008 Error text.** A refused value is quoted, and the text holds one valid example and the address
of the page. Exit code as in C-007 and C-027.

```console
$ ocx cache prune --max-size "20 XB"       # proposed
error: invalid value '20 XB' for '--max-size <SIZE>': not a size, write for example "20 GB"
help: https://ocx.sh/docs/reference/value-formats/#size
```

**C-009 Schema.** The published config schema has one definition each for `Duration`, `Size` and
`PruneInterval`, and every key of that type refers to it.

### 5.4 Cache directory

**C-010 Precedence.** With all three set to different directories, the blobs of a pull appear only
below the `--cache-dir` one. An empty `OCX_CACHE_DIR` counts as unset.

**C-011 Layout.** After `ocx --cache-dir /c package pull <pkg>`:

```tree
/c/
  ocx-cache.json
  blobs/
    ocx-export.json
    ghcr.io/
      sha256/
        ab/
          <30 hex>/
            data
            digest
```

`ocx-cache.json` marks the directory as a cache of OCX. It appears before `blobs/` does, and OCX
writes it only then. It never writes it into a directory that is equal to, inside or around the
current home or a `[blobs] dirs` entry. After a prune it also holds the time of that prune:

```json
{ "schema_version": 1, "last_pruned_at": "2026-12-23T08:14:00Z" }
```

An empty file is valid and means "never pruned". Other kinds of entries can later become siblings of
`blobs/`. `ocx --blob-dir /c/blobs …` reads the same directory as a read-only source.

**C-012 Lookup.** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives). Home, then each `[blobs] dirs` entry in order, then the cache, then the registry.
The bytes of a blob are checked against its digest on every read. Nothing else in the cache is
checked (C-017). Any problem with one entry is one warning and a miss: wrong bytes, no permission to
read `data`, more bytes than the reader accepts, a link, or a file where a directory should be. The
command goes on with the registry. An entry whose size is not the expected one is not read to its end.
Today an entry without read permission ends the pull with exit 74
(`crates/ocx_oci/src/blob_lookup/stream.rs:112-133`).

**C-013 Tiers.** `[cache]` or `[packages]` in a project's `ocx.toml` is an unknown section and exits 78,
as `[blobs]` does today (measured on 2026-12-23). So a repository can set neither. The config loader has
one more place that merges a project tier, without a caller today. It drops both sections there, with one
warning each.

**C-014 Unusable directory.** `dir` is a file, or a symlink sits below it on the way to an entry: the
pull works, prints one warning that the cache is not written, and exits 0. Today it exits 74.

**C-015 Old names.** `--blob-cache-dir` is an unknown argument (exit 64). `OCX_BLOB_CACHE_DIR` and
`[blobs] cache_dir` have no effect. No release had them, so there is no tombstone and no ledger
entry. A directory that a development build filled is neither read nor pruned.

**C-016 Nested commands.** A tool started by `ocx exec --cache-dir /c -- tool` that runs `ocx` again
uses `/c`, also under `--clean`. The private execution state carries it, as it does today
(`crates/ocx_config/src/exec_state/policy.rs:82-83`).

**C-017 The cache never says which signatures exist.** Beside a blob, a blob directory keeps a list of
the signatures and attestations that belong to it, and a mark that this list is complete. No digest
covers either of them. OCX never writes such a list into a cache, so a list found there came from
somebody else: OCX does not read it. Only the home, a `[blobs] dirs` entry and the registry name
signatures. Reading the list as a hint is not enough: whoever can write to the cache could plant a
signature of their own, and `ocx package copy` would push it to the target registry with the
credentials of the job.

| Command, cache holds a planted mark | Result |
|---|---|
| `ocx package copy SOURCE --to HOST` | asks the source registry and copies every signature |
| `ocx --offline package export …`, list only in the cache | fails as today without a list, and names `--no-referrers` |

Today `copy` trusts the mark and asks nobody (`crates/ocx_oci/src/copy.rs:497`), and the mark is an
empty file (`crates/ocx_oci/src/blob_lookup/markers.rs:113`).

### 5.5 Pruning

**C-020 What counts as an entry.** A real directory at `<cache>/blobs/<registry>/<algorithm>/<2
hex>/<30 hex>/`, where `<registry>` is a name that OCX itself could have written. Its size is the sum
of all files in it. Anything else is not counted and not deleted: a file beside `blobs/`, a directory
with another name, a link. A real directory means that no level from `blobs` down to it is a link
(C-054).

**C-021 Last use.** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives). The modification time of `data`, or of the newest file when there is no `data`.

- Writing the entry sets it.
- A hit sets it to now, but only when it is older than one day.
- A failed refresh (read-only mount, another owner) is silent and never fails the read.
- A time up to one day in the future counts as now. A later one counts as the oldest entry.
- Reads through `[blobs] dirs` refresh nothing.

"Now" always comes from the file system that holds the cache, so machines with different clocks
agree. Test: with the clock of the pruning process moved by one year (`faketime`), the same entries
go. A restore that drops file times makes every entry look new. The runner guide says so.

Consequence: an entry used daily can look up to one day older than it is. With `max_age` of one day
or less, a used entry may be downloaded again.

**C-022 Order.** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives). First remove every entry older than `max_age`. Then, while the sum is above
`max_size`, remove the entry with the oldest last use. Equal times are ordered by path. Given the
same directory and time, the result is always the same.

**C-023 Prune after a pull.** Runs at the end of a command that installed at least one package, when
all of these hold: a cache directory is set, at least one limit is set, and `prune_interval` has
passed since the last prune. `"never"` turns it off. Starting an installed tool never prunes.

- It never changes the exit code, and any failure is one warning.
- It stops after 10 seconds. That is one warning that names `ocx cache prune`, and the interval
  starts again, so the next pull does not pay the same time.
- So the limits hold after a finished prune, not at every moment. A user who needs them after every
  pull sets `"always"`.

**C-024 One at a time.** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives). A prune holds an exclusive lock on `ocx-cache.json`. It writes
`last_pruned_at` only when it finishes or stops in the way of C-023. A killed prune leaves the old
time, so the next pull tries again.

| Situation | Prune after a pull | `ocx cache prune` |
|---|---|---|
| Another process or machine holds the lock | skips silently | waits up to 60 s, then exit 75 |
| The same, and the last prune is a week overdue | skips with one warning | the same |
| `last_pruned_at` is in the future or unreadable | counts as never pruned | no effect |
| The file system reports that it has no locks | skips with one warning | runs without a lock |
| `ocx-cache.json` cannot be written | skips silently | exit 77 or 74 |

A file system may accept a lock and not share it with other machines. OCX cannot see that. Two prunes
at once delete nothing that a single prune with the same limits would keep for long: every entry can
be downloaded again.

**C-025 Command.** `--max-age` and `--max-size` override the config for this run. Without any limit
from either place, only abandoned temporary files go, and stderr says that no limit is set.
`--dry-run` deletes nothing and takes no lock. Names from the cache are printed with control
characters escaped.

```console
$ ocx cache prune --max-size 2GB          # proposed
Type  Status   Size     Last Used             Path
blob  deleted  412 MB   2026-11-02T08:14:00Z  /var/cache/ocx/blobs/ghcr.io/sha256/ab/…
temp  deleted  3 MB     2026-12-01T10:00:00Z  /var/cache/ocx/blobs/.tmp/…
```

**C-026 Report** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives). (`--format json`, proposed; stability level `experimental`):

```json
{
  "schema_version": 1,
  "items": [
    {
      "kind": "blob",
      "status": "deleted",
      "path": "/var/cache/ocx/blobs/ghcr.io/sha256/ab/…",
      "size_bytes": 412000000,
      "last_used_at": "2026-11-02T08:14:00Z"
    }
  ]
}
```

`kind` is `blob` or `temp`. `status` is `deleted`, `would_delete` or `failed`. Items are in removal
order.

**C-027 Exit codes of `ocx cache prune`.** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives).

| Situation | Code |
|---|---|
| Done, or nothing to do, or the directory does not exist yet or has no `blobs/` | 0 |
| Invalid flag value | 64 |
| An entry could not be removed. The others are removed, the report is printed with `failed` rows | 77 without permission, else 74 |
| Lock held for 60 s | 75 |
| No cache directory set, an invalid limit in config, or a refused directory (C-034) | 78 |

```console
$ ocx cache prune                          # proposed, nothing configured
error: no cache directory is set
help: set [cache] dir in config.toml, OCX_CACHE_DIR or --cache-dir
```

**C-028 Entry removed while another job needs it.** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives).

| Moment | What the other job sees |
|---|---|
| Before it opens the file | a miss: the registry is next; exit 0 |
| While it reads (Linux, macOS) | the open file stays readable to the end; exit 0 |
| While it reads (Windows) | the right bytes and exit 0. The prune lists the entry as `deleted` or `failed`. Unverified |
| The job runs `--offline` | the missing blob is an error, as for a blob nobody has |

The last row is an exception to "costs a download, never an error", because the job forbids the
download. The guide tells offline jobs to set `prune_interval = "never"` for everybody who shares the
directory, or to use a directory of their own.

**C-029 No half entry.** A prune moves the entry directory into `<cache>/blobs/.tmp/` with one rename
and deletes it there. A reader never finds `data` without `digest`. A prune that is killed leaves
only files below `.tmp/`. A job writing the same entry at that moment gets at worst the existing
warning that the cache was not written, and exit 0.

**C-030 Read-only cache directory.** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives). Reading works. Writing gives the one warning of today. The
prune after a pull skips silently.

**C-031 Abandoned files.** Every prune removes, directly below `<cache>/blobs/.tmp/`, what is more
than one day old and has a name that OCX makes: `.tmp` and six characters for a download
(`crates/ocx_oci/src/blob_lookup/writer.rs:98-107`), or the name a prune gives to an entry. Other
files stay. A download in progress keeps changing its file, so it is safe.

**C-032 Invalid limit in a config file.** `max_age = "3 dayz"`: a pull prints one warning that names
the file, the key and the value, and does not prune. `ocx cache prune` exits 78. Commands that do
not install print nothing. The config file as a whole still loads.

**C-033 Error identifiers.** [Amended on 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives). New `error.detail` values, all proposed names. No new exit code.

| Slug | Code | Raised by |
|---|---|---|
| `cache_not_configured` | 78 | `ocx cache prune` without a directory |
| `cache_limit_invalid` | 78 | `ocx cache prune` with an invalid limit in config |
| `cache_dir_refused` | 78 | `ocx cache prune` on a directory of C-034 |
| `cache_prune_locked` | 75 | lock held for 60 s |
| `cache_entry_denied`, `cache_entry_io` | 77, 74 | an entry that could not be removed |
| `writable_package_invalid` | 78 | a bad entry in `packages.writable` (C-066) |

**C-035 to C-037** are in the [amendment of 2026-12-29](./adr_runner_cache_and_package_data.md#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives): `[cache] read_only`, several machines, shared parts.

**C-034 What a prune refuses.** A home and an export hold blobs in the same layout as a cache. So a
prune deletes nothing unless both hold:

1. The real path of the cache is not equal to, inside or around the current home or a `[blobs] dirs`
   entry.
2. `ocx-cache.json` is there and is a regular file.

`ocx cache prune` exits 78 and names the reason. The prune after a pull skips with one warning.
Reading and writing go on as before. A directory without `blobs/` holds nothing to prune, exit 0.

```console
$ ocx cache prune                          # proposed, [cache] dir = "~/.ocx"
error: /home/me/.ocx is not pruned, it overlaps the OCX home
$ ocx cache prune --cache-dir /srv/export  # proposed
error: /srv/export is not pruned, it has blobs/ but no ocx-cache.json
help: if it is only a cache, create an empty file /srv/export/ocx-cache.json
```

A copy of a cache on another machine must include `ocx-cache.json`, or it needs the same step.

Not detected: an empty directory that was first a cache and later became another home or took an
export. Its mark is still there. The guide says to give the cache a directory of its own.

### 5.6 Python packages

**C-052 Python packages ship their compiled files.** The recommended answer to decision D.

```text
today      content/lib/site-packages/httpie/core.py
proposed   content/lib/site-packages/httpie/core.py
           content/lib/site-packages/httpie/__pycache__/core.cpython-314.pyc
```

- **Which files.** An app package holds one compiled file for each module, an interpreter package one
  for each module of the standard library. An app is only fast when both have them.
- **Which layer.** All compiled files of a package are in one more layer, the last one. The layers of
  the wheels stay one per wheel (`crates/ocx_python/src/compose.rs:204`), and byte for byte as they
  are when the wheel brings no compiled files.
  So apps and Python versions still share them, and only the last layer depends on the Python version.
- **Who compiles.** The composer, once for all platforms, on the host it runs on. It takes the build
  for the host of the same interpreter package and the same Python version `X.Y.Z` that the app pins.
  The pinned build itself cannot run there: one Linux runner composes the macOS, Windows and arm64
  apps too. The mode is the one in which Python does not compare with the source (`unchecked-hash`).
  Without a build for the host the composer stops with an error that names version and host.
- **Which files are compiled.** Only sources of the wheels. Repacking a wheel drops every
  `__pycache__/` directory and `.pyc` file in it. One that stayed would be in two layers, and the
  install refuses that.
- **Same code on every platform.** Measured with Python 3.14, by bytes:

  | Compared with the build on the Linux host | Equal | Different |
  |---|---|---|
  | glibc, musl and 32-bit builds of 3.14.7, and 3.14.6, on Linux x86 | 654 | 1 |
  | arm64 build of 3.14.7, emulated, every fourth file | 163 | 1 |
  | conda-forge 3.14.11 for macOS x64, macOS arm64, Linux arm64 | 751 | 1 |
  | conda-forge 3.14.11 for Windows x64 | 756 | 4 |

  Of the files that differ, those of the glibc, macOS and Windows builds were loaded and hold equal
  code. Only the way it is stored differs. Not measured: other Python versions and free-threaded
  builds. Test: the job that tests an app on each platform checks that Python reads the shipped files.
- **Same input, same bytes** holds for one build of Python: 655 of 655 files in two runs with
  different directories and hash seeds. A check that compiles again with another build has to compare
  the code, not the bytes.
- **Metadata** does not change. `PYTHONDONTWRITEBYTECODE=1` stays
  (`crates/ocx_python/src/compose.rs:196`): it stops writing, not reading (measured). The app starts
  on 0.6.x as before.
- **Test.** `PYTHONVERBOSE=1 http --version` names files below `content/…/__pycache__/`. After two
  starts there is no new file in the package or in the current directory.
- **Limit.** A user, a project or another package that sets `PYTHONPYCACHEPREFIX` makes Python ignore
  the shipped files (measured) and run what is in that directory.

| Measured by hand | Without compiled files | With |
|---|---|---|
| httpie, first and later start | 901 ms and 856 ms | 218 ms and 186 ms |
| httpie, download (zstd level 19) | 3.5 MB | 8.4 MB |
| httpie, unpacked | 19.8 MB | 38.0 MB |
| Standard library, download | 6.1 MB | 11.1 MB |
| Interpreter, read-only, start and ten imports | 465 ms | 104 ms |

Packages that are already published hold no compiled files. A writable interpreter starts in 79 ms, a
read-only one in 465 ms, on every start, until a version with compiled files is used. So interpreter
packages with compiled files should be published before 0.7.0 is.

### 5.7 Read-only packages

**What this is for.** It stops accidental writes by honest tools. It is no security boundary. The
owner of the files can give the permission back, and can also rename `content/`, because the package
root stays writable (C-064). Root ignores it (C-076).

**C-060 Modes after an install** (Linux, macOS). Only the write bits change:

```text
before                              after
-rwxr-xr-x  content/bin/node        -r-xr-xr-x  content/bin/node
-rw-r--r--  content/README.md       -r--r--r--  content/README.md
drwxr-xr-x  content/                dr-xr-xr-x  content/
drwxr-xr-x  content/bin/            dr-xr-xr-x  content/bin/
```

```console
$ echo x >> ~/.ocx/packages/…/content/bin/node
zsh: permission denied
$ npm install -g typescript            # measured: exit 243, EACCES
$ pip install requests                 # measured: exit 0, installs into ~/.local instead
```

The last line keeps the package clean, but `~/.local` survives the job on a persistent runner.

**C-061 The time of the install decides, not the time of publishing.** A release published years ago
becomes read-only when a version with this feature installs it.

**C-062 Content that is already installed.** Pulling a package whose content is already in the store
installs nothing (`crates/ocx_package_manager/src/tasks/pull.rs:644-659`, `:671-683`). Its
directories stay as they are until it is removed and installed again. OCX prints nothing about it.

**C-063 Every file of a new package is protected, also from an old layer.** A file has one mode,
whatever number of packages link it (measured on ext4). So when a new install uses a layer that is
already there, the files of that layer become read-only in every package that links them. In a
package from an older release:

| Action by a tool | Result |
|---|---|
| Write into a shared file | permission denied, new after the upgrade |
| Add a file, or replace one by rename | still works, its directories are writable |

The exact rule is: *OCX never converts an installed package, but a file it shares with a new install
becomes read-only everywhere.* Without this, the new package could be changed through the old one.

**C-064 What stays writable.** The package root, `refs/`, `launchers/`, `install.json` and the layer
directories, because OCX itself writes there. Layer files are protected.

**C-065 Protection fails.** The file system has no modes, or a file of the layer belongs to another
user: the install works, exit 0, one warning. Test: a home on a FAT mount.

Linux refuses a hard link to a read-only file of another user (measured, `fs.protected_hardlinks=1`). OCX
then copies that one file. The copy is protected, so there is no warning.

```text
warning: ghcr.io/acme/tool is installed, but its files could not be made read-only   (proposed)
```

**C-066 `[packages] writable`.** Each entry is a package name as the user requests it: no tag, no
digest, no pattern. The default registry applies. A bad entry exits 78 and is named, but only in
commands that install. A package that is installed while its name is listed:

- has directories and files with their normal modes,
- shares no file with a layer or another package, so a write stays inside it,
- costs its full unpacked size on disk,
- does not make its dependencies writable. They are listed by their own names.

**C-068 A changed list or switch takes effect at the next install.** Adding a name, removing one, and
changing `read_only` do nothing to installed packages. A pull that names a listed package whose files
are still shared with the store prints one warning with the commands. With `read_only = false` there
is no such warning, because `writable` has no effect then (C-077):

```console
$ ocx pull                             # proposed; flutter was installed, then listed
warning: ghcr.io/acme/flutter is listed in [packages] writable, but was installed before that
help: install it again
        installed by name       ocx package uninstall --purge flutter:3 && ocx package install flutter:3
        pinned by a project     ocx clean --force && ocx pull
        A package that is selected, or that another tag or package uses, stays in place until that is removed too.
```

A package that was installed while it was listed carries a mark in its directory, outside `content/`,
and never gets this warning: a tool may create hard links in a package it is allowed to change.

The second command removes every package that no install link holds. Other projects download theirs
again at the next use. A purge alone keeps a package that a lock pins
(`crates/ocx_package_manager/src/tasks/uninstall.rs:37-38`).

**C-069 `writable` works per content, not per name.** The store holds one copy of the same content.
`a/tool` and `b/tool` with one digest share it. If `a/tool` is listed and is installed first, the
content is writable under both names. If `b/tool` came first, both are read-only and C-068 warns.

**C-071 `ocx vendor`.** The output belongs to the user. Files are `0644` or `0755` and directories
`0755`, although the layer files are read-only. `rm -rf ./tools` works. A Bazel rule that runs
`ocx vendor` sees the same tree as before this change; Bazel then sets its own output modes.

**C-072 `ocx package test`.** The package under test is protected like an install, so a test finds a
tool that writes into itself. At the end its directories become writable again.

| Call | Left behind | `rm -rf` works |
|---|---|---|
| no flag | nothing, whether the test passed, failed, was refused or was stopped by Ctrl-C, SIGTERM or SIGHUP | — |
| `--keep` or `--output DIR` | read-only files in writable directories | yes |

After a kill that no process can catch, `ocx clean` removes what is left in the home. With `--keep` or
`--output` the tool gets Ctrl-C and SIGTERM itself and ends in its own way, as before this change.
A script (`--script`) that does not end within 5 seconds of a signal is given up: ocx exits and leaves the
directories of that run behind.
A script run that got a signal exits `128 + signal` even when the script passes. Known limits: a `SIGINT` sent to
the ocx process alone, while ocx owns the terminal, is not passed on, and a `SIGHUP` sent to ocx alone does not stop a
child of `ocx.run`.

The files stay read-only because they are hard links into the store. `ocx package pull` has no
`--output` flag (`crates/ocx_cli/src/command/package_pull.rs:20-31`), so there is no such case.

**C-073 Every removal by OCX works.** After any of these, no directory of the removed package is left
and the exit code is 0: `ocx clean`, `ocx package uninstall --purge`, `ocx package exec --rm`, a
repeated pull after a failed one, and the next `ocx clean` after a killed install. OCX gives write
permission back to directories only. Files keep their mode, because other packages share them.

**C-074 Windows.** Only files are protected, by the read-only attribute. A tool can still add files,
so `pip` and `npm install -g` still install into the package there. Two more properties, both
unverified and both tested in the Windows acceptance job:

1. A protected package can be removed by every way of C-073. This needs a file system that supports
   POSIX delete: NTFS on Windows 10 1809 or later.
2. After the removal, another package that shares the layer is still protected.

**C-075 A new caller cannot forget.** Protected directories exist in three trees: `packages/`, the
temporary install directories, and the directory of `ocx package test`. Code that can delete there
goes through one helper. In `ocx_store`, `ocx_package_manager` and the package test command, a direct
call to `remove_dir_all` outside tests fails the lint step, unless a written reason says why the tree
cannot hold a package. Other crates are not covered. The proof has two sides: a planted direct call
fails the lint, and the tree without it passes.

**C-076 Root.** A process that runs as root still writes (measured in a container). The guide says
that such a runner needs a read-only mount.

**C-077 The switch for the whole machine.** `[packages] read_only = false` installs packages as
0.6.8 does: files are hard links into the layer store, nothing loses its write permission, and
`writable` has no effect. It brings today's risk back: one write changes every package that shares
the file. What is already read-only stays so (C-068).

**C-078 Removing a whole home.** `rm -rf` on a home with read-only packages fails. This works:

```sh
home="${OCX_HOME:-$HOME/.ocx}"
find "$home" -type d -exec chmod u+w {} + && rm -rf "$home"
```

`find` lists real directories only and never enters a link, so nothing outside the home changes. If
the home is itself a link, only the link goes. Measured on Linux with two packages that share a file
and link to a file and a directory outside: the home is gone, both targets keep content and mode. Windows: `Remove-Item -Recurse -Force`, unverified.

Test: a home with two packages, one of them holding a link to a file outside. After the command the
home is gone, and the file outside has the same content and the same mode.

**C-079 Protection follows no link.** The step that changes modes and the step that copies files for
`writable` walk real directories only. A link in a package stays a link, and its target keeps its
mode and content. On macOS, code signing comes first: a layer is signed before it is published
(`crates/ocx_package_manager/src/tasks/layer_staging.rs:57-58`), and protection comes after that.
Test on macOS: `codesign --verify` accepts an installed binary, and its mode is `-r-xr-xr-x`.

### 5.8 Scenarios

- **S-01 Persistent runner, a new home for each job.** Cache config of section 5.1, plus
  `read_only = false`, because no later job uses that home and the runner can then empty it with
  plain `rm -rf`. Job 1 downloads. Job 2 makes no registry request for the same digests. Exit 0 both
  times. A runner that keeps `read_only = true` runs the command of C-078 as its last step.
- **S-02 Ephemeral runner.** The job restores an archive of the cache directory, pulls, runs
  `ocx cache prune --max-size 2GB`, and saves the directory. The saved cache has at most 2 GB.
  Entries that were unused for more than a day go first. Within one day the order is rough, because
  a hit refreshes the time at most once a day.
- **S-03 Several jobs, one empty cache.** Ten pulls of the same package start together. All exit 0,
  and the cache holds each blob once.
- **S-04 Prune against pull.** One job prunes in a loop with `--max-size 1B`, another pulls into an
  empty home. The pull exits 0 every time.
- **S-05 Upgrade.** A home filled by 0.6.8 is used by 0.7.0. `ocx exec` works offline as before, and
  no mode changes. After a new package is pulled, only that package and files it shares are
  read-only.
- **S-06 Old and new release on one home.** 0.6.8 `ocx clean` on a home with read-only packages exits
  77 (measured). 0.7.0 `ocx clean` then finishes the job.
- **S-07 A tool that writes into itself.** Fails with permission denied. The user adds the name to
  `writable`, and `ocx pull` prints the commands of C-068. After them the tool works.
- **S-08 Python app.** The first start of `http --version` takes about as long as later ones (218 ms
  and 186 ms by hand). No start writes a file.
- **S-09 Bazel.** A vendored Python app in an action with no `HOME`: exit 0, no file outside the
  declared outputs. It starts from its shipped compiled files.
- **S-13 Wrong cache directory.** `[cache] dir = "~"` with `max_size = "1 B"`: the OCX home lies
  inside, so nothing is deleted and `ocx cache prune` exits 78 (C-034).
- **S-14 Shared cache, jobs of different trust.** Job A overwrites a blob in the cache, takes the
  read permission from a second one, and plants a "complete" mark. Job B, with an empty home, pulls
  the same package and copies it. B downloads both blobs, copies every signature, and exits 0.
- **S-17 A package that moves `HOME`.** `OCX_HOME` is unset. A project sets `[env] HOME = "/tmp/x"`.
  A tool started there runs `ocx about`: it prints the home of the outer `ocx`, and the `config.toml`
  in `/tmp/x/.ocx` is not read (C-058).

S-10, S-11, S-12, S-15 and S-16 belong to the data directory (section 14).

The race of S-03 and S-04, seen from both jobs:

```mermaid
sequenceDiagram
  accTitle: A prune removes an entry that a pull is about to read
  accDescr: The pull treats the missing entry as a miss, downloads it from the registry and exits 0.
  autonumber
  participant A as Job A, pull
  participant C as Cache
  participant B as Job B, prune
  participant R as Registry
  B->>C: lock ocx-cache.json
  B->>C: list entries, pick oldest
  A->>C: look up blob
  C-->>A: entry exists
  B->>C: rename entry into .tmp
  A->>C: open data
  alt entry already moved
    C-->>A: not found
    A->>R: download blob
    R-->>A: bytes, digest checked
    A->>C: write entry again
  else file already open
    C-->>A: bytes, digest checked
  end
  B->>C: delete, write the time
```

### 5.9 Documentation

Part of the change, not a follow-up. Names and anchors are proposals. Paths are below
`website/src/content/docs/`.

| Contract | Page | Anchors | Holds |
|---|---|---|---|
| **C-080** | `reference/value-formats.md` | `#duration` `#size` `#prune-interval` | Units, joiners, decimals, accepted and refused examples |
| **C-081** | `guides/cache-on-ci-runners.mdx` | `#persistent-runners` `#ephemeral-runners` `#shared-directory` `#jobs-of-different-trust` `#offline-jobs` `#remove-a-home` `#limits` | Setup per runner kind, what may be shared, what is not guaranteed |
| **C-082** | `troubleshooting/read-only-packages.mdx` | `#permission-denied` `#make-a-package-writable` `#turn-it-off` `#copy-files-out` `#remove-a-home` `#slow-python` | The error, the opt-out, the switch, that `cp -r` keeps `0444` (measured), `rm -rf` on a home, slow interpreters |

- C-080 test: every config key, flag and variable of type `Duration`, `Size` or `PruneInterval` links
  to the matching anchor, those of C-007 included. A check over the generated reference pages finds
  a missing link.
- C-081 names what stays open: network file systems, runners with different user IDs, and root. It
  says to prune as the user that owns the cache, never as root in a directory that others can write
  (C-054), that a shared cache needs a file system with locks that work across machines (C-024), and
  to use an archive tool that keeps file times.
- C-081, `#jobs-of-different-trust`, holds the table of section 7.1 in plain words and the sentence
  "share the cache, never the home".

---

## 6. Data Model

Packages share the files of a layer by hard link. A cache entry is known by registry and digest and
belongs to nobody. New on disk is one file, `ocx-cache.json` (C-011). Size and last use of an entry
are read from its files (C-020, C-021). No field is added beside an installed package.

**Migration.** None. An existing home works as it is (S-05).
**Rollback.** 0.6.x starts packages that 0.7.0 installed. It cannot delete them (S-06). Giving the
directories their write permission back, as in C-078, helps.

---

## 7. Security Architecture

**Authentication and authorization.** Unchanged.

**Who may choose the cache directory or lift the protection.** The machine, its managed config, and
for the cache a variable or a flag. A repository may do neither.

| STRIDE threat | Case | Answer |
|---|---|---|
| Spoofing | A cache entry for another digest | Digest check on every read (C-012) |
| Tampering | A tool changes a binary that other jobs use | Accidental writes fail (C-060). A program that wants to can still do it (section 5.7) |
| Tampering | A repository makes packages writable or moves the cache | Refused in a project file (C-013) |
| Tampering | A project or package sets `HOME` and so picks the config of a nested `ocx`, open issue [ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801) | Closed for the config of the home by C-058. Open for the user config: a project that sets `HOME` or `XDG_CONFIG_HOME` still picks the `ocx/config.toml` a nested `ocx` reads there. It gains little, because `[env]` can already change what the child runs |
| Tampering | A cache writer hides signatures from `ocx package copy`, or adds its own | A list in the cache is not read (C-017) |
| Tampering | A cache writer who may rename in the cache swaps a directory for a link while another job writes | Accepted. The write lands in a file named `data` or `digest` elsewhere. Jobs that do not trust each other should not share a writable cache |
| Tampering | A link in the cache or in a package | Not followed when protecting, copying or deleting, with the limits of C-054 |
| Tampering | A cached layer reaches the decompressor and the tar reader before its digest is known (`extract_layer_from_reader` in `crates/ocx_oci/src/client.rs`) | Same exposure as for a registry, with the same size limits. The result is thrown away when the digest is wrong |
| Tampering | A compiled Python file that does not match its source | The digest covers what was published, not that both match. Compiling again and comparing finds it (C-052) |
| Repudiation | Which entries did a prune remove | `ocx cache prune` reports each one. The prune after a pull logs a count at debug level |
| Information disclosure | A shared cache holds blobs of private packages | Everybody who can read the directory can read them, without registry access. Named in the guide |
| Denial of service | One job fills the cache, holds the lock, or sets file times in the future | `max_size`; the warning of C-024; C-021 |
| Elevation of privilege | Path segments from registry names | Existing registry slug check |

**C-054 Links and deleting.**

1. Below a tree that OCX deletes, no link is followed, also when another process swaps a directory
   for a link meanwhile. The standard library of the pinned Rust version promises this for Linux,
   macOS and Windows. It does not promise it for the directories above the tree.
2. The step that gives write permission back opens each directory without following a link and changes
   it through that handle. Test: a link below `content/` to a directory outside. After `ocx clean`
   the target has the same content and mode.
3. A prune enters no link at any level from `blobs` down to the entry, the `<2 hex>` directory
   included, and none at `.tmp`. Such a link is one warning, and nothing behind it is touched. `ocx-cache.json` must not be a link (C-034). `dir`
   itself may be one.
4. **Not promised:** that nobody replaces a directory between the check in 3 and the rename. Only a
   user who may write in the cache directory can do that, and it matters only when another user
   prunes. The prune can then delete directories of the pruning user that have the name of an entry
   or of a temporary file. So the guide says who should prune (C-081).

Windows: junctions count as links. Unverified, part of the Windows job.

**C-058 A child always gets the home of its parent.** Every process that OCX starts resolves the same
home as the `ocx` that started it, also when `OCX_HOME` is unset and also under `--clean`. An
`OCX_HOME` in the environment of the child still wins. Today the home is passed on only when
`OCX_HOME` was set (`crates/ocx_config/src/exec_state/policy.rs:109`), otherwise a nested `ocx` falls
back to `$HOME/.ocx` (`crates/ocx_config/src/home.rs:12-21`). Test: S-17.

### 7.1 What jobs may share

| Question | Cache directory | Home |
|---|---|---|
| What is in it? | Downloads, filed by digest | The files that run |
| Checked before use? | Blobs on every read. Lists are not read | The download is checked. The unpacked files are not checked again |
| Job A replaces an entry. Job B? | Downloads it again | Runs the replaced code |
| Share it between jobs of different trust? | Yes, when all of them may read its content | **No** |

This also holds for restored archives. An archive of `layers/` or `packages/` that a job of less trust
could write is as dangerous as the shared directory itself. `setup-ocx` caches both today. An archive
of the cache directory does not have this problem.

**C-056 A clean start for each job.** One setup, without a change to any package:

```sh
export OCX_HOME="$JOB_TEMP/ocx" OCX_CACHE_DIR=/var/cache/ocx
```

`JOB_TEMP` stands for a directory that the runner empties before each job. For that to work, the
machine sets `read_only = false`, or the job ends with the command of C-078 (S-01).

---

## 8. Non-Functional Requirements

| Quality | Requirement | State |
|---|---|---|
| Start latency | No start prunes, converts or checks files | by design |
| Start latency, Python app | Every start about as fast as a later one | measured by hand, C-052 |
| Install time | One mode change for each file linked into a new package and each of its directories | 8.9 percent on a pull of 12 000 small files (1.10 s against 1.01 s, medians of 20 runs) |
| Prune time | One directory walk and one status call per file, at most once per `prune_interval`, at most 10 s inside a pull | cost at 20 GB unmeasured |
| Disk, `writable` package | Full unpacked size, no sharing | by design |
| Download, Python | httpie 3.5 MB to 8.4 MB, standard library 6.1 MB to 11.1 MB | measured by hand |
| Security | No path named by a repository. Blobs checked by digest. A package holds the compiled files it runs, unless somebody sets `PYTHONPYCACHEPREFIX` | C-012, C-013, C-052, C-058 |
| Operability | A cache problem never fails an online pull. Every refusal names the setting. One switch turns the protection off | C-012, C-023, C-034, C-077 |

The limit for the install cost was 10 percent, so the measured 8.9 percent stands. It was measured on one
Linux host with ext4. `ocx cache prune --dry-run` on a cache of 20 GB is measured before the release.

**What stays unbounded.** Only the cache has a limit. `packages/`, `layers/` and the blobs of the home
grow until `ocx clean` runs.
**Observability.** Warnings on stderr, JSON reports, debug logs. No new telemetry.

---

## 9. Infrastructure

No service. The Windows CI job also runs C-054, C-074 and the Windows row of C-028. The macOS job also
runs C-060 and C-079.

---

## 10. Dependencies

| Dependency | Change |
|---|---|
| `bytesize` | New, for `Size`. Version 2.9.0 passed all 29 inputs. It caps an overflow and accepts `.5 GB` (`src/parse.rs` of that crate), so OCX checks C-004 before it. Needs the license, advisory and notice steps of `subsystem-deps.md` |
| Duration parser | Own code, about 25 lines in the prototype. `jiff` refuses decimal days, joining words, capitals and free order |

The `bytesize` row no longer holds: OCX parses sizes itself and adds no library, see key decision 1 of [`plan_cache_limits_and_prune.md`](./plan_cache_limits_and_prune.md).

---

## 11. Risks & Mitigations

| Risk | Probability | Impact | Mitigation |
|---|---|---|---|
| Popular tools write into their own package: `npm install -g`, `corepack enable` | High | Med | `writable`, `read_only`, the troubleshooting page, a user's own `NPM_CONFIG_PREFIX` |
| Cleanup scripts that run `rm -rf` on a home fail | High | Med | C-077, C-078, named in the changelog line and on two pages |
| Interpreter packages without compiled files start in 465 ms instead of 79 ms | High | Med | Publish interpreter packages with compiled files before 0.7.0 |
| Users cannot edit files copied out with `cp -r` | High | Low | Documented with `cp -r --no-preserve=mode` or `install` |
| 0.6.x and 0.7.0 share a home, old `ocx clean` exits 77 | Med | Low | Documented; 0.7.0 cleans up |
| Removing on Windows leaves another package unprotected | Med | Med | C-074 test before the release |
| Jobs of different trust share a home | Med | High | The runner guide forbids it and shows C-056. OCX cannot detect it |
| Compiled files of an app do not fit another build of the same Python version | Low | Low | The app pins its interpreter by digest. Tested with one build only |
| A fleet config with `"1 day"` is read by an older release | Med | Med | That release refuses it, and `[managed] interval` then fails (from the code, not run on 0.6.x). The page on value formats says to keep `1d` there while older releases read the file |

---

## 12. Implementation Phases

Each phase leaves the tree usable on its own.

| Phase | Holds | Must be in 0.7.0? |
|---|---|---|
| 1 | Removal helper and its lint (C-054, C-073, C-075) | Yes, before phase 2 |
| 2 | Protection, both `[packages]` keys, vendor and test output, home passed on (C-058, C-060 to C-079) | Yes: a changed default |
| 3 | Cache names, layout, `ocx-cache.json`, C-012 and C-017 (C-010 to C-017) | Yes: the old names would be frozen, and a cache without the mark can never be pruned |
| 4 | Compiled files in Python packages (C-052) | Not part of the binary. Interpreter packages should be out before 0.7.0 |
| 5 | Value types, limits, `ocx cache prune` (C-001 to C-009, C-020 to C-034) | No, additive |
| 6 | Data directory (section 14) | No. A later 0.7.x, when the first package needs it |

If phase 5 does not make 0.7.0, decision A is "rename only" for that release, and nothing breaks.
C-082 ships with phase 2, C-081 with phase 3, C-080 with phase 5.

**What moves with every new name** (rule file `subsystem-interface-contract.md`): `cli.json`,
`surface.json`, and the goldens for reports, errors and config below
`crates/ocx_schema/tests/golden/`; the `CONTRACT` row in `crates/ocx_cli/src/command/contract.rs`
(`ocx cache prune` prints its report and then fails, C-027); `cases.toml`, `test/CASE_FLOOR` and
`test/SUITE_FLOOR`; `command/stability.rs` and `stability.md`; the generated reference pages for
variables and commands; the glossary data.

| Consumer | What moves |
|---|---|
| `rules_ocx`, `e2e/rbe/tests/test_offline.py` | old cache variable, extra `blobs/` level |
| `ocx-sdk-python`, generated SDK goldens | flag and variable names, report field `cache_dir` |
| `ocx-mirror` | a compile step for app packages in place of its branch for the Python cache prefix |
| Mirror repository for Python | a compile step for the interpreter, before 0.7.0 |
| `setup-ocx` | should cache the cache directory instead of `layers/` and `packages/` (section 7.1) |
| Agent rules and pages in this repository | `--blob-cache-dir` in flag lists and layouts |

---

## 13. Answered Question

The owner accepted answer 1 on 2026-12-23. Text and effect of each answer are in the
[decision record](./adr_runner_cache_and_package_data.md#open-questions).

| Answer | Section 14 | C-052 |
|---|---|---|
| 1. Ship compiled files, data directory later (**accepted**) | not built | built |
| 2. Ship compiled files, data directory in 0.7.0 | built, global shape | built |
| 3. Data directory for Python | built, global shape | replaced, see 14.6 |

---

## 14. Data directory: not in 0.7.0

This section is kept for the later 0.7.x that adds the directory. Do not build it before.
Nothing outside this section needs it. The contracts are for the global shape. 14.7 lists what changes
for another one.

```text
metadata.json   "ACME_CACHE_DIR": "${ocx.dataPath}/acme/cache"
ocx env         ACME_CACHE_DIR=/home/me/.ocx/data/acme/cache
```

### 14.1 The token

**C-040 Value.** `${ocx.dataPath}` in `metadata.json` resolves to the absolute path `<data>`, without
a trailing separator. `<data>` is `OCX_DATA_DIR`, else `$OCX_HOME/data`, else `~/.ocx/data`. It works
wherever `${self.installPath}` works, with `:native` and `:posix`, and `$${ocx.dataPath}` stays
literal. With type `default`, a value the user has set wins: `ACME_CACHE_DIR=/x ocx package exec … --
printenv ACME_CACHE_DIR` prints `/x`.

**C-041 One start, one directory.** For one user and one environment, all of these print the same path
for the same package: `ocx exec`, `ocx env`, `ocx shell`, `ocx package exec`, `ocx package env`, an
install link, a toolchain launcher, a deferred tool, a dependency reached through another package, and
the same content under two names. A vendored launcher follows C-048. A tool started by its real path
below `content/` gets no variable at all, as today.

**C-042 `OCX_DATA_DIR`.** Empty counts as unset. These exit 78 (slug `data_dir_invalid`) and name the
variable: a relative path, one with the list separator of the platform, and an existing directory
that belongs to another user or that everybody can write. The check runs when a token is resolved, so
other commands ignore the variable. A vendored launcher checks only the text. There is no config key
and no flag. An absent directory passes, so the page says to choose a parent that only the user can
write.

**C-043 OCX creates nothing.** Starting a tool, `ocx env`, `ocx pull` and `ocx package install` leave
`<data>` absent if it was absent. The tool creates its folder.

**C-044 Publish check.** `ocx package create` and `ocx package push` exit 65 (slug
`template_data_folder_invalid`) unless the token is followed by `/<folder>`:

- `<folder>` has only ASCII letters, digits, `.`, `_`, `-`, and starts with a letter or digit.
- Everything after it is literal text too. A second token in the same value is refused.
- Every segment passes the check for file names that OCX already has
  (`crates/ocx_launch/src/windows_path.rs:26-43`), on every platform. An empty segment is refused.
- A `path` variable with `required: true` may not hold the token, because the directory is missing on
  the first start.

| Refused value | Why |
|---|---|
| `${ocx.dataPath}`, `${ocx.dataPath}x` | no folder |
| `${ocx.dataPath}/${self.env.NAME}`, `${ocx.dataPath}/npm/${self.env.NAME}` | not literal text |
| `${ocx.dataPath}/..`, `${ocx.dataPath}/npm/../../x`, `${ocx.dataPath}//etc` | leaves the folder |
| `${ocx.dataPath}/C:/x`, `${ocx.dataPath}\x`, `${ocx.dataPath}/npm/nul.txt`, `${ocx.dataPath}/npm.` | not a usable name on Windows |

**C-045 Older releases.** `ocx package exec` on 0.6.8 refuses a package with an unknown token, exit
65, even when the command does not use the variable (measured with another unknown token). Commands
that only read accept it, by the token record; that was not run on 0.6.8. In 0.7.0 any other field
below `ocx.` stays an error (65).

**C-046 Clean environment.** `ocx exec --clean -- tool`, where `tool` starts a second OCX launcher:
both resolve the same `<data>`, although the child has no `OCX_DATA_DIR`. The private execution state
gets one more field, handled like the cache directory. The home follows C-058, so a package that sets
`HOME` does not move `<data>`.

**C-047 Open shell.** A shell that OCX composed keeps the value it got until the next composition.
Launchers see a changed `OCX_DATA_DIR` at once.

### 14.2 Vendored launchers

**C-048 Vendored launcher.** Uses `OCX_DATA_DIR`, else the path of C-049. It never looks at `HOME` or
`OCX_HOME`. A record without the token is byte-identical to one written before this change. The
launcher itself changes, so CI builds new ones; each stays below 655,360 bytes.

```console
$ env -i ./tools/l/http --version          # proposed; vendored, no variable set
3.2.4
```

**C-049 The path that cannot be created.** The property, on every platform:

1. The path is absolute and holds no list separator.
2. Creating a directory or file at it, or at any depth below it, fails. This holds for an
   administrator, for root, inside a container, and after the tool has changed every file that it may
   change.
3. The failure takes less than one second with the network cable out.
4. Python with `PYTHONPYCACHEPREFIX` set to it exits 0, prints nothing and writes no `.pyc` file.

On Unix the path is `/dev/null/ocx-data` (measured with Python 3.14.10 on Linux; macOS unverified).
For Windows a test in the acceptance job decides between `\\.\NUL\ocx-data` and a child of `NUL` on
the system drive, run as a user and elevated. A path below a file of the vendored tree is no
candidate, because the tool could replace that file. If neither passes, vendoring a package that uses
the token for a Windows target exits 65.

### 14.3 `ocx clean --data`

**C-050 What goes.** The unit is one folder directly below `$OCX_HOME/data`. A folder stays when the
metadata of any package that remains after this clean names it, compared without regard to letter
case. Everything else goes. Without `--data`, no folder is ever touched.

- "Remains" follows the normal rules of `ocx clean`, `--force` included. A locked tool that is not
  downloaded yet counts as remaining.
- When the metadata of one remaining package is missing or unreadable, no folder is deleted. One
  warning names the package.
- OCX lists the folders that exist and deletes from that list. It never builds a path from text in a
  package.
- Plain files directly below `data/` stay.
- OCX does not know whether a tool is running. The help text says to stop tools first.

**C-051 Where it does not go.** Every row exits 0, and stderr says why.

| Situation | Result | JSON `reason` |
|---|---|---|
| `OCX_DATA_DIR` names another directory | not touched, because other homes may use it | `outside_home` |
| `$OCX_HOME/data` is a link | not touched | `link` |
| Metadata unreadable or with a bad folder name | no folder deleted | `metadata_unusable` |
| A child of `data` is a link | the link is removed, its target is not | — |

JSON: a new `kind`, `data`, in the report of `ocx clean`. `status` is `deleted`, `would_delete`, or
the new `skipped` with a `reason`. The report version stays 2, because new enum values are additive.

**C-053 Folder names are untrusted input.** A foreign tool can push metadata that OCX never saw. So
the cleanup checks each name again with the rules of C-044. One bad name deletes no folder (C-051).
A start does not repeat the check, because the tool runs as the user and could write there anyway.

### 14.4 Security

**The difference to the cache.** A tool may execute what it finds in `<data>`, and OCX has no digest
for it. Measured on Linux with Python 3.14.7 and `PYTHONPYCACHEPREFIX`: the code in one compiled file
below the data directory was replaced and its 16-byte header kept. Python ran the replaced code,
although the package was read-only and unchanged. So jobs of different trust never share it, and an
archive of it is as dangerous as the directory.

**What no shape prevents.** Tools run as the user, without isolation. A bad package can write into the
data of every other package of that user, because the path can be guessed in every shape. The shapes
differ only in how easily two honest packages take the same folder, and how much one cleanup removes.

**Commands in the data directory.** A `PATH` entry such as `${ocx.dataPath}/npm/bin` lets every tool
of the user put a `git` or `node` there, which then wins in every environment with that entry. The
publishing page allows it only for tools whose purpose is to install commands.

**C-055 Who can set the data directory.**

| Attempt | Result | Exists today for every `OCX_*` name |
|---|---|---|
| `OCX_DATA_DIR` in the environment of `ocx` | used | — |
| `OCX_HOME` in the environment of `ocx` | moves the whole home, `data/` with it | — |
| `HOME` set by a project or a package | does not move it (C-058) | no |
| Any `config.toml`, managed or not | there is no key | — |
| `[env]` in the `ocx.toml` of a project | exit 78, names the key | yes, `crates/ocx_project/src/env.rs:113` |
| `ocx exec --env OCX_DATA_DIR=…` | exit 64 | yes, `crates/ocx_cli/src/options/env_override.rs:136` |
| `env` in package metadata, when publishing | exit 65 | yes, `crates/ocx_package/src/metadata/validation.rs:202` |
| `env` in package metadata, at a start | ignored, one warning | yes, `crates/ocx_package_manager/src/composer.rs:571` |

**C-057 OCX does not vouch for the data directory.** A file changed below `<data>` between two starts
causes no message and no other exit code. A job gets a fresh one from an empty home (C-056), or, among
jobs of the same trust, from `OCX_DATA_DIR="$JOB_TEMP/ocx-data"`.

### 14.5 Scenarios and page

- **S-10 Two packages with the same tool.** Both write `${ocx.dataPath}/npm`. A command installed
  through one is found through the other.
- **S-11 Remove a tool and its data.** `ocx package uninstall node:24 && ocx clean --data` removes
  `data/npm` when no other package names `npm`, and keeps it otherwise.
- **S-12 Hostile link.** `data/x` points to `~/Documents`. `ocx clean --data` removes the link only.
- **S-15 Shared data directory, jobs of different trust.** Job A replaces a file in `<data>` that a
  tool executes. Job B starts the tool and runs it. OCX prints nothing. The guide forbids this setup.
- **S-16 Hostile metadata.** A foreign tool pushed a package that names `${ocx.dataPath}/../../.ssh`.
  While it is installed, `ocx clean --data` deletes no folder, prints one warning, and exits 0.
- **C-083 Page** `publishing/writable-data.mdx`, anchors `#choose-a-folder` `#type-default`
  `#commands-on-path` `#older-releases`. It asks for a folder with the name of the tool (`npm`), or
  the package name for private data. It says that no folder is protected from other packages, and that
  a tool should not load code from it when the package can ship that code.

### 14.6 Work and dependencies

One new token body in `ocx_package` and `ocx_launch`, the rendering in `ocx_shim`, new launchers, the
publish check, one state field, `ocx clean --data`, the page. The flag may follow in a later 0.7.x.

The launch record gets no new field, and `SCHEMA_VERSION` stays 1
(`crates/ocx_launch/src/launch.rs:15`): the token stays in the recorded value. No release ever wrote
a record: the file first appears in git on 2026-12-02, and the crate is not in tag v0.6.8 of
2026-11-15. Launchers in the home need no change, because they call `ocx`.

**With answer 3** C-052 is replaced. `crates/ocx_python/src/compose.rs:196` then sets
`PYTHONPYCACHEPREFIX=${ocx.dataPath}/python/pycache` with type `default` and private visibility.

- All apps and the interpreter share one folder. Python files each entry under the full path of its
  source, so two packages with a module of the same name do not mix (measured, Python 3.14.7). Files
  of removed versions stay until the folder goes.
- S-08: the first start writes 6.4 MB, later starts are fast. S-09: every start is a slow first one.

### 14.7 Another shape

Unchanged for every shape: C-042, C-043, C-045 to C-049, C-055, C-057.

**Per package.** `${self.dataPath}` is `<data>/<registry>/<repository>/`. Every way to start a tool
knows the package name, except an install link or an entry point launcher. Their record holds only the
package root (`crates/ocx_package_manager/src/launcher/generate.rs:64-68`), and OCX passes names on
only when a patch source is configured (`crates/ocx_cli/src/command/launcher/exec.rs:74-90`). OCX would
have to store the name of the first install beside the package, always pass names on, and add a path
to vendored records. Even then, content installed as `a/node` and `b/node` has two directories when it
is started by name and one when it is started by link. `ocx clean --data` works per name and must keep
`a/b` when it removes `a`.

**Both.** The sum of the two, in separate subdirectories, or a folder looks like a registry name.

**Adding a shape later.** Going from global to both has little cost: on the older release, which
refuses the new token with exit 65, a folder named after the package does the same job.

---

## Appendix

### References

- [Discussion with the settled decisions](../../.agents/discussions/runner-cache-and-package-write-protection.md)
- [Spelling of durations and sizes][spelling]
- [Writable data for read-only installs](../../.agents/research/runner-cache-and-package-write-protection-writable-data.md)
- [Read-only handling in stores](../../.agents/research/runner-cache-and-package-write-protection-store-modes.md)
- [Read-only home](../../.agents/research/runner-cache-and-package-write-protection-read-only-home.md)
- [Issue 760, shared blob cache](https://github.com/ocx-sh/ocx/issues/760)

[spelling]: ../../.agents/research/runner-cache-and-package-write-protection-duration-size-spelling.md

---

## Approval

| Role | Date | Status |
|---|---|---|
| Owner | 2026-12-23 | Accepted |

---

## Changelog

| Date | Author | Change |
|---|---|---|
| 2026-12-23 | architect worker | Initial design |
| 2026-12-23 | architect worker | Four reviews applied: data directory moved to section 14, C-067 and C-070 removed, C-017, C-034, C-058 and C-077 to C-079 added, C-054 narrowed |
| 2026-12-23 | owner | Accepted, with answer 1 of section 13 |
| 2026-12-23 | code review | C-012, C-017, C-068, C-072 and C-074 corrected; the user config of a nested `ocx` is an open threat |
