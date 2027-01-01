---
title: "Top-level commands"
---
<!-- doc_type: reference -->

## `ocx about` {#about}

Print OCX version, registry, platform, shell, and home directory.

Also lists the detected libc family on Linux. When build provenance was baked in at compile time, two more rows appear: `Commit` (short SHA and clean or dirty status) and `Channel` (for example `dev`).

Both are absent on local builds and on stable releases.

The `Libc` row is absent on non-Linux hosts and on hosts with no readable dynamic loader. Non-FHS layouts such as Gentoo Prefix and Homebrew on Linux are detected from a system binary's loader path.

NixOS is detected only while nix-ld is active.

The `Platform` row is the bare `os/arch` of the host.

`--format json` emits `platforms`, `features`, `libc`, `shell`, `default_registry` and `ocx_home`, plus the `commit`, `build` and `ci` blocks when baked in. `platforms[0]` is the host as an OCI platform object with its `os.features`.

`features` lists those `os.features`, and `libc` is its libc subset. A package runs on the host when its offered features are a subset of `features`.

In a terminal the table renders beside an isometric logo; piped output without `--color always` falls back to plain key-value lines.

```text
ocx about [OPTIONS]
```

## `ocx add` {#add}

Add one or more package bindings to ocx.toml.

Walks up from the working directory to the nearest `ocx.toml` and fails with exit 64 when there is none; it never creates one (run `ocx init` first). Resolves only the new bindings, carries every existing `ocx.lock` entry forward unchanged, and installs the new packages.

Re-renders the project toolchain into `<project>/.ocx/toolchain/` - or under the `toolchain_dir` root, when one is configured. That directory carries its own `.gitignore`, so `git status` stays clean.

The rendered toolchain is always this machine's, whatever `--platform` names.

Several identifiers may be given at once. They are staged together and committed atomically: if one is invalid, or its name is bound to a different identifier, nothing is written.

`--group` applies to every identifier in the batch, and `--platform` only picks which platform's leaf to fetch - the lock stays host-agnostic.

Each binding is named after the repository basename, so two packages with the same basename collide. Prefix an identifier with `NAME=` to choose the name yourself: `ocx add glab=ocx.sh/gitlab/cli`.

A bare identifier defaults to `:latest`, and the `ocx.toml` entry is written explicitly. A group name and a `NAME` match `^[A-Za-z0-9][A-Za-z0-9._-]*$` and are at most 64 bytes.

Adding a binding the target group already declares with the same identifier leaves `ocx.toml` byte-identical, including when one batch repeats the identifier. Such a binding is re-locked only when `ocx.lock` has no entry for it; an existing pin is never re-resolved, so run `ocx update <name>` to move one.

The packages are downloaded either way, so re-running after a failed download finishes the install.

Each already-declared binding prints `Unchanged: <name> is already added` on stderr. Fails with exit 64 when the binding name is already bound to a different identifier.

Run `ocx remove <name>` and add it again, or `ocx update <name>` to move the pin. The same name in a different group is legal, so a project can carry different versions of one package in different groups.

Fails with exit 65 when `ocx.toml` drifted from `ocx.lock` before this add (run `ocx lock` to reconcile), or exit 78 when a carried entry can no longer be migrated (run `ocx update`). With `required-platforms` set, exits 78 and writes nothing when the new lock misses a build for one of them.

```text
ocx add [OPTIONS] <[NAME=]PACKAGES>...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--group`, `-g` | `GROUP` | Named group to add the bindings to. Defaults to the implicit `[tools]` table when omitted |
| `--no-pull` |  | Skip materialization; resolve against local state only. Materialization is deferred to `ocx pull` or the first `ocx exec` / direnv hit |
| `--no-purge` |  | Leave unlinked packages on disk for `ocx clean`. The default |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |
| `--pull` |  | Materialize resolved packages into the object store, installing on a local miss |
| `--purge` |  | Also delete each package this command unlinks, when nothing else references it |

## `ocx clean` {#clean}

Remove unreferenced objects, stale temp directories and the entry-point directories of other OCX builds.

An object is unreferenced when no candidate or current symlink points to it and no installed package depends on it. A registered project's `ocx.lock` also pins objects, patch companions included.

Projects register in the `$OCX_HOME/projects/` ledger when `ocx lock` or `ocx add` writes a lock file.

