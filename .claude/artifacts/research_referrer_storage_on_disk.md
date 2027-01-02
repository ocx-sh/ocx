# Research: storing signatures, SBOMs and attestations next to content-addressed data

## Metadata

**Date:** 2027-01-01
**Domain:** packaging, security
**Triggered by:** `/hex-architect`, one storage structure for referrers across the home, blob directories and the blob cache
**Expires:** 2027-07-01
**Basis:** primary sources as linked, read through a summarising fetcher. Check exact wording before quoting. No tool was run.

## Direct Answer

Keep one directory of marker files per subject, in the same form in all three places, and add no links for referrers.

1. **One record form.** A marker is a hint. The proof is the referrer blob: its digest, and that its `subject` is the directory's subject. A hostile marker then grants nothing.
2. **Home.** Garbage collection keeps the referrers of a live subject by reading the markers. zot applies the same [subject-bound rule](https://raw.githubusercontent.com/project-zot/zot/main/pkg/storage/gc/gc.go).
3. **Portable folder.** Same layout, readers never write.
4. **Cache.** Evict a subject and its referrers as one unit, `.complete` first.
5. **Completeness.** A file that lists the digests the listing returned says more than an empty `.complete`. Exports already written carry the empty file, so a reader must keep accepting it.

A separate form for the home is normal where the home needs queries: Nix keeps signatures in a [database column](https://raw.githubusercontent.com/NixOS/nix/master/src/libstore/schema.sql) locally and as [`Sig` lines](https://raw.githubusercontent.com/NixOS/nix/master/src/libstore/nar-info.cc) in a binary cache. Without that need, one form avoids a converter.

## Link forms

| Form | Survives a move | Windows without rights | Lock-free add | Visible to GC | Safe if untrusted | Human readable |
|---|---|---|---|---|---|---|
| Relative symlink | Only if the tool keeps links and the target moves too | No: needs privilege or Developer Mode | Yes | Yes | No: can point outside | Yes |
| Hard link | No across volumes; copies usually split it | Yes on NTFS, same volume | Yes | Link count only | Weak: shares the inode | No |
| Junction | No: absolute path | Yes, directories only | Yes | Yes, Windows only | No | Partly |
| Empty marker file | Yes; dot files may be dropped | Yes | Yes | Yes | Yes, if the blob is verified | Yes (names only) |
| One index JSON per subject | Yes | Yes | No: lost updates without a lock | Yes, after parsing | Yes, if verified; needs a size limit | Yes |
| No record, scan all `subject` fields | Yes | Yes | Yes | Costs a full scan | Yes, but flood cost grows | No |

Sources and limits of the table:

- Symlink rights: [CreateSymbolicLinkW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-createsymboliclinkw).
- Hard links and junctions: [Microsoft](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions). The absolute-path point rests on secondary sources.
- The copy behaviour of hard links and the "safe" column are the researcher's judgement.

## What transports do

- **GitHub Actions:** `upload-artifact` [skips hidden files by default](https://github.com/actions/upload-artifact) and loses file modes when zipping, so `.complete` is dropped.
- **Actions cache:** a [report](https://github.com/actions/toolkit/issues/2562) says a Windows restore can turn a junction into a file symlink.
- **zip:** stores symlinks as links only [with `-y`](https://linux.die.net/man/1/zip).
- **NFS:** the [client interprets](https://www.rfc-editor.org/rfc/rfc1813.txt) a symlink target.
- **SMB:** Samba restricts links that [leave the share](https://www.samba.org/samba/docs/current/man-html/smb.conf.5.html).
- **Not established:** tar details, and how Docker `COPY` treats symlinks.

## Closest tools

| Tool | What it writes | Why |
|---|---|---|
| OCI image layout | `index.json` plus `blobs/`; [the layout spec](https://raw.githubusercontent.com/opencontainers/image-spec/main/image-layout.md) says nothing on referrers | Referrers were defined for registries (researcher's reading). |
| oras-go | Every pushed manifest [enters `index.json` by digest](https://raw.githubusercontent.com/oras-project/oras-go/main/content/oci/oci.go); the subject graph is rebuilt in memory; GC keeps referrers of reachable subjects | The subject already lives in the manifest. |
| regclient ocidir | An index under tag [`<alg>-<hex>`](https://raw.githubusercontent.com/regclient/regclient/main/types/referrer/referrer.go), [rewritten per change](https://raw.githubusercontent.com/regclient/regclient/main/scheme/ocidir/referrer.go) | It reuses the [registry fallback](https://github.com/opencontainers/distribution-spec/blob/main/spec.md). |
| containerd 2.2 | Referrers in the exported `index.json` with [`io.containerd.manifest.subject`](https://github.com/containerd/containerd/pull/12311); GC labels in the store | The OCI annotation was unsettled. |
| zot | Referrers in `index.json`, [removed once the subject is gone](https://raw.githubusercontent.com/project-zot/zot/main/pkg/storage/gc/gc.go) | A registry must not keep orphans. |
| cosign | `save` [fetches referrers](https://raw.githubusercontent.com/sigstore/cosign/main/cmd/cosign/cli/save.go); entries carry a [`kind` annotation](https://raw.githubusercontent.com/sigstore/cosign/main/pkg/oci/layout/write.go) | Its layout predates `subject`. |
| skopeo | `oci:` [refuses signatures](https://raw.githubusercontent.com/containers/image/main/oci/layout/oci_dest.go) | The transport has no signature support. |
| Go | Hashes and the [sumdb cache in the module cache](https://raw.githubusercontent.com/golang/go/master/src/cmd/go/internal/modfetch/sumdb.go) | Proof data travels, trust state stays local. |
| Git | [Notes](https://git-scm.com/docs/git-notes) keyed by object name; [alternates](https://git-scm.com/docs/git-clone) borrow objects | A borrower can break when the source prunes. |
| Debian | [Detached or inline signature, keys held outside](https://wiki.debian.org/SecureApt) | A copied directory cannot vouch for itself. |

## How caches delete

Read in the source of each tool on 2027-01-01.

| Tool | Rule | References |
|---|---|---|
| Go build cache (`cmd/go/internal/cache/cache.go`) | Sets the time of an entry on use, at most once an hour, and deletes by age | None |
| Bazel disk cache (`DiskCacheGarbageCollector.java`, `DiskCacheClient.java`) | Sorts all entries by time and deletes one by one. Accepts races, because "an affected build is able to automatically recover by retrying" | None. It can treat a result with missing blobs as a miss |
| sccache | Removes the least recently used file | None |
| BuildKit (`cache/manager.go`) | Prunes only records with `len(cr.refs) == 0` | Yes, because its cache is also its working store. In OCX that is the home |

## Pitfalls

- **Dangling markers after a prune.** Treat one as a miss and the listing as incomplete. Never report "unsigned" from it.
- **Partial listing read as complete.** Write the completeness record last and remove it first on eviction.
- **Completeness in an untrusted folder proves nothing.** A "signature required" policy must fail closed.
- **Marker flood.** Limit entries and manifest size per subject. Junk must not hide the real signature.
- **Hostile entries.** Accept only regular files whose names parse as digests, and follow no symlinks.
- **Windows names.** `sha256:…` is no legal [file name](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file).
- **Stale completeness.** New signatures appear later.

## Local artifacts

- `research_oci_referrers_2026.md`: the referrers API plus tag fallback still hold; its registry matrix (April 2026) needs a recheck.
- `research_local_sources_cache_config_prior_art.md`: "ordered read list, one write target" still holds.
- `research_concurrent_blob_cache_writes.md`: temp, verify, rename, no locks still holds and covers markers.
- `research_blob_retention_policy.md`: "reachability for installed data, age and size for the cache" still holds.

## Not checked

pnpm, npm offline verification, Cargo, Guix, zot's storage documentation, and the on-disk behaviour of `oras discover` beyond oras-go.
