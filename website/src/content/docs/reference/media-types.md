---
title: "Media types"
description: "The media types a registry has to accept for OCX 0.7.0 and later, by artifact."
---
<!-- doc_type: reference -->

The media types an OCI registry has to accept for OCX 0.7.0 and later. Types that OCX only reads are not listed.

## Manifests {#media-types-manifests}

The `mediaType` of a manifest or an image index.

| Media type | Used for |
|---|---|
| `application/vnd.oci.image.index.v1+json` | The image index behind a package tag, and the fallback list of referrers |
| `application/vnd.oci.image.manifest.v1+json` | Every other manifest OCX pushes |

## Packages {#media-types-packages}

A package has one platform manifest per platform.

| Media type | Field |
|---|---|
| `application/vnd.sh.ocx.package.v1` | `artifactType` |
| `application/vnd.sh.ocx.package.v1+json` | `config.mediaType`, the package metadata |
| `application/vnd.oci.image.layer.v1.tar+xz` | Layer |
| `application/vnd.oci.image.layer.v1.tar+gzip` | Layer |
| `application/vnd.oci.image.layer.v1.tar+zstd` | Layer |

See [Choose the compression](../publishing/bundle-anatomy.mdx#compression).

## Descriptions {#media-types-descriptions}

The catalog description of a repository, under the tag `__ocx.desc`.

| Media type | Field |
|---|---|
| `application/vnd.sh.ocx.description.v1` | `artifactType` |
| `application/markdown` | Layer, the README |
| `image/png` | Layer, the logo |
| `image/svg+xml` | Layer, the logo |

See [`ocx package description push`](./command-line/package-publishing.md#package-description-push).

## Config documents {#media-types-config}

A config document, pushed with `ocx config push`, has no layers. Both types are new in 0.7.0.

| Media type | Field |
|---|---|
| `application/vnd.sh.ocx.config.v2` | `artifactType` |
| `application/vnd.sh.ocx.config.v2+toml` | `config.mediaType`, the document |

See [Config document](./config-document.md).

## Patches {#media-types-patches}

A rule set, pushed with `ocx patch push`, has no layers. Both types are new in 0.7.0.

| Media type | Field |
|---|---|
| `application/vnd.sh.ocx.patch.v2` | `artifactType` |
| `application/vnd.sh.ocx.patch.v2+toml` | `config.mediaType`, the rule document |

See [Rule document](./rule-document.md).

## Signatures and attestations {#media-types-signatures}

A signature or a signed attestation is a referrer that carries a Sigstore bundle. The cosign tag types are written only with `--signature-format simplesigning` or `both`.

| Media type | Field |
|---|---|
| `application/vnd.dev.sigstore.bundle.v0.3+json` | `artifactType` and layer of the referrer |
| `application/vnd.dev.cosign.simplesigning.v1+json` | Layer of a `.sig` cosign tag |
| `application/vnd.dsse.envelope.v1+json` | Layer of an `.att` cosign tag |

See [What interoperates](../explanation/cosign-parity.mdx#interop-matrix).

## Unsigned SBOMs {#media-types-sboms}

An unsigned SBOM is a referrer typed by the document it carries. A signed one uses the [signature types](#media-types-signatures).

| Media type | Field |
|---|---|
| `application/vnd.cyclonedx+json` | `artifactType` and layer, CycloneDX JSON |
| `application/spdx+json` | `artifactType` and layer, SPDX JSON |
| `text/spdx` | `artifactType` and layer, SPDX tag-value |

See [Attached SBOMs](../explanation/cosign-parity.mdx#attached-sboms).

## Empty config {#media-types-empty}

The placeholder config of a manifest that needs none.

| Media type | Field |
|---|---|
| `application/vnd.oci.empty.v1+json` | `config.mediaType` of descriptions, signatures, attestations, SBOMs and version 1 patch descriptors |

## Older types {#media-types-older}

The version 1 patch descriptor, the patch format before 0.7.0. A registry needs these types only if you still use `ocx patch push --legacy`.

| Media type | Field |
|---|---|
| `application/vnd.sh.ocx.patch.v1` | `artifactType` |
| `application/vnd.sh.ocx.patch.descriptor.v1+json` | Layer, the patch descriptor |

See [version 1 descriptors](../publishing/maintain-patches.mdx#patches-maintainer-legacy).
