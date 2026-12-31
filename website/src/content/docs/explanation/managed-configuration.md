---
title: "Managed configuration"
description: "Where the managed tier sits in the configuration chain, why refresh never blocks, how locks and publishing work."
---
<!-- doc_type: explanation -->

This page explains how the `[managed]` configuration tier behaves once a host has adopted it. The tier delivers a chain of config layers. Each config layer is a `config.v2` document that can extend other documents. The page covers how the chain resolves, what each config layer may set, how a host refreshes and when it refuses a chain. The [Configuration page][config-page] introduces the tier and the precedence around it.

A host can also be on a flat-package setup, where the tier delivers one flat `config.toml` package. The sections marked "flat-package setups" describe it. [Move to config.v2][guide-move] covers the way from one to the other.

## Where it sits in the chain (flat-package setups) {#managed-position}

This section describes the flat package line. The seed pointer is part of the ordinary `$OCX_HOME/config.toml` file, the [OCX home tier][tier-ocx-home]. The package it resolves to is a **synthetic fifth tier**. It is a locally cached payload, folded in after the three static-file tiers and below [`OCX_CONFIG`][env-config] and [`--config`][arg-config]. The [full precedence table][config-precedence] shows where it sits among every other source.

The cached payload lives at `$OCX_HOME/state/managed-config/snapshot.json`. Only [`ocx config update`][cmd-config-update], [`ocx config setup`][cmd-config-setup], `ocx self setup --managed-config` and the background tick under `refresh = "apply"` write it. It records:

- the source it was fetched from,
- the tag it tracked at that moment,
- the package's top-level manifest digest, which is the tier's drift identity,
- the fetch timestamp,
- the payload text.

A pause file beside it (`pause.json`, written by `ocx config update --pause`) short-circuits the background tick and nothing else. An expired or corrupt pause file reads as absent.

Before OCX merges the snapshot, it checks the embedded provenance. The `source` the snapshot was fetched from must match the effective `source`: an [`OCX_MANAGED_CONFIG`][env-ocx-managed-config] override, or else the seed. The registry and repository must match. When the seed pins a digest, that exact digest must match too.

Tags float within the repository, so a host pinned to an older version with `ocx config update <version>` still passes. A cross-repository mismatch is treated as if no snapshot exists, even when `required = false`.

This closes a real failure mode. A CI job may reuse a cached `$OCX_HOME` from a *different* pipeline, pointed at a different managed-config source. It must never silently inherit that pipeline's mirrors, patch registry or default registry.

The client that fetches the package is built only from **local-only** config tiers. The payload's own `[mirrors]` never contributes to the route used to fetch it. This adds defense in depth to the [one-hop `[managed]` strip](#managed-one-hop), which already keeps a fetched payload from redirecting the tier that fetched it. A compromised payload cannot also redirect the *transport* used for its next refresh.

:::caution[Trust boundary]
The identity gate defends against the wrong content being merged, most often a stale `$OCX_HOME` reused across CI pipelines. It does not defend against an attacker who already has write access to `$OCX_HOME`. The `config.toml`, the snapshot (`state/managed-config/snapshot.json`) and the pause file are ordinary local state. They sit at the same trust level as any other file such an attacker could edit directly.

The tier's digest pins bind what was fetched from the registry at sync time. They are not a tamper-evidence check against what sits on disk afterward.
:::

## How a chain of config layers resolves {#managed-chain}

A `config.v2` document names its bases in `extends`. The host that adopts the leaf resolves the whole tree on the machine, with no help from the registry beyond serving each document. The result is a list of config layers in load order.

The rules are few:

- Each document loads once, and its bases load before it. The order follows `extends` order, depth first.
- Two tags that resolve to one digest are one source. A diamond, where two units extend one base, loads the base once.
- A repository must appear at one digest. Two paths that reach different digests of one repository are a version conflict, and OCX refuses the chain.
- A repository on the current path, the document's own included, is a cycle. A line extends other repositories, never an older version of itself.
- One `extends` list names a repository once.

A conflict has a fix site: the nearest document where the two paths meet. If that document names the repository in its own `extends`, it pins the repository for its whole subtree. When several ancestors pin one repository, the outermost pin wins. The entry that acts as a pin may carry a different digest than the entries below it, and the pinned version brings its own bases.

