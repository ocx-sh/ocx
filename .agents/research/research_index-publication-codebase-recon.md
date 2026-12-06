# Research: Index publication and versioning — codebase recon

## Metadata

**Date:** 2026-12-05
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/index-as-oci-artifact.md` — where index versioning and publication should live: (a) static files over HTTPS, (b) OCI artifacts in a registry, (c) both, one derived from the other
**Expires:** 2027-03-05 (code facts; re-verify against the tree before citing)

Lane: codebase recon (hex-discuss entry wave). Findings only, no recommendation. Paths are
relative to the ocx repository root unless they start with `/home/mherwig/dev/ocx-sh/index`,
which is the local checkout of the `ocx-sh/index` repository.

Local checkouts: `/home/mherwig/dev/ocx-sh/index` exists and was read.
`/home/mherwig/dev/ocx-indexbot` and `/home/mherwig/dev/ocx-catalog` are absent; the bot and
catalog code sits inside `ocx-sh/index`. `/home/mherwig/dev/ocx-sh/ocx-mirror` exists and was
not opened.

## Direct Answer

### 1. Publication today

- The source of truth is the git repository `ocx-sh/index`, one file per package at
  `p/<ns>/<pkg>.json` (`.claude/artifacts/adr_public_index_registry_indirection.md:70-76`).
  Announce pull requests write only `p/` and the content-addressed objects; `c/index.json` is
  never edited in a pull request (`.claude/artifacts/adr_servable_index_snapshot.md:480-484`).
- `indexbot render` plus `ocx-catalog build` render `dist/`. The catalog and `config.json` are
  written second; swapping the order silently deletes them
  (`/home/mherwig/dev/ocx-sh/index/.github/workflows/render-deploy.yml:126-143`).
- Deploys go to two hosts: the Cloudflare Pages project `ocx-index` through
  `wrangler pages deploy dist` (`render-deploy.yml:161-166`), and a Bunny edge storage zone
  through `scripts/bunny-upload.mjs dist`, which uploads changed files
  (`render-deploy.yml:263-291`). `index.ocx.sh` is served from Bunny, with Cloudflare as the
  DNS rollback.
- Triggers are push, a dispatch fired after a bot merge, and a `*/15` cron. The cron measured
  only 8 of the 45 expected runs, with a worst gap of 3.7 h (`render-deploy.yml:20-28`).
- **Atomicity.** The claim "atomicity is free" rests on the Cloudflare Pages deploy being
  atomic (`/home/mherwig/dev/ocx-sh/index/.claude/artifacts/adr_enumeration_index.md:372-376`)
  and predates the Bunny upload. The Bunny upload is per file. Orchestrator check, same day:
  `/home/mherwig/dev/ocx-sh/index/scripts/bunny-upload.mjs:2-9` states the order — content
  objects first, then package roots, then `c/index.json` and `config.json` — so a root never
  names a missing object, but a new root can be served beside the old catalog. The client
  treats mixed generations as real: `TrustFailure::refetchable` says "a deploy that was
  mid-flight serves a catalog, its signature or a root from two generations"
  (`crates/ocx_index/src/catalog_verifier.rs:82-84`).
- **Generation identifier.** None. There is no version, build id or timestamp for a whole
  render. The only whole-tree fingerprint is the digest map in `c/index.json`, one `sha256`
  per root (`adr_enumeration_index.md:258-266`). Signing adds `expires`. The workflow tracks
  the deployed git head (`render-deploy.yml:90-92`), which is not served to clients.

### 2. Client read path

- Wire sequence for a cold resolve against an index source: `config.json`, then
  `p/<repo>.json`, then `p/<repo>/o/<algo>/<hex>.json`
  (`.claude/artifacts/adr_servable_index_snapshot.md:81-82`;
  `crates/ocx_index/src/ocx_index.rs:645,687,726-732`). Three GETs.
- With signing on, the client also fetches the catalog and its signature. It reads the catalog
  once per process, holds it as a snapshot, and checks each root against the catalog's digest
  (`ocx_index.rs:978-992`).
- On a verdict where `refetchable()` is true it re-reads once uncached
  (`Freshness::Revalidate`): a root digest mismatch, a missing root, a package absent from the
  catalog, an invalid signature, a rollback. After a root mismatch it refreshes the snapshot
  once per source per process and judges again (`ocx_index.rs:958-973`). `Unsigned`,
  `Unfetched`, `Expired` and `Unrecognized` are final.
- **Conditional requests.** None. `IndexTransport::get` says "never a not-modified outcome"
  (`ocx_index.rs:92-94`), a 304 on an unconditional GET is refused, and the `.etag` sidecar was
  removed (`crates/ocx_index/src/store.rs:774-779` deletes leftovers). Decision D13 of the
  public index ADR, conditional GET with ETag, is not implemented in the client.
- **Plain OCI registry source.** `OciIndex` derives the index from the registry's tags API.
  Its request count was not traced.
- **Local copy as lock.** `$OCX_HOME/index/<source>/` pins both tag to digest and logical to
  physical routing (`.claude/rules/subsystem-oci.md:14-20`). A pin moves only under an explicit
  command. A default-mode resolve makes no network request once the tag is committed.

### 3. Signing

- `ocx index sign <DIR>` reads `c/index.json`, sets `expires` (`--expires-in-days`, 0–366) and
  rewrites the file (`crates/ocx_cli/src/command/index_sign.rs:39-65,311-313`).
- It signs an in-toto statement with `INDEX_CATALOG_PREDICATE_TYPE`, predicate `{registry}`
  (`index_sign.rs:317-322`), DSSE-signed, bundle written to `c/index.json.sigstore.json`
  (`crates/ocx_index/src/wire.rs:17`). Keyless by default, or `--key`. Only the catalog bytes
  are signed; each root is bound by the catalog's digest map.
- Freshness: `expires` is inside the signed bytes. The client keeps a per-source high-water
  mark in `state/index_catalog/<sha256(namespace)>.json` and refuses a catalog whose `expires`
  is below it with `index_catalog_rollback` (`crates/ocx_index/src/catalog_verifier.rs:298-330`).
  Mode: `index_signature = off|warn|enforce`.
- The index signature is a static sibling file at a fixed path. Package signatures are OCI
  referrers found through the Referrers API.
- TUF over the index was dropped, so the index is signed the way a package is
  (`.claude/artifacts/adr_publisher_trust_distribution.md:16-28`).

### 4. Existing OCI-artifact publishers that are not packages

- `config.v2`: image-manifest artifact, `artifactType` `application/vnd.sh.ocx.config.v2`,
  config blob `...config.v2+toml` (at most 64 KiB), zero layers
  (`.claude/artifacts/adr_patch_config_v2.md:46,245`).
- `patch.v2`: `application/vnd.sh.ocx.patch.v2`, `...+toml` (at most 1 MiB), zero layers
  (`adr_patch_config_v2.md:246`).
- Versions are tags, using the shared cascade algebra, with an
  `org.opencontainers.image.version` annotation (`adr_patch_config_v2.md:47,268-269`). A tag
  writer never builds an image index.
- Signatures are referrers, verified when a document enters accepted state
  (`adr_patch_config_v2.md:69`). Readers check `artifactType` and fall back to
  `config.mediaType` (`adr_patch_config_v2.md:255`).
- Reusable pieces: `DocumentKind::artifact_type()`
  (`crates/ocx_package_manager/src/patch/admit.rs:647`), `cascade()`, the raw-manifest tag
  writer, referrer signing, the registry client with its auth.
- `ocx package copy` refuses a document artifact (`adr_patch_config_v2.md:784`); `oras cp -r`
  moves one.
- Not read: how a client locates the config document (pointer, tag, auth).

### 5. Where "index as OCI artifact" was considered

- Deferred: "Index published as OCI artifact for air-gapped mirrors (ocx-mirror consumes
  catalog the same way it mirrors packages)"
  (`.claude/artifacts/adr_public_index_registry_indirection.md:376`).
- Deferred: "Root-pointer + digest-named immutable shards (TUF/OCI-style layout) is the
  documented upgrade, not v1" (`adr_public_index_registry_indirection.md:215`).
- Rejected: the server-side OCI facade, "Killed by the 'zero prod moving parts' driver"
  (`adr_public_index_registry_indirection.md:158-162`); named again in
  `/home/mherwig/dev/ocx-sh/index/.claude/artifacts/research_index_enumeration_prior_art.md:108-111`.
- Rejected: TUF over the index (`.claude/artifacts/adr_publisher_trust_distribution.md:16`).
  `.claude/artifacts/adr_servable_index_snapshot.md:718-726` records that signing needs a
  re-canonicalized form because `ensure_ascii` conflicts with JCS.
- Context only: Helm moved to OCI storage to escape a monolithic `index.yaml`
  (`research_index_enumeration_prior_art.md:75-84`), cited as a lesson on inlined metadata.

### 6. Constraints an OCI-hosted index would meet

- `[registries."<ns>"] index` selects the index protocol by field presence, with no probing,
  and one remote per namespace (`.claude/rules/subsystem-oci.md`, "Index component model").
- The `[mirrors]` `index` role overrides the base URL for index fetches, with replace
  semantics and no egress fallback.
- The scheme set is closed: `https`; `http` gated by `OCX_INSECURE_REGISTRIES`; `file` with an
  empty authority and an absolute path. Anything else is `InvalidIndexUrl`, exit 78
  (`.claude/artifacts/adr_servable_index_snapshot.md:410-413`). An `oci://` index base would be
  a new scheme and a one-way door.
