---
paths:
  - crates/ocx_cli/src/command/**
---

# OCX CLI Commands — Quick Reference

> **Authority:** `.claude/artifacts/handshake_toolchain_cli.md` (signed 2026-05-16). Commands under **Deleted** in "Deleted vs Deprecated Commands" do NOT exist; older ADR/rule descriptions of them are superseded. Never implement them.

Index of all `ocx` CLI commands. Per-command user docs are generated from clap help into `website/src/content/docs/reference/command-line/` (`task website:reference:generate`; never hand-edit). Code: `crates/ocx_cli/src/command/`.

---

## Layering: Toolchain-Tier vs OCI-Tier

Two tiers. The split is firm.

| Tier | Commands | Input | Consults `ocx.toml`? |
|------|----------|-------|----------------------|
| **Toolchain-tier** | `add`, `remove`, `lock`, `update`, `upgrade`, `exec`, `env`, `status`, `inspect` | Binding names / OCI id (add) | **Yes** (or `$OCX_HOME/ocx.toml` under `--global`) |
| **OCI-tier** (`ocx package`) | `install`, `uninstall`, `select`, `deselect`, `exec`, `env`, `which`, `deps` | OCI identifiers | **Never** |
| **Bootstrap / mixed** | `init`, `direnv init`, `direnv export`, `about`, `version`, `shell completion`, `shell state`, `shell allow`, `shell revoke` | Varies | — |
| **Low-level registry** | `package pull`, `package push`, `package copy`, `package prune`, `package description push`, `package description pull`, `package create`, `package receipt`, `index update/sync/list/catalog`, `login`, `logout` | OCI identifiers | Never |
| **Low-level local store** | `clean`, `launcher exec` | OCI identifiers | Never |

**Layer purity:** `ocx exec` = toolchain-tier (binding names); `ocx package exec` = OCI-tier (identifiers); both carry visible alias `x`. `ocx env` = toolchain-tier; `ocx package env` = OCI-tier. No command switches contract on CWD.

---

## Global Flags (all commands)

`--global` is a root flag: **before** the subcommand name (peer of `--project`), never after. `--config` and `-l/--log-level` are root-only too; `--format`, `--json`, `--offline`, `--remote`, `--frozen`, `--quiet` and `--color` are accepted before or after the subcommand.

| Flag | Env Var | Default | Purpose |
|------|---------|---------|---------|
| `--color auto\|always\|never` | `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE` | auto | ANSI color output control |
| `--remote` | `OCX_REMOTE` | false | Route mutable lookups to remote registry |
| `--offline` | `OCX_OFFLINE` | false | Disable all network access |
| `--format plain\|json` | — | plain (all commands, no exceptions) | Output format; `--json` is shorthand for `--format json`; accepted before or after the subcommand |
| `--index PATH` | `OCX_INDEX` | — | Override local index directory |
| `--blob-dir PATH` (repeatable) | `OCX_BLOB_DIR` (path list), `[blobs] dirs` | — | Read-only blob directories, searched in order: home, blob directories, blob cache, network. The winning tier (flags, env, config) replaces the others whole |
| `--blob-cache-dir PATH` | `OCX_BLOB_CACHE_DIR`, `[blobs] cache_dir` | — | The one writable blob cache; fetched blobs are copied in, `ocx clean` never prunes it |
| `-l/--log-level` | — | — | Tracing level |
| `--global` | (none) | false | Select `$OCX_HOME/ocx.toml` toolchain tier; affects toolchain-tier commands `add`/`remove`/`lock`/`update`/`pull`/`exec`/`env` (plus `patch freeze`, which reads `context.global()`); mutually exclusive with `--project` |

## Toolchain-Tier: `--global` vs Project

See `subsystem-cli.md` § Cross-Cutting: `--global` Toolchain Tier (root flag, precedence, `--project` conflict exit 64, no `ocx package <verb> --global`).

---

## Command Summary

**A new visible top-level verb ships with a `@pytest.mark.smoke` acceptance test that invokes it, and a `command` marker on its module** — `test/lint/test_smoke_coverage.py` reds every verb of `pub enum Command` without a smoke test (`subsystem-tests.md` § Smoke Tier and Guards), and `task test:rows:check` (T0) reds a command file or module the coverage guard's marker/glob table does not reach (`subsystem-tests.md` § Verification tiers) — and `test/SUITE_FLOOR` rises in the same commit.

### Toolchain-Tier Commands

| Command | Purpose | Key Flags |
|---------|---------|-----------|
| `add IDENTIFIER...` | Append one or more bindings to `ocx.toml`, update lock, install (staged atomically) | `-g/--group`, `--pull/--no-pull` |
| `init` | Create minimal `ocx.toml` in current directory | — |
| `remove IDENTIFIER...` (visible alias `rm`) | Drop one or more bindings from `ocx.toml`, rewrite lock (fail-fast, all-or-nothing) | — |
| `lock` | Reconcile `ocx.lock` per binding: each v4 lock entry records the `declared` identifier it resolved from; only bindings whose effective `ocx.toml` declaration is new or changed re-resolve (against the local index); every other pin carries forward, even a moved tag. Groups ignored — every group written. A v3 lock re-resolves in full | `-g/--group`, `--pull/--no-pull` |
| `update [-g GROUP]... [NAME...]` | Re-resolve advisory tags in lock against the LIVE registry by default (update-family verb: writes `ocx.lock` only, never tag pointers; `--remote` redundant-but-accepted; `--frozen` caps at snapshot, unknown tag exit 81). Default group (no `-g`; `-g all` = every group; missing or drifted lock re-resolves everything), or a scoped subset by name/group (`resolve_lock_touched`: named bindings re-resolve, rest carried forward verbatim; scoped needs a predecessor lock, exit 78 if absent; refuses drifted `ocx.toml`, exit 65; unknown group/name, exit 64). ADR `adr_toolchain_update_family.md` | `-g/--group`, `--check`, `--pull/--no-pull`, `-v/--verbose` (plain rendering only — lists bindings that held still; `--format json` unaffected) |
| `upgrade [-g GROUP]... [NAME...]` | Move declared tags in `ocx.toml` to the newest published release (`update` moves the lock to where a tag points now; `upgrade` moves the tag). Same variant and precision, within the current major unless `--major`; digest-pinned, `latest`, non-version and prerelease/build tags are report rows with a reason (`digest_pinned`, `latest`, `not_a_version`, `prerelease_or_build`, `up_to_date`), never errors. Live tag listings; write path = `retag_binding_in_memory` through `MutationGuard`, `resolve_lock_touched` over the retagged bindings, commit, consent stamp, `materialize_lock`. Nothing to move → no resolve, no write. Guards as `update`: no lock exit 78, drifted `ocx.toml` exit 65, unknown group/name exit 64, `--frozen`/`--offline` exit 81. Report = `UpgradeReport` embedding `UpdateReport` | `-g/--group`, `--check` (exit 88 when a tag would move, writes nothing), `--major`, `-v/--verbose` (plain rendering only) |
| `exec [-g GROUP]... [NAME...] -- ARGV...` (visible alias `x`) | Spawn child with composed toolchain env. No `--self`: the self view is package vocabulary and drops a package's own `launchers/<generation>/` from `PATH`, a strictly worse toolchain. `--pinned`/`--no-pinned` = CLI tier of the `pinned` ladder (`subsystem-cli.md` "Toolchain Activation") | `-g/--group`, `--isolate` (revert every value ocx applied to the calling environment, then compose), `--clean` (empty environment, composed variables only), `--env`, `--with ID` (repeatable; layers a package for one run, overrides a project binding of the same repository), `--pinned/--no-pinned`. An explicit `exec` always composes what it was asked for, whatever is already loaded |
| `env [--shell[=NAME]] [--ci[=PROVIDER]] [--pinned \| --no-pinned]` | Composed toolchain env; output via root `--format` (default plain); `--shell[=NAME]` = eval-safe; `--ci` = CI sink (later step); installs on miss by default (`--no-pull` → offline local probe; missing tool → stderr warn + omit, exit 0); JSON also carries `binaries`/`entrypoints`/`integrations` admitted-claim attribution arrays — `integrations` = payload-carrying `{namespace, package, payload}`, one row per (package, namespace) pair, never merged (none of these in `--shell`/`--ci` output). `--pinned`/`--no-pinned` = CLI tier of the `pinned` ladder, as `exec` | `-g/--group`, `--env`, `--with ID`, `--shell[=NAME]`, `--ci[=PROVIDER]`, `--export-file`, `--pull/--no-pull`, `--pinned/--no-pinned` |
| `pull [NAME...]` | Pre-warm package store from `ocx.lock` for the default group (bare), `-g GROUP`/`-g all` selecting more, or the named bindings `NAME...` only; re-saves lock to advance mtime for direnv re-fire (skipped under `--dry-run`). **Also renders the toolchain home** (C-045): `shells/default-<16 hex>/bin` launchers (kind `toolchain`, reached as `active/bin`) for the default group, `links/<group>/<entry>` links for the default group only on a bare pull; `-g` chooses groups pulled and rendered (the one command whose `-g` narrows the render). `add`, `update`, `upgrade`, `lock` download only the lock entries whose pin they changed (no group rule); lazy mode decides full vs prepare per tool. A render outcome is never `pull`'s exit code: a skip warns on stderr, the command still reports its pull result. `--dry-run` reports the render delta and heals nothing. Declares no `--pinned` (RUL-72) | `--dry-run`, `-g/--group`, `-p/--platform`, `--lazy-mode` |
| `shell [-g GROUP]... [--with ID]...` | Open the user's shell inside the project environment composed like `exec` (a pinned session). Records activation consent like `exec`; `--no-consent` opts out. Spawned-shell rc files may re-prepend `PATH`; `ocx exec -- cmd` is the hermetic form | `-g/--group`, `--with`, `--env`, `--pinned/--no-pinned`, `--no-consent` |
| `status` | Report what `ocx.toml` + `ocx.lock` declare; no resolution, no network, no flock, no staleness gate. Missing / stale / unparseable lock are all payload with exit 0 — it answers on a project the others refuse. Full per-platform digest map (no host-leaf selection), per-scope `[env]` verbatim (relative `path` values NOT anchored), `[package.*]`, both declaration hashes. Absence-as-signal per binding: no `platforms` = unlocked, no `declared` = orphaned. NO selectors by design | — |
| `vendor -o DIR [-p PLATFORM] [-g GROUP]... [--manifest-only] [--link-mode keep|copy|skip] [--symlink-mode MODE] [--hardlink-mode MODE] [NAME...]` | Write a toolchain selection to a relocatable directory: `manifest.json`, packages, direct launchers; report root `VendorReport`. Selection grammar of `exec` |
| `export -o PATH [--archive] [-g GROUP]... [-p PLATFORM]... [--referrers\|--no-referrers]` | Toolchain-tier `package export`: exports the blobs the `ocx.lock` pins name (`blobs/` and the marker, no `index/`); report root `export` | `-o`, `--archive`, `-g/--group`, `-p`, `--referrers/--no-referrers` |
| `import PATH [-g GROUP]... [-p PLATFORM]...` | Toolchain-tier `package import` for the locked packages (`PATH` a directory, or an archive file); report root `import` | `-g/--group`, `-p` |
| `inspect [-g GROUP]... [NAME...]` | Toolchain-tier `ocx package inspect`: identical envelope + `--resolve`/`--closure`/`--env`, keyed by binding, plus the project's composed `env` array in application order. Read-only. **Default mode resolves nothing** — each binding lists the platform candidates `ocx.lock` pins for it (no registry, no host-leaf selection, `-p` inert, no entry-level `pinned_*`, no candidate `media_type`/`size`); `--resolve` selects the host leaf as on the OCI tier. `identifier` = the `ocx.toml` declaration verbatim, tag included (the lock's bare `repository` would drop it). Needs a current lock (78 / 65) — a moving tag would make the answer depend on the moment. `--closure` reports cross-tool collisions pre-install; non-empty conflicts exit 65 | `-g/--group`, `-p/--platform`, `--resolve`, `--closure`, `--env` |

### OCI-Tier Commands (`ocx package`)

| Command | Purpose | Key Flags |
|---------|---------|-----------|
| `package announce <NAMESPACE>/<NAME>` | Observe an owner-curated tag set and publish the rebuilt entry into the index — write locally (`--output`), or open/update a pull request (GitHub) or merge request (GitLab) from a fork (`--fork`) or from a branch on the index repo itself (neither flag; needs push access, verified up front, exit 80 naming repo + permission). Coordinates are `[HOST/]NAMESPACE/PROJECT` — host selects a self-hosted instance (GHES `/api/v3`, GitLab `/api/v4`), namespace may nest (GitLab groups; GitHub refuses nesting). Forge inferred for github.com/gitlab.com/no-host, `--forge` REQUIRED for a self-hosted host (never probed — a wrong guess sends the credential to the wrong API), exit 64. `--transport git` writes over a temporary clone instead of the REST API (GitLab only), and a forge capability that transport needs but the credential lacks exits 82 (`forge_capability_unavailable`) or, for a publisher missing from the job-token allowlist, 77. The package is a **positional**. Observation is canonical (`ReadAddressing::Canonical`, never a `[mirrors]` entry) and covers only the tags given: the `--tags` list, the `--tags-file` lines, the registry listing under `--tags-from-registry`, every row under `--refresh`; a row not given is carried verbatim in committed order. A given tag answering `MANIFEST_UNKNOWN` has its row removed when the row is ephemeral or was named (`--tags`, `--tags-file`); a durable row reached by `--refresh`/`--tags-from-registry` stays and is listed in `durable_missing` (exit 0); no row is 79. `--ephemeral` marks only the rows the run adds (immutable marker; 64 with `--refresh`). An empty `--tags-file` is a no-op exit 0. The report gains `removed` and `durable_missing` | `<NAMESPACE>/<NAME>` (positional, required), `--tags`/`--tags-file`/`--tags-from-registry`/`--refresh`, `--ephemeral`, `--output`/`--fork` (both optional), `--index-repo`, `--forge github\|gitlab`, `--transport api\|git`, `--yank`/`--unyank`/`--yank-reason` |
| `package claim <NAMESPACE>/<PACKAGE>` | Claim ONE package before its first `package announce` — the claimed unit is the package root `p/<ns>/<pkg>.json`, never the namespace prefix, so every package needs its own claim run: render the index entry, resolve the owners it records, and open a pull or merge request against the index repo — or write it locally with `--output`. Owners default to the CI environment's user variables, else the identity behind the credential; `--owner` replaces that list rather than adding to it, and a bot identity is refused at 64. A re-claim adds the caller's owners (union by forge id) and reports `updated`, or `unchanged` with nothing to add; refuses with 65 only on `RootNameMismatch` / `RepositoryMismatch`. Every claim writes the `__ocx.desc` description (readme + logo blobs), and a re-claim refreshes it. `--transport git` writes over a temporary clone instead of the REST API (GitLab only; refused on GitHub, with `--fork` and with `--output`, each 64), and a forge capability the transport needs but the credential lacks exits 82 (`forge_capability_unavailable`) or, for a publisher missing from the job-token allowlist, 77. Argv refusals, all 64: `--output` ⟂ `--fork`; `--fork` must name the same host as `--index-repo`; `--forge` REQUIRED for a self-hosted host (never probed — a wrong guess sends the credential to the wrong API) and GitHub refuses a nested namespace; `--upstream-repository-url` must be an `http`/`https` URL with **no embedded credentials**, since it reaches the committed root verbatim and a forwarded `CI_REPOSITORY_URL` would publish its job token (the refusal names the flag and the rule, never the value) | `--repository` (required), `--owner` (repeatable, `LOGIN` or `LOGIN:ID`), `--upstream-org`/`--upstream-repository-url`/`--upstream-disclaimer`, `--index-repo`, `--forge github\|gitlab`, `--transport api\|git`, `--fork`, `--output` |
| `package cascade check <id>...` | Diff each identifier's observed registry tag graph (plus, for a logical `ocx.sh/…` identifier, the live public index root) against the fold-expected cascade state computed from every published concrete version; read-only, Pull-only auth, never writes. Exit 0 clean, 88 on any finding (including index staleness), 64 on a usage error (digest-pinned identifier, a non-version scope tag) | — |
| `package cascade repair [--dry-run] [--tags-file PATH] <id>...` | Recompute and PUT the whole alias index for every tag the fold disagrees with — batched, concurrent writes, preflighted against missing child manifests. `--dry-run` previews the same plan with zero registry writes. Exit 0 once every attempted registry write succeeded (remaining index staleness is `announce`'s job, not a failure here); 88 when a finding remains after the run, 65 when one cannot be repaired (including an alias refused for lacking new content); 64 usage | `--dry-run`, `--tags-file` |
| `package install PKGS...` | Download and install packages (no `ocx.toml` touched) | `-s/--select`, `-p/--platform` |
| `package uninstall PKGS...` | Remove candidate symlink | `-d/--deselect`, `--purge` |
| `package select PKGS...` | Set `current` symlink | `-p` |
| `package deselect PKGS...` | Remove `current` symlink | — |
| `package exec PKGS... -- CMD` (visible alias `x`) | Run command with package env (hermetic); `--rm` collects each composed package afterwards unless an install symlink, a project or global `ocx.lock` pin, or a site-patch companion still holds it (reachability decides, never "did this run pull it") — stderr only, child exit code never overridden | `--clean`, `-p`, `--self`, `--env`, `--rm` |
| `package env PKGS... [--shell[=NAME]] [--ci[=PROVIDER]]` | Per-package composed env; output via root `--format` (default plain); `--shell[=NAME]` = eval-safe; `--ci` = CI sink (later-step); JSON also carries `binaries`/`entrypoints`/`integrations` admitted-claim attribution arrays — `binaries`/`entrypoints` are `{name, package}`, `integrations` is `{namespace, package, payload}` (one row per (package, namespace) pair, never merged, always `[]` under `--self`); `package` = canonical resolved identifier, possibly tagless digest-pinned; never in `--shell`/`--ci` output; plain mode gets a hint line | `--shell[=NAME]`, `--ci[=PROVIDER]`, `--export-file`, `--self`, `--env` |
| `package pull PKGS...` | Download to object store only | `-p` |
| `package prune <PACKAGE> [TAG]...` | Delete registry tags, guarded by the index: explicit TAGs, or `--prerelease` selects every build of one pre-release plus its rolling tag (`--keep-builds N` keeps the newest N and the rolling tag). For a namespace with an index, reads the package root from the configured index URL (never a `[mirrors]` entry, uncached) to locate the repository (SSRF-guarded pointer, 78) and refuses the whole run before any DELETE if a tag is durable (81) or not yet in the index (75); no index without `--force` is 81, `--offline` is 81. DELETE + confirming GET are canonical-only; 82 (`registry_delete_unsupported`) when the registry refuses tag DELETE. Never writes the index; `--tags-file` appends the gone tags for `package announce --tags-file` | `--prerelease`, `--keep-builds`, `--force`, `--tags-file`, `--dry-run` |
| `package receipt BUNDLE` | Print the build receipt `create` wrote beside a bundle (`platform`/`identifier`, each key absent when not recorded) via root `--format`; 79 when absent, 65 when malformed | — |
| `package create PATH` | Bundle directory into archive; `--bin-scan`/`--no-bin-scan` fill or verify the `binaries` claim. `PATH` may be an archive instead of a directory under `--extract` | `-o`, `-m`, `--compression-level`, `-j`, `--force`, `--bin-scan`/`--no-bin-scan`, `--extract`, `--strip-components N` (implies `--extract`; an extraction that yields nothing is exit 65) |
| `package push -i ID LAYERS...` | Publish archive to registry; writes `org.opencontainers.image.version` on the platform manifest by default (primary tag, variant stripped), `--no-default-annotations` opts out | `-i`, `--cascade`, `-n`, `-m`, `-p`, `--no-default-annotations`, `--build-timestamp`, `--ci-annotations[=github\|gitlab]` (derive `image.source`/`.revision`/`.created`/`.version` from the CI env onto every index the push writes; bare = autodetect, exit 64 when undetectable; `.version` strips the variant prefix and is absent, not an error, for a non-version tag; `created` always stamped, the other three absent when their variable is unset/blank; explicit `--annotation` wins), `--default` (boolean — let the pushed tag's own variant also own the bare version track; index write only, no re-upload; cascades the bare track under `--cascade`; a tag with no variant is a usage error, exit 64, not a silent no-op), `--keep-tag/--no-keep-tag` (default on — pushes `__ocx.keep.<algorithm>-<hex>` per platform manifest, registry-side deletion safety net, skipped when the tag would exceed 128 chars; `index.ocx.sh` ignores it), `--tags-file` (append pushed + cascade tags to a scratch file `package announce --tags-file` can consume), `--sign` (sign each pushed platform manifest inline, never the index — keyless default, `--key` for a key pair), `--sbom PATH` (attest a CycloneDX SBOM against the pushed digest), `--signature-format bundle\|simplesigning\|both` and `--key`/`--rekor-upload`/`--no-rekor-upload` (apply to both `--sign` and `--sbom`'s inline signing; usage error exit 64 without either) |
| `package export -o PATH [--archive] [-p PLATFORM]... [--referrers\|--no-referrers] PKGS...` | Write packages and their closure to an export directory (`index/` + `blobs/` in home layouts, `ocx-export.json` marker), or with `--archive` to one archive file; report root `export`. Errors: `export_not_found` (79), `export_dir_invalid` (65) | `-o`, `--archive`, `-p`, `--referrers/--no-referrers` |
| `package import PATH [-p PLATFORM]... [PKGS...]` | Load an export (directory, or an archive file) into the home; no names never moves an existing pin, naming a package lets its pins move; report root `import`. Errors: `export_not_found` (79), `export_dir_invalid` (65), `blob_dir_not_found` (79) | `-p` |
| `package vendor -o DIR [-p PLATFORM] [--manifest-only] [--link-mode keep|copy|skip] [--symlink-mode MODE] [--hardlink-mode MODE] PKGS...` | OCI-tier `vendor`: same directory and report from package identifiers |
| `package copy SOURCE` | Promote a published package to another registry/repository. Leaf manifests + blobs + referrers copied verbatim (digest preserved, so signatures and lock pins survive); the target index is merged **per platform**, never byte-copied; rolling tags recomputed against the **target**. Per-platform report rows: `added`/`unchanged`/`replaced`/`kept (not in source)` | `--to` (host rewrite) \| `-i/--identifier` (mutually exclusive; required for a digest source), `-p/--platform` (filter for a tag source, **required declaration** for a digest source), `--cascade`, `--keep-tag`/`--no-keep-tag` (default on), `--referrers`/`--no-referrers` (default on; exit 82 (`referrers_unsupported`) without the Referrers API), `--with-description`, `--annotation`, `--dry-run` |
| `package description push ID` | Push description metadata; `--from SOURCE` copies another repository's description wholesale (replace, not merge; mutually exclusive with the field flags) | `--from`, `--readme`, `--logo`, `--title`, `--description`, `--keywords` |
| `package inspect PKGS...` | Inspect each reference (candidates / metadata+layers / resolution); `--closure` adds a metadata-only dependency closure OBJECT without installing — `closure.deps` (transitive dependencies in transitive-closure order, root excluded, each with `effective_visibility` + tri-state `binaries` + `entrypoints` + declared `integrations` namespace keys (`Vec<String>`, no payload) + own `dependencies`), `closure.surface.{interface,private}` (the two symmetric projections: binaries/entrypoints `{name, package}` + env `{key, type, package}` value-omitted + integrations `{name, package}` (`name` = namespace, no payload; interface surface only — `private.integrations` is always `[]`) + `binaries_complete`; public entries cross both axes), and `closure.conflicts`. Read-only inspect never grows the local index (writes content to the GC-able blob cache only). Keyed object for multiple | `--resolve`, `--closure`, `-p` |
| `package description pull PKGS...` | Display description metadata; keyed object for multiple | `--save-readme`, `--save-logo` (single package only) |
| `package sign IDENTIFIER` | Sigstore sign via OCI Referrers, keyless by default | `-p/--platform` (optional — narrows into one platform of an index; error when the resolved object isn't one), `--fulcio-url`, `--rekor-url`, `--identity-token-file`, `--identity-token-stdin`, `--no-tty`, `--no-cache`, `--signature-format bundle\|simplesigning\|both`, `--key` (keyless default; `awskms`/`gcpkms`/`azurekms`/`hashivault`/`k8s` recognized+refused exit 82 (`unsupported_key_backend`); unparseable exit 64), `--rekor-upload`/`--no-rekor-upload` (keyless always on, `--no-rekor-upload` there is exit 64; `--key` off by default), `--tags`/`--tags-file` (sweep indices instead of one reference; mutually exclusive with `-p`) |
| `package verify IDENTIFIER` | Sigstore verify via OCI Referrers, keyless by default | `-p/--platform` (optional — narrows into one platform of an index; error when the resolved object isn't one), `--certificate-identity` / `--certificate-oidc-issuer` (optional-when-a-`[trust.policy]`-matches; **both-or-neither**, one alone → exit 64), `--sigstore-trusted-root`, `--rekor-url`, `--offline`, `--no-cache` |
| `package attest --predicate FILE --type TYPE IDENTIFIER` | Attach a signed in-toto attestation (SBOM/provenance) as a cosign-bundle referrer, keyless by default | `--predicate` (required), `--type` (required; cyclonedx/spdx/spdxjson/slsaprovenance1/URI), `-p/--platform` (optional, same narrowing-modifier contract as `sign`), `--fulcio-url`, `--rekor-url`, `--identity-token-file`, `--identity-token-stdin`, `--no-tty`, `--no-cache`, `--signature-format bundle\|simplesigning\|both`, `--key`, `--rekor-upload`/`--no-rekor-upload` (same defaults and exit codes as `sign`), `--tags`/`--tags-file` (sweep indices; mutually exclusive with `-p`) |
| `package sbom IDENTIFIER` | List or extract SBOM attestations under one of two verification modes. **Demand** (`--verify`, or the default when identity flags or a matching `[[trust.policy]]` resolve): full crypto, and a raw unsigned attachment is refused (`unsigned_rejected_by_policy`, exit 77) rather than listed. **Permissive** (`--no-verify`, or the default when no identity source resolves): no cryptography runs and no trust root is resolved — raw attachments and bundle payloads alike are listed `verified: false` with no signer fields. `summary.verification` (`verified`/`unverified`) names the mode that ran. `verify --attestation` is untouched: its scan still filters bundles only, so an unsigned referrer is never a verification candidate | `--verify`/`--no-verify` (`overrides_with`, last-wins like every paired toggle; `--no-verify` conflicts with the certificate flags → 64; `--verify` with no identity source → 64), `--type`, `--output PATH\|-` (verbatim bytes; TTY refused), `--summary` (CycloneDX, both modes), `-p/--platform`, verify flags inherited (`--certificate-identity`/`--certificate-oidc-issuer`, `--sigstore-trusted-root`, `--rekor-url`, `--offline`, `--no-cache`) |
| `package test -i ID LAYERS... -- CMD` | Materialise + exec locally (no registry) | `-i`, `-p`, `-m`, `--keep`, `-o`, `--self`, `--clean`, `--env`, `--junit PATH` (scripted runs only — no clap `requires = "script"`, since that would demand `--script` and the trailing `<COMMAND>` simultaneously; `command` instead lists `junit` in its `required_unless_present_any`, so a bare `--junit` parses through to a hand-written `validate_junit` check that gives the clean "--junit requires --script" message, while `conflicts_with = "command"` still catches `--junit` beside a command at parse time; truncates, never merges; one file per platform) |
| `package which PKGS...` | Resolve installed packages to paths (package-root or stable symlink anchor) | `--candidate`, `--current`, `-p` |
| `package deps PKGS...` | Show dependency tree/flat/why | `--flat`, `--why`, `--depth`, `--self`, `-p` |

**`cascade` group notes:**
- Files: `command/package_cascade.rs` (dispatcher) + `package_cascade_{check,repair}.rs` (one leaf per subcommand) — same flat, no-`mod.rs` shape as `patch.rs` + `patch_{...}.rs`, under `package.rs`'s `Cascade` variant (`subsystem-cli.md` "Command Module Structure").
- Both subcommands take one or more identifiers, logical (`ocx.sh/<ns>/<pkg>[:tag]`, resolved via `Index::route_for_dial` the same way `install` does) or physical (bare registry path); a digest-pinned identifier is a usage error (exit 64) — there is no tag graph to diff against a fixed digest.
- The identifier's own tag selects scope: tagless = every variant track (`WholeGraph`); an explicit `:latest` = the default variant track only; a rolling tag (`:3.28`) = its subtree plus the path up to its own root; a fully build-tagged leaf = the path to root only (never a write target). Multiple identifiers for the same package union their scopes into one report.
- A logical identifier gets a third finding layer (`index_findings`) from the live public index root; a physical identifier skips it — no reverse mapping from registry path back to a logical name.
- `repair --tags-file <PATH>` appends the tags this run re-pointed or created, unioned with every tag an index finding names, to the tags already in the file (`read_tags_file_if_present` + `merge_tags_file`, as push does: newline-separated with a trailing newline, `parse_tags_file`-compatible; empty file when nothing changed, which is the usual `--dry-run` result — a preview wrote nothing, so it hands on only its index findings, never its plan) — the follow-up publish step is `package announce --tags-file <PATH>` (union semantics, so it also picks up an alias that was never committed at all).

**`description` group notes:**
- Files: `command/package_description.rs` (dispatcher, `DescriptionGroup`) + `package_description_{push,pull}.rs` (`PackageDescriptionPush`/`PackageDescriptionPull`, one leaf per subcommand) — same flat, no-`mod.rs` shape as `cascade`/`patch`, under `package.rs`'s `Description` variant.
- `push`/`pull` write/read one registry-side object (the `__ocx.desc` tag), spelled with the tier's transport verbs, not `describe`/`info`.
- Old names `ocx package describe` (→ `push`) and `ocx package info` (→ `pull`) are removed (0.7): plain usage errors.

### Installation Management Commands (`ocx self`)

| Command | Purpose | Key Flags |
|---------|---------|-----------|
| `self setup [VERSION]` | Bootstrap specified or latest ocx, write env shims, add managed activation block to shell profiles, and register the ocx install `bin` dir plus `$OCX_HOME/toolchain/active/bin` on the **session** PATH (global tier only). `--toolchain-activate MODE` additionally writes `activate` into `$OCX_HOME/ocx.toml` | `--no-modify-path`, `--profile PATH`, `--toolchain-activate MODE`, `--dry-run`, `--force` |
| `self activate` | Emit eval-safe PATH prepend + completions + global env eval for the detected shell | `--shell[=NAME]` |
| `self update` | Check and install the latest released ocx version | — |
| `self update --check` | Query registry for newer version; no install | `--check` |

**`self setup` notes:**
- **`VERSION` positional (optional)**: three forms accepted — `1.2.3` (tag), `sha256:<64hex>` (digest, written bare without `@`), `1.2.3@sha256:<64hex>` (tag+digest immutability assertion). Malformed input exits 64. `tag@digest` mismatch exits 65 (fail-closed; message names both digests; under `--frozen` adds stale-index hint). Pin satisfied ⟺ `current` already points at the pinned digest — no re-download. Downgrade (pinned tag semver-older than installed) warns on stderr and proceeds. Literal `latest` = ordinary tag lookup; omit `VERSION` for latest-release semantics.
- Resolved digest surfaces in JSON output (`bootstrap.digest`; omitted when unpinned). Round-trips as a pin: `ocx self setup 0.9.2@<digest>`.
- ChainMode applies to pin resolution: `--frozen`/`--offline` + uncached tag → exit 81; digest-only pin works frozen when blobs cached.
- Exit 74 (`IoError`) — writing an env shim or shell profile failed.
- `--no-modify-path` (or `OCX_NO_MODIFY_PATH` truthy) — writes env shims only; skips profile modification **and** session-PATH registration (each store this host owns is still named in the report, as `SkippedOptOut`). `OCX_NO_MODIFY_PATH` is read by `command/self_group/setup.rs::env_modify_path` (`ocx_env::OCX_NO_MODIFY_PATH.get_raw()` + `BooleanString`): truthy = `1`/`y`/`yes`/`on`/`true`; falsy = `0`/`n`/`no`/`off`/`false`; unrecognised non-empty → exit 78 (`on_invalid = Error`). Ladder: flag ▸ env ▸ `[shell] modify_path` ▸ default true. The opt-out **persists** as `[shell] modify_path = false` when given explicitly by flag or env. No `--modify-path` by design (C-043): the key only ever holds `false`; re-enabling is a hand edit.
- `--profile PATH` — override auto-detected profiles; repeatable. Explicit targets use POSIX-fence semantics regardless of file name.
- `--dry-run` — resolve but write nothing; reports `WouldPull` with resolved digest. Never returns exit 81.
- `--force` — overwrite a managed block that carries user edits (the dirty state).
- Exit 81 (`PolicyBlocked`) — at least one profile contained a managed block with user edits and `--force` was not passed. Scripts: `case $? in 81)`.
- The bootstrap's registry probe fails by cause, mapped as `self update` maps it (`SkippedReason::into_error`): authentication 80, transient 75, unreachable 69, missing repository or release 79, an unreadable version 65. Offline with a current install proceeds without a probe; offline without one exits 81; `--managed-config` offline exits 81.

**`self activate` notes:**
- `--shell` absent or bare → autodetect from `$SHELL`/parent process; exit 64 if undetectable. Differs from `ocx env --shell` where absent means "structured report path".
- Completions are emitted **inline** in the activation stream (no file): emitted first so PowerShell's `using namespace` leads the stream, which `Invoke-Expression` requires; zsh self-loads `compinit` before clap's trailing `compdef`. Gated by `options::Completion` (`crates/ocx_cli/src/options/completion.rs`): paired `--completion`/`--no-completion` flags (`overrides_with`, last-wins), then `OCX_NO_COMPLETION`, then `[shell] completions`, then an interactivity auto fallback. The accessor is `Completion::enabled(interactive: bool, configured: Option<bool>)`.
- Interactivity is a separate hidden flag pair, `--interactive`/`--no-interactive` (`options::Interactive`, `overrides_with`, last-wins). Every `env.*` shim states it from its own shell's test (`$-` on POSIX, `status is-interactive` on fish, `[Console]::IsInputRedirected` on pwsh, `test -t 0` on elvish), so the gate never depends on the binary probing a stderr every shim redirects — stdin is no better: `ssh -t host 'bash -lc …'` hands a terminal to stdin for a shell that never renders a prompt. The auto fallback (`stdin.is_terminal() || stderr.is_terminal()`) serves only a direct `ocx self activate` with neither flag, or a shim from an unrefreshed `self setup`. The shim selects the real sourcing shell (`bash`/`zsh`, never `sh` → `Dash`, which has no completion backend).
- `OCX_NO_COMPLETION=1` → suppress completion injection.
- All `Self_` variants (`self setup` included) are in the `should_check_for_update` skip list — `self activate` runs on every shell start and must not trigger the background update-check.

**`self update` / `self update --check` notes:**
- Both always bypass the auto-check throttle (explicit user intent).
- Both list the newest published release live through the **configured index chain** (`TagProbe::Remote` → `Index::remote_view()`), like the `ocx self setup` bootstrap and the background auto-check (`app/update_check.rs`) — *not* the local index a stale `ocx index update` snapshot would echo. Never a bare registry tags API: `ocx.sh/ocx/cli` is a logical name the published index routes to a physical repository. `--offline` fails with exit 81 (policy blocked), never a skip; `--remote` redundant (already default) but accepted.
- `--check` calls `self_check_update(Some(Duration::ZERO), TagProbe::Remote)` and reports without installing. A check that could not be made fails with the code of its cause (offline 81, a registry failure by its kind, a missing repository or release 79, an unreadable version 65) and prints an error document, never a `skipped` status. `pulled` keeps exit 75. Exit 88 when an update is pending.
- Without `--check` calls `PackageManager::self_update`, which routes the install through `install_all`.
- A `sha256:` digest pin in `self setup` selects a platform-specific package digest; the same tag resolves to a different digest per OS/arch. For CI matrices, pin by tag (each runner resolves its own platform digest) rather than sharing a single digest across platforms.

### Patch Commands (`ocx patch`)

| Command | Purpose | Key Flags |
|---------|---------|-----------|
| `patch freeze` | Write `patches.snapshot.json` pinning companion + descriptor digests beside `ocx.lock` (or `$OCX_HOME/ocx.lock` under `--global`) | — |
| `patch sync [OPTIONS]` | Re-fetch every patch descriptor for all installed packages, install newly-referenced companions; `companions_installed` counts distinct companions, a shared one is installed once | `-p/--platform` |
| `patch publish --descriptor <FILE> [--global \| <BASE-ID>]` | Push a patch descriptor to the configured (or `--registry`) `[patches]` registry | `--descriptor`, `--global`, `--registry` |
| `patch test (--descriptor <FILE> \| --rules <FILE>) [OPTIONS] <BASE-ID> [-- CMD]` | Compose a descriptor onto a base locally without publishing (maintainer preview); `--self` previews the private surface a launcher sees | `--descriptor` or `--rules` (one required), `--fact NAME=VALUE`, `--companion-archive`, `-p/--platform`, `--self`, `--script`, `--registry`, `--env` |
| `patch push -i <ID> [--cascade] [sign flags] <FILE>` | Publish a `patch.v2` rule document as a rolling-tag rule set (`PushReport` plus `lints[]`); refuses any `__ocx.*` tag | `-i`, `--cascade`, sign flags |
| `patch why <BASE-ID>` | List which companion, and which descriptor rule, contributes each patched env var to a base; `--self` traces the private surface | `-p/--platform`, `--self` |

**`patch` group notes:**
- Files: `crates/ocx_cli/src/command/patch.rs` (dispatcher) + `patch_{freeze,sync,publish,test,why}.rs` (one leaf per subcommand).
- Only `freeze` reads the root `context.global()` flag — without it, the snapshot lands beside the project's `ocx.lock`; with `--global` (root flag, before the subcommand), beside `$OCX_HOME/ocx.lock`. `sync`, `publish`, `test`, `why` never call `context.global()`.
- `publish`'s own `--global` (declared on `PatchPublishArgs`) is unrelated to the root toolchain flag: a subcommand-local selector for the reserved `global` descriptor repository, mutually exclusive with a `<BASE-ID>` positional.
- `publish`, `test`, `why` are registry/maintainer commands against the configured `[patches]` tier; none consult `ocx.toml`. `sync` re-checks whatever is installed locally, not scoped to one project.
- `publish` and `test` accept `--registry <HOST/PATH>` (via shared `patch_common::effective_patches`) to override — or stand in for a missing — `[patches]` tier, so a maintainer can bootstrap a brand-new patch registry without a config block. No configured tier and no `--registry` → usage error (exit 64).

### Managed-Config Commands (`ocx config`)

| Command | Purpose | Key Flags |
|---------|---------|-----------|
| `config setup` | Adopt (or clear) the `[managed]` tier — config-only counterpart to `self setup --managed-config`; shares `ocx_setup::apply_managed_config` + the CLI precedence seam `command/config_setup.rs::resolve_managed_config_arg` (flag > `OCX_MANAGED_CONFIG` > seed). Nothing resolved → exit 64 (unlike `self setup`'s no-op); dirty fence → exit 81 | `--managed-config REF`, `--dry-run`, `--force` |
| `config update [VERSION]` | Fetch + persist the managed-config snapshot (throttle-bypassing); `--check` probes only; `--pause`/`--resume` gate the background tick | `--check`, `--pause`, `--resume` |
| `config push -i ID CONFIG` | Operator-side publish of a `config.toml` as a `config.v2` document (rolling tags via `cascade()`); `--legacy-package` writes the 0.6.x package form instead | `-i`, `--cascade`, `--legacy-package`, `--deny-notices`, sign flags, `-p` (legacy only) |
| `config upgrade [--check] [--revert]` | Move the host to the successor named by `[[successor]]` (recorded in host state, seed never rewritten); `config update` only offers it. Not `ocx upgrade` (which moves `ocx.toml` tags) | `--check`, `--revert` |
| `config why [KEY]` | Explain the resolved chain: layers, dedup, pins, per-key origin and shadowing, facts, rule sources, dropped policies (`ConfigWhyReport`) | `KEY` |
| `config test CONFIG` (`--legacy-package`) | Validate a managed-config payload locally — reports what a fleet would adopt (default registry, registries, mirrors, `[patches]`) plus this machine's `[managed]` posture. Unknown keys are warnings, never failures; keys inside a `[mirrors]` entry are not checked. Nothing is published, adopted or written; exit 78 when the file is not a publishable payload | — |

All `ConfigGroup` variants are exempt from the required-snapshot gate; `config setup`, `config update`, and `self setup` are the three onboarding commands that get a managed-fetch client with no seed present (`app.rs::is_managed_config_onboarding_command`).

**`config` group notes:**
- Files: `crates/ocx_cli/src/command/config.rs` (dispatcher) + `config_{setup,update,push}.rs` (one leaf per subcommand; plus `config_{upgrade,why}.rs`).
- The managed-config tier (`[managed]`) is fetched as an ordinary OCX package; `config push` is the operator-side publish, `config setup`/`config update` the consumer-side onboard/sync. See `adr_managed_config_tier.md` and, for `config.v2` chains, rule sets and successor moves, `adr_patch_config_v2.md`.

### Other Commands

| Command | Purpose | Key Flags |
|---------|---------|-----------|
| `login [REGISTRY]` | Authenticate to a registry (probes the registry with the credentials before storing; `--no-probe` opts out) | `-u/--username`, `--password-stdin`, `--probe`/`--no-probe` (`--verify`/`--no-verify` hidden deprecated spellings, removed at 1.0.0), `--allow-insecure-store` |
| `logout [REGISTRY]` | Remove stored credentials | — |
| `clean` | GC unreferenced objects | `--dry-run`, `--force` |
| `shell completion` | Generate shell completions | `--shell` |
| `shell allow [PATH]` | Write the consent stamp for the project governing PATH (default: cwd) — the explicit form of the grant the seven mutating commands write as a side effect. Resolution reuses the CWD walk with PATH substituting for the CWD, so `allow` consents to exactly the project a prompt activates; `--project` / `--global` still take precedence. Exit 64 for no project at PATH, and exit 64 for `$OCX_HOME` (A-44 — the ocx home is always consented and never carries a stamp; the guard lives in `consent::record`, the CLI only reads its `Recorded` answer) | — |
| `shell revoke [PATH]` | Delete that stamp. Idempotent — revoking an absent stamp is exit 0 with a `nothing to revoke` line, never an error. Does not touch `[shell.consent] paths` / `namespaces`, which live in `config.toml` | — |
| `shell state` | Read-only, never-eval-able diagnostics for the per-prompt reconciler. Default text = the answer only (`$OCX_HOME`, project, active/inert verdict, enumerated reason, one-line `fix:`); `-v/--verbose` adds the evidence (decoded ledger + carrier bytes, fingerprint watch set, project key + stamp, hook ladder). `--verbose` is a rendering tier only — root `--format json` emits the complete report at either verbosity. Never installs, never mutates, never stamps consent (`adr_shell_env_overhaul.md` Decision 10, C-050) | `-v/--verbose` |
| `direnv init` | Write `.envrc` wiring `ocx direnv export` | `--force` |
| `direnv export` | Stateless bash export generator for direnv `.envrc`; installs on miss by default (best-effort — never fails the prompt), `--no-pull` stays strictly offline. `-g` selects groups (hand-edit the generated `.envrc` line); an unknown group or malformed `--env` exits 64 — argv faults fail loudly, toolchain-state faults do not | `-g/--group`, `--env`, `--pull/--no-pull` |
| `index catalog` | List known repositories | `--with-tags` |
| `index list PKGS...` (visible alias `ls`) | List tags for packages; with several packages any failure fails the whole run and prints no rows; a failure that is not a missing package (registry, authentication, usage) wins, the first one in request order; only when every failure is a missing package does the run exit 79, and the message then names every missing package in request order | `--platforms`, `--variants` |
| `index update PKGS...` | Merge the named packages' remote roots into the local index via `LocalIndex::refresh_tags` — per-tag dispatch object plus root document (never a leaf manifest, A3), so a version choice resolves fully offline afterwards. Tagged identifier = that tag only; bare = every remote tag plus package-level fields (routing). Never deletes a locally-known durable tag; drops a local row marked ephemeral when the served root no longer lists it (`RootScope::Package`, or the named tag under `Tags`). Never fetches anything about a package you did not name. At least one PACKAGE required (exit 64); aggregates any per-package failure to a single nonzero exit (first failure in input order, deterministic) | — |
| `index sync REGISTRIES...` | The whole-registry form of `index update`: each registry's own catalog (published) or repository listing (derived) names the packages, read live from the source, then refreshed through the *same* loop with a bare identifier each. At least one REGISTRY required (exit 64). Every registry is enumerated before any is refused, so one unreachable source does not cost the others their snapshot; an enumeration failure outranks a refresh failure in deciding the exit. `--dry-run` prints the set and refreshes nothing | `--dry-run` |
| `index regenerate REGISTRIES...` | Re-derive a published source's `c/index.json` from the `p/` walk — the one writer that can drop a catalog entry whose root document is gone. Consults no source. Refuses a derived (plain-OCI) namespace, which has no catalog document by grammar. Skips symlinked roots and directories, so a symlink-deduplicated layout loses every package reached through a link | `--dry-run` |
| `index sign --registry REGISTRY INDEX_DIR` | Stamp `expires_at` into a rendered index's `c/index.json` and write its DSSE signature `c/index.json.sigstore.json`, keyless by default; report root `index_sign` | `--registry` (required), `--expires-in <DURATION>` (default `30d`, suffix s/m/h/d, at most `366d`), `--key` and the sign endpoint / Rekor options |
| `version` | Print version | — |
| `about` | Print version + registry + platform + shell + home | — |

### Deleted vs Deprecated Commands

**Deleted** commands **do not exist** in the current model. Any invocation returns exit 64 (ocx maps clap usage errors → EX_USAGE 64; `app.rs`):

| Deleted command | Replacement |
|-----------------|-------------|
| `ocx install` | `ocx package install` |
| `ocx uninstall` | `ocx package uninstall` |
| `ocx select` | `ocx package select` |
| `ocx deselect` | `ocx package deselect` |
| `ocx which` | `ocx package which` |
| `ocx deps` | `ocx package deps` |
| `ocx ci` | Removed as a command; CI export is the `--ci[=PROVIDER]` flag on `ocx env` / `ocx package env` |
| `ocx shell hook` | Removed (login-shell activation via `$OCX_HOME/env.sh` + `ocx --global env --shell=sh`; per-prompt reconciliation for a consenting project now rides the emitted hook body's hidden `ocx self activate --reconcile` arm — `adr_shell_env_overhaul.md` Decision 3/5 — never a resurrected `ocx shell hook`) |
| `ocx shell init` | Removed (`ocx self setup` owns profile modification) |
| `ocx shell env` | `ocx env` (toolchain) or `ocx package env` (per-package) |

Root `ocx exec` is **not** deleted: the pre-handshake root `exec` moved to `ocx package exec`, and the name was reused by the toolchain-tier command renamed from `ocx run`.

**Deprecated** spellings are a different mechanism: a renamed command or flag is carried during a deprecation window as a hidden variant (never a clap alias, which cannot warn), declared as a `RenamedCommand` or `RenamedFlag` row in `command/deprecated.rs`, published through `cli.json`'s `deprecated` field and swept by `test/lint/test_deprecated_spellings.py`. The file exists only while a window is open and is deleted whole when it closes; one is in flight: `login --verify`/`--no-verify`, removed at 1.0.0.

---

## `ocx env` vs `ocx package env`

| Want | Invocation | Output |
|------|------------|--------|
| Toolchain env, default | `ocx [--global] env` | plain table (context default) |
| Toolchain env, machine-readable | `ocx --format json [--global] env` | JSON |
| Toolchain env, eval-safe | `ocx [--global] env --shell[=NAME]` | Shell export lines |
| Per-package env, default | `ocx package env <ids...>` | plain table (context default) |
| Per-package env, machine-readable | `ocx --format json package env <ids...>` | JSON |
| Per-package env, eval-safe | `ocx package env <ids...> --shell[=NAME]` | Shell export lines |
| Either, CI sink (later-step) | `ocx [--global] env --ci=github` / `ocx package env <ids...> --ci=gitlab [--export-file PATH]` | GitHub two-file sink / GitLab JSON-lines |

Rules:
- `--env KEY[:TYPE]=VALUE` is on **both** tiers — it is a per-invocation override, not project configuration, so adding it to an OCI-tier command does not make that command read `ocx.toml`. `-g` stays project-tier only (no groups without a project file). `ocx env --env X` composes exactly what `ocx exec --env X` executes with; same pairing for `package env` / `package exec`.
- `--shell` is the **only eval-safe form**. Plain/JSON are NOT sourceable.
- `eval "$(ocx env)"` is a user error. `eval "$(ocx env --shell=bash)"` is correct.
- `--shell=sh` ≡ `--shell=dash` (POSIX strict; `sh` is a `PossibleValue` alias on `Shell::Dash` — no new enum variant).
- `ocx package env` reuses `env.rs::execute` which auto-installs via `find_or_install_all` — deliberate (handshake §2).
- `--ci` writes to a CI persistence channel for **later** steps (vs `--shell` = current step). `--ci` ⟂ `--shell` (exit 64). `--ci=github` infers `$GITHUB_ENV`/`$GITHUB_PATH` (rejects `--export-file`, exit 64); `--ci=gitlab` writes JSON-lines to `--export-file` or stdout. Bare `--ci` autodetects (`$GITHUB_ACTIONS`/`$GITLAB_CI`); exit 64 if undetected. Explicit `--ci=github` outside GitHub Actions → exit 78. ADR `adr_ci_env_export_flag.md`.

---

## Task Method Quick Reference

| Manager Method | Auto-Install | Symlink | Use In |
|----------------|-------------|---------|--------|
| `find_all()` | No | No | `package which`, `package deps` |
| `find_symlink_all(kind)` | No | Yes (candidate/current) | `package which --candidate` |
| `find_or_install_all()` | **Yes** | No | `package env`, `package exec` |
| `install_all(candidate=true)` | N/A | Creates candidate | `package install` |
| `install_all(candidate=false)` | N/A | No | `package pull` |
| `deselect_all()` | No | Removes current | `package deselect` |
| `uninstall_all()` | No | Removes candidate | `package uninstall` |
| `inspect_all()` | No | No | `package inspect` |
| `select_all()` | No | Sets current | `package select` |
| `clean()` | No | — | `clean` |

---

## Semantics & Gotchas

- **`ocx exec` semantics** — `--` mandatory, exit 64 if missing (ocx maps clap usage errors → EX_USAGE 64); default scope = `[tools]` only; `ocx --global exec` = compose global toolchain env for child only, never mutates parent; `ocx exec` (no `--global`) never reads `$OCX_HOME/ocx.toml`; missing `ocx.toml` → exit 64; missing `ocx.lock` → exit 78.
- **`ocx exec NAME` scopes host-leaf resolution** — `-g` selects the *namespace* for name resolution, not a mandate that every tool in it be available. The phases split selection from resolution: `select_tool_set` (resolution-free) runs whole-scope duplicate-across-groups validation; `filter_by_names` narrows to the requested NAMEs; `resolve_selected_tools` resolves host leaves for the named subset ONLY. A `NoHostLeaf` (exit 78) on an unrelated, unnamed sibling no longer aborts a narrowly-named run; an unnamed invocation (`ocx exec -- …`) still resolves the whole scope. Duplicate-across-groups validation stays whole-scope regardless of what is named.
- **`ocx env` output format is context-only** — root `--format` (default plain); no subcommand `--format`; no env-specific JSON default (handshake §3 amended 2026-05-19). JSON via `ocx --format json env`. Plain and JSON NOT sourceable; `--shell[=NAME]` is the only eval-safe channel.
- **`package env` auto-installs** — uses `find_or_install_all` (the deleted `shell env` used `find_all`). Do NOT assert no-download semantics against it. **`ocx shell state` is the one command-family exception** — read-only diagnostics; never installs, mutates or stamps consent; a named non-member of the eight-writer `state/projects/<key>/` allowlist (`adr_shell_env_overhaul.md` C-050).
- **Root `ocx env` auto-installs on miss by default** — the project tier runs the batched `find_or_install_all` (a present lock-pinned tool resolves locally with no network; only a genuine miss pulls). `--no-pull` opts out: it probes the store through an offline `PackageManager` clone (`offline_view` + `find`), warns on stderr (`run \`ocx pull\``) + omits a not-materialised tool, exit 0, never touching the registry (shared `options::Pull` flatten, **eager default — same as `add`/`lock`/`update`**; `direnv export` shares the same pair, best-effort pull so a prompt never fails). The global tier never installs regardless.
- **`login`/`logout` registry optional** — falls back to `OCX_DEFAULT_REGISTRY` (default `ocx.sh`).
- **`logout` is always exit 0** — matches `docker`/`oras`/`helm`; CI cleanup must not fail.
- **`--password VALUE` does not exist** — argv-visible secrets leak via `ps`. Use `--password-stdin`.
- **`index list <pkg>@<digest>` rejected** with exit 64 — tag-only identifiers still work. The same exit 64 applies to a digest given to `package uninstall`, `package deselect` and `package which --candidate` or `--current` (`symlink_requires_tag`).
- **`index update` / `index sync` aggregation** — per-package tag refreshes run concurrently through one shared bounded fan-out (`command/index_common.rs`, `buffer_unordered(ocx_index::PACKAGE_REFRESH_CONCURRENCY)`); on any failure the command returns the failure with the lowest input index (sorted, not completion order) as the process error, so the exit code is deterministic across repeated runs. A failing tag does not discard the rest of its own package's work: only that tag — and any other tag sharing its content digest — is withheld from the commit, every other tag in the package's root is still pinned, and a package with no failing tag keeps every tag untouched. `index sync` adds one rule on top: an **enumeration** failure outranks a refresh failure, since that registry contributed no work at all.
- **`shell hook` vs `direnv export` vs the emitted per-prompt hook** — the `ocx shell hook` *command* stays deleted; `direnv export` (stateless bash export generator for direnv `.envrc`) is alive, untouched. Per-prompt reconciliation for a consenting project is a **different** mechanism: `ocx self setup` emits a hook body into the shell profile that invokes `ocx self activate`'s hidden `--reconcile` arm — never `ocx shell hook`, never a new command (`adr_shell_env_overhaul.md` Decision 3/5). `ocx shell state` is that mechanism's read-only diagnostic, not the hook.
- **`package test` tempdir lifecycle** — without `--keep` or `--output`, temp dir deleted on any exit. `--keep` + `--output` are mutually exclusive.
- **`launcher exec` internal subcommand** — hidden from `--help`. Wire ABI: `ocx launcher exec '<pkg-root>' -- <argv0> [args...]`. Forces `self_view=true`. Resolves `${self.installPath}` in baked entrypoint `args` and prepends them before user args (wire ABI unchanged).
- **`package verify` trust policy (#98)** — when the `--certificate-identity`/`--certificate-oidc-issuer` flags are omitted, verify resolves an identity from `[[trust.policy]]` under **cross-tier precedence** (`trust::resolve_tiered`): the operator `config.toml` set (system/user/`$OCX_HOME`, array-appended) is authoritative — if any operator policy matches the target, the project `ocx.toml` is ignored for it; the `ocx.toml` only ADDS trust for scopes no operator policy governs and can never override an operator pin. Within the chosen tier: most-specific scope wins, ANY-of among equal. Flags override policy when both are given; one flag alone → exit 64. No matching policy and no flags → exit 64 (`NoIdentityProvided`); a matched-but-malformed policy → exit 78 (`TrustPolicyInvalid`). Reading `ocx.toml` here is the **one documented OCI-tier carve-out**, scoped SOLELY to `[[trust.policy]]` — never package resolution (ADR `adr_trust_policy.md`).
