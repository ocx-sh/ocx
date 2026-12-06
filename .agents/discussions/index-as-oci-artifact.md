# Discussion: Index versioning and publication as OCI artifacts

State: handed-off → dropped · Updated: 2026-12-06
Ratified: 2026-12-06 → dropped
Confidence: ratified by the owner after the restate ("I have no real problems. I just thought it may be a neat idea.", then the instruction to commit the discussion and land it on local `main`). The three research files under `## Research` are dated 2026-12-05, rest on source reading and web sources only — nothing was built or run — and expire 2027-06-05 (the codebase recon 2027-03-05).

## Intent

The owner's motive is coherence, not one missing feature. OCX already relies on OCI for
packages, managed config and patches. Publishing the index as OCI artifacts too would, in the
owner's words: make index signatures work like every other signature; give the index a real
version; let a client diff two index states by content address instead of by HTTP protocol
features; and remove one structure to publish, since a registry is there anyway. The private
case is the sharpest: a company on GitLab has a container registry, GitLab Pages performs
poorly, and any other HTTP backend is one more service to run. One technology, fewer moving
parts.

Today the index is a static tree over HTTPS. An OCI-published index is not implemented; it is
recorded as deferred, for air-gapped mirrors only, at
`.claude/artifacts/adr_public_index_registry_indirection.md:376`.

Why now: nothing. Asked which problem this solves, the owner answered that there is no real
problem today; it seemed a neat idea.

Out of scope: replacing or retiring the static HTTPS index; changing the derived `OciIndex`;
changing how `ocx-sh/index` uploads to its hosts; moving the source of truth out of git.

## Decisions

Working positions, not ratified.

- Working shape, if this is pursued: the catalog is one OCI manifest with a custom
  `artifactType`, and each package root is one blob listed as a layer descriptor. The manifest
  digest is then the index version, the signature is a referrer, a diff is a descriptor diff,
  and a publish is one tag move. The local index tree keeps its format.
- It fits as a third `IndexTransport` (`crates/ocx_index/src/ocx_index.rs:89-121`) beside
  `ReqwestIndexTransport` (`https://`) and `FileIndexTransport` (`file://`), not as a third
  index kind.
- The assistant's position moved on 2026-12-05 from "static stays primary, OCI is a derived
  snapshot channel" to "OCI is a first-class index transport". Two things moved it: a private
  operator has a registry and no static host; and an index lookup that ends in a pull already
  depends on the same registry, so the rate-limit objection mostly falls.

- Three things are kept apart (2026-12-05). The **derived** index: a plain registry read
  through its tags API, `OciIndex` (`crates/ocx_index/src/oci_index.rs`), with a catalog only
  where the registry offers `_catalog`; it carries no routing, yank or status. The **published**
  index over HTTPS: curated documents, `OcxIndex`, today. The **published** index stored in
  OCI: the proposal. The first already exists and is not what this discussion is about.
- The git repository stays the source of truth for a published index (owner's stated intent:
  index state as code). An OCI-served index therefore swaps the deploy target — a host plus a
  per-file upload becomes one push — and removes neither the repository, the bot nor the
  render. "Removes one structure to publish" narrows to "removes the host".
- The assistant's position moved again on 2026-12-05, back toward the middle: the gain is
  smaller than first stated by either side, and on GitLab — the case that motivated starting
  with private deployments — a manifest-as-catalog is capped at about 1,200 packages on
  GitLab.com and Referrers support is partial. Whether to build it now hangs on how much the
  static host hurts a private operator in practice.

- The owner's private deployment (stated 2026-12-05): self-managed GitLab, the index served
  from GitLab Pages, a few hundred packages. At about 216 bytes per descriptor a
  manifest-as-catalog for it is well under GitLab.com's 256 KB limit, and on a
  self-managed instance the operator sets `validation.manifests.payloadsizelimit`. The ceiling
  is not a constraint for this deployment.
- Speed is unproven for an OCI-served index. One blob per package root costs at least as many
  round trips as one Pages file per root, plus a token request and possibly a redirect per
  blob (redirect behaviour unverified). Fewer round trips come from fetching less — the whole
  index of a deployment this size fits one blob or one bulk file — which is a layout choice
  open to either transport.
- What only an OCI-served index gives this deployment: one system on the install path instead
  of two; registry credentials on index reads (the HTTPS index transport sends no
  `Authorization` header, `crates/ocx_index/src/ocx_index.rs:149-175`, and follows no
  redirect, while GitLab Pages access control expects a bearer token); and an atomic publish.
  On GitLab, untagged manifests are collected after 24 hours, so each index generation needs
  its own tag to stay pinnable.

- Conclusion proposed at the restate (2026-12-05): do not build an OCI-published index now.
  It is feasible and coherent, and no problem today needs it. Adding it later as one more
  transport costs the same as adding it now, because nothing has to be broken for it; only a
  public switch away from the static tree gets more expensive with every release, and that
  switch was not favoured. Reasons to reopen: a private operator who has a registry and cannot
  run a static host; the deferred air-gap item above being picked up; or mixed-generation reads
  of the public index starting to hurt in practice.

