# Research: Toolchain add-ons — prior art on derived artefacts and extension models

## Metadata

**Date:** 2026-12-02
**Domain:** packaging
**Triggered by:** hex-discuss `toolchain-addons` — add-ons that derive editor settings, system dependencies and agent skills from package integrations
**Expires:** 2027-06-02
**Vintage:** web scan 2026-12-02; claims marked unverified were not confirmed from a primary source

## Findings

### 1. Extension mechanism

- PATH subcommands: the contract is executable name plus argv plus inherited environment, no stdin JSON.
  - kubectl: `kubectl-foo-bar` maps to `kubectl foo bar`, longest match wins, no per-plugin variables ([kubectl plugins](https://kubernetes.io/docs/tasks/extend-kubectl/kubectl-plugins/)).
  - Cargo: `cargo-foo` is called as `cargo-foo foo ...` with a `CARGO` variable to call back; the stable data interfaces are `cargo metadata --format-version 1` and `--message-format=json` ([cargo external tools](https://doc.rust-lang.org/cargo/reference/external-tools.html)).
  - Homebrew: `brew-foo` on PATH or `cmd/foo.rb` in a tap; Ruby commands reach internals with no compatibility guarantee ([external commands](https://docs.brew.sh/External-Commands)).
  - pixi: `pixi-<cmd>` on PATH or in pixi-global directories ([secondary source](https://www.mintlify.com/prefix-dev/pixi/integration/extensions)).
- asdf: a git repository of `bin/*` scripts with `ASDF_INSTALL_PATH`, `ASDF_INSTALL_VERSION`; lifecycle hooks exist, nothing project-side ([plugin contract](https://asdf-vm.com/plugins/create.html)).
- mise Lua plugins: hooks `Available`, `PreInstall`, `EnvKeys` (required), `PostInstall`, `PreUninstall` (optional). No hook is documented as writing project files; the docs advise returning env from `EnvKeys` rather than editing user config in `PostInstall` ([tool plugin development](https://mise.jdx.dev/tool-plugin-development.html)).
- `mise generate`: eight subcommands (`config`, `devcontainer`, `git-pre-commit`, `github-action`, `task-stubs`, …), all explicit user-run commands ([generate](https://mise.jdx.dev/cli/generate.html)).
- proto WASM: guest functions with JSON in and out; host functions `exec_captured`, `fetch_json`, `load_tool_versions`; virtual paths ([proto WASM](https://moonrepo.dev/docs/proto/wasm-plugin)).
- devcontainer Features: `devcontainer-feature.json` plus `install.sh` run as root at image build; options arrive as uppercased variables; `customizations` namespaced per tool ([Features spec](https://containers.dev/implementors/features/)).
- devbox plugins: `plugin.json` with `env`, `create_files` and `shell.init_hook`; order is plugin env, user env, plugin hook, user hook ([creating plugins](https://www.jetify.com/docs/devbox/guides/creating-plugins.md), [issue 1499](https://github.com/jetify-com/devbox/issues/1499)).
- devenv: a Nix module `files` option writes JSON from attrsets, symlinked or copied on shell entry ([creating files](https://devenv.sh/creating-files/)). Stale-file cleanup not found.
- rust-analyzer: `discoverConfig` is a command whose stdout is JSONL, plus `rust-project.json` — a typed JSON contract between build system and editor ([non-cargo projects](https://rust-analyzer.github.io/book/non_cargo_based_projects.html)).

### 2. Trigger model

- Imperative hooks: mise has `enter`, `leave`, `cd`, `preinstall`, `postinstall`, and `watch_files` (checked at the prompt, not by a watcher). `postinstall` gets `MISE_INSTALLED_TOOLS` as JSON. A failing hook only warns and the remaining hooks still run. `enter` scripts are not auto-undone. Task hooks need a trusted config; `MISE_SAFE=1` disables hooks ([mise hooks](https://mise.jdx.dev/hooks.html)).
- Approval gate: direnv blocks an unapproved `.envrc` until `direnv allow` ([direnv](https://direnv.net/man/direnv.1.html)). Whether editing an allowed file re-requires approval is unverified from that page.
- Declarative re-derivation: devenv writes files from Nix on shell entry. APM's lock records `deployed_files` and per-file sha256; `apm install --frozen` replays exact commits; upstream changes flow in only via `apm update` ([APM lockfile spec](https://microsoft.github.io/apm/reference/lockfile-spec/)). Vercel `skills` keeps `skills-lock.json` with `computedHash` and commit; `skills update` moves it forward ([vercel-labs/skills](https://github.com/vercel-labs/skills)).
- Install-script history: npm still runs `install`, `postinstall`, `prepare` on install ([npm scripts](https://docs.npmjs.com/cli/v11/using-npm/scripts)). Bun is default-deny with `trustedDependencies` ([Bun lifecycle](https://bun.sh/docs/install/lifecycle)). pnpm v11 replaced `onlyBuiltDependencies` with `allowBuilds`; `strictDepBuilds` defaults to true, so unreviewed builds fail the install ([pnpm build settings](https://pnpm.io/settings/build)). Cargo: sandboxed build scripts are a project goal; maintainers say the Rust security model does not cover malicious compiler input ([goal](https://rust-lang.github.io/rust-project-goals/2024h2/sandboxed-build-script.html), [internals thread](https://internals.rust-lang.org/t/build-security/24166)).

### 3. Editor settings

- mise-vscode is an editor-side extension that reads mise. `mise.configureExtensionsAutomatically` is off by default, configures other extensions with mise tool paths, and can update workspace `.vscode/settings.json` ([setup guide](https://hverlin.github.io/mise-vscode/tutorials/settinguptheextension), [repo](https://github.com/hverlin/mise-vscode)). Exact keys and merge behaviour unverified.
- VS Code's settings writer has been reported to lose comments ([vscode#37138](https://www.github.com/microsoft/vscode/issues/37138)); current status unverified.
- CMake splits the shared `CMakePresets.json` from the user-only `CMakeUserPresets.json`, with `include` and a `vendor` map ([cmake-presets](https://cmake.org/cmake/help/latest/manual/cmake-presets.7.html)).
- devcontainer `customizations` merge by namespace: objects replaced, arrays unioned. `mise generate devcontainer` adds `hverlin.mise-vscode` ([mise source](https://docs.rs/crate/mise/latest/source/src/cli/generate/devcontainer.rs)).
- Environment instead of settings: direnv, devenv and mise all route through env.

### 4. System dependencies

- Declare-and-check: bindep reads `bindep.txt` with profile and platform selectors, exits 0 or 1, `--brief` prints missing names, never installs ([bindep](https://docs.opendev.org/opendev/bindep/latest/readme.html)). `brew bundle check` verifies a Brewfile ([brew manpage](https://docs.brew.sh/Manpage)).
- Declare-and-install: `brew bundle install`. Homebrew warns that running `brew` under sudo trusts the prefix owner with root.
- Solver constraint: pixi `[system-requirements]` is deprecated in favour of `workspace.platforms` entries; it states virtual-package assumptions (`__glibc`, `__cuda`); mismatch behaviour not documented there ([pixi](https://pixi.prefix.dev/latest/workspace/system_requirements/)).
- Root at build time: devcontainer Feature `install.sh`.
- Hermetic fetch: `rules_distroless` fetches Debian and Ubuntu packages and verifies signatures; beta ([repo](https://github.com/bazel-contrib/rules_distroless)).
- Unverified, not sourced: rosdep, conda `__glibc` detection, manylinux tags, `pkg-config`.

### 5. Agent skills

- APM (microsoft/apm): `apm.yml` plus `apm.lock.yaml`, per-file hashes, hidden-Unicode scan, `--frozen`; `apm audit` flags drift against the hashes; overwrite policy for locally edited files on plain install not documented ([APM](https://microsoft.github.io/apm/)).
- Vercel `skills`: installs to `.agents/skills/<name>` with `skills-lock.json`; copy versus symlink unstated.
- Smaller lockfile tools: [sklock](https://github.com/artieax/sklock).

## Comparison

| Tool | Extension contract | Trigger model | User-edited files |
|---|---|---|---|
| kubectl / cargo / brew / pixi | argv plus env on PATH | explicit | n/a |
| asdf | `bin/*` scripts, `ASDF_*` env | lifecycle on plugin add and update | n/a |
| mise | Lua hooks, shell hooks with env/JSON, `generate` | hooks, `watch_files`, explicit generate | `generate` writes new files; mise-vscode writes settings (opt-in) |
| proto | WASM, JSON | on install and resolve | n/a |
| devbox | `plugin.json` | activation | `create_files` copies into `devbox.d` (overwrite policy unverified) |
| devenv | Nix module | on shell entry | symlink or copy; cleanup unverified |
| devcontainer | Feature, env vars | image build | per-namespace merge |
| rust-analyzer | JSONL discovery command | editor-run | n/a |
| CMake | JSON files | tool-run | separate user file |
| APM / skills | manifest plus lock | explicit install and update | hash drift reported (`audit`) |

negative:

- Nothing found where a package manager derives `.vscode/settings.json` and preserves JSONC comments by documented design.
- Hook failures only warn in mise, so derived state can go stale silently.
- Unfetched or 404: devenv VS Code pages, devbox current plugin page, rosdep, pixi-build backend contract.
- The Cargo `build.rs` sandbox-bypass claim is unverified.

leads:

- VS Code workspace-trust API — whether trust gates extension writes.
- Nix `home-manager` file management — handling of user-edited files, a close analogue.
- `jsonc-parser` edit APIs — comment-preserving merge.
- CycloneDX/SPDX system-dependency declarations — the package-metadata route for system requirements.
- Sigstore attestations on skill packages — supply-chain trust for skills.