Dependencies of a removed package become unreferenced and are collected in the same pass.

The OCX version that a registered project's `ocx.lock` names is kept. While the home holds an OCX version other than the running one, the `launchers/<generation>/` and `deferred/<generation>/` directories of other builds stay; superseded render directories are still removed.

With `--format json`, each item carries `kind`, `status`, `path` and `held_by`. `status` is `deleted`, `would_delete` or `skipped_held`.

A dry run adds a `Held By` column naming the projects that pin an object it keeps.

The rendered project toolchain under `<home>/toolchain/` is derived state that `ocx pull` rewrites from `ocx.lock`; `clean` never collects packages through its links. Every run also removes the consent stamp of any project whose directory no longer exists, and `--dry-run` lists those stamps without removing them.

It also removes the launcher directories other OCX builds wrote, a package's `launchers/<generation>/` and a superseded `shells/default-<hash>/`; this build's generation and the render directories in use stay, and `--dry-run` lists what it would remove.

Do not run `clean` while other OCX commands are running: a concurrent install may reference an object that `clean` is about to remove.

```text
ocx clean [OPTIONS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dry-run` |  | Show what would be removed without actually removing anything |
| `--force` |  | Ignore the project registry and collect all unreferenced packages, including those held by other projects' `ocx.lock` files |

## `ocx env` {#env-root}

Compose and print the toolchain environment.

Reads the in-scope `ocx.toml` + `ocx.lock`, or the global toolchain under `--global`. Defaults to a plain table; `ocx --format json env` emits JSON.

`--shell[=NAME]` is the only eval-safe form.

Under `--global` an unusable toolchain (none configured, or a corrupt or stale lock) exits 0 with an empty environment.

With `--format json` the document also carries `binaries`, `entrypoints` and `integrations` arrays beside `items`, plus an `advisories` array for any deferred package in the composition. A package missing from the object store is installed as part of composition; one with index-listed publishers or a covering `[[trust.policy]]` is signature-verified before it is installed.

Opt out with `OCX_NO_VERIFY`. `--no-pull` skips the install and never contacts the registry: an unmaterialized package is warned about on stderr and omitted, and the exit code stays 0.

`--shell` needs the equals form (`--shell=bash`) so an unquoted positional token cannot inject shell.

```text
ocx env [OPTIONS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ci` | `github (github-actions)\|gitlab (gitlab-ci)` | Write the composed environment into a CI system's persistence channel. Bare `--ci` autodetects the provider and exits 64 when none is found |
| `--env` | `NAME\|KEY[:TYPE[:SEP]]=VALUE` | Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without a value exits 64 |
| `--export-file` | `PATH` | Write the GitLab export to this file instead of stdout |
| `--group`, `-g` | `GROUP` | Restrict to the named group(s) |
| `--lazy-mode` | `never\|always` | Control when a package's content downloads: now, or on first use [env: OCX_LAZY_MODE] |
| `--no-pinned` |  | Compose through the toolchain links instead of digest paths |
| `--no-pull` |  | Skip materialization; resolve against local state only. Materialization is deferred to `ocx pull` or the first `ocx exec` / direnv hit |
| `--pinned` |  | Compose digest paths instead of the toolchain links |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |
| `--pull` |  | Materialize resolved packages into the object store, installing on a local miss |
| `--shell` | `ash\|ksh\|dash (sh)\|bash\|elvish\|fish\|batch (cmd)\|powershell (pwsh)\|zsh\|nushell (nu)` | Target shell for eval-safe export lines. A bare `--shell` autodetects it from `$SHELL` or the parent process and exits 64 when undetectable |
| `--show-patches` |  | Annotate each entry with its origin package or companion identifier |
| `--with` | `IDENTIFIER` | Add a package that `ocx.toml` does not pin to the composed environment |

## `ocx exec` {#exec}

Run a command with the composed environment from the project toolchain.

Loads the nearest `ocx.toml` above the current directory (the walk `--project` describes) and its `ocx.lock`, composes the environment of the selected bindings, and runs the command in it. Only that file's lock is composed.

Inside a nested project, the enclosing project's packages are not part of the child environment. Name that project with `ocx --project <dir> exec`.

Names are binding names from `ocx.toml`, not OCI identifiers; for those use `ocx package exec`.

