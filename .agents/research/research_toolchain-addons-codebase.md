# Research: Toolchain add-ons — codebase recon

## Metadata

**Date:** 2026-12-02
**Domain:** cli
**Triggered by:** hex-discuss `toolchain-addons` — add-ons that derive editor settings, system dependencies and agent skills from package integrations
**Expires:** 2027-06-02
**Vintage:** codebase recon at `18d2f54c` (branch `qui`), read-only worker, excerpts not whole files

## Findings

### 1. "Integrations" has one meaning in the code

- Data model: `Integrations(BTreeMap<String, serde_json::Value>)`, namespace → opaque JSON payload (`crates/ocx_package/src/metadata/integrations.rs:53`). Declared as `Bundle.integrations` in package `metadata.json`. Not in `ocx.toml`.
- Validation: keys non-empty, ≤128 bytes, no control, invisible or whitespace characters (`integrations.rs:28-35`). Caps: 8 KiB per namespace, 32 KiB per map (`integrations.rs:21,25`). Only `${deps.*}` tokens allowed (`integrations.rs:41`); other `${…}` tokens are refused at publish.
- Persistence: only inside the package's `metadata.json`. No separate store, no lock field.
- Composition: `composer.rs:66` returns `admitted_integrations: Vec<(PinnedPackageRef, IntegrationEntry)>`, interface surface only (`composer.rs:125`). `--self` composes none. Rows are never merged.
- Readers: `ocx env` / `ocx package env` expose `EnvVars.integrations` (`crates/ocx_cli/src/api/data/env.rs:108-116`), always present, `[]` when empty, rows carry namespace, package and payload. `ocx inspect --closure` exposes `closure.surface.interface.integrations` and per-dep `integrations` (`crates/ocx_cli/src/api/data/package_inspect.rs:377`).
- Writers: `ocx package create` and `push`, through the publish gate `validate_for_publish`.
- Introduced by `.claude/artifacts/adr_package_integrations.md` (issue 221), amended by `.claude/artifacts/adr_interpolation_token_grammar.md` (issue 303). Research: `.claude/artifacts/research_package_integrations.md`.
- Docs: `website/src/content/docs/explanation/integrations.md`, `website/src/content/docs/reference/metadata/integrations.md`, `website/src/content/docs/integration/editors.mdx:61`.
- Same word, other meaning: the docs section `website/src/content/docs/integration/*` (Bazel, Docker, CI) is unrelated to the metadata field.
- Consumers in this repo: none found. The docs say "a tool that wants those blocks reads the array" (`editors.mdx:61`).

### 2. External subcommand resolution is shipped

- `ocx <unknown>` becomes `Command::External` (`crates/ocx_cli/src/command.rs:499`) and runs `ocx-<name>` from `PATH` via `which` (`crates/ocx_cli/src/app/plugin_dispatch.rs:63`), before `Context::try_init`.
- The child gets `argv[1..]`; the name is not re-passed (`plugin_dispatch.rs:143`).
- Environment: ambient, minus `Credential`-class variables, built by `exec_env::project` in Layer mode with nothing composed (`plugin_dispatch.rs:124-145`). Adds `__OCX_ENV_STATE` and `OCX_BINARY_PIN`.
- Exit status is propagated (`plugin_dispatch.rs:74`). A missing plugin exits 64 with the hint "install with `ocx --global add ocx.sh/ocx/<name>`" (`plugin_dispatch.rs:90-95`). Built-ins shadow plugins.
- Records: `.claude/artifacts/adr_cli_plugin_pattern.md` (status line says "Proposed", code shipped); `.claude/rules/subsystem-cli.md` § Plugin Dispatch; `test/tests/test_plugin_dispatch.py`.
- `.claude/rules/arch-principles.md` § Core vs Plugin Boundary records an owner doctrine of 2026-07-16: add-ons are `ocx-<name>` plugins, no plugin ABI ever, plugins drive operations through the CLI surface.
- A plugin is not resolved from a package at dispatch time; it must already be on `PATH`.
- No `ocx <name>` dispatch sets `OCX_PROJECT`, lock paths or a change event.

### 3. Lifecycle points — none has a hook, callback or event

