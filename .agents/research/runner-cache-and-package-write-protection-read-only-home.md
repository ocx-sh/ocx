# Research: OCX against a read-only home — codebase recon

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/runner-cache-and-package-write-protection.md`
**Expires:** 2027-03-20 (code facts; re-verify against the tree before citing)

Local read only, by one researcher. Incomplete by its own statement: not read
were the `locks/` acquisitions on a cache hit, `temp/` use on `exec`, the
update-check throttle, `ocx env`, `ocx which`, `ocx inspect`, and the publisher
path (`package_test.rs`, `package_push.rs`). Nothing was run.

## Direct Answer

Partly prepared, never tested. Several write paths already degrade to a
warning on an unwritable home (project ledger, consent stamp, launcher
directory with an older fallback, index, toolchain render). No acceptance
test mounts the home read-only, there is no read-only-home mode, and the
lock and temp paths are untraced. Separately: OCX's own removal code does not
change permissions before deleting, so content with files 0444 inside
directories 0555 would make `ocx clean` fail.

## Findings

1. **Writes when everything is installed.** `ocx exec` composes roots and
   registers the project best-effort
   (`crates/ocx_cli/src/command/toolchain_exec.rs:185-196`). `find` calls
   `link_blobs` on every find (`crates/ocx_package_manager/src/tasks/find.rs:75-79`);
   it runs `create_dir_all` on `refs/blobs` and skips the symlink write when
   the link already matches (`crates/ocx_store/src/reference_manager.rs:240-256`).
   Launchers: first use publishes `<package>/launchers/<G>/`; on
   `PermissionDenied` or `ReadOnlyFilesystem` it warns once and uses a
   complete older `entrypoints/` directory, else fails with `InternalFile`
   (`crates/ocx_package_manager/src/launcher/generate.rs:192-219`). Deferred
   shim: a cached hit returns before any write
   (`crates/ocx_package_manager/src/tasks/materialize_lazy.rs:63-102`).
   Telemetry writes an installation id only when armed and not in CI
   (`crates/ocx_telemetry/src/export.rs:125-126`).
2. **On write failure.** Project ledger: warn and continue
   (`crates/ocx_project/src/registry.rs:115-142`). Consent stamp: warn and
   continue (`crates/ocx_cli/src/app/project_context.rs:307`). Index writes:
   best-effort on a read-only index home (`crates/ocx_index/src/store.rs:312`).
   `link_blobs` failure: `PackageErrorKind::Internal` (`find.rs:79`).
   `PermissionDenied` maps to exit 77
   (`crates/ocx_cli/src/exit/classify.rs:14-17`).
3. **Read-only or split home.** `--blob-dir` / `OCX_BLOB_DIR` /
   `[blobs] dirs`: up to 32 read-only directories, blobs only
   (`crates/ocx_cli/src/app/blob_settings.rs:6-21,41`). Nothing equivalent
   for layers or packages. `--index` / `OCX_INDEX` redirects the index home
   and keeps its locks under `$OCX_HOME/locks`
   (`crates/ocx_cli/src/app/context.rs:441-448`). No home-wide read-only
   mode, no layered or upstream home, no content/state split.
4. **Mentions.** `website/src/content/docs/guides/vendor.mdx:96` (a vendored
   launcher "writes nothing, so a read-only directory works");
   `.claude/artifacts/adr_exec_env_model.md:147` rejects one design because
   "read-only homes in CI images fail". Unit tests chmod directories for the
   index, render and export paths. No acceptance test mounts the home
   read-only.
5. **Removal.** `remove_dir_all` runs with no permission change first
   (`crates/ocx_package_manager/src/tasks/garbage_collection.rs:182`,
   `crates/ocx_package_manager/src/tasks/clean.rs:583`); a failure is a hard
   `InternalFile` error. No chmod-before-delete helper exists.
6. **Publisher path.** Not read.

## negative

- No `OCX_HOME` read-only flag, no "immutable home" documentation.
- No handling for read-only installed content in the removal code.

## leads

- `crates/ocx_package_manager/src/tasks/find_or_install.rs`: locks taken on a
  cache hit.
- `crates/ocx_store/src/file_structure/temp_store.rs`: `temp/` on `exec`.
- `crates/ocx_store/src/file_structure/state_store.rs`: update-check touch.
- `crates/ocx_package_manager/src/launch.rs:185-226`: record sink on an
  unwritable path.