`--` is mandatory. Optional binding names come before it.

The command and its arguments, at least one token forwarded unchanged, come after it. A missing `--` or an empty command exits 64.

With names, only those bindings must resolve and install. An unrelated binding that ships no build for the target platform (exit 78) does not block the run.

Without names, every binding in scope is composed, except tools whose `platforms` list leaves that platform out.

`--platform` composes the locked builds of another platform. `ocx pull` with the same `--platform` downloads them first, for an offline run.

OCX does not check whether this machine can run them. The rendered toolchain stays this machine's.

A binding missing from the object store is installed during composition, and one with index-listed publishers or a covering `[[trust.policy]]` is signature-verified first (opt out with `OCX_NO_VERIFY`). Entries compose in `-g` selection order after `all` expansion, then alphabetically by binding name within a group.

Later entries are prepended, so the last group listed has its `bin/` searched first on `PATH`.

The command is looked up once, before the child starts. Only the composed packages' own `PATH` contributions are searched, never the ambient `PATH` or the working directory.

A match that is itself an OCX launcher is refused. `--env PATH=...` replaces the composed `PATH` outright; write `--env PATH:path=...` to prepend.

- Alias: `x`

```text
ocx exec [OPTIONS] [NAMES]... -- <ARGV>...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--clean` |  | Start the child from an empty environment holding only the composed variables (plus `SystemRoot` on Windows) |
| `--consent` |  | Record a consent stamp (the default unless OCX_NO_CONSENT is set) |
| `--env` | `NAME\|KEY[:TYPE[:SEP]]=VALUE` | Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without a value exits 64 |
| `--group`, `-g` | `GROUP` | Restrict to the named group(s) |
| `--isolate` |  | Remove every value OCX applied to the calling environment before composing |
| `--lazy-mode` | `never\|always` | Control when a package's content downloads: now, or on first use [env: OCX_LAZY_MODE] |
| `--no-consent` |  | Run without consenting to this project's shell activation [env: OCX_NO_CONSENT] |
| `--no-pinned` |  | Compose through the toolchain links instead of digest paths |
| `--pinned` |  | Compose digest paths instead of the toolchain links |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |
| `--records-dir` | `DIRECTORY` | Directory to write this invocation's execution record into [env: OCX_RECORDS_DIR] [config: records.dir] |
| `--records-name` | `TEMPLATE` | Filename template for the record, e.g. `{time}-{host}-{pid}.json` [env: OCX_RECORDS_NAME] [config: records.name] |
| `--with` | `IDENTIFIER` | Add a package that `ocx.toml` does not pin to the composed environment |

## `ocx export` {#export}

(experimental) Write every package the project lock pins to a directory or archive file.

Reads the digest-pinned `ocx.lock` of the nearest `ocx.toml` (the walk `--project` describes, or `$OCX_HOME/ocx.lock` under `--global`) and writes each pinned platform leaf, its dependencies and, unless `--no-referrers` is given, its signatures, SBOMs and attestations to the `-o` PATH, with a marker. Unlike `ocx pull`, no `-g` selects every group, since the machine that imports the directory cannot ask for more; `--platform` narrows it to the named platforms and leaves out a tool whose `platforms` list admits none of them.

An `index/` is written only to carry the signer list of each package that has one, for the import to check.

`--archive` writes one file instead of a directory, so the export moves as a single file. Exporting into an existing directory adds to it; `--archive` onto an existing directory exits 65, and an existing file is replaced.

Move the directory or file to the other machine and run `ocx import` there.

A missing `ocx.toml` exits 64 and a missing or stale `ocx.lock` exits 78 or 65, as for `ocx exec`. A blob nowhere local under `--offline` exits 81.

A saved and a current signer list that share no signer exit 77.

```text
ocx export [OPTIONS] --output <PATH>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--archive` |  | Write one archive file instead of a directory |
| `--group`, `-g` | `GROUP` | Restrict to the named group(s) |
| `--no-referrers` |  | Leave the signatures, SBOMs and attestations out; an offline import cannot verify them |
| `--output`, `-o` | `PATH` | Where to write the export: a directory, or the archive file with --archive; created when absent |
| `--platform`, `-p` | `PLATFORM` | Export only this platform; repeat for several. Defaults to every platform the lock records |
| `--referrers` |  | Carry the signatures, SBOMs and attestations of each exported manifest (default) |

