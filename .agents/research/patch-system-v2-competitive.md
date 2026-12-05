# Research: Organisation-wide policy and per-package adjustment in comparable package managers

## Metadata

**Date:** 2026-11-30
**Domain:** packaging
**Triggered by:** patch-system redesign discussion for OCX (centrally managed config plus package "patches" across a fleet, deterministic and reproducible). Lane: competitive/vendor. Findings only, no recommendation.
**Expires:** 2027-05-31 (re-verify; vendor docs move, several pages below are rewritten yearly)

Method and limits. Primary documentation was fetched through a summarising fetch tool, so quotes are as returned by that tool, not re-read in a browser. Documentation pages mostly carry no visible date; Microsoft Learn pages carried 2026 dates, the nix.conf page is the "latest" manual. A search-result snippet that was not followed to its page is marked `secondary`. Source ages: none of the cited primary docs is known to be older than ~18 months, except where marked `(old?)`. Questions: Q1 central layer, Q2 per-package adjustment without republish, Q3 variation, Q4 precedence/lock, Q5 visibility, Q6 deliberate refusal, Q7 pain points.

## Direct Answer

No tool combines all of: a signed or pinned central layer, per-package adjustment keyed on name+version, and a hard lock a local user cannot remove. The mechanisms split into four families:

1. Central settings layer without lock (mise, pip, uv, conda, npm, asdf, Bazel, Spack, Nix): system file at lowest precedence, user/project overrides it.
2. Central layer with an enforcement boundary outside the tool (winget Group Policy/MDM, Homebrew `brew.env` plus Workbrew, Nix `trusted-users` daemon boundary, Spack scope order, Chocolatey for Business server): the lock is OS ownership of a file or registry key, not a tool feature.
3. Per-package adjustment at the consumer side, keyed on name and version (npm `overrides`, pnpm `patchedDependencies`/`packageExtensions`, Bazel `single_version_override`, Spack `packages.yaml`, Nix `overrideAttrs`/overlays). All of these live in the consumer's own project or system config; none is distributed centrally with a signature.
4. Policy gate at the artifact proxy, keyed on package attributes (Artifactory Curation, Nexus Firewall): decides allow/block per request, does not modify the package.

## Per-tool findings

### mise
- Q1: `include` merges shared config into a project; accepts local path, `git::`, `oci::`, `zip::`; docs example "an organization can publish a baseline that every repository uses". System config `/etc/mise` exists. Refresh is on read. https://mise.jdx.dev/configuration.html (primary)
- Pinning: paranoid mode requires "an include must be pinned to a commit SHA or an OCI digest" and rejects local includes. Includes inherit the including file's trust. Same page (primary).
- Q2: no adjustment of a third-party tool's behaviour; `[env]`/`[tools]` per project. `[plugins]` pins plugin repos. Same page.
- Q3: `MISE_ENV`/`-E` env files (`mise.production.toml`), platform environments, `.miserc.toml` can add but not remove environments. Same page.
- Q4: order system < global < project (root down to cwd); `config.override.toml` in `~/.config/mise` beats everything incl. `mise.local.toml`. System config "has the lowest precedence". Some settings (`paranoid`, `trusted_config_paths`) are "global only": project files cannot set them. No lock against the user was found. https://mise.jdx.dev/configuration/settings.html (primary, page read only to char 100000 of 236000)
- Q5: `mise trust` records trust per path; lockfile `mise.lock` with `[tool_config] locked = true` forces lockfile resolution for tools. No "why was this value chosen" command found in the pages read.
- Q6: none found. Q7: a search for an admin-lock request in the mise tracker found none (secondary: search only).

### asdf
- Q1: `.asdfrc` per user (`ASDF_CONFIG_FILE` to relocate); `.tool-versions` per directory. The page describes no system/central config. https://asdf-vm.com/manage/configuration.html (primary)
- Q2: none. Plugin short-name registry can be disabled (`disable_plugin_short_name_repository`). Q3: `.tool-versions` per directory only. Q4: only one documented precedence rule (`ASDF_CONCURRENCY` over `.asdfrc`). Q5-Q7: nothing found.

