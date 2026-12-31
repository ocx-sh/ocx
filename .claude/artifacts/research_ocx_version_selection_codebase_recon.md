# Research: codebase facts for selecting the ocx version per project or per call

**Date** 2026-12-25
**Domain** packaging
**Triggered by** https://github.com/ocx-sh/ocx/issues/897
**Expires** 2027-03-25
**Status** current
**Supersedes** none
**Feeds** .agents/discussions/ocx-version-selection.md

Read basis: commit 4fc68cbc5 (workspace 0.7.0, unreleased; latest release v0.6.8). Marks: **[read]** seen in source or a document, **[measured]** run with the installed ocx 0.6.8 in a scratch home, **[inferred]** concluded, not observed. No build or test was run. Measurements show 0.6.8 behaviour, not 0.7.0.

## 1. Startup order

1. `crates/ocx_cli/src/main.rs` calls `app::run()`; `App::run` (`crates/ocx_cli/src/app.rs:101`) reads `--color`, then `run_from` (`:110`). [read]
2. Removed-command tombstones (`app.rs:119`), before clap. [read]
3. clap parse (`:133`); a failure exits 64. [read]
4. `apply_env` (`:162`), `set_quiet` (`:167`). [read]
5. Static commands return without a `Context`: version (`:176`), completion, `self activate` (`:187`), external plugin (`:195`), bare help. [read]
6. `Context::try_init` (`:211`), update check (`:232`), managed config refresh (`:239`), toolchain drift check (`:242`), then the command (`:261`). [read]

`Context::try_init` (`app/context.rs:234`) reads environment variables (including `__OCX_ENV_STATE`), detects host capabilities and loads config (`:331`). The config loader finds the project path but does not use it (`crates/ocx_config/src/loader.rs:388`). No `ocx.toml` is parsed there. [read] The first parse is in the drift check (`app/toolchain_drift_check.rs:139`, only for some commands) or in the command itself. [read] Path selection order is `--global`, `--project`, `OCX_PROJECT`, directory walk (`crates/ocx_project/src/config.rs:419`, `loader.rs:1348`). [read]

**Commands that read the project file** [read]: `status`, `inspect`, `import`, `export`, `vendor`, `pull`, `exec`, `env`, `lock`, `add`, `remove`, `update`, `upgrade`, `init`, `patch freeze`, `shell allow`/`revoke` (path and lock), `shell state`, `direnv export` (`command/direnv_export.rs:61`), `launcher shim`, `package sign`/`verify` (trust policies only, `command/package_sign_common.rs:502`), `self activate` (global manifest, and the project in `--reconcile`), `self setup` (writes `activate`, `self_group/setup.rs:243`), `clean` and `patch sync` (registered projects).

The drift check also runs for `clean`, `index`, `login`, `logout`, `package *`, `patch` and others (`app.rs`, `should_check_toolchain_drift`). It swallows errors. [read]

**Never read it** [inferred]: `version`, `about`, `shell completion`, plugin dispatch, `launcher exec` (package launchers), `config *`, `self update`.

**Newer argv**
- Unknown flag: clap error, exit 64, before any project read. `ocx --use-version 1 status` gives `error: unexpected argument '--use-version' found`. [measured]
- Unknown subcommand: not a clap error. It becomes `External` and goes to plugin dispatch, which never reads the project. `ocx frobnicate` gives ``error: unknown subcommand 'frobnicate'; ...`` and exit 64. [measured; order read]
- Unknown flag on a known subcommand: clap 64. [inferred]

**Plugin dispatch** (`app/plugin_dispatch.rs:28`) fires at step 5. It builds its own `OCX_BINARY_PIN` (`:109`) and environment (`:190`), then `exec()` on Unix (`:91`) or spawn and wait on Windows. [read]

## 2. Parsers of `ocx.toml` and `ocx.lock`

**`ocx.toml`**: `RawProjectConfig` (`crates/ocx_project/src/config.rs:267`) has `deny_unknown_fields`. An unknown key is `invalid TOML`, exit 78, slug `project_toml_invalid` (`error.rs:132`). [read]

