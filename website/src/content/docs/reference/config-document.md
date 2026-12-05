---
title: "Config document"
---
<!-- doc_type: reference -->

A `config.v2` document is a TOML document published as an OCI artifact. It carries the three header keys `requires`, `extends` and `successor`, the new `[facts]` and `patches.sources` keys, and every key of `config.toml`, which [Configuration](./configuration.md) lists; unknown keys are ignored, so the published JSON schema is where a typo shows.

## `extends` {#config-document-extends}

Base documents, in order, as OCI references.

One entry per repository: naming a repository twice is invalid. Read only in a published `config.v2`
document; a local `config.toml` and a legacy payload ignore it.

- Type: `array`
- Default: `[]`
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `facts.<name>` {#config-document-facts}

Host facts for `fact:<name>` rule matchers (`[facts]`).

Folded per key: config layers in load order, then the host-local tiers win; a system-tier fact is locked.

- Type: `string`
- See: [Configure OCX defaults](../guides/configure-ocx.mdx)

## `patches.sources` {#config-document-patches-sources}

Rule set sources (version 2 world), in order, at most 64 after the fold.

Append across layers and tiers, one entry per repository: a nearer reference for a repository
already listed replaces it at the earlier position. A repository the system tier names is locked.

- Type: `array`
- Default: `[]`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `requires` {#config-document-requires}

Requirements the running OCX must meet before it applies any key of this document.

Every document of a chain must pass. A key other than `ocx` fails the gate.

- Type: `table`
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `requires.ocx` {#config-document-requires-ocx}

A version requirement the running OCX version must satisfy, in the rule document's version grammar.

A bound denotes its whole line: `>=0.7.0` admits `0.7.0-rc1` and development builds of `0.7.0`.

- Type: `string`
- Default: unset
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `successor` {#config-document-successor}

Successor candidates, in order; each names a `config.v2` document to move to with `ocx config upgrade`.

Read from the host's own root only, and at most eight entries (`ocx config push` refuses more).

- Type: `array`
- See: [Move to config.v2](../guides/move-to-config-v2.mdx)

## `successor.source` {#config-document-successor-source}

The OCI reference of the successor `config.v2` document.

- Type: `string`
- See: [Move to config.v2](../guides/move-to-config-v2.mdx)
