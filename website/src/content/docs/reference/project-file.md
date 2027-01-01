---
title: "Project file"
---
<!-- doc_type: reference -->

Keys of `ocx.toml`, from the published project schema. An unknown key is a parse error (exit 78), except in a `[trust]` table, where OCX ignores it and warns on stderr; `config.toml`-only keys such as `[shell]`, `[update]` and `toolchain_dir` are refused here.

A `[telemetry]` table is refused too, with exit 78 (`telemetry_section_in_project`). [Telemetry](../guides/telemetry.mdx) is configured in `config.toml`.

## `activate` {#project-config-activate}

Top-level `activate` mode: how a project's rendered toolchain reaches a shell —
per-prompt environment composition (`env`, the default), a `PATH` entry for
`<home>/toolchain/active/bin` (`bin`), or neither (`none`). Absent falls through to
`OCX_TOOLCHAIN_ACTIVATE`, then to `env`.

An unrecognized value is a parse error (exit 78). An edit never invalidates `ocx.lock`.

- Type: `string`
- Values:
  - `env`: Compose the toolchain environment on every prompt.
  - `bin`: Put `<home>/toolchain/active/bin` on `PATH` and compose nothing else, so a tool is resolved by its launcher at invocation time.
  - `none`: Neither.
- Default: `"env"`
- See: [Toolchain activation](../explanation/toolchain-activation.mdx)

## `env.<name>` {#project-config-env}

Environment variables for the default group; `[env]` in TOML.

A key is a POSIX name and must not start with `OCX_` or `__OCX_`; either is a parse error (exit 78).

Stands to `[group.<name>.env]` as `[tools]` does to
`[group.<name>.tools]`. It does not change which packages resolve, so an
edit never forces a re-lock.

- Type: `string or table`
- See: [Environments](../explanation/environments.mdx)

## `env.<name>.separator` {#project-env-separator}

For `list` only: the string this contribution is joined to the variable's existing value with. Omit it to inherit whatever separator another contributor to the same key declared, or a single space if none did.

It must be non-empty and free of `=`, newline and carriage return. A separator on a non-list entry, an unusable one, or a list value that starts or ends with it is a parse error (exit 78).

- Type: `string`
- See: [Environments](../explanation/environments.mdx)

## `env.<name>.type` {#project-env-type}

`constant` replaces the variable's value; `path` prepends to it; `list` appends to it; `default` sets the variable only when it is unset; an empty value counts as set.

- Type: `string`
- Values:
  - `path`: Prepended to any existing value of the variable.
  - `constant`: Replaces any existing value of the variable.
  - `list`: Appended to any existing value of the variable, joined by its separator.
  - `default`: Sets the variable only when it has no existing value.
- See: [Environments](../explanation/environments.mdx)

## `env.<name>.value` {#project-env-value}

The literal value. For `path`, a relative value resolves against the project root; an absolute one passes through.

A `path` value containing the platform path separator is a data error (exit 65): declare one directory per entry.

- Type: `string`
- See: [Environments](../explanation/environments.mdx)

## `group.<name>` {#project-config-groups}

Named additive groups; `[group.<name>]` in TOML. A name matches `^[A-Za-z0-9][A-Za-z0-9._-]*$` and is at most 64 bytes.

`default` and `all` are reserved, ignoring case: declaring `[group.default]` or `[group.all]` is a parse error.

Under `[group.<name>]` only `tools`, `env` and `lazy-mode` are accepted. Anything else,
including a binding written directly there, is a parse error (exit 78).