Measured on 0.6.8 with `[ocx]`:
```
error: <path>/ocx.toml: invalid TOML: TOML parse error at line 1, column 2 | [ocx] | ^^^ unknown field `ocx`, expected one of `tools`, `env`, `group`, `package`, `lazy-mode`, `lazy-report`, `activate`, `pinned`, `trust`, `shell`, `update`
```

**`ocx.lock`**: versions 3 and 4 (`lock.rs:71`). `LockVersionPeek` (`:62`) runs before the full parse (`:570`). Messages (`:75`), exit 78, slug `unsupported_lock_version`:
- newer: `ocx.lock version {found} was written by a newer ocx (this build reads up to version {max}); upgrade ocx`
- older: ``unsupported ocx.lock version {found}; regenerate with `ocx lock` ``

The lock structs deny unknown fields (`lock.rs:113`, `:189`). A new `[ocx]` table **without** a version bump gives `invalid TOML`, not the upgrade message: `ocx status` shows `lock: unreadable (...: invalid TOML)`. [measured with lock_version 4] On 0.6.8 the too-new message is printed twice in one error chain. [measured]

| Site | Unknown key in `ocx.toml` | Too-new lock |
|---|---|---|
| `load_project_with_lock` (`app/project_context.rs:175`): exec, env, pull, export, vendor, ... | fails 78 [read] | fails 78; `pull` [measured] |
| `load_project_for_mutate` (`:468`): add, remove, update, lock | fails 78 [read] | fails 78, lock not overwritten [inferred] |
| `ocx status` | fails 78 [measured] | exit 0, `lock: unreadable (...)` [measured] |
| `ocx shell state` | exit 0, note `the toolchain manifest does not parse, so its activate and pinned are ignored` (`shell_state.rs:252`) [measured] | exit 0, `reason: ocx.lock is absent, unreadable or unparseable` [measured] |
| `ocx shell allow` | exit 0, consents [measured] | exit 0, consents [measured] |
| Prompt hook, consent step (`activation.rs:400-402`) | not reached | lock dropped by `.ok()`; project inert: ``ocx: {dir} is not activated; run `ocx shell allow` to consent, or `ocx shell state` to see why`` [measured] |
| Prompt hook, composition (`activation.rs:623`), consented project | `?` returns an error; `activate.rs:121` logs at debug, emits nothing, exit 0 [inferred from read] | covered above |
| Hook, global `activate` mode (`activate.rs:920`) | error swallowed, default mode [read] | n/a |
| `env --global` (`command/toolchain_env.rs:350-385`) | empty environment, no error [read] | declared env only, debug log [read] |
| `launcher shim` (`command/launcher/shim.rs:292`) | swallowed [read] | swallowed [read] |
| Toolchain launchers (`ocx --project <root> exec`) | fail like `exec` [inferred] | fail like `exec` [inferred] |
| `ocx clean` over registered projects | retains everything (section 6) | retains everything |
| `patch sync` / `freeze` (`tasks/patch_sync.rs:423`) | sync warns and falls back; freeze fails `ProjectConfigUnreadable` [read] | `patch bases: skipping unreadable lock` [read] |
| Trust read for sign/verify (`package_sign_common.rs:502`) | trust-only parse; unrelated sections tolerated [read, parser not traced] | n/a |

`vendor` uses `load_project_with_lock`; it has no parser of its own. [read]

## 3. Prior art

**`requires.ocx` (config.v2)**
- `crates/ocx_config/src/document.rs:14` `Requires`, `:39` `trait RequiresGate`, `:111` 64 KiB cap, `:120` `read_table` (size and UTF-8 guard, `toml::Table`), `:138` `read_header` (raw pre-pass; reads `requires` only for chain documents). [read]
- Gate implementation: `crates/ocx_package/src/requires_gate.rs:13` `OcxRequiresGate`, using `ocx_package::version_spec`. Pre-release and dev builds of X satisfy `>=X`. [read]
- Refusal: `config layer '{reference}' cannot be applied by this ocx: {refusal}; upgrade ocx` (`managed.rs:185-191`), slug `config_requires_newer_ocx`, exit 82 (`crates/ocx_cli/src/exit/detail_rows.txt:83`). [read]
- ADR `.claude/artifacts/adr_patch_config_v2.md`: 7.5.1 grammar (line or range with `>= > <= <`, list is OR, frozen for api=1), 7.5.2 comparison, 7.8.4 gate at load. [read]