## `ocx import` {#import}

(experimental) Assemble the project lock's packages from an export directory or archive, offline.

Reads the digest-pinned `ocx.lock` of the nearest `ocx.toml` (the walk `--project` describes, or `$OCX_HOME/ocx.lock` under `--global`) and assembles the locked packages of the selected groups from the directory or archive file `ocx export` wrote (the `PATH` argument), with no registry traffic. Without `-g` that is the default group, as for `ocx pull`; `--platform` defaults to the host platform, and a tool whose `platforms` list leaves it out is skipped.

Then it renders the project toolchain for the host and registers the project, as `ocx pull` does. It changes no tag in the local index.

Signatures are verified from what the export carries. The export's signer list applies only when the home has none.

A missing `ocx.toml` exits 64 and a missing or stale `ocx.lock` exits 78 or 65. A package the export lacks exits 79.

A directory that is not a usable export exits 65, and so does a file that cannot be read as an archive, naming the file passed. A signer the list does not name exits 77, and a listed package without a signature 79.

Under `signatures = "required"`, a home with no list exits 81.

```text
ocx import [OPTIONS] <PATH>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--group`, `-g` | `GROUP` | Restrict to the named group(s) |
| `--platform`, `-p` | `PLATFORM` | Import only this platform; repeat for several. Defaults to the host platform. The project toolchain is rendered for the host either way |

## `ocx init` {#init}

Create a minimal ocx.toml in the current directory.

Writes a non-interactive skeleton - a `#:schema` directive and an empty `[tools]` table - into the directory `--project` or `OCX_PROJECT` selects (else the current directory), or into `$OCX_HOME` under `--global`. Use `ocx add` afterwards, or edit the file directly; comments and declaration order survive every mutation.

If `ocx.toml` (or a symlink at that path) already exists the command exits 64 and overwrites nothing. A `--project` path that does not exist exits 79 rather than being created.

Records a consent stamp for the new project, with an empty source set because there is no lock yet. The next shell prompt in that directory applies it, and the first `ocx add` re-records it.

`--no-consent` skips the stamp (consent later with `ocx shell allow`) and `OCX_NO_CONSENT` makes that the default; the flag outranks the variable.

Under `--global` no stamp is written, since the OCX home toolchain is always consented. `ocx --global add` and its siblings also create the global file, so `ocx --global init` is for scaffolding it ahead of the first binding.

```text
ocx init [OPTIONS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--consent` |  | Record a consent stamp (the default unless OCX_NO_CONSENT is set) |
| `--no-consent` |  | Run without consenting to this project's shell activation [env: OCX_NO_CONSENT] |

## `ocx inspect` {#inspect}

Inspect what the project toolchain resolves to, without installing.

The toolchain counterpart to `ocx package inspect`: the same report and flags, keyed by `ocx.toml` binding instead of raw identifier. It adds the project's composed `env` as an ordered array: `[env]`, then each selected group's `[env]` in `-g` order, then `--env`.

Every declaration is kept, so one key can repeat. Selects the bindings in the requested groups, narrows them to any NAMEs given, and reports each.

Nothing is installed and neither project file is written.

By default each binding lists the platforms `ocx.lock` pins. The report is a pure projection of the two project files: no registry is contacted, no host leaf is chosen, and `-p` is inert.

`--resolve` selects a platform exactly as on `ocx package inspect`.

A cold `--closure` costs one config-blob fetch per selected binding; a warm one works under `--offline`. Needs a current lock: exit 78 when absent, 65 when it no longer matches `ocx.toml`; use `ocx status` for those states.

Under `--resolve`, an unnamed sibling that ships no leaf for this host does not block the report. Under `--resolve` and `--closure`, a tool whose `platforms` list leaves the platform out is omitted, and naming it exits 78.

```text
ocx inspect [OPTIONS] [NAMES]...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--closure` |  | Compute each binding's dependency closure from metadata alone, without installing |
| `--env` | `NAME\|KEY[:TYPE[:SEP]]=VALUE` | Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without a value exits 64 |
| `--group`, `-g` | `GROUP` | Restrict to the named group(s) |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |
| `--resolve` |  | Select this host's leaf and emit its metadata plus the OCI resolution chain |