### Nix / NixOS / home-manager / nix-darwin
- Q1: `/etc/nix/nix.conf` system, user file, `NIX_CONFIG`; `include`/`!include`; `extra-` appends to list settings. https://nix.dev/manual/nix/latest/command-ref/conf-file.html (primary). Distribution of the file itself is out of scope for Nix: NixOS/nix-darwin generate it from a declarative config applied by `darwin-rebuild switch` (nix-darwin manual, primary, rollback text not seen).
- Pinning/signing: store objects accepted if signed by a key in `trusted-public-keys` (default `cache.nixos.org`) or content-addressed. Same page.
- Q2: three levels. `<pkg>.override` (function args), `<pkg>.overrideAttrs` (preferred), overlays `final: prev:` keyed on attribute name; `permittedInsecurePackages` keyed on `name-version`; `allowUnfreePredicate`. https://nixos.org/manual/nixpkgs/stable/#chap-overrides (primary, read to char 100000 of 474960). Doc states unfree and custom-configured packages are "not cached" so are built locally.
- Q3: overlays and modules composed; order of overlays "can be significant". Flakes ignore `config.nix` ("pass `config` directly").
- Q4: later settings overwrite earlier; command line wins. Lock = daemon boundary: `trusted-users` default `root`, "essentially equivalent to giving that user root access"; unprivileged users limited to `trusted-substituters`; `post-build-hook` only in global `nix.conf` or by trusted users. `accept-flake-config` default false. (primary, nix.conf page)
- Q5: derivation hash changes with any override (secondary, Discourse threads below); `nix-diff` is the community tool.
- Q6: Q7:
  - NixOS/nix#9649, open since 2023-12: `accept-flake-config` lets a flake run commands as root; maintainer: many settings incl. `substituters` allow arbitrary code as root, so splitting settings into permission groups is hard. https://github.com/NixOS/nix/issues/9649 (primary)
  - Override rebuild/cache cost: https://discourse.nixos.org/t/customizing-cflags-rebuilds-too-much/60506 and https://discourse.nixos.org/t/does-overridden-pkgs-still-cache-hit/73875 (secondary, snippets only)
- home-manager manual page fetched was a stub; no claims made about it.
- nix-darwin Homebrew integration: `homebrew.onActivation.cleanup = "check"` aborts activation if unlisted packages are installed; taps default `trusted = false`. https://nix-darwin.github.io/nix-darwin/manual/index.html (primary, partial)

