---
paths:
  - cliff.toml
  - CHANGELOG.md
  - .github/workflows/release.yml
  - .github/workflows/verify-version.yml
  - .github/workflows/backfill.yml
---

# Release Implementation Notes

Guidance for release + install strategy (ADR: `adr_release_install_strategy.md`). Read when working on release infra, install scripts, versioning, or changelog.

## Key Decisions

### Release = a dispatched, hand-written workflow

There is no cargo-dist. `.github/workflows/release.yml` is hand-written and runs only on `workflow_dispatch`, from `refs/heads/main` of the ocx-sh/ocx repository. Edit it like any other workflow; no generator owns it and no drift check polices it.

Inputs: `mode`, `version`, `prune_after_days` (default 30, the age of a candidate of a shipped version; `prune.yml` has its own input of that name).

| Mode | `version` | Builds and publishes |
|---|---|---|
| `release` | `X.Y.Z`, equal to the `Cargo.toml` version; refused when tag `vX.Y.Z` exists | `ghcr.io/ocx-sh/ocx/cli`, then tag `vX.Y.Z`, GitHub Release, announce, docker and sdkgen |
| `candidate` | `X.Y.Z-rcN`, same `X.Y.Z` as `Cargo.toml` | the same package, as a pre-release that cascades only to its own rolling tag; GitHub pre-release, ephemeral announce |
| `dev` | ignored; `X.Y.Z` is the `Cargo.toml` version | no git tag, no GitHub Release, no docker or sdkgen. The track follows the dispatched ref. `X.Y.Z-canary` from `refs/heads/main` goes to `ghcr.io/ocx-sh/ocx/cli` (`ocx.sh/ocx/cli`) and is announced as an ephemeral index row. `X.Y.Z-pr<N>` from a branch with an open pull request and `X.Y.Z-dev` from any other branch go to `ghcr.io/ocx-sh/dev/cli`, unannounced; a pull request build also gets a sticky pull request comment with its address |

Jobs, in order: `plan` (guards, channel, version, tag, target package), `readiness` (release and candidate: `readiness-gate.yml` on `github.sha`), `build` (`cross.yml` with `stamp: true`, then `release_assets.py`), `scan` (`scan-binaries.yml`: `--scan`, `--exec`, `--link`), `publish`, `github-release`, `announce`, `prune` (release mode only: candidates of a shipped version), `post`; a pull request build adds `comment`. Dev, pull request and canary builds are pruned by `prune.yml`, never by a tail job of this file.