- Type: `table`
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.env.<name>` {#project-group-env}

Environment variables applied when this group is selected.

A key is a POSIX name and must not start with `OCX_` or `__OCX_`; either is a parse error (exit 78).

- Type: `string or table`
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.env.<name>.separator` {#project-group-env-separator}

For `list` only: the string this contribution is joined to the variable's existing value with. Omit it to inherit whatever separator another contributor to the same key declared, or a single space if none did.

It must be non-empty and free of `=`, newline and carriage return. A separator on a non-list entry, an unusable one, or a list value that starts or ends with it is a parse error (exit 78).

- Type: `string`
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.env.<name>.type` {#project-group-env-type}

`constant` replaces the variable's value; `path` prepends to it; `list` appends to it; `default` sets the variable only when it is unset; an empty value counts as set.

- Type: `string`
- Values:
  - `path`: Prepended to any existing value of the variable.
  - `constant`: Replaces any existing value of the variable.
  - `list`: Appended to any existing value of the variable, joined by its separator.
  - `default`: Sets the variable only when it has no existing value.
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.env.<name>.value` {#project-group-env-value}

The literal value. For `path`, a relative value resolves against the project root; an absolute one passes through.

A `path` value containing the platform path separator is a data error (exit 65): declare one directory per entry.

- Type: `string`
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.lazy-mode` {#project-group-lazy-mode}

Group-level `lazy-mode` override: outranks the top-level setting and is outranked by
`[package."<id>"]` and the CLI flag. Absent inherits from the top-level setting; it does not
mean `never`.

An edit never invalidates `ocx.lock`.

- Type: `string`
- Values:
  - `never`: Compose eagerly: content materializes before the tool reaches `PATH`.
  - `always`: Compose a shim: content materializes on the first invocation of one of the tool's declared names.
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.tools.<name>` {#project-group-tools}

Tool bindings for this group. A value is a fully-qualified package
reference or a `{ package, platforms }` table, validated exactly as
`[tools]` is, or `{ from = "default" }` to reuse the `[tools]` entry of the
same name together with its `platforms`.

A binding name matches `^[A-Za-z0-9][A-Za-z0-9._-]*$` and is at most 64 bytes.

- Type: `string or table`
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.tools.<name>.from` {#project-group-tools-from}

The table whose entry of the same name is reused; only `default`, the top-level `[tools]` table, is accepted.

- Type: `enum`
- Values: `default`
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.tools.<name>.package` {#project-group-tools-package}

An identifier in the format 'registry/repository[:tag][@digest]'.

- Type: `string`
- See: [Project groups](../explanation/project-groups.mdx)

## `group.<name>.tools.<name>.platforms` {#project-group-tools-platforms}

The tool is used on a platform one of these admits and skipped on every other one. Each value is `os[/arch][+feature]`, for example `linux` or `linux+libc.musl`.

The list does not make `ocx lock` require a build; `required-platforms` does that. Asking for a skipped tool by name exits 78.

- Type: `array`
- See: [Project groups](../explanation/project-groups.mdx)

## `lazy-mode` {#project-config-toolchain-lazy}

Top-level `lazy-mode`, the least specific setting: outranked by `[group.<g>]`,
`[package."<id>"]` and the CLI flag. Absent falls through to `OCX_LAZY_MODE`; it does not
mean `never`.

An edit never invalidates `ocx.lock`.

- Type: `string`
- Values:
  - `never`: Compose eagerly: content materializes before the tool reaches `PATH`.
  - `always`: Compose a shim: content materializes on the first invocation of one of the tool's declared names.
- See: [Deferred packages](../explanation/deferred-packages.mdx)

## `lazy-report` {#project-lazy-report}

Top-level `lazy-report`. Absent falls through to `OCX_LAZY_REPORT`, then to `silent`.

An edit never invalidates `ocx.lock`.

- Type: `string`
- Values:
  - `silent`: No progress channel is opened for a first-invocation materialization.
  - `progress`: Render progress for a first-invocation materialization, best-effort.
- See: [Deferred packages](../explanation/deferred-packages.mdx)

## `package.<name>` {#project-config-package}

Per-package resolve-time settings; `[package."<id>"]` in TOML, keyed by
the canonical author string `registry/repo[:tag]`.

Resolve-time policy, not a tool binding: a `no-patches` edit never
invalidates `ocx.lock`.

- Type: `table`
- See: [Patches](../explanation/patches.mdx)

## `package.<name>.lazy-mode` {#project-package-lazy-mode}

Package-level `lazy-mode` override, the most specific setting: only the CLI flag outranks
it. Absent inherits from the group and top-level settings; it does not mean `never`.

An edit never invalidates `ocx.lock`.

- Type: `string`
- Values:
  - `never`: Compose eagerly: content materializes before the tool reaches `PATH`.
  - `always`: Compose a shim: content materializes on the first invocation of one of the tool's declared names.
- See: [Patches](../explanation/patches.mdx)

## `package.<name>.lazy-report` {#project-package-lazy-report}

Package-level `lazy-report` override. Absent inherits from the top-level setting.

An edit never invalidates `ocx.lock`.

- Type: `string`
- Values:
  - `silent`: No progress channel is opened for a first-invocation materialization.
  - `progress`: Render progress for a first-invocation materialization, best-effort.
- See: [Patches](../explanation/patches.mdx)

## `package.<name>.no-patches` {#project-package-no-patches}

Decline the site-tier companion overlay for this base.

A system-required patch still applies (enforcement beats opt-out).

- Type: `boolean`
- Default: `false`
- See: [Patches](../explanation/patches.mdx)

## `pinned` {#project-config-pinned}

Top-level `pinned`: whether composed paths follow the rendered `links/<group>/<entry>`
links (`false`, the default) or pin to digest roots (`true`). Absent falls through to
`OCX_TOOLCHAIN_PINNED`.

An edit never invalidates `ocx.lock`.

- Type: `boolean`
- Default: `false`
- See: [Toolchain activation](../explanation/toolchain-activation.mdx)

## `required-platforms` {#project-required-platforms}

Platforms `ocx.lock` must cover, each as `os/arch[/variant][+feature]`, for example `linux/amd64+libc.glibc`. A changed lock that misses a build for one of them is refused; this key never skips a tool.

Leave it out to check nothing; an empty list is a parse error.

- Type: `array`

## `tools.<name>` {#project-tools}

Tools in the reserved `default` group (the top-level `[tools]` table in `ocx.toml`). A value is a fully-qualified package reference, or `{ package, platforms }` to skip the tool on every platform no entry of `platforms` admits.

The list does not make `ocx lock` require a build.

A binding name matches `^[A-Za-z0-9][A-Za-z0-9._-]*$` and is at most 64 bytes.

- Type: `string or table`
- See: [ocx.toml in depth](../guides/project-toolchain.mdx)

## `tools.<name>.package` {#project-tools-package}

An identifier in the format 'registry/repository[:tag][@digest]'.

- Type: `string`
- See: [ocx.toml in depth](../guides/project-toolchain.mdx)

## `tools.<name>.platforms` {#project-tools-platforms}

The tool is used on a platform one of these admits and skipped on every other one. Each value is `os[/arch][+feature]`, for example `linux` or `linux+libc.musl`.

The list does not make `ocx lock` require a build; `required-platforms` does that. Asking for a skipped tool by name exits 78.

- Type: `array`
- See: [ocx.toml in depth](../guides/project-toolchain.mdx)

## `trust` {#project-trust}

Identity-pinned verification policies; `[[trust.policy]]` in TOML.

Consumed by `ocx package verify`. A project policy applies only to targets that no `config.toml` policy matches; it never pools with them.

Resolve-time policy, not a tool binding: a policy edit never invalidates `ocx.lock`.

- Type: `table`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy` {#project-trust-policy}

The declared policies. Empty when `[trust]` is present but lists none.

- Type: `array`
- Default: `[]`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.builder` {#project-trust-policy-builder}

Expected SLSA provenance builder identity, matched against the
provenance predicate during attestation verify.

Ignored in signature mode, without an error.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.scope` {#project-trust-policy-scope}

Which packages this policy applies to: one prefix pattern, or an include/exclude set of them.

A pattern matches on `/`-separated path-segment boundaries, and an absent scope is a catch-all.

```toml
scope = "ghcr.io/acme/*"
scope = { include = ["ghcr.io/acme/*"], exclude = ["ghcr.io/acme/experimental/*"] }
```

- Type: `string or table`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.scope.exclude` {#project-trust-policy-scope-exclude}

Patterns carved back out. Beats `include` wherever both match.

- Type: `array`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.scope.include` {#project-trust-policy-scope-include}

Patterns the policy covers. Empty is a catch-all.

- Type: `array`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers` {#project-trust-policy-signers}

The signers this policy accepts: an **ANY-of** set, each entry tagged
`kind = "keyless"` or `kind = "key"`.

```toml
signers = [
  { kind = "keyless", identity = "release@acme.example", oidc_issuer = "https://accounts.google.com" },
  { kind = "key",     key = "etc/acme-release.pub" },
]
```

**Every added entry widens what verifies**, and an empty set is a configuration error, not a
catch-all.

- Type: `array`
- Default: `[]`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.claims.<name>` {#project-trust-policy-signers-claims}

Fulcio certificate claims that must all match, keyed by claim name or raw OID.

Every listed claim must match, and values compare as exact strings. A key is a known claim name
(`build_signer_uri`, `source_repository_identifier`, `source_repository_owner_identifier`,
`build_trigger`, `build_signer_digest`) or a raw OID under `1.3.6.1.4.1.57264.1.`; an unknown
name matches nobody.

Alone or beside `identity` / `identity_regexp`.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.identity` {#project-trust-policy-signers-identity}

Exact expected certificate SAN (byte-equal).

Mutually exclusive with `identity_regexp`.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.identity_regexp` {#project-trust-policy-signers-identity-regexp}

Regex the certificate SAN must match in full (anchored `\A…\z`).

Mutually exclusive with `identity`.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.key` {#project-trust-policy-signers-key}

A key reference (`[scheme://]<rest>`), the same spelling `--key` takes on the command line.

Mutually exclusive with `key_pem`, and refused in a managed-config payload.

A file path follows the config path rule: a leading `~` is the home directory (`~user` and a host with no
home directory exit 78), a relative path resolves beside the file that declares it (`config.toml` or
`ocx.toml`), and an absolute one is used as written.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.key_pem` {#project-trust-policy-signers-key-pem}

Verbatim SPKI PEM.

Mutually exclusive with `key`.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.kind` {#project-trust-policy-signers-kind}

Names the variant of this object.

- Type: `string`
- Values:
  - `keyless`: `{ kind = "keyless", identity | identity_regexp, oidc_issuer }`.
  - `key`: `{ kind = "key", key | key_pem }`.
  - `unknown`: A `kind` this build does not know — an entry written by a newer OCX.
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.oidc_issuer` {#project-trust-policy-signers-oidc-issuer}

Exact expected OIDC issuer URL (byte-equal).

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.sigstore` {#project-trust-policy-signers-sigstore}

The Sigstore instance this signer trusts, named by the authority of its Fulcio (`host[:port]`).

Absent means the public instance, `fulcio.sigstore.dev`. The matching `[sigstore."<authority>"]` table
supplies the trust root.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `use-version` {#project-use-version}

The OCX version of this project: a tag, a digest, or a tag pinned to a digest. `ocx.lock`
records it in `[self]`.

Write it above the first table. It may not stand in `$OCX_HOME/ocx.toml`, and `none` is no version; either is exit 78.

Editing it never re-resolves a tool.

- Type: `string`
