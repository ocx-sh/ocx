# Research: per-tool platform filters, competitive (mise, aqua, pixi, devbox)

## Metadata

**Date:** 2026-12-31
**Domain:** packaging
**Triggered by:** how loudly to report a tool skipped on this platform, on which commands, and how values such as `linux` and `linux/amd64` are matched and validated
**Expires:** 2027-06-30
**Status:** current
**Supersedes:** none
**Feeds:** `.agents/discussions/tool-platform-filter.md`

## Direct Answer

On bulk install, activation and hooks, all four skip an excluded tool without any default-level message.
They differ on named requests, unknown values and target selection. No recommendation here.

Versions read: mise [v2026.12.22](https://github.com/jdx/mise/tree/v2026.12.22) (28b7891), aqua [v2.66.7](https://github.com/aquaproj/aqua/tree/v2.66.7) (1dfce1a), pixi [v0.87.0](https://github.com/prefix-dev/pixi/tree/v0.87.0) (058c381), devbox [0.23.3](https://github.com/jetify-com/devbox/tree/0.23.3) (7b9438b). All from December 2026.

Marks: **[run]** release binary on linux/amd64, isolated HOME. **[src]** source at the tag above. **[docs]** docs in that tree. **[inf]** inference.
devbox was not run (needs Nix, not installed): every devbox claim is [src] or [inf].

The declaration sites are not equivalent. mise: `os` on the tool entry. devbox: `platforms` / `excluded_platforms` on the package. pixi: the table the dependency sits in. aqua: `supported_envs` on the registry package; `aqua.yaml` entries have no platform field ([src](https://github.com/aquaproj/aqua/blob/v2.66.7/pkg/config/aqua/config.go)).

## 1. Output on an excluded host

| Surface | mise | aqua | pixi | devbox |
|---|---|---|---|---|
| Bulk install | `mise all tools are installed`, rc 0 [run] | `aqua i`: nothing, rc 0 [run] | `The default environment has been installed.` [run] | nothing about the package; filtered by `InstallablePackages()` [src](https://github.com/jetify-com/devbox/blob/0.23.3/internal/devbox/devbox.go#L1040) [inf] |
| Verbose/debug | `install -v`, `--debug`: no line naming it [run] | debug only: `the package isn't supported on this environment` [run] [src](https://github.com/aquaproj/aqua/blob/v2.66.7/pkg/config/extract.go#L166) | none seen | no log in the filter [src] |
| env / activate | `mise env`: PATH without it [run] | no env command [inf] | `shell-hook`: normal exports, no mention [run] | `shellenv`: no mention [inf] |
| Per-prompt hook | `hook-env`: silent, also with `--debug` [run] | none; a proxy shim | no per-prompt hook seen [inf] | none of its own; direnv calls `shellenv` [inf] |
| List / status | `ls`, `current`: empty. `status`: `none from the project` [run] | `list --installed` prints the excluded package with no mark [run]; it echoes `aqua.yaml` [src](https://github.com/aquaproj/aqua/blob/v2.66.7/pkg/controller/list/list_installed.go) | `list`: not shown. If nothing is left: `no packages found in 'default' environment for 'linux-64' platform`, rc 1 [run] | `list` prints every configured package as `* name@version`, no mark [src](https://github.com/jetify-com/devbox/blob/0.23.3/internal/boxcli/list.go#L42) |
| JSON | `ls --json`: `{}`. If that version is installed: entry with `"installed": true, "active": false`, no reason field [run] | `aqua info` (JSON) has no package list [run] | `list --json`: `[]`. `shell-hook --json`: no skip field, has `PIXI_ENVIRONMENT_PLATFORMS` [run] | `list` has no JSON flag [src] |

mise `tool <name>` shows `Tool Options: [none]` for an entry that has `os` [run].

Whole-environment exclusion in pixi is loud, unlike per-dependency exclusion. `install`, `run`, `shell-hook`, `list` with `-e mac` on linux all print, rc 1 [run] [src](https://github.com/prefix-dev/pixi/blob/v0.87.0/crates/pixi_core/src/workspace/errors.rs#L73):

```text
× the environment 'mac' does not support 'linux-64' on this machine.
  platform declarations that do not match this machine:
    - osx-arm64: requires subdir 'osx-arm64', which this machine can't run
  help: supported platforms are osx-arm64
```

`install --all` instead warns `Skipping environment(s) that do not support the current platform: <names>` [src](https://github.com/prefix-dev/pixi/blob/v0.87.0/crates/pixi_cli/src/install.rs#L216).

## 2. Named request for an excluded tool

| Tool | Request | Result |
|---|---|---|
| mise | `install shellcheck`, `install shellcheck@0.10.0`, `exec shellcheck -- true` | `shellcheck is not available on linux: its `os` option lists macos`, rc 1 [run] [src](https://github.com/jdx/mise/blob/v2026.12.22/src/cli/install.rs#L188) |
| mise | `which shellcheck` | `shellcheck is not a mise bin. Perhaps you need to install it first.`, rc 1 [run]. Installed but excluded: `is a mise bin however it is not currently active` [run]. Neither names the filter |
| mise | `x -- shellcheck` (program name, not tool) | `"shellcheck" couldn't exec process: No such file or directory`, rc 1 [run] |
| mise | `use shellcheck[os=macos]@0.10.0` on linux | installs the linux binary anyway, writes the filter, rc 0 [run] |
| aqua | `which`, `exec --`, `cp` | `command is not found` (doc code 004), rc 1; no platform mentioned [run]. A same-named program on PATH is used instead [src](https://github.com/aquaproj/aqua/blob/v2.66.7/pkg/controller/which/which.go#L40) |
| pixi | `run which jq` | `/usr/bin/jq`: falls through to the system tool, rc 0 [run]. Absent everywhere: `command not found`, rc 127 [run] |
| pixi | `list jq` (other deps present, jq excluded) | `no packages found in 'default' environment for 'linux-64' platform`, rc 1 [run] |
| pixi | `remove jq` without `--platform` | `dependency `jq` was not found in dependencies`, rc 1 [run] |
| devbox | `run <cmd>` | no platform check found; PATH lookup applies [inf] |

## 3. Value grammar and unknown values

| | mise | aqua | pixi | devbox |
|---|---|---|---|---|
| Forms | `os`, `os/arch`; string or array | `all`, GOOS, GOARCH, `GOOS/GOARCH` | platform name, subdir (`linux-64`), family, glob (`linux-*`) | exact Nix system only |
| OS names | `linux`, `macos`=`darwin`, `windows`=`win`, `unix` | `linux`, `darwin`, `windows` | `linux`, `unix`, `win`, `osx`=`macos` | `x86_64-linux`, `aarch64-linux`, `i686-linux`, `aarch64-darwin`, `x86_64-darwin`, `armv7l-linux` |
| Arch aliases | `x64`=`x86_64`=`amd64`, `arm64`=`aarch64` | none | none (conda names) | none |
| libc | not in `os` | not in `supported_envs`; `overrides[].variants` key `libc` | virtual packages on named platforms (`__glibc`) | none |
| Source | [matcher](https://github.com/jdx/mise/blob/v2026.12.22/crates/mise-util/src/platform.rs#L355-L392), [schema](https://github.com/jdx/mise/blob/v2026.12.22/crates/mise-config/src/schema/shared.rs#L23) | [matcher](https://github.com/aquaproj/aqua/blob/v2.66.7/pkg/config/registry/supported_envs.go), [enum](https://github.com/aquaproj/aqua/blob/v2.66.7/json-schema/registry.json#L738) | [selectors](https://github.com/prefix-dev/pixi/blob/v0.87.0/crates/pixi_manifest/src/target.rs#L750-L790) | [list](https://github.com/jetify-com/devbox/blob/0.23.3/internal/nix/nix.go#L133-L154) |

Unknown values:

- mise: silent exclusion. `"linus"`, `"Linux"`, `"linux/amd64/musl"` are accepted; `use` writes the last one into the file. `os = []` excludes everywhere, silently, although the schema says `minItems: 1` [run]. Only a wrong type errors: `os must be a string or array`, rc 1 [run].
- aqua: silent exclusion at runtime for `[linus]` and `[]` [run]. Only the JSON schema (closed enum) catches it, in editors and CI.
- pixi, three behaviours [run]:
  - Well-formed but unmatched selector (`linux64`, `linux-aarch64`, `Linux`, `win`, `osx-64`): warning `The target selector 'linux64' does not match any of the platforms supported by the workspace` plus `help: Add ... pixi workspace platform add ...`; lock proceeds, rc 0 [src](https://github.com/prefix-dev/pixi/blob/v0.87.0/crates/pixi_manifest/src/toml/mod.rs#L155).
  - Malformed (`linux/amd64`): error `is not a valid subdir name`, rc 1.
  - `linux` is a valid selector but not a valid declared platform (`platforms = ["linux"]` errors), and `add --platform linux` gives `'linux' is a reserved platform name`, rc 2. `add --platform linux64` gives `workspace does not define a platform named 'linux64'`, rc 1.
- devbox: `--platform` flags reject with `Unsupported platform: %s. Valid platforms are: %v` [src](https://github.com/jetify-com/devbox/blob/0.23.3/internal/nix/nix.go#L154). Hand-edited `devbox.json` is not validated ([`validateConfig`](https://github.com/jetify-com/devbox/blob/0.23.3/internal/devconfig/configfile/file.go#L247) has no platform check), and matching is string equality, so a typo in `platforms` excludes everywhere and one in `excluded_platforms` excludes nothing, both silently [src](https://github.com/jetify-com/devbox/blob/0.23.3/internal/devconfig/configfile/packages.go#L312) [inf].

aqua bare values match either axis (`amd64` = any OS). `amd64` also matches darwin/arm64 with `rosetta2` and windows/arm64 with `windows_arm_emulation` [src].

## 4. Host or selectable target; do lock, install and env agree

**mise**

- `lock --platform` selects targets and applies `os` to each [run] [src](https://github.com/jdx/mise/blob/v2026.12.22/src/cli/lock.rs#L53). Install and env have no `--platform`.
- The filter uses the compiled host, not the `arch`/`os` settings: with `os = ["linux/arm64"]` on x64, `MISE_ARCH=arm64` (setting reports `arm64`) or `MISE_OS=macos` still excludes [run] [src](https://github.com/jdx/mise/blob/v2026.12.22/src/toolset/tool_request.rs#L1103).
- `lock` writes rows only for allowed platforms, identical on any host [run].
- Disagreement: after widening `os` from `["macos"]` to `["macos","linux"]`, `mise lock --check` still says `is up to date (1 tool version, 2 platform entries)`, rc 0, while `install --locked` on linux fails `No lockfile URL found for shellcheck@0.10.0 on platform linux-x64 (--locked mode)`, rc 1 [run]. Swapping `["macos"]` for `["linux"]` gives `up to date (0 tool versions, 0 platform entries)` [run].

**aqua**

- Target is overridable by `AQUA_GOOS`, `AQUA_GOARCH`, `AQUA_LIBC` [src](https://github.com/aquaproj/aqua/blob/v2.66.7/pkg/runtime/runtime.go); `AQUA_GOOS=darwin aqua which shellcheck` resolves the excluded tool [run].
- `update-checksum` follows `supported_envs`, not the host: on linux it recorded the darwin asset only [run].

**pixi**

- `install --platform` selects a target; a platform outside the environment errors `platform 'win-64' is not part of environment 'default'` [run]. A foreign declared one warns `which this machine ('linux-64') can not run` [run].
- `lock` solves all declared platforms from any host [run].
- `list --platform osx-arm64` on linux shows the osx set under an `Installed for: linux-64` header [run].

**devbox**

- Host only (`nix.System()`); no target flag for install or shellenv found [src].

## 5. Same tool declared twice

| Tool | Rule |
|---|---|
| mise, across config files | Higher-precedence file replaces the whole entry. `mise.ci.toml` with `os=["macos"]` beat a base `os=["linux"]`; a plain string in the override removed the base filter; a child directory did the same [run] |
| mise, array in one file | Each entry has its own `os`: `[{version="0.9.0",os="macos"},{version="0.10.0",os="linux"}]` gives 0.10.0 on linux [run] |
| aqua | Lists live in the registry, so the project cannot state two for one definition [inf] |
| pixi, features in one environment | Dependencies merge: `jq==1.7.1` in one feature's `target.osx-arm64` plus `jq="*"` in another gave 1.7.1 on osx-arm64 and 1.8.2 on linux-64 [run] |
| pixi, `feature.platforms` | Disjoint lists in one environment: `lock` succeeds silently; `install -e both` then fails `does not support 'linux-64'` with an empty `supported platforms are` [run] |
| devbox | Dedup by package name, last occurrence wins, the whole entry including lists; root config is after plugins and includes [src](https://github.com/jetify-com/devbox/blob/0.23.3/internal/devconfig/config.go#L320-L350) |

## 6. Flag to set the list, and preservation on rewrite

| Tool | Flag | Rewrite |
|---|---|---|
| mise | No `--os` flag; inline option `use 'tool[os=linux]@v'` or `[os=["linux","macos"]]` [run] | `use tool@v` over an entry with `os` **drops `os`** (tried with `["macos"]` and `["linux"]`; the `# comment` stayed) [run]. `upgrade --bump` keeps `os` [run]. An excluded tool is not bumped: `All tools are up to date` [run] |
| aqua | None; `aqua gr` (registry generator) emits `supported_envs` in its output [src] | n/a |
| pixi | `add --platform <declared>` writes `[target.<p>.dependencies]`; repeatable [run] | existing tables kept; a second table is added [run] |
| devbox | `add -p/--platform`, `-e/--exclude-platform` [src](https://github.com/jetify-com/devbox/blob/0.23.3/internal/boxcli/add.go#L60-L75) | Flags append to the list; mixing the two kinds errors `cannot add any platform for package %s because it already has `excluded_platforms` defined` [src](https://github.com/jetify-com/devbox/blob/0.23.3/internal/devconfig/configfile/packages.go#L49-L125). Re-adding the same name@version leaves the entry. Legacy migration in `update` carries both lists over [src](https://github.com/jetify-com/devbox/blob/0.23.3/internal/devbox/update.go#L105-L130) |

## Evidence for and against each option

| Option | For | Against |
|---|---|---|
| Silent skip on bulk, env, hook | all four do it; no per-prompt noise | typo and intent look the same (mise, aqua, devbox); excluded name can resolve to a system binary (pixi run, aqua source) |
| Mark or reason in list/JSON | mise installed-but-excluded shows `active: false` with no cause; aqua and devbox list excluded entries unmarked, which reads as installed | no tool of the four emits a reason field, so there is no convention to copy |
| Error on named request | mise names the key and its values, rc 1 | only mise names the cause (aqua and pixi fail without naming the filter); mise itself does not on `which` or `x` (section 2) |
| Warn or error on unknown value | pixi warns with a fix hint; devbox flags reject | mise accepts any string in the matcher; a strict closed set must track new OS/arch names [inf] |
| Family and alias values | mise `unix`, `amd64`/`x64` | pixi accepts `linux` in one place and rejects it in two others |
| Selectable target | aqua env vars, pixi `--platform` | mise filter ignores its own `arch` setting, so overrides and filter can disagree |

## Corrections to the prior-art file

- mise staleness: the inference that `mise lock --check` fails on an `os` edit is wrong (section 4).
- pixi: "unknown selector warns" holds only for well-formed names; `linux/amd64` is a hard error.
- devbox: hand-edited typo was unverified; source shows it is silent.

## Not checked

devbox runtime; aqua with a remote registry or a proxy shim left by another project; `os` on mise `[tool_alias]`/registry entries; pixi `global`; lock staleness in aqua and devbox.
