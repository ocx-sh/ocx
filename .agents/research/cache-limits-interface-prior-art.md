# Research: interface of a shared, limited download cache

Date: 2026-12-29. Used by the amendment of 2026-12-29 in
[adr_runner_cache_and_package_data.md](../../.claude/artifacts/adr_runner_cache_and_package_data.md).
Facts come from summaries of fetched pages. Check the exact wording before quoting.

## 1. Read-only mode

| Tool | Option | Explicit or detected | Warns / still cleans |
|---|---|---|---|
| ccache ([manual](https://ccache.dev/manual/latest.html)) | `read_only`, `read_only_direct` | explicit | No new results. Stats still written unless `stats=false`. Warning and cleanup: not found |
| sccache ([Local.md](https://raw.githubusercontent.com/mozilla/sccache/main/docs/Local.md)) | `SCCACHE_LOCAL_RW_MODE=READ_ONLY` | explicit, default `READ_WRITE` | not found |
| Gradle ([docs](https://docs.gradle.org/current/userguide/dependency_caching.html), incubating) | `GRADLE_RO_DEP_CACHE` | explicit: second read-only layer under a writable home | Read without locks. Must not be written while read. Cleanup of that layer: not found |
| Bazel ([docs](https://bazel.build/remote/caching)) | `--remote_upload_local_results=false` | explicit, remote cache only | No read-only switch for `--disk_cache` found |
| GitLab ([yaml](https://docs.gitlab.com/ci/yaml/)) | `cache:policy: pull` / `push` / `pull-push` (default) | explicit, per job | n/a |
| Turborepo ([run](https://turborepo.dev/docs/reference/run)) | `--cache=local:r,remote:rw` | explicit, per source; default `local:rw,remote:rw` | not found |
| Go ([cmd/go](https://pkg.go.dev/cmd/go), [cache.go](https://raw.githubusercontent.com/golang/go/master/src/cmd/go/internal/cache/cache.go)) | `-modcacherw` sets module dir permissions, not a cache mode | detected for trim | Trim lock fails on a read-only cache: trim skipped, no error |
| pnpm ([store](https://pnpm.io/cli/store)) | `frozenStore` / `--frozen-store` | explicit | `store prune` fails with `ERR_PNPM_FROZEN_STORE_WRITE`; frozen installs record no usage |
| Cargo ([cache_lock.rs](https://doc.rust-lang.org/stable/nightly-rustc/src/cargo/util/cache_lock.rs.html)) | none for read-only | detected (`PermissionDenied`, `EROFS`) | Lock is best-effort, `tracing::warn!` only (not shown by default, my inference) |
| pip ([thread](https://github.com/pypa/pip/issues/4290)) | `--no-cache-dir` disables; no read-only mode found | detected | Warns "not owned or is not writable... cache has been disabled" (search hit; current source not found) |
| uv ([env](https://docs.astral.sh/uv/reference/environment/)) | no read-only option found (`UV_NO_CACHE` disables) | not found | not found |

## 2. Limits when the user sets nothing

| Tool | Default | Since |
|---|---|---|
| ccache | `max_size` 5 GiB, `max_files` 0 (none), LRU by mtime | not found |
| sccache | `SCCACHE_CACHE_SIZE` 10 GB | not found |
| Bazel disk cache | GC flags exist; I infer off unless set (default not quoted) | flags 7.4 |
| Cargo ([1.88](https://blog.rust-lang.org/2025/06/26/Rust-1.88.0/), [config](https://doc.rust-lang.org/cargo/reference/config.html)) | 3 months unused (downloaded), 1 month (regenerable); checked daily; off with `--offline`/`--frozen` | 1.88 (tracking since 1.78) |
| Go build | 5 days unused, scan at most daily | not found |
| Gradle ([layout](https://docs.gradle.org/current/userguide/directory_layout.html)) | downloads 30 d, created 7 d, build cache 7 d | configurable since 8.0 |
| BuildKit ([GC](https://docs.docker.com/build/cache/garbage-collection/)) | reserved min(10%, 10 GB), max used min(60%, 100 GB), min free 20 GB (page example says 20%); unused 48 h / 60 d | not found |
| uv ([cache](https://docs.astral.sh/uv/concepts/cache/)) | no limit documented; manual prune | n/a |
| pnpm | no automatic removal | n/a |
| npm ([npm-cache](https://docs.npmjs.com/cli/v11/commands/npm-cache)) | "will not remove data by itself" | n/a |
| mise ([prune](https://mise.jdx.dev/cli/cache/prune.html)) | `cache_prune_age` 30 d since access; `0s` disables | not found |

## 3. What "age" means

- Every case found means since last use, not since creation.
- Bazel `--experimental_disk_cache_gc_max_age`: compares mtime ([source](https://raw.githubusercontent.com/bazelbuild/bazel/master/src/main/java/com/google/devtools/build/lib/remote/disk/DiskCacheGarbageCollector.java)). Mtime is refreshed on access, per a search summary of the design doc. The flag name does not say "unused".
- Cargo `--max-download-age`: "not used since" ([unstable](https://doc.rust-lang.org/cargo/reference/unstable.html#gc)). Stable Cargo has no `gc` subcommand; it is `cargo clean gc -Zgc`.
- BuildKit `keepDuration`: how long unused data is kept. Gradle: `removeUnusedEntriesAfterDays`, the clearest name.
- ccache `--evict-older-than`: "used less recently than AGE". The name suggests creation age.
- Exception: `docker system prune --filter until=` is by creation time ([ref](https://docs.docker.com/reference/cli/docker/system/prune/)).
- Keep N free: yes, BuildKit `minFreeSpace` and `docker buildx prune --min-free-space` ([ref](https://docs.docker.com/reference/cli/docker/buildx/prune/)). Also `--max-used-space`, `--reserved-space`. No other tool found.

## 4. Manual prune

| Command | Freed total | Remaining total | JSON |
|---|---|---|---|
| `docker system prune` | "Total reclaimed space: ..." | not found | not found |
| `docker builder prune` / `buildx prune` | not found on the page | not found | not found |
| `uv cache prune` (`--ci`, `--force`) | summary, or "No unused entries found" ([source](https://raw.githubusercontent.com/astral-sh/uv/main/crates/uv/src/commands/cache_prune.rs)); exact wording not found | not found | not found |
| `uv cache size` | n/a | exists; output not found | not found |
| `pnpm store prune` | total size removed, plus count of undecodable entries | not found | not found |
| `ccache -c`, `-s`, `--evict-older-than` | not found | `-s` prints a human summary | not found |
| `cargo clean gc -Zgc` | not found | not found | not found |
| Bazel `//src/tools/diskcache:gc` | "Deleted X of Y files, reclaimed A of B" | derivable (B minus A), not printed | not found |

`uv` waits for other processes, says so, and `--force` overrides. Timeout is `UV_LOCK_TIMEOUT`, 300 s.

## 5. Locks on NFS/SMB, and last use

| Tool | Lock | NFS stance |
|---|---|---|
| Cargo | separate `.package-cache`, `.package-cache-mutate`; `flock` | [flock.rs](https://doc.rust-lang.org/beta/nightly-rustc/src/cargo/util/flock.rs.html): `flock` on NFS can block forever even non-blocking ([#2615](https://github.com/rust-lang/cargo/issues/2615)), so all locks are skipped. Detection is Linux non-musl only |
| uv | cache lock file | No NFS statement found |
| Bazel GC | separate `gc/lock`; re-checks mtime before delete | Design [doc](https://docs.google.com/document/d/16aGm4u9EgW199M1WjjbVbVCJSfa8RApWPcKnZYnVbrI/export?format=pdf) reportedly drops GC on network filesystems (search summary, not read) |
| Go | trim lock, `flock` ([source](https://raw.githubusercontent.com/golang/go/master/src/cmd/go/internal/lockedfile/internal/filelock/filelock_unix.go)) | no NFS comment |
| Gradle | read-only layer unlocked | NFS not mentioned; concurrent writable-home use needs processes that can communicate |
| ccache | own lockfile with stale-lock breaking | "hasn't been tested very thoroughly on NFS"; `flock`/`fcntl` called broken there in a [2016 list post](https://lists.samba.org/archive/ccache/2016q4/001481.html) (old) |

SMB-specific advice: not found for any tool.

Last use:
- Go: mtime bump at most hourly, best-effort.
- ccache, Bazel: mtime on hit.
- Cargo: SQLite database with batched writes ([tracker](https://doc.rust-lang.org/stable/nightly-rustc/cargo/workspace/global_cache_tracker/index.html)).
- Readers that cannot write: pnpm frozen installs record nothing, so a later prune can delete entries they rely on. Go and Cargo tolerate the failure, so last use goes stale (my inference).

## What this suggests

1. Make read-only an explicit setting, and tolerate unwritable directories quietly. Against: silent fallback hides a misconfigured CI job that never fills the cache.
2. Count age from last use and name it so (`unused`). Against: last use needs writes on reads, and read-only clients leave hot entries looking cold.
3. Ship a default limit, as Cargo, Go and Gradle do. Against: on a shared cache, one machine's default deletes another's data; uv, npm and pnpm delete nothing by default.
4. Offer a free-space floor besides age and size (BuildKit). Against: other writers change free space, so the cache may empty itself for someone else's files.
5. Lock a separate file, never data, and do not rely on locks on NFS/SMB: publish atomically and re-check before delete. Against: skipping locks, as Cargo does, permits prune-during-read races, and an mtime re-check only narrows that window.

Skipped: Context7, SMB sources beyond the above, live CLI runs for output text. Risk: "not found" means not in the pages I fetched (some were truncated), not that the feature is absent.