## Threads

None of the threads below was decided; the discussion ended on "no problem to solve today".
They are the starting docket if the idea is reopened.

- Open — which Pages problem is being solved: slow reads in CI, or Pages as a second system to
  run (outages, deploy lag, access control), or neither. The first is fixed by fetching less
  on any transport; only the second needs the OCI transport.
- Open — readers other than the ocx client: static JSON is readable by `curl`, a browser or a
  script; an index in a registry needs a registry client. The catalog site is rendered from the
  git tree in the same job (`ocx-sh/index`, `.github/workflows/render-deploy.yml:126-143`), so
  it does not depend on the served transport; whether its pages also read index JSON at
  runtime is unverified.
- Open — the GitLab case: 256 KB manifest limit on GitLab.com (self-managed default
  unverified), partial Referrers API, untagged manifests collected after 24 h; GitLab Pages
  accepts bearer tokens for non-browser clients since 17.10, and the generic package registry
  is a second way to serve static files with auth on an existing instance.
- Open — scope: private deployments only; or public too with the static tree kept as a derived
  export; or public too with the static tree retired at a named release. Released clients read
  `https://index.ocx.sh`, so a public move means publishing twice for a window.
- Open — address ownership: `index.ocx.sh` is a domain the project owns; a registry path is
  not. The index exists so names survive a storage move.
- Open — ceiling: a manifest-as-catalog is bound by each registry's manifest size limit. The
  distribution specification's floor is 4 MB; the per-registry limits that could be verified
  are in the third file under `## Research` (4 MiB at most registries, 256 KB on GitLab.com).
- Open — an `oci://` index base is a new scheme in a closed set
  (`.claude/artifacts/adr_servable_index_snapshot.md:410-413`), a one-way door.

## Research

- `.agents/research/research_index-as-oci-artifact-prior-art.md` — prior-art web scan
  (2026-12-05): which systems publish an index over static HTTPS, as OCI artifacts, or both;
  evidence per axis. Read-path request counts and garbage collection of cross-repository
  references came back unverified.
- `.agents/research/research_index-publication-codebase-recon.md` — codebase recon
  (2026-12-05): today's publication pipeline, client read path, index signing, the existing
  `config.v2` and `patch.v2` OCI document publishers, and where an OCI-published index was
  deferred or rejected before. `ocx-mirror` internals and the bootstrap path are unverified.
- `.agents/research/research_registry-manifest-limits-and-pages-hosting.md` — disputed-fact
  lane (2026-12-05): manifest size limits per registry and the package count they allow for a
  manifest-as-catalog; GitLab Pages and GitHub Pages as a static index host. Nested-index
  acceptance and the self-managed GitLab limit came back unverified.

## Related

- `.claude/artifacts/adr_public_index_registry_indirection.md` — the public index: git as
  source of truth (D1), freshness and the documented "root pointer plus digest-named shards"
  upgrade (D13), the rejected server-side OCI facade (D8), the deferred OCI-published index.
- `.claude/artifacts/adr_index_indirection.md` — the wire grammar and the index component
  model (`OcxIndex`, `OciIndex`, one remote per namespace).
- `.claude/artifacts/adr_servable_index_snapshot.md` — the closed scheme set for an index base
  URL and the `file://` servable snapshot.
- `.claude/artifacts/adr_patch_config_v2.md` — `config.v2` and `patch.v2`, the existing OCI
  document artifacts an index document kind would resemble.
- `.claude/rules/subsystem-oci.md` — the local index copy as the package-tier lock.

## Open questions

- [NEEDS CLARIFICATION: is the non-atomic Bunny upload of `index.ocx.sh` worth fixing on its
  own?] Recommended: no action now — the upload order keeps roots from naming missing objects,
  and the client re-reads once on a mixed generation
  (`crates/ocx_index/src/catalog_verifier.rs:82-84`). The claim "atomicity is free" in the
  `ocx-sh/index` repository's `adr_enumeration_index.md` predates that upload and is stale.
- [NEEDS CLARIFICATION: should decision D13's conditional GET stay in the public index ADR?]
  Recommended: correct the ADR when it is next touched — the client sends no conditional
  request and the `.etag` sidecar was removed (`crates/ocx_index/src/ocx_index.rs:92-94`).
- If reopened: one blob per package root, or one blob for a whole small index; whether an
  index generation is tagged so it survives registry garbage collection; how a client that is
  not ocx reads an index stored in a registry.

## Verification

Nothing is built, so nothing is verified now. If the idea is reopened, the eventual work is
checked by: an acceptance test that publishes a rendered index tree to a registry and resolves
a package through it with no HTTP index host running; the same test with `index_signature =
enforce` and the signature found as a referrer; a mutation that moves the tag between two reads
and shows one resolve never mixes two generations; and a measured request count for a cold
resolve on both transports.
