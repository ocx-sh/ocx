# Prior art: a project file that declares the tool's own version

**Date:** 2026-12-25
**Domain:** packaging
**Triggered by:** ocx-sh/ocx#897
**Expires:** 2027-06-25
**Status:** current
**Supersedes:** none
**Feeds:** .agents/discussions/ocx-version-selection.md

Question: should an installed binary only check the declared version, or fetch and start it, and what does the key look like. Evidence only, no preference.

Markers: **[old]** = source dated before 2025-06-25. **[src]** = read in source on the default branch (or the tag in the URL), not stated in docs. **[inf]** = inference from the cited code, not a documented promise.

## 1. Keys (questions 1 and 2)

| Tool | Key, place, value | Resolved value stored | On mismatch | Direction |
|---|---|---|---|---|
| Go | `go` (floor) and `toolchain` (preferred) lines in go.mod / go.work | go.mod itself; `go get` writes both | switch (default `auto`), refuse under `local` | up only [1] |
| rustup | `rust-toolchain.toml` `[toolchain] channel` (stable, date, `1.N[.P]`) or `path` | nowhere | switch and auto-install | both [2] |
| Cargo | `package.rust-version`, bare floor | manifest | refuse; `--ignore-rust-version` overrides | check only [3] |
| Bazelisk | `.bazelversion`; exact, `4.x`, `latest-N`, `fork/ver`, commit | nowhere (digest only via `BAZELISK_VERIFY_SHA256` in env/config) | switch | both [4] |
| Bazel | `module(bazel_compatibility=[">=x", "<=x", "-x"])` | MODULE.bazel | check of the running Bazel | check only [5] |
| Corepack | `packageManager: "name@x.y.z+sha224.…"`; also `devEngines.packageManager` (range allowed, `onFail`) | same file; hash optional; ranges re-resolve unless `COREPACK_ENABLE_AUTO_PIN=1` | switch; refuse if a different manager; `onFail` ignore/warn/error | both [6] |
| pnpm | `packageManager` (exact) or `devEngines.packageManager` (range); setting `pmOnFail` = download (default) / error / warn / ignore | `pnpm-lock.yaml` `packageManagerDependencies` (integrity in lock) | per `pmOnFail` | both [7][8] |
| Yarn | `yarnPath` in `.yarnrc.yml`: path to a checked-in JS release | the file in the repo | run that file; `ignorePath` opts out | both [9] |
| uv | `required-version` (PEP 440 specifier) in `[tool.uv]` / `uv.toml` | nowhere | refuse | check only [10] |
| pixi | `[workspace] requires-pixi` (version spec) | nowhere | refuse, with `pixi self-update --version` hint | check only [11][12] |
| mise | `min_version = "x"` or `{ hard, soft }` | nowhere | hard refuses with upgrade text; soft warns | floor only [13] |
| Terraform | `terraform { required_version }` | nowhere | refuse | check only [14] |
| tfenv / tenv | `.terraform-version`, or `required_version` via `min-required` / `latest-allowed` | nowhere | switch, auto-install | both [15][16] |
| Poetry | `[tool.poetry] requires-poetry` | nowhere | refuse | check only [17] |
| Gradle wrapper | `gradle-wrapper.properties`: `distributionUrl`, `distributionSha256Sum` | same file | wrapper script downloads the named distribution | both [18] |
| Maven wrapper | `maven-wrapper.properties`: URL, `distributionSha256Sum`, `wrapperSha256Sum` | same file | same as Gradle | both [19] |
| Volta | `"volta": { "node": "20.16.0", "yarn": … }` in package.json, exact | same file | shim switches Node and package managers. No key for Volta itself seen | both [20] |
| proto | `proto = "0.38.0"` in `.prototools` | `.protolock` exists for tools (unstable); whether it records proto's own pin not checked | shim dispatches to that version; only for a trusted file (v0.63+) | both [21] |
| devbox | no project key found; launcher follows latest, `DEVBOX_USE_VERSION` overrides | user cache `current-version` | launcher auto-updates and execs | user-level only [22] |

