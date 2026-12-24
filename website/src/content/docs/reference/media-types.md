---
title: "Media types"
description: "Every media type OCX 0.7.0 and later writes to or reads from an OCI registry, by artifact."
---
<!-- doc_type: reference -->

Every media type OCX 0.7.0 and later writes to or reads from an OCI registry. A registry that checks media types against a list has to accept each type marked "Writes".

## Manifests {#media-types-manifests}

The `mediaType` of a manifest or an image index.

| Media type | Used for | OCX |
|---|---|---|
| `application/vnd.oci.image.index.v1+json` | The image index behind a package tag, and the fallback list of referrers | Writes and reads |
| `application/vnd.oci.image.manifest.v1+json` | Every other manifest OCX pushes | Writes and reads |
| `application/vnd.docker.distribution.manifest.v2+json` | A manifest another tool pushed | Reads |
| `application/vnd.docker.distribution.manifest.list.v2+json` | A manifest list another tool pushed | Reads |

## Packages {#media-types-packages}

A package has one platform manifest per platform. A configuration that `ocx config push --legacy-package` publishes uses the same types.

| Media type | Field | OCX |
|---|---|---|
| `application/vnd.sh.ocx.package.v1` | `artifactType` | Writes and reads |
| `application/vnd.sh.ocx.package.v1+json` | `config.mediaType`, the package metadata | Writes and reads |
| `application/vnd.oci.image.layer.v1.tar+xz` | Layer | Writes and reads |
| `application/vnd.oci.image.layer.v1.tar+gzip` | Layer | Writes and reads |
| `application/vnd.oci.image.layer.v1.tar+zstd` | Layer | Writes and reads |

See [Choose the compression](../publishing/bundle-anatomy.mdx#compression).

## Descriptions {#media-types-descriptions}

The catalog description of a repository, under the tag `__ocx.desc`.

| Media type | Field | OCX |
|---|---|---|
| `application/vnd.sh.ocx.description.v1` | `artifactType` | Writes and reads |
| `application/markdown` | Layer, the README | Writes and reads |
| `image/png` | Layer, the logo | Writes and reads |
| `image/svg+xml` | Layer, the logo | Writes and reads |

See [`ocx package description push`](./command-line/package-publishing.md#package-description-push).

## Config documents {#media-types-config}

A config document has no layers. Both types are new in 0.7.0.

| Media type | Field | OCX |
|---|---|---|
| `application/vnd.sh.ocx.config.v2` | `artifactType` | Writes and reads |
| `application/vnd.sh.ocx.config.v2+toml` | `config.mediaType`, the document | Writes and reads |

See [Config document](./config-document.md).

## Patches {#media-types-patches}

A rule set has no layers. The `v2` types are new in 0.7.0, and `ocx patch publish` still writes the `v1` types.

| Media type | Field | OCX |
|---|---|---|
| `application/vnd.sh.ocx.patch.v2` | `artifactType` of a rule set | Writes and reads |
| `application/vnd.sh.ocx.patch.v2+toml` | `config.mediaType`, the rule document | Writes and reads |
| `application/vnd.sh.ocx.patch.v1` | `artifactType` of a version 1 patch descriptor | Writes and reads |
| `application/vnd.sh.ocx.patch.descriptor.v1+json` | Layer, the version 1 patch descriptor | Writes and reads |

See [Rule document](./rule-document.md).

## Signatures and attestations {#media-types-signatures}

A signature or a signed attestation is a referrer that carries a Sigstore bundle. The sidecar types are written only with `--signature-format simplesigning` or `both`.

| Media type | Field | OCX |
|---|---|---|
| `application/vnd.dev.sigstore.bundle.v0.3+json` | `artifactType` and layer of the referrer | Writes and reads |
| `application/vnd.dev.cosign.simplesigning.v1+json` | Layer of a `.sig` sidecar | Writes and reads |
| `application/vnd.dsse.envelope.v1+json` | Layer of an `.att` sidecar | Writes and reads |
| `application/vnd.dev.cosign.artifact.sig.v1+json` | `artifactType` of a cosign signature referrer | Reads |

See [What interoperates](../explanation/cosign-parity.mdx#interop-matrix).

## Unsigned SBOMs {#media-types-sboms}

An unsigned SBOM is a referrer typed by the document it carries. A signed one uses the [signature types](#media-types-signatures).

| Media type | Field | OCX |
|---|---|---|
| `application/vnd.cyclonedx+json` | `artifactType` and layer, CycloneDX JSON | Writes and reads |
| `application/spdx+json` | `artifactType` and layer, SPDX JSON | Writes and reads |
| `text/spdx` | `artifactType` and layer, SPDX tag-value | Writes and reads |
| `application/vnd.dev.cosign.artifact.sbom.v1+json` | `artifactType` of a cosign SBOM referrer | Reads |
| `application/vnd.cyclonedx+xml` | Layer of an SBOM that cosign attached | Reads |
| `text/spdx+json` | Layer of an SBOM that cosign attached | Reads |

See [Attached SBOMs](../explanation/cosign-parity.mdx#attached-sboms).

## Empty config {#media-types-empty}

The placeholder config of a manifest that needs none.

| Media type | Field | OCX |
|---|---|---|
| `application/vnd.oci.empty.v1+json` | `config.mediaType` of descriptions, version 1 patch descriptors, signatures, attestations and SBOMs | Writes and reads |
