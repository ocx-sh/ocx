---
title: "Environment"
---
<!-- doc_type: reference -->

Every variable OCX reads, sets or lists as external, public ones first, linking the root flag a variable stands in for; test seams are excluded. [ocx-mirror](https://github.com/ocx-sh/ocx-mirror/blob/main/docs/reference/environment.md) documents its own variables.

## Truthy values {#truthy-values}

A boolean variable reads these spellings in any case.

| Reads as | Spellings |
| --- | --- |
| On | `1`, `y`, `yes`, `on`, `true` |
| Off | `0`, `n`, `no`, `off`, `false` |

- A public `OCX_*` boolean exits 78 naming the variable on any other value.
- A boolean owned by another tool, such as `CI`, logs a warning and uses its default.

## Secret references {#secret-references}

A secret variable, and a few user-name variables, accept a reference in place of the value.

| Form | Reads |
| --- | --- |
| literal | The value as written |
| `file://<path>` | The file's contents |
| `env://<NAME>` | The value of the variable `NAME` |
| `plain://<text>` | The text after the prefix, taken literally |

- Resolution: one step. A reference never chains, so a target that is itself a reference is read literally.
- File size: at most 64 KiB, with trailing CR and LF characters removed.
- Encoding: a file is read as UTF-8, with one leading byte order mark removed. A UTF-16 file is refused.
- Failure: a reference that cannot be resolved fails the command, never an anonymous request. The exception is `OCX_TELEMETRY_HEADERS`: telemetry turns off for the run with one warning, and the exit code is unchanged.
- Targets: an `env://` target is an ordinary variable. Children inherit it, as they inherit the variable that carries the reference, and a nested `ocx` resolves the reference against its own environment.
- Not Unicode: a reference or an `env://` target that is not valid Unicode fails the command. Any other such value reads as unset.
- `ocx exec --env NAME`: the child receives the reference text, not the resolved value, and may resolve it itself.

## `OCX_ALLOW_YANKED` {#ocx-allow-yanked}

Boolean — allow a tag resolving to a yanked index entry. Forwarded to child OCX.

Without it a tag resolve against a yanked entry of the public index exits 65. This holds online and against a local copy with no network.

`ocx index update` does not bypass it. A digest-pinned reference never needs it, and a project resolved from `ocx.lock` is unaffected by a yank.

- Audience: public
- Value: `bool`
- See: [Public index](../explanation/public-index.mdx)

## `OCX_ANNOUNCE_GIT_TOKEN` {#ocx-announce-git-token}

The push-only forge credential (the secret half of `git push`'s Basic pair).

Used only under `--transport git`, for every `git` call to the index remote; REST reads keep
using `OCX_ANNOUNCE_TOKEN`. Unset or empty reuses the resolved API credential.

Sent as the Basic password via git's config environment, never in a URL, `argv` or
`.git/config`; the user half is `OCX_ANNOUNCE_GIT_USERNAME`. Child processes inherit it; OCX
never writes it into its execution state, and `--clean` withholds it.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)
- See: [Announce from CI](../publishing/announce-from-ci.md)

## `OCX_ANNOUNCE_GIT_USERNAME` {#ocx-announce-git-username}

The user half of the git write transport's Basic pair, default `gitlab-ci-token`; a value containing `:`, and an empty one, fall back to the default.

Child processes inherit it; `--clean` withholds it.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)
- See: [Announce from CI](../publishing/announce-from-ci.md)

## `OCX_ANNOUNCE_TOKEN` {#ocx-announce-token}

The API half of the forge credential pair (a forge access token).

Read by `ocx package announce` and `ocx package claim` to open or update a pull or merge
request; `--output` needs none. GitHub needs `repo` scope, GitLab `api`.

Under `--transport git` it authenticates only the REST calls and `OCX_ANNOUNCE_GIT_TOKEN`
carries the push. In a GitLab job an unset token falls through to `CI_JOB_TOKEN`, which cannot
write through the API.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)
- See: [Announce from CI](../publishing/announce-from-ci.md)

## `OCX_AUTH_<REGISTRY>_TOKEN` {#ocx-auth-registry-token}

Registry token for one registry; `<REGISTRY>` is the registry slug.

The bearer token, or the password for `basic`; ignored unless the type is `bearer` or `basic`.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)
- See: [Authenticate with a private registry](../guides/authenticate.mdx)

## `OCX_AUTH_<REGISTRY>_TYPE` {#ocx-auth-registry-type}

Authentication type for one registry.

`<REGISTRY>` is the registry name with every non-alphanumeric character replaced by `_`, case
kept, so `docker.io` reads `OCX_AUTH_docker_io_TYPE`.

`anonymous` sends no credentials and never asks a Docker credential helper. `basic` needs `USER` and
`TOKEN`; `token` or `bearer` needs `TOKEN`; a missing one fails the command.

Without `TYPE`, `USER` and `TOKEN` together mean `basic`, `TOKEN` alone `bearer`, a `USER` alone fails
the command, and neither asks the Docker credential helper. An empty value counts as unset.

- Audience: public
- Value: `choice: anonymous, basic, token, bearer`
- See: [Authenticate with a private registry](../guides/authenticate.mdx)

## `OCX_AUTH_<REGISTRY>_USER` {#ocx-auth-registry-user}

User name for one registry; `<REGISTRY>` is the registry slug.

Read for the `basic` type, which `TYPE` may leave to be inferred; ignored for any other type.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)
- See: [Authenticate with a private registry](../guides/authenticate.mdx)

## `OCX_BINARY_PIN` {#ocx-binary-pin}

Absolute path to the running `ocx`, set on every spawn so a child OCX starts from that binary, not whatever `$PATH` resolves.

Set it by hand only to pin a specific `ocx`; the pin must be an absolute path. Unset, or empty (empty counts as unset on every platform), a launcher falls back to the `ocx` its record names (toolchain launchers only), else the first `ocx` on `PATH`.

That walk takes absolute entries only and skips the launcher's own directory and any other launcher. OCX sets the installed `ocx` path when the running binary is that one and the path is safely owned, else the running binary; never empty.

- Audience: public
- Value: `path`
- See: [Launcher forwarding](../explanation/launcher-forwarding.md)

## `OCX_BLOB_DIR` {#ocx-blob-dir}

Directories searched, read-only, for the blobs a command needs before it contacts a registry. Mirrors `--blob-dir`, which is repeatable.

A list in the platform path-list syntax: `:` on Unix, `;` on Windows. Empty entries are skipped, an empty value is unset, and a list of more than 32 entries is refused (exit 78).

A directory that is missing here is skipped with one warning on first use. Every blob is checked against its digest, so a directory cannot change what a digest means.

A `--blob-dir` flag replaces the whole list, and the list replaces `[blobs] dirs`. Forwarded,
so a launcher re-entry reads the same directories.

