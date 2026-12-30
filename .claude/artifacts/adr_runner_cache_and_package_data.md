# ADR: Runner Cache, Data Directory and Read-Only Packages

## Metadata

**Status:** Accepted
**Date:** 2026-12-23
**Deciders:** owner (settled decisions recorded in the discussion), architect worker
**Beads Issue:** N/A
**Related PRD:** N/A
**Tech Strategy Alignment:** Rust 2024, one small new library (`bytesize`), no new service.
Deviations are listed under [Deviations from the constitution](#deviations-from-the-constitution)
**Domain Tags:** data, security, devops
**Supersedes:** none. It amends other records, see [Records it changes](#records-it-changes)
**Superseded By:** N/A
**Contracts and diagrams:** [system_design_runner_cache_and_package_data.md][design]. This record
names a contract by its number (`C-040`) and does not repeat it

## Context

A job on a CI runner has three problems today:

```text
$ ocx --blob-cache-dir /var/cache/ocx package pull …     fills the cache, nothing ever empties it
$ npm install -g typescript                              writes into the installed node package
$ echo x >> ~/.ocx/packages/…/bin/tool                   ok, and every package that shares the file
                                                         is changed; ocx pull does not repair it
```

The second and third line were measured with 0.6.8. The files of a package are hard links into a
shared layer store, so one write reaches every package that links the file.

The parts belong together. A package can only become read-only when its tools no longer need to write
into it. Python shows it: with read-only directories a start takes 465 ms instead of 79 ms, because
the interpreter cannot store compiled files. With another place to write it takes 80 ms, and with
compiled files inside the package 104 ms (all measured).

Another place to write raises a security question. A tool may execute what it finds there, and OCX has
no digest for it. Python ran replaced code from such a directory, although the package was read-only
and unchanged (measured).

0.7.0 is unreleased and is the last release that may break an interface before 1.0. The old cache
names were in no release: the released interface of 0.6.8 has none of them
(`crates/ocx_schema/contract/baseline/`).

The [discussion][discussion] holds the decisions the owner has settled. The owner reopened one of
them, the shape of the data directory, and asked for a security view. That view also reopens where
Python keeps its compiled files (decision D), and with it when a data directory is needed at all.

## Decision Drivers

1. An honest tool cannot change an installed package by accident. On Windows this covers existing
   files only.
2. Several jobs and machines may share one cache. A removed entry costs a download, never an error.
3. Starting a tool stays fast, also the first time in a new home.
4. The cache on a persistent runner does not fill the disk. The home is not covered.
5. Code that runs is covered by a digest wherever that is possible.
6. As little as possible is frozen with 0.7.0.
7. Setup is a few lines in `config.toml`, not a cron job.

## Industry Context & Research

**Research artifacts:** seven files under `.agents/research/`, listed in the
[discussion][discussion]. No new research was done for this record.

- **Read-only installs.** Go marks its module cache read-only, files and directories. Users complained
  that `rm -rf` fails, and Go added `-modcacherw` as an opt-out for the whole machine
  ([golang/go#27161](https://github.com/golang/go/issues/27161),
  [golang/go#31481](https://github.com/golang/go/issues/31481)). The store of Nix is read-only too.
  OSTree has the layout of OCX and names an edit in place as damage to the store.
- **Checking instead of protecting.** pnpm checks a changed store file again before it links it.
- **Retention.** Cargo, Gradle and mise remove entries by the time since they were last used. ccache and
  sccache limit the size. Bazel offers both. The local cache of BuildKit has no limit and grows.
- **Durations.** GitLab accepts `30 days`, `3 mins 4 sec` and `1 month`. Its month has 30 days.
- **Writable data.** Snap and Flatpak give each app its own directory. Both know the name of the app at
  every start, because they start it themselves. A link to an OCX launcher does not.

**Key insight:** Go is the closest match. Its trouble came from deletion, not from protection. So
deletion is part of this decision: one helper, a documented command, and a switch.

## Considered Options

### A. How a cache stays small

::::choice[How does OCX decide what to remove from a cache?]{#cache-retention}
:::option[Rename only]{#o-rename-only value=rename-only effort=S door=two-way}
The settings get their new names and nothing is ever removed.

- Effect: the user writes a cron job that deletes old files.
- Pro: no new behaviour and no race between jobs.
- Con: a persistent runner fills its disk unless somebody notices.
- Cost: names, layout and pages.
- Risk: every user writes the same script, some of them wrong.

```toml {title="config.toml"}
[cache]
dir = "/var/cache/ocx"
# max_age, max_size and prune_interval do not exist
```
:::

:::option[Limits by file time]{#o-mtime-limits value=mtime-limits recommended=true effort=M door=two-way}
Recommended because the file time already travels with the entry, so several machines can share a cache without a common database.

- Effect: two lines of config keep the cache within its age and size.
- Pro: the last use is the time of the file, readable with any tool.
- Con: the time is refreshed at most once a day, so the order within one day is rough.
- Cost: one walk over the cache per interval, a lock, one new command.
- Risk: on a mount that refuses to change file times, an entry looks as old as its download.

```toml {title="config.toml"}
[cache]
dir            = "/var/cache/ocx"
max_age        = "30 days"
max_size       = "20 GB"
prune_interval = "1 day"
```
:::

:::option[Index file]{#o-index-file value=index-file effort=L door=two-way}
A database in the cache directory records every use.

- Effect: the same config, with an exact order of last use.
- Pro: exact, and a prune does not walk the directory.
- Con: every hit writes to one shared file, and a read-only mount cannot.
- Cost: a file format, its versions, its locks and its repair.
- Risk: a database on a network file system can be damaged by several writers.

```toml {title="config.toml"}
[cache]
dir            = "/var/cache/ocx"      # also holds index.db
max_age        = "30 days"
max_size       = "20 GB"
prune_interval = "1 day"
```
:::
::::

:::matrix[Cache retention, weighted]{#cache-retention-matrix for=cache-retention}
| Criterion | Weight | rename-only | mtime-limits | index-file |
|---|---|---|---|---|
| Bounded disk use | 0.30 | 1 | 5 | 5 |
| Safe with several machines | 0.25 | 5 | 4 | 2 |
| Works without extra setup | 0.15 | 1 | 5 | 4 |
| Simplicity | 0.20 | 5 | 4 | 2 |
| Can be changed later | 0.10 | 5 | 4 | 2 |
:::

Pruning through `ocx clean` was rejected. `ocx clean` asks what one home still refers to. A cache is
shared by homes that do not know each other.

### B. Where a tool writes its data

This decision depends on D. The options and the scores below assume that Python ships its compiled
files. Then no package needs a data directory on the day 0.7.0 is released. If Python writes into a
data directory instead, `later` is impossible and the choice is `global`.

::::choice[Which directory does a package get for its data?]{#data-shape}
:::option[Later]{#o-later value=later recommended=true effort=S door=two-way}
Recommended because nothing is frozen before a package needs it, and Python no longer does when its compiled files are shipped.

- Effect: 0.7.0 has no data directory. A later 0.7.x adds one when a package needs it.
- Pro: the first real user decides the shape, and no unchecked code sits outside a package.
- Con: read-only packages take a place away from tools, and 0.7.0 gives none back.
- Cost: none now.
- Risk: a package that uses the later token needs that 0.7.x, and 0.7.0 refuses it with exit 65.

```console {title="proposed"}
$ npm install -g typescript              # permission denied, exit 243
$ export NPM_CONFIG_PREFIX=~/.npm-global # the user names a place
$ npm install -g typescript              # ok, in ~/.npm-global
```
:::

:::option[Per package]{#o-package value=package effort=L door=one-way}
OCX names the directory after the package name that was requested.

- Effect: every package has its own directory, and two names of one package have two.
- Pro: two publishers can never collide by accident.
- Con: a launcher does not know the name of its package, so OCX has to store and forward it.
- Cost: a name beside each package, a field in vendored records, escaping for Windows.
- Risk: the same tool uses two directories when it is started in two ways.

```console {title="proposed"}
# metadata.json: NPM_CONFIG_PREFIX = ${self.dataPath}/npm
$ npm install -g typescript
# ok, in ~/.ocx/data/ghcr.io/acme/node/npm
```
:::

:::option[Global]{#o-global value=global effort=M door=one-way}
All packages see one data directory, and each names its folder inside.

- Effect: one path on every way to start a tool.
- Pro: every launcher can resolve it, and two packages with the same tool can share.
- Con: two unrelated packages can choose the same folder name.
- Cost: one token, one variable, one check when publishing, new launchers.
- Risk: a publisher picks a vague name such as cache, and two tools mix their files.

```console {title="proposed"}
# metadata.json: NPM_CONFIG_PREFIX = ${ocx.dataPath}/npm
$ npm install -g typescript
# ok, in ~/.ocx/data/npm
```
:::

:::option[Both]{#o-both value=both effort=L door=one-way}
OCX offers both tokens and the publisher decides.

- Effect: private data and shared data have separate places.
- Pro: each use gets the shape that fits it.
- Con: all the work of the directory per package, and two rules to explain.
- Cost: the sum of the two options above, and two layouts for the clean command.
- Risk: two tokens are frozen at once, and one of them may turn out to be unused.

```console {title="proposed"}
# metadata.json: ${self.dataPath}/npm or ${ocx.dataPath}/npm
$ npm install -g typescript
# ok, in the place that the publisher chose
```
:::
::::

:::matrix[Data directory, weighted, with compiled files shipped]{#data-shape-matrix for=data-shape}
| Criterion | Weight | later | package | global | both |
|---|---|---|---|---|---|
| Little is frozen with 0.7.0 | 0.30 | 5 | 2 | 3 | 1 |
| Tools have a place to write in 0.7.0 | 0.20 | 2 | 5 | 5 | 5 |
| Same path on every way to start | 0.15 | 5 | 2 | 5 | 2 |
| No unchecked code outside a package | 0.15 | 5 | 2 | 2 | 2 |
| A package that needs it runs on 0.7.0 | 0.10 | 1 | 5 | 5 | 5 |
| Two packages with the same tool can share | 0.05 | 5 | 2 | 5 | 5 |
| No accidental clash between publishers | 0.05 | 5 | 5 | 3 | 4 |
:::

`later` gets full marks where there is nothing that could go wrong yet. It leads `global` by 4.00 to
3.85. That is close: with 0.05 moved from the first to the second criterion, `global` leads.

**The case against `later`.** The owner called this directory important, and with a reason: this
change takes a writing place away, so it should offer another one. Without it a tool that writes into
itself has three ways out, and each one asks somebody to act:

1. The machine lists the package under `writable`.
2. The user sets the variable of the tool, such as `NPM_CONFIG_PREFIX`, to a place in the home.
3. A small config package sets that variable for a team.

**If a data directory comes, now or later, it should be global.** OCX can resolve it at every start
without knowing a package name, and a publisher can still name a private folder. Adding the shape per
package afterwards is cheap; the other way round is not. The name is `${ocx.dataPath}`:
[the token record](./adr_interpolation_token_grammar.md) reserves `self.` for what belongs to the
package that declares it (its decision D4).

**The security view does not decide between the shapes.** All tools run as the same user, without
isolation, so no shape protects one package from another. In every shape OCX cannot check the content,
and jobs of different trust must not share it. Contracts, threats and the other shapes are in
[the design, section 14][design], which is not built in 0.7.0.

### C. How an installed package is protected

::::choice[What stops a tool from changing an installed package?]{#protection}
:::option[Writable]{#o-writable value=writable effort=S door=two-way}
Packages stay writable, as today.

- Effect: every tool that writes into itself keeps working.
- Pro: no change for anybody.
- Con: one write changes every package that shares the file, and nothing repairs it.
- Cost: none.
- Risk: a persistent runner passes the change on to later jobs.

```console {title="Linux"}
$ echo x >> <package>/bin/tool     # ok, shared file changed
$ npm install -g typescript        # ok, package changed
$ rm -rf <package>                 # ok
```
:::

:::option[Read-only files]{#o-read-only-files value=read-only-files effort=S door=two-way}
Files lose their write permission and directories keep it.

- Effect: a file cannot be edited in place, but new files can be added.
- Pro: ordinary deletion keeps working.
- Con: pip and npm still install into the package.
- Cost: one mode change per file.
- Risk: users believe a package is protected when it is not.

```console {title="Linux"}
$ echo x >> <package>/bin/tool     # permission denied
$ npm install -g typescript        # ok, package changed
$ rm -rf <package>                 # ok
```
:::

:::option[Read-only files and directories]{#o-read-only-tree value=read-only-tree recommended=true effort=M door=one-way}
Recommended because it is the only cheap option that keeps pip and npm out of a package on Linux and macOS.

- Effect: a tool gets permission denied for any write into its package.
- Pro: a package is the same on every start, for every job.
- Con: some tools fail until the machine or the user gives them another place.
- Cost: one mode change per file and directory, and a new way to delete.
- Risk: it is no security boundary, and on Windows new files can still be added.

```console {title="Linux"}
$ echo x >> <package>/bin/tool     # permission denied
$ npm install -g typescript        # permission denied, exit 243
$ rm -rf <package>                 # permission denied, ocx clean works
```
:::

:::option[Private copies]{#o-private-copies value=private-copies effort=M door=two-way}
Every package gets its own writable files instead of links.

- Effect: a tool can still change its own package, but no other one.
- Pro: every tool keeps working and damage stays in one package.
- Con: packages no longer share disk space.
- Cost: the full unpacked size for each package, on every install.
- Risk: a changed package is still used by all later jobs.

```console {title="Linux"}
$ echo x >> <package>/bin/tool     # ok, this package changed
$ npm install -g typescript        # ok, this package changed
$ rm -rf <package>                 # ok
```
:::

:::option[Detect changes]{#o-detect value=detect effort=M door=two-way}
OCX compares the installed files with what it installed and repairs a change.

- Effect: a tool can write, and the next start or pull puts the package back.
- Pro: ordinary deletion works, and no permission changes.
- Con: what a user installed with npm is gone after the next check.
- Cost: a list of files per package, and a check of every file at every start.
- Risk: between the write and the check, every job runs the changed file.

```console {title="Linux"}
$ echo x >> <package>/bin/tool     # ok, shared file changed
$ npm install -g typescript        # ok, removed by the next check
$ rm -rf <package>                 # ok
```
:::
::::

:::matrix[Protection, weighted]{#protection-matrix for=protection}
| Criterion | Weight | writable | read-only-files | read-only-tree | private-copies | detect |
|---|---|---|---|---|---|---|
| An honest tool cannot change its package | 0.35 | 1 | 2 | 5 | 2 | 2 |
| Damage does not spread to other packages | 0.20 | 1 | 5 | 5 | 5 | 3 |
| Tools that write into themselves keep working | 0.15 | 5 | 3 | 2 | 5 | 4 |
| Start latency | 0.10 | 5 | 5 | 2 | 5 | 1 |
| Disk and install time | 0.10 | 5 | 4 | 4 | 1 | 5 |
| Ordinary deletion tools work | 0.10 | 5 | 5 | 2 | 5 | 5 |
:::

The result rests on the first weight. With the first and the third weight swapped, private copies win
with 4.15 against 3.25. The first weight follows from what the owner settled: a tool cannot change an
installed package.

The low latency score of the chosen option comes from Python interpreters without compiled files
(465 ms instead of 79 ms). Decision D removes that for new versions.

Two effects are easy to miss. `pip install` does not fail in a read-only interpreter. It installs into
`~/.local` (measured), which survives the job on a persistent runner. And `npm install -g` fails for
every Node package that is published today.

### D. Where the compiled files of Python live

The owner chose the data directory before the security question came up. So it is an option here and
not a settled item. All times are for httpie, measured by hand.

::::choice[Where do the compiled files of a Python app live?]{#python-bytecode}
:::option[Nowhere]{#o-no-bytecode value=no-bytecode effort=S door=two-way}
Python compiles every module again on each start, as app packages do today.

- Effect: every start takes about 860 ms, and nothing is written.
- Pro: only code from the package runs.
- Con: four to five times slower than with stored files.
- Cost: none.
- Risk: users see OCX as the reason for a slow tool.

```console {title="httpie, measured by hand"}
$ http --version      # first start  901 ms
$ http --version      # later        856 ms
# download 3.5 MB, nothing written, runs on 0.6.x
```
:::

:::option[Data directory]{#o-prefix value=prefix effort=M door=one-way}
Python writes compiled files into the data directory on the first start and reads them later.

- Effect: the first start is slow, later ones are fast, and a fresh job starts slow again.
- Pro: packages stay small and publishers do nothing.
- Con: Python executes files that no digest covers, and the package needs 0.7.0.
- Cost: the token in every app package, and files of old versions stay behind.
- Risk: whoever can write to that directory can change what a read-only package runs.

```console {title="httpie, measured by hand"}
$ http --version      # first start  933 ms, writes 6.4 MB
$ http --version      # later        191 ms
# download 3.5 MB, exit 65 on 0.6.x
```
:::

:::option[Shipped in the package]{#o-shipped value=shipped recommended=true effort=M door=two-way}
Recommended because the digest of the package covers the code that runs, and it is the only option with a fast first start.

- Effect: every start is fast, also the first one in a fresh job and in a Bazel action.
- Pro: read-only, needs no data directory, and apps keep starting on 0.6.x.
- Con: the download grows from 3.5 to 8.4 MB, unpacked from 19.8 to 38.0 MB.
- Cost: a compile step for apps and for interpreters, with the matching Python version.
- Risk: a compiled file can differ from its source, and nobody reads compiled files in a review.

```console {title="httpie, measured by hand"}
$ http --version      # first start  218 ms
$ http --version      # later        186 ms
# download 8.4 MB, nothing written, runs on 0.6.x
```
:::
::::

:::matrix[Compiled Python files, weighted]{#python-bytecode-matrix for=python-bytecode}
| Criterion | Weight | no-bytecode | prefix | shipped |
|---|---|---|---|---|
| Code that runs is covered by a digest | 0.30 | 5 | 2 | 5 |
| Later starts are fast | 0.20 | 1 | 5 | 5 |
| First start is fast | 0.15 | 2 | 2 | 5 |
| Package size | 0.15 | 5 | 5 | 2 |
| Works on 0.6.x and in a Bazel action | 0.10 | 5 | 1 | 5 |
| Effort for the publisher | 0.10 | 5 | 4 | 2 |
:::

- **Both packages need them.** The times hold when the app and its interpreter have compiled files. An
  app pins its interpreter by digest, so an interpreter release has to come first.
- **Sharing stays.** The compiled files of an app are one more layer. The wheel layers do not change,
  so apps and Python versions still share them. Only the last layer depends on the Python version.
- **The result can be checked.** Two compile runs of the standard library gave the same bytes, 655 of
  655 files (measured with one build of Python 3.14.7). So anybody can compile again and compare.
- **The interpreter gains too:** 104 ms per start instead of 465 ms when read-only. The standard
  library grows from 6.1 to 11.1 MB as a download (measured).

## Decision Outcome

| Decision | Chosen | In one line |
|---|---|---|
| A | `mtime-limits` | Two lines of config bound the cache, with no shared database |
| B | `later` | No user on day one, so nothing to freeze |
| C | `read-only-tree` | The only cheap option that stops pip and npm on Linux and macOS |
| D | `shipped` | The digest covers the code that runs, and the first start is fast |

- **A.** Prunes run after an install, at most once per interval. A failed one never fails a pull
  (C-023, C-024). A prune refuses a directory that may be a home or an export (C-034).
- **C.** The time of the install decides, not the time of publishing (C-061). Installed content stays
  as it is until it is removed and installed again (C-062, C-068). `[packages] read_only = false`
  turns protection off for a machine and brings the risk of today back (C-077).
- **D.** The metadata of an app stays as it is. Only its content grows (C-052).

### Changes to settled items

| Settled item | Result | Reason |
|---|---|---|
| A tool "has a place of its own to write to" | Not in 0.7.0 | Option B. No package needs it yet |
| `${self.dataPath}`, named after the package | Reopened by the owner. If it comes: `${ocx.dataPath}`, global | Design section 14.7: a launcher does not know the name |
| `ocx clean --data` | If it comes: only below `$OCX_HOME/data`, never in a directory set by `OCX_DATA_DIR` | One home cannot see what other homes use |
| First user is Python, with `PYTHONPYCACHEPREFIX`; compiled files in packages are not a goal | Departed, accepted by the owner | Option D. Replaced code in such a directory ran (measured) |
| "A tool cannot change an installed package" | True for accidents by honest tools. The owner of the files can change modes and can rename `content/`. On Windows pip and npm still install into the package | Files belong to the user who runs the tool |
| "New installs only" | OCX never converts a package, but a file it shares with a new install becomes read-only everywhere (C-063) | A mode belongs to the file, not to the link (measured) |
| `writable` is the opt-out | A second key, `read_only`, for the whole machine | `rm -rf` on a home fails otherwise, and runners do that |
| Every cache entry is checked on read | Only the bytes of blobs. Lists of signatures are not, so they are only hints (C-017) | `crates/ocx_oci/src/blob_lookup/markers.rs:113` |
| A removed entry is "never an error" | One exception: a job with `--offline` (C-028) | The job forbids the download |
| Interval values of today keep their meaning | One exception: values above 64 bits are refused, today they are capped | `crates/ocx_config/src/refresh.rs:118` |

The other settled items are designed as written.

### Quantified impact

| Metric | Before | After | State |
|---|---|---|---|
| First start of a Python app (httpie) | 901 ms | 218 ms | measured by hand |
| Later starts | 856 ms | 186 ms | measured by hand |
| Download of that app | 3.5 MB | 8.4 MB | measured by hand |
| Published interpreter without compiled files | 79 ms | 465 ms, until a newer version is used | measured by hand |
| Cache size after a finished prune | unbounded | at most `max_size` | by design |
| Install time, and a prune of 20 GB | — | one mode change per file, one walk | unmeasured |

### Consequences

**Positive:**

- A package has the same content on every start and in every job, unless somebody sets out to change it.
- Python apps start faster, from the first start on, and run code that a digest covers.
- A runner needs four lines of config, and no cron job.
- Durations and sizes are read the same way in every setting and flag.

**Negative:**

- `npm install -g`, `corepack enable` and similar tools fail until one of the three ways out is taken.
- `rm -rf` on a package or a home fails. `ocx clean` works, and one command removes a home (C-078).
- Files copied out with `cp -r` are read-only.
- Published interpreter packages have no compiled files. Installed by 0.7.0, they start in 465 ms
  instead of 79 ms. So versions with compiled files should be published first.
- Python apps are about twice as large.
- A package that needs a data directory later will not start on 0.7.0.

**Risks:** listed with mitigations in [the design, section 11][design]. The largest one is a popular
tool that writes into itself.

## Interface changes

Command output below is proposed. Nothing was run.

::::interface-change[Cache configuration]{#ic-cache-config surface=config-keys kind=changed compat=compatible option=mtime-limits}
| Before | After |
|---|---|
| `[blobs] cache_dir` | `[cache] dir` |
| — | `[cache] max_age`, `max_size`, `prune_interval` |

The old key was in no release.

:::example[Development builds]{#ex-cache-config-before mode=pseudo shape=config side=before}
```toml
[blobs]
cache_dir = "/var/cache/ocx"
```
:::

:::example[Cache with limits]{#ex-cache-config-after mode=pseudo shape=config side=after}
```toml
[cache]
dir            = "/var/cache/ocx"
max_age        = "30 days"
max_size       = "20 GB"
prune_interval = "1 day"
```
:::
::::

::::interface-change[Cache flag and variable]{#ic-cache-flag-env surface=cli-flags kind=changed compat=compatible option=mtime-limits}
| Before | After |
|---|---|
| `--blob-cache-dir` | `--cache-dir` |
| `OCX_BLOB_CACHE_DIR` | `OCX_CACHE_DIR` |
| `<dir>/<registry>/` | `<dir>/blobs/<registry>/` |
| `blob_cache_dir` in the report of `ocx shell state` | `cache_dir` |

:::example[Old flag]{#ex-cache-flag-before mode=pseudo shape=cli side=before}
```console
$ ocx --blob-cache-dir /c package pull node:24
```
:::

:::example[New flag]{#ex-cache-flag-after mode=pseudo shape=cli side=after}
```console
$ ocx --cache-dir /c package pull node:24
$ ls /c
blobs  ocx-cache.json
```
:::
::::

::::interface-change[ocx cache prune]{#ic-cache-prune surface=cli-json kind=added compat=compatible option=mtime-limits}
A new command at the level `experimental`. Its report has a new root (C-026).

:::example[Prune by size]{#ex-cache-prune mode=pseudo shape=cli side=only}
```console
$ ocx cache prune --max-size 2GB
Type  Status   Size     Last Used             Path
blob  deleted  412 MB   2026-11-02T08:14:00Z  /var/cache/ocx/blobs/ghcr.io/sha256/ab/<hex>
```
:::
::::

::::interface-change[Value formats]{#ic-value-formats surface=config-keys kind=changed compat=compatible option=mtime-limits}
Applies to `update.interval`, `managed.interval`, `OCX_UPDATE_CHECK_INTERVAL`,
`ocx config update --pause` and `ocx index sign --expires-in`. Every value of today keeps its meaning,
except values above 64 bits, which are refused instead of capped (C-007).

:::example[Interval today]{#ex-value-before mode=pseudo shape=config side=before}
```toml
[update]
interval = "1d"
```
:::

:::example[Interval after]{#ex-value-after mode=pseudo shape=config side=after}
```toml
[update]
interval = "1 day"      # "1d" stays valid
```
:::
::::

::::interface-change[Read-only packages]{#ic-read-only-install surface=installed-files kind=changed compat=breaking option=read-only-tree}
Files and directories of a package lose their write permission when it is installed.

:::example[Write into a package today]{#ex-read-only-before mode=pseudo shape=cli side=before}
```console
$ echo x >> ~/.ocx/packages/<path>/content/bin/tool
$ echo $?
0
```
:::

:::example[Write into a package after]{#ex-read-only-after mode=pseudo shape=cli side=after}
```console
$ echo x >> ~/.ocx/packages/<path>/content/bin/tool
permission denied: <path>/content/bin/tool
```
:::
::::

::::interface-change[Opt-outs of the machine owner]{#ic-packages-writable surface=config-keys kind=added compat=compatible option=read-only-tree}
A package under `writable` gets its own copy of every file. `read_only = false` installs everything as
today. Both count from the next install on.

:::example[Exempt one package, or all]{#ex-packages-writable mode=pseudo shape=config side=only}
```toml
[packages]
writable  = ["ghcr.io/acme/flutter"]
read_only = false
```
:::
::::

::::interface-change[Python app packages]{#ic-python-composer surface=installed-files kind=changed compat=compatible option=shipped}
Newly composed apps hold compiled files. Their metadata does not change, and they start on 0.6.x.

:::example[Composed today]{#ex-python-before mode=pseudo shape=cli side=before}
```console
$ find <package>/content -name '*.pyc'
$
```
:::

:::example[Composed after]{#ex-python-after mode=pseudo shape=cli side=after}
```console
$ find <package>/content -name '*.pyc'
<package>/content/lib/site-packages/httpie/__pycache__/core.cpython-314.pyc
```
:::
::::

::::interface-change[Data path token, not in 0.7.0]{#ic-data-token surface=package-metadata kind=added compat=compatible option=global}
New token `${ocx.dataPath}`, new variable `OCX_DATA_DIR`, and the flag `ocx clean --data`. A release
without the token refuses to start a package that uses it, exit 65.

:::example[Package metadata]{#ex-data-token mode=pseudo shape=config side=only}
```json
{
  "key": "ACME_CACHE_DIR",
  "type": "default",
  "value": "${ocx.dataPath}/acme/cache"
}
```
:::
::::

:::not-verified{#nv-1}
- No code of this record exists. Every example is a sketch, not a run.
- Windows: the read-only attribute on shared files, removing an entry that is being read, removing a home, and junctions.
- macOS: modes after an install, and protection after code signing.
- Time to protect a large package and time to prune a cache of 20 GB.
- Network file systems, their locks, and runners with different user IDs that share one cache.
- The command that removes a home as a whole. That write permission on directories is enough was measured on one package.
- Shipped compiled files in a package that OCX composed and installed. The times were measured by hand, and equal bytes with one build of Python only.
- That a release before 0.7.0 refuses a managed config with the interval written as "1 day". This follows from its code.
- If the data directory is chosen: the path that cannot be created on Windows and macOS, and the size of the launchers after the change.
:::

## Non-Functional Requirements

Details and states are in [the design, section 8][design].

| Axis | Requirement |
|---|---|
| Scalability | Several machines share one cache. One of them prunes at a time (C-024) |
| Availability | A cache problem never fails an online pull (C-012, C-023) |
| Latency | No start prunes, converts or checks files. A prune inside a pull stops after 10 s |
| Security | No repository names a path. Blobs are checked on every read. Protection is against accidents only (section 5.7) |
| Cost | A `writable` package costs its full size on disk. Python downloads are about twice as large |
| Operability | Every refusal names the setting. One switch turns protection off (C-077) |

## Technical Details

Diagrams, contracts, scenarios, data model and threats are in the [system design][design]:

| Topic | Where |
|---|---|
| Value formats | C-001 to C-009 |
| Cache layout, precedence, tiers, trust | C-010 to C-017 |
| Pruning | C-020 to C-034, see the [amendment of 2026-12-29](#amendment-2026-12-29-cache-limits-read-only-caches-and-network-drives) |
| Compiled Python files | C-052 |
| Links, the home of a child, what jobs may share | C-054, C-056, C-058, section 7.1 |
| Read-only packages, removal, switch | C-060 to C-079 |
| Pages | C-080 to C-082 |
| Data directory, not in 0.7.0 | section 14 |

**The home of a nested `ocx` (C-058).** Today a package or a project can move it by setting `HOME`,
when `OCX_HOME` is unset (`crates/ocx_config/src/exec_state/policy.rs:109`). It then also picks the
config of that `ocx`, and with it the new `[cache]` and `[packages]` keys. So this record closes that
way. It is part of [ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801).

### How final each surface is

| Surface | Door | Why |
|---|---|---|
| Read-only packages as the default | One-way after 0.7.0 | Tools and jobs will depend on it. The code can go back, the promise is public |
| `[cache]`, `[packages]`, `--cache-dir`, `OCX_CACHE_DIR` | One-way after 0.7.0 | Stable names break next at 1.0 |
| Value formats | One-way | A spelling that is accepted once stays accepted. So doubtful ones are refused now |
| Layout `<cache>/blobs/` and `ocx-cache.json` | One-way after 0.7.0 | Filled caches live on runners |
| `ocx cache prune`, pruning rules | Two-way | `experimental`, and an entry can always be downloaded again |
| Compiled files in Python packages | Two-way | The next version of a package can change it |
| `${ocx.dataPath}`, `OCX_DATA_DIR`, if chosen | One-way | Published packages carry the token |

### Records it changes

| Record | What changes |
|---|---|
| [adr_package_export_import.md](./adr_package_export_import.md) | **Amended.** The names of the writable cache, and its layout one level down. "Nothing prunes" ends for the cache and stays true for exports. Concurrent eviction and cleanup of abandoned files leave its list of things not guaranteed. Network file systems and several user IDs stay on it, in [ocx-sh/ocx#760](https://github.com/ocx-sh/ocx/issues/760) |
| [adr_vendor_rules_ocx_remote_execution.md](./adr_vendor_rules_ocx_remote_execution.md) | **Amended.** Copies get owner write permission back, because the source files are read-only now. The usage line has the new flag name |
| [adr_interface_freeze.md](./adr_interface_freeze.md) | No conflict. New names follow its rules R1 to R12. Pin K5 keeps `kind` "in 12 report types"; the report of `ocx cache prune` makes that 13 |
| [adr_interpolation_token_grammar.md](./adr_interpolation_token_grammar.md) | **Only with a data directory.** `ocx.dataPath` becomes the fifth recognised body of D3. `${ocx.version}` stays an error (65) |
| [adr_entrypoint_args_interpolation.md](./adr_entrypoint_args_interpolation.md) | **Only with a data directory.** It rejected an option because OCX had no writable directory to offer. Its decision stays |
| [adr_unified_launcher.md](./adr_unified_launcher.md) | **Only with a data directory.** One more token in a `direct` record. Record version and fields stay |

### Deviations from the constitution

| Rule | Deviation | Why it is right here |
|---|---|---|
| Locks live in a central `locks/` root, never beside the data (`arch-principles.md`) | The lock and the time of the last prune are in `ocx-cache.json` in the cache directory | Homes and machines that share a cache have only this directory in common. The lock protects no data: without it, or with a damaged time, one more prune runs |
| The cache "holds only blobs" (`crates/ocx_oci/src/blob_lookup/writer.rs:328`) | The same file | It sits beside `blobs/`, so the blob tree still holds only blobs |
| Do not own code outside the domain | An own parser for durations, about 25 lines, and stricter checks in front of the size library | `jiff` refuses decimal days, joining words, capitals and free order. `bytesize` caps an overflow silently. The tables of the research are the test |
| A key whose value shape changes ships under a new tag (`crates/ocx_config/src/lib.rs:87-89`) | `managed.interval` keeps its name and accepts more spellings | The old spellings keep working. The page on value formats says to write `1d` in a fleet config while releases before 0.7.0 read it |

## Implementation Plan

Order and reasons, not tasks. Every phase leaves the tree usable.

1. [ ] One helper for deletion, and the lint that forbids going around it.
2. [ ] Read-only packages, both `[packages]` keys, the home of a child, the troubleshooting page.
3. [ ] New cache names and layout, the mark of the cache, the runner guide.
4. [ ] Compiled files in Python packages, interpreters first.
5. [ ] Value formats, limits, `ocx cache prune`.
6. [ ] Data directory, in a later 0.7.x, when the first package needs it.

**Must be in 0.7.0:** phases 1 to 3. They change a default or a name.
**Should be out before 0.7.0:** phase 4 for the interpreter packages. It is not part of the binary.
**Can follow in 0.7.x:** phase 5. It only adds. Until then A is "rename only".
**Phase 6** is not planned now. It starts with the first package that needs it.
**Not part of this record:** a command that finds and restores changed files of installed packages,
for a later 0.7.x: [ocx-sh/ocx#885](https://github.com/ocx-sh/ocx/issues/885). Read-only does not cover packages installed
before 0.7.0, writable packages or disk errors.

Consumers that move with it: `rules_ocx` (one test), `ocx-sdk-python` and the generated SDK files,
`ocx-mirror` (a compile step in place of its branch for the Python cache prefix), the mirror
repositories for [Python](https://github.com/ocx-contrib/mirror-astral-sh/pull/17) and Node, and
`setup-ocx`, which caches unpacked packages today. The drafts that exist there use `${self.dataPath}`
and must change to shipped compiled files.

## Validation

- [ ] The tables of 77 durations and 29 sizes, and the rows added in C-001 to C-004, pass for config,
      flag and variable.
- [ ] Ten parallel pulls into one empty cache, and a pull against a running prune, all exit 0.
- [ ] `ocx cache prune` deletes nothing in a home, a `[blobs] dirs` entry or an export (C-034).
- [ ] A cache with a changed blob, an unreadable entry and a planted "complete" mark: the pull works,
      and `ocx package copy` copies every signature (S-14).
- [ ] `pip install` and `npm install -g` leave a package unchanged on Linux and macOS.
- [ ] Every removal of C-073 exits 0 on Linux, macOS and Windows. The command of C-078 removes a home
      and nothing outside it.
- [ ] A link in a package to a file outside: the target keeps its mode and content (C-054, C-079).
- [ ] The lint for deletion is shown red with a planted call, and green without it.
- [ ] A project that sets `HOME` does not change the home of a nested `ocx` (S-17).
- [ ] Install and prune times are measured and entered above.
- [ ] A composed Python app starts from shipped compiled files and writes nothing (C-052). Two compile
      runs are compared byte for byte.
- [ ] Security review of deletion below the cache directory and the home.
- [ ] If phase 6 is built: the contracts of design section 14, the Windows test of C-049 first.

## Open Questions

None. The last one was: where do the compiled files of Python live, and does 0.7.0 get a data
directory? The owner accepted answer 1 on 2026-12-23.

1. **Chosen: ship compiled files, data directory later.** `http --version` takes 218 ms, then 186 ms,
   and the download is 8.4 MB. `npm install -g` fails until somebody names another place. Nothing
   about data is frozen. A package that uses the token later needs that 0.7.x; 0.7.0 refuses it with
   exit 65.
2. **Not chosen: ship compiled files, data directory already in 0.7.0.** It would freeze the token,
   `OCX_DATA_DIR` and the layout before a package uses them.
3. **Not chosen: data directory for Python, smaller packages.** The first start in every new home
   takes 933 ms, new app releases do not start on 0.6.x, and code runs that no digest covers.

## Links

- [System design][design]
- [Discussion][discussion]
- [Issue 760, shared blob cache](https://github.com/ocx-sh/ocx/issues/760)
- [Issue 885, check installed packages for changed files](https://github.com/ocx-sh/ocx/issues/885)
- [Issue 801, package rows that steer which config a nested ocx reads](https://github.com/ocx-sh/ocx/issues/801)

[design]: ./system_design_runner_cache_and_package_data.md
[discussion]: ../../.agents/discussions/runner-cache-and-package-write-protection.md

---

## Changelog

| Date | Author | Change |
|------|--------|--------|
| 2026-12-23 | architect worker | Initial draft |
| 2026-12-23 | architect worker | Four reviews applied: data directory later by default, one open question, protection claims narrowed, machine switch and removal command added, conversion of installed packages dropped |
| 2026-12-23 | owner | Accepted, with answer 1: compiled files shipped, data directory later |
| 2026-12-23 | owner | Check of installed files comes later, as issue 885 |
| 2026-12-29 | orchestrator | Amendment proposed: cache limits, read-only caches and network drives. Reviewed once against design and code |
| 2026-12-29 | owner | Amendment accepted: own key, no default limit. C-037 added at the owner's request, not reviewed |

---

## Amendment 2026-12-29: Cache limits, read-only caches and network drives

**Status of this amendment:** Accepted on 2026-12-29. Where it differs from the text above, it is in force.

It changes the contracts C-012, C-021, C-022, C-024, C-026, C-027, C-028, C-030 and C-033 of the
[design][design]. It adds C-035 to C-037. Decision A stays: limits by file time. The draft plan for
phase 5 follows it. No code of phase 5 exists. Prior art is in the
[research of 2026-12-29](../../.agents/research/cache-limits-interface-prior-art.md).

**Why.** Four things came up while phase 5 was planned:

1. A machine that may only read the cache gets a warning that says the cache "cannot be used". That is
   wrong, and a wanted setup looks the same as a mistake.
2. The report of a prune does not say how large the cache is.
3. A lock on a network drive can hang, also when the caller asked not to wait. Cargo skips its locks
   on NFS for this reason.
4. A cached layer that cannot be read to its end counts as damaged. OCX then removes the good entry
   for everybody (from reading the code, not from a run).

### Questions for the owner

Answered on 2026-12-29: the own key, and no limit.

::::choice[How does a machine say that it only reads the cache?]{#cache-read-only}
:::option[Own key]{#o-read-only-key value=read-only-key recommended=true effort=S door=one-way}
Recommended because a wanted read-only cache becomes silent, and without the key an unwritable cache still warns.

- Effect: with the key, a blob that is not in the cache is downloaded without a warning.
- Pro: ccache, sccache, GitLab and pnpm have such a setting too.
- Con: one more stable key that stays until 1.0. A job that should fill the cache and has the key by mistake says nothing.
- Cost: one boolean, its schema and its page.

```toml {title="config.toml"}
[cache]
dir       = "/mnt/ocx-cache"
read_only = true
```
:::

:::option[Better warning only]{#o-read-only-warning value=read-only-warning effort=S door=two-way}
The warning says what happens, and there is no setting.

- Effect: each job that misses a blob prints one line about the read-only cache.
- Pro: nothing new is frozen. The key can still come in a later 0.7.x, but 0.7.0 would ignore it and write.
- Con: every such job warns although nothing is wrong.
- Cost: one message.

```toml {title="config.toml"}
[cache]
dir = "/mnt/ocx-cache"
# read_only does not exist
```
:::
::::

The key says what this machine does. `[packages] read_only` says how installed files are protected.
Naming the directory under `[blobs] dirs` is silent already. It is not a replacement: OCX believes the
list of signatures it finds there, and does not believe the one in a cache (C-017).

::::choice[Does a cache have a limit when nobody sets one?]{#cache-default-limit}
:::option[No limit]{#o-no-default value=no-default recommended=true effort=S door=one-way}
Recommended because the directory is shared, and one machine without settings must not delete what the others need.

- Effect: as accepted on 2026-12-23. The cache grows until somebody sets a limit.
- Pro: nothing disappears without a line in a config file. uv, npm and pnpm do the same.
- Con: a persistent runner fills its disk when its owner skips the guide. A default cannot be added before 1.0, because it would delete entries on existing machines.
- Cost: none.

```toml {title="config.toml"}
[cache]
dir = "/var/cache/ocx"
# keeps everything
```
:::

:::option[90 days unused]{#o-default-age value=default-age effort=S door=one-way}
OCX removes what nobody used for 90 days, unless told otherwise.

- Effect: a cache cleans itself without a setting.
- Pro: common elsewhere. Unused entries go after 5 days in Go, 30 in mise, 7 to 30 in Gradle and 3 months in Cargo. ccache (5 GiB) and sccache (10 GB) limit the size.
- Con: entries that only read-only machines use go after 90 days, and an offline job then fails.
- Cost: one more value to turn the limit off.

```toml {title="config.toml"}
[cache]
dir = "/var/cache/ocx"
# max_age is "90 days"
```
:::
::::

### Changed contracts

**C-012, addition.** What happens to an entry of the cache that cannot be used. Each case is one warning
and a miss, and the pull goes on with the registry.

| Problem | The entry |
|---|---|
| The bytes do not match the digest, a file that is too short included | is removed, as today |
| A read error, also in the middle of a layer, or a stale file handle on a network drive | stays. Today a layer is removed |
| A link, or a file longer than expected | stays, as today |

Nothing changes for `[blobs] dirs`.

**C-021, addition.** The age counts from the last use, not from the download. Help text and page say
so for `max_age` and `--max-age`. A machine that cannot write to the cache cannot record a use. So an
entry that only such machines use goes when `max_age` has passed since its download. The guide says to
use `max_size` alone when most machines only read. Where `--dry-run` cannot write, it takes the time
from the clock of this machine and says so on stderr.

**C-022, addition.** Directly before it removes an entry, a prune opens the file again and reads its
time from the open file. An entry that was used since the listing stays. Test: a second client uses an
entry after the listing and before the removal.

**C-024, change.** The lock stays on `ocx-cache.json`. The file is opened for writing, because NFS
grants the lock only then, and opening it never creates it. It is read and written through the handle
that holds the lock, and is never replaced by a rename.

| Situation | Prune after a pull | `ocx cache prune` |
|---|---|---|
| The request for the lock does not return within 5 s | skips with one warning | goes on waiting, exit 75 after 60 s |
| The file is there, but the lock of another process blocks reading it (SMB, Windows) | as a held lock, without the warning for an overdue prune | as a held lock |

A request that hangs never keeps the process alive. It runs on a thread of its own, outside the async
runtime, because the runtime waits for its own threads at the end. Test: the lock request hangs, and
`ocx` exits.

**C-026, change.** The report has two more fields at its root. They describe the entries of C-020 after
the run, or for `--dry-run` as they would be. Entries that could not be removed count, temporary files
do not. Without a directory both are 0. They are there without a limit too, so
`ocx cache prune --dry-run` answers how large the cache is.

```json
{
  "schema_version": 1,
  "items": [],
  "remaining_count": 1204,
  "remaining_bytes": 19600000000
}
```

The plain output prints the same as one line on stderr after the table. What was freed is the sum of
the rows with the status `deleted`.

**C-027, change.** One more row, and an order. The first match decides:

| Order | Situation | Code |
|---|---|---|
| 1 | Invalid flag value | 64 |
| 2 | No cache directory set | 78 |
| 3 | `read_only = true`, not for `--dry-run` | 81 |
| 4 | Invalid limit in config | 78 |
| 5 | The directory or its `blobs/` does not exist | 0 |
| 6 | Refused directory (C-034), also for `--dry-run` | 78 |
| 7 | `ocx-cache.json` cannot be opened for writing, not for `--dry-run` | 77 without permission, else 74 |
| 8 | Lock held for 60 s | 75 |

**C-028, change.** The row for Linux and macOS holds for local disks. New row:

| Moment | What the other job sees |
|---|---|
| While it reads, on a network drive | the right bytes, or a read error that counts as a miss (C-012). Online exit 0, with `--offline` as in the last row |

**C-030, replaced.** A cache that cannot be written, without `read_only`:

| Command | Result |
|---|---|
| Pull, blob is in the cache | used, no message |
| Pull, blob is not in the cache | downloaded, one warning, exit 0 |
| Prune after a pull | skips silently |
| `ocx cache prune` | exit 77 without permission, 74 on a read-only mount. No report, nothing removed |
| `ocx cache prune --dry-run` | works |

The warning says that new blobs are not kept, and names the reason. It no longer says that the cache
cannot be used.

**C-033, addition.** Three slugs: `cache_read_only` (81), `cache_lock_denied` (77) and `cache_lock_io`
(74). The last two are row 7 of C-027.

**C-035 `[cache] read_only`, new.** A boolean, `false` by default. The higher config file wins, and a
project file with it is refused, like the other keys of the section (C-013). With `true`:

- OCX writes nothing below the directory: no blob, no mark, no time of use, no removal of a bad entry.
- A blob that is not in the cache is downloaded without a warning. A damaged entry still warns.
- When `<dir>/blobs` does not exist, one warning names it. So a missing mount or a wrong path shows.
- No prune runs after a pull. `ocx cache prune` exits 81, and `--dry-run` works.
- It counts for the directory in use, also when that comes from `--cache-dir` or `OCX_CACHE_DIR`. The
  limits do the same.
- It is not a protection against a job that writes the files itself. The permissions of the directory
  or a read-only mount are.

**C-036 One directory, several machines, new.** Limits belong to the machine that prunes, not to the
directory. So the smallest limit of all machines wins. The guide says to set limits on one machine and
to leave them out on the others.

**Network drives.** The guide promises only what a test shows. Expected after the tests: NFS 4, NFS 3
and SMB on Linux. When two machines do not see each other's locks (NFS with `nolock`), pulls stay
correct and two prunes may run at once (C-024). OCX bounds only the wait for the lock. A server that
does not answer can still make a pull or a prune wait without an end, and the guide says so.

**C-037 Shared parts for a later `ocx clean`, new.** The owner asked for them, so that the home can get
the same limits later ([ocx-sh/ocx#50](https://github.com/ocx-sh/ocx/issues/50)). Names are proposals.

```rust
// ocx_util: no knowledge of a cache or a home, no file access
struct RetentionPolicy { max_age: Option<Duration>, max_size: Option<u64> }
fn select(candidates, policy, now) -> what goes, in the order of C-022

// ocx_config: flattened into [cache], later into the table of the home
struct RetentionConfig { max_age, max_size, prune_interval }

// ocx_cli: flattened into `ocx cache prune`, later into `ocx clean`
struct RetentionArgs { --max-age, --max-size }
```

- The caller decides what may go. The cache passes every entry. The home may pass only what no install
  and no registered project needs.
- Not shared: the lock, recording the last use, and the deletion itself. The home has its own.
- Without a limit `select` returns nothing. `ocx clean` without a limit keeps its meaning of today.
- The flattening is not visible. The config schema shows the keys in `[cache]`, with the
  definitions of C-009, and a wrong value still names file, key and value (C-032). Both are tested,
  because no config table is flattened today.
- The name of the table for the home is open. It is decided with issue 50 and only adds to 0.7.0.

### Not taken

| Idea | Why not |
|---|---|
| `min_free`, keep an amount of disk free | Other programs change the free space, so the cache could empty itself for their files. Can be added later |
| Another name for `max_age` | Bazel uses the same name with the same meaning. The help text says "since last use" |
| A variable or flag for `read_only` | Nobody asked for it. Can be added later |
| `ocx cache size` | `ocx cache prune --dry-run` answers it |
| A second file for the lock | The mark file is enough when it is never replaced |

### Interface of this amendment

Proposed output, nothing was run. The first two lines need the key of the first question.

```console
$ ocx pull                    # read_only = true, one blob is missing in the cache: no message
$ ocx cache prune             # read_only = true, exit 81
error: /mnt/ocx-cache is not pruned, [cache] read_only is set
$ ocx cache prune --dry-run --max-size 2GB
Type  Status        Size     Last Used             Path
blob  would_delete  412 MB   2026-11-02T08:14:00Z  /var/cache/ocx/blobs/ghcr.io/sha256/ab/<hex>
1.9 GB in 310 entries would remain
```

Nothing in this amendment was run. The hang of a lock on NFS and the prior art are cited, not tested.

**Accepted by:** the owner, 2026-12-29, with the own key `read_only`, no default limit, and the shared parts of C-037.