- "Zero production services" is the stated reason the facade was rejected
  (`adr_public_index_registry_indirection.md:44,161`).
- `ocx index sync <REGISTRY>...` snapshots into a local tree that a static file server or
  `file://` can serve. `config.json` is written if absent. `regenerate` re-derives
  `c/index.json`.
- Unverified: `ocx-mirror` internals (the sync ADR says an air-gapped mirror is "one command,
  then a static file server. Zero `ocx-mirror` code."), and the bootstrap path (`setup-ocx`,
  `ocx self setup`), which was not read.

## Key Findings

| Axis | (a) static HTTPS | (b) OCI artifacts | (c) both |
|---|---|---|---|
| Read-path requests | 3 GETs cold, plus catalog and signature when signed; zero once the pin is committed | Not modelled; `OciIndex` already derives from `tags/list` plus manifests | Not measured |
| Atomic publication | Pages deploy is atomic; the Bunny upload is ordered per file, not atomic; the client refetches once to cope | A manifest digest is a natural generation id; not exercised for the index in this repository | Depends on which side is the source |
| Versioning and rollback | No generation id; rollback bound is `expires` plus a local high-water mark | Tags and digests exist; the signing rollback bound is not specified | Not modelled |
| Signing and freshness | `c/index.json.sigstore.json` at a fixed path, separate from the package referrers machinery | Referrers path already exists for documents (`config.v2`); index signing would move off the sibling-file path | Two signing paths to keep in step |
| Mirroring and air-gap | `index sync` plus a static server or `file://` works today | `oras cp -r` moves documents; `package copy` refuses them | Not modelled |
| Private-deployment auth | URL only; no index-specific auth seen | Inherits registry auth, as `config.v2` does | Not modelled |

## Negative

- ETag and conditional GET are in the ADR (D13) and absent from the client.
- "Atomicity is free" (`adr_enumeration_index.md:372`) predates the Bunny upload, and the
  client's own mixed-generation handling contradicts it.
- No generation id anywhere; the deployed git head lives only in workflow run history.
- Not read: how a client locates a `config.v2` document, and `OciIndex`'s request count.

## Leads

- Bunny deploy: `scripts/smoke-test.sh` in `ocx-sh/index` — whether the smoke test checks
  cross-file consistency after an upload.
- Catalog extraction: `/home/mherwig/dev/ocx-sh/index/.claude/artifacts/adr_catalog_package_extraction.md`
  may record how deploys are meant to work.
- Config document discovery: trace `config.v2` resolution and auth in
  `crates/ocx_package_manager/src/patch/` and `crates/ocx_config/`, to see how reusable the
  locate-and-fetch path is for another document type.
- Mirror air-gap: read `/home/mherwig/dev/ocx-sh/ocx-mirror` for how it consumes the catalog.