| Case | Result |
|---|---|
| A leaf extends two units, and both reach one base at one digest | The base loads once, before both units |
| Two units reach the base at different digests | Refused, with both paths and the fix site |
| The leaf names the base in its own `extends` | The leaf's entry wins everywhere below it |
| A pin that reaches only one of two conflicting paths | Still refused |
| `org:2` extends `org:1` | Refused as a cycle: same repository |

The resolver is a pure function over fetched documents, and its output depends only on document contents. A refresh that overlaps a cascade push of one repository can see two tags at different digests. It then refuses with a version conflict, the previous chain stays, and the next refresh succeeds.

The documents fold with the ordinary merge rules at the slot of the managed tier, in load order. A later config layer wins a scalar, tables merge by key and `[[trust.policy]]` entries append. [Facts and rule sources][config-merge-new] follow their own rules.

## What a config layer may set {#managed-power}

Every config layer folds at the managed-tier slot. Each therefore carries the power of the seed over the keys it sets, such as mirrors, registries, CA settings, rule sources and the default registry. An author who extends a base hands that power to whoever can move the base's tag. Signing a base and declaring a policy for it narrows that, as [Signing][signing-page] explains.

A config layer loads whole or not at all. The only reason not to load one is a required signature that fails. A document that is unsigned, or whose signature was not checked because none is present, folds every key it sets, `[[trust.policy]]` included. The one limit is the host's own `signatures` setting for a registry: a layer cannot lower it, and [`ocx config why`][cmd-config-why] lists the key a host-local setting overrode.

Every document passes the same guards as a flat payload. OCX strips `[managed]` with a warning and `[update]` without one. It refuses `patches.registry`, `patches.path` and `patches.required` in a `config.v2` document, because such a document names no legacy descriptors.

## Where the resolved chain lives {#managed-chain-state}

The host stores the chain under `$OCX_HOME/state/config-chain/`. Each document is an immutable file named by its digest. One pointer file, called the resolved chain file (`current.toml`), says which documents are live.

A refresh writes the new documents first, then replaces the pointer in one atomic step. That step is the only one that changes what is live. A crash before it leaves the old chain live, and a crash after it leaves the new one. No state is a mix of two chains. One lock serializes refreshes, and a command that loads the chain takes none.

A failed refresh never rewrites the pointer, so the previous chain stays whole. The exit code names the next step. 75 means an unreachable source and 69 a certificate refusal. 79 means a tag the registry does not serve, and 82 an unmet `requires`. 65 or 81 means a refused document.

## When a host refuses a chain {#managed-gate}

Each document may state `requires = { ocx = "<range>" }`. Every document of a chain must pass it. A chain is usable when its pointer parses and every document is present and hashes to its name. Every `requires` must pass. Every config layer that needs a signature must carry a recorded signer.

| Chain at load | Host that moved from a flat-package setup | Host seeded with a `config.v2` document |
|---|---|---|
| Usable | Applies the chain | Applies the chain |
| Not usable | Applies the flat-package copy, and warns once | Applies no managed tier. With `required = true` the command exits 82 when `requires` is the reason |

The fallback is never silent. OCX warns once per invocation with the reason and the remedy. A moved host also refreshes the flat-package copy at each refresh, so the way back stays current.

## One file, many OCX versions in a chain {#managed-chain-compat}