Go detail: newer `toolchain` or `go` line switches; `toolchain default` disables upgrade; a PATH binary `goX.Y.Z` is used before any download [1]. When a command meets a dependency needing newer Go it picks the oldest supported release that satisfies it (MVS) and prints why it switched [1]. Since 1.25 `go` no longer adds a `toolchain` line when it bumps `go` [23]. Before 1.21 the `go` line was advisory; 1.19.13+ and 1.20.8+ refuse `go 1.22+` [1].

## 2. Old binary, newer project file (question 3)

| Tool | Version key read first, tolerantly? | Evidence |
|---|---|---|
| Go | **Yes.** `GoModLookup` scans raw bytes for `go` and `toolchain` before any real parse | [src] [24]. Dependency go.mod files parse lax, unknown directives ignored [25] |
| Terraform | **Yes.** `sniffCoreVersionRequirements`, documented intent: read constraints "even if the config file contains constructs that might've been added in future Terraform versions"; best effort | [src] [26] |
| pixi | **Yes.** `check_requires_pixi_early` on the parsed TOML tree before deserialization. Broken TOML syntax still wins | [src] [12] |
| Poetry | **Yes.** `_ensure_valid_poetry_version` runs before `create_poetry` validation | [src] [17] |
| uv | **Added after a bug.** A newer setting made uv warn "Failed to parse" and ignore the mismatch (2026-01); fix merged 2026-04 re-checks on parse failure and reports the mismatch instead | [27][28] |
| pnpm | Documented: unreadable parts of config do not stop the switch; it drops only those parts, so it switches only if the `pmOnFail` it can read is `download` | [8] |
| Yarn | Loads core settings with `strict: false` so unknown keys are tolerated before `yarnPath` runs | [src] [9] |
| Cargo | **No.** `read_manifest` parses and deserializes the whole manifest before any `rust-version` check; newer syntax gives a parse error (e.g. `edition2024`) | [src] [29][30] |
| rustup | Unknown keys in `rust-toolchain.toml` appear ignored (serde, no `deny_unknown_fields`) [inf]. Format change did break old rustup: pre-1.23 errors `invalid channel name '[toolchain]'` | [31][2] |
| Bazelisk | Separate one-line file, nothing to parse | [4] |
| mise | `min_version` is a field of the whole-config struct; enforcement runs after files load. Whether a newer construct can hide it was not confirmed. `[_]` is a reserved free-form table | [src] [32][13] |
| Gradle, Maven, Corepack | Version lives in a file or field the older logic reads in isolation (properties file; JSON field) | [18][19][6] |

Documented promise that the key stays readable: **none found** for any tool. Closest: Go's refusal rule [1], Terraform's code comment [26], pnpm's "cannot read does not stop switching" [8].

## 3. Argument parsing, loops, controls (questions 4 and 5)

