---
title: "ocx patch"
---
<!-- doc_type: reference -->

## `ocx patch` {#patch}

Manage patch overlays for a project.

```text
ocx patch [OPTIONS] <COMMAND>
```

## `ocx patch freeze` {#patch-freeze}

Freeze companion package digests to a snapshot for reproducible builds.

Resolves every companion and descriptor digest in the active patch overlay and writes a `patches.snapshot.json` file beside `ocx.lock`. Once frozen, setting `OCX_PATCH_SNAPSHOT` to that path makes all env composition prefer the pinned digests over live tag lookups.

Works offline: only the local object store is consulted.

When the host names rule-set sources, the snapshot is version 3 and also lists each rule set at the digest it is pinned to. Every named source needs a verified pin from `ocx patch sync`; a source without one exits 78 and writes nothing.

Without rule-set sources the snapshot stays version 2.

Adopting a snapshot is a deliberate opt-in, independent of `--frozen` (which freezes package tags only; companions still resolve live). Companions are pinned per `repository:tag`, so a descriptor naming one repository at two tags freezes both versions independently.

Under `--global` the file is written beside `$OCX_HOME/ocx.lock`; the flag goes before the subcommand.

```text
ocx patch freeze [OPTIONS]
```

## `ocx patch publish` {#patch-publish}

Publish a patch descriptor to the patch registry.

Reads a descriptor JSON file and validates it. Then it pushes the descriptor to the configured patch registry.

The target is either the reserved global repository (`--global`) or the package-specific sub-path for a given base identifier.

The descriptor only references companion packages by identifier. Publish the companion packages separately with `ocx package push`.

Requires network access; fails in offline mode.

`--registry HOST/PATH` overrides the configured `[patches]` tier for this command, which bootstraps a new patch registry without a config block. The descriptor is validated before any network work, so a malformed file fails with its path named.

```text
ocx patch publish [OPTIONS] --descriptor <FILE> [BASE-ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--descriptor` | `FILE` | Path to the patch descriptor JSON file to publish |
| `--global` |  | Publish the descriptor as the global descriptor so it applies to every base. Stored at the reserved `global` repository in the patch registry. Mutually exclusive with a base identifier |
| `--registry` | `HOST/PATH` | Patch registry to publish to, as `HOST/PATH` (e.g. registry.corp.example/ocx-patches) [config: patches.registry] |

## `ocx patch push` {#patch-push}

Push a patch rule document to the patch registry.

Validates the authored document, compiles every script it names, prints lints, inlines the scripts, and pushes it as an OCI artifact with no layers. A tag starting with `__ocx.` is refused.

Companion references that do not resolve are warned about, since a mistyped companion fails every host whose rule names it; `--offline` skips that check.

Scripts are read only from plain file names beside the document. With `--cascade`, pushing `1.2.0` also advances `1.2`, `1` and `latest`.

`--sign` signs the document before any tag is written.

Publish a version 1 descriptor with `ocx patch publish` instead.

Details: <https://ocx.sh/docs/reference/command-line/patch/#patch-push>

```text
ocx patch push [OPTIONS] --identifier <IDENTIFIER> <FILE>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--cascade` |  | Update rolling tags derived from the version tag |
| `--fulcio-url` | `URL` | Fulcio CA endpoint (the keyless certificate issuer) |
| `--identifier`, `-i` | `IDENTIFIER` | Identifier under which the rule document is published (e.g. `corp/patches/java:1.2.0`) |
| `--identity-token-file` | `PATH` | Read the OIDC identity token from this file (highest precedence) |
| `--identity-token-stdin` |  | Read the OIDC identity token from stdin (second precedence) |
| `--key` | `REF` | Sign or verify with a key pair instead of keyless Sigstore |
| `--no-rekor-upload` |  | Skip the Rekor entry [config: sigstore.{name}.rekor_upload] |
| `--no-tty` |  | Suppress the interactive browser OAuth fallback (CI / headless) |
| `--rekor-upload` |  | Record the signature in the Rekor transparency log [config: sigstore.{name}.rekor_upload] |
| `--rekor-url` | `URL` | Rekor transparency-log endpoint [config: sigstore.{name}.rekor_url] |
| `--sign` |  | Sign the pushed document before any tag is written |
| `--signature-format` | `bundle\|simplesigning\|both` | Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer, never replacing one; `attest` with no signing identity refuses it (exit 64) |

## `ocx patch sync` {#patch-sync}

Sync patch rule sets from the registry; refresh older descriptors.

Requires network access.

When the host names rule-set sources, it admits and pins each one and reports `pinned`, `unchanged` or `failed` per source, with the rules this OCX cannot evaluate. Every source is attempted; a source that fails keeps its last pin, and the command exits with the code of the first failure.

