# Research: Runner caches and read-only package stores — prior art

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/runner-cache-and-package-write-protection.md`
**Expires:** 2027-06-20

One researcher, web only. Claims marked "(snippet)" come from a search snippet,
not a full-page read: re-verify before relying on them.

## Direct Answer

Retention by age since last use, run automatically, is where cargo, mise,
Gradle and Bazel (7.4+) ended up; caches without it (BuildKit local) grow
without bound. Write protection splits three ways: read-only by default with
an escape hatch (Go, Bazel, Nix), detection by re-hash (`nix store verify`,
`pnpm store status`), and avoiding shared inodes altogether (pixi reflinks,
pnpm `clone-or-copy`). Tools that write at first run mostly degrade silently
on a read-only tree in the two cases found (Python bytecode, JVM CDS archive).

## Findings, axis A — runner caches

- **Go.** `go mod download` is documented as "useful mainly for pre-filling the
  module cache". No retention policy found. <https://go.dev/ref/mod>
- **cargo.** Docs recommend caching only `registry/index`, `registry/cache`,
  `git/db`, `bin/` and the `.crates*` files; `registry/src` is re-extractable.
  <https://doc.rust-lang.org/cargo/guide/cargo-home.html>. Automatic GC at most
  once a day; defaults 3 months for downloads, 1 month for extracted sources
  (snippet); manual `cargo clean gc --max-download-age`. Nightly since 2023-11
  <https://blog.rust-lang.org/2023/12/11/cargo-cache-cleaning/>; stabilizing
  release unconfirmed.
- **uv.** Concurrent readers and writers supported; cache commands wait up to
  5 minutes (`UV_LOCK_TIMEOUT`). `uv cache prune --ci` runs at the end of a CI
  job and drops pre-built wheels, on the stated ground that re-downloading is
  often faster than caching. Cache and environment should share a filesystem
  for hardlinks. `clean` and `prune` are not race-free across breaking uv
  versions. <https://docs.astral.sh/uv/concepts/cache/>
- **pnpm.** `pnpm store add` ingests tarballs for offline installs;
  `pnpm store prune` removes unreferenced packages. <https://pnpm.io/cli/store>
- **Bazel.** `--disk_cache` is shared across workspaces. Since 7.4,
  `--experimental_disk_cache_gc_max_size` and `..._max_age` run GC when idle
  (default delay 5 minutes). <https://bazel.build/remote/caching>
- **Gradle.** `GRADLE_RO_DEP_CACHE` (incubating): seed from a copy, not a live
  home; exclude `*.lock` and `gc.properties`; mount read-only; read without
  locking. The regular cache's concurrent access works only if the processes
  can communicate, "usually not the case for containerized builds". Cleanup
  scans at most every 24 hours and deletes artifacts unused for 30 days.
  <https://docs.gradle.org/current/userguide/dependency_caching.html>
- **mise.** Prunes files unread for `cache_prune_age` (default 30 days)
  automatically. <https://mise.jdx.dev/cache-behavior.html>
- **BuildKit local cache.** No automatic GC; the directory grows.
  <https://docs.docker.com/build/cache/backends/local/>
- **sccache.** Default 10 GB (`SCCACHE_CACHE_SIZE`); local storage allows one
  server at a time, because "multiple concurrent servers will race and cause
  spurious build failures".
  <https://github.com/mozilla/sccache/blob/main/docs/Local.md>
- **ccache.** `max_size` limit; shared-cache reports from 2010–2020 (stale)
  cover permission-denied failures under a shared umask and a size cap
  shrinking during concurrent cleanup on NFS (snippets).
  <https://manpages.debian.org/man/1/ccache>
- **GitHub `actions/cache`.** Entries unused for 7 days are evicted; 10 GB per
  repository, oldest-accessed first. Scope is the current branch plus the
  default branch. Keys are immutable. Self-hosted runners not covered.
  <https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching>
- **GitLab runner.** Docker executor keeps the cache in per-runner volumes;
  to share, map one host directory to `/cache` or use a distributed cache.
  Nothing on user IDs. <https://docs.gitlab.com/ci/caching/>

## Findings, axis B — write protection

- **Go.** Module cache is read-only by design, to stop accidental edits of
  shared source <https://groups.google.com/g/golang-nuts/c/5k2mNfSJXBE>. Plain
  `rm -rf` then fails; `-modcacherw` (Go 1.14, <https://golang.org/issue/31481>)
  keeps new directories writable, and holds only if every populating `go`
  command gets the flag. `go clean -modcache` deletes either way.
  <https://github.com/golang/go/issues/27161> proposed making only files
  read-only.
- **Nix.** The store is bind-mounted read-only over itself; the daemon works in
  a namespace without that layer
  <https://discourse.nixos.org/t/how-does-nix-write-in-the-read-only-store/21928>.
  `nix store verify` re-hashes content against the NAR hash; cost undocumented
  <https://nix.dev/manual/nix/stable/command-ref/new-cli/nix3-store-verify.html>.
- **Bazel.** Outputs are read-only by design; `rm -rf` on the output base
  fails, `bazel clean --expunge` is the answer
  <https://fuchsia.dev/docs/development/build/bazel_concepts/build_outputs>. A
  Windows report shows `os.remove` failing on a read-only file
  <https://jira.mongodb.org/browse/SERVER-98727>.
- **pnpm.** `pnpm store status` re-hashes and fails with
  `ERR_PNPM_MODIFIED_DEPENDENCY`, listing modified packages
  <https://pnpm.io/cli/store>. The FAQ says hard links point at the same data,
  so an edit shows up everywhere <https://pnpm.io/faq>.
- **Conda / pixi.** With hardlinked environments an edit in one reaches every
  environment and the package cache; pixi defaults to reflinks for that reason
  <https://prefix.dev/blog/what-linking-means-when-installing-a-conda-package>.
- **Spack.** `permissions` in `packages.yaml` sets read, write and group for
  installed files <https://spack.readthedocs.io/en/latest/config_yaml.html>.
- **Write-at-first-run cases.** Python writes `__pycache__` on first import; a
  missing cache costs only startup time
  <https://www.fedoraproject.org/wiki/Changes/Python_Optional_Bytecode_Cache>.
  The JVM's `-XX:+AutoCreateSharedArchive` (JDK 19) writes an archive at first
  run <https://bugs.openjdk.org/browse/JDK-8261455>; a failure is logged, not
  thrown <https://bugs.openjdk.org/browse/JDK-8296754> (read-only case
  unverified).
- **Windows.** The read-only attribute is not honored on directories. On files
  it blocks write and delete. Creating a file in a directory is governed by
  ACLs.
  <https://learn.microsoft.com/en-us/windows/win32/fileio/retrieving-and-changing-file-attributes>

## negative

- Locking is not a given: Gradle says its regular-cache locking usually fails
  across containers, and sccache's local server race breaks builds.
- No source found for a root / `CAP_DAC_OVERRIDE` statement by any of these
  tools, and no documented pnpm hardlink store-corruption incident.
- No source found on read-only handling for uv, Homebrew, mise, asdf or Volta.
- Go's flag is imperfect: directories can stay read-only despite it
  (<https://golang.org/issue/64282>, snippet).

## leads

- Nix: `.links/` optimise plus the read-only bind mount is the closest
  precedent for content that is both shared and write protected.
- Linux read-only mount of a shared cache: OverlayFS or erofs, not covered.
- Windows hard links and read-only files: deleting one link can change the
  read-only state seen through another.
- Persistent self-hosted-runner behaviour of `actions/cache` and `setup-*`
  tool caches.