## `ocx lock` {#lock}

Resolve package tags to digests and write ocx.lock.

Resolves the bindings in the nearest `ocx.toml` to per-platform leaf digests and writes `ocx.lock` beside it. Each lock entry records `declared`, the `ocx.toml` spelling it was resolved from.

Only a binding that is new, or whose spelling or repository changed, is re-resolved. Every other pin is carried forward verbatim, even if a rolling tag has moved upstream.

A lock whose entries all match `ocx.toml` is rewritten byte-identically.

To advance pins whose declaration did not change, use `ocx update`.

With `use-version` in `ocx.toml`, the lock also records the OCX version that the key names.

Each binding records its registry and repository plus a table of every platform the publisher ships, whatever OS the command runs on. A lock committed on Linux is therefore complete for macOS and Windows runners.

The command is transactional: either every binding resolves and the file is rewritten atomically, or nothing is written. With `required-platforms` set, exits 78 and writes nothing when the new lock misses a build for one of them.

When no binding's resolved content changed, `generated_at` is preserved so diffs stay minimal. After a successful write it prints a one-line stderr advisory when `.gitattributes` does not declare `ocx.lock merge=union`.

Re-renders the project toolchain into `<project>/.ocx/toolchain/`, or under the `toolchain_dir` root when one is configured. The `links/<group>/<entry>` tree and the launchers in the `shells/default-<hash>/bin` directory the `active` link names match the lock just written.

That directory carries its own `.gitignore`, so `git status` stays clean. The rendered toolchain is always this machine's, whatever `--platform` names.

```text
ocx lock [OPTIONS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--check` |  | Verify `ocx.lock` is current relative to `ocx.toml` and exit |
| `--no-pull` |  | Skip materialization; resolve against local state only. Materialization is deferred to `ocx pull` or the first `ocx exec` / direnv hit |
| `--no-purge` |  | Leave unlinked packages on disk for `ocx clean`. The default |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |
| `--pull` |  | Materialize resolved packages into the object store, installing on a local miss |
| `--purge` |  | Also delete each package this command unlinks, when nothing else references it |

## `ocx login` {#login}

Authenticate to a registry and persist credentials.

Credentials go to the same `~/.docker/config.json` that `docker login` and `oras login` write, so a credential written by any of the three is readable by the others. The registry defaults to `OCX_DEFAULT_REGISTRY` (`ocx.sh`) when omitted.

Storage tiers, highest priority first: `credHelpers[REGISTRY]` (a per-registry helper), `credsStore` (the global default helper), then a plaintext base64 `auths[REGISTRY].auth` entry, which needs `--allow-insecure-store`.

`--auth-type` is reserved for a future OIDC or browser flow and exits 64 today. Plain HTTP is not a login flag.

The probe uses whatever scheme the rest of the binary would: HTTPS unless the host is named by `[registries.<name>] insecure` or `OCX_INSECURE_REGISTRIES`.

`--format json` reports `registry` and `username`. `registry` is the bare `host[:port]`, so `https://ghcr.io/v1/` reports `ghcr.io`; a value with no parseable `host[:port]` exits 64.

```text
ocx login [OPTIONS] [REGISTRY]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--allow-insecure-store` |  | Allow plaintext fallback to `~/.docker/config.json` `auths` when no native helper is configured. Default: refuse, exit `ConfigError(78)` with install hint |
| `--no-probe` |  | Store the credentials without probing the registry |
| `--password-stdin` |  | Read password/token from stdin. Required in non-interactive contexts |
| `--probe` |  | Probe the registry with the credentials before storing them (default) |
| `--username`, `-u` | `USERNAME` | Username for the registry. Prompted when omitted on a TTY |

## `ocx logout` {#logout}

Remove credentials for a registry.

Exits 0 whether or not the registry was logged in, matching `docker logout`, `oras logout` and `helm registry logout`. A CI cleanup script therefore does not fail when an earlier step already removed the credentials.

The registry defaults to `OCX_DEFAULT_REGISTRY` when omitted.

```text
ocx logout [OPTIONS] [REGISTRY]
```

## `ocx pull` {#pull}

Pre-warm the object store, then render the project toolchain.