A failed row carries a `message` and a `detail` slug, the `error.detail` an error document gives for the same failure.

Without rule-set sources it re-fetches every patch descriptor for all installed packages and the global descriptor, and installs any newly-referenced companion packages.

This command also picks up patches for packages installed before patch configuration was added. All states are re-checked regardless of what was previously recorded.

The scope is every installed package, the tools locked in every known project's `ocx.lock`, and the global descriptor. It is to the patch tier what `ocx index update` is to the index, not what `ocx index sync` is.

Other commands re-check descriptors they have already seen (`install`, `pull`, `lock`, `add`, `update`, `package test`) or fetch only unseen ones (`exec`, `env`). Under a `required` tier a descriptor that was present and is now gone fails them with exit 79 until this command records it as absent.

Under `OCX_PATCH_SNAPSHOT` none of them re-checks anything.

Without `--platform` it resolves every concrete ship platform (linux/amd64, linux/arm64, darwin/amd64, darwin/arm64, windows/amd64, windows/arm64), not only the host. The synced set therefore covers whatever a teammate might run offline.

Pass one `--platform` to narrow it.

```text
ocx patch sync [OPTIONS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |

## `ocx patch test` {#patch-test}

Compose a patch rule document onto a base locally, without publishing.

Reads an authored rule document (`--rules`) or an older descriptor JSON file (`--descriptor`) and composes its matched companions onto the given base identifier in a scratch store. It then runs a test script, runs a trailing command in the composed environment, or prints the composed environment.

Composes the surface a consumer of the base sees, or the base's own with `--self`.

Lets a maintainer verify a rule document or a descriptor before publishing it. With `--rules`, the JSON report also lists how each rule applied to the base and which bases carry no version annotation; `--fact NAME=VALUE` sets a fact for the evaluation.

Required companion packages must be resolvable (installed locally or pulled from the registry); an unresolvable required companion fails the command. An optional companion that cannot be resolved is warned about and skipped, matching production fail-open.

Nothing is published and `$OCX_HOME` is not modified. With `--script`, a Starlark test script runs against the composed environment.

```text
ocx patch test [OPTIONS] <--descriptor <FILE>|--rules <FILE>> <BASE-ID> [-- <COMMAND>...]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--clean` |  | Start the child from an empty environment holding only the composed variables (plus `SystemRoot` on Windows) |
| `--companion-archive` | `PATH` | Path to a local archive for a companion package, read without a registry round-trip; needs a `<archive-stem>-metadata.json` sidecar whose identifier names a companion the descriptor lists. Repeatable |
| `--descriptor` | `FILE` | Path to the version 1 patch descriptor JSON file to compose |
| `--env` | `NAME\|KEY[:TYPE[:SEP]]=VALUE` | Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without a value exits 64 |
| `--fact` | `NAME=VALUE` | Fact to evaluate the rules with, as `NAME=VALUE`. Repeatable |
| `--isolate` |  | Remove every value OCX applied to the calling environment before composing |
| `--platform`, `-p` | `PLATFORM` | Target platform for composing the environment. Defaults to the host platform |
| `--registry` | `HOST/PATH` | Patch registry to compose against, as `HOST/PATH` (e.g. registry.corp.example/ocx-patches) [config: patches.registry] |
| `--rules` | `FILE` | Path to the authored rule document (version 2) to evaluate |
| `--script` | `PATH` | Path to a Starlark test script to run in the composed environment. Mutually exclusive with a trailing command |
| `--self` |  | Use the base's own surface, the one its launchers see, instead of its consumers' |

## `ocx patch why` {#patch-why}

Show which companion contributes each patched env var to a base, and by which rule.

Resolves the base identifier directly and lists every env var the host's rule sets, or the older patch registry, overlay onto it. Each row names the rule that matched and the companion identifier that produced the var.

Traces the surface a consumer of the base sees, or the base's own with `--self`.

The JSON report also names the patch world that answered and the tier that decided it. For rule sets it lists each rule with its `status` (`matched`, `not_matched`, `excluded` or `cannot_evaluate`) and the `message`, and the bases that carry no version annotation.

A base with no applicable patch reports an empty result, not an error; a companion that applies but adds no var is named instead.

It never consults `ocx.toml`: the base is resolved against the configured `[patches]` registry. Output follows the root `--format` flag, a `Variable | Rule | Companion` table in plain form and an `items` array of `key`, `rule`, `companion` objects in JSON.

```text
ocx patch why [OPTIONS] <BASE-ID>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |
| `--self` |  | Use the base's own surface, the one its launchers see, instead of its consumers' |