**`LockVersionPeek`** (`lock.rs:62`): private to `lock.rs` and shaped as `[metadata] lock_version`. It shows the peek-then-parse pattern; it is not reusable as a type. [read]

**Crate edges** (`scripts/crate_map.toml`): `ocx_project` may depend on `ocx_config` and `ocx_package`, so `Requires`, `RequiresGate`, `read_table` and `OcxRequiresGate` are reachable from the project tier without a new edge. `ocx_config` cannot depend on `ocx_package`, hence the injected gate. [read; usability inferred] `read_header` would not read a new `[ocx]` table as is. [inferred]

**Running version**: `crates/ocx_cli/src/app/version.rs:8` (`__OCX_BUILD_VERSION`, else `CARGO_PKG_VERSION`). [read]

## 4. Process handover

**Self update** (`.claude/artifacts/adr_self_update_handoff.md`; `crates/ocx_package_manager/src/tasks/update_check.rs`): `self_update` `:315` installs with select=false; `handoff_argv` `:465`; `hand_off_setup` `:479` resolves the binary from the composed package environment, never from `PATH`; `run_handoff` `:531` spawns and waits on every OS. [read]

**Exec primitives**: `crates/ocx_package_manager/src/launch/child_process.rs:98` `exec` (Unix `exec`; Windows spawn, wait, ignore Ctrl-C, propagate status) and `:163` `spawn_and_wait` (Unix forwards SIGINT, SIGTERM, SIGHUP). `ocx_util::child_process` holds only exit-code helpers. A lint restricts who may spawn or exec; the `Launch` wrapper carries the launch-record posture, which the self-update ADR rejected for its child. [read]

**What a handover would meet**
- `OCX_BINARY_PIN`: set or removed by `exec_env::project` (`exec_env.rs:298`). Its value comes from `binary_pin_value` (`launcher/generate.rs:416`): the installed `current` path only if it is the running binary, else the running binary. So a handed-over ocx would pin itself for its children. [read; consequence inferred]
- `trampoline_ocx_binary` (`generate.rs:503`): installed `current` first, else the running binary. A handed-over ocx that renders a toolchain would bake the **installed** ocx when one exists. [read; consequence inferred]
- `__OCX_ENV_STATE` carries root flags to children (`app/context.rs:259` region, `ocx_env/src/vars.rs`). An older target must decode what a newer parent wrote; `test/tests/test_exec_env_compat.py` covers state formats with a previous release. [read]
- Loop guard: only `__OCX_LAUNCHER_DEPTH` (`vars.rs:548`), for launchers. No "already handed over" marker exists. [inferred from search]

**Launchers**: the toolchain record holds `tier`, `project_dir`, `ocx_path` (`crates/ocx_launch/src/launch.rs:185-196`). The program is a non-empty `OCX_BINARY_PIN`, else the baked path, else the first `ocx` on `PATH` (`crates/ocx_shim/src/core.rs:277-311`). The argv is `--project <root> exec -- <name>` or `--global exec -- <name>`. [read] So a rendered project launcher runs the pinned or baked ocx, not a declared one. A handover would have to happen inside that `ocx exec`. If the handover sets `OCX_BINARY_PIN`, nested launchers of other projects and of the global tier would run the declared version too. [inferred]

**Prompt hook**: the hook body calls the installed binary by absolute path with `--offline self activate --reconcile ... 2>/dev/null`. [measured] A handover there cannot fetch and its stderr is discarded. [inferred]

## 5. Trust

