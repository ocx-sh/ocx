# Research: Package index as OCI artifact vs static HTTPS — prior art

## Metadata

**Date:** 2026-12-05
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/index-as-oci-artifact.md` — where index versioning and publication should live: (a) static files over HTTPS, (b) OCI artifacts in a registry, (c) both, one derived from the other
**Expires:** 2027-06-05

Lane: prior-art web scan (hex-discuss entry wave). The lane returns findings only, with no
recommendation. Evidence is thin on read-path cost and on cross-repository references; those
gaps are marked "unverified".

## Direct Answer

**(a) Static HTTPS only**

- crates.io sparse index: per-crate files, fetched on demand ([RFC 2789](https://github.com/rust-lang/rfcs/blob/master/text/2789-sparse-index.md)).
- Bazel Central Registry: static HTTP server or local directory. `bazel_registry.json` carries a `mirrors` list ([Bazel docs](https://bazel.build/external/registry)).
- Nix global flake registry: one JSON file, a GitHub repository behind a Fastly proxy ([NixOS/flake-registry](https://github.com/NixOS/flake-registry)).
- Homebrew: JSON API at formulae.brew.sh since 4.0.0 ([brew.sh](https://brew.sh/2023/02/16/homebrew-4.0.0/)).
- winget: the default source is an `index.db` SQLite file shipped in an MSIX over a CDN ([third-party summary](https://mintlify.com/microsoft/winget-cli/concepts/sources)).
- Sigstore TUF: HTTPS CDN at `tuf-repo-cdn.sigstore.dev` ([sigstore-go docs](https://godocs.io/github.com/sigstore/sigstore-go/pkg/tuf)).
- Grype DB: `latest.json` (schema v6) over HTTPS ([Anchore](https://oss.anchore.com/docs/architecture/grype-db/)).

**(b) OCI artifacts in a registry only**

- Trivy DB: OCI artifacts on GHCR. Trivy's docs say the databases sit on public registries "subject to their respective rate limits" ([Trivy docs](https://trivy.dev/docs/v0.57/configuration/db/)).
- Dev Containers: `devcontainer-collection.json` is pushed to `<registry>/<namespace>:latest`. No central index is defined; discovery is left to tools ([spec](https://containers.dev/implementors/features-distribution/)).
- Helm OCI: no `index.yaml`. Users must already know the repository and tags ([Lens request](https://forums.k8slens.dev/t/support-oci-helm-chart-version-discovery-using-registry-tag-listing/6956)). Distribution-spec issue [#71](https://github.com/opencontainers/distribution-spec/issues/71) asks for a search or catalog API, since v2 dropped search.
- Flux `OCIRepository`: `spec.ref.digest` pins an exact artifact, and `spec.interval` sets polling ([Flux docs](https://fluxcd.io/docs/components/source/ocirepositories/)).
- Docker TUF: metadata and targets are OCI artifacts in `docker/tuf-metadata` and `docker/tuf-targets`. `docker/attest` ships both HTTP and OCI TUF clients ([pkg.go.dev](https://pkg.go.dev/github.com/docker/attest/pkg/tuf)).
- Operator Lifecycle Manager: catalog images with file-based catalogs. They replace SQLite index images, which are deprecated ([Red Hat docs](https://docs.redhat.com/en/documentation/openshift_container_platform/4.20/html/extensions/catalogs)).
- Carvel: a `PackageRepository` is an imgpkg bundle, and `imgpkg copy` relocates it ([air-gap guide](https://carvel.dev/kapp-controller/docs/v0.57.x/air-gapped-workflow/)).

**(c) Both, or a mix**

- wasm-pkg-tools (`wkg`): an HTTPS `/.well-known/wasm-pkg/registry.json` carries an OCI `registry` plus `namespacePrefix`. The `wasi` namespace maps to `ghcr.io/webassembly/` ([docs.rs source](https://docs.rs/crate/wasm-pkg-common/0.8.4/source/README.md), [Component Model docs](https://component-model.bytecodealliance.org/composing-and-distributing/distributing.html)). Discovery is static HTTPS and content is OCI. This is a mix, not one form derived from the other.
- Homebrew: metadata over HTTPS, bottles in GHCR, tied together by `manifest_sha256` ([Bottles](https://docs.brew.sh/Bottles)).
- crates.io: the git index stays the source of truth and the sparse index is the served form. This is the one clear "derived" example, though it is HTTPS and git, not OCI ([RFC 2789](https://github.com/rust-lang/rfcs/blob/master/text/2789-sparse-index.md)).
- Bitnami kept `index.yaml` while recommending OCI consumption ([Bitnami blog](https://blog.bitnami.com/2023/04/httpsblog.bitnami.com202304bitnami-helm-charts-now-oci.html)).

## Technology Landscape

### Trending (gaining momentum)

| Tool/Pattern | Adoption Signal | Key Benefit | Relevance |
|--------------|------------------|-------------|-----------|
| OCI as the transport for data (databases, configs, TUF metadata) | Trivy DB, Flux, Docker TUF | One transport, digest-addressed generations | The shape of option (b) |
| Mirroring into a registry you control | [Flux Mirror, Aug 2026](https://fluxcd.io/blog/2026/08/flux-mirror/) | Avoids inheriting an external registry's rate limits and retention | Bears on any index hosted in a public registry |

### Established (proven, widely accepted)

| Tool/Pattern | Status | Notes |
|--------------|--------|-------|
| Sparse per-file HTTPS index behind a CDN | Standard | crates.io, Bazel Central Registry, Homebrew API |

### Emerging (early but promising)

| Tool/Pattern | Signal | Worth Watching Because |
|--------------|--------|-------------------------|
| `.well-known` HTTPS pointer to OCI storage | `wkg` | Logical-name to physical-repository mapping in a static document |
| TUF over OCI | Docker `docker/attest` ships HTTP and OCI clients | Freshness and rollback protection on top of registry content; the Notary `tuf` prototype is not under active development |

### Declining (losing mindshare)

| Tool/Pattern | Notes |
|--------------|-------|
| SQLite index images (Operator Lifecycle Manager) | Deprecated in favour of file-based catalogs |
| Anchore `listing.json` | Legacy, schema v5 |
| Git-clone indexes | crates.io, Homebrew taps |

## Key Findings

1. **Read path — against (b).** Helm OCI has no catalog. Version discovery means a tag list per repository, and search is not possible. The Dev Containers spec likewise leaves discovery to tools ([spec](https://containers.dev/implementors/features-distribution/)).
2. **Rate limits — against (b).** Trivy users hit `TOOMANYREQUESTS` on `trivy-db:2` from GHCR in October 2024. The workarounds were the `public.ecr.aws/aquasecurity/trivy-db` mirror and authenticated pulls ([discussion #7538](https://github.com/aquasecurity/trivy/discussions/7538), [GitLab #433019](https://gitlab.com/gitlab-org/gitlab/-/issues/433019)). GitLab's Container Scanning broke on the Java database in the same way. These sources are from 2023–2024 and need re-verification. GHCR's current anonymous limits were not confirmed; a community thread says there is no documented limit ([discussion #49671](https://www.github.com/orgs/community/discussions/49671)). Docker Hub's anonymous limit is 100 pulls per 6 hours per IP ([docs](https://docs.docker.com/docker-hub/usage/pulls/)).
3. **Rate limits — Flux.** A 429 is fixed by raising `spec.interval`, per community posts (verify). Pinning by digest avoids re-checking. This is evidence for pinning and against polling a mutable tag.
4. **Pinning — for (b).** An OCI digest is a content address, so one generation is one digest. Flux `ref.digest` and Homebrew `manifest_sha256` use it. In (a), pinning needs consistent snapshots; Sigstore TUF uses hash-prefixed target names ([Kyverno post, Aug 2026](https://kyverno.io/blog/2026/08/12/pr-16591)). Per-file sparse indexes have no single generation identifier. No source was found on how crates.io handles this (unverified).
5. **Atomicity — for (b), against (a).** A manifest swap or tag move is one atomic step. A static tree of many files can mix generations during an upload. Sigstore's upload workflow sets `no-store` on the timestamp and then invalidates the CDN ([root-signing workflow](https://www.github.com/sigstore/root-signing/actions/runs/9035255358/workflow)), which shows the care (a) needs.
6. **Freshness — (a).** Sigstore re-signs online metadata at least every 3 days, and the workflow refuses to publish expired metadata ([root-signing-staging](https://www.github.com/sigstore/root-signing-staging)). TUF runs over HTTPS or OCI, since Docker ships both clients. A registry gives digest integrity but no freshness or rollback protection by itself; that last sentence is the researcher's inference and is not sourced.
7. **Conditional requests — (a).** The tame-index client revalidates with `ETag` and notes that crates.io does not use `Last-Modified` ([tame-index](https://docs.rs/tame-index/0.25.0/src/tame_index/index/sparse.rs.html)). No source was found on `ETag` use against OCI manifests (unverified).
8. **Relocation and air-gap — for (b).** `imgpkg copy` relocates a bundle recursively and rewrites nested image references. Plain pull and push caused a reconciliation deadlock in a VMware air-gap ([Broadcom KB](https://knowledge.broadcom.com/external/article/437632/kubernetes-service-package-reconciliatio.html)). Hauler and Zarf carry registry content, and Hauler 2.0 adds referrers support ([blog](https://ranchergovernment.com/blog/rancher-government-hauler-2.0-resilient-artifact-management-for-disconnected-environments)). For (a), the Bazel Central Registry `mirrors` list and Grype's static file are plain file copies.
9. **Cross-repository references — the specification.**
   - A descriptor digest identifies content only. It does not name a location ([descriptor.md](https://github.com/opencontainers/image-spec/blob/main/descriptor.md)).
   - A registry "MAY reject" a manifest with a missing referenced blob or manifest, returning `MANIFEST_BLOB_UNKNOWN` ([distribution spec](https://github.com/opencontainers/distribution-spec/blob/main/spec.md)). Validation is therefore optional.
   - `urls` is optional and "MAY" be used to download.
   - Cross-repository blob mount (`?mount=&from=`) is the only cross-repository mechanism in the specification. It applies to blobs, and only within one registry. Nothing was found for manifests.
   - Registries SHOULD accept manifests of at least 4 MB. No per-registry descriptor-count limits were found (unverified).
10. **Cross-repository references — real registries.**
    - GitLab's registry rejects manifest lists that reference non-manifests, since offline garbage collection could not handle them ([GitLab #407](https://gitlab.com/gitlab-org/container-registry/-/issues/407)).
    - Registries typically keep a tagged manifest and its children recursively (distribution-spec [#406](https://www.github.com/opencontainers/distribution-spec/issues/406)). The index is a garbage-collection root only for children in the same repository. Children in other repositories are likely unprotected, but this is unverified.
    - `oc-mirror` deleted only an index manifest and left its children ([Red Hat bug 2094866](https://bugzilla.redhat.com/show_bug.cgi?id=2094866)).
    - Quay hit duplicate-child insert failures ([PROJQUAY-10068](https://issues.redhat.com/browse/PROJQUAY-10068)).
    - Strict registries return `blob unknown` for children not yet pushed (GitLab #407 above).
11. **Auth for private deployments.** (b) reuses registry credentials and token exchange. Token exchange adds round trips, but no source quantifies them. For (a), winget has a REST-source path for private use ([winget docs](https://learn.microsoft.com/windows/package-manager/winget/source)). No sources were found on auth for static indexes.
12. **Name mapping — (c).** `wkg` shows a logical-name to physical-repository mapping in two forms: a static `.well-known` document, and a local `namespace_registries` config ([docs.rs](https://docs.rs/crate/wasm-pkg-common/0.8.4/source/README.md)).

## Sources

- https://github.com/opencontainers/image-spec/blob/main/descriptor.md — descriptor digest, `urls`
- https://github.com/opencontainers/distribution-spec/blob/main/spec.md — push validation, 4 MB, referrers, mount
- https://trivy.dev/docs/v0.57/configuration/db/ — Trivy DB on OCI, rate-limit note
- https://github.com/aquasecurity/trivy/discussions/7538 — GHCR throttling and the ECR mirror
- https://gitlab.com/gitlab-org/gitlab/-/issues/433019 — Java database rate-limit failure
- https://oss.anchore.com/docs/architecture/grype-db/ — Grype `listing.json` to `latest.json`
- https://docs.redhat.com/en/documentation/openshift_container_platform/4.20/html/extensions/catalogs — file-based catalogs replace SQLite
- https://carvel.dev/kapp-controller/docs/v0.57.x/air-gapped-workflow/ — `imgpkg copy` relocation
- https://containers.dev/implementors/features-distribution/ — collection file on OCI
- https://docs.rs/crate/wasm-pkg-common/0.8.4/source/README.md — `.well-known` plus OCI prefix
- https://pkg.go.dev/github.com/docker/attest/pkg/tuf — TUF over HTTP and OCI
- https://godocs.io/github.com/sigstore/sigstore-go/pkg/tuf — Sigstore TUF CDN
- https://fluxcd.io/blog/2026/08/flux-mirror/ — registry mirroring rationale
- Others as cited inline.

## Negative

- Helm: no proposal was found that closes the OCI search gap. HIP-0006 and "distributed search" are not confirmed to address it.
- `wkg`'s own README does not document the `.well-known` flow; only the crate docs do.
- CUE central registry and module discovery: the fetched page had nothing. Not covered.
- `oc-mirror` internals: not found, only the bug reports above.
- The Carvel `packaging-artifact-metadata` URL returned 404. Hauler and `oras copy` flag details are unverified.
- No source quantifies round trips per lookup for any system. Conditional-request behaviour against OCI manifests is unverified.

## Leads

- Registry semantics: test garbage collection of cross-repository index children on GHCR, Docker Hub, Harbor and Artifactory directly. Only a test proves it.
- TUF: read the Docker `docker/attest` design for TUF-over-OCI freshness and rollback, since there is no specification text.
- Registry limits: pull current GHCR and Docker Hub anonymous limits from official docs.
- CUE: read `cue help registryconfig` and the modules reference for the OCI mapping.