- **Stamped Bazel builds.** The release binaries are Bazel cross builds through `task cross:build:release` (`--define=ocx_provenance=release --config=dist`, `bazel/release/`; `build:dist` in `.bazelrc` carries the size tuning): provenance is stamped, every crate drops `__testing`, and `release_provenance_check.py --scan` fails on any `__OCX_TESTING_` string. Stamped builds use no remote cache and no cache credential (`release.yml`, `release-readiness.yml`); `cross.yml` passes write-auth only when not stamped.
- **Sign before tag.** `publish` pushes every platform with `--sign` and an SBOM, applies the cascade once after every platform is pushed and verified, and self-verifies each platform against an identity pinned in `release.yml` (`RELEASE_IDENTITY`, the literal `…/release.yml@refs/heads/main`) for anything that lands in the release package (a release, a candidate, a canary), and against its own `${GITHUB_SERVER_URL}/${GITHUB_WORKFLOW_REF}` for the dev package. `github-release` needs `publish`, so no tag exists before a signature does.
- **Windows names.** Bazel builds `*-pc-windows-gnullvm`. The archives carry the same name (`TARGETS` in `scripts/release_assets.py`); releases up to v0.6.6 shipped `*-pc-windows-msvc` archives.
- **No cargo-dist installers.** OCX uses the custom bootstrap at [setup.ocx.sh](https://setup.ocx.sh): it downloads a release archive, runs `ocx self setup`, and hands off to OCX package management.
- **`backfill.yml`** (dispatch, `refs/heads/main`, environment `release-backfill`) signs and attests the platforms of already published versions that lack either, and never moves a tag. Inputs: `tags` (empty = every version tag), `dry_run`.
- **`canary.yml`** fires on `workflow_run` of a green `verify-basic` push run on main of this repository and dispatches `release.yml --ref main -f mode=dev`, only while that commit is still the main tip. It holds `actions: write` and checks out nothing.
- **Canary in the index.** A run on main (track `canary`) publishes to the release package and `announce` runs although `github-release` is skipped (its `if` passes a skipped `github-release` for that track alone). The rows are ephemeral (`--ephemeral` for everything but a release), so `prune.yml:canary` (no `--force`) drops the canary builds beyond `CANARY_KEEP` (3, in `prune.yml`) and an `announce --refresh` drops their rows. The `ocx.sh` environment admits only `main` and `v*`, which is why PR and `-dev` builds stay in the dev package.
- **`prune.yml`** (daily `schedule` plus `workflow_dispatch` with `prune_after_days`, default 30 on a schedule; `refs/heads/main`, repository guard first in both jobs; concurrency group `prune`) owns every prune except release mode's candidates. Cleanup is on a clock, so a closed pull request or a failed publish never waits on a later build. Job `dev` prunes the dev package: `-dev` builds by age, `-pr<N>` builds once pull request N is no longer open or the build is past `prune_after_days`; a family's rolling tag goes with its last build. It is the only job that passes `--force`. Job `canary` (environment `ocx.sh`) selects the canary builds beyond `CANARY_KEEP`, announces that selection with `--ephemeral --tags-file`, prunes it, then runs `announce --refresh`. The announce comes first because a canary whose own announce failed is in the registry but not in the index, and `prune` (no `--force`) refuses the whole run with exit 75 while one selected tag is unlisted; `--tags-file` adds only the named tags and `--ephemeral` marks only rows it adds. A failed `Prune` run is reported by `notify-discord.yml`.
- **Pull request comment** (`comment`, track `pr<N>` only): one comment per pull request, found by the marker `<!-- ocx-pr-build -->` and the author `github-actions[bot]`, edited in place; it carries the rolling and the exact OCI address. The job holds `pull-requests: write` and nothing else.
- **Structural tests.** `.claude/tests/test_workflows.py` pins who may hold `id-token: write` together with a signing step, the main-and-repository guards, the dev-package guard, `--force` on prune only against the dev package (`prune.yml:dev`), the announce-before-prune order of `prune.yml:canary`, and `github-release` needing `publish`.

### Testing an unreleased build

For cross-repository and e2e work against a build that is not released:

- **Main.** `ocx.sh/ocx/cli:<X.Y.Z>-canary` follows the newest canary; the newest three canaries stay.
- **A pull request.** Dispatch `gh workflow run release.yml --ref <branch> -f mode=dev`, copy the address from the pull request comment, and run `ocx --remote package exec <address> -- ocx …` in the other repository or the e2e run. The rolling `<X.Y.Z>-pr<N>` tag follows the newest build of that pull request; the exact `…_<timestamp>` tag pins one build.
- **Signer.** A pull request build is signed by `…/release.yml@refs/heads/<branch>`, not the release identity, so verify it against that identity.
- **Lifetime.** A pull request build is removed after the pull request closes (the next `prune.yml` run sweeps it, at most a day later) or after `prune_after_days`.
- **Recovery.** A canary whose `announce` failed is a tag in the registry that the index does not list. Nothing needs rerunning: `prune.yml:canary` announces its selection before it prunes, so the unlisted tag is added as an ephemeral row first.

### Linux glibc Floor

The `-gnu` archives are Bazel cross builds against a glibc sysroot. `release_provenance_check.py --link` holds the documented floor (`rust-cargo.md` REL-03) with `GLIBC_FLOOR` and `NEEDED_ALLOWED`, the one place the numbers live: `scan-binaries.yml` runs it over every Linux binary of the archives (release, candidate, dev and the readiness dispatch), floored at `link-min-files`, the Linux target count. A toolchain bump or a dependency that raises the requirement reds the scan before `publish`; raise the constant in the same change, on purpose. The musl archives are static and carry neither.

### Version Source of Truth

`[workspace.package] version` in root `Cargo.toml` = single source of truth. Both crates inherit via `version.workspace = true`. Version compiled in via `env!("CARGO_PKG_VERSION")`.

### Commit Convention

All commits must follow [Conventional Commits](https://www.conventionalcommits.org/). cocogitto validates in CI. git-cliff generates changelogs from these.

The template's `cliff.toml` renders a commit's **subject only**, with `<` and `>` escaped and no link rewriting. So a subject names no website doc path and carries no `<tag>`: `release:validate` (`changelog:validate`) reds a rendered changelog that holds either, and a repo-relative link in a subject would resolve against no page.

## Implementation Constraints

### OCX Package Directory Structure

When publishing OCX to own registry (`ocx.sh/ocx/cli`), archive must contain `bin/ocx` (or `bin/ocx.exe` on Windows) at root. `~/.ocx/env` bootstrap file resolves binary at `$OCX_HOME/symlinks/ocx.sh/ocx/cli/current/bin/ocx`. Different package layout = env file path breaks.

### Shell Startup: Live env eval

`ocx self setup` — invoked by the per-shell installers at [setup.ocx.sh](https://setup.ocx.sh) (repo `ocx-sh/www-setup`), or run directly after a bare-binary download — writes the thin shims `$OCX_HOME/env.{sh,fish,ps1,nu,elv}` and adds a managed `# >>> ocx v1 <hash> >>>` … `# <<< ocx <<<` block to the login profile that sources the shim. Each shim runs `eval "$(ocx self activate --shell=<sh|fish|pwsh|nushell|elvish>)"` live on every shell start — the `ocx` binary is resolved via the literal install root embedded at setup time, `[ -x ]`-guarded, with `|| true` so a broken/absent binary never breaks the shell. There is no static `~/.ocx/env` PATH export and no `ocx shell env` command (deleted — see `handshake_toolchain_cli.md` §4/§7).

### Dependency Update Config

Dependency updates run via **Renovate** (replaced Dependabot). `renovate.json` is template-owned: it extends the `ocx-sh/conventions` preset (weekly, non-major groups, `chore(deps)` / `ci(deps)`, digest pinning) and then `local>ocx-sh/ocx//.github/renovate-local`. ocx's own rules live in `.github/renovate-local.json`: `rules_rs` and `llvm` move in one PR, Dockerfile base images form the `docker-base-images` group, and the website `npm` files are `/^website/`.

### New Environment Variables

Two new env vars introduced:
- `OCX_NO_UPDATE_CHECK` — disables CLI update notification (truthy: `1`, `true`, `yes`)
- `OCX_NO_MODIFY_PATH` — disables shell profile modification during install (truthy: `1`, `true`, `yes`)

Both must add to:
- `ocx_env` doc blocks, then `task website:reference:generate` (never hand-edit `website/src/content/docs/reference/environment.md`)
- Env var parsing use same truthy-value logic as `OCX_OFFLINE` and `OCX_REMOTE`

### Installers live in ocx-sh/www-setup

The `curl … | sh` / PowerShell installers are no longer in this repo. They are the five per-shell bootstraps served at [setup.ocx.sh](https://setup.ocx.sh) (repo `ocx-sh/www-setup`): each detects the platform, resolves + verifies a release from `dist.json`, and hands off to `ocx self setup`. This repo owns only the machine-state logic those installers call — `crates/ocx_setup/src/` (shims, profile blocks, completions) behind `ocx self setup`. Installer maintenance and its CI (clean-container / Windows-runner tests) live in the www-setup repo.

### Shared Version Utility

Currently `version.rs` calls `env!("CARGO_PKG_VERSION")` directly. Update check (Phase 8) also needs value. Extract shared function (e.g., in `version` module or `app/` utility) returning compiled version string. `ocx version`, `ocx info`, update check should all call this function — no duplicated `env!()` calls.

## GitHub Operations

For release-adjacent GitHub ops, prefer MCP tools where exist:

| Operation | Prefer | Fallback |
|-----------|--------|----------|
| Read release metadata | `mcp__github__list_releases`, `mcp__github__get_release` | `gh release view` |
| Create release (manual) | `gh release create` (`release.yml` owns the normal path) | — |
| Create PR | `mcp__github__create_pull_request` | `gh pr create` |
| Read PR status | `mcp__github__get_pull_request` | `gh pr view` |

Release creation during normal ceremony is the `github-release` job of `release.yml` — do not invoke `gh release create` or MCP equivalent by hand unless patching broken release.

## Cross-References

- **Documentation rules**: See `.claude/rules/docs-style.md` for website page writing guidelines (narrative structure, headers, real-world examples, link syntax)
- **CI workflow patterns**: See `.claude/rules/subsystem-ci.md` for design principles, cost factors, authoring workflow, review checklist
- **CLI API patterns**: See `.claude/rules/subsystem-cli-api.md` for new report types
- **CLI commands reference**: See `.claude/rules/subsystem-cli-commands.md` — update when adding new behavior
- **Environment variables**: The generated `website/src/content/docs/reference/environment.md` is the canonical env var page; edit the `ocx_env` doc blocks and run `task website:reference:generate`

## Workflow: Release Ceremony

Release ceremony = human-driven process with tooling support, in four steps. No step tags or pushes for you; the release is a workflow dispatch:

```bash
# 1. Prepare. Never tags or pushes.
task release:prepare BUMP=auto   # or BUMP=patch|minor|major, or VERSION=x.y.z
# Human reviews the changes
# 2. Commit, land the release commit on main, dispatch readiness on that exact commit (the one readiness run).
git add -A && git commit -m "release: vX.Y.Z"
gh workflow run release-readiness.yml --ref <ref holding the release commit>
# 3. Print the dispatch command, then run it yourself.
task release:tag
# gh workflow run release.yml -f mode=release -f version=X.Y.Z
# 4. release.yml takes over: readiness gate, build, scan, sign, publish, tag, GitHub Release, announce.
```

1. **`task release:prepare`** — the conventions template's task; gate, bump, changelog, validate, verify (below). It asks for no readiness run: the bump commit does not exist while it runs, and the one readiness run is on the landed release commit (step 2), which `release.yml` demands again on that exact SHA (step 4).
2. **Commit, land, dispatch.** `release-readiness.yml` runs the full gate on the bytes `release.yml` would publish: the stamped Bazel cross builds of all eight targets (`cross.yml`), `scan-binaries.yml`, then `acceptance.yml` on six platforms (linux and Windows x64/arm64, macOS x64/arm64) with `OCX_TEST_RELEASE_BINARY=1` against `test/limits/<os>-release`, plus `shell-activation-deep.yml`. It publishes nothing. The run-name is `readiness <sha>`. A dispatch with `bypass=true` and a `reason` skips every test job, goes green, and renames the run `readiness <sha> BYPASS: <reason>`; use it for an outage of the gate itself, never for a red result.
3. **`task release:tag`** (`taskfiles/release.taskfile.yml`) — reads the version from `Cargo.toml` and prints `gh workflow run release.yml -f mode=release -f version=<version>`. It never runs it, tags nothing and pushes nothing. `release.yml` refuses to run off `refs/heads/main`, outside the ocx-sh/ocx repository, or when tag `v<version>` already exists. Use `mode=candidate -f version=X.Y.Z-rcN` for a release candidate and `mode=dev` for a dev build (`ghcr.io/ocx-sh/dev/cli` from a branch, or a canary in the release package from main).
4. **`readiness-gate.yml`** — the `readiness` job of `release.yml` (release and candidate modes) calls it on `github.sha`; `publish` needs it and reads its result, so a red gate publishes nothing. `gh workflow run readiness-gate.yml --ref <ref> -f sha=<sha>` shows the gate red or green for any commit without cutting a release.

`release:prepare` is the conventions template's task (`taskfiles/baseline.taskfile.yml`, template-owned, flattened into the root taskfile). It never tags or pushes, and it calls five optional hooks that `taskfiles/release.taskfile.yml` defines, in this order:

| Step | Owner | What it does |
|---|---|---|
| `release:gate` | ocx | Runs `provenance:proof` (no readiness check; that is `release.yml`'s job on the release commit): the release provenance scan on real bytes, green on a `__testing`-free build and red on one carrying the placeholder markers (`adr_test_speed_tiers.md` C-PROV). Defining it replaces the template's own check of the latest verify-deep run. |
| `release:bump-files` | ocx | `cargo set-version` on the workspace manifests, then `scripts/bazel_pin_check.py --set-module-version` on `MODULE.bazel`'s `module(version=)` (`bazel:pin:check` fails when the two differ), from the version the template computed with `git-cliff --bumped-version`. |
| git-cliff | template | Regenerates `CHANGELOG.md` from the commit subjects. |
| `release:validate` | ocx | `changelog:validate`: no raw HTML tag and no website doc path in the rendered changelog. |
| `release:verify` | ocx | Echoes and nothing else: the template falls back to a full `task verify` when the hook is undefined, and readiness on the release commit (`release.yml`'s `readiness` job) is the test gate. It prints the next steps for the version in `Cargo.toml` — commit, push, the readiness dispatch, the `release.yml` dispatch — ahead of the template's closing line, whose "tag and push yourself" does not apply here. |

The gate runs before any file is touched, so a refused release leaves the tree as it was. `.claude/tests/test_hooks.py::TestReleasePrepareGuard` holds the order and each hook's body against the rendered `task --dry release:prepare`; a renamed hook, a verify hook that runs the suite and a gate without its provenance step or with a pre-bump readiness call each turn it red.

After the tag exists, `task contract:rotate TAG=vX.Y.Z` rotates the contract baseline and clears the ledger.

After the dispatch, CI takes over: readiness gate → stamped build → provenance scan → sign and publish to the registry → tag and GitHub Release → announce → docker and sdkgen publish.

### Recovery: publish green, a later job red

Once `publish` is green, the floating tags, signatures and attestations exist. What can still be missing: the git tag, the GitHub release, the index row.

- **Rerun, do not redispatch.** Use "Re-run failed jobs" on the same run. `plan` outputs and the build tag are reused, so no new build tag, signature or attestation referrer appears.
- **Artifacts expire.** `release-dist` and `published-tags` are kept 7 days; later, `github-release` and `announce` cannot fetch their input.
- **`github-release`** creates the tag at the run's SHA, and `gh release create` fails when the release exists. Run `gh release view vX.Y.Z` before rerunning.
- **`announce` and `prune`** wait for the `ocx.sh` environment reviewer again. `announce` refuses an empty `published-tags.txt` or a missing token. `prune` runs in release mode only; dev, pull request and canary builds are `prune.yml`'s.
- **`post-docker` and `post-sdkgen`** start only after `github-release` is green; rerunning it unblocks them.
- **`post-setup-dist`** dispatches `ocx-released` at `ocx-sh/www-setup` after `github-release` (release and candidate, never dev) so `dist.json` rebuilds now; its hourly cron is the fallback. It fails when the dispatch or `SETUP_OCX_DISPATCH_TOKEN` does; rerun it alone.
- **Fresh dispatch is the last resort** (artifacts expired, or the run cannot be rerun). `plan` refuses a non-main ref, the wrong repository, a malformed version and an existing `refs/tags/vX.Y.Z`; it does not refuse a published-but-untagged version. A fresh dispatch builds a new `X.Y.Z_<timestamp>` build tag, adds one more signature and attestation referrer per platform, and re-cascades the floating tags.

Afterwards check: git tag, GitHub release, index row, and the post jobs.

### Version Between Releases

Between releases, `Cargo.toml` normally retains version from last `release:prepare` run. Main may also carry the next version ahead of its tag when a change needs it (the contract gate lets a hidden deprecated entry leave only once the crate version reaches its removal release). Then all four version files move together (`Cargo.toml`, `Cargo.lock`, `MODULE.bazel`, `bazel/release/version.bzl`; `bazel:pin:check` holds them equal), canary builds are named after the next version and still sort below its release, and the release runs `task release:prepare VERSION=<that version>`, whose bump hook is then a no-op. The task computes the correct next version from commit history via `git-cliff --bumped-version` at release time (or takes `VERSION=`). No automated post-release version bump — `release:prepare` = single versioning mechanism.