### Homebrew (Brewfile, MDM)
- Q1: `brew.env` files: `/etc/homebrew/brew.env`, `${HOMEBREW_PREFIX}/etc/homebrew/brew.env`, `$XDG_CONFIG_HOME/homebrew/brew.env` or `~/.homebrew/brew.env`. https://docs.brew.sh/Manpage (primary). Delivery is by MDM script (Fleet guide, secondary: https://fleetdm.com/guides/block-homebrew-packages-on-macos). No signing.
- Q2: no per-package behaviour patches. `HOMEBREW_FORBIDDEN_FORMULAE`, `_CASKS`, `_TAPS` refuse install "if it or any of its dependencies is on this list"; `HOMEBREW_FORBIDDEN_OWNER` names who set the policy for the error message. Same Manpage.
- Q3: Brewfile (`HOMEBREW_BUNDLE_FILE`, global Brewfile) with `HOMEBREW_BUNDLE_*_SKIP`. Same page.
- Q4: user-specific beats prefix beats system; `HOMEBREW_SYSTEM_ENV_TAKES_PRIORITY` reverses for the system file. Same page. Weakness: a university MDM slide deck warns users with sudo can override (secondary, https://downloads.lib.utah.edu/media_streaming_presentation_documents/pdf/mac_mgrs/20251015_mm/2025.10.15_mm_homebrew.pdf).
- Q5: blocked install prints the forbidden-by message. Workbrew (commercial): console-declared "Forbidden Formulae" policies per device group, can auto-uninstall violators; audit not described on the page. https://workbrew.com/docs/declare-policies-to-block-software-packages (primary vendor)
- Q6: Homebrew docs state "HOMEBREW_ALLOWED_TAPS" not found on the Manpage fetch (unsourced). Q7: see Q4.

### Chocolatey (incl. Chocolatey for Business / Central Management)
- Q1: `choco config get|set|unset` edits the local `chocolatey.config`; the page says nothing on locking or central management. https://docs.chocolatey.org/en-us/choco/commands/config/ (primary). Central Management (C4B only): server (Database, Service, Website) plus an Agent per endpoint, "Deployment Plans through groups and collections", reporting and auditing. https://docs.chocolatey.org/en-us/central-management/ (primary). Whether it pushes configuration (vs package deployments) is not stated on that page.
- Q2-Q7: not sourced. The features/config page returned 404; package-parameter and source-priority behaviour not verified.

### Scoop
- Buckets are Git repos of JSON manifests; `scoop bucket add`; `buckets.json` lists known buckets. https://github.com/ScoopInstaller/Scoop/wiki/Buckets (primary). The page has no admin restriction or policy content.
- Config keys, system config and restriction: not sourced (the wiki config page fetch returned only an index).

### winget (Group Policy / Intune)
- Q1: ADMX-backed policies, Windows 11 22H2+, registry `Software\Policies\Microsoft\Windows\AppInstaller`, delivered by GPO or MDM (SyncML). https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-desktopappinstaller (primary, page dated 2026-10)
- Q2: no per-package adjustment. Policies gate features and sources: `EnableAdditionalSources` (sources "added ... and can't be removed"), `EnableAllowedSources` (only listed sources may be added/removed), `EnableDefaultSource`, `EnableMicrosoftStoreSource`, `EnableHashOverride` (can users override SHA256 validation), `EnableLocalManifestFiles`, `EnableSettings` (can users change settings), `EnableExperimentalFeatures`, `EnableWindowsPackageManagerConfiguration`, `SourceAutoUpdateInterval`. Same page.
- Q3: device scope only (`Device`, no `User`). Q4: policy wins over user settings ("This won't override any policy settings"); the lock is the Windows policy store. Q5: source definitions exported by `winget source export` (same page).
- `winget configure` applies a DSC YAML (`test`, `show`, `list`, `export` subcommands) with a warning to review a configuration file before running. https://learn.microsoft.com/en-us/windows/package-manager/winget/configure (primary, dated 2026-07). It is per-machine desired state, not policy.

### Conda / conda-forge
- Q1: `.condarc` search from system paths (`/etc/conda/.condarc`, `/var/lib/conda/.condarc`, `C:/ProgramData/conda/.condarc`) then `$CONDA_ROOT`, user, env, `$CONDARC`. https://docs.conda.io/projects/conda/en/stable/user-guide/configuration/use-condarc.html (primary)
- Q4: env vars `CONDA_*` beat all files; CLI highest; merge rules "Lists - merge, Dictionaries - merge, Primitive - clobber". Admin override only by placing `.condarc` in the root environment of an admin-controlled install.
- Q2: `allowlist_channels`/`denylist_channels`, "The denylist takes precedence over the allowlist"; `channel_settings` per channel (auth, `exclude_newer`); `channel_alias` plus `default_channels` for on-prem mirror. https://docs.conda.io/projects/conda/en/stable/user-guide/configuration/settings.html (primary). No per-package patch mechanism in the pages read (conda-forge repodata patching is a different, channel-side mechanism not researched).
- Q6/Q7: page states no lock-down mechanism; unsourced beyond that.

### pip / uv
- pip: locations Global (`/etc/pip.conf`, `C:\ProgramData\pip\pip.ini`), User, Site (`$VIRTUAL_ENV/pip.conf`), then `PIP_CONFIG_FILE`; each file overrides earlier; env vars and CLI above files; `PIP_CONFIG_FILE=os.devnull` disables all config. `pip config debug` shows paths. https://pip.pypa.io/en/stable/topics/configuration/ (primary). Q4: no lock; the page is silent on locking. Q7: Discourse thread on a global index config notes index remapping is one of few ways to enforce (secondary, https://discuss.python.org/t/adding-a-global-config-to-specify-package-indexes/8599).
- uv: project `uv.toml`/`pyproject.toml`, user `~/.config/uv/uv.toml`, system `/etc/uv/uv.toml` or `%PROGRAMDATA%\uv\uv.toml`; project beats user; files merge, arrays concatenate with project first; only first system file is used; `--no-config`, `--config-file`. `uv tool` ignores local config. https://docs.astral.sh/uv/concepts/configuration-files/ (primary). The page says nothing enforces org-wide settings; bypass flags exist.
- Q2 for both: constraints/overrides files exist but were not researched here.

### npm / pnpm
- npm `.npmrc`: per-project, per-user, global, built-in ("unchangeable ... kept consistent across updates"); env interpolation `${VAR}`; full precedence not given on the page; no locking. https://docs.npmjs.com/cli/v11/configuring-npm/npmrc (primary)
- npm `overrides`: keyed on package name, optional version/range, nested by parent; `$name` references; "Overrides are only considered in the root `package.json`". https://docs.npmjs.com/cli/v11/configuring-npm/package-json#overrides (primary)
- pnpm: settings from CLI, env, `pnpm-workspace.yaml`; only auth/registry/TLS/proxy/`local-address` read from `.npmrc`. https://pnpm.io/settings (primary). `patchedDependencies` key: exact `name@version` (highest priority), version range, or name only; "A patch that fails to apply fails the install"; `allowUnusedPatches` default false; "Avoid overlapping version ranges". https://pnpm.io/cli/patch (primary). `packageExtensions`, `overrides`, `globalPnpmfile` named but not described in pages read.
- Q7: npm/cli#4834 "Overrides are not applied correctly with workspaces": open since 2022-05, Priority 1, ~90 reactions, no maintainer technical answer in thread. https://github.com/npm/cli/issues/4834 (primary). Maintainer closed #4557 as "working as designed" (secondary snippet).

### Bazel
- `.bazelrc` order: system `/etc/bazel.bazelrc`, workspace, home, `BAZELRC`, `--bazelrc`; `import`/`try-import`; named `build:name` configs; specific command beats `common`; CLI beats files; `--nosystem_rc`, `--ignore_all_rc_files` let a user drop the system file. https://bazel.build/run/bazelrc (primary). Page documents no enforcement option.
- Module overrides: "Only the root module's overrides take effect"; `single_version_override(module_name, version, registry, patches, patch_cmds, patch_strip)`; patches are labels in the root project's source tree, applied in list order; `multiple_version_override`; non-registry overrides remove the module from version resolution. https://bazel.build/external/module and https://bazel.build/rules/lib/globals/module (primary). Keyed on module name (and optionally version).
- Registries: `--registry` repeatable, earlier wins, setting it removes BCR unless re-added; registry `source.json` carries `integrity` for archive plus per-patch and per-overlay integrity checksums; `patches/` and `overlay/` dirs. https://bazel.build/external/registry (primary). So Bazel has a registry-side patch (published with integrity) and a root-side patch (not centrally distributed).
- Note: the fetch tool claimed `archive_override` has no `patches` parameter; this contradicts my recollection of the Bazel API, treated as unverified and not used.

### Spack
- Q1/Q4: scopes lowest to highest: defaults, system (`/etc/spack/`), site, plugin, user (`~/.spack/`), spack, environment, custom (`-C/--config-scope`), command line. Simple keys replaced; lists prepended; `::` discards lower scopes; `+:`/`-:` prepend/append. Includes via `include.yaml` or `include:` in `spack.yaml`. https://spack.readthedocs.io/en/latest/configuration.html (primary). No lock: the highest scope wins.
- Q5: `spack config blame` annotates each setting with its source file, `_builtin`, or `command_line`. Same page. This is the one explicit "why" command found.
- Q2: `packages.yaml` per-package `require`, `prefer`, `conflict` (`spec` mandatory, `when` and `message` optional), keyed on Spec syntax (name, `@version`, `%compiler`, `+variant`); `all:` defaults ignored for a package with its own `require`; `externals` with `prefix`; `buildable: false`. "Preferences cannot overcome explicit constraints." `when` conditions: Spack "may actively avoid the triggering condition". https://spack.readthedocs.io/en/latest/packages_yaml.html (primary)
- Q3: environments (`spack.yaml`), platform-specific include paths.

### JFrog Artifactory / Curation
- Q1: policies live on the server; Curation Federation pushes "policies, conditions, and Catalog labels from a controller site to follower sites". https://docs.jfrog.com/security/docs/curation-intro (primary). Client side is "Set Me Up" snippets (secondary, search results).
- Q2: policy conditions on package attributes: malicious code, CVEs, licences, "aging or abandoned packages", allowlist. Blocked request returns HTTP 403 and does not fall through a virtual repo's other sources; each policy takes one condition, Block or Dry Run action (secondary, search-result summary, https://docs.jfrog.com/security/docs/on-demand-curation). "Compliant Version Selection" serves the highest version passing policy (primary).
- Q5: audit and waiver detail not on the page fetched. Q6/Q7: not sourced. Client-side npm `min-release-age` mismatch noted in one JFrog article snippet (secondary, contradictory on default; unverified).

### Sonatype Nexus Repository Firewall
- Policies are conditions in constraints; repository modes Audit Only, Quarantine, PCCS (policy-compliant component selection); quarantine blocks download; waivers tied to condition, stage, inheritance, scope up to Root Organization; auto-release; Success Metrics dashboard. All secondary (search-result summaries of help.sonatype.com; the primary firewall page returned 404).
- Q7: Sonatype support article reports concurrent Docker pulls can bypass quarantine under Fail Open mode (secondary, https://support.sonatype.com/hc/en-us/articles/47831681413523).

### Docker / containerd registry mirror and certificates
- Docker: `registry-mirrors` in `/etc/docker/daemon.json`; docs say "Only the central Hub can be mirrored" and "currently not possible to mirror another private registry". https://docs.docker.com/docker-hub/image-library/mirror/ (primary; age unknown, may be dated)
- Docker certs: `/etc/docker/certs.d/<registry[:port]>/` with `ca.crt`, `client.cert`, `client.key`; on Linux custom roots are merged with system roots; on Windows Server system roots are used only if no custom roots. https://docs.docker.com/engine/security/certificates/ (primary)
- containerd: `config_path` (`/etc/containerd/certs.d`), one directory per registry host with `hosts.toml`, `_default` fallback, no daemon restart; `server`, `[host."..."]` mirrors tried in order and upstream last; `capabilities` pull/resolve/push ("A public mirror should never be trusted to do a resolve action"); `ca`, `skip_verify`, `override_path`, `[header]`; nested mirrors unsupported. https://github.com/containerd/containerd/blob/main/docs/hosts.md (primary). Keyed on registry host name.

## Comparison table (questions 1-6)

| Tool | Q1 central layer, delivery, pinned/signed | Q2 per-package adjust, keyed on | Q3 variation | Q4 precedence / lock | Q5 visibility | Q6 deliberate refusal |
|---|---|---|---|---|---|---|
| mise | `/etc/mise`; `include` of git/oci/zip; paranoid pins SHA or OCI digest | no (tool env only) | env files, platform envs | system lowest; user override file wins; no lock; some global-only settings | `mise trust`, `mise.lock` | none found |
| asdf | none documented | no | per-directory `.tool-versions` | one rule only | none | none found |
| Nix | `nix.conf` + declarative NixOS/darwin; signed store paths | override/overlay on attr name; insecure by `name-version` | modules, overlays, flakes | later wins; lock = `trusted-users` daemon boundary | derivation hash change | `accept-flake-config` default false |
| Homebrew | `brew.env` via MDM script; unsigned | forbid lists by formula/cask/tap only | Brewfile, `*_SKIP` | user beats system (reversible); root can edit | error names admin | none found |
| Chocolatey | local `chocolatey.config`; C4B server+agent | not sourced | groups/collections (C4B) | not sourced | C4B reporting | not sourced |
| Scoop | buckets (git) | not sourced | not sourced | not sourced | not sourced | not sourced |
| winget | GPO/MDM registry policy, 22H2+ | no; gates sources and features | device scope | policy beats user settings; OS-enforced | `source export` | hash override gate |
| Conda | system/root/user `.condarc`; env vars | channel allow/deny; no patch | per-env `.condarc` | env var > files; lists merge; no lock documented | none found | none found |
| pip / uv | `/etc/pip.conf`, `/etc/uv/uv.toml` | no | venv/project file | files layered; bypass by devnull / `--no-config` | `pip config debug` | none found |
| npm / pnpm | `.npmrc` layers; built-in file | `overrides`, `patchedDependencies` on name+version/range | workspace file | root-only overrides; no lock | lockfile | npm: nothing outside root |
| Bazel | `/etc/bazel.bazelrc`; registry-side patches with integrity | `single_version_override` on module+version | `build:name` configs | root module only; user can disable system rc | module lock | non-root overrides ignored |
| Spack | system/site/user/env scopes, include files | `packages.yaml` on spec incl. `when:` | scopes, platform includes | higher scope wins; `::` replaces | `spack config blame` | `buildable:false` |
| Artifactory / Nexus | server-side policy; federation (JFrog) | proxy gate on package attributes | per repo / stage | server is the authority | audit metrics, waivers | 403 no fall-through (JFrog) |
| Docker / containerd | `daemon.json`, `certs.d`, `hosts.toml` per host | no | per registry host | mirror order, upstream last | none found | Docker: Hub-only mirror |

## negative:
- No Chocolatey config-feature, Scoop config, JFrog block/audit, and Nexus primary pages were retrieved (404s or index stubs); those rows are empty, not "none".
- Homebrew `HOMEBREW_ALLOWED_TAPS` was not found in the Manpage text read; `HOMEBREW_NO_INSTALL_FROM_API` found.
- No tool in this set was found with a central layer that a local administrator-level user cannot override and that is also signed; closest are OS-enforced policy stores (winget) and the Nix daemon boundary.
- No maintainer statement of the form "we refuse central org config" was found for any tool; the refusals found are structural (npm root-only overrides, Bazel root-module-only, Nix per-setting trust).
- No postmortem specific to a central-config rollout was found; pain points are issues (npm#4834, Nix#9649) rather than incident reviews.
- Fetch tool summaries are lossy; the `archive_override` patch claim conflicted with recollection and was dropped.
- Docker mirror page may predate current Docker behaviour (age unknown).
- conda-forge repodata patching, pip constraints, Spack `include` with remote URLs were not researched.

## leads:
- Spack `config blame` and scope model: closest precedent for a "why" view over layered config; read `spack config` source and docs on `include` with remote URLs.
- Bazel registry `source.json` patches with integrity: precedent for patches published once with a checksum and consumed by every client; compare to root-only `single_version_override`.
- mise `include` `oci::` with paranoid digest pin: direct neighbour feature; check mise tracker for requests on lock or enforcement.
- Workbrew: how a vendor layered policy, delivery and audit on top of Homebrew's `brew.env`; look at their architecture posts.
- Nix `trusted-substituters` / `accept-flake-config` threads (#9649, #11066): how permission groups for settings were argued.
- npm `min-release-age` and JFrog "immaturity": release-age policy as a gate; separate lane.
- Chocolatey Package Internalizer / package parameters: per-package adjustment in a Windows manager; needs working docs URLs.
- conda-forge repodata patches: channel-side metadata patching keyed on package+version.
- Kubernetes/OCI: `containerd` `hosts.toml` hot reload without restart as a refresh model.

## Sources

| Source | Type | Date | Relevance |
|---|---|---|---|
| https://mise.jdx.dev/configuration.html | Docs | undated (current) | layers, include, paranoid |
| https://mise.jdx.dev/configuration/settings.html | Docs | undated, partial read | global-only settings |
| https://nix.dev/manual/nix/latest/command-ref/conf-file.html | Docs | current | nix.conf, trusted-users |
| https://nixos.org/manual/nixpkgs/stable/#chap-overrides | Docs | current, partial read | overrides, overlays |
| https://github.com/NixOS/nix/issues/9649 | Issue | 2023-12, open | accept-flake-config risk |
| https://docs.brew.sh/Manpage | Docs | current | brew.env, forbidden lists |
| https://workbrew.com/docs/declare-policies-to-block-software-packages | Vendor docs | undated | managed Homebrew policy |
| https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-desktopappinstaller | Docs | 2026-10 | winget policies |
| https://learn.microsoft.com/en-us/windows/package-manager/winget/configure | Docs | 2026-07 | winget configure |
| https://docs.conda.io/projects/conda/en/stable/user-guide/configuration/use-condarc.html | Docs | current | condarc |
| https://pip.pypa.io/en/stable/topics/configuration/ | Docs | current | pip config |
| https://docs.astral.sh/uv/concepts/configuration-files/ | Docs | current | uv config |
| https://docs.npmjs.com/cli/v11/configuring-npm/package-json#overrides | Docs | current | npm overrides |
| https://github.com/npm/cli/issues/4834 | Issue | 2022-05, open | overrides with workspaces |
| https://pnpm.io/cli/patch | Docs | current | patchedDependencies |
| https://bazel.build/run/bazelrc | Docs | current | rc layering |
| https://bazel.build/external/module | Docs | current | module overrides |
| https://bazel.build/external/registry | Docs | current | registry patches |
| https://spack.readthedocs.io/en/latest/configuration.html | Docs | current | scopes, blame |
| https://spack.readthedocs.io/en/latest/packages_yaml.html | Docs | current | requirements, when |
| https://docs.jfrog.com/security/docs/curation-intro | Docs | current | Curation |
| https://containerd.io hosts doc: https://github.com/containerd/containerd/blob/main/docs/hosts.md | Docs | current | hosts.toml |
| https://docs.docker.com/engine/security/certificates/ | Docs | current | certs.d |
| https://docs.docker.com/docker-hub/image-library/mirror/ | Docs | age unknown | Hub-only mirror |
| https://asdf-vm.com/manage/configuration.html | Docs | current | asdf config |
| https://docs.chocolatey.org/en-us/central-management/ | Docs | current | CCM overview |