Fetches the digest-pinned `ocx.lock` entries of the selected groups into the local object store: the default group without `-g`, every group with `-g all`. Naming bindings narrows the pull to those entries.

A tool whose `platforms` list leaves the target platform out is skipped: one line names the skipped tools, and naming one exits 78. Then it renders the project toolchain into `<project>/.ocx/toolchain/`, or under the `toolchain_dir` root when one is configured.

That is one link per `links/<group>/<entry>`, plus the launchers for the default group in the `shells/default-<hash>/bin` directory the `active` link names. That directory carries its own `.gitignore`, so `git status` stays clean.

This is the primary way a project toolchain is rendered; `--dry-run` reports the delta and writes nothing. The rendered toolchain is always this machine's: `--platform` only chooses which builds are downloaded.

The `candidate` and `current` symlinks are left alone: those move only when you install or select a package.

Every package comes from the digest-pinned `ocx.lock`, never from the index, which makes this the primitive for reproducible CI setups; use `ocx package pull` for OCI identifiers. It never changes the lock's content: re-resolution is `ocx update`, rewriting from the config is `ocx lock`.

After a successful pull it sets the file's modification time.

```text
ocx pull [OPTIONS] [NAMES]...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--consent` |  | Record a consent stamp (the default unless OCX_NO_CONSENT is set) |
| `--dry-run` |  | Preview which locked packages are unchanged vs. would be pulled |
| `--group`, `-g` | `GROUP` | Restrict to the named group(s) |
| `--lazy-mode` | `never\|always` | Control when a package's content downloads: now, or on first use [env: OCX_LAZY_MODE] |
| `--no-consent` |  | Run without consenting to this project's shell activation [env: OCX_NO_CONSENT] |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |

## `ocx remove` {#remove}

Remove one or more package bindings from ocx.toml.

Each argument is a bare binding name (`node`), a name with a tag (`nodejs/node:24`) or a fully-qualified identifier (`ocx.sh/nodejs/node:24`). An identifier is reduced to its repository basename and matched against the `ocx.toml` map key.

The tag and registry only locate the entry. A binding added under an explicit name (`ocx add glab=...`) is matched only by that name.

Fails with exit 79 when an argument matches no binding; the removals are staged together, so `ocx.toml` is left unchanged. With `required-platforms` set, exits 78 and writes nothing when the new lock misses a build for one of them.

When one name appears in more than one group (for example in `[tools]` and `[group.ci]`), the command cannot tell which to drop and exits 64. Pass `--group` to name the target.

Drops each binding from `ocx.lock` as well. Then it re-renders the project toolchain into `<project>/.ocx/toolchain/`, or under the `toolchain_dir` root when one is configured.

The removed tools leave the `links/<group>/<entry>` tree and the launchers in the `shells/default-<hash>/bin` directory the `active` link names. That directory carries its own `.gitignore`, so `git status` stays clean.

Only the reference is removed; `ocx clean`, or `--purge` right away, deletes a package nothing else references.

- Alias: `rm`

```text
ocx remove [OPTIONS] <BINDINGS>...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--group`, `-g` | `GROUP` | Target a specific group. Use `default` to target the implicit `[tools]` table, or a named group (e.g. `ci`) to target `[group.ci]`. Without this flag, all groups are searched; if the binding appears in more than one group an error is returned |
| `--no-purge` |  | Leave unlinked packages on disk for `ocx clean`. The default |
| `--purge` |  | Also delete each package this command unlinks, when nothing else references it |

## `ocx status` {#status}

Show what ocx.toml and ocx.lock declare, without resolving anything.

Offline and read-only: no registry is contacted, no package metadata is read, and in the JSON report only `skipped` depends on the host. No relative `path` value is anchored to the project root.

It answers on projects other commands refuse. A missing `ocx.lock` (exit 78 for `ocx pull` and `ocx exec`), a drifted one (exit 65) and an unparseable one are reported as payload, and the command still exits 0.

There is no `-g` and no NAME argument: the report is a keyed object a caller narrows itself. `--offline` is accepted and inert.

Plain output marks a binding only where something needs attention: `not locked`, `not locked for this platform`, `ambiguous for this platform`, `skipped on this platform` or `orphaned in ocx.lock`. Group headings appear once the project declares more than one group.

