# Research: OCI artifact wire format for config.v2 and patch.v2

## Metadata

**Date:** 2026-12-04
**Domain:** packaging
**Triggered by:** Patch system v2 — single-manifest OCI artifacts (`artifactType` `application/vnd.sh.ocx.config.v2` / `application/vnd.sh.ocx.patch.v2`), TOML document in the config blob, rolling tags, cosign referrers, registry-to-registry copy
**Expires:** 2027-06-04

Evidence quality: spec quotes are verbatim from the fetched spec text. Registry rows are mostly secondary sources or absence of evidence; every "unknown" must be settled by a live push test (see Recommendation). No adoption figures are recorded.

## Direct Answer

1. Spec: `layers` is "SHOULD have at least one entry" for portability (image-spec manifest.md, `#image-manifest-property-descriptions`). The distribution spec only says the blob list "MAY be empty". The spec's own guidance for an artifact that needs no layers is a single layer with a non-zero size, and the empty descriptor (`application/vnd.oci.empty.v1+json`, `{}`) is the recommended filler because "an empty blob (`size` of 0) may be preferable, practice has shown that not to be ubiquitously supported" (`#guidance-for-an-empty-descriptor`).
2. Data in the config blob with a custom config media type is a legal and long-standing pattern (Helm `application/vnd.cncf.helm.config.v1+json`, Flux `application/vnd.cncf.flux.config.v1+json`). The spec does not frame it as "the" artifact form: its artifact guidance centres on `artifactType` plus either the empty config or a config "with metadata", and ORAS calls `artifactType` the preferred type signal since 1.1 with `config.mediaType` as the pre-1.1 fallback.
3. The real compatibility risk is not the spec but registry allowlists on `config.mediaType` (GitLab historically, Docker Hub for non-image configs, Quay via `ALLOWED_OCI_ARTIFACT_TYPES`). A custom config media type is the single most registry-hostile element of the design.

## Findings by question

### Q1. Spec guidance

