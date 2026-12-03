# Research: Toolchain add-ons — competitive/vendor

## Metadata
**Date:** 2026-12-02
**Domain:** packaging
**Triggered by:** hex-discuss `toolchain-addons` — add-ons that derive editor settings, system dependencies and agent skills from package integrations
**Expires:** 2027-06-02

Method note: web fetches summarised by a small model, plus direct reads of source via `gh api`. "(src)" = read in repository source; "(doc)" = official docs; "(search-only)" = seen only in a search-result summary, not opened. Unverified claims are marked UNVERIFIED. No recommendation is made.

## Findings

### 1. Stated non-goals and maintainer rationale

**mise**
- (a) Editor settings: mise core does not write editor settings. Its IDE page says "An editor's integrated terminal, language servers, debugger and extensions can each run with a different environment", and leaves language-extension wiring to the third-party mise-vscode extension, which is "off by default; enable `mise.configureExtensionsAutomatically`". The only editor-adjacent file core generates is `.devcontainer/devcontainer.json` (`mise generate devcontainer`), whose `postCreateCommand` is `mise install`. https://mise.jdx.dev/ide-integration.html (doc). No maintainer thread declining settings-file generation was found (see negative:).
- (b) OS packages: mise now ships them, experimental. PR text by the maintainer: system packages "are deliberately **not** part of `[tools]`: they're unversioned-per-project, machine-global, get no shims, and are installed by the platform package manager"; "mise **never installs them implicitly** — only an explicit `mise system install` does (`mise install` prints a one-time hint)". apt state is read with `dpkg-query`; sudo lives in one chokepoint ("First sudo in the codebase"), `-n` probe when non-interactive, a setting can forbid elevation. https://github.com/jdx/mise/pull/10326 . Later docs rename it `[bootstrap.packages]`: "`status` does not install anything or use sudo"; "Deleting an entry from `mise.toml` never uninstalls anything"; apply "does not upgrade". https://mise.jdx.dev/bootstrap/packages/ (doc). Whether `[system.packages]` is deprecated in favour of `[bootstrap.packages]`: UNVERIFIED (search-only).
- (c) Third-party code on entry: "Treat trusting a project as trusting its code: trusted config can run commands as you." "Templates can call `exec()`, hooks and `[env]` directives run commands"; shell activation "never asks. It skips the untrusted config, warns `... is not trusted, run mise trust`". Non-goal stated: "It does not sandbox mise while it evaluates config, installs tools, or runs hooks." https://mise.jdx.dev/security.html . Paranoid mode (opt-in) hashes every project config and requires re-trust on change: https://mise.jdx.dev/paranoid.html (search-only). Advisory CVE-2026-35533: a project config could set trust-control settings itself; fix ignores `trusted_config_paths`/`yes`/`ci`/`paranoid` from non-global project config (search-only; https://osv.dev/vulnerability/GHSA-436v-8fw5-4mj8 ). A 2026.10.19 release note says shims, hooks, config writes and completion no longer trust a project without consent (search-only; https://newreleases.io/project/github/jdx/mise/release/v2026.10.19 ).