The JSON report carries `lock` (with `current`, one of `current`, `stale` or `no_lock`, and `declaration_hash`), `groups.<name>.tools` (each with `skipped`) and `package_settings`; the published reports schema describes it.

For what the declarations resolve to on this host, use `ocx inspect`.

```text
ocx status [OPTIONS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--verbose`, `-v` |  | Show each binding's host digest and locked platform count |

## `ocx update` {#update}

Re-resolve declared tags against the registry; the default group or a subset.

Resolves declared tags live against the registry by default (the root `--remote` flag is redundant here, but accepted). It records the result in `ocx.lock` only and never modifies the local index tag snapshot.

A rolling tag (`:latest`, `:3`) advances to wherever it points today.

Under `--frozen`, resolution is capped at the local index (a tag the local index lacks exits 81); `--offline` forbids network access. Without `-g` only the default group is re-resolved; `-g ci` selects a group and `-g all` every group.

Binding names narrow the selection further: `ocx update ripgrep` advances one binding. A group tool declared `{ from = "default" }` moves with its source: both land on the same pin.

A scoped update needs an existing `ocx.lock` (exit 78), refuses a drifted `ocx.toml` (exit 65), and rejects an unknown group or name (exit 64). A bare update re-resolves the default group; when `ocx.toml` drifted it also re-resolves the bindings whose declaration changed, and other groups keep their pins.

A bare update on a missing lock resolves every group, and an unchanged result rewrites the lock byte-identically. Only the packages whose pin changed are downloaded.

With `use-version` in `ocx.toml`, a bare update also moves the OCX version that `ocx.lock` records. `--no-self` leaves it, `--self` moves it and no tool, and `-g` or binding names leave it alone unless `--self` is given.

The command is transactional: any resolution failure writes nothing. With `required-platforms` set, exits 78 and writes nothing when the new lock misses a build for one of them.

It moves only what a declared tag points to and never edits the declaration; to move the tag itself, use `ocx upgrade`.

`--format json` emits `changes`, `unchanged`, `metadata_changed` and, with `use-version`, `ocx`; `--verbose` lists one row per platform. See https://ocx.sh/docs/guides/update-tools/#project-update-report.

Because it holds both the old lock and the new one, it reports what moved. A table lists the bindings whose pull identifier changed.

Those that held still are summarized behind a hint line unless `--verbose` lists them too. Unlike `ocx lock`, which re-resolves only the bindings whose `ocx.toml` entry changed, `ocx update` consults the registry every time.

Re-renders the project toolchain into `<project>/.ocx/toolchain/`, or under the `toolchain_dir` root when one is configured. The `links/<group>/<entry>` tree and the launchers in the `shells/default-<hash>/bin` directory the `active` link names follow the advanced lock.

That directory carries its own `.gitignore`, so `git status` stays clean. The rendered toolchain is always this machine's, whatever `--platform` names.

```text
ocx update [OPTIONS] [NAMES]...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--check` |  | Verify the candidate lock would match the predecessor and exit; exits 88 when a pin would change |
| `--group`, `-g` | `GROUP` | Advance every binding in the named group(s); freeze the rest |
| `--no-pull` |  | Skip materialization; resolve against local state only. Materialization is deferred to `ocx pull` or the first `ocx exec` / direnv hit |
| `--no-purge` |  | Leave unlinked packages on disk for `ocx clean`. The default |
| `--no-self` |  | Move the tools only; the OCX version stays |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |
| `--pull` |  | Materialize resolved packages into the object store, installing on a local miss |
| `--purge` |  | Also delete each package this command unlinks, when nothing else references it |
| `--self` |  | Move only the OCX version that `use-version` names |
| `--verbose`, `-v` |  | List the bindings that did not move as well as the ones that did |

## `ocx upgrade` {#upgrade}

Move declared tags in ocx.toml to the newest published release.

`ocx update` moves the lock to where a tag points now; `ocx upgrade` moves the tag itself. A binding keeps its variant and precision and stays within its major: `astral-sh/python-build-standalone:3.13` moves to `3.14`, and `nodejs/node:24.21` stays on the 24 line until `--major` lets it cross to `26`.

A newer major is listed as a hint either way. A binding that cannot move is left alone and reported with one reason: `digest_pinned`, `latest`, `not_a_version`, `prerelease_or_build` or `up_to_date`.

