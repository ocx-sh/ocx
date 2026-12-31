---
title: "Launcher forwarding"
description: "How a generated launcher re-enters OCX with the package root baked in, and which OCX settings a running OCX forwards to the OCX processes it spawns."
---
<!-- doc_type: explanation -->

This page explains how a generated launcher records its package root and how a running `ocx` forwards its configuration to every `ocx` it spawns.

## Launcher Embedding {#launcher-embedding}

OCX writes a launcher for each of a package's declared [entry points][entry-points]. Each launcher delegates to the internal `ocx launcher exec` subcommand, with the package-root path stored in a record beside it.

The launcher is the same native program on Linux, macOS and Windows. Its record `pipx.launch` is one JSON line:

```json title="pipx.launch"
{"type":"package","schema_version":1,"package_root":"/home/alice/.ocx/packages/ocx.sh/sha256/ab/c123…"}
```

The launcher `pipx` (`pipx.exe` on Windows) derives its entry-point name from its own file name and reads `pipx.launch` for the package root. It then starts `ocx launcher exec "<pkg-root>" -- "pipx" <args…>`. On Windows it spawns through `CreateProcessW`, never `cmd.exe`.

`ocx launcher exec` forces the private surface internally — no flag needs to be stored in the record. The stable wire ABI is the `launcher exec` subcommand name pair and positional shape.

See the [Entry points][entry-points] in-depth page for the full launcher generation pipeline, the record rules, and cross-platform launcher behavior.

## OCX Configuration Forwarding {#ocx-forwarding}

Two variables cross into every `ocx` descendant. [`__OCX_ENV_STATE`][env-ocx-env-state] is the OCX-only state: a versioned value with a plaintext header and a compressed payload. [`OCX_BINARY_PIN`][env-ocx-binary-pin] names the binary that child runs. Together they keep configuration coherent across a chain. One example is [`ocx package exec`][cmd-package-exec] running a tool that invokes a generated [entry-point launcher][entry-points]. That launcher re-enters OCX.

| Carrier | Content | Purpose |
|---|---|---|
| [`OCX_BINARY_PIN`][env-ocx-binary-pin] | The stable install path when the running OCX is the installed one, else the running binary | Pins the inner OCX to a binary that survives an update of the one that installed the package |
| [`__OCX_ENV_STATE`][env-ocx-env-state] | Header: narrowing policy (`n=offline`, `n=frozen`, ...) and the home (`h=`). Payload: applied values, received policy, session selection | Child OCX stays offline or frozen if the outer was, and resolves the same home |

The root flags `--config`, `--remote`, `--offline`, `--frozen` and `--index` reach children through the state. `--no-consent` reaches them as a narrowing. Subcommand flags such as `--no-verify` never do.

The resolved `[mirrors]`, `[patches]`, `[managed]`, `[records]` and toolchain-root settings travel the same way. A launcher re-entry takes no flags of its own. It sees the same mirror map, companion overlay and records sink as the invocation that started it.

An unreadable state, whether from another major version or garbled, is never an error. Its header still narrows, so an offline invocation stays offline, and OCX prints one warning.

The running OCX's parsed flags are authoritative. They overwrite what the inherited state says, so a stale exported `OCX_OFFLINE=1` cannot override an outer `ocx` invoked without `--offline`. Under `--clean` the child environment starts empty and the state is written afresh from the outer OCX's parsed settings. No ambient shell export can bypass this.

Some settings have no command-line flag: [`OCX_DEFAULT_REGISTRY`][env-ocx-default-registry], [`OCX_INSECURE_REGISTRIES`][env-ocx-insecure-registries], [`OCX_ALLOW_YANKED`][env-ocx-allow-yanked], [`OCX_NO_PROJECT`][env-ocx-no-project], [`OCX_NO_CONFIG_REFRESH`][env-ocx-no-config-refresh] and [`OCX_NO_UPDATE_CHECK`][env-ocx-no-update-check]. The child reads them from the environment it inherits. Two of them also have a config counterpart: `OCX_DEFAULT_REGISTRY` overlays `[registry] default`, and `OCX_INSECURE_REGISTRIES` unions with `[registries.<name>] insecure`.

A release chosen with [`--use-version`][guide-ocx-version] or `OCX_USE_VERSION` reaches the programs that OCX starts, as `OCX_USE_VERSION`. A launcher follows that variable too. Without it, a toolchain launcher decides again for its own project, and a package launcher stays on the running release. A chosen release from the object store adds its directory to the `PATH` of the programs it starts, except with `--clean`. It stands below the directories of their packages.