| Tool | Switch before own arg parsing? | Loop guard | Opt-out / per call | CI, offline, prompt |
|---|---|---|---|---|
| Go | **Yes** [src]; special-cases `go env GOTOOLCHAIN` / `-w` so a bad setting is escapable | `GOTOOLCHAIN_INTERNAL_SWITCH_VERSION`, `_COUNT` (max 100) | `GOTOOLCHAIN=local` / `goX`; `go env -w`; `+path` = no download | no prompt; download needs GOPROXY + sumdb [1][33] |
| rustup | **Yes**: proxy strips `+toolchain`, passes the rest [src] | `RUST_RECURSION_COUNT` | `+tc`, `RUSTUP_TOOLCHAIN`, `RUSTUP_AUTO_INSTALL=0`, `rustup set auto-install disable` | no prompt [34][35] |
| Bazelisk | **Yes** (launcher) | `BAZELISK_SKIP_WRAPPER` for the `tools/bazel` wrapper | `USE_BAZEL_VERSION`, `.bazeliskrc` | no prompt; `BAZELISK_BASE_URL` mirror [4] |
| Corepack | **Yes** (shim) | `COREPACK_ROOT` is set for feature detection | `COREPACK_ENABLE_PROJECT_SPEC=0`, `_STRICT=0`; `corepack yarn@x` | `_ENABLE_NETWORK=0`; prompts on implicit download when TTY and not CI [6] |
| pnpm (10.0.0) | **No** [src]: args parsed first; unknown command or option exits **before** `switchCliVersion` | PATH check plus absolute spawn path, added after a fork-bomb risk | `pmOnFail=ignore`, `--pm-on-fail`, env, `pnpm with` | no prompt seen [36][8] |
| Yarn | **Yes**: `yarnPath` receives raw argv | child gets `YARN_IGNORE_PATH=1` | `ignorePath` / `YARN_IGNORE_PATH` | file is in repo, no network [9] |
| uv | n/a (no switch); `uv self` exempt from the check | n/a | **no override**; `--no-config` also drops other settings | [37][38] |
| tfenv / tenv | **Yes** (proxy) | not checked | `TFENV_AUTO_INSTALL`, `TENV_AUTO_INSTALL` | [15][16] |
| Gradle / Maven | **Yes** (script passes args) | n/a | edit properties file | `--offline` skips URL validation [18] |
| proto | **Yes** (shim) | not checked | `PROTO_VERSION` | [39] |
| devbox | **Yes** (launcher execs before the CLI) | skips if already in install dir | `DEVBOX_USE_VERSION` | first run waits 5 s for latest; later checks in background [22] |
| Cargo, pixi, mise, Terraform, Poetry, Bazel | n/a, check only | n/a | Cargo `--ignore-rust-version` | [3] |

## 4. Trust of the downloaded tool (question 6)

| Tool | What verifies the download | Incidents / notes |
|---|---|---|
| Go | Toolchains are modules `golang.org/toolchain`, checked against the checksum database; download **fails** if `GOSUMDB=off`; GONOSUMDB/GOPRIVATE do not apply; hashes are not written to go.sum [1]. Sumdb public key is compiled in [40]. Builds are reproducible since 1.21 [41 **[old]**] | **CVE-2026-94447** (2026-09): a bogus `go.sum` entry plus a malicious GOPROXY bypassed the toolchain checksum; fixed by always asking sumdb [42] |
| rustup | HTTPS only; docs: does not yet validate signatures [43]. Experimental GPG check removed: it never enforced, and had implementation problems [44 **[old]**] | |
| Bazelisk | Optional `BAZELISK_VERIFY_SHA256`, set by the user; no default verification documented [4] | |
| Corepack | Hash in `packageManager` if present, else npm registry signature against keys shipped inside Corepack; `COREPACK_INTEGRITY_KEYS=0` disables; `COREPACK_ON_UNVERIFIED_DOWNLOAD` warn/error/strict [6][45] | **2025-01 npm key rotation [old]**: installed Corepack failed with `Cannot find matching keyid` for newly published versions; users set `COREPACK_INTEGRITY_KEYS=0` [46]. Fix in 0.31.0 (2025-01-27) [47]; all supported Node LTS lines carried it only by 2025-03-13 [48]. Code skips signature check when a hash is given [src] [45] |
| pnpm | Installs the pinned pnpm as a package; version 12 records it in the lockfile [7][36] | |
| Gradle / Maven | SHA-256 in the properties file, checked only on first download for Gradle [18][19]. Wrapper JAR is itself a checked-in binary; needs separate validation [18] | |
| tenv / tfenv | sha256 sums plus cosign or PGP; public key fetched from vendor URL or overridden [16][15] | tenv: signature check failed with `openpgp: key expired` (2026-04) [49] |
| proto | pin of proto honoured only after the config file is trusted [21] | |
| Yarn | code comes from the repository itself: cloning a repo means running its JS [9] [inf] | |

Lessons the sources support: keys compiled into an installed binary cannot rotate faster than users upgrade it (Corepack [46][48]); a hash in the project file does not depend on those keys (Corepack code [45]); a user-supplied override of the check becomes the workaround everyone copies ([46]); a project-controlled side input (go.sum) can undercut a transparency log if the client trusts it first ([42]).

## 5. Complaints and startup cost (question 7)

