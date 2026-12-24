# Research: Writable data for read-only installs — prior art

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/runner-cache-and-package-write-protection.md`
**Expires:** 2027-06-20

One researcher, web only. Almost every claim rests on a search snippet, not a
full-page read; only the Flatpak and `nix store verify` pages were read in
full. The Windows and Spack sources are old. Re-verify before an ADR cites any
of it. Not covered: Android, Conda/pixi flags, Kubernetes detail.

## Direct Answer

Three models exist for who decides about write access. The runtime decides and
hands the package a writable directory by environment variable (Snap). The
package author declares it in a manifest (Flatpak `finish-args`, MSIX
`InstalledLocationVirtualization`). The operator decides by flag or
configuration (Go `-modcacherw`, Spack `permissions:`, Docker `--read-only`
with `--tmpfs`, Kubernetes `readOnlyRootFilesystem` with `emptyDir`). Nix has
no opt-out: packagers patch or wrap the software.

## Findings

- **Snap.** `$SNAP` is a read-only squashfs. The runtime sets `SNAP_DATA`
  (per revision, kept across refresh), `SNAP_COMMON` (shared across
  revisions), `SNAP_USER_DATA` and `SNAP_USER_COMMON`. No operator opt-out.
  <https://snapcraft.io/docs/data-locations>,
  <https://snapcraft.io/docs/reference/env>
- **Flatpak.** The app can write only `~/.var/app/$FLATPAK_ID` and its runtime
  dir; `$XDG_DATA_HOME` is remapped there. `/app` and `/usr` cannot be exposed
  writable. The author declares extra access in the manifest, the user can
  override. <https://docs.flatpak.org/en/latest/sandbox-permissions.html>
- **Nix.** `/nix/store` is read-only. A tool creating a cache directory beside
  its own executable fails hard
  (<https://github.com/flutter/flutter/issues/175842>). Workarounds reported:
  copy the package to a temp directory at run time, or a wrapper that sets an
  XDG state or cache variable; symlinks failed because the binary resolves them
  first
  (<https://discourse.nixos.org/t/proper-way-to-handle-programs-attempting-to-write-in-nix-store/18718>).
  `nix store verify` re-hashes against the recorded NAR hash and checks
  signatures; `--no-contents` and `--no-trust` split the two; no cost figure
  (<https://nix.dev/manual/nix/stable/command-ref/new-cli/nix3-store-verify.html>).
- **Homebrew.** `etc` and `var` are shared prefix directories outside the
  versioned keg, so data survives upgrades. Whether the Cellar is enforced
  read-only was not found: convention, not mechanism.
  <https://docs.brew.sh/Formula-Cookbook>
- **Windows.** Vista UAC virtualization redirected a legacy process's writes
  to `Program Files` into a per-user `VirtualStore`; a manifest opts out and
  then gets access denied. Microsoft called it a stop-gap; shared state split
  per user (<https://msdn.microsoft.com/en-us/library/bb756960>, old). MSIX:
  package files are not writable; the manifest element
  `uap10:InstalledLocationVirtualization` redirects writes into app data
  (<https://learn.microsoft.com/en-nz/uwp/schemas/appxpackage/uapmanifestschema/element-uap10-installedlocationvirtualization>).
- **macOS bundles.** A write into a signed bundle (a bundled Python writing
  `.pyc`) breaks the signature seal; a translocated app runs from a read-only
  path and self-update fails there.
  <https://developer.apple.com/forums/thread/766491>
- **Go module cache.** Read-only by design; `-modcacherw` (1.14) is the
  operator opt-out and applies to newly created directories only. Read-only
  directories broke `rm -rf` and CI cleanup. A files-only proposal was raised
  and the default stayed. <https://github.com/golang/go/issues/27161>,
  <https://golang.org/issue/31481>
- **Spack.** `permissions:` in `packages.yaml` sets read and write scope,
  globally and per package; the operator decides. `spack verify` compares an
  install-time manifest (mode, owner, mtime, hash, size) and flags added or
  deleted files, on demand.
  <https://spack.readthedocs.io/en/latest/advanced_topics.html>
- **Docker.** `--read-only` plus `--tmpfs <path>` or a volume; the operator
  decides per run. <https://docs.docker.com/reference/cli/docker/container/run/>
- **Kubernetes.** `securityContext.readOnlyRootFilesystem`; apps fail with
  "Read-only file system" until an `emptyDir` is mounted at each written path.

## negative

- No maintainer retrospective was found for a writable-to-read-only switch
  made after users existed; the Vista shim is the only rollout detail.
- No source for Android, pixi, or Conda's safety checks. A Mamba page says its
  SHA-256 file check only warns by default (snippet).
- Bazel runfiles being read-only was not confirmed.

## leads

- rattler `paths.json` sha256 validation for prefix checks:
  <https://docs.rs/rattler_cache/0.6.11/src/rattler_cache/validation.rs.html>
- Go issues #27161 and #31481: maintainer rationale and rollout history.
- Homebrew `var` and `etc` upgrade-survival semantics.