:::caution[Presentation flags do not propagate]
`--log-level`, `--format`, and `--color` are outer-presentation choices and never flow into a child OCX via env. This ensures that running `pipx --version` through a launcher produces only pipx's output, not OCX logs.
:::

Some variables are deliberately outside what travels. [`OCX_LAZY_MODE`][env-ocx-lazy-mode], [`OCX_LAZY_REPORT`][env-ocx-lazy-report] and the three toolchain settings [`OCX_TOOLCHAIN_ACTIVATE`][env-ocx-toolchain-activate], [`OCX_TOOLCHAIN_PINNED`][env-ocx-toolchain-pinned] and [`OCX_TOOLCHAIN_UPDATE`][env-ocx-toolchain-update] change *when* or *how* content reaches `PATH`. They never change *which* digest resolves, so a child reads its own environment. The same holds for [`OCX_SELF_UPDATE`][env-ocx-self-update], [`OCX_UPDATE_CHECK_INTERVAL`][env-ocx-update-check-interval], [`OCX_CEILING_PATH`][env-ocx-ceiling-path] and [`OCX_SIGSTORE_TRUSTED_ROOT`][env-ocx-sigstore-trusted-root]. [`OCX_PROJECT`][env-ocx-project] selects per invocation and is never forwarded. A tool started under `ocx --project <file> exec` discovers its own project, and can pass `--project` or `--global` to a nested OCX without a conflict.

A child inherits `OCX_SIGNING_KEY`, `OCX_KEY_PASSWORD`, `OCX_IDENTITY_TOKEN`, `OCX_TELEMETRY_HEADERS` and `OCX_ANNOUNCE_GIT_TOKEN` from the caller, plugins (`ocx-<name>`) included. The registry tokens `OCX_AUTH_<REGISTRY>_TOKEN` travel the same way. OCX never writes any of them into its execution state and never prints them. Under `--clean` the child starts from an empty environment, so none of them is present. A credential variable can hold an `env://<NAME>` [secret reference][env-secret-references] instead of the value. A nested `ocx` resolves that reference against its own environment.

Launcher children re-enter through a local package root, not a registry, so they need no registry credentials. The runner variables that `--ci` and `--ci-annotations` read are not forwarded either, because the CI output files are runner-managed paths.

Execution records carry the composition mode of the invocation as `envMode`. [Execution records][execution-records] covers it.

[entry-points]: ./entry-points.mdx
[guide-ocx-version]: ../guides/choose-ocx-version.mdx
[env-secret-references]: ../reference/environment.md#secret-references
[cmd-package-exec]: ../reference/command-line/package-consuming.md#package-exec
[env-ocx-binary-pin]: ../reference/environment.md#ocx-binary-pin
[env-ocx-env-state]: ../reference/environment.md#ocx-env-state
[env-ocx-project]: ../reference/environment.md#ocx-project
[env-ocx-default-registry]: ../reference/environment.md#ocx-default-registry
[env-ocx-insecure-registries]: ../reference/environment.md#ocx-insecure-registries
[env-ocx-allow-yanked]: ../reference/environment.md#ocx-allow-yanked
[env-ocx-no-project]: ../reference/environment.md#ocx-no-project
[env-ocx-no-config-refresh]: ../reference/environment.md#ocx-no-config-refresh
[env-ocx-no-update-check]: ../reference/environment.md#ocx-no-update-check
[env-ocx-lazy-mode]: ../reference/environment.md#ocx-lazy-mode
[env-ocx-lazy-report]: ../reference/environment.md#ocx-lazy-report
[env-ocx-toolchain-activate]: ../reference/environment.md#ocx-toolchain-activate
[env-ocx-toolchain-pinned]: ../reference/environment.md#ocx-toolchain-pinned
[env-ocx-toolchain-update]: ../reference/environment.md#ocx-toolchain-update
[env-ocx-self-update]: ../reference/environment.md#ocx-self-update
[env-ocx-update-check-interval]: ../reference/environment.md#ocx-update-check-interval
[env-ocx-ceiling-path]: ../reference/environment.md#ocx-ceiling-path
[env-ocx-sigstore-trusted-root]: ../reference/environment.md#ocx-sigstore-trusted-root
[execution-records]: ../reference/execution-records.md