- rustup 1.28.0 (2025-03 **[old]**) removed auto-install; 1.28.1 restored it two days later after breakage reports, with `RUSTUP_AUTO_INSTALL=0` as opt-out [50][34][51].
- rustup auto-install "gets triggered too eagerly" by subcommands that only inspect; change slated for 1.30 [52].
- Homebrew shipped `GOTOOLCHAIN=local`, users asked for removal; maintainers moved to drop it (2024-12/2025-01 **[old]**) [53].
- Fedora patches the default to `local` so the distro toolchain is always used [54]. Debian's `go.env` comment block keeps auto download (partial confirmation, see limits).
- Corepack removed from Node.js 25+ after a TSC vote (2025-03 **[old]**) [55][56].
- Corepack download prompt cannot be bypassed in some cases, issue still open [57].
- pnpm: version switch hung for minutes (2024 **[old]**) [58]; `pm-on-fail=ignore` still hit the registry behind a firewall (2026-12) [59]; pnpm 10 to 12 switch produced a lockfile that failed `--frozen-lockfile` [60]; global commands followed the project pin [61].
- uv: exact pin fails every command, even `uv help`, when a package manager upgrades uv by a patch; request for an ignore flag is open (2026-10) [38]. Requests to self-bootstrap the required version are open since 2025-01 [62].
- pixi: request to provision a project-private pixi is open, design discussion active 2026-12 [63].
- Cold start latency numbers (shim overhead, shell prompt) : **none confirmed** from a primary source.

## 6. Shared state (question 8)

| Tool | Layout and stated rule |
|---|---|
| Go | One module cache for all projects and versions; concurrent `go` processes are safe; files read-only [33]. Toolchains live there as modules [1] |
| uv | Cache split into versioned buckets; a format break bumps the bucket version; "within a cache version, changes are guaranteed to be both forwards- and backwards-compatible" [64] |
| pnpm | Store path ends in a store version (`v10`), layout and lockfile versions separate [65] [src] |
| Cargo | Home shared by all cargo versions; GC (last-use DB in SQLite) deletes after 1 or 3 months; "have to pay close attention to forwards and backwards compatibility"; cargo before 1.75 does not know the new exclusive lock [66 **[old]**] |
| rustup | Separate directory per toolchain; rustup proxies "not safe for concurrent use", redesign in progress (2026-11) [67] |
| Bazelisk | Downloads under the user cache dir, safe to delete [4] |
| proto / devbox | per-version install directories [39][22] |

## Limits

- Not verified: Bazel `.bazelversion` behaviour beyond Bazelisk's README; exact Bazel enforcement default for `bazel_compatibility`; Debian's current global default (sources.debian.org returned errors); mise parse-order; loop guards in tenv and proto; Nix flakes not examined; pnpm 11/12 argument-parse order (only 10.0.0 read, 12 is a rewrite).
- "No documented promise" means none found by this scan, not proven absent.

## Sources