- The only built-in signer is for the `ocx.sh` **index catalog** (`crates/ocx_trust/src/index_signers.rs`). There is no built-in release identity for the ocx package. [read; absence inferred from search]
- `[registries] signatures`: `if_declared` (default), `required`, `off`; an unknown value means `required` (`crates/ocx_config/src/registry.rs:55-118`; `lib.rs:306`). The doc comment says a lock-first install in a fresh home installs without the publisher check. [read]
- `decide_rounds` (`tasks/signer_rounds.rs:356`): undeclared publishers with `required` refuses (exit 81); undeclared otherwise gives no publisher check (`:394`), leaving operator `[[trust.policy]]`. A pinned install uses only the committed root's publishers. [read]
- `self update`, `self setup` and `package install` all go through the shared manager with auto-verify attached (`app/context.rs`, `ocx_setup/src/bootstrap.rs`). [inferred]
- Live `https://index.ocx.sh/p/ocx/cli.json` (2026-12-25): keys `created, deprecated_message, desc, name, owners, repository, status, tags`. **No `publishers`.** Repository `oci://ghcr.io/ocx-sh/ocx/cli`. So ocx/cli is digest-checked but not signature-checked unless an operator policy names it. [measured; conclusion inferred]
- Shell consent: the stamp holds project dir and the set of source repositories in the lock (`crates/ocx_package_manager/src/consent.rs:27-45`, `:171`, `:259-297`). Paths grant, stamp, then namespace grant. It covers no `ocx.toml` content, so a declared ocx version would be outside it. [read; last clause inferred]

## 6. Store sharing

**Versioned structures** [read]
| Structure | Marker | Unknown value |
|---|---|---|
| Launcher and shell generations (`ocx_store/src/launcher_generation.rs:12-45`) | hash of blob, schema version, revision; dirs `launchers/<G>/`, `deferred/<G>/`, `shells/default-<hex>/` | other generation |
| Launch record | `schema_version` | n/a |
| Render stamps (`state_store.rs:368`, `:387`, `:446`) | `v` 1 and 2 | treated as absent |
| Consent stamp | `v` (`clean.rs:594`) | retained |
| Config chain pointer (`ocx_config/src/chain_state.rs:270-290`) | `schema_version` | "no chain" |
| `ocx.lock` | `lock_version` | error 78 |

Packages, layers, blobs and `refs/` carry no version. [inferred from search] `website/src/content/docs/stability.md` says the disk layout under `OCX_HOME` may change in any release. [read]

**`ocx clean`** (`crates/ocx_package_manager/src/tasks/clean.rs`)
- Project roots (`:77`): live ledger entries plus `$OCX_HOME/ocx.lock`. A missing lock drops the root. **Any lock error**, including a too-new version or unknown key, and an unreadable `ocx.toml` beside a lock, gives `RetainAll` (`:99-143`, `:255`): no objects are collected. The warning for a lock error says `lock unreadable (transient I/O)`, which is wrong for a too-new lock. [read]
- `--force` reads no project lock (`:247`), so those packages are collected. [read]
- Unreadable patch rule set: `clean` keeps everything and warns (`tasks/resolve.rs:1863-1924`). [read]
- Ledger: a link whose target has no `ocx.lock` is pruned; an I/O error retains; an unreadable link aborts (`crates/ocx_project/src/registry.rs:52-76`, `:248`). [read]

**Where an older `clean` can delete what a newer version needs**
1. `retire_other_generations` (`:326`) removes every `launchers/<G'>` and `deferred/<G'>` that is not its own. `adr_unified_launcher.md:725` states this and says the other build recreates them on next use; captured paths break. [read]
2. GC walks only its own generation's `deferred/` (`garbage_collection/reachability_graph.rs`, `current_deferred`). A deferred tool present only under another generation is not seen, so blobs only it references can be collected. [inferred]
3. `retire_superseded_shells` (`:360`) removes `default-<hex>`, `.staging-*`, `.gc-*` not named by a stamp it understands. An unknown stamp version hides that home. [read; loss inferred]
4. `clean_temp` (`:539`) removes orphan temp directories without a lock file (`:559`). [read]
5. A new `refs/` kind or new GC root source unknown to the older binary would not protect its targets. [inferred]
6. New top-level directories are not walked. [inferred]