- `add`, `remove`, `lock`, `update`/`upgrade` end with `commit_and_render` (`crates/ocx_package_manager/src/mutate.rs:107`), then `warn_unrendered`, then `record_activation_consent` (`crates/ocx_cli/src/command/lock.rs:86-102`, `add.rs:188-202`).
- `pull` ends with `render_and_warn` after the lock re-save, so the render stamp is the last write (`crates/ocx_cli/src/command/pull.rs:149-150`).
- The toolchain render writes launcher trampolines and links under `<home>/toolchain/`, with a stamp under `state/` (`.claude/artifacts/adr_toolchain_activation.md`).
- Per-prompt reconciliation is `ocx self activate --reconcile`; sequencing in `crates/ocx_package_manager/src/activation.rs`; `ocx shell state` reports it (`crates/ocx_cli/src/command/shell_state.rs`).
- Consent stamps: `state/projects/<key>/consent.json`, written by `ocx shell allow`, `init` and the mutating commands.
- The only post-command mechanism is the background-check hook sites in `App::run` (update, managed config, toolchain drift) and `apply_pending`. Fixed, internal, not user-extensible.

### 4. SDK surface

- `ocx_sdkgen` has `enum Lang { Rust }` only (`crates/ocx_sdkgen/src/lib.rs:155-156`); `generate_sdk(lang, documents, out)` at `lib.rs:176`. Links no `ocx_*` crate; consumes the `reports`, `errors` and `cli.json` documents as JSON.
- Ships a Rust runtime and spawn templates under `crates/ocx_sdkgen/templates/rust/`, goldens under `crates/ocx_sdkgen/tests/golden/rust/`.
- No published Rust consumer crate found; `ocx_sdkgen` has `publish = false`.
- Schemas and goldens: `crates/ocx_schema/tests/golden/{reports,errors,cli,cli-schema,metadata,project,project-lock,config,patch,execution-record,vendor-manifest}.json`; published copies under `website/src/public/schemas/<name>/v*.json`.

### 5. Managed-file writers

- Shell RC blocks (`crates/ocx_setup/src/rc_block.rs:4-18`): fenced `# >>> ocx v1 <hash> >>>`; the 8-hex hash drives a diff-gate state machine; a user-edited block exits 81 unless `--force`; `self update` runs heal-only; opt-outs persist in `[shell]`.
- `$OCX_HOME/env.*` shims: atomic write, diff-gated.
- `.envrc` (`crates/ocx_cli/src/command/direnv_init.rs:27-35`): written whole from a constant; an existing file exits 78 without `--force`; no merge.
- `ocx.toml` / `ocx.lock`: tempfile plus atomic rename under a project lock (`crates/ocx_project/src/mutate.rs`).
- Toolchain home render: staged, published by rename or link switch, with a stamp.
- CI and shell export: `ocx env --ci` and `--shell` write to the CI sink or stdout.
- `.vscode/` or agent-skill writers: none found in `crates/` by name.
- The VS Code extension lives in a separate repository, `ocx-sh/vscode-ocx` (`editors.mdx:16`), and reads the CLI.

### 6. System dependencies

- No host or system-package field in the Bundle schema.
- Platform and libc constraints live in the OCI index and `--platform`: `os/arch[/variant][+feature]`, for example `libc.glibc`, selected per host (`.claude/artifacts/adr_platform_libc_os_features.md`).
- `ocx package create` lints declared libc against ELF `PT_INTERP` (`libc_lint.rs`).

### 7. Prior discussion and records

- `.claude/artifacts/adr_cli_plugin_pattern.md`: git-style PATH dispatch; no manifest, sandbox or capability system.
- `.claude/artifacts/research_plugin_architecture.md`: plugin survey (git, cargo, kubectl, helm, gh, pixi).
- `.claude/artifacts/adr_package_integrations.md`, `.claude/artifacts/research_package_integrations.md`: the integrations field.

negative: no hit in non-test crates for `post[_-]?(lock|install|update|pull)`, `on_change`, `callback`; no `system[_ -]?(package|dep|requirement)` in `bundle.rs`; no Python or TypeScript `Lang` variant; no code consumes `integrations` outside the CLI reports.

Not checked by this lane: bodies of other `.agents/discussions/*`; the `ocx.toml` schema for a system-requirements key; about 20 files matching `.vscode|.cursor|AGENTS.md|skills/` (`ocx_sign`, `ocx_setup`, `ocx_telemetry`, `ocx_package_manager`); `exec_env.rs` and `launch.rs` "hook" matches.

leads:

- `crates/ocx_cli/src/command/contract.rs` and `cli.json` `deprecated`/`retired` — where an add-on name or env variable would need contract registration.
- `.claude/artifacts/adr_toolchain_activation.md` — the render stamp as a possible "toolchain changed" signal.
- `ShellStateReport` (`crates/ocx_cli/src/api/data/shell_state.rs:230`) — what a plugin could read for the project in effect.
- `crates/ocx_package_manager/src/tasks/resolve.rs:376-383` (`AdmittedClaims`) — how patch companions carry integrations.