- Audience: public
- Value: `path_list`
- Flag: [`--blob-dir`](./command-line/index.md#arg-blob-dir)

## `OCX_CACHE_DIR` {#ocx-cache-dir}

Directory where blobs fetched from a registry are kept for later runs. Mirrors `--cache-dir`.

Writable, unlike `OCX_BLOB_DIR`; OCX never writes into a blob directory. An empty value is unset.

`--cache-dir` takes precedence, and this variable outranks `[cache] dir`. Forwarded, so a launcher re-entry fills the same cache.

- Audience: public
- Value: `path`
- Flag: [`--cache-dir`](./command-line/index.md#arg-cache-dir)

## `OCX_CEILING_PATH` {#ocx-ceiling-path}

Path at which the CWD walk for a project `ocx.toml` stops; relative values join onto the working directory. An explicit `--project` or `OCX_PROJECT` is not bounded by it.

The walk probes the ceiling directory and never ascends above it, so a project file there is
found and one in a parent is not. It already stops at the first `.git` entry; this bounds it
where no repository marks the edge, such as a CI workspace under a shared parent.

- Audience: public
- Value: `path`
- See: [ocx.toml in depth](../guides/project-toolchain.mdx)

## `OCX_CONFIG` {#ocx-config}

Paths to explicit configuration files, separated like `PATH` (`:` on Unix, `;` on Windows). Mirrors `--config`, which takes one path.

Each file layers on the discovered chain and the managed tier in list order, a later file
winning on conflicting scalars; `--config` loads after the whole list. At most 32 files.

A missing file is an error naming it; an empty value is unset and empty entries are skipped. A path containing the separator cannot be listed.

With `OCX_NO_CONFIG` the listed files still load.

- Audience: public
- Value: `path_list`
- Flag: [`--config`](./command-line/index.md#arg-config)

## `OCX_CONSENT_NAMESPACES` {#ocx-consent-namespaces}

Comma-separated OCI namespaces; a project whose whole lock names sources inside them activates without a directory grant or a consent stamp.

Each token is `<registry>/<first-path-segment>`, with or without a trailing `/*`; there is
no whole-registry token, and one malformed token discards the whole variable with a warning.
Additive with `[shell.consent] namespaces`.

The match is against the sources the lock names, however each package reached this
machine. It never covers a project's own `[env]` table.

- Audience: public
- Value: `string`
- See: [Consent grammar](../explanation/shell-consent.mdx)

## `OCX_CONSENT_PATHS` {#ocx-consent-paths}

Project directories (separated like `PATH`) the per-prompt shell hook may activate in without a consent stamp, subtrees included.

An entry is an exact canonicalized directory, or with a trailing `/*` that directory and
everything beneath it.

- Audience: public
- Value: `path_list`
- See: [Consent grammar](../explanation/shell-consent.mdx)

## `OCX_DEFAULT_REGISTRY` {#ocx-default-registry}

The registry a bare identifier resolves under; outranks `[registry] default`, else `ocx.sh`. Empty is unset.

Forwarded so every frame of a launch chain agrees.

Environment-only: no CLI flag, so the forwarded value is the one this invocation read. An
empty value clears an inherited setting rather than travelling onward.

- Audience: public
- Value: `string`
- See: [Configure OCX defaults](../guides/configure-ocx.mdx)

## `OCX_EXTRA_CA_CERTS` {#ocx-extra-ca-certs}

Extra CA roots — a path or inline PEM (contains `-----BEGIN`); empty is unset.

Adds trust for registry, index, forge and Sigstore clients on top of the host store and
compiled-in roots. Wins over every `config.toml` tier unless the `extra_ca_certs` pair is
system-locked, when it is ignored with a warning.

A failure still reports `UnknownIssuer` (exit 69). On Windows an inline PEM can hit
cmd.exe's 8,191-character limit; use a path.

- Audience: public
- Value: `path_or_pem`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `OCX_FROZEN` {#ocx-frozen}

Boolean — a tag-only reference missing from the local index errors instead of being fetched; digest-pinned content still fetches. Mirrors `--frozen`.

A tag in the local index resolves from cache; a digest or `ocx.lock` pin still fetches. An
unpinned tag missing from it exits 81, as does a frozen `ocx index update`.

Unlike `OCX_OFFLINE` it still downloads; patch companions and the managed-config tier
are unaffected. The flag takes precedence; combining with `OCX_REMOTE` is a usage error
(exit 64), with `OCX_OFFLINE` offline wins.

- Audience: public
- Value: `bool`
- Flag: [`--frozen`](./command-line/index.md#arg-frozen)

## `OCX_HOME` {#ocx-home}

The OCX data root — `$OCX_HOME`, else `~/.ocx`.

Forwarded set-always as the resolved root, or an `ocx exec --clean` child (no `HOME`)
resolves another root and misses the package the parent just materialized. The files
`ocx self setup` writes may export it.

The project walk skips an `ocx.toml` sitting exactly here. That file is the global
toolchain manifest, reached only through `--global`, never by upward discovery.

- Audience: public
- Value: `path`
- See: [Storage](../explanation/storage.mdx)

## `OCX_IDENTITY_TOKEN` {#ocx-identity-token}

OIDC bearer token for keyless signing, below `--identity-token-file`/`-stdin`.

Used by `ocx package sign` and `ocx package attest` only when neither
`--identity-token-file` nor `--identity-token-stdin` is given; ambient CI detection and
browser OAuth rank below it. Child processes inherit it; OCX never logs it or writes it into
its execution state, and `--clean` withholds it.

A short-lived JWT (typically under 10 minutes): fetch a fresh one just before signing.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)
- See: [Sign a release](../publishing/sign-a-release.mdx)

## `OCX_INDEX` {#ocx-index}

Path to the local index directory. Mirrors `--index`.

Swaps the whole local index collection (default `$OCX_HOME/index/`) for a shipped one, never a partial overlay. It is meant for a bundled copy in a GitHub Action, Bazel rule or devcontainer.

`--index` takes precedence.

Under `--remote` or `OCX_REMOTE`, tag- and catalog-addressed lookups bypass it, while
digest-addressed lookups still consult it first.

- Audience: public
- Value: `path`
- Flag: [`--index`](./command-line/index.md#arg-index)

## `OCX_INSECURE_REGISTRIES` {#ocx-insecure-registries}

Comma-separated `host[:port]` authorities that may be dialled over plain HTTP.

Forwarded, or a child with a narrower set cannot reach a registry the parent just pulled from.

Union with `[registries.<name>] insecure`; only a system-tier `insecure = false` subtracts.
Names match exactly as `host[:port]`.

Also gates plain `http://` `[mirrors]` targets. Credentials travel in the clear; an HTTPS
registry naming an `http` token realm, or redirected to `http://`, is still refused.

- Audience: public
- Value: `host_list`
- See: [Use a corporate mirror](../guides/corporate-mirror.mdx)

## `OCX_JOBS` {#ocx-jobs}

Maximum number of root packages pulled in parallel.

Applies to every command that fans out through the package manager (`install`, `pull`,
`package pull`, `exec`, `env`). `0` uses all logical cores, unlike Cargo's `--jobs 0` which
errors.

Negative or non-numeric values exit 78 naming this variable; unset is unbounded. `--jobs`
takes precedence.

- Audience: public
- Value: `integer`
- Flag: [`--jobs`](./command-line/index.md#arg-jobs)

## `OCX_KEY_PASSWORD` {#ocx-key-password}

Password for an encrypted signing key; never a flag, since `argv` is visible host-wide.

Pair it with `--key <path>` or `OCX_SIGNING_KEY`; it opens a key and never names one. An unset variable reads as the empty password.

That is the shape of a pair made by pressing enter twice in `cosign generate-key-pair`, so that case is supported rather than an error.

Child processes inherit it; OCX never writes it into its execution state, and `--clean`
withholds it. OCX does not generate key pairs.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)
- See: [Sign a release](../publishing/sign-a-release.mdx)

## `OCX_LAZY_MODE` {#ocx-lazy-mode}

Lazy materialization mode (`never` / `always`), the weakest tier of the `lazy-mode` ladder.

Not forwarded: it changes when content materializes, never which digest resolves.

`never` (default) composes eagerly, `always` composes a shim that defers the download to
first invocation. Case-insensitive, unlike the `--lazy-mode` flag and the `ocx.toml` key.

An unrecognized value exits 78 naming this variable. Overridden by the `--lazy-mode` flag,
`[package."<id>"]`, `[group.<name>]` and the top-level `lazy-mode` key.

- Audience: public
- Value: `choice: never, always`
- See: [Deferred packages](../explanation/deferred-packages.mdx)

## `OCX_LAZY_REPORT` {#ocx-lazy-report}

Lazy materialization report (`silent` / `progress`); not forwarded, like `OCX_LAZY_MODE`.

`silent` (default) or `progress`, case-insensitive. `progress` opens a channel on the controlling terminal only when the first-invocation download actually happens.

It falls back to `silent` where no terminal is reachable (Docker build, CI, `setsid`).

Read inside `ocx launcher shim`, never by the composing command. Overridden by
`--lazy-report`, `[package."<id>"]` and the top-level key; there is no group tier.

- Audience: public
- Value: `choice: silent, progress`
- See: [Deferred packages](../explanation/deferred-packages.mdx)

## `OCX_LOG_CONSOLE` {#ocx-log-console}

Log level for console messages only; outranks `OCX_LOG_LEVEL` there.

Not read, so never refused, when `--log-level` is given.

- Audience: public
- Value: `string`
- See: [`--log-level`](./command-line/index.md#arg-log-level)

## `OCX_LOG_LEVEL` {#ocx-log-level}

Log level, as `--log-level` accepts it; the flag wins. Defaults to `info`.

Not read, so never refused, when `--log-level` is given.

- Audience: public
- Value: `string`
- Flag: [`--log-level`](./command-line/index.md#arg-log-level)

## `OCX_MANAGED_CONFIG` {#ocx-managed-config}

OCI reference overriding `[managed].source` for this invocation only; empty is unset, `OCX_NO_CONFIG` suppresses it. Forwarded to child OCX.

Never written back to the seed; only `ocx config setup` and
`ocx self setup --managed-config` write it. Resolving the tier never fetches: pair the variable with an
explicit `ocx config update` in CI.

Forwarded to children. Suppressed entirely by `OCX_NO_CONFIG`.

- Audience: public
- Value: `string`
- See: [Manage configuration for a fleet](../guides/manage-config-centrally.mdx)

## `OCX_MIRRORS` {#ocx-mirrors}

JSON object mapping an upstream host to a mirror string or `{"registry"?, "index"?}`, the same union `[mirrors."<host>"]` accepts. Forwarded to child OCX.

A string value redirects both the `registry` and `index` roles; the object form splits them.
A role value is `scheme://host[/repo-key-prefix]`.

Replaces the `[mirrors]` entry per host and per role; unlike a config-file `registry` entry
it cannot drop a namespace off the compiled-in index. A malformed value (bad JSON, wrong
shape, `http://` for a host not plaintext-eligible) fails the command that reads the mirror table.

- Audience: public
- Value: `json`
- See: [Use a corporate mirror](../guides/corporate-mirror.mdx)

## `OCX_NO_CODESIGN` {#ocx-no-codesign}

Boolean — skip ad-hoc code signing of macOS binaries after installation.

- Audience: public
- Value: `bool`
- See: [Platform problems](../troubleshooting/platforms.mdx)

## `OCX_NO_COMPLETION` {#ocx-no-completion}

Boolean — `ocx self activate` skips the shell-completion block.

`PATH` prepend and the global env eval still run. Use it when a framework such as oh-my-zsh
or a Nix completion store manages completions.

`ocx shell completion` without `--if-enabled` generates the script regardless; with it, this
variable is the first rung of the policy that decides whether anything prints.

- Audience: public
- Value: `bool`
- See: [Shell integration](../explanation/shell-integration.mdx)

## `OCX_NO_CONFIG` {#ocx-no-config}

Boolean — skip the discovered config-tier chain; every file `--config` and `OCX_CONFIG` name still loads and a system-tier lock survives. Forwarded to child OCX.

Also drops the `[managed]` snapshot and the `OCX_MANAGED_CONFIG` read. A system-tier policy
in `/etc/ocx/config.toml` still loads, filtered to its locked sections (`[records]` and
`[telemetry]` among them), and an unreadable system file still aborts (exit 78).

Env-only: there is no `--no-config` flag. Hermetic pattern:
`OCX_NO_CONFIG=1 ocx --config /ci/ocx.toml ...`.

- Audience: public
- Value: `bool`
- See: [Configuration](../explanation/configuration.mdx)

## `OCX_NO_CONFIG_REFRESH` {#ocx-no-config-refresh}

Boolean — kill switch for the managed-config background refresh; `ocx config update` still works.

Forwarded, or a child's refresh replaces the managed tier with config the parent never saw.

Silences both the `apply` and `notify` postures of the background tick. `ocx config update`
still runs; `ocx self setup` and `ocx config setup` still re-sync an adopted seed regardless
(use `--offline` to skip that).

The tick is also off when `CI` is truthy, `OCX_OFFLINE` is set or stderr is not a terminal.
Distinct from `OCX_NO_UPDATE_CHECK`, which covers the OCX self-update notice.

- Audience: public
- Value: `bool`
- See: [Managed configuration](../explanation/managed-configuration.md)

## `OCX_NO_CONSENT` {#ocx-no-consent}

Boolean — commands that stamp shell-activation consent as a side effect write none; `--consent` / `--no-consent` outrank it and `ocx shell allow` ignores it.

Forwarded, else a script run by `ocx exec` that calls `ocx pull` stamps after all.

Covers `add`, `remove`, `lock`, `update`, `upgrade`, `pull`, `exec` and `init`.
`ocx exec --no-consent` sets it on the child too; `--consent` does not clear it.

Set it in a pipeline or image, not an interactive profile: exported globally, growing a lock
past the stamped sources leaves the project inert.

- Audience: public
- Value: `bool`
- See: [Consent grammar](../explanation/shell-consent.mdx)

## `OCX_NO_HOOK` {#ocx-no-hook}

Boolean — disables the per-prompt shell hook; `ocx self activate` still runs at shell start.

`ocx self activate` still prepends `PATH`, loads completions and evals the global env, but
registers no per-prompt hook. Read once at shell start, so exporting it mid-session takes
effect at the next shell.

The only variable that makes a shell wholly inert: `OCX_NO_CONFIG` leaves explicit
`--config` files and the consent grants active. Boolean, not tri-state; `--hook` is the
positive channel.

- Audience: public
- Value: `bool`
- See: [Shell integration](../explanation/shell-integration.mdx)

## `OCX_NO_MODIFY_PATH` {#ocx-no-modify-path}

Boolean — `ocx self setup` modifies no shell profile. Mirrors `--no-modify-path`.

Suppresses both PATH surfaces on every platform, the managed profile blocks and the
session-level registration; each location still shows in the summary as `skipped_opt_out`.
Second rung of the ladder: `--no-modify-path`, this variable, `[shell] modify_path`, then
allowed.

The opt-out persists as `modify_path = false`; there is no positive flag. Only truthy values
enable it.

- Audience: public
- Value: `bool`
- Flag: [`--no-modify-path`](./command-line/self.md#self-setup)

## `OCX_NO_PROJECT` {#ocx-no-project}

Boolean — skip the CWD walk and `OCX_PROJECT`; explicit `--project` paths still load.

Skips the CWD walk and ignores `OCX_PROJECT`; explicit `--project` still loads. Env-only: no
`--no-project` flag.

Forwarded so children also skip discovery. Hermetic pattern:
`OCX_NO_PROJECT=1 ocx --project /ci/ocx.toml exec -- ...`.

- Audience: public
- Value: `bool`
- See: [ocx.toml in depth](../guides/project-toolchain.mdx)

## `OCX_NO_UPDATE_CHECK` {#ocx-no-update-check}

Boolean — kill switch for the background self-update and toolchain drift checks; forwarded to child OCX.

The checks are also off when `CI` is truthy, `OCX_OFFLINE` is set, stderr is not a terminal, or the command is `version`, `about` or `shell completion`. The drift notice additionally skips `update`, `lock`, `add`, `remove` and `init`.

This variable also suppresses the throttle state write.

Distinct from `OCX_NO_CONFIG_REFRESH`, which silences only the managed-config tick.

- Audience: public
- Value: `bool`
- See: [Update or uninstall OCX](../guides/update-ocx.mdx)

## `OCX_NO_VERIFY` {#ocx-no-verify}

Boolean — skip the policy-gated auto-verify and the signed index catalog check; `--verify` and `--no-verify` win. Forwarded to child OCX.

Skips the policy-gated auto-verify on `install`, `pull` and every command that auto-installs on demand (`exec`, `env`, `package exec`, `package env`, patch discovery), and the signature check of the index catalog of every index source a command reads. `install`, `pull`, `index update`, `index sync`, `index catalog` and `index list` carry the `--verify` / `--no-verify` flag.

The flag outranks this variable for the one run, the index catalog check included. A skipped package that publishers or a policy cover prints one `warning:` line per invocation.

With no publishers listed in the index and no `[[trust.policy]]` covering a package, verification does not run regardless.

- Audience: public
- Value: `bool`
- See: [Verify what you install](../guides/verify-installs.mdx)

## `OCX_OFFLINE` {#ocx-offline}

Boolean — disables network access when truthy. Mirrors `--offline`.

A signature or SBOM is still read from the registry when no local copy passes the check.

Tag-to-digest resolution must come from the local index or a digest pin; an unpinned tag
missing locally errors immediately. `--offline` takes precedence.

With `OCX_REMOTE` it is pinned-only mode. `ocx package verify` and `ocx package sbom` read local copies first, then the registry, and never the Sigstore trust services.

A keyless signature check needs a pinned Rekor key from a trust-root rung or the cache. Without one it exits 81 and never skips verification.

- Audience: public
- Value: `bool`
- Flag: [`--offline`](./command-line/index.md#arg-offline)

## `OCX_PATCHES` {#ocx-patches}

JSON object encoding the resolved `[patches]` config; forwarded only when configured.

- Audience: public
- Value: `json`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `OCX_PATCH_SNAPSHOT` {#ocx-patch-snapshot}

Path to the patch snapshot file `ocx patch freeze` writes, whose pinned digests win over live tag lookups. Forwarded to child OCX.

While set, every command but `ocx patch sync` (refused, exit 78) and `ocx patch freeze` uses
only the snapshot's pinned digests and records no pin. An omitted companion is absent; a
required one fails with exit 79, as does a missing pinned blob under `--offline`.

Format versions 2 and 3 are read; any other exits 65. Version 3 lists rule sets and applies only where each is admitted.

Independent of `--frozen`; `ocx clean` roots the snapshot's companions and rule sets only while this is set.

- Audience: public
- Value: `path`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `OCX_PROJECT` {#ocx-project}

Path to an explicit project `ocx.toml`. Mirrors `--project`.

A file loads directly and a directory resolves to `<dir>/ocx.toml`. Precedence: `--project`, this variable, the CWD walk; `OCX_NO_PROJECT` prunes the last two.

Empty is unset.

A path that does not exist exits 79, a directory with no `ocx.toml` exits 64, an unreadable one exits 74. A relative value joins onto the working directory with no component collapsed, so child processes read the same file from any directory.

On Windows, a drive-relative value such as `C:ocx.toml` resolves against that drive's current directory. Explicit paths follow symlinks; the CWD walk rejects a symlinked `ocx.toml`.

- Audience: public
- Value: `path`
- Flag: [`--project`](./command-line/index.md#arg-project)

## `OCX_QUIET` {#ocx-quiet}

Boolean — suppresses the stdout report and the transfer progress bars.

- Audience: public
- Value: `bool`
- Flag: [`--quiet`](./command-line/index.md#arg-quiet)

## `OCX_RECORDS_DIR` {#ocx-records-dir}

Directory execution records are written to; absent or empty turns recording off. Forwarded so every frame of a launch chain records into the outermost sink.

Equivalent to `--records-dir` on `ocx exec` and `ocx package exec` and to the
`[records] dir` key. Unset at every tier means no record and no added I/O.

Forwarded, so a launcher re-entry (`ocx launcher exec`, which takes no flags) writes to the
same sink. The flag overrides it; a system-tier `[records]` declaration locks the section
and this variable then has no effect.

- Audience: public
- Value: `path`
- See: [Execution records](../explanation/execution-records.mdx)

## `OCX_RECORDS_NAME` {#ocx-records-name}

Filename template for each execution record; forwarded alongside `OCX_RECORDS_DIR`.

No `OCX_RECORDS_REQUIRED` exists: fail-closed recording is config-file-only operator policy.

Equivalent to `--records-name` and the `[records] name` key; the flag overrides it. The
placeholders are `{time}`, `{pid}`, `{rand}` and `{host}`; an unrecognized one is a
configuration error (exit 78), never a literal.

Needs a sink from `OCX_RECORDS_DIR`, `--records-dir` or `[records] dir`. Locked with the
rest of `[records]` under a system-tier policy.

- Audience: public
- Value: `string`
- See: [Execution records](../explanation/execution-records.mdx)

## `OCX_REMOTE` {#ocx-remote}

Boolean — uses the remote index by default when truthy. Mirrors `--remote`.

Routes tag list, catalog and tag resolution to the registry. Pure-query commands (
`ocx index list`, `ocx index catalog`, `ocx package description pull`) persist nothing; run
`ocx index update` to refresh the snapshot.

Digest-addressed reads still consult the local index first. `--remote` takes precedence.

- Audience: public
- Value: `bool`
- Flag: [`--remote`](./command-line/index.md#arg-remote)

## `OCX_SELF_UPDATE` {#ocx-self-update}

`RefreshPolicy` wire value for OCX's own update check; beats `[update] self`. Not forwarded.

`notify` (default) prints a notice naming `ocx self update`, `apply` installs the newer OCX
after the command finishes without changing its exit code, `manual` never checks. Lowercase
only; an unrecognized value exits 78 naming this variable.

Beats the config file. `apply` needs a terminal on stderr, `CI` unset, online, and
`OCX_NO_UPDATE_CHECK` unset, and does nothing for an OCX that `ocx self setup` did not
install.

- Audience: public
- Value: `choice: apply, notify, manual`
- See: [Update or uninstall OCX](../guides/update-ocx.mdx)

## `OCX_SIGNING_KEY` {#ocx-signing-key}

The signing key PEM itself, never a path, for `--key env://OCX_SIGNING_KEY`.

A cosign `ENCRYPTED SIGSTORE PRIVATE KEY` envelope when signing, an SPKI public key for a `[[trust.policy]]` signer. For runners with no writable disk.

Read literally as an `env://` target; a file key is `--key file://<path>`. Unset or empty exits 74 naming the variable; over 64 KiB exits 65.

Child processes inherit it; OCX never writes it into its execution state, and `--clean` withholds it.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)
- See: [Sign a release](../publishing/sign-a-release.mdx)

## `OCX_SIGSTORE_TRUSTED_ROOT` {#ocx-sigstore-trusted-root}

Sigstore trusted root for `ocx package verify` and `ocx package sbom`, the only commands that read it.

The environment form of `--sigstore-trusted-root`; the flag wins. A path (bare or `file://`) to a trusted-root JSON document, or a directory holding `trusted_root.json`.

It replaces the root of the one instance the run selected: the instance `--sigstore` names, else the public instance. The root must carry the Fulcio CAs, the CT log keys and the pinned Rekor key together; CA anchors alone are refused with exit 78.

It bypasses TUF, so keeping it current is the operator's job.

Install-time verification and the index catalog check take each instance's root from its
`[sigstore."<host>"]` table, the convention file, the cache, then TUF.

- Audience: public
- Value: `path`
- See: [Self-hosted Sigstore](../guides/self-hosted-sigstore.mdx)

## `OCX_TELEMETRY` {#ocx-telemetry}

Switch for exporting usage telemetry; unset or empty defers to `[telemetry]` in config.

`1`, `y`, `yes`, `on` and `true` turn it on; `0`, `n`, `no`, `off` and `false` are an explicit off. Every spelling is ASCII case-insensitive and never trimmed.

`log` prints the payload as one JSON line on stderr and sends nothing: no connection opens and no installation id is written. Every opt-out, `--offline` and a locked `enabled = false` turns a `log` run off too.

Any other value, a non-UTF-8 one included, exits 78 naming this variable and never the value, before any command runs. A typo never arms export and never defers to a file that could.

Forwarded to child OCX, so a nested run agrees with its parent.

- Audience: public
- Value: `choice: 1, y, yes, on, true, 0, n, no, off, false, log`

## `OCX_TELEMETRY_HEADERS` {#ocx-telemetry-headers}

Headers sent with every telemetry export, `name=value[,name=value...]`; values are percent-decoded and names trimmed.

Merges over `[telemetry] headers` per name, case-insensitively, except that a name a system-locked section sets wins. Sent only to the destination a `[telemetry].endpoint` in a config file names, never to one the `OTEL_EXPORTER_OTLP_*` variables name.

A malformed value disables the export for the run with one warning that names this variable and never the value. Child processes inherit it; OCX never writes it into its execution state or prints it, and `--clean` withholds it, so a nested run under `--clean` exports without it.

A token in a `[telemetry] headers` config file still reaches that run.

- Audience: public
- Value: `string`
- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)

## `OCX_TOOLCHAIN_ACTIVATE` {#ocx-toolchain-activate}

Toolchain activation mode (`env` / `bin` / `none`), the weakest tier of the `activate` ladder. Not forwarded, like `OCX_LAZY_MODE`.

`env` composes the toolchain environment every prompt (default), `bin` puts the home's
`active/bin` on `PATH` only, `none` withdraws what OCX owns. Case-insensitive, not trimmed.

An unrecognized value exits 78 naming this variable; the `ocx.toml` key is a
parse error (exit 78). Sits below the `ocx.toml` `activate` key.

- Audience: public
- Value: `choice: env, bin, none`
- See: [Toolchain activation](../explanation/toolchain-activation.mdx)

## `OCX_TOOLCHAIN_DIR` {#ocx-toolchain_dir}

Root under which project toolchain homes render — the env tier of `toolchain_dir`.

Weakest tier: `config.toml` wins. A refused root exits 78.

- Audience: public
- Value: `path`
- See: [ocx.toml in depth](../guides/project-toolchain.mdx)

## `OCX_TOOLCHAIN_PINNED` {#ocx-toolchain-pinned}

Boolean — composed paths pin to digest roots; the weakest tier of the `pinned` ladder.

Unset and an explicit `false` are different answers. Below `--pinned` / `--no-pinned` and
the `ocx.toml` `pinned` key.

True names the digest roots `ocx.lock` pins, so a later `ocx update` does not reach that
environment; false follows the rendered `links/<group>/<entry>` links, the default.

A root entry whose link is absent or stale composes on its digest path; dependency paths
always do. An unparseable value exits 78 naming this variable.

- Audience: public
- Value: `tri_bool`
- See: [Toolchain activation](../explanation/toolchain-activation.mdx)

## `OCX_TOOLCHAIN_UPDATE` {#ocx-toolchain-update}

`RefreshPolicy` wire value for the toolchain drift check; beats `[update] toolchain`. Not forwarded.

`notify` (default) prints one stderr line per toolchain file with drift, naming
`ocx update`; `apply` is read as `notify`, since only `ocx update` moves a pin; `manual` never
checks. Lowercase only; other values exit 78 naming this variable.

The check compares the lock's platform digests with the registry without writing the local index. It probes a project only when it is consented.

It stays silent on a missing or stale lock, a registry error or a 5-second timeout.

- Audience: public
- Value: `choice: apply, notify, manual`
- See: [Update or uninstall OCX](../guides/update-ocx.mdx)

## `OCX_UPDATE_CHECK_INTERVAL` {#ocx-update-check-interval}

Throttle interval of the background update checks, such as `12h`, `7 days` or `1d 12h`.

Beats `[update] interval`. Not forwarded: a personal preference, like `OCX_LAZY_MODE`.

Unset means `1d`; `0` checks on every eligible invocation; a number alone is seconds. Surrounding whitespace is trimmed.

An invalid value exits 78.

The check waits for a registry round trip and never fails the command. It is also suppressed
when stderr is not a terminal or `CI` is set, whatever the interval; `ocx self update`
always bypasses it.

- Audience: public
- Value: `string`
- Format: [duration](./value-formats.md#duration)
- See: [Update or uninstall OCX](../guides/update-ocx.mdx)

## `OCX_USE_VERSION` {#ocx-use-version}

The OCX version that runs a command: a tag, a `sha256:` digest, both joined with `@`, or `none` for the installed OCX.

Mirrors `--use-version`, which wins over it; it wins over `use-version` in `ocx.toml`. Empty is unset.

OCX passes the choice on to every program that it starts, with the digest of a tag it looked up. `ocx self` and `--global` always run the installed OCX and do not read it.

- Audience: public
- Value: `string`
- Flag: [`--use-version`](./command-line/index.md#arg-use-version)

## `OCX_VENDOR_PATCHES` {#ocx-vendor-patches}

Boolean — `ocx vendor` and `ocx package vendor` apply site patches to the vendored packages. Mirrors `--vendor-patches`.

Read by those two commands only; every other command ignores it, and an invalid value still exits 78 everywhere. `--vendor-patches` and `--no-vendor-patches` outrank it for the one run, and `--manifest-only` ignores it.

Unset means off.

- Audience: public
- Value: `bool`

## Internal {#internal}

Variables OCX writes and reads for its own plumbing. Do not set them by hand unless an entry says so.

## `__OCX_ENV_PWD` {#ocx-env-pwd}

Elvish only: the recording shell's pid and `$pwd`, so the hook re-runs on a directory change.

Holds the pid, `$pwd`, the direnv/mise yield sentinels and the two consent-grant variables,
space-joined; never set it by hand.

- Audience: plumbing
- Value: `string`

## `__OCX_ENV_STATE` {#ocx-env-state}

The execution state: what OCX last applied to the shell, and the policy a parent OCX passed down.

The transport state: it tells a value OCX wrote from one you typed, and a child OCX reads it to see what the shell applied. Crossing into the interactive shell makes it a user-facing contract despite the private name.

`unset __OCX_ENV_STATE` (`unset-env` in elvish) means forget: the next prompt starts over and leaves the applied values in place.

A reader refuses any applied record on a credential key or an `OCX_AUTH_*` key, because reverting a
forged record would drop your credential. Reserved: a package cannot declare it and `--env` cannot set it.

- Audience: plumbing
- Value: `string`

## `__OCX_ENV_STOOD_DOWN` {#ocx-env-stood-down}

A hook-local copy of a stood-down `__OCX_ENV_STATE`, never transported.

Kept by a shell hook that cannot hold an unexported variable across prompts (elvish); removed at
every projected spawn, so it never reaches a child. Never set it by hand.

- Audience: plumbing
- Value: `string`

## `__OCX_HANDOVER` {#ocx-handover}

Tells an OCX that another OCX started exactly its file, so it does not choose a version again.

Written by the OCX that hands over, read once at startup and removed before anything else runs.
Never set it by hand.

- Audience: plumbing
- Value: `string`

## `__OCX_INSTALLED` {#ocx-installed}

Path of the installed OCX, the one your shell started, for a later OCX in the process chain.

Counts only when it is an absolute path to an existing file and the reading OCX runs from the
package store under `$OCX_HOME`. Never set it by hand.

- Audience: plumbing
- Value: `path`

## `__OCX_LAUNCHER_DEPTH` {#ocx-launcher-depth}

How many launchers have started one another in this process chain; a launcher refuses past the limit.

Written by a launcher into the child it starts and passed on unchanged by every other spawn, so a
launcher that starts itself (a trampoline resolving to its own directory) ends in an error, not a
fork loop. Never set it by hand.

- Audience: plumbing
- Value: `integer`

## External {#external}

Variables set by the system or by other tools, which OCX reads.

## `ACTIONS_ID_TOKEN_REQUEST_TOKEN` {#external-actions-id-token-request-token}

Bearer token for `ACTIONS_ID_TOKEN_REQUEST_URL`.

- Audience: foreign
- Value: `string`

## `ACTIONS_ID_TOKEN_REQUEST_URL` {#external-actions-id-token-request-url}

URL the runner serves OIDC tokens from.

- Audience: foreign
- Value: `string`

## `ALL_PROXY` {#external-all-proxy}

Proxy URL for every scheme.

- Audience: foreign
- Value: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `BUILDKITE` {#external-buildkite}

`true` inside Buildkite; read as a telemetry attribute.

- Audience: foreign
- Value: `bool`

## `BUILD_ID` {#external-build-id}

Id of the Jenkins build; with `JENKINS_URL` it marks a Jenkins build, read as a telemetry attribute.

- Audience: foreign
- Value: `string`

## `CI` {#external-ci}

Set by most CI providers. When truthy, the background update check and the managed-config refresh are skipped; see `OCX_NO_UPDATE_CHECK` and `OCX_NO_CONFIG_REFRESH`.

- Audience: foreign
- Value: `bool`
- See: [Run OCX unattended in a pipeline](../integration/unattended-ci.mdx)

## `CIRCLECI` {#external-circleci}

`true` inside CircleCI; read as a telemetry attribute.

- Audience: foreign
- Value: `bool`

## `CIRCLE_OIDC_TOKEN_V2` {#external-circle-oidc-token-v2}

CircleCI OIDC token.

- Audience: foreign
- Value: `string`

## `CI_COMMIT_SHA` {#external-ci-commit-sha}

Commit the GitLab pipeline runs on.

- Audience: foreign
- Value: `string`

## `CI_JOB_ID` {#external-ci-job-id}

Id of the GitLab job; read as a telemetry attribute.

- Audience: foreign
- Value: `string`

## `CI_JOB_NAME` {#external-ci-job-name}

Name of the GitLab job; read as a telemetry attribute.

- Audience: foreign
- Value: `string`

## `CI_JOB_RETRY_COUNT` {#external-ci-job-retry-count}

Number of times GitLab retried the job, counted from 0; read as a telemetry attribute.

- Audience: foreign
- Value: `string`

## `CI_JOB_TOKEN` {#external-ci-job-token}

GitLab CI job token.

- Audience: foreign
- Value: `string`

## `CI_JOB_URL` {#external-ci-job-url}

URL of the GitLab CI job.

- Audience: foreign
- Value: `string`

## `CI_PIPELINE_CREATED_AT` {#external-ci-pipeline-created-at}

Creation time of the GitLab pipeline.

- Audience: foreign
- Value: `string`

## `CI_PIPELINE_ID` {#external-ci-pipeline-id}

Id of the GitLab pipeline; read as a telemetry attribute.

- Audience: foreign
- Value: `string`

## `CI_PROJECT_PATH` {#external-ci-project-path}

`group/project` path of the GitLab project.

- Audience: foreign
- Value: `string`

## `CI_PROJECT_URL` {#external-ci-project-url}

URL of the GitLab project.

- Audience: foreign
- Value: `string`

## `CLICOLOR` {#external-clicolor}

`0` disables colour output.

- Audience: foreign
- Value: `string`

## `CLICOLOR_FORCE` {#external-clicolor-force}

Non-`0` forces colour output.

- Audience: foreign
- Value: `string`

## `COMSPEC` {#external-comspec}

Windows command interpreter; bare `ocx shell` runs it when the shell to open is `cmd`.

- Audience: foreign
- Value: `path`

## `DIRENV_DIR` {#external-direnv-dir}

Set by direnv inside an allowed directory.

- Audience: foreign
- Value: `string`

## `DOCKER_CONFIG` {#external-docker-config}

Docker credential-store directory, read by the credential helper.

- Audience: foreign
- Value: `path`
- See: [Authenticate with a private registry](../guides/authenticate.mdx)

## `DO_NOT_TRACK` {#external-do-not-track}

Console-do-not-track convention; turns telemetry export off for any value that is not a false spelling.

The value is trimmed first. Unset or empty means no opinion, and so do `0`, `n`, `no`, `off` and `false`.

Every other value opts out, a non-boolean one included.

A non-boolean value adds one warning that names this variable and never the value, and only on a
run that asked for export.

- Audience: foreign
- Value: `tri_bool`

## `GITHUB_ACTIONS` {#external-github-actions}

`true` inside GitHub Actions.

- Audience: foreign
- Value: `bool`

## `GITHUB_ACTOR` {#external-github-actor}

Login of the user that triggered the workflow.

- Audience: foreign
- Value: `string`

## `GITHUB_ACTOR_ID` {#external-github-actor-id}

Numeric id of the user that triggered the workflow.

- Audience: foreign
- Value: `string`

## `GITHUB_ENV` {#external-github-env}

File GitHub Actions reads exported variables from.

- Audience: foreign
- Value: `path`

## `GITHUB_JOB` {#external-github-job}

The job_id of the GitHub Actions job, its key in the workflow and not its display name; read as a telemetry attribute.

- Audience: foreign
- Value: `string`

## `GITHUB_PATH` {#external-github-path}

File GitHub Actions reads `PATH` additions from.

- Audience: foreign
- Value: `path`

## `GITHUB_REPOSITORY` {#external-github-repository}

`owner/repo` of the workflow.

- Audience: foreign
- Value: `string`

## `GITHUB_RUN_ATTEMPT` {#external-github-run-attempt}

Attempt number of the GitHub Actions run, counted from 1; read as a telemetry attribute.

- Audience: foreign
- Value: `string`

## `GITHUB_RUN_ID` {#external-github-run-id}

Workflow run id.

- Audience: foreign
- Value: `string`

## `GITHUB_SERVER_URL` {#external-github-server-url}

GitHub server URL.

- Audience: foreign
- Value: `string`

## `GITHUB_SHA` {#external-github-sha}

Commit the workflow runs on.

- Audience: foreign
- Value: `string`

## `GITLAB_CI` {#external-gitlab-ci}

`true` inside GitLab CI.

- Audience: foreign
- Value: `bool`

## `GITLAB_USER_ID` {#external-gitlab-user-id}

Numeric id of the GitLab user that started the job.

- Audience: foreign
- Value: `string`

## `GITLAB_USER_LOGIN` {#external-gitlab-user-login}

Login of the GitLab user that started the job.

- Audience: foreign
- Value: `string`

## `GIT_SSL_CAINFO` {#external-git-ssl-cainfo}

CA bundle git uses.

- Audience: foreign
- Value: `path`

## `GIT_SSL_CAPATH` {#external-git-ssl-capath}

CA directory git uses.

- Audience: foreign
- Value: `path`

## `HOME` {#external-home}

The user's home directory.

- Audience: foreign
- Value: `path`

## `HOMEDRIVE` {#external-homedrive}

Drive of the Windows home directory. Passed only to the git process `ocx package announce` runs; never used to derive paths.

- Audience: foreign
- Value: `string`

## `HOMEPATH` {#external-homepath}

Path of the Windows home directory below `HOMEDRIVE`. Passed only to the git process `ocx package announce` runs; never used to derive paths.

- Audience: foreign
- Value: `string`

## `HTTPS_PROXY` {#external-https-proxy}

HTTPS proxy URL.

- Audience: foreign
- Value: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `HTTP_PROXY` {#external-http-proxy}

HTTP proxy URL.

- Audience: foreign
- Value: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `JENKINS_URL` {#external-jenkins-url}

URL of the Jenkins controller; with `BUILD_ID` it marks a Jenkins build, read as a telemetry attribute.

- Audience: foreign
- Value: `string`

## `MISE_SHELL` {#external-mise-shell}

Set by mise's shell activation.

- Audience: foreign
- Value: `string`

## `NO_COLOR` {#external-no-color}

Disables colour output when set to any non-empty value.

- Audience: foreign
- Value: `string`

## `NO_PROXY` {#external-no-proxy}

Hosts reached without a proxy.

- Audience: foreign
- Value: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `OTEL_EXPORTER_OTLP_COMPRESSION` {#external-otel-exporter-otlp-compression}

OTLP compression for every signal; not honoured, the request is never compressed.

- Audience: foreign
- Value: `string`

## `OTEL_EXPORTER_OTLP_ENDPOINT` {#external-otel-exporter-otlp-endpoint}

OTLP endpoint for every signal; honoured as the export destination when `OTEL_EXPORTER_OTLP_LOGS_ENDPOINT` is unset.

- Audience: foreign
- Value: `string`

## `OTEL_EXPORTER_OTLP_HEADERS` {#external-otel-exporter-otlp-headers}

OTLP headers for every signal; honoured only when `OTEL_EXPORTER_OTLP_ENDPOINT` names the destination and `OTEL_EXPORTER_OTLP_LOGS_HEADERS` is unset. Never sent to a `[telemetry]` endpoint.

- Audience: foreign
- Value: `string`

## `OTEL_EXPORTER_OTLP_LOGS_COMPRESSION` {#external-otel-exporter-otlp-logs-compression}

OTLP compression for logs; not honoured, the request is never compressed.

- Audience: foreign
- Value: `string`

## `OTEL_EXPORTER_OTLP_LOGS_ENDPOINT` {#external-otel-exporter-otlp-logs-endpoint}

OTLP endpoint for logs; honoured as the export destination, used verbatim.

- Audience: foreign
- Value: `string`

## `OTEL_EXPORTER_OTLP_LOGS_HEADERS` {#external-otel-exporter-otlp-logs-headers}

OTLP headers for logs; honoured when an `OTEL_EXPORTER_OTLP_*` endpoint names the destination. Never sent to a `[telemetry]` endpoint.

- Audience: foreign
- Value: `string`

## `OTEL_EXPORTER_OTLP_LOGS_PROTOCOL` {#external-otel-exporter-otlp-logs-protocol}

OTLP transport protocol for logs; honoured, default `http/protobuf`. Any other value turns export off for the run with one warning naming the variable.

- Audience: foreign
- Value: `string`

## `OTEL_EXPORTER_OTLP_LOGS_TIMEOUT` {#external-otel-exporter-otlp-logs-timeout}

OTLP export timeout for logs, in milliseconds; honoured.

- Audience: foreign
- Value: `integer`

## `OTEL_EXPORTER_OTLP_PROTOCOL` {#external-otel-exporter-otlp-protocol}

OTLP transport protocol for every signal; honoured when `OTEL_EXPORTER_OTLP_LOGS_PROTOCOL` is unset, default `http/protobuf`. Any other value turns export off for the run with one warning naming the variable.

- Audience: foreign
- Value: `string`

## `OTEL_EXPORTER_OTLP_TIMEOUT` {#external-otel-exporter-otlp-timeout}

OTLP export timeout for every signal, in milliseconds; honoured when `OTEL_EXPORTER_OTLP_LOGS_TIMEOUT` is unset.

- Audience: foreign
- Value: `integer`

## `OTEL_LOGS_EXPORTER` {#external-otel-logs-exporter}

OpenTelemetry logs exporter selector; honoured only as an opt-out, where `none` turns telemetry export off. Every other value is not honoured.

- Audience: foreign
- Value: `string`

## `OTEL_RESOURCE_ATTRIBUTES` {#external-otel-resource-attributes}

OpenTelemetry resource attributes, percent-decoded `key=value` pairs; honoured, below `[telemetry] resource_attributes`. A malformed pair is skipped.

- Audience: foreign
- Value: `string`

## `OTEL_SDK_DISABLED` {#external-otel-sdk-disabled}

OpenTelemetry SDK kill switch; a truthy value is honoured as an opt-out and turns telemetry export off.

A value that is not a boolean is ignored and adds one warning that names this variable, only on
a run that exports.

- Audience: foreign
- Value: `tri_bool`

## `OTEL_SERVICE_NAME` {#external-otel-service-name}

OpenTelemetry service name; honoured as the exported `service.name`, below `[telemetry] service_name`.

- Audience: foreign
- Value: `string`

## `PATH` {#external-path}

Executable search path.

- Audience: foreign
- Value: `path_list`

## `RUST_LOG` {#external-rust-log}

Log filter of the tracing subscriber.

Fallback filter, read only when neither `OCX_LOG_CONSOLE` nor `OCX_LOG_LEVEL` is set and
`--log-level` is not given. A filter that does not parse exits 78 naming `RUST_LOG`.

- Audience: foreign
- Value: `string`

## `SIGSTORE_ID_TOKEN` {#external-sigstore-id-token}

OIDC token for keyless signing, from any provider.

- Audience: foreign
- Value: `string`

## `SOURCE_DATE_EPOCH` {#external-source-date-epoch}

Fixed timestamp for reproducible builds, in seconds since the epoch.

- Audience: foreign
- Value: `integer`

## `SSL_CERT_DIR` {#external-ssl-cert-dir}

CA directory OpenSSL-style clients use.

- Audience: foreign
- Value: `path`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `SSL_CERT_FILE` {#external-ssl-cert-file}

CA bundle OpenSSL-style clients use.

- Audience: foreign
- Value: `path`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `TEMP` {#external-temp}

Temporary directory on Windows.

- Audience: foreign
- Value: `path`

## `TF_BUILD` {#external-tf-build}

`True` inside Azure Pipelines; read as a telemetry attribute.

- Audience: foreign
- Value: `bool`

## `TMP` {#external-tmp}

Temporary directory on Windows, alternate spelling.

- Audience: foreign
- Value: `path`

## `TMPDIR` {#external-tmpdir}

Temporary directory.

- Audience: foreign
- Value: `path`

## `USERPROFILE` {#external-userprofile}

The user's home directory on Windows.

- Audience: foreign
- Value: `path`

## `XDG_CONFIG_HOME` {#external-xdg-config-home}

XDG configuration directory.

- Audience: foreign
- Value: `path`

## `XDG_DATA_HOME` {#external-xdg-data-home}

XDG data directory.

`ocx self setup` writes the nushell autoload file under `$XDG_DATA_HOME/nushell/vendor/autoload/`,
else under `~/.local/share/nushell/vendor/autoload/`, on macOS
`~/Library/Application Support/nushell/vendor/autoload/`.

- Audience: foreign
- Value: `path`

## `__MISE_ORIG_PATH` {#external-mise-orig-path}

`PATH` before mise's activation changed it.

- Audience: foreign
- Value: `path_list`

## `all_proxy` {#all-proxy-external-all-proxy}

Proxy URL for every scheme, lower-case spelling.

- Audience: foreign
- Value: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `http_proxy` {#http-proxy-external-http-proxy}

HTTP proxy URL, lower-case spelling.

- Audience: foreign
- Value: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `https_proxy` {#https-proxy-external-https-proxy}

HTTPS proxy URL, lower-case spelling.

- Audience: foreign
- Value: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## `no_proxy` {#no-proxy-external-no-proxy}

Hosts reached without a proxy, lower-case spelling.

- Audience: foreign
- Value: `string`
- See: [Proxy and corporate CA](../integration/proxy-and-ca.mdx)

## Shell and terminal {#external-shell-terminal}

The login shell, the terminal type and the directory zsh reads its startup files from.

## `SHELL` {#external-shell}

The user's login shell.

- Audience: foreign
- Value: `path`

## `TERM` {#external-term}

The terminal type.

`TERM=dumb` turns colour off. `NO_COLOR` and `CLICOLOR_FORCE` rank above it.

- Audience: foreign
- Value: `string`

## `ZDOTDIR` {#external-zdotdir}

Directory zsh reads its startup files from.

`ocx self setup` writes the zsh activation blocks into `$ZDOTDIR` instead of `$HOME`.

- Audience: foreign
- Value: `path`

## User name {#external-user-name}

The account name, which execution records store as a readable label.

## `LOGNAME` {#external-logname}

POSIX login name.

- Audience: foreign
- Value: `string`

## `USER` {#external-user}

POSIX user name.

- Audience: foreign
- Value: `string`

## `USERNAME` {#external-username}

Windows user name.

- Audience: foreign
- Value: `string`

## Windows system directories {#external-windows-directories}

Directories Windows sets, which OCX reads to refuse a system location for `toolchain_dir`.

## `APPDATA` {#external-appdata}

Windows roaming application data directory.

- Audience: foreign
- Value: `path`

## `ProgramData` {#external-programdata}

Windows program data directory.

- Audience: foreign
- Value: `path`

## `ProgramFiles` {#external-programfiles}

Windows program files directory.

- Audience: foreign
- Value: `path`

## `ProgramFiles(x86)` {#external-programfiles-x86}

Windows 32-bit program files directory.

- Audience: foreign
- Value: `path`

## `SYSTEMROOT` {#external-systemroot}

Windows system root, upper-case spelling.

- Audience: foreign
- Value: `path`

## `SystemRoot` {#systemroot-external-systemroot}

Windows system root.

- Audience: foreign
- Value: `path`
