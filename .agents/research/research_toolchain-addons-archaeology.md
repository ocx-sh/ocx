# Research: Toolchain add-ons — repo archaeology

## Metadata
**Date:** 2026-12-02
**Domain:** cli
**Triggered by:** hex-discuss `toolchain-addons` — add-ons that derive editor settings, system dependencies and agent skills from package integrations
**Expires:** 2027-06-02

Paths are relative to the repo root. ADR = `.claude/artifacts/adr_package_integrations.md` unless stated. Issue [#221](https://github.com/ocx-sh/ocx/issues/221) (read in full with `gh`) is the origin text of the ADR.

## Findings

### 1. Why integrations are shaped as they are

**Stated use cases and consumers.**
- ADR "Problem" (`adr_package_integrations.md:57-62`): a package "has nowhere to carry structured configuration for tools OCX does not model — an editor extension list, a devcontainer block, a JetBrains plugin set, a language-server setting." Alternative then: "fork the metadata format or ship a side-channel file."
- #221 "Problem": "The consumers exist; the carrier does not." Named consumers: devcontainer features (`adr_declared_binaries_metadata.md` names them as a target), and `rules_ocx`, which already consumes `ocx --format json env` and `inspect --closure` as an integration contract ([#177](https://github.com/ocx-sh/ocx/issues/177)). Authored example in #221 is clang: `com.microsoft.vscode` (`C_Cpp.default.compilerPath`, `extensions`), `com.jetbrains` (`plugins`), `sh.ocx.completions` (`bash` path).
- Why `${installPath}` matters (#221): `"compilerPath": "${installPath}/bin/clang"` "is a path no human can hand-write, because it is digest-derived." This is the stated reason the indirection exists.

**Alternatives considered and rejected.**
- A typed field per consumer: #221 "Problem": the `skills` descriptor ([#90](https://github.com/ocx-sh/ocx/issues/90)/[#91](https://github.com/ocx-sh/ocx/issues/91)) "hit its wall inside a single milestone"; each new consumer "would need ... a new field, a schema bump, a docs page, and a permanent maintenance claim on semantics OCX has no opinion about." Research verdict: "a *typed* field is the right answer only for data OCX itself acts on" (`research_package_integrations.md` §1, Kubernetes CRD lesson).
- Referrer artifact / OCI annotation instead of the config blob: #221 "Home": "Payloads are ~1 KB scale, always wanted alongside the package ... A referrer buys independent sizing, signing, and lifecycle — none of which this needs, all of which cost a second registry round-trip." Research §5: devcontainer Features use a manifest annotation (`dev.containers.metadata`), "no validation anywhere"; "OCX already carries typed metadata in its config blob and needs no such workaround."
- Merge / conflict detection / precedence: rejected (D2, #221 non-goals). "OCX does not know a payload's schema, so it cannot merge keys, cannot rank contributors, and — the corollary — cannot detect conflicts." Research §4 table: every surveyed system either merges silently or errors; OCX "sits outside this table entirely."
- Field names (changelog 2026-08-11, ADR line 1690): `customizations` rejected because devcontainer's same key *merges*, "a name that needs a refutation paragraph is doing negative work"; `extensions` rejected because "it implies OCX dispatches on the field, which it never does; it collides with the VS Code `extensions` list inside the payloads; and it is the natural word for a future thing that genuinely extends OCX"; `config` rejected as an already-live CLI noun. `metadata` rejected (#221, D1).
- Per-package opt-in/opt-out knob and project-tier `[integrations]` in `ocx.toml`: D19, #221 non-goals. Opt-out argument: "A customization is inert data — a row in an output array any consumer can drop"; contrast `no-patches`, which "mutates what gets installed." Project tier: "a project wanting VS Code settings for its own repo can simply write `.vscode/settings.json`."
- Namespace validation options C1-C4 (ADR §8c): strict reverse-DNS regex (C4) rejected as "the worst one-way door in the set"; chosen C2, minimal grammar in `ValidMetadata`.
- Plain rendering options A1-A3 (§8a): payload never rendered in plain (D15).

**Who owns a namespace's schema.** The consumer, never OCX.
- Research §1 pattern 3: "Consumers define the third-party schema, not the format owner."
- ADR §3.1: OCX "validates the **container**, never the **contents**"; "What a `com.microsoft.vscode` block should contain is the consuming tool's business" (`website/src/content/docs/explanation/integrations.md`).
- #221: "OCX is simply the application that consumes namespaces it owns — the way JetBrains consumes `com.jetbrains`. Being a consumer does not make something core." OCX keeps `sh.ocx.*` by convention only (docs `integrations.md` caution: "reserved by convention, not by code").
- Docs recommend an unenforced `schemaVersion` key inside a payload (`explanation/integrations.md` § schemaVersion): "OCX never reads this key."
- D12: "Rendering any consumer's format (`.vscode/settings.json`, completion files, devcontainer fragments) belongs in a plugin, not core." #221 non-goals: "No rendering of any consumer's format ... belongs in a plugin (`ocx-devcontainer`, git-style dispatch per `adr_cli_plugin_pattern.md`), not core."

**Consumers acting on data (rendering files, running code).**
- OCX itself does neither. D12 above is the only statement about who renders. No ADR sentence discusses running code from a payload.
- Related executable-vs-inert distinction lives in #90 non-goals: "Plugin distribution (executable hooks/commands shipped with packages) — needs separate threat model. Executable layers are a different security surface from inert markdown."
- ADR C-017/D14 (changelog 2026-08-10): patch companions contribute integrations like any package; the owner rejected "the inert carrier (JSON nobody must read)" being treated as more dangerous than `env`, which "changes every process in the shell."
- Interpolation: OCX resolves `${installPath}`, `${self.installPath}`, `${deps.NAME.installPath}` (+ `:native`/`:posix`) in string leaves; every other `${…}` is refused at publish (exit 65); `$${…}` is the only escape (Amendment lines 12-51, [#303](https://github.com/ocx-sh/ocx/issues/303), commit `339383af`). Cost stated: "A devcontainer or VS Code settings blob pasted unmodified no longer publishes."

**Explicit non-goals** (D19 and #221): no merging/conflict detection/precedence; no payload interpretation; no namespace registry or validation; no project-tier `[integrations]`; no `[package."<repo>"]` knob; no rendering of any consumer's format; nothing changes `binaries`/`entrypoints`/`env`. Interface surface only (D4): `--self` and launcher composition carry zero integrations; no `visibility` field (§4, "not expressible in the visibility algebra"). `--shell`/`--ci` carry none (D17).

**Size caps and token/key grammar rationale.**
- Caps (C-006, D8): 8 KiB per namespace, 32 KiB per package, compact JSON, inclusive, enforced in `ValidMetadata::try_from` (exit 65). Rationale: "Kubernetes hit the unbounded-blob wall and retrofitted a hard 256 KiB server-side cap" (Decision Drivers); #221: "The numbers are negotiable; the cap's existence is not." Raise-only because the check is on the read path: "lowering either would un-resolve an already-published package" (R-1). 32 KiB is 0.8% of the 4 MiB metadata blob cap (§3.3).
- Key grammar (C-005): non-empty, <=128 bytes, no `char::is_control`, no `Cf`/`Default_Ignorable_Code_Point`, no Unicode whitespace; reverse-DNS "documented, not validated" (D6). Rationale: the key is printed verbatim in the plain hint line, so "ASCII-only ... leaves ... Trojan Source, CWE-451" open; fixed now because "this grammar sits on the read path, so it can only ever be *loosened*" (R-2). Homoglyphs knowingly unaddressed.
- Duplicate keys on the wire: last-wins, deliberately (§3.4), diverging from `Entrypoints`.
- Composed shape: map when authored, flat `{namespace, package, payload}` rows when composed, never collapsed for one root (D5, D18). `value` renamed to `payload` 2026-08-11.
- Not persisted into `resolve.json` (R-6, E-18): a cached payload would go stale vs a re-pulled `metadata.json`.

**Status note.** ADR header: "Accepted (2026-08-09) · amended 2026-08-10". The feature landed as commits `b219c440`/`5a5828af` ("feat(env): compose vendor-namespaced package integrations with per-package attribution"); rename commit `63175722`.

### 2. Plugin doctrine

**`adr_cli_plugin_pattern.md`** (header `Status: Proposed`, 2026-05-28; dispatch shipped in `065895a0` 2026-05-28, argv fix `a0d6ce4e`).
- Chosen: cargo/git-style `external_subcommand`; "PATH scan only. No special `$OCX_HOME/bin/` directory. No sidecar manifest. No registry." Built-ins always win. Argv convention: subcommand name dropped (`ocx mirror sync` -> `ocx-mirror sync`).
- Rejected (trade-off matrix, lines 71-108):
  - Independent CLIs: "doesn't move the ball."
  - Built-in: drags `ocx_mirror` deps into every install, lockstep release.
  - Manifest-driven (helm): "Pays a permanent context cost (manifest schema, drift, sidecar reads on `--help`) for a marginal discovery win"; "manifest can lie about binary."
  - gh-extension model with lifecycle commands: "Duplicate machinery"; OCX already has `ocx package install`.
- Non-goals (line 30): "Not introducing a plugin manifest format, sandbox, or capability system." No reason beyond non-goal status is given for sandbox/capability. "What this does NOT decide": central registry, signing, capability system, plugin API stability (deferred to 1.0), `OCX_PLUGIN_API_VERSION` env protocol.
- Trust: "Plugin process env = OCX trust boundary ... plugins are first-party or user-vetted extensions of `ocx`, NOT arbitrary user packages" (Consequences). Open issue [#393](https://github.com/ocx-sh/ocx/issues/393): `OCX_AUTH_*` and `OCX_ANNOUNCE_TOKEN` reach `ocx-<name>` unscrubbed.
- Hooks and ABI: the ADR and `research_plugin_architecture.md` contain no discussion of lifecycle hooks, ABI, dylib, wasm or sandbox (grep for `hook|sandbox|abi|wasm|dylib|capabilit` finds only helm's manifest row, line 18).

**`.claude/rules/arch-principles.md:50-55`, "Core vs Plugin Boundary (owner doctrine, 2026-07-16)"** (commit `38f74050`):
- "`ocx` core is self-contained."
- "Add-ons are `ocx-<name>` plugins (git/cargo-style dispatch, shipped). No plugin ABI, ever."
- "Boundary is behavioral, not link-level: package/store/registry operations go through the CLI surface ... CLI = the stable contract."
- Satellite rule: link ecosystem-tier crates, drive every operation through the CLI; `task satellite:verify` enforces it.

**Plugins invoked by core vs by the user.** Every artifact describes user-invoked dispatch (`ocx <name>` typed by a person or script). `crates/ocx_cli/src/app/plugin_dispatch.rs` handles only `Command::External(argv)`; nothing in `App::run` calls a plugin on its own. Execution-state handoff to plugins: `a4179abe` ("hand plugins and self-update the execution state, not the composed environment"); plugin env is `Env::new()` (full ambient) by ruling (`adr_cli_plugin_pattern.md:281-295`).

**Resolving a plugin from an OCX package instead of PATH.**
- Code: `plugin_dispatch.rs:~64` uses `which::which("ocx-<name>")` only. No lookup in the store or lock.
- Indirect route exists: the hint says "install it with `ocx --global add ocx.sh/ocx/{name}`" (`plugin_dispatch.rs:93`); the global toolchain's trampolines sit on the session PATH, unconditionally (`activation.rs:~157`, `SessionPath.global_bin`: "Never gated like the project slot"). A project-tier `ocx-<name>` reaches PATH only via the project `bin` activate mode or an `ocx exec` shell.
- Research proposal not adopted: `research_plugin_architecture.md:146` ("Scan `$OCX_HOME/bin/` for `ocx-*`"), `:148` (sidecar `{name}.json`), `:196` (ship `ocx-mirror` as an OCX package). The ADR chose PATH-only.
- The mirror plugin ships as package `ocx.sh/ocx/mirror` (ADR Open Question 1 resolved).

### 3. Prior attempts (`git log --all`)

No commit adds and then removes or reverts a hook, plugin, add-on, editor, system-dependency or integration mechanism. Keyword hits by term:
- `plugin`: `065895a0` "feat(cli): dispatch unknown subcommands to ocx-<name> plugins on PATH"; `a0d6ce4e` "fix(cli): git-style plugin dispatch + correct not-found hint"; `38f74050` "chore: record core-vs-plugin boundary doctrine"; `a4179abe` "feat(cli): hand plugins and self-update the execution state, not the composed environment"; `d1a3e163`, `7d714d93` (plugins get parent config/remote policy); rest are website remark/rehype plugin noise.
- `integration`: `b219c440`/`5a5828af` "feat(env): compose vendor-namespaced package integrations ..."; `63175722` "docs(package): `integrations` is not devcontainer's `customizations`"; `2702eef1` "chore(ai): correct devcontainer's field name in product context and artifacts"; patch-companion commits `b9e305a9`, `329dcb0d`, `ceb29e04`; `5a0ba146`/`b6d3805e` "test(manual): hands-on rig for what integrations actually print"; `212c4131` hardening.
- `hook`: all per-prompt shell hook work (`495e5a3d`, `1d10bfd1`, `b18b686b`, etc.), telemetry gating of prompt hooks (`1420e176`); none is a package or toolchain lifecycle hook.
- `vscode`, `editor`, `extension`: no feature commit; `extension` hits are file extensions (PATHEXT, compression).
- `addon`, `add-on`, `system dep`, `sysdep`: zero commits.
- `git log -S'customizations' -- crates`: only `b983027d`/`0622be6e` (docs text) and `63175722`. The `customizations` name never published (changelog: "Both names reversed before the feature ever published").
- `git log -S'sh.ocx.completions'`: first at `b219c440`/`5a5828af`, then docs `d7ea6088`. No code consumes it.
- **Dropped plan, not a commit**: the "AI adoption v1" milestone, issue [#90](https://github.com/ocx-sh/ocx/issues/90) with children [#91](https://github.com/ocx-sh/ocx/issues/91) (skills layer kind + metadata field), [#92](https://github.com/ocx-sh/ocx/issues/92) (`package push --skills`), [#93](https://github.com/ocx-sh/ocx/issues/93) (install-time symlink into `.claude/skills/`), [#96](https://github.com/ocx-sh/ocx/issues/96) (website guide). All CLOSED as `NOT_PLANNED` 2026-08-29 (`gh ... stateReason`). `git log -S'SkillsLayer'` and `-S'skills'` in crates find no implementation. #90 design: new media type `application/vnd.ocx.skills.v1.tar+gzip`, extract/symlink into `.claude/skills/` or `~/.claude/skills/`; its non-goals deferred "executable hooks/commands shipped with packages." Nothing from it is in the tree.

### 4. Toolchain-changed signal

Three distinct records exist; only the first two persist.
1. **Render stamp** (what the ADR calls "the stamp"). `adr_toolchain_activation.md:459-470, 613-646`. Code: `crates/ocx_store/src/file_structure/state_store.rs`.
   - Records (`RenderStampV2`, `:179`; file `render_stamp.v2.json`, `:22`): `home`, `scope` (`Project(canonical dir)` | `Global`), `shell_dir`, `previous_shell_dir`, `fingerprint` (64-hex `render_fingerprint` of the desired state), `generation` (launcher generation), `names` (derived from the bin fingerprint), `bin_fingerprint` (per entry `{size, file_id, content_hash}`, no mtime, `BinEntryStamp` `:36`), `link_fingerprint` (`"<group>/<entry>"` -> link target, default group only). v1 `RenderStamp` (`:128`) is read, never written. It holds no lock hash and no package digests beyond link targets.
   - Where: project `state/projects/<key>/render_stamp.v2.json`; global `$OCX_HOME/state/render_stamp.v2.json` (not under `projects/` because `ocx clean` sweeps that, `state_store.rs:~349`).
   - Rewritten: by the render, last, after the entries (`tasks/render_toolchain.rs:1280` `set_render_stamp_v2`). Render triggers: `ocx pull`, `add`, `remove`, `lock`, `update` (`mutate.rs`: `commit_and_render` / `render_home`; "A render failure never rolls the commit back: the lock is the declaration, the tree only its materialisation"). If the surface cannot be resolved (`--frozen`/`--offline`, metadata not local) the render is skipped, exit still 0, "the next `ocx pull` renders" (`mutate.rs:~38`). Also written/pruned in `ocx clean` (`tasks/clean.rs`).
   - Read: only the `bin`-mode PATH gate (`activation.rs:849`, `bin_stamp_matches` `:760`): the prompt recomputes the bin fingerprint and emits `<home>/toolchain/active/bin` only if a stamp exists and matches. No compose, no metadata read.
2. **Consent stamp**: `state/projects/<key>/consent.json`, `ConsentStamp {v, project_dir, sources, stamped_at}` (`crates/ocx_project/src/consent.rs:32`). Written by the stamp-writing commands (`ocx shell allow` etc.). It records consent, not toolchain content.
3. **Per-shell fingerprint** in `__OCX_ENV_STATE` (not a file): watch set = project `ocx.toml` + `ocx.lock`, `$OCX_HOME/ocx.toml` + `ocx.lock`, managed-config snapshot, ocx binary version, project dir, config-tier paths, consent stamp; compared by mtime + size only (`adr_shell_env_overhaul.md:189`).

**A lock changed by `git pull` (not an ocx command).**
- Detected by path 3, the per-prompt reconcile. ADR lines 193: "Detection is file-state based, never command based ... a `git checkout` that swaps `ocx.lock` ... [is] literally the same event: something in the watch set moved, and this shell notices at its next prompt." Docs `troubleshooting/shell.mdx:174-176`: bash, zsh, fish and PowerShell guards compare file mtimes and notice at the next prompt; elvish does not (guard is state-empty or cwd changed), so a `git checkout` there waits for the next `cd` or `ocx` command.
- `env` mode (default) therefore recomposes from the new lock. `bin` mode: link heal (lock-only readlink walk) happens, but the stamp no longer matches, so PATH entry is not emitted: "emit nothing and print one hint naming `ocx pull`" (`adr_toolchain_activation.md:643`). Trampolines are not rewritten on the prompt path: `.agents/discussions/exec-env-model.md:105` "Trampolines are rewritten only on a render ... The prompt hook only heals links." The ADR's staleness matrix row "Entry digest changed (`ocx update`, or a `git pull` that rewrites `ocx.lock`)" (line 632) says a trampoline "follows it with no re-render — the digest comes from the lock at re-entry".
- No render, no stamp rewrite and no add-on-visible event fires on a `git pull`. The stamp is rewritten only at the next render trigger listed above.

**Background-check hook sites in `App::run`** (`crates/ocx_cli/src/app.rs:186-194`), all after `Context::try_init` and before `command.execute`, each skipped when `in_seam()`:
- `should_check_for_update` -> `update_check::check_for_update` (self-update notice, or a pending apply after the command).
- `should_check_managed_config_refresh` -> `managed_config_check::check_for_managed_config_refresh`.
- `should_check_toolchain_drift(command)` (`app.rs:387`, exhaustive match; false for version/about/shell/self/config/exec/launcher/env/direnv/update/upgrade/lock/add/remove/init/External) -> `toolchain_drift_check::check_for_toolchain_drift` (`app/toolchain_drift_check.rs:24`). It is a registry probe for whether a locked tool's **tag has moved** since the lock was written, not a detector of a changed lock file. Gates: `OCX_NO_UPDATE_CHECK`/policy/offline, `[update] toolchain = "manual"`, `--frozen`; throttled per toolchain by marker files under `state/` (`toolchain_drift_marker`, `global_toolchain_drift_marker`, `state_store.rs:309-316`); one shared `DRIFT_DEADLINE`; returns notice rows (`update_notice::print`), never fails the command; project toolchain needs consent.
- `Command::External` (plugins) is dispatched before `Context::try_init` and runs none of these.

### 5. Editor and agent-file touchpoints

**Docs.**
- `website/src/content/docs/integration/editors.mdx` (`doc_type: how-to`, `doc_tier: integration`): promises (a) the maintained extension [`ocx-sh/vscode-ocx`](https://github.com/ocx-sh/vscode-ocx) (`ocx-sh.ocx`) composes the project toolchain with the CLI "and injects the result into the extension host", reloads on `ocx.toml`/`ocx.lock` edit, settings `ocx.env.applyToTerminals`, `ocx.groups`, `ocx.restart.automatic`, palette commands for lock/pull/upgrade/clean; (b) any other editor: `ocx --format json shell state | jq -r .toolchain_bin`, paste into `terminal.integrated.env.<platform>`, "Read the field, do not build the path"; (c) last paragraph before the dev container section: "A package can also publish editor configuration of its own ... A tool that wants those blocks reads the `integrations` array. OCX never interprets or merges the payloads"; (d) a separate Dev Container Feature installs OCX and the extension. The page does not say the extension reads `integrations`; this repo does not contain the extension, so what it consumes is unverified here.
- `website/src/content/docs/explanation/integrations.md`: the field's rationale (see finding 1) plus composition rules; companions may declare integrations ("site policy expressible ... published once as a companion"); `--format json` only.

**`crates/` greps** (`.vscode`, `settings.json`, `skills/`, `AGENTS.md`, `.cursor`, `.idea`, `jetbrains`):
- Real hits: none writes or reads any editor or agent file. `crates/ocx_cli/src/api/data/claim.rs:287` is a comment citing AGENTS.md "Stability tiers".
- Fixture hits only, naming `com.microsoft.vscode` / `com.jetbrains` / `sh.ocx.completions` as sample namespaces: `crates/ocx_cli/src/api/data/env.rs:507,526`, `crates/ocx_cli/src/api/data/package_inspect.rs:1294,1318`, `crates/ocx_package/src/metadata/integrations.rs:336-339,373`, `crates/ocx_package/src/metadata/authoring.rs:424-430`. `crates/ocx_project/src/consent.rs:2174` mentions "vscode#313681" in a comment about canonicalization.
- Test and manual rigs: `test/tests/test_env.py:912,990` (integrations rows), `test/manual/INTEGRATIONS.md`, `test/manual/scripts/{setup,show}-integrations.sh`, `test/manual/packages/custom-*/metadata.in.json`.
- `ocx shell state` exposes `toolchain_bin` (commit `df251792`/`e8406fa7` "report the toolchain launcher directory in `ocx shell state`"), the editor route above.

### 6. System requirements

- No artifact models host/system packages. `adr_platform_libc_os_features.md` D8: "OCX is a distributor, not a toolchain builder. Shared-library dependency modeling (libatomic, libstdc++) and Nix-style hermetic packaging are out of scope for this ADR." It models libc family only, via `os.features` `libc.glibc`/`libc.musl` (`crates/ocx_oci/src/platform.rs:65,114,181`).
- `grep -ri 'system package|system librar|system dependenc|host requirement'` across `.claude/artifacts`, `website/src/content/docs`: no design text; hits are unrelated (an `apt-get install hyperfine` option in `design_spec_install_perf_bench.md:224`, a friction-log example in `.agents/skills/docs-plan/references/friction-log.md:73,92`).
- `ocx.toml` schema (`crates/ocx_project/src/config.rs:129-209`, `deny_unknown_fields`): keys are `tools`, `env`, `group.<name>` (tools/env/lazy-mode only), `package."<id>"` (`no-patches`, lazy settings), `lazy-mode`, `lazy-report`, `activate`, `pinned`, `trust`. No requirement-like key.
- Package metadata has `env`, `dependencies`, `entrypoints`, `binaries`, `integrations` (ADR table; `Bundle` in `crates/ocx_package/src/metadata/`); no requirements field.
- [#77](https://github.com/ocx-sh/ocx/issues/77) "[entry-points-followup] Policy: should publishers be allowed to declare system-command entry point names?" is about entrypoint names, not host packages.

### 7. Other discussions and issues

**`.agents/discussions/exec-env-model.md`** (287 lines):
- L94: "A tool started through ocx (herdr, tmux, an IDE) passes on only inherited values; interactive shells it spawns own nothing, so their hook starts a fresh follow-cwd session." (an IDE launched through ocx).
- L105: trampolines rewritten only on a render; "the prompt hook only heals links."
- L48, L226, L285: plugin dispatch is one of the spawn classes under the execution-state model; L226 `[NEEDS CLARIFICATION]` plugin dispatch scrubs `OCX_TOOLCHAIN_DIR`, `OCX_PATCHES`, `OCX_RECORDS_*` beyond its doc.
- No passage on editor extensions or add-ons.

**`.agents/discussions/bazel-rbe-rules-ocx.md`** (835 lines):
- L201: later consumers of the materialised directory and document, "not built in this work": "Installer packages (the owner's example: a Chocolatey package): a program outside `ocx`, named `ocx-<name>` and started as `ocx <name>` through the plugin dispatch that ocx ships. It runs the materialise command and reads its document", following the 2026-07-16 core/plugin rule; `ocx dist` named as an example; needs "a name, a version and a description for each package in the document."
- L355: `adr_cli_repo_split_template.md` (Accepted 2026-06-12) already says "More satellite CLIs are planned (`ocx-mcp`, `ocx-dist`)"; a built-in "always shadows a plugin" so no built-in may be named `dist`.
- L136, L179: the `ocx env` report is `{schema_version, items, binaries, entrypoints, integrations, advisories}`; shell files are a later output of the same command.
- No passage on editors or hooks.

**Sibling research from this same hex-discuss** (exist on disk, not read per scope): `.agents/research/research_toolchain-addons-{codebase,community,prior-art}.md`.

**`gh` worked.** Issues by search (title match):
- Plugin: [#34](https://github.com/ocx-sh/ocx/issues/34) OPEN "feat: mise backend plugin for OCX"; [#393](https://github.com/ocx-sh/ocx/issues/393) OPEN "plugins: OCX_AUTH_* and OCX_ANNOUNCE_TOKEN reach ocx-<name> processes unscrubbed".
- Skills/AI: [#90](https://github.com/ocx-sh/ocx/issues/90) "Tracking: AI adoption v1 milestone", [#91](https://github.com/ocx-sh/ocx/issues/91), [#92](https://github.com/ocx-sh/ocx/issues/92), [#93](https://github.com/ocx-sh/ocx/issues/93), [#96](https://github.com/ocx-sh/ocx/issues/96): all CLOSED, NOT_PLANNED, 2026-08-29.
- Integrations origin: [#221](https://github.com/ocx-sh/ocx/issues/221) (closed ADR source, title "feat(package): customizations — namespaced, opaque, consumer-facing config on package metadata"), [#303](https://github.com/ocx-sh/ocx/issues/303) (interpolation token grammar), [#177](https://github.com/ocx-sh/ocx/issues/177) (executable listing, `rules_ocx` consumer), [#224](https://github.com/ocx-sh/ocx/issues/224) (OCI annotation set, `sh.ocx.*` precedent), [#262](https://github.com/ocx-sh/ocx/issues/262) (dynamic completion for ocx itself).
- Shell hook history: [#170](https://github.com/ocx-sh/ocx/issues/170) CLOSED "native ocx shell hook for local project toolchain (direnv-free)"; [#413](https://github.com/ocx-sh/ocx/issues/413) OPEN `ocx self uninstall` removes session PATH registration and shell hook; [#362](https://github.com/ocx-sh/ocx/issues/362) OPEN "The global tier does a store write per tool on every prompt".
- Title search `vscode`: no issue. Title search `hook` found no toolchain-lifecycle-hook issue.

negative: searched and not found: any lifecycle/post-install/pre-install hook design or code (terms: `post-install`, `postinstall`, `install hook`, `lifecycle hook`, `on-install`, `install script` in artifacts and docs); any plugin ABI/sandbox/capability rationale beyond a one-line non-goal (`sandbox`, `abi`, `wasm`, `dylib`, `capabilit` in `research_plugin_architecture.md`, `adr_cli_plugin_pattern.md`); any commit adding then removing a hook/plugin/addon/integration mechanism (`git log --all --grep` for hook, plugin, addon, add-on, extension, integration, vscode, editor, system dep, sysdep; `-S` for `customizations`, `SkillsLayer`, `sh.ocx.completions`, `ocx-dist`); any code in `crates/` that reads or writes `.vscode`, `settings.json`, `.cursor`, `skills/` or AGENTS.md; any host/system-package requirement model (`system package`, `system librar`, `system dependenc`, `host requirement`, `sysdep`) or requirement-like key in the `ocx.toml` schema or package metadata; any plugin resolution from the lock or an OCX package (only `which::which` on PATH); any issue with `vscode` in its title; any code consuming the `sh.ocx.completions` namespace; any event, notification or hook fired when `ocx.lock` changes outside an ocx command (only the per-shell mtime watch set and the tag-drift probe exist); whether `vscode-ocx` reads `integrations` (extension source is not in this repo).

leads:
- `adr_cli_repo_split_template.md` (Accepted 2026-06-12): the planned `ocx-mcp`/`ocx-dist` satellites and the satellite template, the closest accepted record of "more plugins".
- `adr_declared_binaries_metadata.md`: the claim-array/attribution template integrations reuse; names devcontainer features as a target consumer.
- `adr_interpolation_token_grammar.md` and `research_interpolation_capability.md`: the full case for refusing foreign `${…}` and the `$${…}` authoring cost, which every add-on-bound payload pays.
- `adr_live_env_reload.md` and `adr_shell_env_overhaul.md` (watch set, retirement rule, elvish gap): the only existing "lock changed" detection, per shell.
- `adr_unified_launcher.md` § 6.4/8.2 and `adr_global_toolchain_tier.md`: the render/`active` switch and global tier that any "toolchain updated" signal would hang from.
- `test/manual/INTEGRATIONS.md` and `test/tests/test_env.py:912-990`: what `integrations` rows actually print and what is asserted about them.
- `.claude/artifacts/adr_exec_env_model.md` and `hardening_exec_env_model.md:134`: plugin-dispatch environment handoff and its hardening tests.
- Issue [#393](https://github.com/ocx-sh/ocx/issues/393) (plugin credential scrubbing) and [#34](https://github.com/ocx-sh/ocx/issues/34) (mise backend plugin): open items touching the plugin trust boundary.