1. https://go.dev/doc/toolchain
2. https://github.com/rust-lang/rustup/blob/master/doc/user-guide/src/overrides.md
3. https://doc.rust-lang.org/cargo/reference/rust-version.html
4. https://github.com/bazelbuild/bazelisk/blob/master/README.md
5. https://github.com/bazelbuild/bazel/blob/master/src/main/java/com/google/devtools/build/lib/bazel/bzlmod/ModuleFileGlobals.java
6. https://github.com/nodejs/corepack/blob/main/README.md
7. https://pnpm.io/package_json
8. https://pnpm.io/settings/cli
9. https://github.com/yarnpkg/berry/blob/master/packages/yarnpkg-cli/sources/lib.ts
10. https://docs.astral.sh/uv/reference/settings/#required-version
11. https://pixi.sh/latest/reference/pixi_manifest/
12. https://github.com/prefix-dev/pixi/blob/main/crates/pixi_manifest/src/discovery.rs
13. https://github.com/jdx/mise/blob/main/docs/configuration.md
14. https://developer.hashicorp.com/terraform/language/block/terraform
15. https://github.com/tfutils/tfenv/blob/master/README.md
16. https://github.com/tofuutils/tenv/blob/main/README.md
17. https://github.com/python-poetry/poetry/blob/main/src/poetry/factory.py
18. https://docs.gradle.org/current/userguide/gradle_wrapper.html
19. https://maven.apache.org/tools/wrapper/
20. https://docs.volta.sh/guide/understanding
21. https://moonrepo.dev/docs/proto/config
22. https://github.com/jetify-com/devbox/blob/main/internal/launcher/launcher.go
23. https://go.dev/doc/go1.25
24. https://github.com/golang/go/blob/master/src/cmd/go/internal/toolchain/select.go
25. https://github.com/golang/mod/blob/master/modfile/rule.go
26. https://github.com/hashicorp/terraform/blob/main/internal/configs/parser_config.go
27. https://github.com/astral-sh/uv/issues/17609
28. https://github.com/astral-sh/uv/pull/18977
29. https://github.com/rust-lang/cargo/blob/master/src/workspace/parser/mod.rs
30. https://bugzilla.mozilla.org/show_bug.cgi?id=1974821
31. https://github.com/rust-lang/rustup/blob/master/src/config.rs
32. https://github.com/jdx/mise/blob/main/src/config/mod.rs
33. https://go.dev/ref/mod#module-cache
34. https://github.com/rust-lang/rustup/blob/master/doc/user-guide/src/environment-variables.md
35. https://github.com/rust-lang/rustup/blob/master/src/cli/proxy_mode.rs
36. https://github.com/pnpm/pnpm/blob/v10.0.0/pnpm/src/main.ts and https://github.com/pnpm/pnpm/blob/v10.0.0/pnpm/src/switchCliVersion.ts
37. https://github.com/astral-sh/uv/pull/10374 **[old]**
38. https://github.com/astral-sh/uv/issues/22967
39. https://github.com/moonrepo/proto/blob/master/crates/shim/src/lib.rs
40. https://github.com/golang/go/blob/master/src/cmd/go/internal/modfetch/key.go
41. https://go.dev/blog/rebuild **[old]**
42. https://github.com/golang/go/issues/81834
43. https://github.com/rust-lang/rustup/blob/master/doc/user-guide/src/security.md
44. https://github.com/rust-lang/rustup/blob/master/CHANGELOG.md
45. https://github.com/nodejs/corepack/blob/main/sources/corepackUtils.ts
46. https://github.com/nodejs/corepack/issues/612 **[old]**
47. https://github.com/nodejs/corepack/releases/tag/v0.31.0 **[old]**
48. https://github.com/nodejs/corepack/issues/627 **[old]**
49. https://github.com/tofuutils/tenv/issues/575
50. https://blog.rust-lang.org/2025/03/02/Rustup-1.28.0/ **[old]**
51. https://blog.rust-lang.org/2025/03/04/Rustup-1.28.1/ **[old]**, https://github.com/rust-lang/rustup/issues/4211 **[old]**
52. https://github.com/rust-lang/rustup/issues/4836
53. https://github.com/Homebrew/homebrew-core/issues/202030 **[old]**
54. https://src.fedoraproject.org/rpms/golang/blob/rawhide/f/0001-Modify-go.env.patch
55. https://github.com/nodejs/TSC/pull/1697 **[old]**
56. https://github.com/nodejs/node/pull/61207
57. https://github.com/nodejs/corepack/issues/550
58. https://github.com/pnpm/pnpm/issues/8503 **[old]**
59. https://github.com/pnpm/pnpm/issues/18824
60. https://github.com/pnpm/pnpm/issues/17303
61. https://github.com/pnpm/pnpm/issues/14048
62. https://github.com/astral-sh/uv/issues/11065 **[old]**
63. https://github.com/prefix-dev/pixi/issues/3644
64. https://github.com/astral-sh/uv/blob/main/docs/concepts/cache.md#cache-versioning
65. https://github.com/pnpm/pnpm/blob/v10.0.0/packages/constants/src/index.ts
66. https://blog.rust-lang.org/2023/12/11/cargo-cache-cleaning/ **[old]**
67. https://github.com/rust-lang/rustup/issues/988