A key that a binary does not know is ignored, as [One file, many OCX versions](#managed-forward-compat) describes. Use `requires` for a change that a 0.6.x binary must not apply, as [Roll out configuration changes][user-guide-managed-config-incompatible] shows.

## Project versions of OCX {#managed-use-version}

A project can [name its own OCX release][guide-ocx-version]. A [`requires`](#managed-gate) range in a chain holds for that release too.

The download does not wait for that rule, so that an old installed OCX can fetch a newer release. It uses nothing of a configuration that asks for another release, mirrors and trust rules included. A machine that reaches the registry only through a mirror needs that mirror in a configuration file of its own. When the download fails, the error names the configuration that was left out.

The downloaded release then applies the configuration:

| `required` | A release outside `requires.ocx` |
|---|---|
| `true` | Stops with exit 82 (`config_requires_newer_ocx`) |
| `false` | Warns and runs without the managed configuration |

[`ocx version`][cmd-version], `ocx about`, `ocx clean`, `ocx shell allow`, `revoke`, `state` and `completion`, and the `ocx config` commands are exempt. A host that moved from a flat-package setup applies its flat-package copy instead, also with `required = true`. To keep projects on the releases you allow, set `required = true` together with `requires.ocx`.

## Why refresh never blocks a command {#managed-refresh}

Some corporate policy-sync tools contact a central server on every invocation. That suits an always-connected device. It breaks a build tool that must run identically on a laptop on a plane and on a CI runner behind a firewall. OCX never resolves config that way. Every ordinary command reads the snapshot already on disk, with zero network access.

Only three things touch the network:

- an explicit sync with [`ocx config update`][cmd-config-update],
- an [`ocx config setup`][cmd-config-setup] or `ocx self setup --managed-config` run, which reconciles an already-adopted seed every time and not only the first,
- an optional background tick. Under `refresh = "apply"` the tick also re-checks the patch registry.

The tick never blocks the command it rides along with. It is a throttled, best-effort probe, governed by [`interval`][config-managed-interval]. It does one of three things:

- applies a new snapshot silently (`refresh = "apply"`), or, when the config has not changed, re-checks the patch descriptors of its `[patches]` tier,
- prints a one-line stderr advisory (`refresh = "notify"`, the default),
- does nothing (`refresh = "manual"`).

A registry that is down, or a network that is unreachable, degrades the tick to a no-op. It never becomes a command failure.

The tick skips itself before contacting the registry in the same three situations that silence OCX's own [update check][env-ocx-no-update-check]:

- inside CI (`CI` set),
- under [`--offline`][arg-offline] or [`OCX_OFFLINE`][env-offline],
- whenever stderr is not a terminal.

Two more conditions gate it: an active [pause][cmd-config-update], and an [`interval`][config-managed-interval] throttle window that has not yet elapsed. [`OCX_NO_CONFIG_REFRESH`][env-ocx-no-config-refresh] is the explicit kill switch on top of all five.

One consequence matters. `refresh = "apply"` never auto-converges a CI runner or another headless host, however the tier is configured. Those hosts converge only through an explicit [`ocx config update`][cmd-config-update].

None of that gates the setup-time re-sync. `ocx config setup` and `ocx self setup --managed-config` reconcile an already-adopted seed inside CI, non-interactively, and regardless of [`OCX_NO_CONFIG_REFRESH`][env-ocx-no-config-refresh]. Only three things skip it:

- [`--offline`][arg-offline] or [`OCX_OFFLINE`][env-offline],
- a digest-pinned seed, which is content-addressed and has nothing to converge toward,
- an in-force [pause][cmd-config-update].

That re-sync is also best-effort rather than tick-like. A fetch failure keeps the existing snapshot and exits 0 instead of degrading to a silent no-op probe.

## One file, many OCX versions {#managed-forward-compat}

A fleet is never on one OCX version. That is the reason this tier exists. The payload an operator publishes is read by whatever binaries the hosts happen to run, including binaries released before the payload was written.

OCX answers by [ignoring what it does not recognize][config-unknown-keys]. It skips an unknown section, and an unknown key inside a known section, and everything else in the file still applies.

The alternative is rejecting the file. That is the failure mode worth naming, because it looks safe. A single new key would take the *entire* payload out of service on every host that had not upgraded. A fleet-wide mirror map and patch registry would vanish at once. Degrading to "the parts I understand" keeps a rollout independent of upgrade order, which makes central publishing safe at all.

The trade is that a typo silently does nothing instead of failing loudly. Three tools catch typos at different points:

- Write payloads against the [config schema][config-schema], so your editor catches them where they are cheap.
- Run [`ocx config test`][cmd-config-test] before publishing to catch the rest.
- Run [`ocx config update --check`][cmd-config-update] afterward to see what a host resolved.

The same tolerance covers a value this binary does not know. A later OCX may add a new [`refresh`][config-managed-refresh] posture. A host running an earlier OCX ignores it with one warning and applies the default. It does not fail the file, so the rest of the section still takes effect.

Tolerance handles *added* keys. A key whose meaning or value shape changes needs the other lever: a new tag family, with fleets moving over as they upgrade. See [rolling out an incompatible change][user-guide-managed-config-incompatible].

## What a payload cannot set {#managed-update}

One section is deliberately outside the managed tier's reach. [`[update]`][config-update] decides whether this host installs a new OCX in the background, and that is a personal choice. A payload that carries `[update]` has the section dropped before the merge. An `ocx.toml` that carries it fails to parse.

The reason is the direction of trust. A fleet operator or a cloned repository can supply registries, mirrors and patches, because those name where content comes from. Neither should be able to switch on binary replacement on a host that did not ask for it. The checks never run in CI at all, so a fleet has no need to push the setting.

An invalid value in the [`[update]`][config-update] file section is ignored and the next source applies. An invalid [`OCX_SELF_UPDATE`][env-ocx-self-update], [`OCX_TOOLCHAIN_UPDATE`][env-ocx-toolchain-update] or [`OCX_UPDATE_CHECK_INTERVAL`][env-ocx-update-check-interval] exits 78 and names the variable.

## Offline and `required` {#managed-offline}

[`required`][config-managed-required] decides whether a tier that contributes nothing is fatal. OCX makes that decision against **local disk state**, not network reachability.

- `required = true` (the default) fails closed identically online and offline. It reports `SnapshotRequired` with exit 78 until [`ocx config update`][cmd-config-update] syncs a snapshot.
- `required = false` lets the command proceed with the tier contributing nothing, whether or not the registry is reachable at that moment.

The gate reads what actually reached the merged config, not whether a file is present. A snapshot that matches `source` but whose payload is not a usable config applies nothing. `required = true` fails closed on it too (`SnapshotUnusable`, also exit 78).

An identity check alone would report such a tier satisfied while none of its settings were in force. That would fail open in the one place an operator asked to fail closed. Unknown keys and sections are not "unusable". They fold normally, as the section above describes.

A machine that adopted the tier once and then goes fully offline resolves configuration identically to when it was last online. Examples are a laptop on a plane and an air-gapped runner reusing a warm `$OCX_HOME`. The snapshot is the tier's entire runtime state.

## The seed fields {#managed-fields}

The `[managed]` table in `$OCX_HOME/config.toml` carries four keys. `ocx config setup` or `ocx self setup --managed-config` normally writes them, rather than a human. Both re-serialize the same four fields with their resolved values. Bootstrapping performs a synchronous fetch before it writes the seed, so a network failure leaves no partial state.

- **`source`** is the OCI reference of the managed-config package, `<registry>/<repository>[:<tag>][@<digest>]`. Omitting it, or the whole table, leaves the tier inactive. A present but empty `source = ""` is a hard error, the same guard as an empty `[patches] registry` or `[mirrors]` value. [`OCX_MANAGED_CONFIG`][env-ocx-managed-config] overrides it for one invocation and is never written back.
- **`source` resolution.** A registry-less `source` resolves against the **built-in** default registry (`ocx.sh`), never a configured `[registry] default`. The tier's trust root therefore cannot be redirected by the config it is about to replace. Use a fully qualified reference in corporate seeds.
- **`source` pinned by digest.** The pin binds the tier to that exact content. The `required` gate then accepts only a snapshot carrying that digest, so a drifted registry fails closed until the pin is updated.
- **`required`** (default `true`) is the fail posture from [Offline and `required`](#managed-offline). Under `false` the tier contributes nothing until synced, and a throttle-gated stderr hint replaces the failure.
- **`refresh`** (`apply`, `notify` or `manual`, default `notify`) is the background posture from [Why refresh never blocks a command](#managed-refresh). An unknown value is ignored with one warning and `notify` applies, in the local seed and in a payload alike. The `[update]` keys read the same three values with the same leniency.
- **`interval`** (a [duration][value-duration] written as text, default `1d`) is the minimum spacing between background probes. `"0"` or `"0s"` disables the throttle, so every eligible invocation probes. `ocx config update` always bypasses it. Bare digits are seconds. The `[update]` table has its own separate `interval`, also a duration. Older releases read the same file and accept only one whole number with at most one of `s`, `m`, `h` or `d`, so keep the short form such as `1d` here.

## One hop only {#managed-one-hop}

OCX strips a `[managed]` section inside the fetched payload before the merge, with a warning. The tier that fetched a payload can never be redirected or loosened by that same payload. Every other section in the payload merges normally. A payload's `[update]` is dropped too (see [What a payload cannot set](#managed-update)).

## System locks {#managed-locks}

A section declared at the system tier (`/etc/ocx/config.toml`) is locked. No lower tier, no managed payload and, where the section has one, no environment variable can change it. The lock applies before OCX folds in the managed content, the same as for any lower tier. Each section locks in the shape that fits it:

| Section | What the system declaration locks |
|---|---|
| `[registry]` | `default`, unconditionally. There is no `required` field to gate it on. |
| `[registries.<name>]` | Each entry, per entry: `index`, `trusted_hosts` and `insecure`. An explicit `insecure = false` also subtracts the host from [`OCX_INSECURE_REGISTRIES`][env-insecure-registries]. A system tier silent about `insecure` locks nothing. |
| `[mirrors]` | Per host and per role. A plain string locks both roles. An object with only `index` locks the index role and leaves the registry role to a lower tier. |
| `[patches]` | The **system-required** posture. With `required = true` (or no `required` line, which defaults to `true`), no higher tier can redirect, suppress or fail-open the tier, including `OCX_PATCHES` and a per-package `no-patches`. An explicit `required = false` is not locked. |
| `[records]` | The whole block, `dir`, `name` and `required` together, because a collector depends on the sink location and the filename pattern as a pair. See [execution records](../reference/execution-records.md#execution-records-configuration). |
| `[managed]` | A declaration with `required = true` (the default) is itself non-overridable by a lower tier. |
| `[[trust.policy]]` | Each entry **governs alone** for the scopes it matches. Policies otherwise pool across tiers, see [tier precedence](./signing.mdx#identity-matching-tiers). |
| `[sigstore."<host>"]` | Each instance table whole, not per field. A scalar trust root cannot pool, because two Fulcio CAs are an ambiguity, not a merge. |
| `extra_ca_certs`, `extra_ca_certs_pem` | The pair, once the system file sets either one. See [proxy and CA](../integration/proxy-and-ca.mdx#ca-system-lock). |

## Publishing to a fleet {#managed-publish}

The payload is an ordinary `config.toml`, and most keys travel as written, `toolchain_dir` included. One publish moves every host's project trees onto a chosen volume. A refused value in a payload is still exit 78, reported as `config.toml` `toolchain_dir`.

Three kinds of value need care. A value that names something on the operator's machine, or that could widen trust, must not arrive over the channel it governs.

```toml title="config.toml"
# Payload published with ocx config push
toolchain_dir = "~/.cache/ocx/toolchains"

[mirrors]
"ghcr.io" = "https://artifactory.corp/ghcr-remote"
```

```toml title="$OCX_HOME/config.toml"
# the seed on each host
[managed]
source   = "internal.company.com/ocx-config:user"
required = true
refresh  = "notify"
interval = "1d"
```

- **Paths are inlined at publish time.** [`ocx config push`][cmd-config-push] reads a path-form `trusted_root`, checks that it parses as a Sigstore trusted root, and publishes it as `trusted_root_json`. It reads a path-form `extra_ca_certs` and publishes it as `extra_ca_certs_pem`. Comments, key order and every other field survive. OCX re-checks the payload against the 64 KiB cap after inlining, and refuses a value that fits as a path but not once inlined.
- **A `kind = "key"` signer by path is refused.** `push` exits 78 and names `key_pem` as the fix. A KMS reference is not a path and travels with the payload. A backend OCX has not implemented is refused as exit 82 (`unsupported_key_backend`). Local tiers leave `key` unrestricted.
- **The consuming side drops only what names a file on its own disk.** Adopting a managed `source` trusts its publisher, so a payload behind a rolling tag has the same capabilities as one behind a digest. Whoever can move the tag can change the Sigstore trust root and endpoints, the index routing and signers, and the shell consent grants of every host that follows it. Whether signatures are required is a separate setting, `signatures`. What a managed payload may contribute:

| Payload key | Behaviour |
|---|---|
| `trusted_root` as a path, in a `[sigstore."<host>"]` table | Ignored with a warning: a remote payload cannot name a path on this machine |
| `trusted_root_json`, `fulcio_url`, `rekor_url`, `rekor_upload` | Honored |
| `index_publishers`, `index`, `index_signature`, `index_expiry` | Honored |
| `[mirrors."<host>"]` `index` role | Honored |
| `extra_ca_certs` as a path | Ignored with a warning |
| `extra_ca_certs_pem` | Honored for registry, index, forge and Sigstore traffic |
| `[shell.consent]` | Honored |
| `[update]` | Dropped before the merge |

The client that fetches the snapshot trusts only the local tiers: system, user, `$OCX_HOME`, `OCX_CONFIG` and `--config`. It also trusts [`OCX_EXTRA_CA_CERTS`][env-ocx-extra-ca-certs], and never a CA carried by the payload it is about to fetch. The refresh channel cannot be secured by material it delivers.

:::tip[Learn more]
[Managed-configuration walkthrough][user-guide-managed-config]: config layers, onboarding, CI recipe, staged rollout.
[`[managed]` reference][config-managed]: every field, type, default and error condition.
[`ocx config test` reference][cmd-config-test]: local validation and merge preview before publishing.
[`ocx config update` reference][cmd-config-update]: exit codes, JSON shape and `--check`.
:::

<!-- internal -->
[config-page]: configuration.mdx#managed
[tier-ocx-home]: configuration.mdx#tier-ocx-home
[config-precedence]: configuration.mdx#precedence
[guide-ocx-version]: ../guides/choose-ocx-version.mdx
[cmd-version]: ../reference/command-line/commands.md#version
[config-unknown-keys]: configuration.mdx#merge-rules

<!-- external -->
[config-schema]: https://ocx.sh/schemas/config/v1.json

<!-- reference -->
[config-managed]: ../reference/configuration.md#keys-managed
[config-managed-required]: ../reference/configuration.md#keys-managed-required
[config-managed-refresh]: ../reference/configuration.md#keys-managed-refresh
[value-duration]: ../reference/value-formats.md#duration
[config-managed-interval]: ../reference/configuration.md#keys-managed-interval
[config-update]: ../reference/configuration.md#keys-update

<!-- environment -->
[env-insecure-registries]: ../reference/environment.md#ocx-insecure-registries
[env-ocx-extra-ca-certs]: ../reference/environment.md#ocx-extra-ca-certs
[env-config]: ../reference/environment.md#ocx-config
[env-offline]: ../reference/environment.md#ocx-offline
[env-ocx-managed-config]: ../reference/environment.md#ocx-managed-config
[env-ocx-no-config-refresh]: ../reference/environment.md#ocx-no-config-refresh
[env-ocx-no-update-check]: ../reference/environment.md#ocx-no-update-check
[env-ocx-self-update]: ../reference/environment.md#ocx-self-update
[env-ocx-toolchain-update]: ../reference/environment.md#ocx-toolchain-update
[env-ocx-update-check-interval]: ../reference/environment.md#ocx-update-check-interval

<!-- commands -->
[arg-config]: ../reference/command-line/index.md#arg-config
[arg-offline]: ../reference/command-line/index.md#arg-offline
[cmd-config-setup]: ../reference/command-line/config.md#config-setup
[cmd-config-test]: ../reference/command-line/config.md#config-test
[cmd-config-update]: ../reference/command-line/config.md#config-update
[cmd-config-push]: ../reference/command-line/config.md#config-push

<!-- guides -->
[user-guide-managed-config]: ../guides/manage-config-centrally.mdx#managed-config
[guide-move]: ../guides/move-to-config-v2.mdx
[signing-page]: ./signing.mdx
[cmd-config-why]: ../reference/command-line/config.md#config-why
[config-merge-new]: configuration.mdx#merge-rules-new
[user-guide-managed-config-incompatible]: ../guides/roll-out-config-changes.mdx#managed-config-incompatible