| Topic | Exact wording / finding | Source |
|---|---|---|
| layers | "For portability, `layers` SHOULD have at least one entry." | [image-spec manifest.md](https://raw.githubusercontent.com/opencontainers/image-spec/main/manifest.md) `#image-manifest-property-descriptions` |
| empty layers on push | "the list of blobs MAY be empty" | [distribution-spec spec.md](https://github.com/opencontainers/distribution-spec/blob/main/spec.md) |
| artifactType | MUST be set when `config.mediaType` is the empty value; consumers "MUST NOT error on encountering an `artifactType` that is unknown" | image-spec manifest.md |
| config media type | Implementations "MUST NOT attempt to parse the referenced content if this media type is unknown"; also MUST NOT error on an unknown config media type | image-spec manifest.md |
| empty descriptor | "While an empty blob (`size` of 0) may be preferable, practice has shown that not to be ubiquitously supported." Value is `application/vnd.oci.empty.v1+json`, content `{}` | `#guidance-for-an-empty-descriptor` |
| no-layer artifacts | "If the artifact does not need layers, a single layer SHOULD be included with a non-zero size." | `#guidelines-for-artifact-usage` |
| config with data | "For artifacts with a config blob, specify the `artifactType` to a common value for your artifact tooling" | `#guidelines-for-artifact-usage` |
| ORAS view | `artifactType` preferred since 1.1; absent it, clients fall back to `config.mediaType`; for annotation-only artifacts ORAS recommends an empty layer "for maximum compatibility" (reported by the fetch tool as inference, not a stated rule) | [oras.land artifact concepts](https://oras.land/docs/concepts/artifact/) |
| distribution fallback | If `artifactType` is missing on push, registry sets it from `config.mediaType` | [distribution-spec](https://github.com/opencontainers/distribution-spec/blob/main/spec.md) |

Conflict to note: the empty descriptor `{}` as a layer is the spec-suggested placeholder, yet using it as a layer means the manifest has one layer of media type `application/vnd.oci.empty.v1+json`. Registries that block non-image layer types usually allow this type because ORAS/cosign/OCI 1.1 tooling depends on it.

### Q2. Registry support matrix

Legend: Y = documented or reported working; N = reported rejecting; ? = no evidence found. Most cells are `?` because vendor docs seldom state this; treat as test targets.

| Registry | (a) custom config media type | (b) zero-layer manifest | (c) artifactType | (d) referrers API / tag fallback | (e) size limits |
|---|---|---|---|---|---|
| Docker Hub | Partly: pushes of unknown config types are accepted as "generic" artifacts per Docker docs; a third-party doc (CNB, secondary) says its Docker registry "rejects" custom config types, which is about that registry, not Hub | ? | ? | ? (no Hub statement found) | ? |
| GHCR | ? (third-party posts show ORAS pushes with custom config types) | ? | ? | ? no GitHub statement found | ? |
| Amazon ECR | Y: "accepts any media type in most cases" per [AWS blog](https://aws.amazon.com/blogs/containers/oci-artifact-support-in-amazon-ecr) | ? | Y, OCI 1.1 GA ([AWS](https://aws.amazon.com/about-aws/whats-new/2024/06/amazon-ecr-oci-image-distribution-version-1-1)) | Y; referrers replicate on push; open roadmap issue reports 405 on `oras copy -r` ([aws/containers-roadmap#2783](https://github.com/aws/containers-roadmap/issues/2783), status unconfirmed) | ? |
| Azure ACR | Y by ORAS example using custom artifact type ([ACR docs](https://learn.microsoft.com/azure/container-registry/container-registry-oci-artifacts)) | ? | Y | Y referrers API; CMK-encrypted registries fall back to tag schema | ? |
| Google Artifact Registry | ? | ? | Y: OCI 1.1 GA for Docker-format repos ([release notes](https://docs.cloud.google.com/artifact-registry/docs/release-notes)); attachments need ORAS 1.2+ | Y for Docker repos (attachments doc) | ? |
| Harbor | ? | ? | Y via standard `/v2/.../referrers/`; Harbor `/accessories` endpoint does not show the real artifactType ([goharbor/harbor#21344](https://github.com/goharbor/harbor/issues/21344)) | Y | ? |
| Quay | N by default for unlisted types: `ALLOWED_OCI_ARTIFACT_TYPES` maps config types to allowed layer types ([Quay docs](https://docs.redhat.com/en/documentation/red_hat_quay/3.9/html/manage_red_hat_quay/supported-oci-media-types)); admin-configurable | ? | Y | Y referrers API ([Red Hat](https://www.redhat.com/en/blog/announcing-open-container-initiativereferrers-api-quayio-step-towards-enhanced-security-and-compliance)); a filter bug on a `+json` artifact type was filed ([PROJQUAY-7471](https://issues.redhat.com/browse/PROJQUAY-7471)) | ? |
| Zot | Y: documented with custom config type | ? | Y (OCI 1.1 reference) | Y | ? |
| GitLab container registry | Risk: historically rejects unknown media types ("unknown media type" / 400), adds types one at a time (Flux [#951](https://gitlab.com/gitlab-org/container-registry/-/issues/951), Falco, Helm, ORAS custom types [commit](https://gitlab.com/gitlab-org/container-registry/commit/625f7a3029da451286dfc3096260c132826a8e2f)); OpenTofu still requested ([gitlab#562714](https://gitlab.com/gitlab-org/gitlab/-/issues/562714)); allowlist/blocklist proposal [gitlab#37971](https://gitlab.com/gitlab-org/gitlab/-/issues/37971) status unknown | ? | `artifactType` field support tracked in [#1135](https://gitlab.com/gitlab-org/container-registry/-/issues/1135); referrers tag API [MR 1477](https://gitlab.com/gitlab-org/container-registry/-/merge_requests/1477) | referrers via tags path found; API ? | ? |
| JFrog Artifactory | ? | ? | Y: full OCI 1.1 conformance claimed ([JFrog](https://jfrog.com/blog/full-conformance-to-oci-v1-1/)) | Y from 7.90.1 ([docs](https://jfrog.com/help/r/jfrog-artifactory-documentation/use-referrers-rest-api-to-discover-oci-references)) | ? |
| Nexus | ? no evidence found | ? | ? | ? | ? |

Manifest size: the distribution spec says clients and registries "SHOULD expect to be able to support manifest pushes of at least 4 megabytes" and registries SHOULD enforce some limit. Spec says "4 megabytes", not MiB. No per-registry config-blob limit was found; the config blob is pushed as a blob so it is not bound by the manifest limit, but it is read in one piece by many clients, so keep it small.

### Q3. Annotations on platform manifests vs index

- Annotations spec: keys are string maps; unknown keys MUST NOT error consumers; `org.opencontainers.image.*` is reserved for the image spec ([annotations.md](https://raw.githubusercontent.com/opencontainers/image-spec/main/annotations.md)). The page states predefined keys are "intended for but not limited to image index, image manifest, and descriptor authors" and gives no rule distinguishing manifest-level from index-level placement.
- `org.opencontainers.image.version`: "version of the packaged software"; "MAY match a label or tag in the source code repository"; "MAY be Semantic versioning-compatible". It is a MAY-level free string, so a reader must tolerate non-semver values.
- Docker buildx: `--annotation` prefixes `manifest:`, `index:`, `manifest-descriptor:`, `index-descriptor:`; "By default, annotations are added to the image manifest"; a `manifest[linux/amd64]` platform qualifier exists. Multi-platform default placement was not stated by the page ([Docker docs](https://docs.docker.com/build/building/annotations/)). So tools do not write to both by default; the writer must choose per level.
- cosign, crane, oras write to the level the caller targets; no source fetched here states that any tool mirrors annotations from index to manifest. Unverified for crane/oras annotation flags.
- Precedent for reading version from manifest annotations: Flux stores `org.opencontainers.image.source` and `.revision` as manifest annotations and surfaces them in status ([Flux OCI cheatsheet](https://fluxcd.io/flux/cheatsheets/oci-artifacts/)). No precedent was found for reading `.version` specifically from a platform manifest.
- Implication for OCX: a reader of `.version` on platform manifests must not assume the index carries it, and copy tools must preserve manifest annotations (digest-preserving copy does).

### Q4. Signing non-image artifacts; referrers vs tag fallback

- cosign: "Cosign can sign anything in a registry" by digest ([Sigstore docs](https://docs.sigstore.dev/cosign/signing/other_types/)). The artifact type is irrelevant to signing since the signature binds a digest.
- Legacy storage: tag `sha256-<hex>.sig`. OCI 1.1 storage: referrer manifest with `subject`, `--registry-referrers-mode oci-1-1` in earlier releases; one source says OCI 1.1 storage is the default in cosign 3.x (unconfirmed, see [Chainguard](https://chainguard.dev/unchained/building-towards-oci-v1-1-support-in-cosign)). Per the cosign docs reported, the new bundle format requires referrers and does not support tag-based storage; use `--new-bundle-format=false` with tag storage on registries without OCI 1.1. Legacy `.sig` tags are not referrers and a referrers copy does not move them.
- Fallback tag schema: `sha256-<hex>` without `.sig` suffix; the distribution spec says on a 404 from the referrers API "the client MUST fallback to pulling the referrers tag schema", and if that fails "SHOULD assume there are no referrers".
- Notation: trust policy `registryScopes` are fully qualified repository URIs (`${registry}/${namespace}/${repo}`) or a single global `*`; policy applies to every OCI artifact in a listed repository, no wildcards inside URIs, no match means untrusted ([trust policy spec](https://github.com/notaryproject/specifications/blob/main/specs/trust-store-trust-policy.md)). Precedent: verification policy scoped by repository, independent of artifact kind.
- Flux verifies cosign-signed non-image OCI artifacts and refuses content when verification fails ([Flux](https://fluxcd.io/flux/cheatsheets/oci-artifacts/)): direct precedent for config/patch artifacts.
- The tag-swap threat applies: rolling tags are mutable, so verification must bind to the resolved digest, not the tag.

### Q5. Format evolution precedent

| Ecosystem | Config media type | Layers | Evolution mechanism |
|---|---|---|---|
| Helm | `application/vnd.cncf.helm.config.v1+json` | chart `...chart.content.v1.tar+gzip`, optional provenance layer | versioned media type (`v1`); unknown-config handling not stated in docs fetched ([Helm registries](https://helm.sh/docs/topics/registries/)) |
| Flux | `application/vnd.cncf.flux.config.v1+json` | `...flux.content.v1.tar+gzip` | versioned media type; source metadata as manifest annotations |
| WASM / ORAS | CNCF WASM media types (GitLab issue shows registries gating them: [#1869](https://gitlab.com/gitlab-org/container-registry/-/issues/1869)) | module layer | versioned media type |
| ORAS generic | any, with `artifactType` | any | `artifactType` as discriminator since OCI 1.1 |

Pattern: media type carries the major version (`v1`); readers refuse unknown major versions of a config type they were asked to parse, while the spec forbids erroring on unknown types in generic handling (copy, list). Registries that allowlist (GitLab, Quay, Docker Hub) force a new media type to be registered with them first, so the media type is a coordination cost on every format bump.

### Q6. Recommendation inputs
See Recommendation.

## Recommendation

1. **Layers:** emit exactly one layer, the empty descriptor (`application/vnd.oci.empty.v1+json`, 2 bytes `{}`, size 2). Follows the spec's own guidance (non-zero-size layer; empty descriptor as filler), avoids the "SHOULD have at least one" portability hole, and every OCI 1.1 tool already pushes this blob. Readers must accept zero layers (distribution spec: "MAY be empty") and ignore layer content.
2. **Config blob media type:** keep a custom config type carrying the TOML, set `artifactType` to the OCX type, and keep both values equal to the product's own naming (`application/vnd.sh.ocx.config.v2` as `artifactType`; config type `application/vnd.sh.ocx.config.v2+toml`). Use `+toml`, not `+json`: the suffix describes the real content, and `+json` would lie to tooling that sniffs suffixes. Note `+toml` is not a registered structured syntax suffix; this is a pragmatic honesty-over-registration choice with no precedent found, and registries that allowlist will treat it as unknown either way. If a compatibility test shows allowlisting registries (GitLab, Quay, Docker Hub) reject it, the fallback design is: empty config (`application/vnd.oci.empty.v1+json`) plus `artifactType`, with the TOML as the single layer (`application/vnd.sh.ocx.config.v2+toml`); this trades the "no layers" shape for broader acceptance since both still hit media-type allowlists on the layer. Decide only after the matrix test.
3. **Document size:** keep the TOML under 64 KiB hard cap (well below the 4 MB manifest floor and any plausible blob-read limit; the config is fetched whole). This number is a design choice, not a measured limit; no registry source states a config-blob cap.
4. **Reader rules:** read `artifactType` first, fall back to `config.mediaType`; refuse (error) an OCX artifact whose major version is unknown; ignore unknown annotations and unknown layers; never parse a config blob whose media type is unknown.
5. **Signing:** sign the manifest digest; verify by digest after tag resolution; support referrers and the `sha256-<hex>` tag fallback; scope trust policy per repository (Notation `registryScopes` shape is the model).
6. **Annotations:** write `org.opencontainers.image.version` on the platform manifest explicitly; never depend on index-level copy; treat it as a free string.
7. **Before committing the design:** run a push/pull/referrers/copy test of both shapes against the `?` cells above, GitLab and Quay first.

## Not studied
- Live registry behaviour: nothing was pushed to any registry; all rows are documentation or issue evidence.
- Nexus Repository: no evidence retrieved.
- crane and oras annotation flag behaviour on index vs manifest.
- Whether `+toml` suffix is rejected by any registry validator (registries that regex media types).

## Sources

| Source | Type | Date | Relevance |
|--------|------|------|-----------|
| https://raw.githubusercontent.com/opencontainers/image-spec/main/manifest.md | Spec | fetched 2026-12-04 | layers, artifactType, empty descriptor, artifact guidance |
| https://raw.githubusercontent.com/opencontainers/image-spec/main/annotations.md | Spec | fetched 2026-12-04 | annotation rules, `image.version` |
| https://github.com/opencontainers/distribution-spec/blob/main/spec.md | Spec | fetched 2026-12-04 | 4 MB floor, referrers tag fallback, empty blob list |
| https://oras.land/docs/concepts/artifact/ | Docs | fetched 2026-12-04 | artifactType vs config.mediaType |
| https://docs.docker.com/build/building/annotations/ | Docs | fetched 2026-12-04 | buildx annotation levels |
| https://docs.sigstore.dev/cosign/signing/other_types/ | Docs | fetched 2026-12-04 | cosign on arbitrary artifacts |
| https://chainguard.dev/unchained/building-towards-oci-v1-1-support-in-cosign | Blog | search result | cosign OCI 1.1 mode |
| https://github.com/notaryproject/specifications/blob/main/specs/trust-store-trust-policy.md | Spec | fetched 2026-12-04 | registryScopes |
| https://helm.sh/docs/topics/registries/ | Docs | fetched 2026-12-04 | Helm config media type |
| https://fluxcd.io/flux/cheatsheets/oci-artifacts/ | Docs | fetched 2026-12-04 | Flux media types, annotations, cosign |
| https://docs.cnb.build/en/artifact/supported-manifest-types.html | Third-party docs | fetched 2026-12-04 | one registry rejecting custom config types (secondary) |
| https://aws.amazon.com/blogs/containers/oci-artifact-support-in-amazon-ecr | Blog | search result | ECR media types |
| https://learn.microsoft.com/azure/container-registry/container-registry-oci-artifacts | Docs | search result | ACR artifacts |
| https://docs.cloud.google.com/artifact-registry/docs/release-notes | Docs | search result | GAR OCI 1.1 |
| https://docs.redhat.com/en/documentation/red_hat_quay/3.9/html/manage_red_hat_quay/supported-oci-media-types | Docs | search result | Quay allowlist |
| https://gitlab.com/gitlab-org/container-registry/-/issues/951 | Issue | search result | GitLab per-type media type allowlist |
| https://jfrog.com/blog/full-conformance-to-oci-v1-1/ | Blog | search result | Artifactory OCI 1.1 |
| https://github.com/goharbor/harbor/issues/21344 | Issue | search result | Harbor referrers/artifactType |