`leaf` roots come from lock digests, so a newer lock schema that stays unreadable is protected by `RetainAll`, not deleted. [read]

## 7. Tests with two versions against one home

`test/src/previous_release.py` resolves `OCX_TEST_PREVIOUS_OCX`, else `ocx-previous = "ocx.sh/ocx/cli:0.6.6_20261112175442"` (`ocx.toml:30`). Fixture `previous_ocx` (`test/tests/conftest.py:178`) shares `OCX_HOME` and registry. [read]

Users [read]: `test_compat_v06_config.py` (flat and successor config, shared local config, previous update), `test_compat_v06_patches.py` (v1/v2 patches, snapshot refusal), `test_config_upgrade.py`, `test_exec_env_compat.py` (state format, launcher and trampoline chains), `test_hardening_nesting.py`, `test_entrypoints.py`, `test_read_only_removal.py` (previous home used as is; previous `clean` fails and the new one finishes), `test_publisher_trust_previous.py`, `test_index_signature.py`, `test_metadata_forward_compat.py` (previous refuses a new `ocx.toml` table), `test_shell_activation.py`, `test_toolchain_activate.py`.

Not found [inferred from search]: an older `clean` run over newer generation data with deferred tools; a too-new lock read across two binaries.

## 8. History

- `ShimNameShadowsOcx` was removed (`adr_toolchain_activation.md`, D-4 near `:802`): a project may pin its own `ocx`; never refuse. Today an `ocx` entry in `[tools]` renders a trampoline like any name (`test/tests/test_toolchain_activate.py:557`). [read]
- A-16 (same ADR, `:855`): `PATH` order is project pin, global pin, installed binary; the `ocx` wrapper function follows the pin; the hook body stays on the installed binary. So a `[tools]` pin changes which ocx a user's `ocx` resolves to in an activated shell, while launchers and the hook still use pinned or baked paths. [read; last clause inferred]
- `adr_package_dependencies.md:48`: "OCX version pinning | Future ADR (with shims)". [read]
- `plan_update_family.md:60`, under Out of scope (`:52`): "A minimum-ocx-version field in `ocx.toml`." [read]
- `adr_servable_index_snapshot.md:448`: advisory `min_ocx_version` in the index `config.json` withdrawn by the owner 2026-08-09, because it could never be corrected and could brick clients if enforced. It concerns the index, not projects. [read]
- `.agents/discussions/patch-system-v2.md`: minimum ocx version on a successor config, later `requires.ocx`. [read]
- `.agents/discussions/ocx-version-selection.md` (State active): an old installed ocx must read this one key and dispatch. [read]

## Issue #897 checked against the code

- "A new `ocx.toml` key is a parse error naming the key": confirmed on 0.6.8. [measured]
- "`self update` enforces no built-in OCX release identity" (comment 1): consistent. [read]
- "Lock `[ocx]` table": older binaries would report `invalid TOML`, not "upgrade ocx", unless `lock_version` is bumped. [measured]
- The hazard "older clean deletes packages because it cannot read the lock": contradicted, it retains all. The deletion hazards are generation directories and `--force`. [read]
- "Run the declared version" via nesting (comment 2) was reported as working on Windows; it was not re-run here, and that install had no signature check.

## Open leads

- `ocx/cli` declares no `publishers` in the live index.
- `install.sh` and `install.ps1` are not in this checkout; their verification was not checked.
- Lock-first install in a fresh home skips the publisher check.
- 0.6.8 duplicates the unsupported-lock message.
- `clean` calls a too-new lock "transient I/O".
- Integrations (`setup-ocx`, `rules_ocx`, `find_ocx`, devcontainer) live elsewhere and were not checked.
- The comment at `crates/ocx_config/src/document.rs:7` names `ocx_script::VersionSpec`; the gate imports `crate::version_spec` inside `ocx_package` (`requires_gate.rs:9`). [read]
