# Research: Runner cache and package write protection — codebase recon

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/runner-cache-and-package-write-protection.md`
**Expires:** 2027-03-20 (code facts; re-verify against the tree before citing)

Local read only, by one researcher. Not read in full: the research and ADR
bodies beyond the cited lines, the client read path at
`crates/ocx_oci/src/client.rs:1182`, the internals of `ocx clean`, the
`--offline` resolution path, and the source of the external `setup-ocx` action.

## Direct Answer

The blob cache is built and safe for concurrent writers of the same digest.
Nothing prunes it, nothing documents a runner setup beyond one paragraph, and
no single warm-up command is documented. Installed package content is
hardlinked from a shared layer store with owner-write left on, and nothing
re-checks the extracted tree, so an in-place write by a tool changes the layer
and every package that links it, undetected.

## Findings

### Thread A — runner cache

1. **Blob cache exists.** Selected by `--blob-cache-dir`, `OCX_BLOB_CACHE_DIR`
   (`crates/ocx_env/src/vars.rs:137`) or config `[blobs] cache_dir`
   (`crates/ocx_config/src/blobs.rs:26-33`); precedence flag, env, config
   (`crates/ocx_cli/src/app/blob_settings.rs:6-7`). `[blobs]` is read from
   `config.toml` tiers only and stripped from a project tier (`blobs.rs:6`).
   Written after a network fetch, layer archives included
   (`website/src/content/docs/guides/export-and-import.mdx:169,179`). Writer:
   temp file in `<root>/.tmp/`, `sync_data`, symlink-ancestor check, no-clobber
   publish (`crates/ocx_oci/src/blob_lookup/writer.rs:6-8,24`). Every read is
   hashed; a bad copy is a miss (`export-and-import.mdx:144,191`;
   `writer.rs:110-133`). Lookup order: home, `--blob-dir` list, cache, network
   (`export-and-import.mdx:142`).
2. **Fill without running anything.** `ocx package pull` with a cache
   directory fills it as a side effect; `ocx export` / `ocx package export`
   fill a directory (`.claude/artifacts/adr_package_export_import.md:480`);
   `ocx import` / `ocx package import` load one; `ocx pull` is the
   project-level warm-up. Not found: one documented "warm the cache" command,
   or a statement of what `--offline` needs present.
3. **Retention.** `ocx clean` removes unreachable objects, stale temp entries
   and departed-project consent stamps, by reachability over packages, layers
   and blobs (`crates/ocx_package_manager/src/tasks/clean.rs:239,537`). It
   never walks the blob cache and nothing prunes it
   (`export-and-import.mdx:185`). No age or size policy in code. The cache's
   `.tmp/` has no janitor. `.claude/artifacts/research_blob_retention_policy.md`
   (2026-04-13) recommends max-age plus size cap over a SQLite index; none of
   it is implemented.
4. **Concurrency.** The blob cache takes no lock: temp, verify, no-clobber
   publish, and a loser re-verifies the winner (`writer.rs:98-107`), matching
   `.claude/artifacts/research_concurrent_blob_cache_writes.md`. Not
   guaranteed per `adr_package_export_import.md:336`: concurrent eviction,
   network file systems, multi-user permissions, power-loss durability,
   single-fetch dedup, orphan temps. `$OCX_HOME` must sit on one volume
   because of hardlink assembly (`crates/ocx_store/src/hardlink.rs:6`).
5. **CI and docs.** `ocx-sh/setup-ocx` is external, pinned v1.4.1
   (`.github/workflows/basic-repo.yml:92`); its caching behaviour was not
   read. The local `.github/actions/ocx-install` caches nothing and calls
   `ocx ci export` (`action.yml:13,21`), a command
   `.claude/rules/subsystem-cli.md` lists as removed. The only CI-caching doc
   is `guides/export-and-import.mdx` § "Share a blob cache in CI" (line 165):
   no cache key, no `actions/cache` snippet, no persistent-runner guidance.
   Caching `$OCX_HOME` itself is documented nowhere.
6. **Prior artifacts.** `adr_package_export_import.md` (Accepted) defines
   `--blob-dir` (read-only list) and `--blob-cache-dir` (single writable
   cache); its six deferrals all point at issue #760.

### Thread B — write protection

7. **Materialization.** A layer is extracted to `layers/.../content/`; a
   package's `content/` is built by hardlinking regular files from layers
   (`.claude/rules/subsystem-file-structure.md` § Assembly walker;
   `website/src/content/docs/explanation/storage.mdx:197`). Files share an
   inode with the layer store and with every package using that layer.
   `place_or_copy` falls back to a private copy when a link fails
   (`crates/ocx_store/src/hardlink.rs:34-61`), which contradicts the module
   doc at `hardlink.rs:6` (cross-volume links fail loudly). `LinkMode::Copy`
   is used by `ocx vendor` only. No reflink or clonefile in `ocx_store`.
8. **Permission bits.** Extraction masks the archived mode with
   `mode & !(0o7000 | 0o022)` (`crates/ocx_util/src/archive.rs:46-47`;
   `tar.rs:299-301`): setuid, setgid, sticky and group/other write cleared,
   owner write kept. `copy_private` masks `& !0o7022` (`hardlink.rs:97`). No
   `set_readonly`, `0o444`/`0o555` or Windows read-only attribute found on
   installed content (first grep truncated at 80 hits).
9. **Detection.** `crates/ocx_package_manager/src/tasks/verify.rs` verifies
   signatures only. Blob reads are hash-verified; the extracted `content/`
   tree is never checked against anything.
10. **Writable location.** No metadata field for a writable location, state
    directory or init step; no environment convention pointing a tool at a
    writable directory outside the package.
11. **Immutability claims.** `hardlink.rs:4`: "safe only because package and
    layer content is never written after creation". `storage.mdx:30`:
    "immutable, content-addressed assembled packages".
    `.claude/rules/product-context.md` lists immutability as a differentiator.

## negative

- The hardlink safety claim (`hardlink.rs:4`) holds by convention only. No
  read-only bit is set, and an in-place write edits the shared inode.
- `.github/actions/ocx-install` calls a removed command.
- Not found: a CI cache key recipe, a persistent-runner doc, a size or age cap
  on the blob cache.

## leads

- setup-ocx source: its caching behaviour lives outside this repository.
- Offline-mode prerequisites: the `--offline` resolution path was not traced.
- Windows read-only attribute: re-grep `crates/` without a result limit.
- Issue #760 thread: owner intent on eviction and shared volumes.
