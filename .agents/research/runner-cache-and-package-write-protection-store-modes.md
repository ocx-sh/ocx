# Research: Read-only handling in content-addressed stores — verified

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/runner-cache-and-package-write-protection.md`
**Expires:** 2027-06-20

One researcher, web only, under a primary-source rule: each claim rests on a
page or source file fetched in this run. "Not verified" marks a failed fetch
or a source that did not say it. Guix was not reachable.

## Direct Answer

Mode bits alone are used by Nix (files 0444 or 0555, directories 0555) and Git
(objects 0444), and Nix adds a read-only bind mount "to enforce immutability".
Hardlink-based stores that hand files to users treat an in-place write as a
known corruption path: OSTree ships a FUSE layer against it, pnpm re-checks a
modified store file before linking, and uv (Linux, macOS) and pixi default to
reflinks instead. No tool page read discusses root against mode bits;
`capabilities(7)` says `CAP_DAC_OVERRIDE` bypasses write permission checks.

## Findings

- **Nix.** `canonicalisePathMetaData_` forces regular files to 0444, or 0555
  with the owner-exec bit, and directories to 0555; sets mtime to 1; chowns;
  strips xattrs and ACLs
  (<https://raw.githubusercontent.com/NixOS/nix/master/src/libstore/posix-fs-canonicalise.cc>).
  NixOS bind-mounts `/nix/store` onto itself and remounts it `ro`, commented
  "to enforce immutability of the Nix store"
  (<https://raw.githubusercontent.com/NixOS/nixpkgs/master/nixos/modules/system/boot/stage-2-init.sh>).
  Its own delete adds owner rwx with `fchmodat` before recursing
  (<https://raw.githubusercontent.com/NixOS/nix/2.24.0/src/libutil/file-system.cc>).
  `nix-store --verify --check-contents` re-hashes against the database, off
  by default and slow
  (<https://nix.dev/manual/nix/latest/command-ref/nix-store/verify.html>).
- **OSTree.** `bare` repositories are "designed to be the source of a hardlink
  farm" (<https://ostreedev.github.io/ostree/repo/>). `rofiles-fuse` exists
  because an in-place edit of a hardlinked checkout file corrupts the
  repository and every other checkout; its view lets directories change and
  keeps files read-only
  (<https://ostreedev.github.io/ostree/man/rofiles-fuse.html>). Checkout falls
  back to a copy on `EMLINK`, `EXDEV`, `EPERM`; `--require-hardlinks` forbids
  that, `--force-copy` never hardlinks
  (<https://raw.githubusercontent.com/ostreedev/ostree/main/man/ostree-checkout.xml>).
  The bare commit path applies the source mode without forcing 0444.
- **Git.** Object temp files are created 0444 and linked into place
  (<https://raw.githubusercontent.com/git/git/v2.47.0/object-file.c>).
- **Go module cache.** `unzip` calls `makeDirsReadOnly` unless
  `cfg.ModCacheRW`, which removes write bits on directories; `RemoveAll`
  chmods directories back first
  (<https://raw.githubusercontent.com/golang/go/master/src/cmd/go/internal/modfetch/fetch.go>).
  The reference says "most files and directories" are read-only
  (<https://go.dev/ref/mod>); where the file mode is set was not read.
  `go mod verify` re-hashes zips and extracted directories against `go.sum`.
- **Bazel disk cache.** Entries are written 0644 so every user of a shared
  cache can read them, and are not hashed on read
  (<https://raw.githubusercontent.com/bazelbuild/bazel/master/src/main/java/com/google/devtools/build/lib/remote/disk/DiskCacheClient.java>).
  Output tree and external repositories: not verified.
- **pnpm.** `packageImportMethod` defaults to `auto`; values `hardlink`,
  `clone`, `clone-or-copy`, `copy`; "If you edit files inside `node_modules`,
  ask for `clone` explicitly"
  (<https://pnpm.io/settings/node-modules>). `verifyStoreIntegrity` defaults
  to `true`: a store file that has been modified is content-checked before
  linking (<https://pnpm.io/settings/store>). `pnpm store status` reports
  `ERR_PNPM_MODIFIED_DEPENDENCY`. Store file modes: not verified.
- **uv.** `link-mode` defaults to `clone` on macOS and Linux and `hardlink` on
  Windows; `copy` and `symlink` exist
  (<https://docs.astral.sh/uv/reference/settings/#link-mode>).
- **rattler / pixi.** Link order: patch, reflink, hardlink, softlink, copy; no
  read-only handling
  (<https://docs.rs/crate/rattler/0.40.6/source/src/install/link.rs>).
- **overlayfs / containerd / BuildKit.** The lower layer need not be writable;
  writes copy up; changing a lower layer while mounted is undefined
  (<https://docs.kernel.org/filesystems/overlayfs.html>). BuildKit mounts an
  immutable ref as a read-only view
  (<https://raw.githubusercontent.com/moby/buildkit/master/cache/refs.go>).
- **Root.** `CAP_DAC_OVERRIDE`: "Bypass file read, write, and execute
  permission checks" (<https://man7.org/linux/man-pages/man7/capabilities.7.html>).

## negative

- Guix, cargo source modes, Buck2 modes, Flatpak read-only modes: not verified.
- Nix's `read-only` store setting concerns the database, not file modes.
- No tool page read states what happens to its mode bits under root.

## leads

- Guix "The Store" manual section; Bazel `--experimental_writable_outputs`;
  cargo `unpack_package`; uv link code; Flatpak `flatpak-dir.c` checkout flags.