The retagged bindings are then re-locked and the project toolchain re-rendered, as `ocx update` does.

Without `-g` only the default group is considered; `-g ci` selects a group and `-g all` every group. Binding names narrow the selection.

`--check` writes nothing and exits 88 when a tag would move.

With `use-version` in `ocx.toml`, a bare upgrade also moves that tag by the same rules, and the newer OCX writes the lock. `--no-self` leaves it, `--self` moves it and no tool, and `-g` or binding names leave it alone unless `--self` is given.

Needs an existing `ocx.lock` (exit 78), refuses a drifted `ocx.toml` (exit 65), rejects an unknown group or name (exit 64), and is refused under `--frozen` or `--offline` (exit 81). With `required-platforms` set, exits 78 and writes nothing when the new lock misses a build for one of them.

Each binding keeps its variant: a `debug-3.28` binding considers only `debug-*` tags, and the new tag must be strictly newer than the declared one. A binding that cannot move is a report row with its reason, never an error.

Comments and formatting in `ocx.toml` survive the edit. Tag listings come from the registry every time and never touch the local index.

Only the retagged bindings are re-resolved and every other pin carries forward. When nothing would move, neither file is written.

After writing, the new pins are materialized for the host platform, as `ocx update` does.

```text
ocx upgrade [OPTIONS] [NAMES]...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--check` |  | Report the tags that would move and exit without writing |
| `--group`, `-g` | `GROUP` | Upgrade every binding in the named group(s); leave the rest |
| `--major` |  | Allow a tag to move to a newer major version |
| `--no-purge` |  | Leave unlinked packages on disk for `ocx clean`. The default |
| `--no-self` |  | Move the tools only; `use-version` stays |
| `--purge` |  | Also delete each package this command unlinks, when nothing else references it |
| `--self` |  | Move only `use-version`, the OCX version of the project |
| `--verbose`, `-v` |  | List the bindings that were left alone as well as the ones that moved |

## `ocx vendor` {#vendor}

(experimental) Write the project's tools, entry points and a manifest to a relocatable directory.

Reads the digest-pinned `ocx.lock` of the nearest `ocx.toml` and writes the selected tools' packages, one launcher per exposed name and `manifest.json` to DIR. The directory runs from wherever it is moved; nothing in it names this machine.

`-g` and NAME select as for `ocx exec`; `--platform` names the target and defaults to the host. A tool whose `platforms` list leaves that platform out is not vendored; any other tool with no build for it exits 78 before anything is downloaded.

`--link-mode` (keep, copy or skip; default keep) sets how symbolic and hard links in package content are written; `--symlink-mode` and `--hardlink-mode` override it per kind. `--manifest-only` writes `manifest.json` alone and cannot be combined with a link flag (exit 64).

DIR must be absent or empty, else the command exits 64 and writes nothing. A missing `-o` exits 64.

```text
ocx vendor [OPTIONS] --output <PATH> [NAMES]...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--group`, `-g` | `GROUP` | Restrict to the named group(s) |
| `--hardlink-mode` | `keep\|copy\|skip` | Mode for hard links; overrides `--link-mode` |
| `--link-mode` | `keep\|copy\|skip` | How links are written: keep, copy or skip. Default: keep |
| `--manifest-only` |  | Write `manifest.json` only: no package content and no launcher |
| `--no-vendor-patches` |  | Write the packages as published, without site patches |
| `--output`, `-o` | `PATH` | Directory to write; absent or empty |
| `--platform`, `-p` | `PLATFORM` | Target platform to resolve packages against |
| `--symlink-mode` | `keep\|copy\|skip` | Mode for symbolic links; overrides `--link-mode` |
| `--vendor-patches` |  | Apply site patches to the vendored packages [env: OCX_VENDOR_PATCHES] |

## `ocx version` {#version}

Print the version of OCX.

Without flags it prints a bare `major.minor.patch` string for scripts. `--verbose` prints a multi-line build provenance summary.

JSON output always carries the populated subset of provenance fields, whether or not `--verbose` is given.

```text
ocx version [OPTIONS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--verbose`, `-v` |  | Emit enriched build provenance - commit, dirty flag, build time, target, rustc, CI run URL. JSON output always includes the populated subset; this flag only affects plain text |
