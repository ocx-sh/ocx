# Research: per-tool platform filters, prior art

## Metadata

**Date:** 2026-12-31
**Domain:** packaging
**Triggered by:** design of a per-tool platform declaration in a TOML project file with a committed cross-platform lock file (syntax, matching, lock, command behaviour)
**Expires:** 2027-06-30
**Status:** current
**Supersedes:** none
**Feeds:** `.agents/discussions/tool-platform-filter.md`

## Direct Answer

No common shape exists. Allow-list, deny-list, both and boolean expression all ship in real tools.
This file reports evidence per axis and makes no recommendation.

Evidence marks: **[doc]** primary docs read. **[src]** source read (shallow clone of main, 2026-12-31). **[run]** reproduced locally 2026-12-31 (cargo 1.101.0, uv 0.12.5, npm 11.19.0). **[inf]** my inference. **[unverified]** not checked. **OLD** source dated before mid 2025.

Dropped: **asdf** (no per-tool platform key in the [configuration page](https://asdf-vm.com/manage/configuration.html)) and **proto** (none seen in the [config page](https://moonrepo.dev/docs/proto/config) headings and an `os` grep; absence is not proven).

## Axis 1: syntax and key name

| Tool | Key | Shape | Notes |
|---|---|---|---|
| mise | `os = [...]` on a tool table | allow-list; string or array | `node = { version = "24", os = ["linux","macos/arm64"] }`. Also `os` on `[tool_alias]` and registry entries. [doc](https://mise.jdx.dev/dev-tools/tool-options.html#os-specific-tools), [src](https://github.com/jdx/mise/blob/main/schema/mise.json) |
| aqua | `supported_envs` (registry package), `overrides[].goos/goarch/envs` | allow-list, set by the registry author, not the project | Replaced the expression `supported_if`: "Complicated ... too flexible" and per-tool evaluation cost. [doc](https://aquaproj.github.io/docs/reference/registry-config/supported-envs). `overrides` swaps asset data; first match wins. [doc](https://aquaproj.github.io/docs/reference/registry-config/overrides). `build.excluded_envs` is a narrow deny form for source builds [src](https://github.com/aquaproj/aqua/blob/main/pkg/config/registry/supported_envs.go) |
| pixi | `[workspace] platforms`, `[target.<selector>.dependencies]`, `feature.<n>.platforms` | additive tables, no deny-list | A dependency is platform-limited by where it is written. Selector: platform name, subdir, `win`/`osx`/`linux`/`unix`, or wildcard. [doc](https://pixi.sh/latest/reference/pixi_manifest/#the-target-table) |
| devbox | `platforms` or `excluded_platforms` per package | allow and deny, mutually exclusive per package | Docs example: busybox (Linux only) allow, UTM deny. [doc](https://www.jetify.com/docs/devbox/configuration/), [PR 1373](https://github.com/jetify-com/devbox/pull/1373) (OLD, 2023) |
| Cargo | `[target.'cfg(...)'.dependencies]` or `[target.<triple>.dependencies]` | boolean expression (`all`/`any`/`not`) or exact triple | [doc](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#platform-specific-dependencies) |
| npm | `os`, `cpu`, `libc` in the *dependency's* package.json | allow-list, `!x` deny, mixable | Consumer side has only `optionalDependencies`. [doc](https://docs.npmjs.com/cli/v11/configuring-npm/package-json#os) |
| pnpm | same fields; `supportedArchitectures` in the project | project setting *widens* what gets installed beyond the host | [doc](https://pnpm.io/settings/dependency-resolution#supportedarchitectures) |
| uv | PEP 508 marker per dependency; `tool.uv.environments`; `required-environments` | boolean expression | `environments` limits the solve, `required-environments` demands wheels. Entries in `environments` must not overlap. [doc](https://docs.astral.sh/uv/concepts/resolution/#limited-resolution-environments) |
| Poetry | `markers = "..."` or `; marker` | boolean expression | [doc](https://python-poetry.org/docs/dependency-specification/#using-environment-markers) |
| Brewfile | Ruby: `brew "x" if OS.mac?` | arbitrary code | [doc](https://docs.brew.sh/Brew-Bundle-and-Brewfile) |
| Nix / devenv | package `meta.platforms` + `meta.badPlatforms`; consumer `lib.optionals pkgs.stdenv.isDarwin [...]` | allow and deny on the package; code on the consumer | Docs advise `platforms = all` plus `badPlatforms` exclusions. [doc](https://nixos.org/manual/nixpkgs/stable/#var-meta-badPlatforms). devenv usage not read [unverified] |
| Bazel | `target_compatible_with = [constraints]` | AND-list; OR and NOT via `select()` + `@platforms//:incompatible` | [doc](https://bazel.build/extending/platforms#skipping-incompatible-targets) |

Why both forms exist, and requests:
- mise added exclusion `!` and exact `=` for registry backend selectors (December 2026), for "Windows except ARM64". [PR 17804](https://github.com/jdx/mise/pull/17804). This is the registry key, not the user-facing tool `os`.
- mise users asked for an arch filter: [discussion 8948](https://github.com/jdx/mise/discussions/8948) (2026-04-06). The separate `arch` key ([PR 9073](https://github.com/jdx/mise/pull/9073)) was closed unmerged; `os/arch` compound syntax shipped instead ([PR 9088](https://github.com/jdx/mise/pull/9088), v2026.4.12).
- A user-facing deny-list request for a tool filter: none found (searched mise discussions, uv issues).

## Axis 2: values and matching

| Tool | Granularity | Coarse vs fine | Aliases | Typo / unknown value |
|---|---|---|---|---|
| mise | OS, OS/arch, family `unix`. No libc in `os` | bare OS matches every arch | `macos`/`darwin`, `windows`/`win`, `arm64`/`aarch64`, `x64`/`x86_64`/`amd64` [doc] | schema accepts any `[A-Za-z0-9_.+-]+`; matcher is string equality, so a typo never matches and the tool is skipped [src: `os_selector_matches_target` in `crates/mise-util/src/platform.rs`; no warning found, inf] |
| aqua | GOOS, `GOOS/GOARCH`, **bare GOARCH**, `all`. libc only via `overrides[].variants` | bare value matches OS or arch. `[]` = none. Rosetta / Windows ARM emulation widen `amd64` to arm64 | none; Go names only | JSON schema has a closed enum; runtime is string compare, so an unknown value just never matches [src] |
| pixi | conda subdirs (`linux-64`, `osx-arm64`) plus virtual packages (`__glibc`, `__cuda`) | subdir selector matches all platforms of that subdir; in `feature.platforms` a bare subdir matches only the platform *named* that. Later selector wins | `macos` = `osx` in selectors | unknown or unmatched target selector: **warning**, not error [doc + src test `test_invalid_target_specific`] |
| devbox | Nix system (`aarch64-darwin`) only, no OS shorthand | exact string | none | rejected: `Unsupported platform: %s. Valid platforms are: %v` on `--platform` add [src `EnsureValidPlatform`]. Hand-edited typo behaviour [unverified]. Docs example `["x86_64-linux, aarch64-linux"]` is itself one malformed string |
| Cargo | any cfg key (os, arch, env=libc, family) or triple | `cfg(unix)` covers many | none; rustc names (`macos`, `x86_64`) | `cfg(target_os = "macox")` and `[target.x86_64-unknown-linx-gnu]` accepted with **no warning**, dependency still locked [run] |
| npm | `process.platform`, `process.arch`, libc | per-field AND | none; `darwin`, `win32`, `x64` | `"os":["macos"]` never matches: required dep fails `EBADPLATFORM`, optional dep skipped quietly [run]. Matcher is string equality [src](https://github.com/npm/npm-install-checks/blob/main/lib/index.js) |
| pnpm | as npm | `supportedArchitectures` lists are combined | `current` keyword [unverified] | pnpm also inferred platform from package *names* and skipped wrongly: [issue 17774](https://github.com/pnpm/pnpm/issues/17774) |
| uv / Poetry | full marker set (`sys_platform`, `platform_machine`, `platform_release`, libc bounds in uv settings) | expression | none; `darwin`/`win32`; `x86_64` vs `AMD64` differ by OS | uv: `sys_platform == 'macos'` locks with no warning [run]. Poetry [unverified] |
| Brewfile | whatever Ruby exposes | code | n/a | [unverified] |
| Nix | system doubles and patterns | pattern match | none | [unverified] |
| Bazel | constraint labels (os, cpu, custom) | all listed must hold | none | a label that does not exist is a load error [unverified, expected from label resolution] |

## Axis 3: lock behaviour

| Tool | Filtered-out platforms locked? | Filter change marks lock stale? |
|---|---|---|
| mise | No. Excluded platforms get no rows; rows are pruned on next `mise lock` ([PR 16599](https://github.com/jdx/mise/pull/16599)). Lock entry itself must survive on a non-matching host (was a bug: [discussion 11171](https://github.com/jdx/mise/discussions/11171), 2026-07) | `mise lock --check` exists ([PR 15768](https://github.com/jdx/mise/pull/15768)). That an `os` edit fails it is [inf] |
| aqua | `aqua-checksums.json` covers `supported_envs` intersected with `checksum.supported_envs` [src](https://github.com/aquaproj/aqua/blob/main/pkg/checksum/supported_envs.go) | registry-side filter; no staleness check seen [unverified] |
| pixi | Lock holds one set per declared platform; a `[target]` dep appears only in matching sets. Any host locks all [doc](https://pixi.sh/latest/workspace/multi_platform_configuration/) | Yes: default mode updates the lock, `--locked` rejects stale, `--frozen` does not check [doc] |
| devbox | `Tidy` keeps every configured package name, filtered ones included [src `internal/lock/lockfile.go`, inf for excluded ones] | [unverified]. `devbox update` mishandled filtered packages: [issue 2458](https://github.com/jetify-com/devbox/issues/2458) (OLD, 2024-12, open) |
| Cargo | Yes. "resolved as-if all platforms are enabled" [doc](https://doc.rust-lang.org/cargo/reference/resolver.html#features) (that sentence is about features; lock content confirmed [run]) | No: changing the cfg on an existing dependency still passes `--locked` [run] |
| npm | Yes, with `os`/`cpu` and `optional: true` recorded [run]. Has had bugs that pruned other platforms: [npm/cli 4828](https://github.com/npm/cli/issues/4828) (OLD, 2022) | manifest mismatch fails `npm ci` |
| pnpm | Lock keeps all; `supportedArchitectures` affects install only [inf from doc]. Regression dropped skipped deps from the lock: [issue 13317](https://github.com/pnpm/pnpm/issues/13317) | [unverified] |
| uv | Yes for all platforms in `environments` (default: all). `uv.lock` is universal | Yes for `environments`: `uv lock --check` fails [run] |
| Poetry | universal lock with content hash [unverified] | [unverified] |
| Brewfile | no lock file, by policy [doc] | n/a |
| Nix | flake lock pins inputs, not per-system packages [unverified] | no [inf] |
| Bazel | not a lock concern | n/a |

## Axis 4: excluded host, and explicit request by name

| Tool | Bulk command | Named request |
|---|---|---|
| mise | "Everywhere else, mise skips the tool" [doc] | Since 2026-11-18 errors: ``is not available on linux: its `os` option lists macos`` ([PR 15826](https://github.com/jdx/mise/pull/15826), [issue 15819](https://github.com/jdx/mise/issues/15819)); before that it reached the backend and failed with "No matching asset" |
| aqua | install skips; only a **debug** log [src `pkg/installpackage/dedicated_installer.go`, `pkg/config/extract.go`] | `which`/exec treats it as not found, debug log only [src `pkg/controller/which/which.go`] |
| pixi | excluded `[target]` deps are simply absent | host not in `platforms`: error "The workspace does not support '<platform>'. Add it with 'pixi workspace platform add ...'" [src `errors.rs`]. Emulation fallback exists; per-package fallback requested in [issue 7741](https://github.com/prefix-dev/pixi/issues/7741) |
| devbox | filtered from `InstallablePackages()`; no notice seen [src, inf] | no install-by-name path checked [unverified] |
| Cargo | silent | `cargo add --target` edits the table; `cargo tree --target all` is the way to see them [doc] |
| npm | optional: skipped quietly. Required: hard `EBADPLATFORM` [run] | same; `--force` overrides [unverified] |
| pnpm | skipped; visible in ndjson `skipped-optional-dependency` events, exit 0 ([17774](https://github.com/pnpm/pnpm/issues/17774)) | [unverified] |
| uv | marker-excluded dep: silent. Host outside `environments`: **error** "current Python platform is not compatible with the lockfile's supported environments" [run] | [unverified] |
| Brewfile | hidden: `brew bundle list` does not output it [doc] | `brew install x` ignores the Brewfile |
| Nix | `lib.optionals`: silent. `meta.platforms` miss: eval error "is not available on the requested hostPlatform", override `allowUnsupportedSystem` [src](https://github.com/NixOS/nixpkgs/blob/master/pkgs/stdenv/generic/check-meta.nix) | same error |
| Bazel | wildcard (`//...`) skips, reported as skipped | explicit target: **error**, "was explicitly requested"; `--skip_incompatible_explicit_targets` turns it into a skip [doc] |

## Axis 5: declared platform with no build

| Tool | When reported | CI check |
|---|---|---|
| mise | at lock: recorded as `unsupported_platforms`; fails with `has no build for platform` only if the platform was named via `--platform`/`lockfile_platforms` [doc](https://mise.jdx.dev/dev-tools/lock-ci.html) | `mise lock --check`, `mise install --locked` |
| aqua | at install; registry `supported_envs` suppresses it | `aqua update-checksum`, which can exit 0 on unresolved packages ([issue 5821](https://github.com/aquaproj/aqua/issues/5821)) |
| pixi | at lock (solve fails per platform) [doc/issue 6770](https://github.com/prefix-dev/pixi/issues/6770) | `--locked` |
| devbox | [unverified] | [unverified] |
| Cargo | build time on that target | only by cross-building |
| npm / pnpm | missing optional platform package surfaces at runtime [inf] | none built in |
| uv | by default a wheel-only package can lock and then fail to sync on some platform; `required-environments` moves the failure to lock time [doc](https://docs.astral.sh/uv/concepts/resolution/#required-environments) | `uv lock --check`. Users confused: [12241](https://github.com/astral-sh/uv/issues/12241) (OLD), [23271](https://github.com/astral-sh/uv/issues/23271) |
| Brewfile | install | `brew bundle check` [unverified] |
| Nix | eval (if `meta` says so) or build | per-system CI [unverified] |
| Bazel | analysis / toolchain resolution | build per `--platforms` |

## Axis 6: string vs table form, older versions

| Tool | Coexistence | Older version meets new form |
|---|---|---|
| mise | `tool = "1"` or `tool = { version, os }` | unknown option keys are not checked at read time [doc](https://mise.jdx.dev/dev-tools/tool-options.html#unknown-options), so `arch = ...` was silently ignored (discussion 8948). Before v2026.4.12, `"macos/arm64"` presumably never matched and skipped the tool [inf] |
| aqua | registry YAML | documented hazard: aqua < 2.58.0 "silently drops" `variants`, so the musl entry can win on glibc; authors must order entries [doc](https://aquaproj.github.io/docs/reference/registry-config/overrides) |
| pixi | string or table dep; `requires-pixi` gates old clients [doc](https://pixi.sh/latest/reference/pixi_manifest/#requires-pixi-optional) | unknown platform name warns so manifests can "roll forward" [src test comment] |
| devbox | list of strings, or map of string / object [doc] | [unverified] |
| Cargo | string or table; target tables separate | [unverified] |
| npm | fields on the dependency | older npm ignoring `libc` [unverified] |
| mise registry | list of selectors | a lone `!` exclusion beside `windows` "would be ignored by older floating-registry clients" [PR 17804](https://github.com/jdx/mise/pull/17804) |
| others | [unverified] | [unverified] |

## Key Findings: complaints

1. Silent skip hid a dead test suite. "we recently accidentally and silently disabled our entire test suite on Windows" [bazel 18707](https://github.com/bazelbuild/bazel/issues/18707) (2023-06, OLD, open). Counter-view in the same thread: indirect skipping "is super useful", else every target must repeat the constraint.
2. Stale allow-list. "`supported_envs` limits ... so aqua skips tbls on linux/arm64. However, tbls has published ... linux_arm64.tar.gz" [aqua-registry 62455](https://github.com/aquaproj/aqua-registry/issues/62455) (2026-10). Same class: [63806](https://github.com/aquaproj/aqua-registry/issues/63806) (2026-11).
3. Lock churn by host. "`mise lock` ... prunes lockfile entries for tools that are legitimately restricted to another OS" [mise discussion 11171](https://github.com/jdx/mise/discussions/11171) (2026-07, fixed).
4. Skip that was not applied everywhere. "`os` filter is skipped by a bare `mise install`, but naming it bypasses that filter" [mise 15819](https://github.com/jdx/mise/issues/15819) (2026-11); warnings or errors for excluded tools: [14937](https://github.com/jdx/mise/issues/14937), [discussion 6529](https://github.com/jdx/mise/discussions/6529) (2025-10), [PR 15848](https://github.com/jdx/mise/pull/15848).
5. OS-only too coarse. "there is no equivalent `arch` filter ... silently ignored" [mise 8948](https://github.com/jdx/mise/discussions/8948) (2026-04). libc: "`libc` field ignored, `musl` dependencies installed on `glibc` host" [pnpm 9654](https://github.com/pnpm/pnpm/issues/9654) (2025-06, OLD by two weeks; closed as no longer reproducing).
6. Lock pruned to one platform. "`npm` is skipping platform-specific optional dependencies" [npm/cli 4828](https://github.com/npm/cli/issues/4828) (2022, OLD, 818 reactions, closed); [pnpm 13317](https://github.com/pnpm/pnpm/issues/13317) (2026-07) "silently turning the committed lockfile into a platform-specific one".
7. Cross-host resolution of filtered packages breaks. `devbox update` on Linux errored on macOS-only packages [devbox 2458](https://github.com/jetify-com/devbox/issues/2458) (2024-12, OLD, open).
8. Declared platform list is a burden. Proposal to make pixi `platforms` and the lock optional [pixi 4457](https://github.com/prefix-dev/pixi/issues/4457) (2025-08, open).

## Contradicting evidence

- Silent skip is what some users want: mise [discussion 7352](https://github.com/jdx/mise/discussions/7352) asked that excluded tools be ignored entirely; [discussion 10895](https://github.com/jdx/mise/discussions/10895) asks for the same filter on system packages.
- Coarse OS values work for most documented examples; fine values came later (mise, April 2026).
- Cargo locks everything and never goes stale on filter edits; uv and pixi do go stale. Both models ship at scale.

## Sources

Linked inline. Docs and source read 2026-12-31. Local reproductions cover cargo, uv and npm only.