**devbox**
- (a) Editor: Devbox ships its own VS Code extension that reopens the window in the devbox shell; docs page fetch returned 404 so wording is UNVERIFIED beyond a search snippet (https://www.jetify.com/docs/devbox/ide-configuration/vscode.md). Open issue about the extension not covering tasks/debugger: https://github.com/jetify-com/devbox/issues/1001 .
- (b) OS packages: not examined. UNVERIFIED.
- (c) Plugins: `create_files` plus `init_hook` run on `devbox shell`/`run`/`services` (docs snippet, search-only). Trust prompt for plugins/directory entry: UNVERIFIED.

**pixi**
- (b) `[system-requirements]` is solver input, not a host check: "told the solver which virtual packages ... to assume were available on the solve target"; the table is now marked deprecated in favour of per-platform entries (`glibc = "2.28"`, raw `__name`). The page does not say what happens if the host fails the requirement. https://pixi.prefix.dev/latest/workspace/system_requirements/ (doc).
- (c) "Pixi disables [post-link scripts] by default ... package-provided shell or batch scripts are not allowed to run during installation unless you explicitly enable that functionality." Activation scripts run by default: "Treat `pixi shell`, `pixi run`, `pixi shell-hook`, and any automation around them as code execution boundaries"; `pixi lock/install/update` can run source-dependency build backends; "a malicious `[activation]` section in the manifest can trigger code execution when you enter the workspace, for example through direnv". https://pixi.prefix.dev/latest/security/ (doc).

**Nix / devenv**
- (c) `accept-flake-config`: "Whether to accept Nix configuration settings from a flake without prompting." https://nix.dev/manual/nix/latest/command-ref/conf-file.html (doc). A flake's own settings are consent-gated; devenv/shellHook execution model: UNVERIFIED.
- (a) devenv has no editor-settings generator found; its `files.*` option generates arbitrary project files (see axis 3).

**aqua**
- (c) "aqua doesn't execute external commands except for `go install` and `go build` to install packages"; "Only standard registry is allowed by default (Secure by default)". https://aquaproj.github.io/docs/reference/security (doc). Checksum and cosign/slsa verification are separate pages (search-only).
- (a),(b): UNVERIFIED.

**proto**
- (c) Plugins are WASM; "Plugins are downloaded and executed on your machine, so plugins configured in a local .prototools file are only loaded once that file has been trusted"; a community-tool version pin in a local `.prototools` is "security-sensitive" and applied only after trust. https://moonrepo.dev/docs/proto/plugins (search-only quote).
- (a),(b): UNVERIFIED.

**asdf**
- (c) Plugins are git repos with scripts run directly. Issue #276 describes a cloned project's `.tool-versions` naming a malicious plugin so `asdf install` runs its code; resolution UNVERIFIED. https://github.com/asdf-vm/asdf/issues/276 (search-only). Plugin-repo statement that core security policy excludes plugins: search-only, source not opened.

**rustup**
- (c) Issue by the rust-analyzer side asking for a way to disable `rust-toolchain.toml`: "we'd like to disable `rust-toolchain.toml` support, since that allows arbitrary code execution" (path-based toolchains). matklad generalised it to an "untrusted file-system" env var; maintainer kinnison proposed direnv-style `rustup set trusted`; bjorn3 objected that "That will break CI"; kinnison: trust would be required only for path-based toolchains, official toolchains still download. State: OPEN. https://github.com/rust-lang/rustup/issues/2793 (src: issue read via gh). rust-analyzer security page: "rust-analyzer assumes that all code is trusted", `rust-toolchain.toml` "can override `rustc` with an arbitrary executable". https://rust-analyzer.github.io/book/security.html (doc).
- 1.28.0: "rustup will no longer automatically install the active toolchain if it is not installed"; no rationale given on the page; current behaviour after 1.28 UNVERIFIED. https://blog.rust-lang.org/2025/03/02/Rustup-1.28.0/
- (a),(b): rustup writes no editor files; no OS-package handling found. UNVERIFIED as a stated non-goal.

**Bazel / bazelisk**
- (c) bazelisk: "will try to run a Bazel wrapper from the `tools` directory if present, instead of the Bazel version it downloaded"; `BAZELISK_SKIP_WRAPPER` disables. Version comes from `USE_BAZEL_VERSION` then `.bazelversion`. https://github.com/bazelbuild/bazelisk/blob/master/README.md (doc).
- (a) Bazel VS Code extension: locate the binary via `bazel.executable`; buildifier "installed separately". Page does not say it writes settings files. https://github.com/bazel-contrib/vscode-bazel/blob/master/README.md (doc).
- (b): UNVERIFIED.

**uv**
- Nothing found where maintainers decline editor-settings or OS-package work. A maintainer edit on https://github.com/astral-sh/uv/issues/9637 redirects an interpreter-selection problem to the Python extension setting `python.usePythonEnvironmentsExtension: true` — i.e. the fix is placed editor-side (src: gh issue body).

### 2. Editor-side pull versus manager-side push

**Pull (editor asks the manager)**
- direnv-vscode: "automatically loads the custom environment direnv provides for the workspace"; offers allow/view-then-allow for an un-allowed `.envrc`; "direnv executes arbitrary shell scripts so this extension requires trusted workspaces." https://github.com/direnv/direnv-vscode (doc).
- Nix Environment Selector: user picks a Nix file; configuration lives in `.vscode/settings.json` (`nixEnvSelector.nixFile`); restart needed to apply. Does not say it writes the setting automatically. https://github.com/arrterian/nix-env-selector (doc).
- rust-analyzer `workspace.discoverConfig`: a setting naming a `command` that "can invoke to obtain configuration ... generate rust-project.json on the fly, and regenerate it when switching or modifying projects", with `filesToWatch`; output is JSONL. The extension's own manifest declares `untrustedWorkspaces: supported false`: "rust-analyzer invokes binaries set up by its configuration as well as the Rust toolchain's binaries. A malicious actor could exploit this to run arbitrary code". (src: https://github.com/rust-lang/rust-analyzer/blob/master/editors/code/package.json ; book https://rust-analyzer.github.io/book/non_cargo_based_projects.html)
- Python: microsoft/python-environment-tools states its purpose as "locating all global Python installs and virtual environments", collected "at once" to reduce I/O and process launches (performance rationale only); lists conda, pyenv, pipenv, venv, Homebrew etc.; poetry/uv/mise not listed. https://github.com/microsoft/python-environment-tools (doc). The Python Environments extension exposes an API so "any environment manager could build an extension ... to plug-in"; its only file writes are optional shell-startup edits, revertible by a command. https://github.com/microsoft/vscode-python-environments (doc).
- CMake Tools: kits are scanned from PATH/vswhere into a user-local kits file ("will not delete entries ... only add and update"), while `CMakePresets.json` is the recommended tool-neutral, checked-in alternative; the two are never read together. (search-only; https://learn.microsoft.com/cpp/build/cmake-presets-vs and https://vector-of-bool.github.io/docs/vscode-cmake-tools/kits.html )
- Bazel VS Code: user setting for executable path (see axis 1).

**Push (manager writes into the workspace)**
- mise-vscode is itself an editor extension, but it pushes into the workspace file. Facts from source, https://github.com/hverlin/mise-vscode:
  - Setting `mise.configureExtensionsAutomatically`, default `false`: "Automatically configure extensions for the current workspace" (package.json).
  - Writes through the VS Code API, `WorkspaceConfiguration.update(key, value, ConfigurationTarget.Workspace)` (src/configuration.ts `updateVSCodeSettings`); i.e. to `.vscode/settings.json`, or the `.code-workspace` file in a multi-root workspace, with `WorkspaceFolder` target per folder when a multi-root folder is bound (src/utils/configureExtensionUtil.ts). Window-scoped keys cannot hold a folder value and fall back to workspace level.
  - Merge: per key; skip if deep-equal to current; if both old and new values are objects, `deepMerge(current, new)` (new wins on conflicts); otherwise the key is overwritten. A key the extension stops writing is removed only if its current value is a path under a mise-managed dir or the symlink folder ("what the user wrote by hand stays"). Comment preservation is delegated to VS Code's own settings writer; the extension does no text editing itself.
  - Keys written (documented table): `python.defaultInterpreterPath`, `go.goroot`, `go.alternateTools`, `shellcheck.executablePath`, `deno.path`, `bun.runtime`, `ruff.path`, `php.validate.executablePath`, `bazel.executable`, `cmake.cmakePath`, `java.jdt.ls.java.home`, `dart.sdkPath`, `zig.path` and others; values are mise shims by default, tool folders for JDK-type settings, or real binaries / symlinks depending on `configureExtensionsUseShims` / `configureExtensionsUseSymLinks`. https://hverlin.github.io/mise-vscode/reference/supported-extensions
  - Maintainer's stated reason for opt-in: "I consider that sharing the `.vscode/settings.json` file is not a good idea in general" — teammates lacking an extension cause conflicts, and per-person values are impossible; suggestions: git-ignore the file, or use symlinks with relative paths if shared. https://hverlin.github.io/mise-vscode/tutorials/settinguptheextension
  - The extension declares `untrustedWorkspaces: supported false` ("it can execute code in the workspace"); a workspace-committed mise binary needs per-binary user approval (`mise.skipWorkspaceBinaryApproval` is machine-scoped "so a project cannot enable it for you"); same for `trustOwnEditsInParanoidMode`. (src: package.json)
- Projen pushes `.vscode/settings.json`, `launch.json` and `extensions.json` from code (`project.vscode.settings.addSetting`) as ordinary generated, read-only, committed files. https://github.com/projen/projen/blob/main/src/vscode/settings.ts (src).
- Python's own history: the Python extension deprecated `python.pythonPath` in `settings.json` "to make the interpreter information system agnostic and prevent sharing the interpreter path (which commonly won't be the same across different machines)"; users had put `.vscode` in `.gitignore` because of it; replacement `python.defaultInterpreterPath` is documented for User scope. https://devblogs.microsoft.com/python/python-in-visual-studio-code-may-2020-release/ (search-only quote).
- home-manager pushes `settings.json` into the profile dir (axis 3).

Documented reasons given on each side: pull side — editor processes may have different environments from the shell (mise IDE page); performance / single discovery (PET); no committed machine-specific paths (Python, mise-vscode). Push side — editors that cannot ask a manager at all (settings with a fixed executable path); no reason stated by Projen beyond "generated config as code".

### 3. User-edited generated files

| Tool | Policy | Source |
|---|---|---|
| home-manager | Refuse by default. `checkLinkTargets` errors "Existing file '…' would be clobbered"; if content is identical, skip with warning; with `HOME_MANAGER_BACKUP_EXT` the existing file is moved to `<file>.<ext>` and a pre-existing backup is itself a collision error unless `HOME_MANAGER_BACKUP_OVERWRITE=1`; per-file `force = true` overwrites; `HOME_MANAGER_BACKUP_COMMAND` runs a custom backup. Generated files are store symlinks (read-only). | https://github.com/nix-community/home-manager/blob/master/modules/files/check-link-targets.sh , https://github.com/nix-community/home-manager/blob/master/modules/files.nix (src) |
| home-manager VS Code | Opt-in `mutableUserSettings`: parse existing `settings.json` as JSON5, merge with `jq` as `$dynamic * $static` (declared keys win), write the merged JSON back via temp file; aborts leaving file unchanged if unparseable. Because it round-trips through JSON, comments/formatting are not carried (inferred from code, not stated). | https://github.com/nix-community/home-manager/blob/master/modules/programs/vscode/mutableSettings.nix (src) |
| chezmoi | Detect and prompt. "chezmoi will detect that `~/.zshrc` has changed since chezmoi last wrote it and prompt you what to do"; `chezmoi merge` resolves with a merge tool; `create_` writes only if absent; `modify_` scripts receive current content on stdin (script-owned merge); symlink-to-source offered so program edits land in the source state. Warning: "any modifications made by the program will be lost". | https://www.chezmoi.io/user-guide/manage-different-types-of-file/ , https://github.com/twpayne/chezmoi/blob/master/assets/chezmoi.io/docs/faq/index.md |
| devenv `files.*` | Per-file `copyMode`: `symlink` (default; read-only store link, "Edits are not possible"; an existing regular file at the path prints "Conflicting file" and is left alone), `seed` ("copy ... once, only if it does not already exist ... your edits are preserved"), `copy` (writable, "overwriting it with fresh contents on every shell entry", atomic rename). State file `files.json` tracks managed files for cleanup. | https://github.com/cachix/devenv/blob/main/src/modules/files.nix (src) |
| devbox plugin `create_files` | Files under `devbox.d/` are created only if the plugin version is absent from the lockfile (so not re-created after first activation); files under hidden `.devbox/` "are always replaceable"; other paths are created only if missing (stat check). | https://github.com/jetify-com/devbox/blob/main/internal/plugin/plugin.go (src `shouldCreateFile`) |
| Projen | Read-only + regenerate. `readonly` default true; marker line "Generated by projen. To modify, edit .projenrc and run ..."; each synth rewrites the file when content differs; `committed` default true with "anti-tamper" (CI compares) ; escape hatches via `JsonPatch`, and `projen eject` makes files user-writable, removes markers and synth step. | https://github.com/projen/projen/blob/main/src/file.ts , https://github.com/projen/projen/blob/main/docs/concepts/ejecting.md (src) |
| Renovate | Branch edited by someone else: Renovate "will not destroy that work by autoclosing"; it marks the PR "- abandoned" and "will not rebase, update, or close an abandoned PR again". | https://docs.renovatebot.com/key-concepts/pull-requests/ |
| Dependabot | "By default, Dependabot will stop rebasing a pull request once extra commits have been pushed to it"; a commit-message tag lets it force-push over them; auto-rebases conflicts for 30 days. | https://docs.github.com/en/code-security/dependabot/working-with-dependabot/managing-pull-requests-for-dependency-updates |
| mise-vscode | Per-key merge into the user's own `settings.json` (see axis 2). | src |
| CMake Tools kits | Append/update only; never deletes entries. | search-only |

No tool found that uses marker blocks inside a JSON file (JSON has no block-comment convention); marker comment is used by Projen at file head for non-JSON files only (`marker` option).

### 4. Comment-preserving JSONC edits

- `jsonc-parser` (Microsoft, npm): `modify(text, path, value, options)` returns edit operations (offset, length, content) and `applyEdits(text, edits)` applies them; "If the path points to an non-existing property or item, it will be created"; `undefined` removes; formatting optional ("no formatting options, inserted code is not reformatted"). Limits stated: parse is fault-tolerant ("always check the errors list"); "multiple EditResults must not be concatenated because they might impact each other"; ESM-only. The README does not state comment preservation as a guarantee; it follows from offset-based edits (inference). https://github.com/microsoft/node-jsonc-parser (doc)
- VS Code itself writes settings through this machinery; when the file has errors it refuses: "Unable to write into user settings. Please open user settings to correct errors/warnings in it and try again." https://code.visualstudio.com/docs/configure/settings (doc)
- Rust: `jsonc-parser` (dprint) crate, v0.34.0 (2026-09-27), ~13.9M downloads; feature `cst` gives a CST that "keeps every comment and every piece of whitespace, so a document can be edited and written back out with everything the author wrote still in place" (`CstRootNode::parse`, `object_value_or_set`, `set_value`, `append`). The default build has only AST/value parsing; `cst` is an opt-in feature. https://github.com/dprint/jsonc-parser (src). Edge cases (array reordering, key removal inside comment-adjacent lines, trailing commas): UNVERIFIED.
- `json-five` (Rust, 0.3.1, ~1.58M downloads): "JSON5 parser with round-trip capabilities" (crates.io metadata). Comment-preservation depth: UNVERIFIED.
- No crates named `jsonc-edit` or `json-edit` exist on crates.io (404).
- `jq` incompatibility: `jq` cannot parse comments; home-manager works around by JSON5-parsing first and re-emitting plain JSON, which drops comments (see axis 3, inferred).
- Alternative to editing `settings.json`:
  - Precedence "later scopes override earlier": default, user, remote, workspace, workspace folder, language-specific; policy settings always override. https://code.visualstudio.com/docs/configure/settings
  - Multi-root: `.code-workspace` holds `folders`, `settings`, `launch`, `tasks`, `extensions`; "Global Workspace settings override User settings and folder settings can override Workspace or User settings"; settings affecting the whole editor are ignored at folder level. https://code.visualstudio.com/docs/editing/workspaces/multi-root-workspaces
  - Whether a tool can inject workspace-level values without writing a file in the workspace (e.g. extension-contributed `configurationDefaults`): UNVERIFIED; core registry has a `configurationDefaults` source concept (src: vscode `configurationRegistry.ts`), but its availability for workspace-scoped overrides by a third-party extension was not tested.

### 5. VS Code workspace trust

- Restricted Mode disables or limits "AI agents, terminal, tasks, debugging, workspace settings, and extensions"; extensions that have not opted in are disabled by default; the docs example is the PHP extension limiting `php.validate.executablePath` to trusted folders because overriding it could run a malicious program. https://code.visualstudio.com/docs/editing/workspaces/workspace-trust
- The set of restricted settings is not listed on that page; it is the settings tagged `requireTrustedWorkspace` (Settings editor filter `@tag:requireTrustedWorkspace`). Core registry: "When restricted, value of this configuration will be read only from trusted sources. For eg., If the workspace is not trusted, then the value of this configuration is not read from workspace settings file." (src: vscode `configurationRegistry.ts`). In the terminal module, `terminal.integrated.cwd` and `terminal.integrated.env.{osx,linux,windows}` carry `restricted: true` (src `terminalConfiguration.ts`).
- Extension side: `capabilities.untrustedWorkspaces` is `supported: true | false | 'limited'` with optional `restrictedConfigurations` (setting IDs whose workspace-defined values are withheld in Restricted Mode). "VS Code prevents running tasks in Restricted Mode"; "A command can still be called even if it is not presented in the UI", so execution must be blocked in code. Settings used "as flags to a CLI that your extension executes" are the stated attack vector. https://code.visualstudio.com/api/extension-guides/workspace-trust
- Observed manifests (src): Python extension `supported: false` ("not available in untrusted workspaces"); vscode-go `supported: false`; rust-analyzer `supported: false`; mise-vscode `supported: false`; direnv-vscode requires trust (doc). So executable-path settings written into `.vscode/settings.json` for these extensions only take effect after the folder is trusted, because the consuming extension is itself off.
- Users can override an extension's declared support with `extensions.supportUntrustedWorkspaces`.

### 6. System dependencies in package metadata

| System | Declaration | Who acts |
|---|---|---|
| conda virtual packages | `__glibc`, `__cuda`, `__osx`, `__linux`, `__archspec`; "not backed by any concrete artifact. They only exist on the client side"; names "MUST start with two underscores" (CEP 26, https://conda.org/learn/ceps/cep-0026/ ). Plugin hook registers them; `CONDA_OVERRIDE_<name>` overrides (https://docs.conda.io/projects/conda/en/latest/dev-guide/plugins/virtual_packages.html ). Pixi uses the declared values as solver inputs for a target subdir. | Client detects host, solver uses it as a constraint; solver fails if a package needs a missing one. Never installed. (consumer-fails behaviour: inferred; pixi page does not state the host-mismatch outcome) |
| Python `manylinux_x_y` | Tag promise: wheel works on distros "that use glibc version x.y or later"; installers "should install manylinux wheels on systems that have an appropriate glibc and architecture, and not otherwise." Other system libs: wheels "can only rely on external libraries that maintain a consistent ABI and are universally available". https://peps.python.org/pep-0600/ | Installer checks glibc version against tag; nothing installed. Index policy on other libs "ultimately up to individual package repositories". |
| `musllinux` | musl version obtained "by executing the musl libc shared library" and parsing its output (via `ldd` or `PT_INTERP`). "All other system-level dependency requirements rely on the community's definition" of mainstream. https://peps.python.org/pep-0656/ | Installer detects by executing a host binary; documents the rest. |
| Debian `Depends` | A package "will not be configured unless all of the packages listed in its Depends field have been correctly configured"; `Pre-Depends` forces dpkg to complete installation first; `Recommends`/`Suggests` "only used by the various front-ends to dpkg such as apt-get". https://www.debian.org/doc/debian-policy/ch-relationships.html | dpkg enforces; front-ends install. |
| Nix `buildInputs` | Build-time inputs are store paths, not host; `nativeBuildInputs` vs `buildInputs` split by platform offset; runtime deps are inferred: "Nix marks dependencies whose absolute path is present in the output as runtime dependencies" (reference scanning of output files for store-path hashes; compressed archives can hide references). https://github.com/NixOS/nixpkgs/blob/master/doc/stdenv/stdenv.chapter.md (src); https://nix.dev/manual/nix/2.22/command-ref/new-cli/nix3-why-depends (search-only) | Nix builds or fetches every input; the host is not consulted. |
| Homebrew `depends_on` | `:build` skipped when installing from bottle; `:test`; `uses_from_macos` ignored on macOS unless host older than `since:`, acts as `depends_on` on Linux; `depends_on macos: :sonoma`; `:linux`; `Requirement` symbols (e.g. `:xcode`) restrict installation to hosts meeting criteria. https://docs.brew.sh/Formula-Cookbook | brew installs formula deps; Requirements are checked on the host and block install. Exact auto-install wording not on the page (UNVERIFIED). |
| Spack externals | `externals:` in `packages.yaml`: "Spack can be configured to use externally-installed packages rather than building its own"; `buildable: false` required to forbid building; `spack external find` "can only detect packages with executables defined in `PATH`". https://spack.readthedocs.io/en/latest/packages_yaml.html | User-declared; page does not say whether the prefix is verified (UNVERIFIED). Spec guessing warning: "it may guess incorrectly". |
| CycloneDX 1.6 | Component types include `operating-system`, `platform` ("A runtime environment which interprets or executes software"), `device-driver`, `firmware`; `scope` "required" SHOULD be assumed by the consumer. No dedicated host-requirement field seen in the first 100k chars of the schema page; remainder unread. https://cyclonedx.org/docs/1.6/json/ | Descriptive. |
| SPDX 2.3.1 | Relationships `HAS_PREREQUISITE` / `PREREQUISITE_FOR`, `RUNTIME_DEPENDENCY_OF`, `DEPENDS_ON`, `REQUIREMENT_DESCRIPTION_FOR`; no statement that a consumer must act on them. https://spdx.github.io/spdx-spec/v2.3.1/relationships-between-SPDX-elements/ | Descriptive. |
| mise bootstrap packages | Declared per config, checked read-only (`status`), installed only by explicit command, sudo optional (axis 1). | Consumer checks and, on request, installs. |

## Comparison

| Tool | Writes editor settings | Checks/installs OS packages | Runs third-party code on entry/install |
|---|---|---|---|
| mise core | No; generates devcontainer.json; separate opt-in extension does the settings | Yes, experimental; explicit command only; read-only `status` | Config can; trust prompt; paranoid mode opt-in; hooks need trust |
| mise-vscode | Yes, opt-in, per-key via VS Code API, hand-written values preserved | No | Needs trusted workspace; approval for workspace-committed binary |
| devbox | Own extension (pull); plugin `create_files` writes project files | UNVERIFIED | Plugins `init_hook`; trust UNVERIFIED |
| pixi | None found | `system-requirements`/virtual packages as solver input; host mismatch outcome undocumented | Post-link off by default; activation scripts on by default |
| Nix/devenv | None found (devenv `files.*` generic) | Store inputs only; host not consulted | Flake config needs consent (`accept-flake-config`) |
| aqua | UNVERIFIED | UNVERIFIED | Runs no external commands except `go install`/`go build` |
| proto | UNVERIFIED | UNVERIFIED | WASM plugins; local `.prototools` trust-gated |
| asdf | UNVERIFIED | UNVERIFIED | Plugins run scripts; `.tool-versions` can select plugin (issue) |
| rustup | No | No | `rust-toolchain.toml` path toolchain executes project binary; trust proposal open since 2021 |
| bazelisk | No (VS Code ext. has executable setting) | UNVERIFIED | Runs repo `tools/bazel` wrapper unless skipped |
| Projen | Yes, as read-only generated committed files | n/a | n/a |
| home-manager | Yes, VS Code settings: immutable store file or opt-in JSON merge | n/a | n/a |

negative:
- No maintainer thread was found in which mise, devbox, pixi, uv, aqua, proto, asdf or rustup explicitly declined writing editor settings files; mise's position is only visible as a docs statement delegating to mise-vscode. GitHub issue search via `gh search` returned almost nothing for these terms.
- Contradicts a "package managers refuse OS packages" premise: mise now ships `[system.packages]`/`[bootstrap.packages]` with apt/dnf/pacman/brew/winget and sudo handling (experimental).
- The rustup trust issue (#2793) is unresolved after five years; no shipped mechanism found. The 1.28 auto-install change has no stated rationale and its current state was not confirmed.
- pixi's system-requirements page does not state host-mismatch behaviour; claim that pixi "checks the host" is unsupported by what was read.
- Spack, Homebrew auto-install and CycloneDX host-requirement fields: not confirmed from primary text (truncated or silent pages).
- Devbox docs URLs (vscode, creating-plugins) returned 404; devbox claims rest on source code and search snippets. devenv's docs page on `files` had no content; the source was read instead.
- Projen docs site pages `projen.io/docs/...` mostly 404/empty via fetch; source and repo docs used.
- chezmoi, Renovate, Dependabot "user edit" rows come from docs; Renovate/Dependabot rows describe PR branches, not on-disk files, so only partially comparable.
- mise advisory/release-note items and proto/asdf quotes are search-summary-only (not opened).
- Which exact keys mise-vscode writes beyond the documented table: not read from source; the table is the documentation's.
- Small-model summarisation of fetched pages may have clipped or paraphrased quotes; quotes are as returned, not independently diffed against pages.

leads:
- VS Code `configurationDefaults` / extension-contributed defaults as a way to inject editor values without touching `settings.json` — not tested.
- `.devcontainer/devcontainer.json` and Dev Container Features as the one editor-adjacent file mise core does generate — compare scope with mise's `generate devcontainer`.
- Zed/JetBrains/Neovim equivalents (`.zed/settings.json`, `.idea`, `.editorconfig`, `compile_commands.json`) — tool-neutral files read by editors (CMake presets, `rust-project.json`) as a third model.
- Python PEP 725 (external dependencies in `pyproject.toml`, `dep:` PURLs) and PEP 804 mapping — a declarative host-requirement proposal consumed by other tools; not researched.
- Conda `__virtual` package detection in rattler (source) to see exact host probes and override variables.
- Nix `nix-direnv`/flake `nixConfig` consent flow as precedent for consent-gated manifest-derived settings.
- Anti-tamper CI check in Projen (`git diff --exit-code` after synth) as a verification pattern for generated files.
- Debian `debhelper`/`dh_shlibdeps` and RPM auto-requires: derive host requirements by scanning binaries instead of declaring them.
- Claude Code / agent-skill installers writing `.claude/` or `.agents/` — out of scope here, not researched.
