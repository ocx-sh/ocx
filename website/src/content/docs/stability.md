---
title: "Stability"
---
<!-- doc_type: explanation -->

What OCX promises not to change, which commands are still moving, and how a removal is announced.

## Release line {#release-line}

| Release | Rule |
|---|---|
| 0.7.0 | The last feature batch and the freeze. The last breaking pass lands here. |
| 0.7.x | Adds only. |
| 0.8 | Fixes only. |
| 1.0 | The next point where a stable item may break. |

Before 1.0, a breaking change to a stable item waits for 1.0, and a breaking change to an experimental item ships in a minor release.

[Security][security-versions] states which releases receive fixes.

## Interfaces {#interfaces}

The interface is what other tools and published artifacts depend on:

- the `--format json` reports and the error document
- the command and flag grammar
- exit codes
- the `OCX_*` environment variables
- persisted files, the index wire and the OCI wire

The meaning of an exit code never changes. New codes may be added, and a failure may move from the generic code to a specific one. [Exit codes][exit-codes] lists them. [Machine interface][machine-interface] describes the documents.

## Never an interface {#not-an-interface}

These may change in any release:

- plain-text output
- help text and its wording
- log lines and progress output
- the disk layout under `OCX_HOME`

A JSON report carries paths. Read them from the report, not from the layout.

## Stability levels {#levels}

Every command has one of three levels.

| Level | Meaning |
|---|---|
| stable | Frozen from 0.7.0. It breaks only at 1.0. |
| experimental | May change in any 0.7.x release. It becomes stable or is removed by 0.8.0. |
| internal | Plumbing that OCX calls on itself. No promise at all. |

An experimental command opens its help with `(experimental)`. The level is also published in the command-line schema and in the [stability table][command-line-stability]. Opt-in switches do not exist: the level is a label, not a gate.

At 0.7.0 the experimental commands are `vendor`, `export`, `import`, their `package` variants and `cache prune`. The internal commands are `launcher exec`, `launcher shim` and `shell state`, together with the `__OCX_*` variables.

`ocx-sdkgen --lang json` writes the machine interface as JSON files. The layout of its `cli.json` is experimental at 0.7.0.

## Deprecation and removal {#deprecation}

A deprecation ships in a minor or patch release. The old spelling keeps working and warns on stderr, in JSON mode too:

```text
warning: <old> is deprecated and will be removed in 1.0.0; use <new>
```

The `--legacy` flag of `config push`, `config test`, `patch push` and `patch test` is removed in 1.0.0, with the older format it selects. Its warning names the format that replaces it.

At 1.0.0 the spelling is removed. A removed spelling fails with a tombstone, which points at its replacement:

```text
error: <old> was removed in 1.0.0
help: use <new>
```

The 0.7.0 removals already behave this way, for example `error: 'run' was removed in 0.7.0`. These tombstones stay until 1.0.

## Breaking changes {#breaking-changes}

A break to a stable item is announced in the changelog under its release, marked as breaking. Machine-readable documents also raise their version, as [Machine interface][machine-interface-versions] explains.

<!-- internal -->
[security-versions]: ./security.md#supported-versions
[exit-codes]: ./reference/exit-codes.md
[machine-interface]: ./reference/machine-interface.md
[machine-interface-versions]: ./reference/machine-interface.md#machine-interface-versions
[command-line-stability]: ./reference/command-line/index.md#stability-levels
