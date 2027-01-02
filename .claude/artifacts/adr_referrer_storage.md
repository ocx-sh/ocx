# ADR: One `referrers.json` beside each subject

## Metadata

**Status:** Accepted (owner, 2027-01-01)
**Date:** 2027-01-01
**Deciders:** repository owner
**Beads Issue:** N/A
**Related PRD:** N/A (built on pull request 907 and merged with it)
**Tech Strategy Alignment:**
- [x] Decision follows Golden Path in `.claude/rules/product-tech-strategy.md` (no new dependency)
**Domain Tags:** security, data
**Supersedes:** nothing; changes decisions of [adr_package_export_import.md](./adr_package_export_import.md), see [Older records](#older-records)
**Superseded By:** N/A

## Decision summary

- A **referrer** is a signature, SBOM or attestation that belongs to one manifest, its **subject**. It has a small manifest of its own, and **data**: the signature bundle or the SBOM document.
- **Stored:** every manifest and every blob is a normal entry of the blob store, referrers too. Beside the subject's `data` lies one file, `referrers.json`, that lists them. It is an OCI image index, the document a registry returns for the same question.
- **Same form everywhere:** the home, an export and the blob cache, and at every depth. An SBOM's entry has its own list, which names the signature on the SBOM.
- **Cosign tags:** the manifests behind `sha256-<hex>.sig`, `.att` and `.sbom` are kept and exported too. A package signed only with a `.sig` tag then installs offline.
- **A merge only adds:** what the referrers API names and what the three cosign tags name is joined by digest. Nothing is removed and no tag moves, so several entries can carry the same tag.
- **Three annotations** say what a descriptor has no field for: the cosign tag, under OCI's usual name `org.opencontainers.image.ref.name`, and OCX's own `accepted` and `complete`. None of them decides whether a signature is good.
- **Lifetime:** the home keeps what an installed package reaches. The cache keeps what was used last, piece by piece. A missing or damaged piece is no error: OCX downloads it, and only `--offline` refuses.
- **Online, the registry answers.** A stored list never replaces the question to the registry. Only `--offline` reads the stored list first. OCX still checks signatures only when it unpacks a package, never when a tool runs.
- **New name:** "sidecar tag" becomes "cosign tag" everywhere, also in five machine names of the JSON reports and errors.
- **Shorter paths:** the longest path below `blobs/` is 120 characters in the example below. Today it is 187, and Windows allows 259.
- **Two homes that write one cache** can lose an entry of a list. Then an offline install can refuse until the next online install. It never accepts wrongly.
- **Data of earlier test builds is ignored.** Unpacked packages keep running. For offline `verify` or `vendor`, import the package again, or uninstall it, run `ocx clean` and install it. Write old exports again. No release wrote these files.

:::compare[One package with a signature, an SBOM and a signature on the SBOM]{#cmp-layout view=diff}
```tree {title="before (this branch)"}
blobs/ocx.sh/sha256/
  ab/cd…/data                 # package manifest
  ab/cd…/referrers/           # empty files: sha256-11…, sha256-22…, .complete
  ab/cd…/carried/             # the same, not accepted by an import
  11/…/data                   # signature manifest
  22/…/data                   # SBOM manifest
  22/…/referrers/sha256-33…   # empty file
  33/…/data                   # manifest of the signature on the SBOM
  77/…, 88/…, 99/…            # the bundle, the SBOM document, the second bundle
```

```tree {title="after"}
blobs/ocx.sh/sha256/
  ab/cd…/data                 # package manifest
  ab/cd…/referrers.json       # lists 11…, 22… and 66…
  11/…/data                   # signature manifest
  22/…/data                   # SBOM manifest
  22/…/referrers.json         # lists 33…
  33/…/data                   # manifest of the signature on the SBOM
  66/…/data                   # manifest behind the tag sha256-abcd….sig
  77/…, 88/…, 99/…            # the bundle, the SBOM document, the second bundle
```
:::

`ab/cd…/referrers.json` in a home, after an install and an import. The signature `11…` was accepted by a check, the old cosign signature `66…` was not:

```json
{
  "schemaVersion": 2,
  "mediaType": "application/vnd.oci.image.index.v1+json",
  "manifests": [
    { "mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": "sha256:11…", "size": 812,
      "artifactType": "application/vnd.dev.sigstore.bundle.v0.3+json",
      "annotations": { "sh.ocx.referrers.accepted": "true" } },
    { "mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": "sha256:22…", "size": 740,
      "artifactType": "application/vnd.cyclonedx+json" },
    { "mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": "sha256:66…", "size": 1630,
      "artifactType": "application/vnd.oci.image.config.v1+json",
      "annotations": { "org.opencontainers.image.ref.name": "sha256-abcd….sig" } }
  ]
}
```

In an export no entry has `accepted`, and a file with nothing left out ends with `"annotations": { "sh.ocx.referrers.complete": "true" }`.

## Context

Paths below: `OCI` = `crates/ocx_oci/src`, `PM` = `crates/ocx_package_manager/src/tasks`, `SIGN` = `crates/ocx_sign/src/verify`. On this branch:

- An empty marker file names a referrer, and the referrer is a blob elsewhere (`OCI/blob_lookup/markers.rs:63-85`). Nothing ties their lifetimes, so a marker and its signature can be deleted apart. A test pins that (`test/tests/test_publisher_trust_offline.py:518-548`).
- In the home, links under a package's `refs/blobs/` keep signatures (`PM/auto_verify.rs:456-458`, `PM/import.rs:956-959`). Nothing keeps the signatures of a patch rule set (`PM/import.rs:720`).
- What cosign's tag-based discovery finds (`sha256-<hex>.sig`, `.att`, `.sbom`) is never stored. A local tag read is always "not found" (`OCI/blob_lookup/transport.rs:341-388`), and an export does not ask for the tags.
- The newest release is v0.6.8. Exports (`crates/ocx_schema/contract/lane/exemptions.toml:289`) and the cache (`website/src/content/docs/stability.md:76`) are new in 0.7.0 and experimental, so their layout is still free.

| What OCX promises | What serves it | Where |
|---|---|---|
| Offline install from the cache | manifest, layers, signature | cache |
| Offline install or import from an export | the same, plus `complete`, which tells "not signed" from "left out" (`PM/auto_verify.rs:252-287`) | the export |
| Offline `package verify`, `package sbom`, `vendor` | the referrers | home or attached export |
| Offline export | a list with `complete` | attached export. A home alone is refused with 81 (`PM/export.rs:689-693`); this stays |

## Decision Drivers

- Stay close to a plain OCI registry, the same at every depth. A signature on an SBOM or on a signature needs no special case.
- In the home a referrer lives as long as its subject. The same data under two manifests is stored once.
- Less code, one owner in the code, and nothing a user can do is lost. Short paths, because Windows programs often stop at 259 characters.
- Cosign tags are kept and exported like referrers. The signature check itself does not change.

## Industry Context & Research

**Research artifact:** [research_referrer_storage_on_disk.md](./research_referrer_storage_on_disk.md)
**Trending approaches:** zot keeps a referrer as long as its subject. oras-go rebuilds its graph from the `subject` field of each manifest. A registry without the referrers API keeps the same list as an image index under the tag `<alg>-<hex>`, OCI's "referrers tag schema". In an OCI image layout, skopeo, oras-go and regclient write a tag as the annotation `org.opencontainers.image.ref.name`. Cosign's own layout on disk names only a kind (`dev.cosignproject.cosign/sigs`), not the tag. Caches delete single entries by last use and know no references: Go sets the time of an entry on use, at most once an hour, and Bazel's disk cache and sccache remove the oldest files one by one. BuildKit protects what is in use, because its cache is also its working store; in OCX that is the home.
**Key insight:** OCI already has a document for "the referrers of this digest". OCX reads it from registries today, so the disk can hold the same one.

## Considered Options

::::choice[How does a place record the referrers of a subject?]{#form}
:::option[Empty marker files beside the subject]{#o-marker value=marker effort=M door=two-way}
The subject's directory only names the referrer, one empty file each, and all content stays in the shared store.

- Effect: files look as on this branch, with shorter names.
- Pro: two writers need no lock, and most of the code exists.
- Con: a name carries no type, no tag and no acceptance, so these become more directories and more fixed names.
- Cost: a second directory, a file for "complete", and files with content for the cosign tags.
```pseudo
referrer      <subject>/ref/<name>, empty, plus blobs/<referrer>/data
SBOM's own signature   a marker in the SBOM's entry
longest path  151 with short names, 187 today
```
:::
:::option[Referrer manifest inside the subject]{#o-nested value=nested effort=M door=two-way}
The manifest is a file in the subject's directory, and only its data is a shared blob.

- Effect: deleting a package manifest deletes its referrer manifests in one rename.
- Pro: a name without a manifest cannot exist.
- Con: it mixes two ideas, because a manifest is a blob except when it is a referrer; a signature on an SBOM, or on a signature, does not fit (owner).
- Cost: a reader that finds the SBOM's subject first, or real nesting, which adds 44 characters per level.
```pseudo
referrer      <subject>/ref/<name>, the manifest itself
SBOM's own signature   flat in the same ref/, or nested one level deeper
longest path  151 flat; nested 149, 193, 237, 281 for 1 to 4 levels
```
:::
:::option[One OCI image index per subject]{#o-list value=list recommended=true effort=M door=two-way}
Everything is a normal blob, and one file beside the subject lists its referrers.

- Effect: a place looks like a small registry, and every level looks the same.
- Pro: one file holds type, tag, acceptance and completeness; the decoder exists.
- Con: two writers change one file, so it needs a lock.
- Cost: merging under a lock.
```pseudo
referrer      blobs/<referrer>/data, plus an entry in <subject>/referrers.json
SBOM's own signature   an entry in the SBOM's own referrers.json
longest path  120
```
:::
::::

:::matrix[Record form, weighted]{#form-matrix for=form}
| Criterion | Weight | marker | nested | list |
|---|---|---|---|---|
| Subject and referrers deleted together | 0.15 | 4 | 5 | 4 |
| Same data stored once | 0.15 | 5 | 5 | 5 |
| Works the same at any depth | 0.15 | 5 | 2 | 5 |
| Close to the OCI model | 0.15 | 2 | 2 | 5 |
| Less code | 0.15 | 3 | 3 | 4 |
| Path length | 0.15 | 4 | 4 | 5 |
| Concurrent writers | 0.10 | 4 | 4 | 3 |
:::

Totals: marker 3.85, nested 3.55, list 4.50. No single weight changes the winner when it is dropped; the closest case is without "close to the OCI model", 4.41 to 4.18.

An earlier version of this record rejected a list file because two writers need a lock. OCX already takes that lock for the cache's own `ocx-export.json` (`OCI/blob_lookup/writer.rs:743-759`), so the reason does not hold. Also rejected: manifest and data inside the subject, because shared data is stored twice; a link under the package's `refs/`, because an install check, an export and a cache have no package directory; a symlink, because an untrusted directory could point outside itself.

## Decision Outcome

**Chosen:** every referrer is a normal entry of the blob store, and one `referrers.json` beside its subject lists it.
**Rationale:** it is the form the registry uses, it works the same at any depth, and three annotations replace two directories, a marker file and the fixed names.

### Consequences

- **Positive:** rule-set signatures survive `ocx clean`; a package signed only with a cosign tag works offline.
- **Negative:** one more file under a lock. Two homes that share a cache are not behind the same lock (C-005).
- **Negative:** a prune can leave a package in the cache without some of its layers. Online the install downloads them, offline it refuses (owner, 2027-01-01).
- **Known and accepted (owner, 2027-01-01):** the links under `refs/blobs/` from a package to its referrer content go away. The `ocx clean` of 0.6.8 does not know the list, so in a shared home it deletes signature manifests and data. Tools keep running. Offline `verify` and `vendor` refuse until the package is imported again, or uninstalled, cleaned and installed. The stability page promises shared homes only from 0.7.0 on (`website/src/content/docs/stability.md:60-62`).
- **Risk:** a local cosign tag can now answer an offline check. A security review of the code covers C-003 and C-010 to C-017 before merge.

## Technical Details

### Component contracts

**Files**
- **C-001** In the home, in blob directories and in the cache, every manifest and blob is an entry `<registry>/<alg>/<2 hex>/<30 hex>/data`. A subject's entry can also hold `referrers.json`, an OCI image index with one descriptor per referrer or cosign tag: `digest`, `size`, `mediaType` and `artifactType`. A referrer's entry can hold one too.
- **C-002** The longest path is the root of the blob store + 1 + the registry's directory name + 56 characters, for every digest algorithm. With a home of 32 characters and a registry of 25 that is **120**. A temporary file beside the target has a name of 10 characters instead of 39, so it stays shorter.
- **C-003** Three annotations, all strings. `"true"` is the only value that counts for the last two. The first is the usual OCI annotation for a tag in an image layout (`external/rust-oci-client/src/annotations.rs:23`). The image spec says it SHOULD only be valid in the layout's `index.json`; OCX uses it the same way in an index of another name.

| Annotation | On | Written by | Believed by |
|---|---|---|---|
| `org.opencontainers.image.ref.name` = `<alg>-<hex>.sig`, `.att` or `.sbom`: "this manifest was found behind that cosign tag" | entry | whoever stores the manifest behind that tag | everyone, if it is one of the three tags of this subject; any other value is ignored |
| `sh.ocx.referrers.accepted` | entry | the home, after a check accepted the signature | the home, and only for the order of the rounds |
| `sh.ocx.referrers.complete` | file | an export, when nothing was left out | readers of that export: the text of a refusal, an offline export, and the warning of an offline `package copy` |

  In an export, a blob directory or a cache, `accepted` is a stranger's claim and is ignored. So is `complete` in a home or a cache. Neither one skips a check or a question to the registry. A registry copies the annotations of a manifest into its descriptor. OCX does not, because a manifest could then call itself accepted or claim a tag. `size`, `mediaType` and `artifactType` decide nothing: the digest, the manifest's own `subject` and the signature do.
- **C-004** The format is OCI's, with `schemaVersion` 2 and `mediaType`. OCX's own rules for document versions and field names do not apply to a borrowed format (`.claude/skills/cli-json-reference/versioning.md:10`). That exemption is a row in `crates/ocx_schema/contract/contract.toml`, which lists documents with a published schema. OCX publishes none for `referrers.json`, as for `ocx-export.json`, so it needs no row until it does. The file name, the three annotation names and the merge rules of C-016 are frozen with 0.7.0. A later 0.7.x only adds annotations or entries. A reader ignores what it does not know, and a writer that updates a file keeps it.
- **C-005** A writer stores the data, then the manifest, then the list, so a crash leaves content nobody names, never a name without content. For the list it takes a lock, reads the file again, merges its entries and replaces the file by rename. It writes nothing when nothing changes. The registry's own append (`rebuild_with`, `OCI/client/transport.rs:96`) is not reused, because it drops the annotations of the index. The lock is one per blob store root and lives in `$OCX_HOME/locks`, as `merge_under_lock` does today. The writer creates that root before it takes the lock, because the lock's key is the path until the directory exists and the directory's inode after that (`crates/ocx_util/src/fs/scoped_lock.rs:65-74`). After 30 seconds without the lock an install warns, records nothing and goes on. An import fails with 74 `package_manager_internal_file`, the code of every timed-out lock today (`crates/ocx_package_manager/src/error.rs:245-249`). An export holds the lock of its directory for the whole run: it waits 120 seconds and then exits 74, as today (`PM/export.rs:34,128-135`). An import adds the signature its check accepted first, as an install does, and then merges the rest of a subject's entries at once. An export writes each list once. Writers refuse a link below the store root, as today (`OCI/blob_lookup/writer.rs:817-826`). A read-only home cannot hold a lock: the cache is then written without one. A read-only cache takes nothing, silently. **Worst case:** two homes, or two machines, write the list of one subject in one cache at the same moment, and one entry is lost. An install writes only the signature it accepted, so homes with the same signers write the same entry and lose nothing. With different signers, an offline install that needs the lost signature refuses. The next online install of that package in a new home with this cache writes it again. A second read after the rename, as the registry fallback does, only makes the moment shorter, so there is none.

**Lifetime**
- **C-006** **The home keeps what an installed package reaches.** `ocx clean` and `--purge` follow two more kinds of edges: a `referrers.json` names the manifests it lists, and a manifest names its config and its layers. They are followed through all levels, and each entry is visited once, so lists that name each other end the walk. The children that the image index of a package names are not followed, or one platform would keep all of them; today's edge from a child to its index stays. Rule sets are covered. After a run that finished, no kept entry names something the run deleted. An interrupted run can leave a dead name: C-009 treats it as absent, and the next run removes the naming entry too, unless a package needs it again.
- **C-007** The edges join the pass that opens every blob of the home today, with its limits (`PM/garbage_collection/reachability_graph.rs:210-268`). **A read error deletes nothing:** when a list or a manifest is there but cannot be read, clean keeps all blobs of this run and warns with the path. Today such a manifest loses its edges without a word. A file that can be read but is no index names nothing, with a warning; so does a digest that is no digest. Clean never walks the cache or a blob directory, which have no roots.
- **C-008** **The cache keeps what was used last.** `ocx cache prune` does not change: it opens no manifest and no list, and removes the entries unused for longest until `--max-age` and `--max-size` hold (`crates/ocx_util/src/retention.rs:32-57`). What counts as a use does not change either: **only the cache's own reads and writes count.** A read of an entry, and a write that finds the entry already there, set its time to now when it is more than one day off (`record_use`, `OCI/blob_lookup/stream.rs:57-71,204`; `OCI/blob_lookup/writer.rs:678`). An install that finds a layer in the home does not ask the cache (`PM/pull.rs:1286-1292`), so it does not set the time of the cached copy. That copy may age and go, which leaves room for what other homes do read from the cache (owner). The list follows the same rule: a read of `referrers.json` in the cache is a use.
- **C-009** **A package that is only partly in the cache is a normal state.** No rule keeps a manifest and its layers together, there is no order between them, and nothing is deleted because a manifest was deleted. So a layer that a newer version shares stays while it is used. **A cache problem never fails a command that may download:** an entry that is missing, damaged, unreadable or unwritable is at most one warning, and the blob comes from the registry. That is today's behaviour (`test/tests/test_blob_cache.py:619,665,707`, `test_cache_processes.py:93`), and it now covers `referrers.json` in the cache too. Only a command that may not download refuses, above all one with `--offline`. `ocx cache prune` called by itself still reports what it could not remove. In a list of any place, an entry whose manifest or data is missing counts as absent, and the next place is asked. Nobody tidies the list: a dead entry does no harm and becomes valid when the referrer is stored again. When no place has the signature, an offline install or `vendor` asks the registry as its last round, as today, and ends with 69 `registry_unavailable`. `ocx package import` has no such round and ends with 79 `no_signatures_found`. A missing package layer is 81 `offline_mode`, a missing package manifest 81 `offline_manifest_missing`, both as today.

**Reading**
- **C-010** One function reads the list of one place: a regular file, no link followed, at most 4 MiB and 4096 entries, with the decoder of the registry's fallback tag (`decode_fallback_index`, `OCI/client/transport.rs:68`). An entry counts as a referrer when its manifest, checked by digest, names the requested subject and has a requested type, and its data is there. An entry with one of the three tags answers that tag, whether it is a referrer too or not. Several descriptors of one digest count as one entry with all their annotations. At most 256 entries count per round, after the round has picked accepted or other entries (C-012), and at most 64 MiB of manifests are read for one list, so a planted list cannot keep a check busy. A file that is no index means this place has no referrers, with one warning, and a writer replaces it. A read error is a warning too, and a writer then leaves the file alone: an install goes on, an import fails with 74 when it is a list of the home.
- **C-011** Reads by digest do not change: home, blob directories, cache, registry, and the bytes are hashed every time. So `ocx --offline package verify <repo>@<SBOM digest>` keeps working, because the SBOM's manifest is a normal entry with its own list.
- **C-012** Rounds of an offline install, a `vendor` and an import check: the accepted entries of the home, then each blob directory (for an import the export first), then the cache, then the other entries of the home. Each is its own round with today's limits, 8 signatures in digest order (`SIGN/pipeline.rs:58,2400-2407`), so bad signatures of one place never use up the limit of another. `ocx --offline package verify` uses the same rounds without the cache, then the registry. `ocx --offline package sbom` lists the home and the blob directories and names every SBOM it finds. An online install and an online `package verify` ask only the registry, as today. The subject is the platform manifest, so a signature on the index never satisfies an install.
- **C-013** A local read of one of the three tags answers with the manifest of **every** entry of the round that carries the tag, in digest order. A registry answers with one manifest or none. So `fetch_sidecar_manifest` (`SIGN/pipeline.rs:2177-2189`), the one reader behind `.sig`, `.att` and `.sbom`, returns a list, and its callers try one after the other. Each counts against today's limit of its check, 8 signatures per round. Every other tag stays "not found". No entry is passed off as a referrer with a `subject`, so the conditions for reading a tag, the order and the reported `discovery_method` are the same as online: bundles, then simplesigning referrers, then the `.sig` tag. A refused bundle ends the check before the other two (`SIGN/pipeline.rs:1078-1079,1116,1213-1286`). **This order holds inside one round.** Whoever fills a local place can leave the bundle out, so a rule across places would protect nothing, and one bad export could block a good cache. What is accepted is still a genuine signature by a listed signer.
- **C-014** The verdicts of `ocx_sign` do not change. The subject named in the signed text proves a `.sig`, the signed statement proves an `.att`, both checked as online. Nothing proves an `.sbom`, so it stays listed and never verified. Besides the list of C-013 there is one small change: `read_sidecar_tag` returns the manifest it read, which it drops today (`SIGN/simplesigning_read.rs:107-122`), and names the registry it came from, so that `SignatureSource` carries `manifest` and `image` for a `.sig` as it does for a referrer.

**Writing**
- **C-015** An install adds only the signature its check accepted, with the tag when it was found through one. The home always gets it, with `accepted`. The cache gets it, without `accepted`, only when the check read it from a registry (`signature.source.image` is set after the round); today the write is unconditional (`PM/auto_verify.rs:435-437`). A signature that the check read from the cache counts as used by that read (C-008). A cached subject may have no `data`; then the read of its `referrers.json` sets the time of that file, because a prune goes by the newest file of such an entry. In the home and in an export the subject's `data` must exist; a home that does not hold it gets no list, with a warning, because clean would not see it. In the cache the entry is created when missing, because the manifest may live only in the home. A signature manifest with more than 16 layers is verified online but not kept, with a warning (`PM/auto_verify.rs:471,979`), so an offline install of that package refuses.
- **C-016** Merge rules. A list has two sources: the referrers API or its fallback tag `<alg>-<hex>`, and cosign's tag-based discovery.
  - **A merge only adds.** It is a union by digest. It removes no entry and moves no tag from one entry to another. An entry that the registry no longer lists stays, and several entries can carry the same tag. Only an export, which writes its lists new, picks one per tag (C-018).
  - **One descriptor per digest** is what a writer writes, with one more only for a manifest behind a second cosign tag, because an annotation holds one value. A reader takes all descriptors of a digest together. No repeat of a digest or a tag makes a file invalid. A media type or artifact type of more than 128 characters is left out of the entry, so 4096 entries always fit in the 4 MiB; a reader goes by the manifest.
  - **`accepted` stays on its entry** in the home. Everywhere else a merge ignores and drops it.
  - **A full list** is the one case where a merge gives up an entry: a new entry from a check or a registry takes the place of the last entry that no check accepted, with a warning. A new entry from an import is left out, with a warning.
- **C-017** An import adds everything the export lists to the home, under today's limits: 256 referrers, 4096 names, 256 KiB per manifest, 64 MiB per blob, 1 GiB per package, 8 levels. It builds each entry new from the manifest and takes over only the cosign tags. An entry gets `accepted` when the check of this import accepted it. The check covers the package, its index and a rule set, and reads the home, the export, the attached directories and the cache, never the registry (C-009). It runs only when the package is unpacked.
- **C-018** An export writes everything from both sources, in one list for every manifest whose referrers it asked for, also an empty one. It merges the registry's answer, the accepted entries of the home and all entries of attached directories and of the export directory itself. Other entries of the home stay out, as today. Entries from elsewhere are built new as in C-017, so no `accepted` gets in. For the platform manifest and its index it also asks for the three tags, one HEAD each. **When the registry answers a tag with a manifest, only that manifest carries the tag in the export**, because a registry has one manifest per tag. A stored entry loses the tag there, and is left out when it was known only through it. On a 404 or a failure the stored ones are written. A 404 counts as answered, any other failure like a failed referrer listing. `complete` is written only when everything was answered and nothing was skipped or cut. An entry that only a stored list names never ends an export: when its manifest or its data is missing or damaged, it is left out with a warning. Without a registry, a `complete` in an attached directory counts as the answer; without either the export ends with 81 and names `--no-referrers`, as today. A failed question about a manifest for which nothing is stored ends the export with that failure, as today; this includes a stored signature that has no list of its own.
- **C-019** `package copy` from a directory takes the same entries as an export. It always asks the source for referrers and for the three tags, joins the answer with the stored ones, and pushes for each tag the manifest the source named. Only when the source cannot be reached are the stored ones sent alone: without a warning when `complete` is there, else with the one that exists today. When nothing is stored for the manifest asked about, the copy fails, as in C-018. An entry that only a stored list names is read from this machine alone, and a bad one is left out with a warning. When the source names no manifest for a tag and two stored entries claim it, the copy pushes none for that tag and warns with its name. Today a `complete` directory skips the question (`OCI/copy.rs:512`).
- **C-020** One type in `ocx_oci::blob_lookup` owns the file name, the annotations, reading, merging and the question what an entry names. The check, `package sbom`, import, export, copy and clean use it. A test in `test/lint/` fails when other production code spells `referrers.json` or `sh.ocx.referrers`.
- **C-021** Without `--offline`, a stored referrer, a stored tag and `complete` never skip a request for the referrers or the tags of a subject. This holds for an install, `package verify`, `package sbom`, an export and `package copy`. A manifest or blob asked for by digest may come from a local copy, because it cannot change.

### Concepts

| Concept | This branch | marker | nested | list |
|---|---|---|---|---|
| In every form: what names a referrer, accepted or not, complete or not, cosign tags | 4 | 4 | 4 | 4 |
| Lock for the list | 0 | 0 | 0 | 1 |
| Links from a package to its referrers | 1 | 0 | 0 | 0 |
| Edges to referrers in `ocx clean` | 0 | 1 | 1 | 1 |
| Listing limits | 3 | 2 | 2 | 2 |
| Reader that remembers where a manifest lies | 0 | 0 | 1 | 0 |
| **Sum** | 8 | 7 | 8 | 8 |

The number does not fall. What falls is the kinds of files beside `data`: two directories and `.complete` today, one file after. The rule for a use of the cache (C-008) is the same in every form and is not counted.

### User scenarios

| ID | Given | Command | Expected |
|---|---|---|---|
| S-001 | signed package, installed online | `ocx clean`, `ocx --offline package verify <pkg>` | 0, 0 |
| S-002 | as S-001 | `ocx package uninstall <pkg>`, `ocx clean` | 0, 0; list, manifests and data of the signature are gone |
| S-003 | two imported packages with the same SBOM document | uninstall one, `ocx clean`, `ocx --offline package sbom <other>` | 0; the document was stored once and is still there |
| S-004 | imported rule set with a signature, `OCX_PATCH_SNAPSHOT` names its snapshot | `ocx clean` | 0; signature and data are there |
| S-005 | package with three layers, one of them deleted from the cache | online `ocx package install <pkg>` in a new home, same cache | 0, no warning; exactly that layer is downloaded |
| S-006, S-007, S-008 | cache in which one file was deleted by hand: the package manifest, a layer, or the signature data | the same install | 81 `offline_manifest_missing`; 81 `offline_mode`; 69 `registry_unavailable` |
| S-009 | home with an accepted signature, then an import that brings 20 bad ones | `ocx --offline vendor -o ./tools <pkg>`, `ocx --offline package verify <pkg>` | 0, 0 |
| S-010 | package signed only with a `.sig` tag, installed online | `ocx --offline package verify <pkg>` | 0 |
| S-011 | the same package, exported | `ocx --offline --blob-dir D/blobs package install <pkg>` in a new home with only the index; `ocx --offline package import D` in an empty one | 0, 0 |
| S-012 | package with only an `.sbom` tag, exported | `ocx package import D`, `ocx --offline package sbom --no-verify <pkg>` | 0, 0; listed with `verified: false` |
| S-013 | `.sig` tag moved at the registry, old copy in the cache | online install in a new home, same cache | 0; the cache's list names both manifests, both with the tag |
| S-014 | complete export, source registry unreachable | `ocx package copy` from it | 0; referrers and tags copied, no warning |
| S-015 | signature from an attached export, empty cache, new home with only the index | `ocx --offline --blob-dir D/blobs --cache-dir C package install <pkg>` | 0; no signature in `C` |
| S-016 | `read_only = true` for the cache | online install; `ocx cache prune --max-age 30d` | 0, nothing written; 81, `cache_read_only` |
| S-017 | two installs of one signed package at the same time | `ocx package install <pkg>` twice | 0, 0; one entry for the signature |
| S-018 | unsigned package whose one referrer is an image index, signers are configured | `ocx package export -o D <pkg>`; then `ocx --offline package import D` in a new home | 0, one warning, no `complete`; 79, "referrers were not exported" |
| S-019 | home filled by an import, no export attached, a cache that holds the archives | `ocx --offline package export -o D <pkg>` | 81, names `--no-referrers` |
| S-020 | home with an entry that no check accepted and the registry does not list | `ocx package export -o D <pkg>`, online | 0; the entry is not in `D` |
| S-021 | home of 32 characters, registry of 25, everything above stored | list all paths below `blobs/` | none longer than 120 |
| S-022 | import without configured signers brings a refused bundle and an old `.sig`; then signers are configured | `ocx --offline package verify <pkg>` | refused, as online: neither has `accepted`, so both are in the last round, and after the refused bundle the check does not read the tag |
| S-023 | home that has a layer from another version, its cached copy is 40 days old | online `ocx package install <pkg>` of a package that needs the layer, `ocx cache prune --max-age 30d` | 0, 0; the cached layer is deleted, because the install never asked the cache for it |
| S-024 | attached export with a signed SBOM | `ocx --offline --blob-dir D/blobs package export -o E <pkg>` | 0; the SBOM and its signature are in `E`, each list has `complete` |
| S-025 | signature stored in the home and the cache, a second one added at the registry | online `ocx package verify <pkg>`; online install in a new home, same cache; online `ocx package export`; `ocx package copy` from a complete older export | each asks the registry for the list; `verify`, export and copy show or carry the second one |
| S-026 | imported package with a signed SBOM | `ocx --offline package verify <repo>@<SBOM digest>` | 0 |
| S-027 | attached directory whose list marks a bad signature `accepted` and itself `complete` | `ocx --blob-dir D/blobs package install <pkg>`, online and with `--offline` | the same verdicts as without the two marks |
| S-028 | two homes with different signers, one cache, one entry lost | `ocx --offline package install <pkg>` in a new home that needs the lost one; then online; then offline in another new home | 77 `publisher_mismatch`, because the cache still holds the signature of the other signer; 0; 0 |
| S-029 | cosign signature with a `subject`, found through the API and through the `.sig` tag; then the tag moves | `ocx package export -o D <pkg>` before and after the move | one entry with the tag; then two entries, and only the new one has the tag, because the registry answered |
| S-030 | home with an accepted `.sig`, an export from elsewhere that lacks it and has another one, which no check accepted | `ocx package import D`, `ocx --offline package verify <pkg>` | 0, 0; the home lists both with the tag, only the first has `accepted`, and its data is still on disk |
| S-031 | home with an accepted `.sig`; then the configured signers change, and a later export has a newer `.sig` by the new signer | the same two commands | 0, 0 |
| S-032 | home in which one `referrers.json` cannot be read (no permission) | `ocx clean` | 0, a warning with the path; no blob is deleted |
| S-033 | another process holds the lock of the home's lists | `ocx package install <pkg>`; `ocx package import D` | 0 with a warning; 74 |
| S-034 | cache with two versions that share most layers; an empty home then installed the newer one through this cache | `ocx cache prune --max-size` with room for the newer one | 0; only entries of the older version leave, no shared layer |

**Mixed and partial cases.** An online install stores only the signature that its check accepted, so a home that lists one of many is the normal case. "Registry gone" means that every request to it fails.

| ID | Given | Command | Expected |
|---|---|---|---|
| S-035 | registry with a bundle by a listed signer and a `.sig` tag | online `ocx package install <pkg>`; registry gone, `ocx --offline package verify <pkg>` | 0, 0; the home lists only the bundle, and nothing asked for the `.sig` tag |
| S-036 | bundles by the signers A, B and C, only B is listed | online `ocx package install <pkg>` | 0; the home lists only B, and no signature is read after B passed |
| S-037 | home of S-036, whose saved signer list now names only C | `ocx --offline package verify <pkg>`, first with the registry gone, then with the registry back | 77 `publisher_mismatch`; 0 |
| S-038 | registry with a signature, an SBOM referrer and an `.sbom` tag, home after an online install | registry gone, `ocx --offline package sbom <pkg>` | 69 `registry_unavailable`, never an empty list |
| S-039 | a bundle by an unlisted signer and a `.sig` by a listed one | online install; `ocx package import D` of a complete export in a new home | 77, 77; the `.sig` does not answer for the refused bundle |
| S-040 | home of S-036, complete export with A, B, C, a `.sig` tag and a signed SBOM | `ocx package import D`; registry gone, `ocx --offline package verify <pkg>`, `ocx --offline package sbom <pkg>` | 0, 0, 0; every entry is listed once, and B is still `accepted` |
| S-041 | two exports without `complete`, one has the bundle, the other the `.sig` tag and the SBOM | import both, in either order | 0, 0; the home has the same list both times |
| S-042 | home whose list names a signature with its data deleted by hand, attached export with a good `.sig` | registry gone, `ocx --offline --blob-dir D/blobs package verify <pkg>` | 0; the entry without data counts as absent |
| S-043 | home of S-035, a cache that holds the archives | online `ocx package export -o D <pkg>`; `ocx --offline package export -o E <pkg>` | 0, `D` has the bundle and the `.sig` and is `complete`; 81, names `--no-referrers` |
| S-044 | registry without the referrers API, so the list is the fallback tag `sha256-<hex>` | S-035, S-036 and S-040 | the same results |
| S-045 | one package per form: bundle, signature referrer, `.sig`, `.att`, `.sbom`, bundle with `.sig`, SBOM referrer with `.sbom` | `verify` and `sbom` online; then offline from an import, and from the attached export | the same exit code and the same rows in all three places. The registry may be gone where `verify` found a signature or `sbom` an SBOM; elsewhere the command still asks it, because a stored list cannot say that the registry holds nothing else |
| S-046 | attached directory whose list names a good signature and a damaged one that the registry does not know | online `ocx --blob-dir D/blobs package export -o E <pkg>`; `ocx package copy` with the same directory | 0, 0, one warning each; the good one is carried, and the list in `E` has no `complete` |

### What is deleted

- The marker functions, `referrers/`, `.complete` and `carried/` in `OCI/blob_lookup/markers.rs`, `BlobCacheDir::write_marker`, `LookupTransport::with_carried`, `Client::with_carried_listing`; the warning that skips cosign tags and the field `leaf_from_lookup` (`OCI/copy.rs:290-293`).
- The marker methods of `BlobStore` (`crates/ocx_store/src/file_structure/blob_store.rs:139-199,213-223`; `list_all` between them stays, clean needs it), `OverlayMode::Live` and `live_over_client`, which no production code uses.
- The marker writers in `PM/export.rs:753-768` and `PM/auto_verify.rs:1006-1020`, the separate limit of 256 names for the cache (`PM/auto_verify.rs:368-373`), and the path spelled out in `OCI/blob_lookup/transport.rs:198`.
- The links from a package to its referrer content (`PM/auto_verify.rs:456-458`, `PM/import.rs:956-959`) and the list `Carry.kept` (`PM/import.rs:1112`).

### Older records

- [adr_package_export_import.md](./adr_package_export_import.md) **line 262**: an export now carries the three cosign tags, and the warning goes away. **Line 547**: the cosign half of that follow-up is done; `__ocx.desc` stays out. **Decision 1**: `referrers.json` replaces the marker layout. **Decision 5**: no markers; limits as in C-010 and C-017. **Decision 8**: the prune and what counts as a use stay (C-008), a gap is normal (C-009), and the cache write rule is C-015. **Decision 10**: an import writes entries of a list, not markers and links. **Decision 12**: `.complete` becomes the annotation `complete`.
- `website/src/content/docs/guides/verify-installs.mdx:153` says that signatures which exist only as a cosign `.sig` tag are not kept. That sentence goes. `cache-on-ci-runners.mdx:115` describes the order of a prune and gets what counts as a use (C-008: a read or write of the cache, not a layer found in the home) and what a gap does (C-009).

## Interface changes

::::interface-change[Packages signed only with a cosign tag]{#ic-cosign-tag surface=cli-commands kind=added compat=compatible}
Install, import, export, `verify`, `sbom` and `vendor` work offline with the three cosign tags.

:::example[Offline after an online install]{#ex-cosign-tag mode=pseudo side=after shape=cli}
```console
$ ocx package install <pkg>
$ ocx --offline package verify <pkg>
<verified; before, exit 79>
```
:::
::::

::::interface-change[Layout of an export and of the blob cache]{#ic-export-layout surface=cli-commands kind=changed compat=compatible}
No release wrote the old layout. An export of an earlier test build counts as an export without signatures.

:::example[Export of an earlier test build]{#ex-export-layout mode=pseudo side=after shape=cli}
```console
$ ocx --offline --blob-dir old/blobs package install <pkg>
<exit 69, no signature found locally and no registry; export the package again>
```
:::
::::

::::interface-change[Machine names of the cosign tags]{#ic-machine-names surface=cli-json kind=changed compat=breaking}
| Where | Before | After |
|---|---|---|
| value of `discovery_method` | `sidecar_tag` | `cosign_tag` |
| attestation and push reports | `sidecar_digest` | `cosign_tag_digest` |
| copy report | `sidecar_conflicts`, `copied_sidecar_count` | `cosign_tag_conflicts`, `copied_cosign_tag_count` |
| error slug, same exit code | `sidecar_requires_signature` | `cosign_tag_requires_signature` |

:::example[Copy report]{#ex-machine-names mode=pseudo side=after shape=cli}
```console
$ ocx --format json package copy <source> <target>
<"copied_cosign_tag_count": 1; before, "copied_sidecar_count": 1>
```
:::
::::

:::evidence[A cosign tag works offline]{#ev-cosign-tag level=black-box source=planned result=not-run covers=ic-cosign-tag step=P1.2}
Test: test_a_cosign_tag_signature_verifies_offline_after_an_online_install
:::
:::evidence[An old export is refused clearly]{#ev-export-layout level=black-box source=planned result=not-run covers=ic-export-layout step=P1.2}
Test: test_an_export_with_marker_files_counts_as_not_exported
:::
:::evidence[The new names are in the reports]{#ev-machine-names level=unit source=planned result=not-run covers=ic-machine-names step=P1.6}
Test: discovery_method_slugs_are_frozen
:::
:::not-verified{#nv-1}
- Nothing in this record was built or run. Claims about code come from reading it.
- Path lengths are computed, not measured on Windows.
:::

## Non-Functional Requirements

| Quality | Effect |
|---|---|
| Security | Every accepted signature is verified as before. A planted list can cause a refusal in its own round. It never makes a check pass. An import also keeps blobs of a signature manifest that the check did not read: a config of its own (`test/tests/test_publisher_trust_offline.py:600`), or the other signatures of a cosign manifest. Limits and digests bound them. |
| Latency | An online install sends no new request when a bundle is accepted. When the `.sig` tag is the accepted one, a blob the check did not read costs one GET if no local copy exists. An export adds three HEADs per platform manifest and three for the index. |
| Scalability | `ocx clean` reads one more small file per subject, not measured. A prune reads nothing new. |
| Availability | An online command never fails because of the cache. An offline install needs the manifest, its layers and the signature data. When one is missing it refuses, and one online install in a new home heals the cache. |
| Operability | One readable file shows what a place knows about a subject. Its name has no leading dot, because some upload tools skip hidden files. |
| Cost | No new service and no new dependency. Shared data is stored once. |

## Implementation Plan

1. [x] **P1.1** `ocx_oci`: the one owner type, its reader and its merge under the lock, local tag reads (C-001 to C-005, C-010, C-011, C-013, C-016, C-020).
2. [x] **P1.2** Switch the check, `verify`, `sbom`, import, export and copy; the small change in `ocx_sign` (C-009, C-012, C-014, C-015, C-017 to C-019, C-021). Needs P1.1.
3. [x] **P1.3** The edges in clean (C-006, C-007), and the time of a cached `referrers.json` when it is read (C-008). Needs P1.1, lands with P1.2.
4. [x] **P1.4** Deletions, the links included. Needs P1.2 and P1.3.
5. [x] **P1.5** Guides (`verify-installs`, `cache-on-ci-runners`, `export-and-import`, `storage`, `clean-up`), `agentic/rules/subsystem-file-structure.md`, the older record, the help text in `crates/ocx_cli/src/options/referrers.rs`, and the tests that pin the old layout. **The term:** a glossary entry `tag-based-discovery`, category `signing`, in `website/src/data/glossary.json` (page from `task website:glossary:generate`), with the variants "tag-based discovery", "cosign tag" and "cosign tags". It links to a short section `{#tag-based-discovery}` in `website/src/content/docs/explanation/signing.mdx` after "Publishing a Referrer", built from the paragraph at line 222. The section sets three things apart (the referrers API, the fallback tag `sha256-<hex>`, cosign's tags `sha256-<hex>.sig`, `.att`, `.sbom`) and says what is kept for offline use. Definition of the entry: "Finding a package's signatures, SBOMs and attestations through cosign's tags, such as `sha256-<hex>.sig`, instead of the Referrers API."
6. [x] **P1.6** A commit of its own, only a rename: "sidecar tag" becomes "cosign tag" in docs, help text, messages, comments, test names and identifiers (`SidecarTag`, `SidecarKind`, `read_sidecar_tag` and so on) of `ocx_oci`, `ocx_sign`, `ocx_package_manager`, `ocx_cli` and `test/`. "Sidecar" alone keeps its one glossary meaning, the metadata file beside an archive. Needs P1.5.
   - **Glossary:** the entry gets `avoid` "sidecar tag" and "sidecar tags", and the two `except` rows of "sidecar" go (`website/src/data/glossary.json:1444-1445`). They land here, not in P1.5, because the glossary test is red while the old name is still in use.
   - **Machine names:** the five of [Interface changes](#interface-changes). `DiscoveryMethod` takes its JSON value from the variant name (`OCI/referrer/discovery.rs:13-33`), so both change at once. The interface contract asks for a `!` commit subject; one `[[break]]` entry per finding in `crates/ocx_schema/contract/ledger.toml`, `reports` with every root it reaches and `errors` with `["*"]`; version baseline + 1 on each listed root; regenerated goldens in `crates/ocx_schema/tests/golden/` and `crates/ocx_sdkgen/tests/golden/`. `ocx-mirror` links `ocx_oci` and `ocx_sign`, so its update belongs to the same change series (`task satellite:verify`).

## Validation

- [x] S-001 to S-046 run as acceptance tests, the mixed and partial cases against the registry's request log (`test/tests/test_referrer_storage.py`, `test/tests/test_referrer_storage_mixed.py`; the read-only cache of S-016 in `test/tests/test_cache_read_only.py` and `test/tests/test_cache_prune.py`).
- [x] A security review of the code covers C-003, C-006, C-007 and C-010 to C-018. The test of each fix was seen failing with that fix undone.
- [ ] Each contract has a test that was seen failing first. Recorded for the fixes of the security review only.

## Open questions

None. Answered by the owner on 2027-01-01:

1. **Merge before 0.7.0 is tagged:** yes. The first release that writes exports and caches knows only this form.
2. **Links from a package to its referrer content:** they go, see [Consequences](#consequences).
3. **Referrers from the API and from the cosign tags:** merged into one list, see C-016.
4. **A package that is only partly in the cache:** partial deletion is fine, see C-009. This withdraws an earlier yes to keeping layers as long as their manifest. What the home already has does not count as a use of the cache, see C-008.
5. **The five machine names:** renamed with 0.7.0, see P1.6.

## Changelog

| Date | Author | Change |
|------|--------|--------|
| 2027-01-01 | architect | Initial draft, then the manifest inside the subject, then one `referrers.json` per subject (owner) without links (owner) |
| 2027-01-01 | architect | A merge only adds; a read error in clean deletes nothing; no graph for the cache, a gap is normal (owner); "cosign tag" replaces "sidecar tag" (owner) |
| 2027-01-01 | architect | C-008: only the cache's own reads and writes count as a use; an install no longer marks what the home already has (owner) |
| 2027-01-01 | architect | Mixed and partial cases S-035 to S-045 (owner); definition of the glossary entry |
