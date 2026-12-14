---
title: "Roadmap"
---
<!-- doc_type: explanation -->

What is shipped, in progress and planned for OCX, by theme. Each row links to its issue or pull request on [GitHub][ocx-repo] where one exists.

## Composable Packages

Multi-layer OCI artifacts that let publishers compose packages from reusable building blocks. Share stable internals across releases and apply infrastructure-specific patches without rebuilding from scratch.

| Feature | Status | Link |
|---|---|---|
| Multi-layer artifacts | Shipped | [#20](https://github.com/ocx-sh/ocx/issues/20) |
| Infrastructure patches | Shipped | [#21](https://github.com/ocx-sh/ocx/pull/21) |
| Shared internals | Planned | — |
| Delta downloads | Planned | — |

## Dependencies

Packages declare dependencies on other packages, enabling automatic resolution for composable toolchains. A Java application can require a specific JRE version, and OCX resolves the full graph.

| Feature | Status | Link |
|---|---|---|
| Dependency resolution | Shipped | [#13](https://github.com/ocx-sh/ocx/pull/13) |
| Dependency mounting | Planned | [#31](https://github.com/ocx-sh/ocx/issues/31) |
| Path interpolation | Shipped | [#32](https://github.com/ocx-sh/ocx/issues/32) |
| Parallel resolution | Shipped | [#28](https://github.com/ocx-sh/ocx/issues/28) |
| Toolchain config | Shipped | [#33](https://github.com/ocx-sh/ocx/issues/33), [Project toolchain][guide-project-toolchain] |
| Transitive constraints | Planned | — |

## System Requirements

Packages declare required host capabilities like glibc version, musl compatibility, or specific CPU features. OCX validates the host before installation and selects the best matching variant.

| Feature | Status | Link |
|---|---|---|
| Package variants | Shipped | [#14](https://github.com/ocx-sh/ocx/pull/14) |
| Host capabilities | Planned | — |
| Pre-install validation | Planned | — |
| Variant fallbacks | Planned | — |

## Referrer API

Attach SBOMs, signatures, and attestations to existing releases using the OCI Referrers API. No need to re-publish a package to add supply-chain metadata after the fact.

| Feature | Status | Link |
|---|---|---|
| OCI referrers | Shipped | [#24](https://github.com/ocx-sh/ocx/issues/24), [Verify what you install][guide-verify-installs] |
| SBOM attachment | Shipped | [Attach attestations and SBOMs][guide-attest-sbom] |
| Post-publish attestations | Shipped | [Attach attestations and SBOMs][guide-attest-sbom] |
| Signature discovery | Planned | — |

## Interoperability

First-class integrations with the tools and platforms where developers already work. From build systems to CI pipelines to local development environments, OCX meets you where you are.

| Feature | Status | Link |
|---|---|---|
| Bazel module | Shipped | [Use OCX with Bazel][integration-bazel] |
| GitHub Actions | Shipped | [ocx-sh/setup-ocx][setup-ocx], [Use OCX in GitHub Actions][integration-github-actions] |
| DevContainer features | Shipped | [Dev Container Feature][p-integrations-devcontainer] |
| mise backend plugin | Planned | [#34](https://github.com/ocx-sh/ocx/issues/34) |
| Shims & lazy loading | Shipped | [Deferred packages][explanation-deferred-packages] |
| Air-gap export/import | Shipped | [#25](https://github.com/ocx-sh/ocx/issues/25), [Export and import][guide-export-import] |

## Hardening

Stabilizing the CLI interface and package metadata format for long-term reliability. Improved error messages, better documentation, and a commitment to backwards compatibility.

| Feature | Status | Link |
|---|---|---|
| Stable CLI semver | Shipped | [Stability][stability] |
| Schema validation | Planned | — |
| Idempotent PATH setup | Shipped | [#26](https://github.com/ocx-sh/ocx/issues/26) |
| Relocatable symlinks | Not planned | [#23](https://github.com/ocx-sh/ocx/issues/23) |
| Content dedup fix | Shipped | [#27](https://github.com/ocx-sh/ocx/issues/27) |
| API documentation | Planned | — |

<!-- external -->
[ocx-repo]: https://github.com/ocx-sh/ocx
[setup-ocx]: https://github.com/ocx-sh/setup-ocx

<!-- internal -->
[stability]: ./stability.md
[integration-bazel]: ./integration/bazel.mdx
[integration-github-actions]: ./integration/github-actions.mdx
[guide-export-import]: ./guides/export-and-import.mdx
[guide-project-toolchain]: ./guides/project-toolchain.mdx
[guide-verify-installs]: ./guides/verify-installs.mdx
[guide-attest-sbom]: ./publishing/attest-and-sbom.mdx
[explanation-deferred-packages]: ./explanation/deferred-packages.mdx
[p-integrations-devcontainer]: /integrations/devcontainer/
