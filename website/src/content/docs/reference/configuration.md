---
title: "Configuration"
---
<!-- doc_type: reference -->

Keys of `config.toml`, from the published config schema. Tiers, precedence and the kill switch are in [Configuration](../explanation/configuration.mdx).

## Config file locations {#config-file-locations}

OCX reads each file that exists, lowest precedence first. A file over 64 KiB is refused with exit 78.

| Tier | Path |
| --- | --- |
| System | `/etc/ocx/config.toml`, on Windows `%ProgramFiles%\ocx\config.toml` |
| User on Linux | `$XDG_CONFIG_HOME/ocx/config.toml`, else `~/.config/ocx/config.toml` |
| User on macOS | `~/Library/Application Support/ocx/config.toml` |
| User on Windows | `%APPDATA%\ocx\config.toml` |
| OCX home | `$OCX_HOME/config.toml`, default `~/.ocx/config.toml` |
| Explicit | [`OCX_CONFIG`](./environment.md#ocx-config) and [`--config`](./command-line/index.md#arg-config) |

## `blobs` {#keys-blobs}

Blob directories (`[blobs]`).

Read from `config.toml` tiers only: a project's `ocx.toml` refuses it and the loader strips
it from a project tier. Not lockable, so `OCX_NO_CONFIG` drops it.

Absent → no blob directories.

- Type: `table`

## `blobs.dirs` {#keys-blobs-dirs}

Directories searched, read-only, for blobs before a registry is contacted.

A leading `~` expands to the home directory, and a relative path resolves against the directory of the `config.toml` that declares it; a `[managed]` payload expands `~` too but refuses a relative path, which has no declaring file. A later tier replaces this list whole.

More than 32 entries are refused (exit 78). Overridden by the `OCX_BLOB_DIR` environment variable and the `--blob-dir` flag.

- Type: `array`

## `cache` {#keys-cache}

The blob cache (`[cache]`).

Read from `config.toml` tiers only: a project's `ocx.toml` refuses it and the loader strips
it from a project tier. Not lockable, so `OCX_NO_CONFIG` drops it.

Absent → no blob cache.

- Type: `table`

## `cache.dir` {#keys-cache-dir}

Directory where blobs fetched from a registry are kept for later runs. Absent → no blob cache.

A leading `~` expands to the home directory, and a relative path resolves against the directory of the `config.toml` that declares it. A `[managed]` payload expands `~` too but refuses a relative value, which has no declaring file.

Overridden by the `OCX_CACHE_DIR` environment variable and the `--cache-dir` flag.

- Type: `string`

## `cache.max_age` {#keys-cache-max-age}

Longest time since the last use before an entry may be pruned. Must be more than zero.

Absent → no limit.

- Type: `string or integer`
- Format: [duration](./value-formats.md#duration)

## `cache.max_size` {#keys-cache-max-size}

Most bytes the cache may take before a prune removes entries. Must be more than zero.

Absent → no limit.

- Type: `string or integer`
- Format: [size](./value-formats.md#size)

## `cache.prune_interval` {#keys-cache-prune-interval}

How often an install prunes the cache; it prunes only when `max_age` or `max_size` is set. Defaults to `1 day`.

- Type: `string or integer`
- Format: [prune-interval](./value-formats.md#prune-interval)

## `cache.read_only` {#keys-cache-read-only}

Use the cache without writing to it: no new blobs, no removals, no change of file times. Defaults to `false`.

- Type: `boolean`

## `extra_ca_certs` {#keys-extra_ca_certs}

Path to a PEM file of extra CA certificate(s), trusted for OCI registry, index and forge
traffic in addition to the platform trust store.

A leading `~` expands to the home directory, and a relative path resolves against the directory of the
`config.toml` that declares it.

Overridden by the `OCX_EXTRA_CA_CERTS` environment variable, which outranks every
`config.toml` tier unless the pair is declared in the system tier.

- Type: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `extra_ca_certs_pem` {#keys-extra-ca-certs-pem}

The extra CA certificate bundle inlined verbatim (PEM text).

This is the form a fleet receives; `ocx config push` inlines a path-form `extra_ca_certs` here.

- Type: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `facts.<name>` {#keys-facts}

Host facts for `fact:<name>` rule matchers (`[facts]`).

Folded per key: config layers in load order, then the host-local tiers win; a system-tier fact is locked.

- Type: `string`

## `managed` {#keys-managed}

Corporate managed-configuration tier (`[managed]`).

Points at an operator-controlled OCI artifact that supplies a plain
`config.toml` payload, such as mirrors, a patches pointer and a default
registry. The payload is synced into local state and merged above the
user config every invocation.

Absent → no managed tier configured (opt-in, seeded by
`ocx self setup --managed-config`).

- Type: `table`
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `managed.interval` {#keys-managed-interval}

Background refresh throttle interval, text such as `"12h"`, `"7 days"` or `"1d 12h"`
(a number alone is seconds).
Defaults to `"1d"`.

- Type: `string`
- Format: [duration](./value-formats.md#duration)
- Default: `"1d"`
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `managed.refresh` {#keys-managed-refresh}

Background refresh posture. Defaults to `notify`.

`apply` swaps in a drifted snapshot, `notify` advises `ocx config update`, `manual`
refreshes only on `ocx config update`. CI never runs the background check.

An unknown value is ignored with a warning, so the default applies.

- Type: `string`
- Values:
  - `apply`: A change is applied without asking, by the background check only, which runs only on an interactive terminal, outside CI, and online.
  - `notify`: A change prints a stderr notice naming the command that applies it; the check probes the registry but applies nothing.
  - `manual`: The background check is skipped entirely; only an explicit command refreshes.
- Default: `"notify"`
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `managed.required` {#keys-managed-required}

Fail posture when the snapshot is required but absent.

- `true` (default) — fail closed: a config error (exit 78) until `ocx config update`
  (or `self setup --managed-config`) syncs one.
- `false` — the tier contributes nothing until synced; a throttle-gated
  stderr hint only.

- Type: `boolean`
- Default: `true`
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `managed.source` {#keys-managed-source}

OCI reference for the managed-config artifact, e.g.
`"internal.company.com/ocx-config:user"`.

Absent → no managed tier configured. The `OCX_MANAGED_CONFIG` environment variable
overrides it for one invocation.

- Type: `string`
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `mirrors.<name>` {#keys-mirrors}

Per-traffic-host mirrors (`[mirrors."<host>"]`).

Maps a canonical upstream traffic host (e.g. `"ghcr.io"`, `"index.ocx.sh"`) to replacement
endpoint(s), so read traffic goes to a corporate mirror instead of a blocked origin. A bare
string rewrites both traffic roles for that host; a `{registry?, index?}` table splits per
role — `registry` rewrites OCI distribution traffic only, `index` index-tree traffic only.

Replace semantics: no origin fallback. The canonical identifier and content-addressed digest
stay unchanged, so an `ocx.lock` produced behind the mirror remains valid with direct egress
and vice versa.

- Type: `table`
- Overridden by: [`OCX_MIRRORS`](./environment.md#ocx-mirrors) (per host and role; a role it omits still comes from `[mirrors]`)
- See: [Use a corporate mirror](../guides/corporate-mirror.mdx)

## `mirrors.<name>.index` {#keys-mirrors-index}

Endpoint for index-tree traffic (`/config.json`, `/c`, `/p`) to this
host, if an index role was declared for it.

- Type: `string`
- See: [Use a corporate mirror](../guides/corporate-mirror.mdx)

## `mirrors.<name>.registry` {#keys-mirrors-registry}

Endpoint for OCI distribution traffic (`/v2`) to this host, if a
registry role was declared for it (a bare string, `{registry: ...}`,
or `{registry: ..., index: ...}`).

- Type: `string`
- See: [Use a corporate mirror](../guides/corporate-mirror.mdx)

## `packages` {#keys-packages}

How packages are installed (`[packages]`).

Read from `config.toml` tiers only: a project's `ocx.toml` refuses it and the loader strips
it from a project tier. Not lockable, so `OCX_NO_CONFIG` drops it.

Absent → every installed package is read-only.

- Type: `table`

## `packages.read_only` {#keys-packages-read-only}

Whether an installed package loses its write permission. Absent → `true`.

A higher tier's value replaces a lower tier's.

- Type: `boolean`

## `packages.writable` {#keys-packages-writable}

Package names that are installed as a private, writable copy: no tag, no digest, no pattern.

A name without a registry takes the default registry. The lists of all tiers add up.

- Type: `array`

## `patches` {#keys-patches}

Site-tier patch configuration (`[patches]`).

Points at an operator-controlled patch registry that provides companion
packages, such as CA bundles, proxy env vars and license-server endpoints.
They are layered onto unmodified upstream packages at compose time.

Absent → no patch tier configured (opt-in, not required).

- Type: `table`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `patches.path` {#keys-patches-path}

Path-template for per-package patch repositories. Default: `"{registry}/{repository}"`.

Placeholders: `{registry}` — the base identifier's registry host, slugified (characters
outside `[a-zA-Z0-9._-]` become `_`); `{repository}` — the base identifier's repository path.

- Type: `string`
- Default: `"{registry}/{repository}"`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `patches.registry` {#keys-patches-registry}

OCI registry hosting patch descriptors, e.g.
`"internal.company.com/ocx-patches"`.

Absent → no patch tier configured.

- Type: `string`
- Overridden by: [`OCX_PATCHES`](./environment.md#ocx-patches)
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `patches.required` {#keys-patches-required}

Fail posture when a matched companion is unavailable.

- `true` (default) — fail closed: abort launch if a required companion
  cannot be resolved.
- `false` — fail open: skip with a warning (suitable for non-security
  companions like a license-server URL or metrics endpoint).

- Type: `boolean`
- Default: `true`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `patches.sources` {#keys-patches-sources}

Rule set sources (version 2 world), in order, at most 64 after the fold.

Append across layers and tiers, one entry per repository: a nearer reference for a repository
already listed replaces it at the earlier position. A repository the system tier names is locked.

- Type: `array`
- Default: `[]`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `records` {#keys-records}

Execution-record sink (`[records]`).

Designates where OCX writes one JSON resolution record per tool launch —
the resolved package closure with digests, plus the resolved executable.
Declared in the system tier it clamps: no lower tier can redirect or
disable it.

Absent → no records written (opt-in).

- Type: `table`
- See: [Execution records](../explanation/execution-records.mdx)

## `records.dir` {#keys-records-dir}

Directory records are written to. Absent → recording is off.

A leading `~` expands to the home directory, and a relative path resolves against the directory of the
`config.toml` that declares it.
A `[managed]` payload expands `~` too but refuses a relative value, which has no declaring file.

Overridden by the `--records-dir` flag and the `OCX_RECORDS_DIR` environment variable.

- Type: `string`
- See: [Execution records](../explanation/execution-records.mdx)

## `records.name` {#keys-records-name}

Name template for each record file, e.g. `{time}-{host}-{pid}-{rand}.json`.

Must contain a component that varies per record, or two frames sharing a sink resolve to one path. Defaults to `{time}-{pid}-{rand}.json`.

Overridden by the `--records-name` flag and the `OCX_RECORDS_NAME` environment variable.

- Type: `string`
- Default: `"{time}-{pid}-{rand}.json"`
- See: [Execution records](../explanation/execution-records.mdx)

## `records.required` {#keys-records-required}

Fail posture when a record cannot be written.

`true` aborts the launch; `false` warns and proceeds. **Config-file only at every tier** —
never settable from the environment or a flag.

Defaults `false` unlocked, `true` when SYSTEM-locked.

- Type: `boolean`
- See: [Execution records](../explanation/execution-records.mdx)

## `registries.<name>` {#keys-registries}

Named per-registry configuration tables (`[registries.<name>]`).

Every key is an identifier prefix, always — `[registry] default`
never dereferences through this table. The key is the package name's
domain, not the host serving the bytes: an entry keyed on the host
matches no package, so its `trusted_hosts` never applies.

- Type: `table`

## `registries.<name>.index` {#keys-registries-index}

Base URL of the `index.ocx.sh`-protocol index this namespace resolves through, e.g.
`"https://index.ocx.sh"`, or `file:///absolute/path` for a local index read with no server.

**Field presence is the kind marker.** An entry that carries `index` resolves via the
ocx-index protocol; one without it, or no entry at all, resolves as plain OCI, with no
fallback. A `file://` base is checked at startup: a relative path or a remote authority is refused.

`index = ""` resolves the namespace as plain OCI. A `[mirrors]` registry entry for the
namespace in a config file you control suppresses the compiled-in index; the managed tier
and `OCX_MIRRORS` cannot.

- Type: `string`
- See: [Public index](../explanation/public-index.mdx), [Serve an index](../guides/serve-an-index.mdx)

## `registries.<name>.index_expiry` {#keys-registries-index-expiry}

Whether an expired index catalog is refused: `check` or `ignore`. Defaults to `check`.

- Type: `string`
- Values:
  - `check`: Refuse a catalog past its `expires`.
  - `ignore`: Accept a catalog past its `expires`.

## `registries.<name>.index_publishers` {#keys-registries-index-publishers}

The signers allowed to sign this registry's index, in the shape of an index `publishers` array.

Replaces the built-in list for the registry. Entries are kept raw here and compiled where the index is
checked, so a malformed entry fails at that point.

- Type: `array`

## `registries.<name>.index_signature` {#keys-registries-index-signature}

Whether this registry's index must carry a valid signature: `off`, `warn` or `enforce`.

Defaults to `warn` for `ocx.sh`, which has a built-in signer list, and for any registry that sets
`index_publishers`; every other registry defaults to `off`. `enforce` needs a signer list.

`enforce` cannot hold for a namespace a local registry-role `[mirrors."<namespace>"]` entry pulls
off its index: that combination is refused with exit 78. The table key must be spelled as clients
spell the registry (lowercase, port as typed), or the entry is never applied.

- Type: `string`
- Values:
  - `off`: Do not check the index signature.
  - `warn`: Check it and log one warning per source on any failure, then continue.
  - `enforce`: Check it and refuse on any failure.

## `registries.<name>.insecure` {#keys-registries-insecure}

Contact this registry over plain HTTP instead of HTTPS.

Unioned with `OCX_INSECURE_REGISTRIES`, except that a system-tier entry stating
`insecure = false` locks that host shut against the env list too.

- Type: `boolean`
- Default: `false`
- See: [Use a corporate mirror](../guides/corporate-mirror.mdx)

## `registries.<name>.signatures` {#keys-registries-signatures}

Whether packages of this registry must carry publisher identities declared in the index.

One of `if_declared` (verify when the package declares publishers), `required` (refuse a package without them) or `off` (skip the check). Defaults to `if_declared`.

An unknown value is treated as `required`, with one warning per run.

OCX checks a package when it unpacks it: by tag, by digest, from a lock or as a dependency. A package that is already unpacked is not checked again.

OCX uses the saved list, and reads the package's index entry before a download when the home has none. If the index is unreachable, content from a blob directory or a cache installs with a warning, and `required` refuses it (exit 81, `publishers_required`).

- Type: `string`
- Values:
  - `if_declared`: Verify against the index-declared publishers when the package declares any (the default).
  - `required`: Refuse a package whose index declares no publishers.
  - `off`: Skip the publisher check.

## `registries.<name>.trusted_hosts` {#keys-registries-trusted-hosts}

SSRF escape hatch for this namespace's physical registry hosts. Each
entry is an exact hostname or a CIDR block whose resolved addresses skip
the default-on private/loopback/link-local/metadata refusal.

A hostname entry also lets `ocx package prune --forge github` delete through the GitHub
Enterprise packages API of a `containers.<host>` registry that this namespace's index names.
Only an exact hostname vouches for that; a CIDR block does not.

- Type: `array`
- See: [Use a corporate mirror](../guides/corporate-mirror.mdx)

## `registry` {#keys-registry}

Global registry-subsystem settings (`[registry]` section).

- Type: `table`
- See: [Configure OCX defaults](../guides/configure-ocx.mdx)

## `registry.default` {#keys-registry-default}

Default registry for bare identifiers (e.g. `nodejs/node:24` expands to
`<default>/nodejs/node:24`).

Overridden by the `OCX_DEFAULT_REGISTRY` environment variable. Always a
literal prefix (e.g. `"ghcr.io"`, `"ocx.sh"`) — never resolved through
the `[registries.<name>]` table.

- Type: `string`
- Default: `"ocx.sh"`
- See: [Configure OCX defaults](../guides/configure-ocx.mdx)

## `shell` {#keys-shell}

Shell-integration settings (`[shell]`) — the per-prompt hook and
completions toggles, plus the activation consent whitelist.

**Never read from a project's `ocx.toml`**, only from `config.toml`
tiers: consent read from a repository's own file would let a clone
consent to itself. Consumed by `ocx self activate`, `ocx self setup`
and `ocx shell state`.

- Type: `table`
- See: [Shell integration](../explanation/shell-integration.mdx)

## `shell.completions` {#keys-shell-completions}

Whether shell completions load, with the same precedence as `hook`:
`--completion` / `--no-completion` and a truthy `OCX_NO_COMPLETION` win.

- Type: `boolean`
- Default: unset (follows session interactivity)
- See: [Shell integration](../explanation/shell-integration.mdx)

## `shell.consent` {#keys-shell-consent}

The activation consent whitelist (`[shell.consent]`).

- Type: `table`
- See: [Consent grammar](../explanation/shell-consent.mdx)

## `shell.consent.namespaces` {#keys-shell-consent-namespaces}

Source namespaces that activate a project whose whole lock is inside them.

One pattern, or one `{include, exclude}` table where `exclude` beats `include`, so
"everything under `ocx.sh/acme/*` except the one compromised namespace" is spellable.

- Type: `string or table`
- Joined by: [`OCX_CONSENT_NAMESPACES`](./environment.md#ocx-consent-namespaces) (the two are unioned across tiers)
- See: [Consent grammar](../explanation/shell-consent.mdx)

## `shell.consent.namespaces.exclude` {#keys-shell-consent-namespaces-exclude}

Patterns carved back out. Beats `include` wherever both match.

- Type: `array`
- See: [Consent grammar](../explanation/shell-consent.mdx)

## `shell.consent.namespaces.include` {#keys-shell-consent-namespaces-include}

Patterns the policy covers. Required in the table form; an empty list drops the `[shell.consent]` table with a warning.

- Type: `array`
- See: [Consent grammar](../explanation/shell-consent.mdx)

## `shell.consent.paths` {#keys-shell-consent-paths}

Directories that activate unconditionally, modelled on git's `safe.directory`.

An entry is one exact directory, or with a trailing `/*` that directory and everything
beneath it, matched component-wise. A bare `*` grants nothing.

Entries are compared **literally**, after separator and trailing-slash normalization,
against the canonical project directory; an entry naming a symlinked checkout never matches.
A **leading** `~` expands textually against the home directory.

A `paths` grant is drift-blind and writes no stamp, so revoking it is immediate.

- Type: `array`
- Default: `[]`
- Joined by: [`OCX_CONSENT_PATHS`](./environment.md#ocx-consent-paths) (the two are unioned across tiers)
- See: [Consent grammar](../explanation/shell-consent.mdx)

## `shell.hook` {#keys-shell-hook}

Whether the per-prompt shell hook runs.

`--hook` / `--no-hook` and a truthy `OCX_NO_HOOK` take precedence; absent means it
follows session interactivity. A higher tier's value wins in either direction, the managed
tier over a user's own file included.

- Type: `boolean`
- Default: unset (follows session interactivity)
- See: [Shell integration](../explanation/shell-integration.mdx)

## `shell.modify_path` {#keys-shell-modify-path}

Whether `ocx self setup` may write PATH surfaces — shell profiles and
the session-PATH stores alike. Absent means true.

- Type: `boolean`
- Default: `true`
- Overridden by: [`OCX_NO_MODIFY_PATH`](./environment.md#ocx-no-modify-path) (outranks this key; `--no-modify-path` outranks both and writes `false`)
- See: [Shell integration](../explanation/shell-integration.mdx)

## `shell.profiles` {#keys-shell-profiles}

Which shell profile files receive the managed OCX block.

Absent means auto-detect fresh on every run; an empty list means write no profile blocks at all. A leading `~` in an entry expands to the home directory, and a relative entry resolves against the directory of the `config.toml` that declares it.

A `[managed]` payload expands `~` too but refuses a relative entry, which has no declaring file.

- Type: `array`
- Default: unset (detected on every run)
- See: [Shell integration](../explanation/shell-integration.mdx)

## `sigstore.<name>` {#keys-sigstore}

Sigstore instances (`[sigstore."<authority>"]`): the trust material and endpoints of each Fulcio and Rekor
stack a keyless signer can name.

Read from `config.toml` tiers only: a repository that could name its own Fulcio CA would verify its own
signatures. Tables merge per table and per field, last tier wins; a table under `fulcio.sigstore.dev`
overrides the built-in public instance field by field.

- Type: `table`
- See: [Self-hosted Sigstore](../guides/self-hosted-sigstore.mdx)

## `sigstore.<name>.fulcio_url` {#keys-sigstore-fulcio-url}

Fulcio base URL. Its authority must equal the table key; absent, it defaults to `https://<key>`.

- Type: `string`
- See: [Self-hosted Sigstore](../guides/self-hosted-sigstore.mdx)

## `sigstore.<name>.rekor_upload` {#keys-sigstore-rekor-upload}

Whether a key-mode signature is uploaded to the transparency log when neither `--rekor-upload` nor
`--no-rekor-upload` is given. Keyless signing always uploads and ignores this field.

- Type: `boolean`
- See: [Self-hosted Sigstore](../guides/self-hosted-sigstore.mdx)

## `sigstore.<name>.rekor_url` {#keys-sigstore-rekor-url}

Rekor base URL, needed only to sign with a Rekor upload.

- Type: `string`
- See: [Self-hosted Sigstore](../guides/self-hosted-sigstore.mdx)

## `sigstore.<name>.trusted_root` {#keys-sigstore-trusted-root}

Path to a Sigstore trusted-root JSON, or a directory holding `trusted_root.json`.

A leading `~` expands to the home directory, and a relative path resolves against the directory of the
`config.toml` that declares it.
Mutually exclusive with `trusted_root_json`.

- Type: `string`
- See: [Self-hosted Sigstore](../guides/self-hosted-sigstore.mdx)

## `sigstore.<name>.trusted_root_json` {#keys-sigstore-trusted-root-json}

The trusted-root document inlined verbatim; the form a fleet receives from `ocx config push`.
Mutually exclusive with `trusted_root`.

- Type: `string`
- See: [Self-hosted Sigstore](../guides/self-hosted-sigstore.mdx)

## `telemetry` {#keys-telemetry}

OpenTelemetry export settings (`[telemetry]`).

In the system tier the section is locked: no lower config tier can change it. The
environment opt-outs still turn export off, and a locked section without `endpoint` leaves
the destination to `OTEL_EXPORTER_OTLP_*`; lock `endpoint` too.

Absent → no telemetry is exported (opt-in).

- Type: `table`

## `telemetry.enabled` {#keys-telemetry-enabled}

Turns export on (`true`) or off (`false`). Absent → export stays off.

`OCX_TELEMETRY=log`, which prints the payload on stderr instead of sending it, is an environment value only and cannot be set here.

- Type: `boolean`

## `telemetry.endpoint` {#keys-telemetry-endpoint}

Base URL of the OTLP/HTTP collector, an absolute `http` or `https` URL with a host and no
user information. `/v1/logs` is appended to its path.

- Type: `string`

## `telemetry.headers.<name>` {#keys-telemetry-headers}

HTTP headers sent with every export, typically an authorization token.

Names must be HTTP tokens other than `host`, `content-length`, `content-type`, `content-encoding`, `user-agent`, `transfer-encoding`, `connection`, `keep-alive`, `proxy-connection`, `te`, `trailer` and `upgrade`; one refused name makes the whole section unusable. Values must not contain CR, LF or NUL.

Values are secrets. A layer that sets `endpoint` discards the headers inherited from earlier layers.

- Type: `string`

## `telemetry.protocol` {#keys-telemetry-protocol}

Wire protocol. Only `http/protobuf` is supported, which is also the default; any other value turns export off for the run with one warning.

Applies only when `endpoint` names the destination.

- Type: `string`

## `telemetry.resource_attributes.<name>` {#keys-telemetry-resource-attributes}

Extra resource attributes added to every export, keyed by a non-empty attribute name. The
typical use is a CI job id, such as a GitHub check-run id, that the provider variables
do not carry.

- Type: `string`

## `telemetry.service_name` {#keys-telemetry-service-name}

Replaces the `service.name` resource attribute. Must not be empty.

- Type: `string`

## `telemetry.timeout` {#keys-telemetry-timeout}

Export deadline in milliseconds, `1` to `10000`. Defaults to `500`.

Applies only when `endpoint` names the destination; an `OTEL_EXPORTER_OTLP_*` destination ignores it.

- Type: `integer`

## `toolchain_dir` {#keys-toolchain_dir}

Root directory holding every project's toolchain tree, each at `<root>/<project-key>/toolchain/`.

The global toolchain tree ignores this key, and the directory need not exist yet. A leading `~` expands to
the home directory, and a relative value resolves against the directory of the `config.toml` that declares
it; the `OCX_TOOLCHAIN_DIR` environment variable has no declaring file, so it expands a leading `~` and
refuses a relative value.

- Type: `string`
- Default: unset (each project renders at `<project>/.ocx/toolchain`)
- Environment fallback: [`OCX_TOOLCHAIN_DIR`](./environment.md#ocx-toolchain_dir) (read only when no config file sets the key)
- See: [ocx.toml in depth](../guides/project-toolchain.mdx)

## `trust` {#keys-trust}

Identity-pinned verification policies (`[[trust.policy]]`).

Unlike every other section, trust policies **array-append** across the `config.toml` tiers
rather than replace — the operator trust set is the union of system, user and `$OCX_HOME`.
At verify time this operator set takes precedence over the project `ocx.toml`.

Consumed by `ocx package verify`.

- Type: `table`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy` {#keys-trust-policy}

The declared policies. Empty when `[trust]` is present but lists none.

- Type: `array`
- Default: `[]`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.builder` {#keys-trust-policy-builder}

Expected SLSA provenance builder identity, matched against the
provenance predicate during attestation verify.

Ignored in signature mode, without an error.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.scope` {#keys-trust-policy-scope}

Which packages this policy applies to: one prefix pattern, or an include/exclude set of them.

A pattern matches on `/`-separated path-segment boundaries, and an absent scope is a catch-all.

```toml
scope = "ghcr.io/acme/*"
scope = { include = ["ghcr.io/acme/*"], exclude = ["ghcr.io/acme/experimental/*"] }
```

- Type: `string or table`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.scope.exclude` {#keys-trust-policy-scope-exclude}

Patterns carved back out. Beats `include` wherever both match.

- Type: `array`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.scope.include` {#keys-trust-policy-scope-include}

Patterns the policy covers. Empty is a catch-all.

- Type: `array`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers` {#keys-trust-policy-signers}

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

## `trust.policy.signers.claims.<name>` {#keys-trust-policy-signers-claims}

Fulcio certificate claims that must all match, keyed by claim name or raw OID.

Every listed claim must match, and values compare as exact strings. A key is a known claim name
(`build_signer_uri`, `source_repository_identifier`, `source_repository_owner_identifier`,
`build_trigger`, `build_signer_digest`) or a raw OID under `1.3.6.1.4.1.57264.1.`; an unknown
name matches nobody.

Alone or beside `identity` / `identity_regexp`.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.identity` {#keys-trust-policy-signers-identity}

Exact expected certificate SAN (byte-equal).

Mutually exclusive with `identity_regexp`.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.identity_regexp` {#keys-trust-policy-signers-identity-regexp}

Regex the certificate SAN must match in full (anchored `\A…\z`).

Mutually exclusive with `identity`.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.key` {#keys-trust-policy-signers-key}

A key reference (`[scheme://]<rest>`), the same spelling `--key` takes on the command line.

Mutually exclusive with `key_pem`, and refused in a managed-config payload.

A file path follows the config path rule: a leading `~` is the home directory (`~user` and a host with no
home directory exit 78), a relative path resolves beside the file that declares it (`config.toml` or
`ocx.toml`), and an absolute one is used as written.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.key_pem` {#keys-trust-policy-signers-key-pem}

Verbatim SPKI PEM.

Mutually exclusive with `key`.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.kind` {#keys-trust-policy-signers-kind}

Names the variant of this object.

- Type: `string`
- Values:
  - `keyless`: `{ kind = "keyless", identity | identity_regexp, oidc_issuer }`.
  - `key`: `{ kind = "key", key | key_pem }`.
  - `unknown`: A `kind` this build does not know — an entry written by a newer OCX.
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.oidc_issuer` {#keys-trust-policy-signers-oidc-issuer}

Exact expected OIDC issuer URL (byte-equal).

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `trust.policy.signers.sigstore` {#keys-trust-policy-signers-sigstore}

The Sigstore instance this signer trusts, named by the authority of its Fulcio (`host[:port]`).

Absent means the public instance, `fulcio.sigstore.dev`. The matching `[sigstore."<authority>"]` table
supplies the trust root.

- Type: `string`
- See: [Trust signers with a policy](../guides/pin-signer-identity.mdx)

## `update` {#keys-update}

Background update checks (`[update]`): the posture for OCX itself and for the toolchain,
plus the interval between checks.

A personal setting, read from `config.toml` only: a managed payload's `[update]` is
ignored and an `ocx.toml` refuses it. An unknown value never fails a command.

- Type: `table`
- See: [Update or uninstall OCX](../guides/update-ocx.mdx)

## `update.interval` {#keys-update-interval}

Minimum time between two checks: seconds, or text such as `"12h"`, `"7 days"` or `"1d 12h"`; `"0"` checks on every command. Defaults to `"1d"`.

Overridden by the `OCX_UPDATE_CHECK_INTERVAL` environment variable.

- Type: `string or integer`
- Format: [duration](./value-formats.md#duration)
- Default: `"1d"`
- See: [Update or uninstall OCX](../guides/update-ocx.mdx)

## `update.self` {#keys-update-self}

What OCX does when a newer OCX is published: `apply` installs it after the command
finishes, `notify` (default) prints a notice, `manual` never checks.
Overridden by the `OCX_SELF_UPDATE` environment variable.

- Type: `string`
- Values:
  - `apply`: A change is applied without asking, by the background check only, which runs only on an interactive terminal, outside CI, and online.
  - `notify`: A change prints a stderr notice naming the command that applies it; the check probes the registry but applies nothing.
  - `manual`: The background check is skipped entirely; only an explicit command refreshes.
- Default: `"notify"`
- See: [Update or uninstall OCX](../guides/update-ocx.mdx)

## `update.toolchain` {#keys-update-toolchain}

What OCX does when a locked tool's tag has moved: `notify` (default) prints a notice, `manual` never checks. `apply` is treated as `notify`: only `ocx update` moves a pin.

Overridden by the `OCX_TOOLCHAIN_UPDATE` environment variable.

- Type: `string`
- Values:
  - `apply`: Read as `notify`: only `ocx update` moves a pin.
  - `notify`: A change prints a stderr notice naming the command that applies it; the check probes the registry but applies nothing.
  - `manual`: The background check is skipped entirely; only an explicit command refreshes.
- Default: `"notify"`
- See: [Update or uninstall OCX](../guides/update-ocx.mdx)
