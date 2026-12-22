# ADR: Toolchain Activation — Rendered Homes, Launcher Trampolines, and Session PATH

## Metadata

- **Status**: Accepted 2026-09-05 — all open questions resolved (§ *Decided 2026-09-05*); the owner directed implementation the same day, under the autonomous-mode mandate, which is the acceptance
- **Review passes**: Round 1 — spec, quality-adversarial and security (Opus) plus a SOTA-gap pass (Sonnet); then an Opus re-validation of the corrected text. **A cross-model gate then ran once against the finished artifacts (Codex `sol`, one-shot, no looping).** It found two Blocks the same-family panel had missed and three lesser items: the render stamp authenticated `bin/` but not the `<group>/<entry>` links that select which package a trampoline dispatches; round 1's own H9 fix would have made the reconciler **delete** the session-PATH registration it had just written, because `repair_owned_segments` treats `$OCX_HOME` as a deletion authority; the macOS LaunchAgent froze a PATH snapshot at setup and tore the whole variable down on removal; `toolchain-dir`'s ownership check said nothing about writable ancestors; and the work-package DAG let the renderer start before the config types it compiles against existed. All five are applied below and each is marked *(cross-model gate)* at its site.
- **Date**: 2026-09-04
- **Deciders**: Owner + Principal Architect session (decisions D1–D8 converged in discussion and are owner-approved; recorded, structured and stress-tested here)
- **GitHub Issues**: [#359](https://github.com/ocx-sh/ocx/issues/359) (hookless shims mode — **closed by this ADR**: its second reopening signal, "an environment where the prompt hook cannot be installed becomes a target", is this record's trigger, and `activate = "bin"` plus trampolines on the session PATH is that mode; `env` stays the default by measurement, § *Context*), [#189](https://github.com/ocx-sh/ocx/issues/189) (stable links from a toolchain — delivered by the predecessor ADR, whose layout this one amends), [#170](https://github.com/ocx-sh/ocx/issues/170) (native project-toolchain hook, closed by the shipped reconciler — the case this ADR completes for shells that never run a hook)
- **Tech Strategy**: ☑ aligned (Rust 2024; no new crates — `windows-sys` and `junction` are already workspace dependencies, `windows-sys` needs three additional features: `Win32_System_Registry` and `Win32_UI_WindowsAndMessaging` for the session-PATH writer, `Win32_System_Environment` for the shim's `SetEnvironmentVariableW` strip, none of them in the current list at `Cargo.toml:228-236`)
- **Domain Tags**: package-manager, file-structure, cli, config, windows, security
- **Amends**: [`adr_project_toolchain_links.md`](./adr_project_toolchain_links.md) — layout (`bin/` moves inside `toolchain/`), config (`[toolchain] dir`/`links` replaced by `pinned` + root-level `toolchain-dir`), consumer-matrix row 3, and the render trigger. That ADR stays **Proposed**; the two are approved and implemented together.
- **Joins**: [`adr_shell_env_overhaul.md`](./adr_shell_env_overhaul.md) — the shipped per-prompt reconciler. Independent tracks: this ADR adds `owned_prefixes` entries and one new import mode, and changes none of the reconciler's decisions, ledger, consent model or commands.
- **Related**: [`adr_declared_binaries_metadata.md`](./adr_declared_binaries_metadata.md) (the `binaries` claim that makes names knowable before pull), [`adr_lazy_package_loading.md`](./adr_lazy_package_loading.md) (the launcher/shim producer this reuses), [`adr_windows_exe_shim.md`](./adr_windows_exe_shim.md) (the `.shim`/`.shimref` sidecar grammar — **this record adds a third sidecar, `.exec`, on the same five shared read rules**, § *Trampoline contract*), [`adr_self_setup.md`](./adr_self_setup.md) (the profile writer session PATH extends), [`adr_two_env_composition.md`](./adr_two_env_composition.md) (the surface algebra the name set reuses).

### Reconciliation with `handshake_toolchain_cli.md` §4 — **confirmed by the owner, 2026-09-05**

The signed handshake states (`handshake_toolchain_cli.md:204`) that there is "no stale per-tool static render, no `$OCX_HOME/init.*`". That clause binds the **env-activation mechanism**: it replaced a per-tool static file, written once at install time and read as the environment, with `eval "$(ocx --global env --shell=sh)"` at shell start. A trampoline is not an env render. It carries no composed environment in its bytes: it re-enters **`ocx exec` against its own home** on every invocation (D2, as rewritten by D-9), so the environment it runs in is composed from that home's `ocx.toml` and lock at the moment of the call — the same composition `eval "$(ocx env --shell=sh)"` performs, reached by a different door. It is healed or re-rendered on every path that would put it on PATH. Nothing about it can go stale in the way `$OCX_HOME/init.<shell>` could.

This ADR therefore does not contradict §4 — but the reading is stated here explicitly rather than asserted by omission, because the handshake is a signed record and the surface it names is adjacent. **The owner confirmed this reading on 2026-09-05** (§ *Decided*, D-5).

## Context

The shipped per-prompt reconciler (`adr_shell_env_overhaul.md`) puts a composed toolchain into an interactive shell correctly and cheaply. Everything that is not an interactive shell is unserved:

- **Corporate rollout on Windows and on GUI desktops.** A user who installs ocx and never opens a terminal has no ocx on PATH at all. Nothing ocx writes today touches a session-level PATH — there is no `HKCU\Environment` write, no `~/.config/environment.d/` file and no macOS LaunchAgent anywhere in the tree.
- **The clean-shell coworker.** A contributor who wants the project's tools on PATH but refuses a per-prompt hook that also exports `JAVA_HOME`, `GOROOT` and every package-declared variable has no middle setting. Today the choice is the whole envelope or nothing.
- **Hookless IDE and CI.** An IDE process started before (or outside) any shell never re-runs the hook, and a CI step's env does not survive to the next step without `--ci`. mise's own IDE-integration documentation states the same conclusion for the same reason: hook mode "cannot be relied on" once an IDE process has started, so "IDEs work better with shims."
- **Measured cost of the alternative.** [#359](https://github.com/ocx-sh/ocx/issues/359) asks whether a shim directory should replace per-prompt reconciliation outright. The reconcile no-op path measures **4.8 ms quiet / 7.6 ms in CI**, which is cheap enough that replacement is not the argument — coverage is.

The predecessor ADR ([#189](https://github.com/ocx-sh/ocx/issues/189)) already establishes a per-home link tree that makes composed paths stable across version bumps. What it does not do is put anything on PATH by itself: its consumer matrix row 3 ("plain `bin/` binaries → linked bin dir") names a directory nobody renders and nothing populates. This ADR renders it, decides what goes in it, and decides how it reaches a PATH that no shell hook wrote.

## Decision Drivers

- **DD1 — one home, one rendered tree.** Every toolchain (global `$OCX_HOME`, project `<project>/.ocx/`) is a *home*; whatever a home exposes is derived state under that home, regenerated from the lock, never hand-maintained.
- **DD2 — the hook stays the best answer where it runs.** Trampolines are the fallback for contexts the hook cannot reach, never a competitor to it.
- **DD3 — no new mechanism where one exists.** The launcher generator, the sidecar grammar's five shared read rules, the surface algebra, the ladder shape, the state-stamp root and the RC-block state machine are all shipped. This work extends them. **One disclosed addition**: D-9 makes the trampoline's verb `ocx exec`, which neither shipped sidecar can express, so Windows gains a third sidecar extension on the same shared rules (§ *Trampoline contract*).
- **DD4 — the consent model is not widened.** `ocx pull`, `ocx env`, `ocx exec` and a trampoline invocation are explicit user acts and stay ungated, exactly as today. A trampoline **records** consent exactly as `ocx exec` does and gates on nothing (D2, *Consequences*). Only the ambient per-prompt reconciler is consent-gated, and this ADR does not move that line.
- **DD5 — corporate operability.** A fleet operator must be able to set placement and activation mode from a `config.toml` tier they already control, without re-provisioning hosts.
- **DD6 — never block.** Render failure degrades to "compose digest paths, exit 0"; a missing trampoline means a name is not on PATH until the next render, never a failed command.
  - **One stated asymmetry** *(restated for D-9)*. The **trampoline** path self-heals: it re-enters `ocx exec`, whose composition materializes on miss (`Materialization::Install`, `crates/ocx_cli/src/command/toolchain_exec.rs:227-229`), so a package `ocx clean --force` collected is re-fetched rather than failing. What does not self-heal is the **dereference** consumer — `--force` bypasses the project registry entirely (`tasks/clean.rs:165` and its surrounding comment), so a `<group>/<entry>` link value already exported into a live shell (a `JAVA_HOME`) points at a collected root until the next composing trigger re-installs and re-heals. The hint names `ocx pull`. No new machinery: re-rendering is what `pull` already does.
- **DD7 — export/execute parity.** `ocx env` and `ocx exec` compose against one oracle in both lanes. A trampoline is a third consumer of the same composition, not a fourth semantics — and under D-9 that is **literally true rather than approximately true**: the trampoline's body *is* a call to `ocx exec`, so alignment is by shared code path, not by a flag the renderer must remember to bake. Validation item 11 is the oracle.

## Industry Context & Research

Three research artifacts, all dated 2026-09-04:

- [`research_toolchain_activation_competitive.md`](./research_toolchain_activation_competitive.md) — name-keyed bin/shim directories across rustup, mise, asdf, proto, Volta, aqua, scoop, Homebrew, Nix, pipx, `uv tool`, pkgx.
- [`research_toolchain_activation_shell_session.md`](./research_toolchain_activation_shell_session.md) — session PATH visibility for GUI apps per platform, and POSIX trampoline self-location.
- [`research_toolchain_activation_security.md`](./research_toolchain_activation_security.md) — threat model against trampolines, session PATH, link trees and installer writes.

**Trending approaches.** Every actively maintained tool surveyed ships *both* a hook/activate mode and a bin/shim mode, and documents when to use which. None frames them as alternatives. mise (Thoughtworks "Adopt", ~397k monthly active users) is the closest prior art to this ADR's `activate = env | bin`; its two modes map almost 1:1.

**Key insight.** A generated launcher that re-resolves its target at exec time — rather than a static symlink baked at install time — is the field's converged design (rustup's argv0-dispatch proxies, mise/asdf/proto shims, aqua-proxy's hardlink dispatch, scoop's `shim.exe` + `.shim` sidecar). D1/D2 land squarely inside it rather than inventing anything.

**Two further prior-art points added in review:**

- [**pixi**](https://pixi.prefix.dev/latest/global_tools/trampolines/) ships exactly this shape for its global tools — a per-name trampoline that reads a sibling manifest and execs the real binary — and its [issue #2462](https://github.com/prefix-dev/pixi/issues/2462) (hardlink-count failure on EFS) is direct corroboration for keeping the POSIX arm a **script** rather than a hardlinked binary, as D2 does. The Windows arm keeps the hardlink because `ShimBinStore` already owns that publish and Windows has no script equivalent.
- [**winget**](https://github.com/microsoft/winget-cli/discussions/5720) puts `%LocalAppData%\Microsoft\WinGet\Links` on the user PATH as a flat, non-cwd-aware global directory — another member of the static-global-dir camp below, and the closest Windows-native precedent for D5's registry write.

**The one axis where the field splits, and where this design deliberately sits.** Two camps:

| Camp | Members | Model |
|---|---|---|
| **cwd-aware global shim dir** | mise, asdf, proto, Volta | One global shim dir on PATH; each shim walks up from cwd for a config file on **every exec** and resolves the project's version there. There is no separate project bin dir — the global one *is* project-aware by construction. |
| **static global bin dir, project scoping elsewhere** | rustup (`~/.cargo/bin`), Homebrew prefix `bin/`, Nix profile `bin/`, pipx / `uv tool` (`~/.local/bin`), winget (`WinGet\Links`) | One flat, non-cwd-aware global bin dir; a *separate* mechanism (rustup's `rust-toolchain.toml` inside the toolchain-selection layer, direnv, `nix develop`) handles per-project selection. |

**D8 puts ocx in the second camp, as a consequence of the two-tier home model rather than an oversight.** The polyglot version managers build cwd-awareness into the shim because they have exactly one shim dir and it must serve every project. ocx's project tier already gets its own physical `.ocx/toolchain/bin`, so the problem those tools solve inside the shim does not exist here: which toolchain applies is a *directory-selection* question, not a *version-selection* question inside one shim.

**Corroborating detail folded into the decisions below:**

- Installer PATH handling is platform-forked exactly as D5 assumes: rustup writes `HKEY_CURRENT_USER\Environment` on Windows and appends profile sourcing on Unix. Solved and low-risk — with four specific correctness traps (§ *Session PATH*).
- Collision handling across the field is uniformly "last/highest wins silently", never a hard error. scoop is the outlier and gets it wrong (silent cross-app overwrite, unresolved since [ScoopInstaller/Scoop#1261](https://github.com/ScoopInstaller/Scoop/issues/1261)). D2's last-walked-wins matches the disciplined majority.
- "Shims are catastrophically slow" is 2024-era evidence. asdf's Feb-2025 Go rewrite cut per-exec overhead from ~120 ms to ~20 ms. scoop's published `shim.exe` numbers (+24 ms C# / +103 ms Rust versus direct exec) are the working expectation band for a native Windows launcher.
- **`ocx`'s "consent before parse" ordering already defends the exact class that produced CVE-2026-35533** (mise, CVSS 7.7, fixed 2026.6.4). `adr_shell_env_overhaul.md` Decision 4 states the fix as a rule; this ADR reads no project bytes before that point, so the property is inherited unchanged.
- The sidecar design (32 KiB cap, single-line byte-exact grammar, digest-pinned identifiers, canonicalized component-wise containment, reader re-validates independently of the writer) is **stronger than every shim mechanism surveyed**. Its five shared read rules are reused verbatim by the new `.exec` sidecar; nothing is adopted from the prior art.

## Considered Options

Weights reflect the drivers: reaching hookless consumers is the reason the work exists; the dereference class is the one thing only a stable directory can serve; security and operability are the corporate-rollout gates.

| Criterion (weight) | A — cwd-aware global shim dir | B — per-home rendered toolchain + trampolines **(chosen)** | C — symlink-to-real-binary bin dir | D — hook-only + `ocx exec` (status quo) |
|---|---|---|---|---|
| Reaches hookless consumers: IDE, GUI, CI, clean shell (**5**) | 5 | 4 | 2 | 1 |
| Serves the dereference class (`JAVA_HOME`, SDK homes) (**4**) | 5 | 5 | 3 | 2 |
| Per-exec cost (**3**) | 2 | 4 | 5 | 5 |
| Corporate / managed-tier operability (**4**) | 4 | 5 | 3 | 1 |
| Security surface added (**4**) | 2 | 4 | 2 | 5 |
| Implementation cost — new mechanisms introduced (**3**) | 2 | 3 | 4 | 5 |
| Reversibility (**2**) | 3 | 4 | 4 | 5 |
| **Weighted total** | **87** | **105** | **77** | **77** |

Option A's dereference row was rescored from 1 to 5 in review: A keeps the `<group>/<entry>` link tree exactly as B does — cwd-awareness is a property of the *shim*, not of the link tree — so it serves `JAVA_HOME` just as well. **B still wins by 18**, and it wins on the axes A is actually weak on: per-exec cost (a full compose on every invocation against ocx's measured ≈21 ms recompose) and security (a cwd walk means the directory you `cd` into decides what `cmake` resolves to, which is the consent boundary D4 holds).

### Option A — cwd-aware global shim dir (mise / asdf / proto / Volta)

One `$OCX_HOME/toolchain/bin` on PATH; each trampoline walks up from cwd for an `ocx.toml`, resolves that project's lock, and execs.

| Pros | Cons |
|---|---|
| A single PATH entry serves every project with no per-project PATH management at all — the best hookless coverage of any option | Every exec pays a cwd walk plus a full compose. ocx's project recompose measures ≈21 ms; a build fanning out thousands of tool invocations multiplies that |
| Keeps the link tree, so the dereference class is served identically to B | **Consent inversion.** A cwd-walking trampoline would have to evaluate consent inside every exec, or bypass it — and bypassing it means `cd`-ing into a clone changes what `cmake` resolves to |
| Matches the most popular tools in the space | Deferred as a future capability, not rejected outright (see *Deferred*) |

### Option B — per-home rendered toolchain with launcher trampolines **(chosen)**

`<home>/toolchain/` holds `bin/<name>` trampolines for the default group and `<group>/<entry>/` links to package roots. A trampoline re-enters `ocx exec` against its own home, so it runs in the composed toolchain environment (D2, as decided by D-9); links serve the dereference class.

| Pros | Cons |
|---|---|
| One tree answers all three consumer classes | A project's `toolchain/bin` still needs *some* channel to reach PATH — hook, IDE workspace setting, `$GITHUB_PATH`, or `.envrc` |
| Reuses the shipped launcher generator, the sidecar grammar's shared rules, the surface algebra, the ladder shape and the state-stamp root; one new store field, one new launcher body, one new sidecar extension | Trampoline `bin/` is a whole-directory reconcile — stale names must be pruned, which is a delete path in derived state |
| Zero per-exec cost on the common path: an activated shell's real bin dirs shadow the session-PATH trampoline dir entirely | Every invocation that does reach a trampoline pays one full composition — the environment is read from `ocx.toml` and the lock, never baked (D2) |
| `activate` and `pinned` are ordinary `ocx.toml` keys read at re-entry, so a config edit takes effect with no re-render; `toolchain-dir` is settable from any `config.toml` tier including `[managed]` | Both arms bake an absolute **home selector**, so the tree is position-dependent on both platforms — `toolchain-dir` moves a home away from `<project>/.ocx/`, so the selector cannot be derived from `$0`. Moving a home is fixed by re-rendering |
| Names come from the user's own lock | A dependency's `binaries` claim can contribute a name the user never typed — deliberate (§ *Decided*, D-1) and accepted as R4 |

### Option C — symlink-to-real-binary bin dir (Homebrew / Nix profile)

`bin/<name>` is a symlink straight to `packages/<digest>/content/bin/<name>`; no launcher, no per-exec logic.

| Pros | Cons |
|---|---|
| Zero per-exec overhead — the cheapest possible dispatch | **Carries no environment.** A tool needing `JAVA_HOME`, a dependency's `lib/` on `LD_LIBRARY_PATH`, or a patched env resolves to a broken binary. Clean-env execution is Principle #4 of the product |
| Simplest to implement | Still needs the `<group>/<entry>` link tree anyway for the dereference class, so it removes no machinery |

**Its security score of 2 is not the Windows privilege point.** It is the surface: per-**file** symlinks written into a checkout multiply the link-following and TOCTOU surface by the number of exposed names, against a link tree whose entries are directories with one containment rule each — and, unlike a trampoline, a symlink hands the target no exec-time re-validation seam at all. The Windows privilege requirement (file symlinks need privilege; junctions are directory-only) is a **portability** defect and is scored in the NFR table's *Portability* row, not here. It was the ground on which the predecessor ADR already rejected this shape as its Option B.

### Option D — hook-only, wrap everything in `ocx exec` (status quo)

| Pros | Cons |
|---|---|
| Nothing new to build, nothing new to attack | Every motivating case stays unserved: GUI apps, corporate Windows rollout, hookless IDE, clean-shell coworker |
| Per-exec cost is zero | `ocx exec -- <tool>` is a wrapper the user must remember at every call site; it does not reach a process someone else's tooling spawns |

### Recommendation

**Option B.** The only option that serves all three consumer classes at once, the only one compatible with the consent model as it stands, and it costs one new store field plus one new launcher body because every other part already exists. Option A is the natural successor once a cwd-aware answer is wanted, and is explicitly deferred rather than rejected.

## Decision Outcome

D1–D8 are **owner-approved** and are recorded here, each with the alternative it displaced and what it costs.

### D1 — Layout: every toolchain has a home, and the home renders a tree

Every toolchain has a *home*: `$OCX_HOME` (global) or `<project>/.ocx/` (project). The rendered toolchain lives at `<home>/toolchain/`.

*Alternatives considered:* a single flattened farm keyed by project hash under `$OCX_HOME` (rejected in the predecessor ADR); rendering into a shared machine-level bin dir for both tiers (rejected — a project's derived state in the machine home is the containment failure D2 of the predecessor ADR exists to avoid).

*Consequences:* one tree per home, self-gitignored, deletable, regenerated. `.ocx/index/` untouched. The tree sits inside an attacker-controlled repository, which is why heal-before-emit (predecessor ADR) and the render stamp (§ *Render and heal triggers*) are load-bearing.

### D2 — A trampoline runs in the configured toolchain environment

*(Rewritten 2026-09-05 — owner decision D-9, § Decided. The original D2 re-entered `ocx launcher exec` against the `<group>/<entry>` link, so a trampoline carried the per-package closure env only and project `[env]` did not ride it.)*

A trampoline re-enters **`ocx exec` against its own home**. The environment it runs in is therefore the composed toolchain environment — byte for byte what `ocx env` prints and what `ocx exec` already runs children in, project `[env]` and every sibling package's variables included. A trampoline is the **third consumer of one composition**, not a fourth semantics (DD7).

**The body, POSIX, and why each part is there:**

A trampoline is the native launcher plus `NAME.launch` of kind `toolchain` (`adr_unified_launcher.md` § 3.3). It removes `OCX_GLOBAL` and `OCX_PROJECT` and runs `<ocx> --project '<abs project root>' exec -- NAME …`, or `--global exec -- NAME …` for the global home, where `<ocx>` is a non-empty `OCX_BINARY_PIN`, else the baked absolute `ocx`, else the first `ocx` on `PATH` outside the launcher's own directory (§ 3.4 there). Scripts an older release wrote stay and keep working.

- **The home selector is baked, single-quoted.** It cannot be derived from `$0`: `toolchain-dir` relocates a project's home to `<toolchain-dir>/<project-key>/toolchain`, so walking up from the trampoline reaches the keyed tree, never the project the tree describes. Single quotes keep the injection rule the shipped bodies already rely on (§ *Trampoline contract*).
- **The `unset` makes the baked selector the only selector — and it is the difference between working and exiting 64.** The chain is root-level `--global`/`OCX_GLOBAL` ▸ `--project`/`OCX_PROJECT` ▸ cwd walk (`crates/ocx_cli/src/app/project_context.rs:126`, `:275`, `:623`), and the two selectors are **mutually exclusive, including through the environment**: `check_global_project_exclusivity` (`crates/ocx_cli/src/app/context.rs:1217-1228`) rejects a set `OCX_GLOBAL` beside an explicit `--project` — and a set `OCX_PROJECT` beside `--global` — with `UsageError`, exit 64. So without the `unset`, a caller who happens to export `OCX_GLOBAL=1` makes **every project trampoline on their PATH fail** with a usage error about flags they never typed, and an exported `OCX_PROJECT` does the same to every global one. Stripping both first is what makes a trampoline's answer a function of its own home and nothing in the caller's environment. It is bound to that home, never to cwd (D8, unchanged).
- **`--project` and `--global` are root flags**, before the subcommand (`crates/ocx_cli/src/command/toolchain_exec.rs:479-484`), which is why the body spells them there.
- **The re-entry target is the toolchain-tier `ocx exec`** (`ToolchainExec`, `crates/ocx_cli/src/command/toolchain_exec.rs`) — never the OCI-tier `ocx package exec` in `command/exec.rs`, which takes package identifiers and reads no `ocx.toml`.

**Zero baked flags.** `pinned`, `lazy-mode`, group selection and project `[env]` are all read at re-entry, through exactly the ladders `ocx env` uses. Baking `--pinned` would freeze a render-time value into a file and make a trampoline disagree with `ocx env` the moment someone edits `ocx.toml` — precisely the staleness class this record exists to close. Group selection is not baked either: an empty selection expands to `DEFAULT_GROUP` (`toolchain_exec.rs:158-162`), which is the exposed set `bin/` renders. `activate` is not a composition input at all.

> *The owner asked whether the body should pass `ocx env --activate env [--pinned]`-style arguments.* **No.** Alignment is by construction: the trampoline calls the same command, which loads the same file through the same ladders, so there is nothing left for a flag to align. A flag would be a second place for the answer to live. Validation item 11 — `env` ≡ `exec` in both lanes under all three `activate` values — is the oracle that keeps them one.

**Extensibility, stated because it was asked.** The interface a trampoline depends on is `ocx exec`'s grammar plus `ocx.toml`; the sidecar and the body carry the minimum that grammar needs — a home selector and the tool stem. A future `expose = [groups]` key, or a per-hook / per-bin group configuration, is an `ocx.toml` change: it alters which names render and what `ocx exec` composes, while every sidecar byte and every trampoline body stays exactly as written. Only a future **per-group bin layout** — `<home>/toolchain/<group>/bin/` in place of one flat `bin/` — would need a new selector in the body, and that is a render-layout decision taken then, not a slot reserved now.

**The name set is metadata-declared, and dependencies are in.** The set is the `binaries` ∪ `entrypoints` claims of the default group's roots **and of every interface-admitted dependency** — exactly the shipped surface algebra, never a directory scan. The decision brief's original clause said "dependency binaries excluded"; the owner struck that on 2026-09-05 and restated the rule in the owner's own words (§ *Decided 2026-09-05*, D-1). § *Name set* below is the contract.

*Alternatives considered:* re-entering `ocx launcher exec` against the `<group>/<entry>` link — the original D2, struck by the owner: it gives a working binary with the environment its own package declares and nothing else, so a `mvn` trampoline runs without the `JAVA_HOME` the JDK beside it declares, and project `[env]` never rides; baking the composed session env into the trampoline (rejected — it goes stale immediately and would put project `[env]` on a global-tier PATH entry); a compiled per-name proxy binary on POSIX (rejected — the `env.*` shim precedent is a script for auditability, corroborated by pixi's EFS hardlink failure; a compiled dispatcher is a deferred optimization).

*Consequences:* a trampoline gives the same environment an activated shell gives, which is what makes `activate = "bin"` a coherent mode rather than a degraded one. Three follow-on obligations, each carried below: it costs **one full composition per invocation** — load `ocx.toml`, load the lock, compose — which is why the composed-env-cache trigger in *Deferred* is measured (§ *Non-Functional Requirements*, validation item 37); it makes command **resolution** a loop surface, so the composed lookup PATH must exclude both trampoline directories (validation item 22); and it makes a trampoline invocation a consent **recorder** exactly as `ocx exec` is, since `load_project_with_lock_consenting` (`crates/ocx_cli/src/app/project_context.rs:345`) stamps and never gates — consistent with DD4, which widens nothing.

### D3 — Configuration: two `ocx.toml` keys, one `config.toml` key

`activate` and `pinned` are toolchain-level `ocx.toml` keys beside `lazy-mode`. `toolchain-dir` is a `config.toml` root-level key available in every tier including `[managed]`.

*Alternatives considered:* `links`/`bin`/`stable-paths` booleans (rejected — three booleans encode six states badly); a `--global-env` flag (rejected); per-group `activate`/`pinned` (rejected — `lazy-report`'s precedent: a tier that cannot be read where it is resolved is a defect); project-level `toolchain-dir` (rejected in the predecessor ADR). Placing `activate` in `config.toml` instead is [Open question 3](#open-questions).

*Consequences:* `[shell] hook` keeps its own meaning and is untouched. The `[toolchain]` section the predecessor ADR proposed never ships.

### D4 — Materialization: `ocx pull` renders the home

`ocx pull` renders `<home>/toolchain/` always. `lazy-mode` governs *content*, never whether the tree exists. `add`, `remove`, `lock` and `update` re-render. Emitters heal before emit. A fresh clone reaches a working tree with `ocx pull`.

**Consent is not materialization.** `[shell.consent]`, `ocx shell allow` and subtree `/*` grants gate the per-prompt reconciler and nothing else.

*Alternatives considered:* rendering on first compose (rejected — makes a read path a writer); rendering on materialization state change (rejected — links target the package root in both states).

*Consequences:* this places ocx inside the norm every surveyed tool converges on — gate the ambient trigger, not the explicit command.

### D5 — Session PATH: registered by `ocx self setup`, per platform

`ocx self setup` registers **`ocx_install_bin_path`** — `$OCX_HOME/symlinks/ocx.sh/ocx/cli/current/content/bin`, resolved via the symlink store (`crates/ocx_cli/src/command/self_group/activate.rs:801-804`, hardcoded in the same shape at `crates/ocx_lib/src/setup/shims.rs:37`) — and `$OCX_HOME/toolchain/bin`, in that order, at **session** level. Only the global tier is registered; a project's `.ocx/toolchain/bin` never reaches a session PATH by ocx's own hand.

> **There is no `$OCX_HOME/bin`.** It does not exist on disk (`crates/ocx_lib/src/file_structure.rs:63-88` lists nine stores plus `locks`, none of them a `bin`), and `handshake_toolchain_cli.md:38` and `:263` deleted the name together with `UserBinStore` as part of the discarded user-wide detour. Every earlier draft of D1 and D5 that named it was wrong; `ocx_install_bin_path` is the correct spelling and is what `ocx self activate` already prepends.

*Alternatives considered:* registering the project tier too (rejected — it would let a cloned repository reach a machine-wide PATH); `/etc/paths.d` on macOS (rejected — login-shell-only, needs root, no effect on GUI apps); `~/.pam_environment` on Linux (rejected — deprecated since pam_env 1.5.0).

*Consequences:* `OCX_NO_MODIFY_PATH` applies and suppresses the whole arm. Ordering matters for more than tidiness — see D6's two-entry rule.

### D6 — Hook interplay: one new import mode, everything else unchanged

The reconciler imports each toolchain according to its `activate`. Ledger, three-way plan, consent evaluation and `ocx shell {state,allow,revoke}` are untouched.

**The global tier's two session directories are always desired, in every `activate` mode** (superseded by **A-17**). On the resulting PATH, `ocx_install_bin_path` precedes both trampoline directories and `$OCX_HOME/toolchain/bin` comes last of the three; in `bin` mode the project's `<home>/toolchain/bin` sits between them (§ *Hook import per `activate`*, validation item 9, and the design record's Flow C, which state the same order). They are session-level facts, not activation decisions — `activate = "none"` for the global toolchain still keeps them.

> **This revises round 1's H9, which was wrong** — and the cross-model pass caught it. `owned_prefixes` is `$OCX_HOME`, and `repair_owned_segments` (`crates/ocx_lib/src/shell/reconcile/plan.rs:627-673`) removes *every* PATH segment under an owned prefix that the desired set does not contribute (`contributed_elements`, `plan.rs:690`). `$OCX_HOME/toolchain/bin` sits under `$OCX_HOME`. So "never emitted in `env` mode" did not mean "left alone" — it meant the first reconcile **strips the session-PATH registration D5 had just written**, and every `→ none` transition subtracts it again. Keeping the two entries permanently desired is what makes D5 survive the hook.

**The project tier's `<home>/toolchain/bin` is emitted only in `bin` mode**, after the stamp and link-heal gates below. In `env` and `none` it is rendered and not emitted.

Ordering is load-bearing, not tidiness. A trampoline reached through the session PATH runs with no outer ocx, so `OCX_BINARY_PIN` is unset — it is set only by `Env::apply_ocx_config` (`crates/ocx_lib/src/env.rs:615`, from `cfg.self_exe`) when an outer ocx spawns the child — and the body's `${OCX_BINARY_PIN:-ocx}` falls back to a bare PATH lookup of `ocx`. `ocx_install_bin_path` first means that lookup can never resolve into a directory a repository controls (CWE-426).

*Alternatives considered:* making `bin` mode a superset of `env` mode (rejected — the clean-shell request is precisely *no variables*); excluding the global entries from the desired set in `env` mode (rejected — that was H9, and it silently deletes the session PATH, see the box above).

*Consequences:* the "exposed set" is today the default group, hardcoded (`crates/ocx_lib/src/activation.rs:569`, `DEFAULT_GROUP` from `crates/ocx_lib/src/project/internal.rs:16`). A future `expose = [groups]` key would feed `env` and `bin` alike. That door stays open; nothing is added for it now.

### D7 — Default `activate = env`, following — deliberate

Environment variables are why the hook exists: `JAVA_HOME` and SDK homes serve consumers *outside* the toolchain. Links make those values stable across upgrades. No behaviour breaks against today.

*Alternatives considered:* defaulting to `bin` (rejected — it silently drops every declared variable for every existing user); defaulting to `pinned = true` (rejected — discards the predecessor ADR's entire payoff).

### D8 — The global `bin/` composes the global toolchain only

No cwd walk. A project's `.ocx/toolchain/bin` reaches PATH through the hook (`activate = bin`), an IDE workspace setting, CI's `$GITHUB_PATH`, or `.envrc`'s `PATH_add` — **each of those recipes runs after `ocx pull`**, never before, because until the first render the directory holds whatever the repository committed.

**The hardcoded recipe is only valid while `toolchain-dir` is unset.** With `toolchain-dir` configured, a project's home is `<toolchain-dir>/<project-key>/toolchain`, which no integration can spell by hand. Integrations must query it: `ocx shell state` prints the resolved home, and under `--format json` that value is a machine-readable contract field (§ *CLI surface*). The `${workspaceFolder}/.ocx/toolchain/bin` form stays documented as the default-configuration shorthand, with the query named beside it.

*Alternatives considered:* Option A above.

*Consequences:* this is the rustup / Homebrew / Nix / winget camp. **One security residual**: an IDE or devcontainer feature putting a workspace `toolchain/bin` on a terminal's PATH does so entirely outside ocx's consent model (CWE-426). Recorded in the *Residual-risk register*.

---

## Component Contracts

Precise enough for `/hex-plan` to decompose without re-deriving anything.

### On-disk layout grammar

```
<home>/toolchain/
├── .gitignore              # "*" — written on first render, one code path for both tiers
├── bin/                    # trampolines for the DEFAULT group only (D2, D6)
│   ├── <name>              # POSIX: generated launcher script (0755)
│   ├── <name>.exe          # Windows: hardlink from ShimBinStore
│   └── <name>.exec         #   … + sidecar: one home selector, one line (D2)
└── <group>/                # "default" + every named group selected by -g
    └── <entry>/            # lock-entry name → link to $OCX_HOME/packages/<…digest root…>
                            #   dir symlink; NTFS junction on Windows, absolute target
```

**Store versus home — one type each, and they are not the same type.**

- **`ToolchainStore`** is the **global** tree only: `$OCX_HOME/toolchain/`, a `FileStructure` field built once in `with_root`, never re-constructed by a literal path join, outside the GC graph (the `ShimBinStore` posture).
- **A project home is a value, not a store.** `resolve_toolchain_home(project_dir: &Path, config: &Config) -> ToolchainHome` yields `<project>/.ocx/toolchain` by default, or `<toolchain-dir>/<project-key>/toolchain` when `toolchain-dir` is set, with `<project-key>` = `ReferenceManager::name_for_path` over the canonical project directory — the same 16-hex derivation `projects/` and `state/projects/<key>/` already use. This is what the predecessor ADR means by "project-rooted trees are managed via `project/`, not as stores"; the three records now say it in the same words.

Other layout facts:

- `bin` is **reserved as a group name and as a tool name** (like `default` and `all`), so a future per-group `<group>/bin/` stays possible without a layout break.
- `<group>/<entry>` links are written with `symlink::replace_atomic` under the predecessor ADR's containment policy (ARCH-4c), take no `refs/symlinks/` back-reference, and target the package root in **both** materialization states.
- **Repointing a link is atomic on POSIX only.** `rename_replace` (`crates/ocx_lib/src/symlink.rs:203-222`) documents `rename(2)` as atomic; the Windows arm (`:283-300`) is a **remove-then-rename with a bounded non-atomic window**, and its convergence argument rests on "concurrent same-hash installers stage an *equivalent* junction" — that is, on cooperating ocx writers. Inside an attacker-writable project home that premise does not hold. Residual row R8.

### Reserved and validated names

| Name | Rejected as | Site | Exit code |
|---|---|---|---|
| `default` | group | `crates/ocx_lib/src/project/config.rs:612` (exists) | 78 |
| `all` | group | `crates/ocx_lib/src/project/config.rs:627` (exists) | 78 |
| `bin` | group **and** tool | group check beside `:612`/`:627`; **tool check is new** | 78 |

**A strict charset validator for group names and `[tools]` keys is new, and is a security control, not tidiness.** Neither is validated today: `parse_tool_map` (`crates/ocx_lib/src/project/config.rs:818`) validates values only, and the parse path (`:642-645`) inserts every `[group.<name>]` key into the map after checking only that it is not `default` or `all`.

**What it defends changed with D-9; the rule did not.** The original justification was that both strings are baked verbatim into a generated shell script — under D-9 the trampoline body carries neither (§ *Trampoline contract*). Two reasons survive and are sufficient on their own: both become **path components** of the rendered tree (`<home>/toolchain/<group>/<entry>`), where a `/`, a `..` or a control byte escapes the very home the containment policy is written against; and in following mode `ocx env` emits those paths as **environment values**, so a group name still reaches an `eval`-ed export line, by a second route. Both must satisfy:

```
^[A-Za-z0-9][A-Za-z0-9._-]*$      (max 64 bytes)
```

**Only the length bound is shared with the slug grammar.** `SLUG_MAX_LEN = 64` (`crates/ocx_lib/src/package/metadata/slug.rs:18`) is reused verbatim; `SLUG_PATTERN_STR = ^[a-z0-9][a-z0-9_-]*$` (`slug.rs:17`) is **not** — the charset above is deliberately wider by uppercase and `.`, because these keys name existing user-authored bindings (`MSBuild`, `python3.13`) and narrowing them to the slug grammar would break projects for a reason unrelated to the injection this validator exists to close.

A violation is a `ProjectErrorKind` in the same class as `ReservedGroupName` (exit **78**), naming the offending key. The validator fires for `[tools]`, for every `[group.<g>].tools`, and for every `[group.<g>]` name. It is the same new `[tools]`-key validator the `bin` reservation needs — one validator, two reasons.

**Reserved-name comparison folds ASCII case on every platform.** `BinaryName` is case-preserving and derives `Ord` over the raw string (`crates/ocx_lib/src/package/metadata/binary.rs:20-23`), and the existing `ocx` refusal is a raw `==` (`crates/ocx_lib/src/package_manager/tasks/prepare_lazy.rs:307`), so `Ocx` slips through today. Every reserved-name and refusal check compares the ASCII-lowercased name. Separately, the **name set dedupes on the case-folded key where the target filesystem is case-insensitive** (Windows, default APFS), with the same last-walked-first winner — otherwise `Make` and `make` render two entries that are one file.

### `ocx.toml` keys and the activate × pinned matrix

```toml
# global $OCX_HOME/ocx.toml or project ocx.toml — top-level, beside lazy-mode
activate = "env"    # "env" | "bin" | "none";  default "env"
pinned   = false    # bool;                    default false
```

| | `pinned = false` (following, default) | `pinned = true` |
|---|---|---|
| **`activate = "env"`** (default) | Hook exports declared vars and prepends real bin dirs as **link paths**, which land ahead of everything. Global `bin/`: **rendered and in the desired set**, as in every mode. Project `bin/`: **rendered, not emitted**. | Hook exports **digest paths** and digest-resolved vars. **No `<group>/<entry>` links rendered.** Same `bin/` treatment. |
| **`activate = "bin"`** | No variables, no patches env. The project's `<home>/toolchain/bin` is emitted between `ocx_install_bin_path` and `$OCX_HOME/toolchain/bin` (§ *Hook import per `activate`*), after the stamp and link-heal gates. Links rendered, for the dereference consumers. | Same, with no links rendered. |
| **`activate = "none"`** | Hook contributes nothing **for this toolchain**. The two global session entries are unaffected — they are session-level, not activation. The tree is **still rendered** by `pull`. | Same, with no links rendered. |

**No cell of that matrix changes a trampoline body** *(D-9)*. A trampoline bakes no digest and no link path — it reads `pinned` at re-entry through the ladder below — so flipping `pinned` changes which paths the *composition* yields and leaves `bin/` byte-identical. Under the old D2 this table had trampolines churning on every version bump; they no longer do.

Two properties fall out and are contracts:

1. **Rendering is independent of `activate`.** `activate` decides only what the reconciler imports.
2. **`pinned` is a property of every emitter, not of a mode.** `ocx env`, `ocx exec`, `ocx direnv export` and the hook in `env` mode all give digest paths under `pinned = true` — and a trampoline inherits that by being one of them, not by baking anything.

### Resolution ladders

One generic type, not two copies. `LazyModeLadder` (`crates/ocx_lib/src/lazy.rs:210-272`) is the shape; the two new keys use a parameterized `Ladder<T>` with a `resolve(self, floor: T) -> T` most-specific-first `.or()` chain and a **literal** floor. Whether `LazyModeLadder` itself is refactored onto `Ladder<LazyMode>` is a mechanical follow-up, not a prerequisite.

| Key | Tiers, most specific first | Floor |
|---|---|---|
| `pinned` | `--pinned` (on `ocx env` / `ocx exec`) ▸ `ocx.toml` `pinned` ▸ `OCX_TOOLCHAIN_PINNED` | `false` |
| `activate` | `ocx.toml` `activate` ▸ `OCX_TOOLCHAIN_ACTIVATE` | `env` |

**Naming rule** *(owner, 2026-09-05 — § Decided, D-6)*: **inside `ocx.toml` a key is bare, because the file is the toolchain**; outside it the noun is explicit. So the keys stay `activate` and `pinned`, the env floors are `OCX_TOOLCHAIN_ACTIVATE` and `OCX_TOOLCHAIN_PINNED`, and the setup flag is `--toolchain-activate`. The per-call `--pinned` on `ocx env` / `ocx exec` stays bare: both are toolchain-tier commands, so the context is already the toolchain.

`OCX_LAZY_MODE` is **not** an exception to this rule: lazy mode governs the package layer as well as the toolchain (owner, 2026-09-05), so its noun is correctly unqualified and it stays as spelled.

**The environment variable is the weakest tier, not an override.** `OCX_TOOLCHAIN_ACTIVATE` and `OCX_TOOLCHAIN_PINNED` are *defaults for a toolchain that states none* — identical to `OCX_LAZY_MODE`. This surprises people who expect env to win, so it is stated in `environment.md` in those words. Both readers fold case and warn-and-fall-back on an unrecognized value.

`activate` has **no per-call CLI flag**: no command's behaviour changes per invocation with it — the hook reads it. `ocx self setup --toolchain-activate <mode>` is a persistence flag, not a per-call one.

### `config.toml` placement key

```toml
# root-level scalar, any tier including [managed]
toolchain-dir = "~/.cache/ocx/toolchain"          # Unix
# toolchain-dir = "%LOCALAPPDATA%\\ocx\\toolchain"  # Windows
```

- A **root**, not a literal path: project trees land at `<root>/<project-key>/toolchain/`, so one fleet-wide value never collides across projects.
- **The global home ignores it.** `$OCX_HOME/toolchain/` never moves.
- `OCX_TOOLCHAIN_DIR` is the env spelling; resolution-affecting, so it joins `OcxConfigView` and `Env::apply_ocx_config` (`crates/ocx_lib/src/env.rs:609-687`) and is documented in `environment.md`.
- Forward-compat: no `deny_unknown_fields` anywhere in the `Config` tree, so an older binary ignores the key.

**Three refusals at config parse, all security controls** (exit **78**, `ConfigError`, per `quality-rust-exit-codes.md`):

1. **The root must resolve inside the user's own home or inside `$OCX_HOME`.** After canonicalization it is required to be a descendant of `$HOME` (Unix) / `%USERPROFILE%` (Windows), or of `$OCX_HOME` — compared component-wise, never as a string prefix. Anything else is refused. *(added 2026-09-05, cross-model gate)* This is the load-bearing check, and it subsumes the enumeration below.
2. **Never a filesystem root or a system prefix**, kept as a defence in depth for the case where `$HOME` itself is set to something absurd: refused if it resolves to `/`, or to any of `/usr`, `/bin`, `/sbin`, `/lib`, `/lib64`, `/etc`, `/var`, `/opt`, `/boot`, `/dev`, `/proc`, `/sys`, `/System`, `/Library`, `/Applications`, `/private`, a bare drive root (`C:\`), `%SystemRoot%` and its subtree, `C:\Program Files`, `C:\Program Files (x86)`, or `C:\ProgramData`. The reason is B2 below: an owned prefix is a *deletion* authority.
3. **The resolved root must be owner-owned and not group- or world-writable.** On Unix, `st_uid` equals the effective uid and the mode carries neither `0o020` nor `0o002`; on Windows, the directory's owner is the current user. Refused with an error naming the path and the failing property.

**Why containment, and not a stronger ancestor check.** Checks 2 and 3 look only at the resolved root itself, so they say nothing about its **ancestors**: a world-writable directory anywhere on the path can be renamed or replaced between parse and use, and on Windows an owner SID says nothing about a DACL that grants another principal write access. A `/tmp/ocx-tc` root passes both and is trivially hijackable. Check 1 removes that class wholesale, without the portability problem — a full component walk with reparse-point rejection and Windows effective-ACL evaluation is a real piece of work with its own failure modes, and confining the root to a hierarchy the user already owns end to end buys the same property for one canonicalize-and-compare.

**Stated residual — a writable ancestor *inside* the user's own home.** If the user has themselves made an intermediate directory group- or world-writable, containment does not save them; a local attacker in that group can still substitute the root. This is accepted: at that point the attacker can equally rewrite `~/.profile`, and OCX is not the weakest link. **Deferred** (§ *Deferred*) is the stronger form: a use-time component walk that rejects symlinks and NTFS reparse points and refuses any ancestor writable by a principal other than the user, with effective-ACL inspection on Windows rather than owner comparison. It is registered as R9.

### CLI surface

Nothing in the signed CLI taxonomy changes. Additions only:

| Command | Change |
|---|---|
| `ocx [--global] pull [-g GROUP]... [--dry-run]` | Renders `<home>/toolchain/` as a **whole-compose pass after roots resolve**. `bin/` covers the **default group** only. `<group>/<entry>` links follow `-g`'s shipped default: **bare `ocx pull` renders links for every `[tools]` and `[group.*]` entry in the lock** (`crates/ocx_cli/src/command/pull.rs:41-49`), `-g` narrows to the named groups. `--dry-run` reports the tree delta, writes nothing, **and performs no heal**. |
| `ocx [--global] {add,remove,lock,update}` | Re-render, same pass, same scope rule: `bin/` = default group, links = every group in the lock. |
| `ocx self setup [--toolchain-activate <env\|bin\|none>]` | Persists `activate` into the **global** `ocx.toml`. **Omitted = untouched.** |
| `ocx env` / `ocx exec` | Gain `--pinned` (`options::Pinned`) — designed by the predecessor ADR, **not yet implemented**; delivered with this work. |
| `ocx shell state` | Prints the **resolved toolchain home** and the effective `activate` / `pinned` values. Under `--format json` the resolved home is a machine-readable field, and that is a **contract**: it is how an IDE, a devcontainer feature or a CI step discovers the home when `toolchain-dir` is configured (D8). Still read-only, still never eval-able. |

**Named boundary change.** `ocx self setup --activate` makes `self setup` a writer of the **global toolchain manifest**, which until now only `add`/`remove`/`lock`/`update` touched. It routes through `project::mutate` under `acquire_project_lock_for_file`, never a second `toml_edit` site, and **creates `$OCX_HOME/ocx.toml` when absent** with only that key — the "missing file is the create case" rule `setup::shell_config::set_flag` (`crates/ocx_lib/src/setup/shell_config.rs:70`) already applies to `config.toml`. Without creation, `--activate` silently no-ops on a fresh install, which is exactly when a corporate rollout sets it.

### Trampoline contract

**One body per exposed name — no variants.** There is no linked / pinned / deferred split at this layer any more: `pinned` and `lazy-mode` are read at re-entry (D2), and a deferred tool is materialized *inside* `ocx exec`'s composition through the shipped lazy shim slots, never by the trampoline. That collapse is what turns the three-row Windows sidecar table below into one row.

**POSIX.** A generated `sh` script, mode 0755. Shape (not code):

```
#!/bin/sh
# Generated by ocx at install time. Do not edit.
#  unset OCX_GLOBAL OCX_PROJECT
#  exec "${OCX_BINARY_PIN:-ocx}" --project '<abs project root>' exec -- "$(basename "$0")" "$@"
#     … the global home renders `--global` in place of `--project '<…>'`
```

**The baked home selector is a single-quoted literal — never interpolated inside double quotes.** `LauncherSafeString` (`crates/ocx_lib/src/package_manager/launcher/safety.rs`) rejects exactly `' " \n \r \0`; `$`, backtick and `\` are deliberately admissible, and `%` is explicitly pinned as valid (`safety.rs:99-115`, the `100%real` test). Its whole premise is the **single-quoted** context the shipped bodies use (`body.rs:68` and `:107`, both `'{…}'`). A double-quoted `"<abs project root>"` would make `$(…)` anywhere in a project's own directory path a command substitution running at every invocation. The single-quoted form is what makes the rejection set sufficient, and the writer **refuses**, naming the path, when the project root contains a `'` or a newline — the same refusal the macOS session-PATH writer makes for the same reason (§ *Session PATH*).

Other properties:

- **Only the home selector is baked.** No group, no entry, no digest, no flag. The tree is therefore *position-dependent* — a moved home needs a re-render, which `ocx pull` is — and this is deliberate: `toolchain-dir` puts a project's home at `<toolchain-dir>/<project-key>/toolchain`, from which no `$0` walk can recover the project directory `ocx exec` must be pointed at.
- **`$0` is used for the tool name only, not for self-location.** `$(basename "$0")` names the tool; the home comes from the baked selector. This removes the whole `readlink -f` / symlinked-elsewhere class the earlier link-relative design had to defend against ([rustup#2858](https://github.com/rust-lang/rustup/issues/2858), [#3136](https://github.com/rust-lang/rustup/issues/3136), [#4224](https://github.com/rust-lang/rustup/issues/4224)) — a trampoline symlinked from an unrelated directory resolves the same home, by construction rather than by a portable symlink walk.
- **`exec -a` argv0 spoofing is bounded.** A caller can hand the trampoline any `argv[0]` and `$(basename "$0")` forwards it — but the forwarded name is only a **name to resolve on the composed PATH** of the home the baked selector names. A spoofed name that the composition does not provide fails at command resolution (exit 65, item 22); it cannot reach outside the composition, because resolution excludes the ambient PATH (same item).
- **Cannot promise:** nothing about `$0` beyond the basename, which is the only thing this body reads from it.

**Windows — no third sidecar for new launchers.** A trampoline written by this release is `NAME.exe` plus `NAME.launch` of kind `toolchain`, the same pair as on POSIX (`adr_unified_launcher.md` § 3). The `.exec` sidecar of earlier releases (one line: the absolute project root or `global`, optionally the baked `ocx.exe`) stays on disk with its own `.exe`, keeps working, and is still recognised by `is_ocx_trampoline`. The child command line keeps the root-flag-first shape, and `OCX_GLOBAL` and `OCX_PROJECT` are removed from the child.

**`.shimref` has a producer, and it is not the trampoline.** D-2 (the Windows `lazy-mode` floor is lifted in this work) stands, but its producer is re-anchored: since a trampoline bakes no pinned identifier, the first `.shimref` writer is the **Windows shim-slot arm of `prepare_lazy`** — the same producer the POSIX side already has. `LazyModeLadder::resolve_for_host` forces the mode to `Never` on Windows today (`crates/ocx_lib/src/lazy.rs:255-268`) and its own comment names the removal condition exactly: *"Deleted in the same change that adds the Windows shim PRODUCER."* WP-6 writes that producer and removes the `cfg!(windows)` branch together, and **Windows deferred loading ships here** with its own acceptance coverage (validation item 15a): a Windows host with `lazy-mode = "always"` gets `.shimref` sidecars in its shim slots, `launcher shim` materializes on first invocation, and the composed environment matches the eager one.

**Wire-ABI canary.** **One new wire token**, `WIRE_SUBCOMMAND_EXEC` — the third, beside `WIRE_SUBCOMMAND` (`launcher exec`) and `WIRE_SUBCOMMAND_SHIM` (`launcher shim`), and the third to carry the same two-producer problem: `ocx_lib` cannot depend on the shim crate, so nothing the compiler sees binds the shim's literal to the POSIX body's. The paired-golden set therefore gains **one pair** — a byte-exact assertion on the trampoline body in `body.rs`, beside `launcher_wire_token_is_bound_to_shim_producer` (`body.rs:242`) and `launcher_shim_wire_token_is_bound_to_shim_producer` (`body.rs:358`), and its restatement from the shim side beside `shim_wire_token_matches_sh_body` and `shim_ref_wire_token_matches_sh_shim_body` (`crates/ocx_shim/src/main.rs`). The two shipped tokens keep their producers untouched: `entrypoints/` launchers and lazy shim slots still emit `launcher exec` and `launcher shim` respectively, and nothing in this record changes that.

### Name set

**Name set — the owner's rule, verbatim** (2026-09-05): *"we do not add what is on PATH — that would require detecting executables on PATH at install time; we use the metadata description of packages including their dependencies, which are all entrypoints and binaries (the metadata claims) on the interface surface. It is very important that dependencies are included (if on the dependent's interface surface)."*

Three things follow, and they are the contract: the set comes from **metadata claims only**, never from probing a filesystem or a `PATH`; it is `binaries` ∪ `entrypoints`; and an **interface-admitted dependency contributes its claims like a root does**. That is precisely the shipped algebra, which is why nothing is re-derived here.

**Name set.** The consumer (interface) surface of the **default group's** roots *and their admitted dependencies*: the closure is pre-filtered by `inspect::admitted_on_surface(node, /* self_view */ false)` (`crates/ocx_lib/src/package_manager/tasks/inspect.rs:550`), then the shared name-set function unions each admitted node's `binaries` claim and declared entry points through `composer::carrier_crosses` (`crates/ocx_lib/src/package_manager/composer.rs:163-199`). **The algebra is reused, never re-derived.**

**`interface_shim_names` is refactored to carry ownership, and moves.** It returns `BTreeSet<BinaryName>` today (`crates/ocx_lib/src/package_manager/tasks/prepare_lazy.rs:270-317`), which discards which package claimed which name — and the render needs that for the collision rule and for `ocx inspect` reporting. It moves to `package_manager/tasks/toolchain_names.rs` as `exposed_names`, returning a map from name to owner; `prepare_lazy` consumes the keys and is otherwise unchanged. **The design record is the type authority** — `system_design_toolchain_activation.md` § *Type signatures* carries `NameOwner`, including its `shadowed` field. **One algebra, one name-set function, four consumers**: `ocx env`, `inspect --closure`, `prepare_lazy`, and the rendered `bin/`.

One deliberate divergence in policy, which makes the function parameterized rather than copied: **`ShimNamesNotEnumerable` must not be fatal here.** A package claiming neither `binaries` nor entry points is a refusal for a *deferred* tool but is ordinary for a render — it contributes no names. The policy is a parameter (`Refuse` for `prepare_lazy`, `Skip` for render).

**A package with no `binaries` claim gets no trampolines. Full stop.** There is no post-pull scan fallback. `scan_interface_binaries` (`crates/ocx_lib/src/package/bin_scan.rs:53-63`, `:92-110`) is an **authoring-time** function: it takes `&AuthoringMetadata`, and it scans install-path-rooted, interface-visible `Path` env targets rather than a package's `content/bin`. Re-purposing it at render time would mean a second, differently-shaped scanner for a case `ocx inspect` already reports honestly as `binaries_complete = false` (`tasks/inspect.rs:132-151`), and which the mirrored fleet already closes by auto-scanning at `ocx package create`. Dropped as YAGNI.

**Collision rules — one tier. No refusal, no warning.** *(Owner decision, 2026-09-05 — see § Decided, D-4.)*

| Case | Behaviour |
|---|---|
| Any name collision at all — with `ocx` itself, with a privilege name, with a system tool, or across two packages in one composition | **Debug level, and visible in `ocx inspect`.** Last tool walked wins, matching composed-PATH order (`env-composition.md:221`). Never a refusal. Never a warning. |

**Why nothing is refused.** Two drafts tried to draw a line here and both were wrong. The first warned when a non-root package claimed a name on a denylist (`git`, `curl`, `ssh`, `sh`, …); round 1 killed it, because a toolchain that ships `git` is the product's purpose, so the warning fires forever on a legitimate steady state — the "WARN on a common benign state" the owner's doctrine forbids. The second kept hard refusals for `ocx` and five privilege names; the owner struck those too: **a project may legitimately pin its own `ocx` and shadow the name for itself, so everything has to keep working.** A refusal there breaks a supported use case to defend against a threat the trust model already covers. YAGNI.

**This relaxes a shipped refusal, deliberately.** `interface_shim_names` returns `PackageErrorKind::ShimNameShadowsOcx` today when a claimed name is the literal `ocx` (`crates/ocx_lib/src/package_manager/tasks/prepare_lazy.rs:307-312`). **Shim slots and trampolines follow one rule**, so that refusal becomes a debug-level note in the same work package that moves the function (WP-5). The one test that flips is `interface_shim_names_refuses_the_literal_ocx_name` (`prepare_lazy.rs:666`) — renamed and inverted to assert the name is admitted and logged. `PackageErrorKind::ShimNameShadowsOcx` is deleted rather than deprecated, per the internal-code stability tier; no `ShimNameReserved` kind is ever introduced.

**What actually bounds name squatting** is not a denylist: the names come from a lock the user pinned to digests, the hook path is consent-gated, and putting a trampoline directory on PATH is the user's own choice. Recorded as an accepted residual (R4) with the npm bin-entry harvesting precedent as the trigger for revisiting it.

### Hook import per `activate`

Two global entries are desired **unconditionally, in every row below** (superseded by **A-17**): `ocx_install_bin_path` and `$OCX_HOME/toolchain/bin`. They are the ones `ocx self setup` registered at session level (D5), and dropping them from the desired set is what deletes that registration (D6).

**Relative order among these three entries**, front to back on the resulting PATH:

1. `ocx_install_bin_path` — ahead of both trampoline directories, so a trampoline's `${OCX_BINARY_PIN:-ocx}` fallback can never resolve `ocx` out of a repository-controlled directory.
2. The project's `<home>/toolchain/bin` — only in `bin` mode, so a project tool shadows the global one.
3. `$OCX_HOME/toolchain/bin` — always present.

This fixes their order relative to *each other*. It says nothing about where the block sits overall: in `env` mode the real bin dirs still prepend ahead of all three under move-to-front semantics (`env-composition.md:221`), which is exactly why a trampoline never runs in an activated shell.

| `activate` | What the reconciler emits **in addition**, for that toolchain |
|---|---|
| `env` | Today's entries, with **link paths** in place of digest paths when following. Not the project's `toolchain/bin`. |
| `bin` | One path entry: the project's `<home>/toolchain/bin`, at position 2 above. No variables. No patches env. Emitted **only** after the render-stamp check *and* the link heal below both pass. |
| `none` | Nothing. |

**`owned_prefixes` — narrow, and never a configured root as given.** `plan(desired, current, ledger, owned_prefixes)` (`crates/ocx_lib/src/shell/reconcile/plan.rs:97`) treats an owned prefix as a **deletion authority**: `repair_owned_segments` (`plan.rs:627-673`) removes *every* PATH segment under an owned prefix that the desired set does not declare. Owning a bare `toolchain-dir` of `/usr` would therefore strip `/usr/bin` from the user's PATH on the next prompt. Accordingly:

- `$OCX_HOME` stays the global prefix, unchanged (`crates/ocx_cli/src/command/self_group/activate.rs:352` supplies it today).
- The project prefix added is **`<home>` for the consented, in-scope project only** — `<project>/.ocx/toolchain/` or `<toolchain-dir>/<project-key>/toolchain/`. Never the bare `toolchain-dir` root, never a project that consent refused, never a project that is not the one in scope.
- The `toolchain-dir` parse refusals above are the second line of defence, for the case where the key names a system prefix at all.

Heal runs **strictly after consent**, unchanged. A consent-refused project's tree is left untouched.

### Render and heal triggers

| Trigger | Renders `bin/` | Renders `<group>/<entry>` | Heals |
|---|---|---|---|
| `ocx [--global] pull` | ✔ (default group) | ✔ (every group in the lock; `-g` narrows) | ✔ |
| `ocx [--global] {add,remove,lock,update}` | ✔ (default group) | ✔ (every group in the lock) | ✔ |
| `ocx env` / `ocx exec` / `ocx direnv export` / `self activate --reconcile` | ✘ | ✘ | ✔ (heal-before-emit) |
| `ocx pull --dry-run` | ✘ | ✘ | ✘ (**no heal** — dry-run writes nothing, including repairs) |
| `ocx inspect` / `ocx status` / `ocx shell state` | ✘ | ✘ | ✘ (neither emits nor composes) |

**Each render with new content writes a new directory** `shells/default-<16 random hex>/bin`, published by one rename, then switches `active` (`adr_unified_launcher.md` § 6.4). The render deletes nothing; `ocx clean` retires directories the stamp no longer names. `move_dir` is not used.

**A render stamp gates `bin` mode, and it is the fix for the committed-`bin/` attack.** The threat is concrete and is the one `adr_shell_env_overhaul.md:195` names: a consented clone that force-commits `.ocx/toolchain/bin/cmake` would, without this, reach PATH-front on the first prompt, before any `ocx pull` had rendered or pruned anything. Heal as the predecessor ADR defines it does not cover it — heal verifies `<group>/<entry>` links, and this attack ships no links at all.

Contract:

- Every render writes a **render stamp** beside the existing consent stamp, under `state/projects/<key>/` for a project home and under `$OCX_HOME/state/` for the global one — the shipped `StateStore` root, no new store. The stamp records the resolved home, the computed name set, and a fingerprint of the rendered `bin/` tree. Stamp v2 is a separate file `render_stamp.v2.json`; it records `shell_dir`, `previous_shell_dir`, `fingerprint` and `generation`, and its bin fingerprint covers `shells/<shell_dir>/bin`, records included. The v1 file is never written by this release and stays readable (`adr_unified_launcher.md` § 8.2).
- **The fingerprint covers exactly this**: the sorted list of `bin/` entry names, plus per entry a content hash of the POSIX launcher body; on Windows, the `.exe`'s hardlink identity against the `ShimBinStore` blob and the sidecar's bytes; **and the sorted `<group>/<entry>` → digest-root pairs the default group's trampolines dispatch through**. **No mtime**, so a checkout that rewrites timestamps does not invalidate it.
- **The link targets stay in the fingerprint, for a narrower reason than before** *(rewritten 2026-09-05, D-9)*. A trampoline dispatches nothing through `<group>/<entry>` any more — it re-enters `ocx exec`, which composes from the lock — so a repointed link can no longer make the wrong package run *through a trampoline*. The links are authenticated because they are still **consumed**: an `env`-mode PATH prepend and every dereference value (`JAVA_HOME`, an SDK home) resolve through them, and `bin` mode's heal needs a fingerprint to know it has work. A branch switch or a second checkout can repoint a link at a **different but entirely valid** installed package while every byte under `bin/` stays identical, and no consumer of the link holds lock context to tell one legitimately-installed package from another. So `bin/` bytes alone do not pin the tree, and both halves stay in the stamp.
- **Therefore `bin` mode also heals the links before emitting** — the same lock-only heal the predecessor ADR defines for composing emitters, narrowed to the default group: `readlink` each `<group>/<entry>` and compare against the lock-derived digest root, `lock_scoped` repoint on mismatch. **Pure lock arithmetic: no compose, no metadata read, no network.** Cost is N `readlink` calls per prompt for N default-group entries, alongside the `bin/` hashes. The fingerprint check runs first and usually answers before the walk is needed.
- **In `bin` mode the reconciler emits `<home>/toolchain/bin` only when a stamp exists for that home *and* the directory's fingerprint matches it.** The fingerprint **is recomputed from the directory on each prompt** — a fingerprint can only be matched by recomputing it — but that recomputation is **a directory read plus N small file hashes: no compose, no metadata read, no network**. `bin/` holds one entry per exposed name, so N is the toolchain's tool count; the cost sits well inside the 4.8 ms no-op budget, unlike the compose a byte-exact re-render would need. No stamp, or a mismatch, means the entry is not emitted, one debug line, and no PATH change. A fresh clone is therefore **inert for `bin` mode** until `ocx pull` renders — the same posture consent already gives, for the same reason.
- Repair is `ocx pull`'s job, not the prompt's. The next render reconciles and prunes.

> **Deviation from the review's literal instruction, stated.** B3 asked for a byte-exact re-render of `bin/` on every emit path that would put it on PATH. Computing the expected trampoline for every name requires the name set, which requires a resolved metadata read — a full compose on **every prompt**, against a reconciler whose no-op path is budgeted at 4.8 ms. The stamp delivers the same security property (a foreign or unrendered `bin/` never reaches PATH) at a fingerprint's cost, and it is strictly stronger on the fresh-clone case, which the byte-exact compare would have *allowed* to emit as soon as one legitimate name matched.

`<group>/<entry>` links keep the predecessor ADR's rule: temp name plus rename, per-entry, idempotent under concurrent healers — atomic on POSIX, bounded-window on Windows (R8).

**Registration invariant, carried from the predecessor ADR and restated against the `pull` trigger.** Materializing a **project** tree registers the project in the `projects/` GC ledger; the **global** tree registers nothing — `register` is a no-op for `$OCX_HOME` under the no-self-link invariant (ARCH-1b), and the global lock is rooted implicitly. Since `pull` is now a render trigger, `ocx pull` in a project is a ledger writer where it previously was only through its lock save. Both directions carry a validation item.

### Session PATH, per platform

`ocx self setup` registers `ocx_install_bin_path`, then `$OCX_HOME/toolchain/bin`.

**Encoding is per format, and what cannot be encoded is refused before writing**, with an error naming the offending path. This matters because `%` is admissible in a package root by design (`safety.rs:99-115`) and `$OCX_HOME` is user-chosen.

| Format | Structure | Refused before writing | Escaped |
|---|---|---|---|
| `~/.config/environment.d/ocx.conf` | line-structured `KEY=VALUE`, with `${FOO}` / `${FOO:-x}` expansion at session-manager read time | a path containing `\n`, `\r` (injects an unrelated variable line) or `$` (expands to something else at read) | — |
| `~/Library/LaunchAgents/sh.ocx.path.plist` | XML | control characters XML 1.0 forbids | `&`, `<`, `>` XML-escaped. launchd **silently no-loads** a malformed plist, so escaping — not refusal — is the only outcome a user could diagnose |
| `HKCU\Environment\Path` (`REG_EXPAND_SZ`) | `%…%` pairs expand at read time | a path containing `%` — **no escape exists** in `REG_EXPAND_SZ`, so a `100%real` home cannot be represented and is refused rather than silently mangled | — |

**Windows.**
- Direct registry write to `HKCU\Environment\Path`. **Never `setx`** — it truncates silently at 1024 characters and has corrupted real users' PATH in shipped installers ([desktop/desktop#18176](https://github.com/desktop/desktop/issues/18176)).
- Write `REG_EXPAND_SZ` **unconditionally**. Read the existing type only to decide *how to merge*. rustup shipped `REG_SZ` here and broke `%VAR%` expansion for every *other* entry already on PATH ([rust-lang/rustup#261](https://github.com/rust-lang/rustup/issues/261)).
- **Idempotent by presence test, not by append.** Merge rule: split the existing value on `;`, drop empty segments, drop any existing occurrence of either of our two directories (compared case-insensitively, as Windows paths are), then prepend the two in order and rejoin. A second `ocx self setup` is a no-op and the value does not grow.
- Broadcast `WM_SETTINGCHANGE` with `SendMessageTimeoutW(HWND_BROADCAST, …, "Environment", SMTO_ABORTIFHUNG, 5000, …)`.
- `windows-sys` is already a workspace dependency (`Cargo.toml:228`) but carries neither `Win32_System_Registry` nor `Win32_UI_WindowsAndMessaging`. Two feature additions, **no new crate**.
- **Cannot promise:** an already-open terminal or IDE seeing the change without restart; winning a collision against an entry on the **System** PATH — Windows resolves System before User and write order cannot change that.

**Linux.**
- `~/.config/environment.d/ocx.conf` with a `PATH=…:$PATH` prepend, **and** the existing `~/.profile` managed block. **Co-primary, not primary-and-fallback**: `environment.d` reaches only processes under `systemd --user`, confirmed for GNOME and KDE Plasma Wayland; LightDM (by default), SDDM and non-systemd desktops never read it.
- `~/.pam_environment` is not written — deprecated since pam_env 1.5.0.
- Owner-only-write permission hygiene (CWE-732).
- **Cannot promise:** PATH visibility on a desktop that is neither a systemd-user session nor profile-sourcing (a bare i3/sway started outside any Xsession wrapper); or inside a **Flatpak- or Snap-sandboxed** application, whose PATH is set by the sandbox and is not inherited from the session ([Flatpak sandbox](https://github.com/flatpak/flatpak/wiki/Sandbox)).

**macOS.**
- A `RunAtLoad=true` LaunchAgent at `~/Library/LaunchAgents/sh.ocx.path.plist`. Its `ProgramArguments` are **`/bin/sh -c <merge script>`**, not `launchctl setenv PATH <literal>`.
- **It must be a load-time merge, not a setup-time snapshot.** launchd runs no shell of its own, so a plist argument is passed verbatim to `execve` and `$PATH` inside it is four literal characters. Baking a composed literal at `ocx self setup` time therefore freezes whatever PATH existed *that day* and replays it at **every subsequent login**, silently reverting any change another tool made in between. The `/bin/sh -c` form is what makes the value a function of the *then-current* session instead:

  ```sh
  # ProgramArguments: ["/bin/sh", "-c", <this>]
  b='OCX_BIN'; t='OCX_TC'
  cur=$(/bin/launchctl getenv PATH)
  [ -n "$cur" ] || cur=/usr/bin:/bin:/usr/sbin:/sbin
  # remove any prior occurrence of our two segments, then re-insert them in front
  out=$(printf '%s\n' "$cur" | tr ':' '\n' | grep -vxF "$b" | grep -vxF "$t" | paste -sd: -)
  /bin/launchctl setenv PATH "$b:$t${out:+:$out}"
  ```

  **Each directory appears exactly once in the script, single-quoted, and every later use is a variable expansion.** That binding is the whole safety argument: inside `'…'` nothing expands, and `"$b"` expands the variable without re-scanning its value, so a `$`, a backtick or a `\` in `$OCX_HOME` is inert at both sites. Interpolating the directories directly into the final double-quoted word — which an earlier draft did — would have re-opened B1 in a second place, because a double-quoted word *does* expand `$` and backtick.

  **`LauncherSafeString` is not the guarantee here.** It rejects only `'`, `"`, `\n`, `\r`, `\0` (`crates/ocx_lib/src/package_manager/launcher/safety.rs:47`), which is exactly the set a **single-quoted** context needs and nothing more; it says nothing about `$`, backtick or `\`. The trampoline body relies on it for the same reason and no other (§ *Trampoline contract*).

  **Refusal, matching the other two writers.** The macOS writer refuses before writing, naming the path, when `$OCX_HOME` contains a `'` (unrepresentable in a single-quoted shell word, and there is no escape for it inside one) or a newline. `&`, `<` and `>` are XML-escaped rather than refused; any character XML 1.0 forbids outright is refused, as the encoding table above states. Remove-then-prepend makes a second load a no-op rather than an accumulating prefix.
- **The two segments are the only thing this writer owns.** Everything else in PATH is copied through the pipeline unchanged, so a tool that appended to the GUI PATH after the agent was installed keeps its entry across the next login.
- **Plist mode must be 0644** — launchd refuses a plist with "dubious permissions" and its failure mode is a *silent non-load*, so this needs its own test rather than a code review.
- `/etc/paths.d` is deliberately not used: login-shell-only, needs root, no effect on GUI apps.
- **Cannot promise:** retroactive visibility for GUI apps already running when the agent loads — `launchctl setenv` reaches processes started afterwards; and ordering against another tool that also calls `launchctl setenv PATH` later in the same session, which simply wins by running last.

**Removal is a library contract, not yet a command, and it is subtractive on every platform.** Each of the three writers has a counterpart: `SessionPathOutcome::Removed` and `deregister_session_path(ocx_home, directories, dry_run)`, which removes **exactly the two segments its sibling added** and is a no-op when neither is present. It never clears, resets or unsets a whole variable — the same remove-then-rejoin arithmetic the Windows merge rule uses, run without the prepend. A foreign segment that was on PATH before `ocx self setup` ran is still there after deregistration.

**`launchctl unsetenv PATH` is specifically forbidden.** It deletes the entire session-wide value rather than OCX's contribution to it, which would strip every other tool's segment from every GUI application launched afterwards. macOS deregistration is: `launchctl unload` the agent, delete the plist, read the current value with `launchctl getenv PATH`, subtract only the two OCX segments, and `launchctl setenv PATH` the remainder — writing nothing at all if the read comes back empty. A validation item asserts a foreign segment survives.

There is **no new CLI grammar for it now**. Until `ocx self uninstall` exists (*Deferred*), the manual reversal path is these three locations:

| Platform | Remove |
|---|---|
| Windows | the two segments from `HKCU\Environment\Path` — edit the value, do not delete it — then re-broadcast `WM_SETTINGCHANGE` |
| Linux | `~/.config/environment.d/ocx.conf` (the `~/.profile` block is `ocx self setup`'s existing managed fence) |
| macOS | `launchctl unload ~/Library/LaunchAgents/sh.ocx.path.plist`, delete that file, then log out and back in. **Not `launchctl unsetenv PATH`** — that empties the session PATH for every application, not just OCX's part of it |

### Errors and exit codes

| Condition | Kind | Exit |
|---|---|---|
| A claimed name collides with `ocx`, a privilege name, a system tool, or another package | **not an error** — debug line, last walked wins, visible in `ocx inspect`. `PackageErrorKind::ShimNameShadowsOcx` is **deleted** (see § *Name set*) | 0 |
| An entry-point name is not a valid `BinaryName` | `PackageErrorKind::ShimNameInvalid` (exists) | 65 |
| A **lazy shim slot** is invoked under a name its package does not claim | `PackageErrorKind::ShimNameNotClaimed` (exists — `crates/ocx_cli/src/command/launcher/shim.rs:318-325`) | 65 |
| A **trampoline** is invoked under a name the composition does not provide | Not a `ShimName` kind at all: the re-entry is `ocx exec`, which resolves the forwarded name on the **composed** PATH (`process_env.resolve_command`, `crates/ocx_cli/src/command/toolchain_exec.rs:329` → `crates/ocx_lib/src/env.rs:800`). Under D-9 that resolution loses its OS fallback for a bare name (item 22), so the failure is `env::CommandResolutionError` | 65 |
| A trampoline's baked home no longer holds an `ocx.toml` / a lock / a current lock | `ocx exec`'s own contract, inherited unchanged: `ProjectContextError::{NoProject, LockMissing, StaleLock}` | 64 / 78 / 65 |
| A node enumerates no names, during a **deferred** prepare | `PackageErrorKind::ShimNamesNotEnumerable` (exists) | 65 |
| A node enumerates no names, during a **render** | not an error — contributes nothing | 0 |
| `bin` used as a group or tool name | new `ProjectErrorKind`, `ReservedGroupName` class | 78 |
| A group name or `[tools]` key violates the charset | new `ProjectErrorKind`, same class | 78 |
| `toolchain-dir` resolves outside `$HOME`/`%USERPROFILE%` and outside `$OCX_HOME` | `ConfigError` | 78 |
| `toolchain-dir` names a root/system prefix, or is not owner-owned / is group- or world-writable | `ConfigError` | 78 |
| `OCX_HOME` cannot be encoded for a session-PATH format | `ConfigError`, naming path and format | 78 |
| `activate` / `pinned` value unparseable in `ocx.toml` | `ProjectErrorKind` (TOML shape class) | 78 |
| `OCX_TOOLCHAIN_ACTIVATE` / `OCX_TOOLCHAIN_PINNED` unrecognized | warn once, tier treated as absent | 0 |
| Render write failure (read-only checkout, foreign-owned dir, lock timeout) | none — skip and continue, compose digest paths | 0 |
| Session PATH write failure | none — warn, advise re-running `ocx self setup` | 0 |
| A dangling link root is handed to `launcher exec` | `UsageError` from `validate_launcher_pkg_root` (exists). **No longer reachable from a trampoline** — that path is `ocx exec`, which installs on miss — but it stays reachable from an `entrypoints/` launcher and a lazy shim slot, whose semantics D-9 does not touch | 64 |

## Non-Functional Requirements

| NFR | Target | How it is met | Evidence |
|---|---|---|---|
| **Latency — activated shell** | No change | `env` mode never emits `toolchain/bin`; the hook's real bin dirs precede the session-PATH global trampoline dir | Reconcile no-op stays 4.8 ms quiet / 7.6 ms CI ([#359](https://github.com/ocx-sh/ocx/issues/359)) |
| **Latency — `bin` mode per prompt** | One directory read plus N small file hashes | The `bin/` fingerprint is recomputed from disk each prompt and compared against the stamp — **no compose and no metadata read**. N is the exposed-name count | § *Render and heal triggers* |
| **Latency — render** | One resolved metadata read per root, cache-first | Same read `prepare_lazy` and `inspect --closure` already perform | `ocx.lock` carries no name data, so the read is structural |
| **Latency — trampoline exec** | Unmeasured; accepted, escalate on measurement. **Owner trigger (2026-09-05): above 10 ms of ocx-side re-entry overhead, file the composed-env-cache follow-up issue** | Per invocation, D-9 pays: process start, `ocx.toml` + `ocx.lock` load, and a **full compose** — the same work `ocx exec` does, because it *is* `ocx exec`. On top of that POSIX pays a `system()`-shaped cost and Windows the scoop band (+24 ms to +103 ms). Measured by **validation item 37** on the trampoline path, not on `ocx exec` in isolation | Escalates to the deferred env-cache or compiled-proxy item, not to a redesign |
| **Operability — corporate** | One key per concern, fleet-settable — **with one gap** | `toolchain-dir` and `activate` reach a fleet through `[managed]`; but **the session-PATH registration is a per-user act with no fleet trigger**. `[managed]` cannot run `ocx self setup`, so an operator must invoke it in **user context** (an Intune or GPO user-context script — [per-user environment deployment](https://cdm.iamcloud.info/docs/Content/Configuration/EV_DeployingEnvironmentVariablesMI.htm)). Recorded as residual R9. | `[managed]` syncs `config.toml`, not commands |
| **Security** | No new ambient trust | Consent model untouched (a trampoline records consent, never gates — DD4); session PATH global-tier-only; the `.exec` sidecar reuses the five shared read rules but **carries no containment of its own**, because its clause is a project selector rather than a package root — what bounds it is that `ocx` re-resolves the selector through the ordinary project chain and composes from a lock the user pinned to digests. `ocx_install_bin_path` precedes every trampoline dir | mise CVE-2026-35533 class defended by inherited ordering; a tampered `.exec` sidecar is the pre-existing repo-writable-`bin/` class, gated by the render stamp (R1, R3); name shadowing accepted as R4 per D-4 |
| **Cost** | Zero new dependencies | `windows-sys` gains three features: `Win32_System_Registry` + `Win32_UI_WindowsAndMessaging` (session PATH) and `Win32_System_Environment` (the shim's `OCX_GLOBAL`/`OCX_PROJECT` strip) | `Cargo.toml:228-236` carries none of the three |
| **Portability** | No privileged operation anywhere | Directory junctions on Windows (no privilege); `HKCU` not `HKLM`; user LaunchAgent; user-owned files. **This is the row on which Option C fails**: per-file symlinks need privilege on Windows, and junctions cannot substitute because they are directory-only | The predecessor ADR rejected that shape on the same ground |
| **Reversibility** | One config value, one directory, three documented un-writes | `activate = "none"` makes the hook ignore the tree; deleting `toolchain/` is safe and self-healing; `deregister_session_path` un-does the three session writes as a library contract, with the manual locations documented until `ocx self uninstall` lands | § *Session PATH* |

## Migration and Rollout

**Existing users see no behaviour change by default.** `activate` defaults to `env`, `pinned` to `false`.

**Three breaks ship. The changelog entry for each is the commit subject — never `CHANGELOG.md`, which is generated by `git-cliff` at release time.**

| Break | Who observes it | Commit subject |
|---|---|---|
| `bin` reserved as a group and tool name; group names and `[tools]` keys gain a charset | A project using `[group.bin]`, `bin = "…"`, or a group name outside `[A-Za-z0-9][A-Za-z0-9._-]*` — now exit 78 at parse | `feat(project)!: reserve "bin" and validate group and tool names against a strict charset` |
| `ocx self setup` gains a session-PATH side effect | Anyone re-running `self setup`; opt out with `--no-modify-path` or `OCX_NO_MODIFY_PATH` | `feat(setup)!: register the global toolchain bin dir at session level per platform` |
| `ocx env` / `.envrc` / `--ci` / `--format json` emit link paths instead of digest paths (the predecessor ADR's PATH surface change) | Any script diffing emitted env across versions | `feat(env)!: emit stable toolchain link paths instead of digest paths` |
| A package claiming the name `ocx` is no longer refused | Anyone who relied on the refusal; a project pinning its own `ocx` now works, which is the point | `fix(package): stop refusing a package that claims the name "ocx"` |

**Two features ship alongside**, not breaks:

| Feature | Commit subject |
|---|---|
| Windows deferred loading, unblocked by the Windows shim-slot `.shimref` producer in `prepare_lazy` | `feat(lazy): support deferred package loading on Windows` |
| Toolchain activation itself | `feat(toolchain): render a toolchain home with launcher trampolines and activate it per project` |

**Amendments to `adr_project_toolchain_links.md`** land in the same change.

**Documentation surfaces, enumerated:**

| Surface | Change |
|---|---|
| `website/src/docs/reference/command-line.md` | `pull` — render semantics, `-g` scope, `--dry-run` (no heal); `self setup` — `--toolchain-activate` and the session-PATH arm; `env` / `exec` — `--pinned`; `shell state` — the resolved-home field |
| `website/src/docs/reference/configuration.md` | `toolchain-dir` root-level key, its containment rule and its three refusals; `ocx.toml` `activate` and `pinned`; `bin` and the name charset in the reserved-name list |
| `website/src/docs/reference/environment.md` | `OCX_TOOLCHAIN_ACTIVATE`, `OCX_TOOLCHAIN_PINNED`, `OCX_TOOLCHAIN_DIR` — each stating that the variable is the **weakest** tier |
| `website/src/docs/reference/env-composition.md` | The activate × pinned matrix; that a trampoline runs in the **composed toolchain environment** — project `[env]` and sibling packages included — because it re-enters `ocx exec` against its home; the collision and refusal rules |
| `website/src/docs/in-depth/storage.md` | `<home>/toolchain/` layout, `bin/` and `<group>/<entry>/`, the render stamp, outside the GC graph |
| `website/src/docs/user-guide.md` | The three activation modes; the clean-shell and IDE/CI stories, each paired with "after `ocx pull`"; the session-PATH promise and its cannot-promise clauses |
| `crates/ocx_schema` | `task schema` regeneration |
| `.claude/rules/subsystem-file-structure.md` | The new store field, `ToolchainHome` as a value, the GC-exempt posture, the render stamp under `state/` |
| `.claude/rules/subsystem-package-manager.md` | The render pass, the name-set refactor, the third sidecar (`.exec`) and the third wire token in the canary rule |
| `.claude/rules/subsystem-cli.md` | `self setup --toolchain-activate`, `pull` render semantics, `--pinned`, `shell state`'s resolved-home field |

## Testing Strategy

The whole feature is a **cache of a lock**, so the only failure that matters is **staleness**: a tree that disagrees with the lock, the metadata surface or the config it was rendered from. Everything below organizes the enumerated checks in § *Validation* around that one question. Item numbers refer to that list; nothing is restated here.

**The invariant, stated once.** *Every trigger that reads the lock converges the rendered toolchain to `render(lock, metadata interface surface, config)` — additions **and** deletions, links **and** trampolines — and never leaves it partially converged (per-entry atomic publish, stamp written last).*

Two halves of that deserve emphasis because they are the ones implementations drop:

- **Prune is part of heal, not an afterthought.** Four orphan classes, each with its own trigger: an **orphan link** (its entry or group was removed or renamed), an **orphan trampoline** (its name is no longer claimed by anything on the surface), a **repointed link** (the entry's digest changed), and a **rewritten trampoline** — which under D-9 has exactly two causes: the baked selector changing (the project directory itself moved or was renamed) and a body-format change across an ocx upgrade. Neither `pinned` nor a digest bump rewrites a body any more, which is why item 33 asserts `bin/` stays byte-identical across a `pinned` flip. A `toolchain-dir` change is *not* a third cause: it renders a fresh tree at a new home whose bodies are byte-identical, because the selector names the project, not the home.
- **The stamp is written last.** A crash between the first entry and the stamp leaves a tree that is *detectably* incomplete rather than one that looks finished. That ordering is what makes "partially converged" a state the hook can refuse to emit from.

### Staleness matrix

Columns are the triggers. **Composing** triggers hold the resolved lock *and* the metadata surface, so they can compute the full desired set and therefore prune; **non-composing** ones cannot, and the matrix says what they do instead.

The last column changed with D-9 and is the reason the matrix is worth re-reading: a trampoline **composes**, so most mutations reach it with no render at all. What it can never do is add or remove a *file* in `bin/`, which is the whole residual staleness surface.

| Mutation | `ocx pull` (either `--lazy-mode`; `--dry-run` reports only) | `add` / `remove` / `lock` / `update` | `ocx env` / `exec` / `direnv export` (composing) | Hook, `env` mode (composing) | Hook, `bin` mode (**non-composing**) | Trampoline: `ocx exec` re-entry (**composing**) |
|---|---|---|---|---|---|---|
| Entry added | link + trampoline written, stamp rewritten | same | same (heal-before-emit) | same | **no render.** Stamp mismatches ⇒ **emits nothing** | no file appears until a render, but every existing trampoline composes against the new lock |
| Entry removed | link + trampoline **pruned** | same | same | same | stamp mismatches ⇒ emits nothing | prunes nothing; a surviving trampoline whose name the composition no longer provides fails at resolution (65, item 22) |
| Entry digest changed (`ocx update`, or a `git pull` that rewrites `ocx.lock`) | link repointed; body unchanged (no digest is ever baked) | same | same | same | **link healed** (lock-only readlink walk), stamp still gates `bin/` | **follows it with no re-render** — the digest comes from the lock at re-entry |
| Group removed or renamed | whole `<group>/` pruned; trampolines for the default group only | same | same | same | stamp mismatches ⇒ emits nothing | follows the new default group; prunes nothing |
| Tool key renamed | old link + trampoline pruned, new pair written | same | same | same | stamp mismatches ⇒ emits nothing | the new name needs a render; the old one fails at resolution (65) |
| `binaries` / `entrypoints` claim changed (a name appears or disappears) | trampoline set recomputed from the surface; links untouched | same | same | same | stamp mismatches ⇒ emits nothing | a name the composition does not provide fails at command resolution (item 22) |
| `pinned` flipped | links **deleted** when true / re-rendered when false; **no body changes** — `pinned` is read at re-entry | same | same | same | stamp mismatches ⇒ emits nothing | **takes effect immediately**, with no re-render |
| `activate` flipped | no tree change — rendering is independent of `activate` | no tree change | no tree change | emission changes only | emission changes only | unaffected — `activate` is not a composition input (item 11) |
| `toolchain-dir` set or unset | renders into the **newly resolved** home; the abandoned tree is **left in place, never deleted** (see below) | same | same | same | stamp is per-home, so the new home simply has none until a render | unaffected: the baked selector names the **project**, which `toolchain-dir` does not move, so even an abandoned tree's trampolines still compose correctly |
| Branch switch at the same path, different lock | full converge | same | same | same | link heal + stamp gate; mismatch ⇒ emits nothing | **follows the switch with no re-render**; a name the new lock does not provide fails at resolution (65) |
| Project deleted or moved | n/a | n/a | n/a | n/a | n/a | the baked absolute project root stops resolving: exit 64 (`NoProject`) until a re-render. The `projects/` ledger still prunes a keyed tree when it reports that entry dead (predecessor ADR) |
| Global vs project tier | `--global` selects the home; otherwise identical | identical | identical | both tiers | project tree gated per project; the two global session entries are unconditional | the body renders `--global` instead of `--project '<root>'`; otherwise identical |

**The `bin`-mode stale window is designed, not accidental — and it is tested as such.** The prompt path deliberately does not compose, because composing per prompt is what the 4.8 ms budget forbids. So between a lock change and the next composing trigger, a `bin`-mode shell has a rendered tree the stamp no longer matches. The designed outcome is **emit nothing and print one hint naming `ocx pull`** — not emit a stale entry, and not silently repair. Stale trampolines are therefore **not pruned on the prompt path**. The window closes at the next `pull`, `add`, `remove`, `lock`, `update`, `env`, `exec` or `direnv export`.

**The abandoned-tree rule.** Render and prune act **only inside the resolved home**. Changing `toolchain-dir` re-resolves the home; ocx never deletes a tree at a location it no longer resolves to, because a mistaken `[managed]` push would otherwise destroy trees across a fleet. The abandoned `<project>/.ocx/toolchain/` is self-contained, gitignored and safe to delete by hand, and `ocx shell state` prints which home is live. A stale PATH segment pointing into the abandoned tree is exactly the **lost-ledger repair residual** the predecessor ADR already states, and is not re-litigated here.

### Test layering

| Layer | Where | What it proves |
|---|---|---|
| **1. Unit — `render` as a pure function** | `#[cfg(test)]` beside the renderer | `render` is a function of (lock, surface, config) alone: a **golden-tree snapshot per matrix row**; **idempotence**, `render(render(x)) == render(x)` (item 12); **prune exactness** — nothing outside the computed set survives and nothing inside it is missing (item 31); the stamp fingerprint covers names, bodies and link targets and **ignores mtime** (item 32) |
| **2. Acceptance — the staleness harness** | `test/tests/test_toolchain_activation.py`, per `subsystem-tests.md` | One fixture repository with **two branches carrying different locks**. For each matrix row: switch branch, run each trigger, assert the on-disk tree *and* the emitted PATH. **Every row must be shown observably stale before the trigger and converged after** — a green that never saw red is not a check (`quality-core.md`, *Unchecked Green*) |
| **3. Parity oracle** | `test/tests/test_env.py` (item 11) | Following and pinned emit the same PATH modulo path spelling, for **every** composing emitter, under all three `activate` values |
| **4. Shell matrix** | the reconciler's existing per-shell tests | The `bin`-mode stamp gate across bash, zsh, fish, pwsh, nu and elvish: on mismatch every shell emits nothing (items 8, 28, 29, 35) |
| **5. Windows CI leg** | the existing Windows job | Junction repoint, the `.exec` sidecar's write and read (item 15), case-folded dedupe (item 16), and the **Windows deferred-loading** coverage the lifted floor now requires (item 15a) |
| **6. GC** | acceptance (items 23, 25) | `ocx clean` never touches a live tree; `--force` can collect a package a link still names, which the trampoline path re-installs and the dereference consumer does not (item 15) |

**Negative controls — the mutations that must turn each layer red.** Without these the suite is a habit, not a check.

| Mutation | Must red |
|---|---|
| Renderer skips the prune pass | item 31 (orphan link and orphan trampoline both survive), and every matrix row whose delta is a deletion |
| `RenderStamp.link_fingerprint` removed | item 27, the branch switch — `bin/` bytes are identical, so only the link fingerprint can catch it |
| Stamp written *before* the entries instead of last | the crash-mid-render row: a partially rendered tree reports as complete |
| Stamp fingerprint includes mtime | item 32 — a fresh clone that rewrites timestamps invalidates a correct tree |
| Prompt path made to prune | item 35 — the designed stale window disappears, and the 4.8 ms budget goes with it |
| `ShimNameShadowsOcx` refusal restored | item 16 |
| `cfg!(windows)` floor restored in `resolve_for_host` | item 15a |
| The OS fallback restored at `env.rs:825-829`, or a trampoline directory left on the resolution PATH | item 22 — the fork loop returns |
| The `unset` dropped from the body, or the shim's two `SetEnvironmentVariableW` strips removed | item 38 — an exported `OCX_GLOBAL=1` makes every project trampoline exit 64 |
| `--pinned` (or any composition flag) baked into the body | item 33 — flipping `pinned` in `ocx.toml` stops taking effect without a re-render, and item 11's parity breaks with it |

A mutation that fails to red means a second guard is covering the same property, not that the check is weak — keep mutating until one reds.

## Validation

Every check must be demonstrated **red and green** on inputs under test control. § *Testing Strategy* above organizes these by mutation class and test layer; the numbering here is the stable reference.

1. **Trampoline symlinked elsewhere.** Symlink a rendered trampoline from an unrelated directory, invoke through it, assert the same home composes. Red: derive the home from `$0` instead of baking the selector, then invoke through the symlink.
2. **Trampoline body injection.** *(rewritten 2026-09-05, D-9 — the baked value is the project root, not the group/entry pair.)* Render a project whose directory path contains `$(touch /tmp/pwned)` and a backtick: assert the generated body carries that path inside single quotes and that nothing executes on invocation. Assert separately that a project root containing a `'` or a newline is **refused at render**, naming the path. Red: emit the root inside double quotes and observe the substitution run on every invocation. The group-name and `[tools]`-key charset is item 17; it no longer defends the body (§ *Reserved and validated names*).
3. **`REG_EXPAND_SZ` on Windows.** Seed `HKCU\Environment\Path` with a `%SystemRoot%`-bearing entry, run `self setup`, assert the type is `REG_EXPAND_SZ` and the seeded entry still expands. Red: write `REG_SZ`.
4. **Registry idempotency.** Two consecutive `self setup` runs leave a byte-identical `Path` value with each directory present once.
5. **Hostile `OCX_HOME` per format.** Four homes — containing `\n`, `$`, `&`, `%` — each asserted against each of the three writers: refused with the offending path named (newline/`$` for `environment.d`, `%` for the registry), XML-escaped and still loadable for the plist. Red: write the raw value and observe the injected variable line, the mangled expansion, or the silent plist no-load.
6. **macOS merge happens at load, not at setup.** Seed `launchctl getenv PATH`, run `self setup`, then change the session value to include a foreign segment, then load the agent again: assert the resulting PATH carries the two OCX directories once each in front **and the foreign segment added after setup**. Red: bake the composed literal into the plist at setup time and observe the foreign segment gone. A second load does not duplicate either directory.
7. **LaunchAgent permissions.** A plist written with any mode other than 0644 is caught by the test — launchd's failure mode is a silent non-load.
8. **Committed hostile `bin/`.** A fixture repository force-commits `.ocx/toolchain/bin/cmake`; grant consent; assert that on the first prompt in `bin` mode **no** PATH entry is emitted (no render stamp) and the hostile file never reaches PATH; then `ocx pull` and assert it is replaced or pruned and the entry is emitted. Red: emit the entry without the stamp check and observe the hostile binary PATH-front.
9. **`bin` mode emits three entries, in order.** Assert `ocx_install_bin_path`, then the project's `<home>/toolchain/bin`, then `$OCX_HOME/toolchain/bin`; that a bare `ocx` lookup from a trampoline started without `OCX_BINARY_PIN` resolves to ocx's own binary; and that a tool present in both toolchains resolves to the project's.
10. **`env` mode emits no *project* trampoline dir.** Assert the project's `<home>/toolchain/bin` appears in no `env`-mode entry, while its tree is nonetheless rendered on disk. Scoped to the project tier deliberately: the two global session entries are desired in every mode, and item 28 asserts exactly that.
11. **Parity oracle.** `test/tests/test_env.py` asserts `ocx env` ≡ `ocx exec` in both lanes and under each of the three `activate` values.
12. **Render idempotence and following-stability.** Two consecutive `ocx pull` runs produce a byte-identical tree. After `ocx update`, every `bin/<name>` body is byte-identical and the link repointed. **The positive control that proves the byte-identical assertion discriminates cannot be a `pinned` flip any more** *(D-9 — a body bakes no digest, so `pinned` leaves it identical; item 33 asserts that on purpose)*: use the one input that does rewrite a body, the **baked selector** — re-render the same project from a different absolute directory (move or copy the checkout) and assert every body changed. Note what is *not* a control: setting `toolchain-dir` moves the home but not the project, so it produces a fresh tree whose bodies are byte-identical to the old one's.
13. **Prune.** `ocx remove` a tool; its trampoline is gone and no other name changed.
14. **Heal after `git pull`.** A committed `.ocx/toolchain/` pointing outside `$OCX_HOME/packages` is healed before emitting on every composing emit path; a consent-refused project's tree is untouched; **`--dry-run` performs no heal** (asserted by observing the poisoned link still present afterwards).
15. **The `.exec` sidecar, and a collected package.** *(rewritten 2026-09-05, D-9.)* Two arms, both built here. **Grammar**: a `<stem>.exec` holding an absolute project root, and one holding the literal `global`, each dispatch `ocx --project "<root>" exec` / `ocx --global exec`; the five shared read rules reject an over-cap, multi-line, NUL-bearing or non-UTF-8 body exactly as they do for `.shim` (exit 78), and a value that is neither absolute nor `global` is refused. Red: accept a relative value and observe the child resolve a project from the shim's cwd. **Collected package**: `ocx clean --force` a package a `<group>/<entry>` link names, then invoke its trampoline — it **succeeds**, because the re-entry installs on miss; then assert the *dereference* path is the one still stale, and that the next composing emit heals it. Red: give the trampoline a `launcher exec` verb against the link and observe exit 64.
15a. **Windows deferred loading, end to end.** *(added 2026-09-05, owner decision D-2; producer re-anchored 2026-09-05 by D-9.)* On a Windows host with `lazy-mode = "always"`: the floor no longer forces `Never`, every deferred tool gets a `.shimref` in its **shim slot** (the trampoline bakes no identifier and produces none), first invocation materializes the package through `launcher shim`, and the resulting environment is identical to the eager composition. Red: keep the `cfg!(windows)` branch in `resolve_for_host` and observe the mode silently downgrade with only a debug line.
16. **Name collisions never refuse.** *(rewritten 2026-09-05, owner decision D-4.)* A package claiming `ocx`, `Ocx`, `sudo` or `pkexec` renders a trampoline like any other name, emits a debug line, and appears in `ocx inspect` with its shadowed rivals. Assert exit 0 and the file present. Red: keep the `ShimNameShadowsOcx` refusal and observe exit 65. On a case-insensitive filesystem, `Make` and `make` dedupe to one entry with the last-walked winner.
17. **`bin` reservation and charset.** `[group.bin]`, `bin = "…"` in `[tools]` and in `[group.<g>].tools`, and a group named `a b` each exit 78. Red: remove the validator and observe `[tools] bin` parse cleanly.
18. **`toolchain-dir` refusals.** A root outside `$HOME` and outside `$OCX_HOME` exits 78 **even when it is owner-owned and mode 0700** — the containment check, asserted on `/tmp/ocx-tc` created by the test user. `/`, `/usr`, `C:\Windows` each exit 78; a directory under `$HOME` with mode 0777 exits 78; `~/.cache/ocx/toolchain` is accepted. Red: drop the containment check and watch `/tmp/ocx-tc` pass.
19. **`owned_prefixes` scope.** With `toolchain-dir` set, assert the reconciler owns `<toolchain-dir>/<project-key>/toolchain/` and **not** `<toolchain-dir>`; assert a sibling project's segment is never removed; assert no project prefix is owned before consent is granted.
20. **`activate` matrix.** All six cells, asserting what the reconciler emits.
21. **Ladder precedence.** `--pinned` beats `ocx.toml`; `ocx.toml` beats `OCX_TOOLCHAIN_PINNED`; an unrecognized `OCX_TOOLCHAIN_ACTIVATE` warns once and leaves the floor in effect.
22. **No self-referential loop (mise v2026.3.18 class).** *(rewritten 2026-09-05, D-9 — the re-entry is now `ocx exec`, which resolves on a PATH that the trampoline directories are themselves on, so this stops being an inherited property and becomes a contract this work must write.)* Two changes on the `ocx exec` path, both asserted here:
    - **Command resolution excludes both trampoline directories.** `process_env.resolve_command` (`crates/ocx_cli/src/command/toolchain_exec.rs:329` → `crates/ocx_lib/src/env.rs:800`) runs `which_in` over the composed child `PATH`; the **lookup** copy drops `$OCX_HOME/toolchain/bin` and the resolved home's `toolchain/bin`. The **child's** `PATH` is unchanged, so a tool that spawns another tool still resolves it through a trampoline — nesting works, self-reference does not.
    - **The OS fallback becomes an error for a bare name.** `resolve_command` today returns `PathBuf::from(command)` with a `log::warn` when `which_in` finds nothing (`env.rs:825-829`), which hands the name to `execvp` and the **ambient** PATH — the trampoline that just ran. That fallback becomes `env::CommandResolutionError` (65) for a name carrying no path separator. A path-bearing command (`./hello`) keeps today's behaviour.

    Assert: a trampoline invoked under a name the composition does not provide exits **65** and spawns nothing; with the global and a project trampoline directory both on PATH, invoking a name present in both terminates in one hop; and a tool that invokes a *sibling* tool by name still succeeds through the child's PATH. Red: keep the fallback, remove the package binary from the composition, and observe the fork loop. ([mise v2026.3.18](https://newreleases.io/project/github/jdx/mise/release/v2026.3.18) shipped exactly this hang.) Separately, a lazy shim slot's unclaimed name stays `ShimNameNotClaimed` (65, `shim.rs:318-325`) — untouched by D-9.
23. **Registration invariant.** Rendering a project tree creates its `projects/` ledger entry (positive); rendering the global tree creates none (negative); both survive `ocx clean`; no `refs/symlinks/` back-reference appears for any toolchain link.
24. **Read-only checkout.** Render skipped, digest paths composed, exit 0.
25. **GC.** `$OCX_HOME/toolchain/` survives `ocx clean` and `ocx clean --force`.
26. **Repointed link with `bin/` preserved.** *(added 2026-09-05, cross-model gate; trampoline arm struck 2026-09-05 by D-9)* Render a project in `bin` mode, then — leaving every byte under `bin/` untouched — repoint `<group>/<entry>` at a **different, validly installed** package under `$OCX_HOME/packages`. Assert the hook either stays inert or repairs the link before emitting. Red: fingerprint only `bin/`, and observe the stale stamp match and the repointed link reach PATH unhealed. **The "wrong package runs through the trampoline" arm no longer applies** and must not be asserted: a trampoline composes from the lock, so it runs the lock-selected package whatever the link says. What the link still decides is every **dereference** value the hook emits, which is what this item now protects.
27. **Branch switch at the same path.** Same project directory, two branches whose locks select different digests for one tool. Switch branches without running `pull`, open a fresh prompt: assert the stamp mismatches and the link is healed or the entry withheld, never a silent dereference to the other branch's package. Paired positive assertion *(D-9)*: invoking the trampoline directly across the switch runs the **new** branch's package with no `pull` at all, because the composition reads the new lock.
28. **Fresh shells in all three modes.** A first prompt in a shell with no prior OCX ledger, under `env`, `bin` and `none`: the two global session entries survive in every case, and only the `bin` row adds the project's `<home>/toolchain/bin`.
29. **All six mode transitions** (the two global entries as amended by **A-17**). For each ordered pair drawn from `{env, bin, none}`, change the mode and reconcile: assert the two global entries are present before and after, that the project entry appears exactly in the `bin` states, and that a **foreign** PATH segment planted by the test is never removed in any transition. Red: leave the global entries out of the desired set in `env`/`none` and observe `repair_owned_segments` strip the session-PATH registration (`plan.rs:97-135`) — this is the round-1 H9 defect, and this item is its regression test.
30. **Deregistration is subtractive.** On each platform, plant a foreign segment beside the two OCX segments, run `deregister_session_path`, and assert the foreign segment is still there and only the two OCX ones are gone. Red on macOS: `launchctl unsetenv PATH` and observe the whole value disappear.
31. **Prune exactness, all four orphan classes.** *(added 2026-09-05.)* Starting from a converged tree, apply each mutation and assert the tree equals `render(...)` exactly — nothing outside the computed set survives, nothing inside it is missing: remove an entry (orphan link **and** orphan trampoline both gone); rename a group (whole old `<group>/` gone); rename a tool key (old pair gone, new pair present); drop a `binaries` claim so a name disappears (trampoline gone, link untouched). Red: skip the prune pass and observe each orphan survive.
32. **Stamp fingerprint coverage and mtime independence.** The fingerprint changes when an entry name, a launcher body, or a `<group>/<entry>` link target changes; it does **not** change when only mtimes are rewritten. Red for the second half: fold mtime into the fingerprint and watch a `touch -r`-shifted but byte-identical tree invalidate.
33. **`pinned` flip changes the links and nothing in `bin/`.** *(rewritten 2026-09-05, D-9.)* Flip `pinned` false → true: all `<group>/<entry>` links are deleted, `bin/` still renders, and **every trampoline body is byte-identical** — no digest is baked. Flip back: the links reappear. Both directions assert the **link half** of the stamp changed and the `bin/` half did not. Then the behavioural half, which is the point of not baking: with `pinned = true` and **no re-render at all**, invoke a trampoline and assert it composes digest paths; flip back in `ocx.toml`, invoke again, assert link paths — the flag took effect through the ladder at re-entry. Red: bake `--pinned` into the body and observe the second invocation still emit digest paths.
34. **Abandoned tree on a `toolchain-dir` change.** Set `toolchain-dir` on a project that already has `<project>/.ocx/toolchain/`: the new home renders, the old tree is **still present and untouched**, and `ocx shell state` names the new home. Red: prune the old location and observe a tree deleted by a config change alone.
35. **The `bin`-mode stale window.** With a converged tree and a consented project in `bin` mode, mutate the lock without running any composing trigger, then open a fresh prompt: assert **no PATH entry is emitted**, one hint naming `ocx pull` is printed, and the stale trampolines are **still on disk** (the prompt path does not prune). Then run `ocx pull` and assert the entry appears. Red: emit on stamp mismatch and observe the stale entry PATH-front.
36. **Project deleted or moved.** Delete a project directory that had a `toolchain-dir`-keyed tree; assert the keyed tree is pruned once the `projects/` ledger reports the entry dead, and that a sibling project's keyed tree is untouched. Paired *(D-9)*: a trampoline whose baked project root no longer exists exits **64** (`NoProject`) with a message naming the path, and never falls back to a cwd walk.
37. **Re-entry overhead on the trampoline path.** *(added 2026-09-05, D-9.)* Measure the ocx-side cost of a trampoline invocation — from the trampoline's `exec` to the child's first instruction — against a direct `ocx exec -- <tool>` and against invoking the package binary by absolute path, on a fixture with a realistic tool count. The number lands in the NFR row *Latency — trampoline exec*, on both POSIX and Windows. **This is the owner's 10 ms trigger** (§ *Deferred*, composed-env cache): above 10 ms of ocx-side overhead the follow-up issue is filed. Red control for the harness itself: measure a no-op binary invoked directly and confirm the instrument reports near zero, so a green is distinguishable from a measurement that never ran.
38. **The baked selector is the only selector.** *(added 2026-09-05, D-9.)* With a rendered **project** trampoline, export `OCX_GLOBAL=1` in the caller's environment and invoke it: assert the project's own toolchain composes and the exit code is 0. Repeat for a **global** trampoline with `OCX_PROJECT` exported at an unrelated project. Repeat both on Windows, where the strip is the shim's two `SetEnvironmentVariableW(name, NULL)` calls rather than the body's `unset`. Red: drop the `unset` (or the strips) and observe **exit 64** — `check_global_project_exclusivity` (`crates/ocx_cli/src/app/context.rs:1217-1228`) refuses the baked selector beside the ambient one, so every trampoline on that PATH breaks for a caller who exported one variable.

## Implementation Plan

Work packages are file-disjoint. Contract-first: WP-1 and WP-2 define the types every other package compiles against.

| WP | Scope | Depends on | Files (disjoint) |
|---|---|---|---|
| **WP-1** | `ToolchainStore` as a `FileStructure` field; `ToolchainHome` value + `resolve_toolchain_home`; `.gitignore`; GC-exempt declaration; render-stamp accessors on `StateStore` | — | `file_structure/toolchain_store.rs`, `file_structure.rs`, `file_structure/state_store.rs`, `project/toolchain_home.rs` |
| **WP-2** | Generic `Ladder<T>`; `ActivateMode`; `OCX_TOOLCHAIN_ACTIVATE` / `OCX_TOOLCHAIN_PINNED` readers; **`env::CommandResolutionError` and the fallible `resolve_command`** (item 22 — the bare-name OS fallback at `env.rs:825-829` becomes an error), plus the one compile-forced adaptation in `ocx_lib`: `update_check.rs:511` keeps today's behaviour by mapping the error back to the literal `ocx` **at that call site**, which is the point — the fallback stops being ambient and becomes one caller's stated choice | — | `ladder.rs`, `activate.rs`, `env/keys.rs`, `env.rs`, `package_manager/tasks/update_check.rs` |
| **WP-3** | `ocx.toml` `activate`/`pinned`; `bin` reserved as group **and** tool name; the group-name and `[tools]`-key charset validator | WP-2 | `project/config.rs`, `project/error.rs` |
| **WP-4** | `config.toml` `toolchain-dir` + `OCX_TOOLCHAIN_DIR`; all three parse refusals — **containment inside `$HOME`/`%USERPROFILE%` or `$OCX_HOME`** (the load-bearing one), root/system-prefix, ownership/permission; `Config::merge` wiring; schema regen | WP-2 | `config/*.rs`, `crates/ocx_schema` |
| **WP-5** | Name set: `interface_shim_names` refactored to return per-name ownership and moved to `exposed_names`; not-enumerable policy parameter; **the `ocx` refusal relaxed to a debug note and `PackageErrorKind::ShimNameShadowsOcx` deleted**, flipping `interface_shim_names_refuses_the_literal_ocx_name` (`prepare_lazy.rs:666`); **the Windows shim-slot `.shimref` producer** *(re-anchored here by D-9 — the trampoline bakes no pinned identifier and produces none)*, which WP-6's floor removal is conditional on | WP-1 | `package_manager/tasks/prepare_lazy.rs`, `package_manager/error.rs`, new `tasks/toolchain_names.rs` |
| **WP-6** | Trampoline bodies: `unix_trampoline_body` (the `unset` + single-quoted home selector); Windows `.exe` + the **new `.exec` sidecar** — writer, reader clause, `WIRE_SUBCOMMAND_EXEC`, the root-flag-first child-line arm in `build_child_command_line`, and the `OCX_GLOBAL`/`OCX_PROJECT` strip before the spawn; **removal of the `cfg!(windows)` floor in `LazyModeLadder::resolve_for_host`** (`lazy.rs:255-268`), whose precondition is WP-5's producer landing in the same wave; one new paired byte-exact golden | WP-1, WP-5 | `package_manager/launcher/body.rs`, `launcher/generate.rs`, `lazy.rs`, `crates/ocx_shim/src/{core,main}.rs` |
| **WP-7** | Renderer: whole-compose pass, `bin/` reconcile with prune, link writer, render stamp (names + bodies + link targets), `--dry-run` report | WP-1, WP-3, WP-4, WP-5, WP-6 | `package_manager/tasks/render_toolchain.rs` |
| **WP-8** | CLI: `pull` render + `--dry-run`; `add`/`remove`/`lock`/`update` re-render; `options::Pinned`; `shell state` resolved-home field; **the trampoline-directory exclusion from `ocx exec`'s lookup PATH and the three CLI `resolve_command` call sites** WP-2's signature change forces (`toolchain_exec.rs:329`, `command/exec.rs:166`, `launcher/shim.rs:163` — each propagating 65 instead of handing a bare name to `execvp`) | WP-2, WP-3, WP-4, WP-7 | `command/pull.rs`, `command/toolchain_env.rs`, `command/toolchain_exec.rs`, `command/shell_state.rs`, `options/pinned.rs`, `command/exec.rs`, `command/launcher/shim.rs` |
| **WP-9** | Reconciler: import per `activate`; unconditional global session entries; two-entry `bin` mode; stamp gate + lock-only link heal; consent-scoped `owned_prefixes` | WP-2, WP-3, WP-4, WP-7 | `activation.rs`, `command/self_group/activate.rs` |
| **WP-10** | `self setup --toolchain-activate` writing the global `ocx.toml` via `project::mutate` (create-if-absent) | WP-3 | `setup.rs`, `project/mutate.rs`, `command/self_group/setup.rs` |
| **WP-11** | Session PATH: per-format encoding validators; Windows registry + idempotent merge + broadcast; Linux `environment.d`; macOS LaunchAgent with the **load-time merge script**; subtractive `deregister_session_path` | WP-1 | `setup/session_path.rs`, `setup/session_path/{windows,linux,macos}.rs` |
| **WP-12** | Acceptance tests (§ *Validation*), parity oracle extension | WP-8, WP-9, WP-11 | `test/tests/test_toolchain_activation.py`, `test/tests/test_env.py` |
| **WP-13** | Documentation surfaces + predecessor-ADR amendments + rule updates | WP-8 | `website/src/docs/**`, `.claude/rules/**`, `.claude/artifacts/adr_project_toolchain_links.md` |

DAG: `{WP-1, WP-2}` → `{WP-3, WP-4, WP-5, WP-6, WP-11}` → `WP-7` → `{WP-8, WP-9, WP-10}` → `{WP-12, WP-13}`.

**One same-wave edge, and it is a release precondition rather than a compile one** *(D-9)*: WP-6 removes the Windows `lazy-mode` floor, which must not ship without WP-5's Windows shim-slot `.shimref` producer. The two are file-disjoint and both sit in wave 2, so they parallelize — but neither lands alone, and item 15a is the check that says so.

**Contract stubs each prerequisite exports** — *(added 2026-09-05, cross-model gate; WP-7's dependency on WP-3 and WP-4 was missing, and WP-8/WP-9 inherited the hole)*. A wave compiles only against names an earlier wave has already stubbed, so each of these is a signature landing in wave 1 or 2 with `unimplemented!()` behind it:

| Exported by | Stub the later waves compile against |
|---|---|
| WP-1 | `ToolchainStore`, `ToolchainHome`, `resolve_toolchain_home(&Path, &Config) -> Result<ToolchainHome>`, `StateStore::{render_stamp, set_render_stamp}`, `RenderStamp` |
| WP-2 | `Ladder<T>`, `ActivateMode`, `Pinned`, the two env readers, `env::CommandResolutionError` and the fallible `resolve_command` signature |
| WP-3 | `ToolchainConfig::{activate, pinned}` as *fields on the parsed `ocx.toml` type*, `ProjectErrorKind::ReservedGroupName`, `validate_entry_name` |
| WP-4 | `Config::toolchain_dir() -> Option<&Path>` and the `ConfigError` variant its refusals return |
| WP-5 | `exposed_names(&[ClosureNode], NotEnumerablePolicy) -> Result<BTreeMap<BinaryName, NameOwner>, _>`, `NameOwner`; the deletion of `PackageErrorKind::ShimNameShadowsOcx` |
| WP-6 | `unix_trampoline_body(&TrampolineTarget) -> String`, the `.exec` sidecar writer and `WIRE_SUBCOMMAND_EXEC`, `LazyModeLadder::resolve_for_host` without the Windows floor |
| WP-7 | `render(home, desired, stamp) -> Result<Vec<(RenderedItem, RenderOutcome)>>`, and the `heal_links(home, lock) -> Result<usize>` that WP-9's hook path calls |

WP-7 needs WP-3 for the parsed `activate`/`pinned` fields it renders from and WP-4 for the resolved home's root; WP-8 and WP-9 consume all three. Without those edges, a renderer worktree starting in wave 2 would compile against config types that do not exist yet.

## Deferred (named, out of scope)

- **cwd-aware global trampolines** (Option A). Blocked on deciding how consent is evaluated inside a per-exec path.
- **Composed-env cache keyed by (lock digest, config hash)** for make-heavy hookless use. A performance optimization with an owner-set trigger (2026-09-05): file a follow-up issue **only if** the measured trampoline re-entry overhead exceeds **10 ms**. D-9 makes this the most likely of the deferred items to be reached, because every invocation now composes; **validation item 37** is the measurement and the number lands in the NFR row *Latency — trampoline exec* in WP-12.
- **Shim-slot ↔ trampoline unification.** `ShimStore`'s `bin/` and `toolchain/bin` generate near-identical launchers from one name set into two trees. It **cannot land in WP-6**: the two trees have different lifetimes and different roots — a shim slot is a **GC root held by a lock pin** (`CasTier::Shim`, retained by any registered project's lock), while `toolchain/bin` is derived state outside the GC graph entirely. Unifying the *writers* without unifying those two lifetimes would put a GC-rooted artifact and a disposable one behind one publish path. Kept deferred.
- **`pull --lazy-mode` cleanup.**
- **Per-group exposure (`expose = [groups]`).** Note what D-9 already settles about it: adding the key changes which names render and what `ocx exec` composes, and touches no sidecar byte and no trampoline body (D2, *Extensibility*).
- **A compiled POSIX proxy** in place of the `sh` trampoline, if fan-out latency justifies it.
- **`ocx self uninstall`**, which would give `deregister_session_path` a CLI surface. Tracked as [#413](https://github.com/ocx-sh/ocx/issues/413).
- **A shadow-name denylist or warning tier.** YAGNI. Tracked as [#414](https://github.com/ocx-sh/ocx/issues/414). The trigger to revisit is a real-world analogue of npm bin-entry harvesting ([safedep](https://safedep.io/google-dep-confusion-bin-harvesting/)), where a transitive dependency's declared bin entry silently shadows a system tool.
- **A use-time path-component walk for `toolchain-dir`** — reject symlinks and NTFS reparse points on every component, refuse any ancestor writable by a principal other than the user, and on Windows evaluate the effective DACL rather than comparing the owner SID. Containment inside the user's home (§ *`config.toml` placement key*) buys most of the property for a fraction of the portability risk, so this waits for a concrete demand.

## Residual-Risk Register

| # | Risk | CWE | Status |
|---|---|---|---|
| R1 | A repo-writable directory (`<project>/.ocx/toolchain/bin`) that can hold attacker-authored executables until the first `ocx pull` renders and prunes it — and that an IDE, `.envrc` or `$GITHUB_PATH` recipe may put on PATH outside ocx's consent model | CWE-426 / CWE-427 | **Mitigated for `bin` mode, accepted elsewhere.** The render stamp makes an unrendered `bin/` unemittable by the hook. Every D8 recipe is documented as "after `ocx pull`". ocx has no visibility into IDE-managed PATH composition, so the IDE path stays a stated residual |
| R2 | Live-writer TOCTOU on a link tree in a hostile repository | CWE-59 / CWE-61 / CWE-367 | **Accepted, pre-existing** (predecessor ADR). Mitigation for a hostile live repository is the pinned lane |
| R3 | Sidecar tampering | CWE-59 | **Mitigated, stronger than the prior art.** 32 KiB cap, byte-exact grammar, digest-pinned identifiers, component-wise post-canonicalization containment, reader re-validates independently. **One stated narrowing for the new `.exec` sidecar** *(D-9)*: its clause is an absolute project root or the literal `global`, so there is no package root to contain — a tampered value redirects the re-entry at another project's `ocx.toml`, which is the repo-writable-`bin/` class R1 already covers and the render stamp already gates for `bin` mode |
| R4 | **Name squatting: a root's or a transitive dependency's `binaries` claim shadows a system tool, `ocx` itself, or a privilege name on a PATH the user opted into** | CWE-426 | **Accepted, owner decision 2026-09-05** (§ Decided, D-4). No denylist, no refusal, no warning — a project may legitimately pin its own `ocx` and shadow the name for itself, so a refusal would break a supported case. What bounds it instead: the names come from a lock the user pinned to digests, the hook path is consent-gated, and putting a trampoline directory on PATH is the user's own act. Every collision is debug plus `ocx inspect`, last walked wins. Revisit trigger: a real analogue of npm bin-entry harvesting ([safedep](https://safedep.io/google-dep-confusion-bin-harvesting/)) — *Deferred* carries the issue |
| R5 | Session-PATH files written with wrong permissions or unescaped content | CWE-732 / CWE-77 | **Mitigated.** Owner-only-write hygiene; per-format encoding refusals and escaping; the LaunchAgent 0644 requirement has its own test |
| R6 | Windows System PATH always precedes User PATH | — | **Cannot promise.** Stated in user docs |
| R7 | A digest root a running process already resolved through is collected by `ocx clean` | — | **Pre-existing GC-vs-running-process exposure**, unchanged. *(Reworded 2026-09-05: under D-9 no trampoline bakes a digest root, so the exposure is the ordinary composed-path one, reached through a trampoline like through any other emitter.)* |
| R8 | **Hostile concurrent writer in a project home on Windows.** Junction repoint is remove-then-rename with a bounded non-atomic window, and its convergence argument assumes cooperating ocx writers (`symlink.rs:283-300`) | CWE-367 / CWE-59 | **Accepted, newly stated.** A writer inside the repository can win that window. Mitigation is the pinned lane, as for R2 |
| R9 | **`toolchain-dir` under an attacker-writable or system directory**, or under a directory with a writable **ancestor** that can be renamed or substituted between parse and use | CWE-379 / CWE-732 / CWE-367 | **Mitigated at parse by containment** *(strengthened 2026-09-05)*. The root must resolve inside `$HOME`/`%USERPROFILE%` or `$OCX_HOME`; root and system prefixes stay refused; the root must be owner-owned and not group- or world-writable. **Residual:** an ancestor the user has themselves made writable inside their own home. The stronger form — a use-time component walk rejecting symlinks and reparse points, with Windows effective-ACL evaluation — is *Deferred* |
| R10 | **No fleet trigger for session-PATH registration.** `[managed]` can push `toolchain-dir` and `activate` but cannot run `ocx self setup`; an operator must invoke it in user context | — | **Accepted, stated.** Documented as an Intune/GPO user-context script step |

## Open Questions

**None.** Q4 was answered on 2026-09-05 and is recorded as D-9 below; D-1 to D-8 were closed the same day.

## Decided 2026-09-05

Every question this record raised, and every item it had left to the owner, was answered on 2026-09-05. Recorded here so the reasoning survives the decision.

**D-1 — the name set is metadata-declared, and dependencies are in.** *(Closes former Q1.)* The owner's words: *"we do not add what is on PATH — that would require detecting executables on PATH at install time; we use the metadata description of packages including their dependencies, which are all entrypoints and binaries (the metadata claims) on the interface surface. It is very important that dependencies are included (if on the dependent's interface surface)."* The decision brief's "dependency binaries excluded" gloss is struck. The rendered `bin/` uses exactly the shipped surface algebra — `inspect::admitted_on_surface` then `composer::carrier_crosses` — so `ocx env`, `inspect --closure`, `prepare_lazy` and `bin/` cannot disagree on what a name resolves to. § *Name set* is the contract.

**D-2 — the Windows lazy-mode floor is lifted inside this work.** *(Closes former Q2. Producer re-anchored 2026-09-05 by D-9.)* `LazyModeLadder::resolve_for_host` forces `Never` on Windows only because nothing writes a `.shimref` (`crates/ocx_lib/src/lazy.rs:255-268`, whose comment names the removal condition exactly). **The decision stands; its producer moved.** Under D-9 a trampoline bakes no pinned identifier and therefore emits no `.shimref` — so the first Windows `.shimref` writer is the **shim-slot arm of `prepare_lazy`**, which WP-5 now carries, and the floor removal in WP-6 is conditional on it landing in the same wave. Windows deferred loading still ships here, with its own acceptance coverage (validation item 15a) and its own commit subject. The record's earlier "trampolines are the first `.shimref` producer" claim is **struck**.

**D-3 — `activate` stays an `ocx.toml` key.** *(Closes former Q3.)* The toolchain file declares the toolchain's *shape*; `config.toml` declares whether the hook loads at all. A project that pins `activate = "env"` outranking a user who prefers `bin` is the intended reading, not a defect. The clean-shell case is still served: for the global tier through the user's own global `ocx.toml`, and for every project that leaves the key unset through the `OCX_TOOLCHAIN_ACTIVATE` floor.

**D-4 — no denylist, no refusal, no warning on name collisions.** The owner: *"not required; a project may pin its own ocx and shadow `ocx` for itself, so everything must work; at most a warning, never refuse; YAGNI."* And since a warning on a legitimate steady state is itself forbidden, the tier is debug plus `ocx inspect`. `PackageErrorKind::ShimNameReserved` is never introduced, and the **shipped** `ShimNameShadowsOcx` refusal is relaxed in the same work package — shim slots and trampolines follow one rule. Accepted as residual R4, with the npm bin-harvesting precedent as the revisit trigger.

**D-5 — the `handshake_toolchain_cli.md` §4 reading is confirmed.** *(Strengthened by D-9.)* A trampoline is not a stale per-tool env render: it carries no composed environment in its bytes, it **re-enters `ocx exec` against its own home** on every invocation — so the environment is composed from `ocx.toml` and the lock at call time — and it is healed or re-rendered on every path that could put it on PATH. D-9 makes the reading stronger rather than weaker: a trampoline now reaches the *same* composition the handshake's `eval "$(ocx --global env --shell=sh)"` reaches, by a different door. The Metadata section keeps the reconciliation as the record of that decision.

**D-6 — naming rule: bare inside `ocx.toml`, explicit outside it.** Keys stay `activate` and `pinned` because the file *is* the toolchain. Outside it the noun is spelled: `OCX_TOOLCHAIN_ACTIVATE`, `OCX_TOOLCHAIN_PINNED`, `ocx self setup --toolchain-activate`. The per-call `--pinned` on `ocx env` / `ocx exec` stays bare — both are toolchain-tier commands. `OCX_LAZY_MODE` is not an exception: lazy mode spans the package layer too, so the bare noun is correct and no rename is planned (owner, 2026-09-05; struck the earlier *Deferred* entry).

**D-7 — the session-PATH work package ships with the rest.** It was flagged as gateable because it is the only arm writing outside `$OCX_HOME` and the only one with three per-platform failure modes. The owner chose to ship it together. Every per-platform validation item stays.

**D-8 — `ocx self uninstall` stays deferred, tracked as [#413](https://github.com/ocx-sh/ocx/issues/413).** `deregister_session_path` remains a library contract with no CLI surface, and the manual removal locations stay documented.

**D-9 — a trampoline runs in the configured toolchain environment.** *(Closes former Q4.)* The owner's words: *"toolchain env is correct."* D2 is rewritten accordingly: a trampoline re-enters `ocx exec` against its own home — baked selector, `unset OCX_GLOBAL OCX_PROJECT` first — instead of `ocx launcher exec` against a `<group>/<entry>` link, so it runs in the composed toolchain environment rather than one package's closure.

Two follow-up questions the owner asked, answered here because the answers are the contract:

- ***Would it run `ocx env --activate env [--pinned]`? Should those arguments be added?*** **No.** Alignment is by construction, not by argument: the trampoline calls the same command, which loads the same `ocx.toml` through the same ladders. Every composition input — `pinned`, `lazy-mode`, group selection, project `[env]` — is read at re-entry, so a config edit takes effect with no re-render, and there is no baked value that can drift. **Validation item 11 is the oracle** (`ocx env` ≡ `ocx exec`, both lanes, all three `activate` values); `activate` is not a composition input at all.
- ***Is this extensible enough for later configuration?*** **Yes, and the seam is `ocx.toml`, not the sidecar.** A future `expose = [groups]`, or a per-hook / per-bin group configuration, changes which names render and what `ocx exec` composes, while every sidecar byte and every trampoline body stays as written. Only a per-**group** bin layout (`<home>/toolchain/<group>/bin/`) would need a new selector, and that is a render-layout decision taken then.

**What it costs, stated plainly:** one full composition per invocation (the reason the env-cache trigger is measured — item 37); one new Windows sidecar, `.exec`, because `.shim`'s extension *is* its `launcher exec` verb; a real loop surface where there was none, closed by item 22; and D-2's `.shimref` producer re-anchored to the Windows shim slots. Every other decision is unaffected.

## Deferred to Owner

Not open questions — decisions already taken that the owner may reverse at handoff.

| Item | Decision taken | Note |
|---|---|---|
| — | Nothing outstanding | Every item previously listed here was decided on 2026-09-05; see § *Decided 2026-09-05*. The `--activate` naming overlap with `ocx self activate` is gone as a side effect of D-6: the flag is now `--toolchain-activate` |
| Scope grown by D-9 | **Accepted 2026-09-05 (autonomous mandate).** The `.exec` sidecar and the shim's env strip ship in WP-6; `resolve_command` becomes fallible for a bare name across all callers (WP-2, WP-8); the Windows `.shimref` producer moves to WP-5's shim-slot arm with WP-6's floor removal gated on it (same wave, item 15a) | A consequence priced and taken, not a question. The sidecar is the first new grammar in the `ocx_shim` wire surface since it froze, and the resolution change touches three call sites beyond the trampoline path (`command/exec.rs`, `launcher/shim.rs`, `update_check.rs`) |

## Amendment — 2026-09-06 (implementation, WP-13b)

**Append-only.** D1–D9 and § *Decided 2026-09-05* are left exactly as they were written; nothing above this line is rewritten. Where the implementation moved a decision, the correction is stated here and the superseded sentence is quoted, so the record shows both what was decided and what shipped. Authority for the corrections is the merged code on the feature branch, cited by symbol; authority for the divergences is `.claude/state/plans/plan_toolchain_activation.md` § *Divergences from the ADR* — untracked by design (`.claude/state/` is gitignored), so it is named rather than linked.

### A. Corrections to this record

| # | What this record says | What ships | Source |
|---|---|---|---|
| **A-1** | **R9** records `toolchain-dir`'s ownership control as *"Mitigated at parse by containment"*, with no platform qualifier: *"the root must be owner-owned and not group- or world-writable."* | **Unix only.** `refuse_unsound_ownership` has a real `#[cfg(unix)]` arm and a `#[cfg(not(unix))]` arm that is a documented no-op returning `Ok(())` — reading a directory's owner SID needs `GetNamedSecurityInfoW`, whose `windows-sys` feature the shipping work package did not own. `ToolchainRootError::NotOwnerOwned`'s doc states the gap by name rather than hiding it, and must not be deleted when the arm lands. **R9's mitigation therefore reads: containment on every platform, ownership on Unix.** On Windows the whole of R9 rests on containment — which matters, because the corporate persona this key exists for lives on Windows | R-W31, R-W30; `crates/ocx_lib/src/config.rs` `refuse_unsound_ownership`, `ToolchainRootError::NotOwnerOwned` |
| **A-2** | The PATH-ordering rule justifies putting `ocx_install_bin_path` first as *"what stops a trampoline's `${OCX_BINARY_PIN:-ocx}` fallback resolving `ocx` out of a repository-controlled directory (CWE-426)"* | **That premise is void, and the ordering is re-justified.** D-V19 replaced the bare-name fallback with an absolute install path baked at render time, so there is no bare-name lookup on that arm to defend. The ordering stands on two other grounds: a user typing `ocx` at a prompt must reach the installed binary and not a repository's, and the bare word `ocx` survives as the render-time fallback of last resort when the install path does not exist — narrower than before, not gone. The CWE-426 argument is retained for **that** residual arm only | R-W28, D-V19; C-060 |
| **A-3** | Nothing. The record discusses `PATH`-segment semantics nowhere | **An empty `PATH` segment no longer resolves a command out of the working directory.** `resolve_command` drops empty segments from its **lookup copy**; the child's `PATH` is passed through untouched. POSIX reads an empty field as `.`, so a trailing or doubled separator anywhere in an inherited `PATH` was a CWE-426 primitive on every bare-name resolution. The change is **not** trampoline-scoped: it is reachable from `ocx package exec` and `ocx launcher exec` through `Env::inherited()`. It ships under its own commit subject and is recorded here because it is a decision, not a refactor | R-W8, D-V15 |
| **A-4** | § *`config.toml` placement key* shows `# toolchain-dir = "%LOCALAPPDATA%\\ocx\\toolchain"  # Windows`, commented out | **Two rules, both absolute.** A **leading `~` only** expands, through the one shipped `config/shell.rs` `expand_against` seam — never a second expander. **No `%VAR%` expansion happens on any platform.** A literal `%LOCALAPPDATA%` value is not a variable: it is a relative path, refused at parse with exit 78. The commented line is illustrative of *placement*, never of *syntax*, and must not reach user documentation as a working form | R-W26, D-V16 |
| **A-5** | D2 and § *Trampoline contract* quote a body of `exec "${OCX_BINARY_PIN:-ocx}" --project '<abs project root>' exec -- "$(basename "$0")" "$@"` under the header `# Generated by ocx at install time. Do not edit.` | **Three changes, all shipped.** (a) The invoked name is `"${0##*/}"`, a shell builtin — a forked `basename` would have resolved through the ambient `PATH`, which is the class this feature exists to close, and the same correction applies to the two pre-existing launcher bodies (D-V3). (b) Re-entry goes through a **baked absolute install path** assigned on its own single-quoted line, `__ocx_binary='<path>'`, then `"${OCX_BINARY_PIN:-$__ocx_binary}"`; the bare word `ocx` survives only as a render-time fallback when that path does not exist (D-V19). (c) **Line 2 is exactly `env::TRAMPOLINE_MARKER`** (`# ocx-toolchain-trampoline`), interpolated from `env.rs` rather than re-spelled, and the loop-guard predicate anchors it to the whole of that line (D-V12, D-V23). The shipped body is quoted in [`system_design_toolchain_activation.md`](./system_design_toolchain_activation.md) § *Launcher bodies* | D-V3, D-V12, D-V19, D-V23; `package_manager/launcher/body.rs::unix_trampoline_body` |
| **A-6** | The macOS removal recipe names the launchd **domain**, `gui/$(id -u)` | **The target is the service:** `launchctl bootout gui/<uid>/sh.ocx.path`, then delete the plist. Booting out the domain tears down the user's whole GUI session. `launchctl unsetenv PATH` stays forbidden, unchanged | D-V26 |
| **A-7** | D-V4 justifies refreshing the Windows shim blob through the documented local flow *because CI re-verifies it with a byte-equality rebuild* | **CI does no such thing, in two ways.** Byte-equality was abandoned — cargo-zigbuild's PE link is nondeterministic — and per [`adr_shim_hermetic_zigbuild.md`](./adr_shim_hermetic_zigbuild.md) Addendum 2 the gate is **provenance and inputs**: a PE-magic check, a size budget, a SHA-256 corruption canary, and SLSA attestation. And `build-windows-shims.yml`'s `acceptance-windows` job builds a **native msvc debug** shim under `OCX_SHIM_BINARY`, so **no job on the pull request ever executes the committed cross-built blob** — functional validation of those bytes lands with the Windows dispatch acceptance work, not on the PR. Neither fact changes D-V4's decision; both change what it may claim CI does | R-W34; `.github/workflows/build-windows-shims.yml` |
| **A-8** | C-038 specifies the Windows registry read as `RegGetValueW` with `RRF_RT_REG_EXPAND_SZ \| RRF_NOEXPAND` | **The shipped flags are `RRF_RT_REG_EXPAND_SZ \| RRF_RT_REG_SZ \| RRF_NOEXPAND`, and the contract's wording was what was wrong.** With the two-flag pair the call returns `ERROR_UNSUPPORTED_TYPE` against the `REG_SZ` value rustup leaves on real machines — which would have made C-038's own validation row, requiring the read to succeed there, unreachable. The **write** stays unconditional `REG_EXPAND_SZ` for registration; **deregistration writes back under the type it read** (D-V30), which C-038 does not cover because it describes registration | R-W38, D-V30; `crates/ocx_lib/src/setup/session_path/windows.rs` |
| **A-9** | The latency budget's supporting field data — *"AV/EDR-managed hosts at 128 ms, up to 578 ms cold"* — carried no citation | **Unverifiable; do not cite it as a budget.** What is published points the other way: mise's own shims documentation says users are *"unlikely to notice a performance difference between shims and `mise activate`"*, and [mise discussion #6279](https://github.com/jdx/mise/discussions/6279) measures `handle_shim` at 609–734 µs against ~80 ms of shell startup. The enforced ceiling is the one in the repository — `RECONCILE_BUDGET_MS = 10.0` in `test/bench/shell_latency.py`, the owner's trigger — and the corporate-host figure is an **unmeasured hypothesis**, not a gate | R-W16, D-V5 |
| **A-10** | Nothing. The record does not state which gate compiles the Windows arms | **Local and CI coverage differ, and the difference is worth writing down.** `task check:windows-cfg` is `cargo check -p ocx_shim` for the two MSVC targets and nothing else — deliberately — so **no local gate type-checks `ocx_lib`'s `cfg(windows)` arms**: the renderer's Windows publish path, the session-PATH writers, `Env::pathext`. On CI they are covered, by the **deep** tier only: `verify-deep.yml`'s `build` matrix runs `cargo nextest run --workspace --target=x86_64-pc-windows-msvc --profile ci --locked` natively on `windows-latest`, and the same command against `aarch64-apple-darwin` on `macos-latest`, so a `#[cfg(windows)]` unit test there is **compiled and executed** and is not an unchecked green. **Corrected frequency.** This row first pointed at a Windows job of `verify-basic.yml`, running *"for every pull request to `main`"*; ruling D5 deleted that job, and basic now has no Windows or macOS leg at all. Deep's matrix carries the draft guard and `on.pull_request.branches` is `[main]`, so the arms are compiled on **non-draft** pull requests into `main`, the merge queue, and pushes to `main` — never a draft, never a pull request into `announce/**`. The widening spike **stays dropped**: what falsified it was that *some* CI gate compiles and runs these arms, which still holds, and the two residual gaps are accepted rulings D5 and D10 recorded in `subsystem-ci.md`, not an open hole | R-W45, D-V34; `taskfiles/rust.taskfile.yml`, `.github/workflows/verify-deep.yml`, `.claude/rules/subsystem-ci.md` |
| **A-11** | R1 and R8 bound the hostile-repository exposure to a repo-writable `bin/` and to a junction-repoint race | **One further class was found and closed during implementation, and belongs beside them.** `owned_home` gave a **repo-committed symlink deletion authority over the whole filesystem**: the home is built lexically, the owned prefix was then canonicalised and matched with `starts_with`, so a clone committing `.ocx/toolchain -> /` put `/` in the owned set and the reconciler stripped **every ambient `PATH` segment on every prompt**, in every `activate` mode, with consent granted being the premise the scenario already assumes. Fixed in the shipping package; recorded here because the register is where the class belongs, not because it is open | D-V38 |
| **A-12** | **D-3** promises that *"the clean-shell case is still served: for the global tier through the user's own global `ocx.toml`"*, and the shipping code did not keep it — `activate_mode` had one caller, over a consenting **project's** own file, so a global `activate = "bin"` composed a full env envelope anyway | **The global tier reads `activate`, and the gap is closed.** The per-prompt hook resolves the ladder over `$OCX_HOME/ocx.toml` through the same `activate_mode` and calls `resolve_global_pinned_env` only in `env` mode; in `bin` and `none` it contributes nothing. The gate sits at the hook, **not** inside the resolver, because that resolver's other caller — `ocx --global env` / `ocx --global exec` — is an **explicit user request**: `activate` governs how a toolchain reaches a shell automatically, never what a typed command prints. A missing, unreadable or unparseable global file leaves the **file tier absent** and falls through to `OCX_TOOLCHAIN_ACTIVATE` and then `ACTIVATE_FLOOR`, so a corrupt global config still composes and no prompt ever fails over it. **Consequence worth stating: at the global tier `bin` and `none` are the same `PATH`.** C-059 makes `ocx_install_bin_path` and `$OCX_HOME/toolchain/bin` desired unconditionally in every mode — dropping them would have `repair_owned_segments` delete the registration `ocx self setup` wrote — so under either value the global toolchain stays reachable through its trampolines and nothing else is composed. The two modes part company only at the project tier | `ocx_cli::command::self_group::activate::global_prompt_entries`, `global_activate_mode`; `ocx_lib::activation::activate_mode` |
| **A-13** | WP-7's contracts row names `heal_links(home, lock) -> Result<usize>`, a plain repair count | **The count could not say "I refused".** `Ok(0)` meant both "nothing needed repair" and "a whole-tree symlink gate refused and nothing under `home` was read or written", so no caller could tell them apart and the guard protected only the write path. The return type is now `HealOutcome` — `Healed(usize)` or `Refused(reason)` — carrying `#[must_use = "a refused tree was never entered — reading through it composes an attacker's links"]`; with the workspace's `warnings = "deny"` that makes `heal_links(..).await?;` as a bare statement, the shape both callers used, a **build failure**. Per-entry degradations (lock timeout, read-only tree, failed `readlink`) stay *inside* `Healed` — they are C-067 states the composing side already degrades one entry at a time, not a verdict on the tree. The exposed caller was **not** the composer, whose read-path `refuse_symlinked_home` re-guard already covered it (proved by a mutation that stayed green with the composer's `Refused` arm deleted), but `activation::bin_mode_entry`, which healed, ignored the count and returned `Some(<home>/bin)` for a tree relocated behind a symlinked `<project>/.ocx` by `rename` — inode and mtime preserved, so the stamp still matched, and `bin_stamp_matches` guards only `bin/` itself being a link, never a component above it. `owned_project_home` refuses the same tree one level up in the live session flow, so this was a second-guard gap rather than an open hole; now pinned by `a_refused_heal_withholds_the_entry`. |
| **A-14** | Nothing. § *Deferred*'s composed-env-cache bullet and the NFR row *Latency — trampoline exec* both still carry their pre-#423 text — correctly, since this record is append-only — but no row states what the closure they anticipate actually rested on | **The 10.046 ms → 8.069 ms medians that closed [#423](https://github.com/ocx-sh/ocx/issues/423) without building the composed-env cache ([#424](https://github.com/ocx-sh/ocx/issues/424)) are real, and the reasoning for pinning the *budget* rather than the *mechanism* stands independent of any single number.** An unbuilt cache carries no invalidation bug, where a real one would need to key on the lock, the config (`activate`, `toolchain-dir`), the render stamp, the selected groups, the tier and the platform — which is why `REENTRY_OWNER_TRIGGER_MS` (`test/bench/shell_latency.py`) pins the budget as an assertion, not a promise about how it stays met. **What the closure did not say: both medians were taken on the offline shape only.** `measure_reentry` forces `OCX_OFFLINE` on every series (`shell_latency.py:347-356`); the shipped trampoline body emits no such flag (`launcher/body.rs:285-291`). A review measurement dated 2026-09-06 found the no-flag shape at a 46.7 ms median against the offline shape's 13.4 ms on the same harness with the flag removed — the shipped shape was unmeasured when #423 closed, and the harness itself is being corrected separately, so it is that corrected number, not the 46.7 ms figure, that should be trusted going forward. Neither `:779` nor `:582` distinguishes the two shapes; this row is that distinction, stated once, for both | perf review pass, 2026-09-06; `test/bench/shell_latency.py:347-356`, `:672-706`; `launcher/body.rs:285-291`; [#423](https://github.com/ocx-sh/ocx/issues/423), [#424](https://github.com/ocx-sh/ocx/issues/424) |

| **A-15** | **A-12** records the global tier's `activate` gap as closed, naming the per-prompt hook as where the gate sits | **A-12 gated one of the two emitters.** Two moments put a global environment into a shell — the per-prompt reconciler, which A-12 fixed, and the **login stream** `ocx self activate` emits at shell start, which `$OCX_HOME/env.sh` evaluates. That stream pushed `format_global_env_eval` unconditionally, so a global `activate = "bin"` still composed a full env envelope on every shell start — the very symptom A-12 records as closed, arriving through the other door. An interactive shell repaired itself at its first prompt; a script, an `ssh host cmd`, a git hook and the `sh` arm (which registers no hook at all) never did, which is the process class `bin` mode exists for. **The gate now sits at both emitters, on A-12's own reasoning and by its own resolver** (`global_activate_mode`, one small TOML read on the startup path, infallible by construction so no login can fail over a corrupt file); `ocx --global env` / `ocx --global exec` are untouched and keep composing under any mode. **One thing changed beyond the gate**: the login stream now also prepends `$OCX_HOME/toolchain/bin` itself, ahead of `ocx_install_bin_path` so the installed `ocx` still lands in front. C-059 makes that directory desired in every mode at the prompt, but a login shell had been relying entirely on the OS session-level registration `ocx self setup` writes — absent or ignored in a container, on a host without systemd user env, under `--no-modify-path`, and in any shell that never renders a prompt to be repaired at | `ocx_cli::command::self_group::activate::{run_startup, activation_lines}`; tests `a12_the_login_stream_composes_the_global_env_in_env_mode_only`, `c059_the_login_stream_prepends_the_global_toolchain_bin_in_every_mode`, `c060_the_login_stream_puts_the_install_bin_in_front_of_the_toolchain_bin`, `test/tests/test_self_activate.py` TEST-A12 |

| **A-16** | **A-2** re-justifies putting `ocx_install_bin_path` **first** on `PATH`: *"a user typing `ocx` at a prompt must reach the installed binary and not a repository's"*. **D-5**, **D-6**, **C-060** and **RUL-87** all state that order | **The order is reversed, by owner decision (2026-09-07).** Front to back the three session directories are now the project's `<home>/toolchain/bin`, then `$OCX_HOME/toolchain/bin`, then `ocx_install_bin_path` — *project pin ▸ global pin ▸ the installed binary*. The three ordering rules in force were **cyclic**: install-ahead-of-project (A-2), project-ahead-of-global (RUL-87) and the owner's requirement that a global toolchain pinning `ocx` be reachable at all. Any two hold; all three cannot. A-2's ground was dropped because it contradicts **D-4**, which removed the `ShimNameShadowsOcx` refusal precisely so a toolchain may pin its own `ocx` — an ordering that keeps the installed binary in front leaves such a pin rendered and permanently unreachable, so D-4 granted a capability the ordering then denied. A-2's *second* ground survives untouched: the bare-word `ocx` a trampoline bakes when `trampoline_ocx_binary`'s ladder declines is now defended where the resolution happens rather than by ordering — `resolve_command_excluding` drops every trampoline directory from its **lookup copy** of `PATH`, and `is_ocx_trampoline` re-checks the resolved answer independently. **All three emitters moved together** — the per-prompt reconciler (`SessionPath::entries`), the login stream (`activation_lines`) and the OS session-level registration (`setup::session_path_directories`, folded verbatim by the Windows registry, `environment.d` and LaunchAgent writers) — because a partial change leaves the three PATH surfaces disagreeing about where the installed binary sits. **One thing beyond the ordering**: the emitted `ocx` **wrapper function** now names `$OCX_HOME/toolchain/bin/ocx` when that file exists, falling back to the install path. The wrapper is a shell function of the same name, so it shadows `PATH` outright; left on the install path it would have re-introduced the old precedence at exactly the interactive prompt a pin is typed at, and the reorder would have been observable only in scripts, `sh`, `ssh host cmd`, git hooks and CI. Resolved once at login rather than per call, so C-045's absolute-binary rule is untouched and no shell dialect grows a `command ocx`. **The hook body deliberately does not follow**: `self activate --reconcile` runs every prompt speaking the private `__OCX_ENV_STATE` ledger protocol, and a version-skewed or broken pin there would break the prompt of every shell rather than one command | `SessionPath`, `activation::desired_entries`, `ocx_cli::command::self_group::activate::{activation_lines, wrapper_binary_path}`, `setup::session_path_directories`; tests `c060_rul62_the_resulting_path_leads_with_project_bin_then_global_bin_then_install_bin`, `c060_the_login_stream_puts_the_toolchain_bin_in_front_of_the_install_bin`, `c060_the_wrapper_follows_a_global_ocx_pin_and_falls_back_to_the_install`, `the_session_path_directories_put_the_toolchain_bin_dir_ahead_of_the_install_one`, `test/tests/test_toolchain_activate.py::{test_bin_mode_path_leads_project_then_global_then_install,test_a_bare_ocx_lookup_resolves_the_projects_ocx_pin,test_a_bare_ocx_lookup_resolves_the_global_ocx_pin}` |

| **A-17** | **D6** and the hook-import table keep the two global session directories desired in every `activate` mode; **A-15** and **A-16** make the login stream prepend both in every mode. Validation item 29 asserts both present after every transition | **A shell adds only what `activate` selects, by owner decision (2026-12-21).** The session registration serves programs no shell starts, and a shell has no use for it: its toolchains decide, packages (`env`), trampolines (`bin`) or nothing (`none`), one of the three and never two. Making both directories desired on every prompt moved the global trampolines in front of the global packages at the first prompt, so every global tool went through a trampoline (about 19 ms per call, measured) although shell start had just put its package first. It also made a global `none` identical to `bin`, and printed `ocx: +PATH` in every new terminal ([#874](https://github.com/ocx-sh/ocx/issues/874)). **What replaces it.** `ocx` itself must always be on `PATH`: shell start and the prompt add `ocx_install_bin_path` in every mode, only when `PATH` lacks it, and never record it. `env.nu`, which places the directory itself, follows the same rule. The trampolines are the global tier's own entry in `bin` mode, recorded like a package directory, so leaving `bin` withdraws them unless `PATH` held them before. In a shell with the prompt hook, shell start applies the global tier through `ocx --global self activate --reconcile` and records it ([#879](https://github.com/ocx-sh/ocx/issues/879)). The first prompt then keeps a value the startup file sets after ocx, and a changed `activate` withdraws what the start added. The recorded fingerprint stays empty, so the first prompt still runs in full, and a project waits for it. A startup file sourced again sets a replaced global constant again and leaves a recorded project layer alone. A shell without the hook has no later prompt to read a record, so it keeps the plain `PATH` prepend or `ocx --global env` eval. Front to back: project ▸ global tier ▸ session entries. **What D6's box still rules.** `repair_owned_segments` deletes by prefix once the state has lost its records, and both directories sit under `$OCX_HOME`. In that state alone the hook declares whichever of the two the live `PATH` holds, so the registration survives; there a prompt may move the two in front of an entry the user prepended. **The wrapper function** follows the pin only where a global tool is reachable; under `none` with no session entry it names the installed binary. **Printing**: a shell's first prompt prints no change summary, inside a project or outside one (owner decision, 2026-12-22); a notice the user must act on still prints. The session registration itself, its order and A-16's *installed binary last* are unchanged | `activation::{SessionPath, Outcome::session_entries, session_desired}`, `activation::{Outcome::shell_start, shell_start_state, forget_replaced_constants}`, `hook::startup`, `ocx_cli::command::self_group::activate::{activation_lines, global_prompt_entries, SelfActivate::record_shell_start}`, `reconcile::session_summary`; tests `a_shell_start_records_the_global_tier_and_leaves_the_project_alone`, `a_hooked_login_stream_leaves_the_global_tier_to_the_recorded_call`, `test/tests/test_shell_activation.py::test_the_first_prompt_keeps_a_value_the_profile_sets_after_ocx`, `a_lost_state_never_removes_the_host_entries`, `path_reads_project_then_global_then_ocx`, `leaving_global_bin_mode_removes_only_the_trampolines_the_shell_added`, `the_login_stream_prepends_what_activate_selects_and_a_missing_ocx`, `the_first_prompt_of_a_shell_prints_no_summary`, `test/tests/test_shell_activation.py::test_nushell_leaves_the_order_of_an_inherited_session_path_alone`, `test/tests/test_toolchain_activate.py::{test_a_prompt_restores_only_what_activate_selects,test_a_new_terminal_holds_what_activate_selects_and_its_first_prompt_is_silent,test_every_ordered_activate_transition_adds_and_removes_only_its_own_directories}` |

### B. Divergence index — D-V1 … D-V40

Every divergence the implementation recorded, and whether it touches this record's text. "Plan-level" means the routing, file sets or rulings moved and no decision here changed. Two identifiers were once used twice and are renumbered **here**: an earlier `D-V27` reference to the LaunchAgent `__OCX_TESTING_LAUNCHCTL` seam now reads **D-V39**, and an earlier `D-V28` reference to the `environment.d` refusal set now reads **D-V40**.

| D-V | What diverged | Touches this record |
|---|---|---|
| 1 | Loop guard is item 22 **plus** a home-count-independent refusal that identifies a trampoline by the file itself | Narrows item 22 — the exclusion set is still home-derived, never a literal join |
| 2 | macOS plist is a constant template with two validated interpolations and no escaper; refusal set widens to `&`, `<`, `>` and XML-1.0-forbidden controls | Widens D5's encoding refusals |
| 3 | All three POSIX launcher bodies resolve the invoked name with `${0##*/}` | **A-5** |
| 4 | Blob refresh is its own work package through the documented local flow | Decision stands; its CI premise corrected — **A-7** |
| 5 | `RECONCILE_BUDGET_MS = 10.0` named as the enforced ceiling, plus a `bin`-mode row with two non-vacuity assertions | Names the gate behind the latency NFR — **A-9** |
| 6 | `lazy.rs` moves so the `.shimref` producer and the floor removal are one commit | Plan-level; D-2's producer was already re-anchored by D-9 |
| 7 | WP-10 folds into WP-11; the test and documentation packages split | Plan-level |
| 8 | One `ocx_lib` orchestration function sequences `commit` then `render_toolchain` for all four mutating commands | Plan-level (C-054) |
| 9 | The following-lane link-path emission gets its own work package over `composer.rs` | The record's third shipping break, isolated; in flight when this amendment was written |
| 10 | `resolve_toolchain_home` takes the resolved root, not the whole `Config` | Design-level; C-002's two-branch behaviour unchanged |
| 11 | The three `ocx_cli` `resolve_command` call sites move packages | Plan-level (C-057) |
| 12 | C-069's POSIX signal is a marker constant, not the generated header; the Windows signal is `.exec` specifically | **A-5** |
| 13 | `RenderStamp` gains a per-entry record and a project identity; the global stamp lives at `$OCX_HOME/state/`, the project stamp under `state/projects/<key>/` | Sharpens D4's stamp contract |
| 14 | `ToolchainStore::entry` is fallible and validates its own inputs; one grammar serves both tiers; `.gitignore` is ensure-present | Design-level (C-001, C-004, C-013, C-015) |
| 15 | C-069's Windows blob-content clause struck, leaving `.exec` as the sole signal; **`resolve_command` drops empty `PATH` segments from the lookup copy** | **A-3** |
| 16 | `ToolchainRoot::resolve` has no filesystem side effect, accepts a not-yet-existing root, expands a leading `~` only, and refuses `toolchain-dir = $OCX_HOME` exactly | **A-4** |
| 17 | C-015's ASCII case fold applies to the shipped `default` and `all` group checks too | Widens the interface break the reserved-name decision causes |
| 18 | The case fold moves out of `exposed_names` into a sibling pure function; the winner keeps its original spelling | Design-level (C-021, C-025) |
| 19 | The trampoline re-enters ocx through the absolute install path, single-quoted, with a bare `ocx` render-time fallback | **A-2, A-5** |
| 20 | The `OCX_GLOBAL`/`OCX_PROJECT` strip is scoped to the `.exec` sidecar path, not every shim dispatch | Narrows D-9's Windows clause |
| 21 | `TrampolineTarget::Project` and the `.exec` writer refuse a non-absolute project root at render | Design-level (C-028, C-031) |
| 22 | Five wave-2 file-set extensions granted | Plan-level |
| 23 | The POSIX marker predicate anchors to the whole of line 2 | **A-5** |
| 24 | `NameOwner` gains `walk_index`; the fold's winner is the greatest walk index, never the greatest key | Makes D-4's "last walked wins" precise |
| 25 | A non-UTF-8 path is refused at render, at every writer | A refusal this record does not list |
| 26 | macOS deregistration targets the **service**, `gui/<uid>/sh.ocx.path` | **A-6** |
| 27 | `NotADirectory` refuses a `toolchain-dir` root whose nearest existing path is not a directory; the ancestor walk climbs on `ENOTDIR` as it did on `ENOENT` | A third `toolchain-dir` refusal beyond C-017–C-019 |
| 28 | Wave-3 rulings RUL-21…RUL-37 settle what the renderer's contracts left open — including that `pinned = true` suppresses the **whole** link pass, writes and prunes | Corrects the design record's Flow A note 3 |
| 29 | A relative directory is refused for **every** session-PATH format, before the platform dispatch | A refusal C-037 does not name, being a property of the value rather than of a format |
| 30 | Windows deregistration writes back under the type it read | **A-8** |
| 31 | Wave-3b rulings RUL-38…RUL-47 settle the renderer's implementation and review | Plan-level |
| 32 | The quoted-Windows-`PATH`-segment defect was re-diagnosed: the **re-join** loses the quotes, not the split | Correctness fix under D6's reconciler |
| 33 | Wave-3b rulings RUL-48…RUL-61 settle the CLI wiring's stub | Plan-level |
| 34 | The gate-widening spike is **dropped**: its premise was falsified | **A-10** |
| 35 | Rulings RUL-62…RUL-84 — load-bearing: `--project` accepts a **directory**, without which every rendered trampoline exited 74, because the body bakes `--project '<abs project root>'` | A shipped CLI grammar widening this record does not mention |
| 36 | The reconciler's file set gains a stamp constructor and a second hunk in the renderer | Plan-level |
| 37 | The reconciler's summary arm for the two unconditional session directories folded to `-`, so a fresh shell's first prompt printed `ocx: -PATH` on the prompt ocx started setting it; flipped to `+` | A user-visible defect from C-059, fixed |
| 38 | `owned_home` handed a repo-committed symlink deletion authority over the whole filesystem | **A-11** |
| 39 | The generated LaunchAgent carries a `__OCX_TESTING_LAUNCHCTL` seam instead of naming `/bin/launchctl` absolutely — in unit-test builds only; a shipped build names `/bin/launchctl`, so the release provenance scan finds no seam name in the binary | Testability seam; D5 unchanged |
| 40 | The `environment.d` refusal set is derived from systemd's `parse_env_file`, not the man page's prose, and adds `\\` and a leading space | Widens D5's Linux encoding refusals |

## Addendum — 2026-09-07 (layout: the closed depth-1 tree)

**Append-only, and this one is a decision rather than a correction.** § A's rows record where the
implementation moved a decision; this section changes the on-disk grammar C-001 states, so it is
recorded as its own decision with its own options, its own contracts (**C-071 … C-084**, continuing
*this record's* catalog) and its own validation items (**39 … 50**, continuing § *Validation*).
Nothing above this line is rewritten.

> **Numbering hazard, stated once.** `C-NNN` is per-record. This record's catalog runs C-001 … C-070
> and continues at C-071 below; `design_spec_shell_env_overhaul.md` runs its own C-001 … C-0NN with
> entirely different meanings (C-044 and C-045 as cited in § A's rows are *its* numbers, borrowed),
> and the index-claim record's catalog also reaches C-071+ — cited today in
> `crates/ocx_lib/src/cli/classify.rs:1370-1372`. A code comment citing a number below must therefore
> sit in a file that already cites this catalog, or name the record.

### Scope, and what is not being built

The rendered tree is **unreleased** (`crates/ocx_lib/src/file_structure/toolchain_store.rs` is absent
at `v0.6.0` — verified by the team lead; this session has no shell and did not re-check the tag), so
there is no user migration to design. Multi-shell selection is **not** being built:
[#363](https://github.com/ocx-sh/ocx/issues/363) (selection config) and
[#189](https://github.com/ocx-sh/ocx/issues/189) (`ocx select`) stay open and undesigned. Nothing
below adds a config key, a CLI flag, a lock entry or a resolution input.

### Why now

C-013/C-015 close the depth-1 collision class with a *validator plus a reservation*: `bin` and
`.gitignore` are refused as group and tool names (`toolchain_store.rs:558-563`, and the parse-time
arm in `project/config.rs`). That works, and it costs a published interface constraint on names the
user authors. It is also not the module's own standard — `toolchain_store.rs:150-159` states that "a
validator on one producer is not a guard", and two call sites still join a group name onto the root
around the grammar: `reconcile_links` at `render_toolchain.rs:1437` and `observe_default_group_links`
at `:1743`. Moving every user-supplied name one level down makes the depth-1 set closed *by
construction*, which retires the reservation instead of enforcing it.

### Considered options

Weights: the security row is 5 because the tree sits inside a repository the ADR itself calls
attacker-writable (R1, A-11); the namespace row is the motive; present PATH cost and next-layout cost
are separated deliberately, because one is paid now and the other only if multi-shell ships.

| Criterion (weight) | A — do nothing, ship flat | B — `active` + `links/` + `shells/` **(decision of record)** | C — `links/` only **(recommended)** | D — platform-divergent |
|---|---|---|---|---|
| Depth 1 closed by construction; reservation retired (**4**) | 2 | 5 | 5 | 5 |
| Security surface, **and resilience to an out-of-sync tree, on the PATH path** (**5**) | 5 | 3 | 5 | 4 |
| Cost of the *next* layout change, given the release boundary (**4**) | 1 | 5 | 3 | 5 |
| PATH stability **now** — emitted values and the OS registration (**4**) | 5 | 3 | 4 | 3 |
| Implementation + verification cost now (**3**) | 5 | 2 | 4 | 1 |
| Platform uniformity — one shape everywhere (**3**) | 5 | 4 | 5 | 1 |
| Reversibility (**2**) | 5 | 3 | 4 | 3 |
| **Weighted total** | **97** | **91** | **108** | **84** |

**The defensive mandate (owner, 2026-09-07) widened the gap rather than narrowing it**, and the row it
moved is B's: a depth-1 link is exactly what an ordinary copy destroys. `cp -rL`, Docker `COPY`, most
zip extractors and `rsync` without `-l` all **dereference** symlinks, so a copied checkout yields
`active/` as a populated *real directory* — and on Windows a junction's target is absolute-only, so
any copy between paths, users or machines leaves `active` naming the **original** tree. Under C the
PATH-facing directory is a real directory already and none of that class touches it. B's score here
went 4 → 3 for that reason; the clauses that buy it back are C-079 … C-083.

**A — do nothing.** Its steelman is real and was the position before the owner chose otherwise: the
depth-1 bug class is already closed by C-013/C-015, and a directory becoming a symlink *at the same
path* is not a path change, so `bin/` can absorb any future indirection later at zero PATH cost. What
sinks it is the release boundary on a *different* path: `<home>/toolchain/<group>/<entry>` is not
internal — the following lane emits those values into user environments as `PATH` segments and as
dereference values such as `JAVA_HOME` (C-065). Moving them is free today and a wire break the day
after the tree ships. A defers the one change that is cheap now.

**B — the proposed shape.** `{.gitignore, active -> shells/default/, links/<group>/<entry>/,
shells/<name>/bin/}`. Depth 1 becomes tree-owned; the PATH-facing directory becomes `<root>/active/bin`,
a name that survives any future per-shell or per-group layout because everything under `shells/` is
tree-owned all the way down. It pays that future-proofing now, while the tree is unreleased, and it
pays it in five places: a symlink on the PATH path inside an attacker-writable tree (C-079/C-080), a
kind-change heal with no existing primitive that ordinary copy tools reach routinely (C-081), a
Windows junction whose absolute target no copy survives (R13) and whose repoint is not atomic (R11),
and a session-PATH entry two of the three writers strand (C-084).

**C — `links/` only.** `{.gitignore, bin/, links/<group>/<entry>/}`. This is the finding the option
table exists to surface: **C delivers the entire stated motive.** Depth 1 is equally closed — every
user-supplied name lives under `links/`, so `bin` and `.gitignore` stop being collidable and the
reservation is retired identically. It moves the emitted `<group>/<entry>` values once, while that is
free, and changes *nothing* PATH-facing: `<home>/toolchain/bin` stays exactly where it is, so
`session_path_directories` (`setup.rs:441-443`), the OS registration, the login stream, the per-prompt
entry and C-010's exclusion set are all untouched, and questions 1, 2, 3, 4 and 6 below simply do not
arise. Isolating the pieces shows where B's cost actually sits: renaming `bin/` to `active/` as a
*real* directory would strand the session-PATH entry exactly as B does while buying nothing, so that
cost belongs to the **rename**, not to the indirection.

C's deferred cost, stated honestly: when a per-shell or per-group bin layout does arrive, `bin/` is a
*flat namespace of user-supplied tool names*, so nesting inside it (`bin/<group>/<tool>`) collides
with a trampoline named after a group — the same class this addendum closes. C would then need a
tree-owned directory anyway, and adding one at depth 1 is cheap under C (depth 1 is already closed);
what is *not* cheap then is converting `bin/` into the indirection, or moving the registered
directory, on released machines.

**D — platform-divergent** (POSIX symlink, Windows a rendered real directory, since Windows has no
atomic reparse-point repoint). It buys a property nothing needs yet — nothing repoints `active` today
— and costs two tree shapes, two golden sets and two prune rules, with the Windows arm compiled but
exercised only by `verify-deep.yml`'s `build` matrix Windows leg — per non-draft pull request into
`main`, not per pull request (A-10). Rejected, but kept named: it is the
escape hatch if multi-shell ever repoints `active` at runtime.

### Recommendation, and the decision of record

**Recommendation: C.** It is the same win for less, and the 17-point margin comes from rows B pays
unconditionally against a benefit B collects only if multi-shell ships.

**Decision of record: B**, the owner-settled shape. The one condition that makes B right rather than
merely acceptable is stated as this addendum's open question, and the contracts are split so the
owner can reverse it by striking one block: **C-071 … C-077 hold under B and C alike; C-078 … C-084
are B-only, with the one exception C-082 marks** (the `<group>/<entry>` heal, which every option
needs because every option has a link tree). Dropping Block 2 yields C exactly, with no edit to
Block 1.

### New contracts

#### Block 1 — the closed depth-1 tree (holds under B and under C)

- **C-071 — depth 1 is closed and tree-owned.** The set is `{.gitignore, active, links, shells}` under
  B, `{.gitignore, bin, links}` under C. **No user-supplied name is ever a depth-1 component of a
  rendered home.** Testable: for every group and entry name `validate_component` admits, the rendered
  path's first component under the root is `links`. `shells/` holds `default` (written by earlier releases) and render directories `default-<16 hex>` (`adr_unified_launcher.md` § 6.4).
- **C-072 — one accessor per level, and no call site joins a name onto the root.**
  `ToolchainHome::entry(group, entry) == <root>/links/<group>/<entry>` — one tree-owned literal plus
  two validated components, three joins, never one `join(format!(…))`. A sibling
  `links_group(group) -> Result<PathBuf, ToolchainPathError>` answers "the directory holding one
  group's links" and **both existing raw joins route through it**:
  `render_toolchain.rs:1437` (`home.root().join(*group)`) and `:1743`
  (`home.root().join(DEFAULT_GROUP)`). `ToolchainStore` forwards both, as it forwards every other
  accessor. Testable: an accepted pair resolves exactly three components below the root with `links`
  first; the `HOSTILE_COMPONENTS` list is refused identically to today through *both* accessors.
- **C-073 — the depth-1 reservation is deleted, not deprecated.** `ToolchainPathError::Reserved` and
  the `eq_ignore_ascii_case(TOOLCHAIN_BIN_DIR) || eq_ignore_ascii_case(GITIGNORE_FILE)` arm
  (`toolchain_store.rs:558-563`) are removed, together with the parse-time `bin` group-and-tool
  refusal in `project/config.rs` that C-013/C-015 added. Every other refusal stands verbatim —
  `Empty`, `ControlCharacter`, `Separator`, `PathPrefix`, `TrailingDotOrSpace`, `Relative` — because
  each is about path *escape*, not name collision. `classify`'s wildcard-free match and the
  `variant_name`/`one_of_every_variant`/expected-name triple shrink by one row each. Testable:
  `[group.bin]`, `[tools] bin = "…"` and `[group.<g>.tools] bin = "…"` render (`links/bin/<entry>`,
  `links/default/bin`) at exit 0; a group named `a b`, `a/b`, `C:`, `..`, `bin.` or carrying a control
  byte still exits 78, and a CLI-supplied one still exits 64 (RUL-73).

  **Three surfaces the rename falsifies, and one it does not.** The reservation is *documented* with a
  rationale that dies with the layout — `website/src/docs/reference/configuration.md:1670-1684` says
  `bin` names "the rendered toolchain's launcher directory, a sibling of every `<group>/`" and is held
  "so a per-group `<group>/bin/` layout stays available later" — and the shipped CLI error repeats it
  (`… 'bin' is reserved; `bin` is reserved for a future per-group launcher directory`). After the move,
  `bin` is not a sibling of any `<group>/`, and the future it was held for is `shells/<name>/bin/`.
  All three go together: the reserved-pair comparison at `toolchain_store.rs:558-563`, the doc rows,
  and the error string — the string is deleted with its variant, not reworded, because there is no
  remaining refusal for it to describe. **What does *not* follow**, and must not be adopted: `links`,
  `shells` and `active` do **not** become reserved group names. A group name is a component of
  `links/<group>/<entry>`, one level below every tree-owned name, so `[group.links]` renders at
  `links/links/<entry>` and collides with nothing — that separation is the whole point of the move,
  and re-reserving would reintroduce by hand the coupling C-071 removes by construction. Changelog
  line: `feat(project): allow "bin" as a group and tool name again` — the commit subject *is* the
  entry, and `CHANGELOG.md` is generated and never edited.
- **C-074 — the home-root orphan scan is a closed-set comparison.** `reconcile_links`' depth-1 pass

  > **AMENDMENT (2026-09-08, WP-2/WP-3 edge-case hunt).** Two implementation traps that a
  > contract stated at this level does not by itself prevent, both found by census rather than
  > by reading:
  >
  > 1. **`reserved_name(&home.bin())` (`render_toolchain.rs:1456`) must be deleted, not
  >    re-anchored.** `reserved_name` is `path.file_name()` (`:1476-1478`), so it yields the
  >    string `"bin"` for `bin()` and for `shell_bin()` alike. A mechanical `bin() → shell_bin()`
  >    sweep therefore compiles, runs, and leaves the depth-1 keep-set unchanged — a legacy
  >    `bin/` survives at the root forever, this contract and C-076 ship unimplemented, and
  >    **nothing goes red**. The keep-set must become this contract's closed set outright.
  > 2. **The leaf-symlink refusal must cover every tree-own depth-1 component.**
  >    `refuse_symlinked_home_leaves` (`:2299-2308`) covers exactly `[root(), bin()]`;
  >    `publish_link_within` (`:1544`) checks only an entry's *immediate* parent — `links/<group>`,
  >    never `links`; and `create_owner_only` (`:2342`) is `DirBuilder::recursive(true)`, which
  >    follows an existing symlink. A committed `.ocx/toolchain/links -> /outside` therefore
  >    writes every group directory and every entry link outside the home on a plain `ocx pull`.
  >    This is a regression **option B introduces**, not one it inherits: today `<group>/` sits at
  >    depth 1 and so *is* the parent `publish_link_within` already checks. Inserting a component
  >    above it without extending the guard is the whole defect.
  keeps exactly C-071's set and prunes everything else; it **no longer consults the lock's group set**
  (`locked_groups`, `render_toolchain.rs:1455`), because groups are no longer depth-1 entries. The
  group-orphan pass moves under `links/` and keeps the lock-derived rule; the entry-orphan pass is
  unchanged one level lower. `remove_dir` stays non-recursive under every condition (RUL-32, RUL-43),
  so a non-empty orphan is still `Skipped`. Testable: a depth-1 directory named after a *locked* group
  is pruned (it is no longer a group), and a `links/<group>` whose group left the lock is pruned.
- **C-075 — prune containment extends by construction, and `shells/` is not scanned.** Every parent
  `prune_within` derives is a physical directory under the root — `<root>` (depth 1), `<root>/links`,
  `<root>/links/<group>`, and the trampoline directory — so its two-sided `dunce::canonicalize`
  containment check (`render_toolchain.rs:2605-2613`) extends unchanged. Under B the trampoline parent
  is the **physical** `shells/default/bin`, never the path through `active`, so a delete never
  traverses the link. `shells/<name>` for any `<name>` other than the rendered one is **not scanned,
  not pruned and not reported**: nothing there is reachable while C-080 pins `active`, and scanning it
  would produce a permanent `Skipped` on a directory the render cannot remove. The scan arrives with
  multi-shell, not before.
- **C-076 — a legacy tree is reported with its remedy, never deleted.** A depth-1 orphan that cannot
  be pruned non-recursively — a populated `bin/` under B, a populated `<group>/` under either — is
  `RenderOutcome::Skipped` whose human-facing `reason` (RUL-41) names the home and the remedy: delete
  the home directory; the next `ocx pull` rebuilds it. This is the abandoned-tree rule applied to a
  shape change rather than to a `toolchain-dir` move, and it is why **no new delete primitive is
  introduced**: a one-level "remove the symlink children, then the directory" sweep would be a delete
  primitive over attacker-named children, which RUL-32 refuses for the same reason.
- **C-077 — every clause and ruling text-anchored to a literal path is re-anchored to its accessor.**
  The affected set is enumerated rather than left to a reader: **RUL-25** (a `-g`-narrowed pull
  reconciles the trampoline directory only when the default group is selected), **RUL-33**
  (`ensure_home_root` refuses a symlinked home root or trampoline directory), **RUL-46** (the
  case-folded prune in both reconcilers), **RUL-67** (the stamp gate's set equality), **C-059/C-060**
  and **RUL-62/RUL-87** and **A-15/A-16** (the session and login-stream `PATH` order). Their *text* in
  `rulings_toolchain_activation.md` is deliberately left byte-identical — that document transcribes
  rulings verbatim by design — so this clause is the authority for what each now names.

#### Block 2 — the `active` indirection (B only; strike whole to obtain C)

- **C-078 — one canonical spelling, two accessors, one question each.** `ToolchainHome::bin()` keeps

  > **AMENDMENT (2026-09-08, WP-1) — the composition/resolution asymmetry, stated so it is not
  > "fixed".** Two sites treat the physical spelling oppositely, and both are correct:
  >
  > | Site | Physical spelling on `PATH` | Why |
  > |---|---|---|
  > | `repair_owned_segments` (`shell/reconcile/plan.rs:637`) | **removed** | Composition is normative. ocx puts exactly one spelling on `PATH` — the PATH-facing `bin()`. An owned-but-undeclared segment is stale by definition, whichever spelling it wears. |
  > | `trampoline_lookup_exclusions` (`toolchain_exec.rs:539`) | **tolerated, and skipped** | Resolution is defensive. At resolve time `PATH` may carry either spelling from a user's own export, an unreconciled shell, a CI step or a parent process. Skipping both is what prevents item 22's fork loop; refusing to skip one would make the loop reachable by whichever spelling ocx did not write. |
  >
  > Tolerating a spelling in resolution is not endorsing it in composition. Making the two
  > "consistent" in either direction is a defect: delete from the exclusion set and the fork loop
  > returns; stop removing it in the reconciler and `PATH` accumulates a stale duplicate every render.
  >
  > **A claimed edge here was WRONG, and the correction is the more useful record (WP-3,
  > 2026-09-08).** This paragraph first warned that `owned_spellings` (`plan.rs:768-779`) derives
  > its second spelling with `std::fs::canonicalize`, which fails on a broken symlink, so a
  > dangling `active` would leave a stale physical segment on `PATH` un-removed. **That mechanism
  > does not exist.** `owned_prefixes` is not a `bin` path: it is `[file_structure.root(),
  > outcome.owned_home]` — `$OCX_HOME` and the consented project's toolchain **home root** (C-063,
  > assembled at `self_group/activate.rs:376-390`) — and `is_owned` is a component-wise
  > `starts_with` against those roots. `<root>/active/bin` and `<root>/shells/default/bin` both
  > start with `<root>`, so both are owned in **every** state `active` can be in, and the
  > canonicalisation is applied to a root that always exists. WP-3 proved it over a real tree:
  > `canonicalize(<root>/active)` is `Err` while `canonicalize(<root>)` is `Ok`, and the physical
  > segment is still removed; the `[$OCX_HOME]`-only twin gives zero removals in the same run.
  > No change to `plan.rs`. The lesson is the one this record keeps relearning: a guard's input is
  > not the path it defends, and reading the call site settles in one minute what reading the
  > function cannot settle at all.
  its name and its meaning — **the PATH-facing trampoline directory** — and returns
  `<root>/active/bin`. It stays the single derivation for `setup::session_path_directories`
  (`setup.rs:441-443`), `activation::bin_mode_entry`'s return, the login stream's `activation_lines`,
  and C-010's `trampoline_lookup_exclusions` (`command/toolchain_exec.rs:539-544`). A second accessor
  `shell_bin(shell: &str) -> <root>/shells/<shell>/bin` answers **where the renderer writes**, and the
  renderer's write, prune, fingerprint and guard passes use it exclusively. `DEFAULT_SHELL = "default"`
  is a module-private constant, not configuration. The two are equal *through the link*, never by
  string equality — which is why **the exclusion set carries both spellings**:
  `remove_segment` is segment-exact and "is therefore not a containment check and must not be read as
  one" (`env.rs`, `resolve_command_excluding`), so a composed `PATH` carrying the physical spelling —
  from a hand-written `.envrc`, an IDE recipe, or a `$GITHUB_PATH` line — would otherwise leave
  `is_ocx_trampoline` as the only guard, against this record's own rule that deleting either guard must
  leave the other observably firing.
##### Defensive layout — the tree is a function of the lock, not of its own history

**Owner mandate, 2026-09-07: the tree must be correct from *any* on-disk state, not merely from the
state it last wrote.** The premise is ordinary, not exotic — a project directory gets copied. `cp -rL`,
Docker `COPY`, most zip extractors and `rsync` without `-l` **dereference** symlinks, and a Windows
junction stores an **absolute** target that no copy between paths, users or machines survives. Three
clauses below give that one contract, and one design decision makes it cheap:

> **The expected shape is *derived*, never *remembered*.** `active`'s legal target is a pure function
> of the home root and the shell name, so validity is `read_link(active) == expected(root, shell)` and
> nothing about it is persisted. This is a **correction to this addendum's own first draft**, which put
> the target in the render stamp: a copied `$OCX_HOME` carries the stale absolute junction **and** the
> stamp that agrees with it, so a stamped comparison passes on precisely the state it exists to catch.
> A derived comparison cannot be copied into agreement. It is also strictly cheaper — no new
> `RenderStamp` field, no wire-format change, no serde risk, one `read_link` and one string compare.

- **C-079 — `active`'s target is derived, and containment falls out of the derivation.** POSIX: a
  **relative** symlink whose target is exactly `shells/default` under a v1 stamp, or exactly `shells/<shell_dir>` of the v2 stamp; no other name is valid, whatever its shape — two normal components, no leading `/`,
  no `..` — so a copied or moved home still points inside itself, by construction. Windows: a
  **junction** to the absolute `<root>\shells\<name>`, written through `crate::symlink`, which is
  already junction-aware (`symlink.rs:63-77`); junctions take no privilege and accept absolute
  local-drive targets only, where a directory symlink would need elevation or Developer Mode.
  `expected_active_target(root, shell)` is the one derivation; on Windows the comparison is
  case-insensitive after `dunce` simplification, matching how Windows paths are compared everywhere
  else in this tree. **No separate containment check exists, because equality with the derived value
  *is* containment** — every legal value resolves inside the home, and every other value is repointed.
  Testability note: the suite's `snapshot_subtree` helper (`render_toolchain.rs:3367-3411`) records
  kind, bytes, mtime and inode but **not a link's target**, so every "the render wrote nothing" and
  "two renders are identical" assertion built on it is blind to a repoint; it gains a
  `target: Option<PathBuf>` from `read_link` in the same change.
- **C-080 — one validity predicate, read-only, shared by the gate and the heal.**

  > **FOOTNOTE (2026-09-08, WP-3) — one stated rationale in this clause is wrong, and the
  > re-anchor still belongs.** WP-3 could not produce a red for two of its thirteen mutations and
  > did not claim them. The reason: with the C-080 gate ordered first, `bin()` and `shell_bin()`
  > name **one directory**, so the stamp gate's spelling is unobservable at that point and no test
  > can distinguish them. The clause's argument — that the gate is defeated by the spelling — does
  > not hold there. The re-anchor is kept on a different and honest ground: it makes the reader
  > consistent with WP-2's re-anchored `fingerprint_bin` **producer**, rather than leaving
  > correctness resting on gate ordering that a later reordering could silently remove. Recorded
  > because an unfalsifiable assertion left in the record reads as coverage.
  >
  > **Completed by WP-2 the same day — the producer IS falsifiable, and that is the point.**
  > Reader-side re-anchors are unfalsifiable by construction, for WP-3's reason. The producer is
  > not: `fingerprint_bin(&home.bin(), …)` reds
  > `a_render_writes_prunes_and_stamps_through_the_physical_directory`, because that row reaches
  > the one state where the two spellings diverge — `active` swung **after** the heal, which is
  > what a concurrent writer does and which no ordering prevents. So this is not "one testable
  > anchor and one untestable one": the producer decides whether the reader's check means anything
  > at all, and it carries the whole falsifiable weight of C-080. Re-anchor the reader for
  > consistency; rely on the producer for proof.
  `active_is_valid(root, shell) = symlink::is_link(<root>/active) && read_link raw == expected(...)` —
  `crate::symlink::is_link`, never `Path::is_symlink`, because Windows uses junctions (RUL-80); raw,
  never canonicalised, for the reason RUL-80 already gives for `<group>/<entry>`. The **prompt path**
  may only read: `activation::bin_mode_entry` withholds on `false` — the same `None` every other
  negative outcome takes (C-061) — because a prompt must never write. The **render path** heals it
  (C-081). `refuse_symlinked_home_leaves` (`render_toolchain.rs:2299-2308`) keeps refusing a symlinked
  home root and gains `<root>/shells/<name>/bin`; `<root>/active` is deliberately **not** added to
  that loop — it must *be* a link, so its rule is this predicate, not the leaf loop's negation.
  **This is the addendum's security-relevant clause**: `active/bin` goes on `PATH`, so a link that
  escapes the home is an arbitrary-directory-on-PATH primitive (CWE-426), and it is closed here rather
  than by a containment test bolted on afterwards.

  > **AMENDMENT (2026-09-08, review round 1).** This clause as first written re-anchored
  > `refuse_symlinked_home_leaves` **only**, and that is insufficient. `lstat` does not follow a
  > path's final component but does follow every intermediate one, so once `bin()` returns
  > `<root>/active/bin`, *three* call sites resolve through `active` and see an ordinary directory:
  >
  > | Site | What it defends | Must re-anchor to |
  > |---|---|---|
  > | `refuse_symlinked_home_leaves` (`render_toolchain.rs:2299-2308`) | the write side's leaf refusal | physical `shell_bin()` |
  > | `bin_matches_recorded` (`activation.rs:1279-1285`) | the read path — its own comment calls it "the second, independent guard" | physical `shell_bin()` |
  > | `create_bin_owner_only` (`render_toolchain.rs:2388`) | owner-only creation; **it runs before any gate**, so the write lands first | physical `shell_bin()` |
  >
  > Until all three move, C-078's independence rule — deleting either guard must leave the other
  > observably firing — is violated by construction: deleting this predicate leaves *neither*
  > firing. **Option B is not safe to ship without this amendment.** Owner chose B on 2026-09-08
  > with the finding on the record; the amendment is a prerequisite carried by WP-3 in
  > `.claude/artifacts/plan_toolchain_tree_layout.md`.
  >
  > **SECOND AMENDMENT (2026-09-08, WP-1 edge-case hunt).** The table above is incomplete, and
  > its omission is not a matter of degree. Two further sites resolve through `active`:
  >
  > | Site | What it does | Must re-anchor to |
  > |---|---|---|
  > | `fingerprint_bin` (`render_toolchain.rs:1679`, `symlink_metadata` at `:1721`) | **writes the render stamp** from `bin()` | physical `shell_bin()` |
  > | `wrapper_binary_path` (`ocx_cli/src/command/self_group/activate.rs:939-940`) | `Path::is_file` on `bin()/ocx` — follows *every* component — and bakes the result as the absolute program behind the login-emitted `ocx` shell function, on the **global** tier | physical `shell_bin()` |
  >
  > `fingerprint_bin` is a **producer**, and that is the finding. Every site named above is a
  > reader, so the natural reading of this clause is "harden the readers". A stamp written
  > through `active` *certifies* whatever `active` points at: repoint it before a render and
  > `bin_matches_recorded` — the "second, independent guard" — passes by **agreeing with a
  > poisoned stamp**, so C-061's gate is satisfied rather than defeated. Re-anchoring the read
  > side alone therefore makes the system strictly worse than leaving both unanchored, because
  > it converts a detectable mismatch into a silent agreement. The render also publishes every
  > trampoline into that directory via the publish path (`:1178`, `:1646`, `:2580`).
  >
  > **Six sites, split by file ownership** — four inside `render_toolchain.rs` to WP-2, two
  > outside it to WP-3. The first amendment assigned two of WP-2's files to WP-3, which would
  > have put both packages in the same file in the same wave.

- **C-081 — one heal, by observed kind, and the only recursion in the module.** Inside the same
  `lock_scoped` as the rest of the render body (RUL-30), **after** `ensure_home_root`, **after**
  `shells/<name>/bin` exists, and **before** any trampoline is written. Neither shipped primitive can
  do it: `symlink::update` calls `read_link` on the existing path and errors `InvalidInput` on a real
  directory (`symlink.rs:89-91`), and `replace_atomic` renames a staged link onto the path, which a
  populated directory refuses (`symlink.rs:147-180`). Both of those are the **common copy outcome**,
  not an exotic one, so this is a steady-state heal path and not a migration step.

  | Observed at `<root>/active` | Action | Diagnostic |
  |---|---|---|
  | Absent | `symlink::create` | none — first render, or after a `git clean` |
  | A link, target == derived | nothing (C-047's byte-identical half) | none |
  | A link, any other target — a copied Windows junction, a relocated home, a hostile repoint | `retarget_link` toward the v2 stamp's `shell_dir`, or toward this render's new directory (`adr_unified_launcher.md` § 6.1, § 6.4) | `debug!` |
  | A **real directory** — the `cp -rL` / Docker `COPY` / zip / `rsync` outcome | `remove_dir_all`, then create | `debug!` |
  | Any other kind (a regular file, a FIFO) | `remove_file`, then create | `debug!` |
  | Removal or creation fails (read-only tree, permissions, a concurrent swap) | `crate::log::warn!` naming the path; **the render continues** | the warn, plus C-080's gate withholding the PATH entry on the un-healed link |

  > **AMENDMENT (2026-09-08, implementation).** The last row above originally said
  > `RenderOutcome::Skipped` naming the path. The shipped code warns and continues
  > (`render_toolchain.rs:917-948`), and **the code is right**: returning `Skipped` for the
  > `active` link would make a home whose link cannot be repaired render *nothing at all* —
  > every trampoline withheld because one link is stuck — where warning and continuing still
  > renders `shells/default/bin` correctly and leaves only the PATH-facing indirection broken.
  > The contract text was what was wrong, so it is the text that changed. The un-healed state
  > is not silent: it warns, and C-080's gate withholds the toolchain PATH entry because
  > `active_is_valid` is false, so no consumer follows a broken `active`. No `RenderedArtifact`
  > variant names the `active` link (`:423-489`), which is why a `--format json` consumer sees
  > the warn on stderr rather than a report item — accepted, because the report enumerates
  > *rendered artifacts* and `active` is tree structure, not an artifact.

  **Silent-by-default is a decision, not an omission**: healing a copied tree is the mandate, and a
  warning on a state the user reaches by copying a directory is a warning on a common benign state,
  which this record's own doctrine forbids. Only the *un-healable* case speaks.

  **The `remove_dir_all` carve-out, stated narrowly.** RUL-32 refuses recursive deletion because a
  delete primitive reachable from a hostile `ocx.lock` is not worth the convenience — and its subject
  is `<group>/` and `<entry>`, whose names come from that lock. `<root>/active` is the opposite case:
  **no untrusted string contributes to the path**, which is `<root>` (already guarded by
  `refuse_symlinked_home_leaves`, RUL-44's component walk, and C-017–C-019 for a configured root) plus
  one constant. `std::fs::remove_dir_all` removes a symlink entry rather than traversing it, so a
  hostile `active/link-to-$HOME` costs the link, not the target. The rule this generalises to, and the
  one a reviewer should apply: **recursion is permitted only on a path no untrusted string contributed
  to.** Nothing else in the module qualifies.
- **C-082 — the same heal covers `<group>/<entry>`, where it fixes a shipped defect** (and this clause
  holds under **C too**, since the link tree exists in every option). A dereferencing
  copy turns every entry link into a full *directory copy of the package*, and today the link publish
  fails on it — **corrected 2026-09-08**: the path is `publish_link_within:1564`, which calls
  `crate::symlink::replace_atomic` and whose own comment says "never `symlink::update`"; the rename
  fails `EISDIR` against a real directory (measured on this host: `Is a directory (os error 21)`,
  onto an *empty* one too), and `:1569-1572` maps that error to `RenderOutcome::Skipped`.
  `symlink::update` (`symlink.rs:89-91`) would also fail, with `InvalidInput`, but it is not on this
  path — any test mutation written
  against it tests nothing, so every entry reports `Skipped` on every render,
  forever, and the composing lane degrades to digest paths (C-067) with no route back. The link publish
  therefore takes the same kind-dispatch: a link → today's behaviour; a directory → `remove_dir`
  **only**, non-recursive (RUL-32 applies here in full, because both components come from `ocx.lock`),
  so an empty one heals and a populated one is left byte-for-byte intact; then a `Skipped` whose reason
  names the remedy, keyed on the kind **re-observed at error time** rather than on an errno — the
  removal's `ENOTEMPTY` is discarded and the error the publish actually reports is the rename's
  `EISDIR`, so the rename stays the authority and a path that stopped being a directory mid-publish
  never earns the remedy. **Two clauses of the 2026-09-07 draft are corrected by the WP-0
  implementation** (2026-09-08): (a) the remedy names the *entry path* to delete, not the home — it is
  the precise, copy-pasteable step, and deleting the home is a bigger hammer than the state needs;
  (b) the "a non-directory → `remove_file` then create" arm is **dropped as unnecessary and harmful**
  — `rename(2)` already replaces a regular file, a FIFO or a device node, while an explicit
  `remove_file` would open a window in which the entry is absent, which is the very window
  `replace_atomic` exists to close (C-067 fires on an entry that is merely mid-publish). The same
  publish's `Skipped` reasons are also walked through `error::render_chain`: `Error::InternalFile`
  carries its cause by `#[source]` alone, so the shipped `to_string()` produced
  `internal file error for '<path>'` and named neither errno nor cause — the non-directory half of the
  same defect. The asymmetry with C-081 is the carve-out's whole
  rule, visible in one diff.
- **C-083 — ordering and crash safety, stated as an order rather than as a guarantee.** Within one
  render: `ensure_home_root` → `shells/<name>/bin` created → `active` healed → trampolines written →
  links written and pruned → stamp written **last** (C-048). Each interruption point has one answer,
  and all four are already fail-closed: `active` pointing at an absent `shells/<name>` makes the gate's
  `read_dir` fail, which is a mismatch, which withholds; `shells/<name>/` removed with `active` intact
  is the same state; `active` absent for the Windows remove-then-create window makes a lookup **miss**,
  never a wrong answer; and a crash before the stamp reads as "no stamp", which withholds. **No new
  guarantee is introduced** — every one of these resolves into a mechanism that already ships, which is
  why the clause is an ordering and not a new gate.
- **C-084 — `ocx self setup` retires `<root>/bin` exactly once, subtractively.** Windows and macOS
  **merge into** the stored value and never subtract what a previous run wrote
  (`session_path/windows.rs:441` `merge_into_registry` → `merged_value`; `macos.rs:205` `merge_script`,
  whose `grep -vxF` filters only the directories it is handed); Linux regenerates `ocx.conf` wholesale
  (`linux.rs:203` → `render_conf(directories)`) and self-heals. `ocx self setup` therefore calls the
  shipped `setup::session_path::deregister_in(&home, &[<ocx_home>/toolchain/bin], dry_run)`
  (`session_path.rs:390`, exported at `setup.rs:33`, today called by nothing) **before**
  `register_session_path`, unconditionally and on every platform; its `Unchanged` outcome is not
  reported to the user. The path is one named constant, and it is deleted in the release after the one
  that introduces it — the batched-window shape, with its removal release named when the window opens.
  Scope: only machines that ran `ocx self setup` against an unreleased build carry the entry.

### Migration and rollout

**No user migration exists** — the tree is unreleased. Four waves, file-disjoint within each:

| Wave | Scope | Files |
|---|---|---|
| 1 | The grammar: `entry` under `links/`, `links_group`, `shell_bin`/`active`, `DEFAULT_SHELL`; deletion of `ToolchainPathError::Reserved` and the parse-time `bin` reservation | `file_structure/toolchain_store.rs`, `project/config.rs`, `project/error.rs`, `cli/classify.rs` |
| 2 | Renderer: write/prune/heal/fingerprint through the accessors, the depth-1 closed-set scan, the `active` publish step | `package_manager/tasks/render_toolchain.rs` |
| 3 | Consumers: the prompt gate and `owned_prefixes`; the session-PATH order and the retirement call; the exclusion set; the composing link lane | `activation.rs`, `setup.rs`, `setup/session_path*.rs`, `command/toolchain_exec.rs`, `command/toolchain_env.rs`, `package_manager/composer.rs` |
| 4 | Tests, benches, docs, rules — including the reservation's **documentation and error string** (C-073): `configuration.md:1670-1684`'s two rows and the shipped `'bin' is reserved …` message go with the variant, not reworded | `test/src/shell_matrix.py`, `test/bench/shell_latency.py`, `test/doc_scripts/user-guide__{toolchain-bin-mode,bin-mode-render}.sh`, `test/tests/test_{toolchain_render,toolchain_activate,session_path,self_activate,trampoline_exec,shell_reconcile}.py`, `website/src/docs/{in-depth/shell-integration.md,in-depth/storage.md,user-guide.md,installation.md,reference/{command-line,configuration,environment,env-composition}.md}`, `.claude/rules/subsystem-{file-structure,cli,package-manager}.md` |

Blast radius, measured: the literal `toolchain/bin` occurs **199 times across 48 files**; under C only
the `<group>/<entry>` half of that moves, under B both halves do. Verification is `task verify`.
Rollback is a revert: a legacy-shaped tree is rebuilt by whichever render runs next, in either
direction.

**Commit subjects (the changelog is the subject — never `CHANGELOG.md`).** One per break:

| Change | Subject |
|---|---|
| The link tree moves under `links/` | `feat(toolchain): render the group link tree under links/ so no user name sits at the tree root` |
| The reservation is deleted | `feat(project): allow "bin" as a group and tool name again` |
| B only — the PATH-facing directory moves | `feat(toolchain): expose the trampoline directory at active/bin and retire the old session PATH entry` |

None takes a `!`: each is observable only on an artifact that has not shipped. **If the reservation
did reach a release, the second subject becomes `feat(project)!:` and nothing else changes** — the
direction is permissive, so no input that worked stops working.

### Residual risk

| # | Risk | CWE | Status |
|---|---|---|---|
| R11 | **No atomic repoint exists for a Windows junction.** `mklink /j` refuses an existing path, so delete-then-recreate is the only supported route and a `CreateProcess` inside that window fails | CWE-367 | **Accepted as a ceiling.** Nothing repoints `active` today: the render rewrites it only when the target is wrong, under `lock_scoped`, and the window's failure mode is a lookup miss. It becomes a live defect the day multi-shell repoints `active` at runtime; Option D is the escape hatch |
| R12 | **One more component in an attacker-writable tree** — a link on the PATH path that a writer with access to the home can repoint between two prompts, which every live shell follows immediately | CWE-59 / CWE-426 | **Mitigated by C-079/C-080, residual stated.** Not new in kind — the same writer can overwrite `bin/<name>` today, and `BinEntryStamp` already records the in-place-overwrite residual (R-W4) — but *cheaper*, which is exactly why the gate must read the link rather than only the directory it resolves to |
| R13 | **A Windows junction's target is absolute, so no copy between paths, users or machines survives it** — a copied home names the original tree, which on the same machine may be another user's | CWE-426 | **Healed, not merely detected.** C-079's derived expectation makes a copied junction unequal to `expected(root, shell)` by construction, so C-081 repoints it on the next render and C-080 withholds the entry until then — **for the project tier only.** The global tier's entry is unconditional by C-059: `SessionPath::global_bin` publishes `$OCX_HOME/toolchain/active/bin` with no `active_is_valid` gate, because `owned_prefixes` contains `$OCX_HOME`, so an arm that dropped the entry would make `repair_owned_segments` **delete** the session-PATH registration `ocx self setup` wrote. A copied `$OCX_HOME` on Windows therefore carries the stale junction on `PATH` until the next *global* render heals it. That residual is accepted — `$OCX_HOME` is outside the repository-controlled threat model — but it is the clause this row previously stated too broadly. The stamped alternative is *unsound here* and was struck for it: `state/` copies with the home, so the stale junction and its stamp agree (validation item 48). **Option D — rendering a real `active/` directory on Windows — is rejected**, not deferred: it would make the validity predicate a `cfg` branch no cross-host test can reach, which is the unreachable-red class RUL-10/C-025 already refused for `exposed_names`, and it would fork the tree shape, the goldens and the prune rules for a property the heal already delivers. D stays named only for R11's runtime-repoint case |

### Validation

Continuing § *Validation*'s numbering. Each item states the mutation that must turn it red.

39. **Depth 1 is closed.** Over a lock whose group and tool keys include `default`, `bin`,
    `.gitignore`, `links`, `active`, `shells`, `MSBuild` and `python3.13`: render, assert the depth-1
    entry set equals C-071's set exactly, and that every group renders at `links/<group>` and every
    entry at `links/<group>/<entry>`. **Red:** restore the `Reserved` refusal and watch two rows exit
    78 instead of rendering.
40. **The un-reservation reaches the parse seam too.** `[group.bin]`, `[tools] bin`,
    `[group.ci.tools] bin` and `ocx add --group bin` each exit 0; `a b`, `a/b`, `a\b`, `C:`, `..`,
    `bin.`, `bin ` and a control byte still exit 78 (64 from the command line, RUL-73). **Red:** keep
    `ProjectErrorKind::ReservedGroupName`'s `bin` arm and watch the four positive rows exit 78.
41. **A legacy tree is reported, not deleted.** Seed a home in the old shape (a populated `bin/`, and
    `<group>/<entry>` links at depth 1); render; assert every stale depth-1 directory is `Skipped`
    with a reason naming the home and the remedy, that nothing under it was removed, and that the new
    tree rendered completely beside it. **Red:** make the prune recursive and watch the stale tree
    vanish (RUL-32).
42. **`active` is a link with the derived target.** After a render: `symlink::is_link` is true;
    `read_link` is byte-exactly `shells/default` (POSIX) / `<root>\shells\default` (Windows); two
    consecutive renders leave its inode unchanged. **Red:** canonicalise the value before comparing,
    then render under a symlinked `$OCX_HOME` and watch a correct tree heal itself on every render.
43. **The gate withholds on every `active` that is not the derived one.** Four rows, each asserting
    the `bin`-mode entry is withheld and `PATH` is unchanged: absent; a real directory; repointed
    outside the home; repointed at a sibling `shells/<other>` that exists. **Red, per row:** weaken
    C-080's predicate to `is_link` alone, or to a containment test, and watch rows 3 and 4 emit.
44. **The heal covers every kind, and the copy cases specifically.** One row per C-081 line, each
    asserting the tree is correct *after one render* with no user action: absent → created; wrong
    target → repointed; **a populated real directory (the `cp -rL` outcome) → removed and recreated**;
    a regular file → removed and recreated. Drive the third row from a real `cp -rL` of a rendered
    home, not from a hand-built fixture, so the test observes the tool's behaviour rather than an
    assumption about it. **Red:** use `symlink::update` and observe `InvalidInput` (`symlink.rs:89-91`);
    use `replace_atomic` and observe the rename refusal — each leaves the copied home broken forever.
45. **Both spellings are excluded from the lookup PATH.** With a composed `PATH` carrying the
    *physical* `<root>/shells/default/bin` rather than `<root>/active/bin`, invoking a name the
    composition provides terminates in one hop. **Red:** return only `bin()` from
    `trampoline_lookup_exclusions`, leaving `is_ocx_trampoline` as the sole guard; delete that too and
    observe item 22's fork loop reached from the second spelling.
46. **The legacy session-PATH entry is retired, subtractively.** Per platform: seed the store with
    `<root>/bin` and a foreign segment; run `ocx self setup`; assert `<root>/active/bin` then
    `ocx_install_bin_path` are present in that order, `<root>/bin` is gone, and the foreign segment
    survives byte-exactly. **Red:** drop the `deregister_in` call — and note the red is **not
    reachable on Linux**, which regenerates `ocx.conf` wholesale and self-heals, so a Linux-only run
    of this item is a green that cannot go red.
47. **A copied project heals, and is inert until it does.** Render a project, `cp -rL` the whole
    checkout to a second path, then: (a) open a prompt there and assert **no** `bin`-mode entry is
    emitted — the stamp is keyed by the canonical project directory, so the copy has none, and the
    dereferenced `active/` fails C-080 besides; (b) run `ocx pull` and assert `active` is a link again
    **and every `<group>/<entry>` is reported `Skipped` with the remedy naming it**; then delete those
    directories and assert the next `ocx pull` renders every link. **Red for (b):**
    drop C-082's kind-dispatch and watch the report degrade to a raw `EISDIR` with no remedy.

    > **AMENDMENT (2026-09-08, WP-0).** As first written, (b) asserted "every `<group>/<entry>` a link
    > again" after one render. That contradicts item 49 — a populated `links/<group>/<entry>` is **not**
    > removed; it reports `Skipped` and its contents survive byte-for-byte — and it could never have
    > passed, because a `cp -rL` copy is populated by construction. The conflation is between two
    > different names: `active` is **ocx's own**, so item 44 rightly removes and recreates it even when
    > populated, while `<group>/<entry>` holds a **user's package payload**, which RUL-32 forbids
    > deleting. C-082 makes the refusal *legible* — it does not make it heal (S-002 says so explicitly).
    > Found by WP-0 while implementing C-082, outside its own file set, and applied here.
48. **A copied `$OCX_HOME` heals on Windows, and this is the case a stamped target could not catch.**
    Render the global home, copy `$OCX_HOME` to a second absolute path (carrying `state/` with it, so
    any persisted expectation is copied into agreement), and run `ocx pull` there: assert the junction
    is repointed at the **new** root. **Red:** compare `active` against a value read from the render
    stamp instead of the derived one, and watch the stale absolute junction pass — every command then
    resolving tools out of the original tree, which may belong to another user (CWE-426).
49. **Recursion is bounded to the one tree-owned path.** `<root>/active` as a populated real directory
    is removed recursively; `<root>/links/<group>/<entry>` as a populated real directory is **not** —
    it reports `Skipped` with its remedy and its contents survive byte-for-byte. **Red:** widen the
    recursion to the link publish and watch a dereferenced package copy be deleted (RUL-32).
50. **Ordering, at each interruption point.** Four states, each asserting the prompt withholds and the
    next render converges: `active` present with `shells/default/` absent; `shells/default/` removed
    with `active` intact; the render killed between the trampolines and the stamp; the render killed
    inside the Windows remove-then-create window. **Red:** write the stamp first (C-048) and watch the
    third state report as complete.

### Open question

**One, and only the owner can close it: is multi-shell selection ([#363](https://github.com/ocx-sh/ocx/issues/363),
[#189](https://github.com/ocx-sh/ocx/issues/189)) going to be built?** If yes, B is right and paying
the indirection now, pre-release, is the whole point. If no — or not for several releases — C is the
same win for less, and Block 2 should be struck. This addendum is written so that answer costs one
edit either way.

### Constitution check

`.claude/rules/arch-principles.md`, re-verified against the changed files: **no deviation.**
`file_structure` still imports no `project` — `toolchain_store.rs` reaches only `crate::cli` and
`crate::utility::fs` (`:91-94`) — and the new accessors add no import in either direction. The
`package_manager → project` direction and `activation.rs`'s crate-root position are untouched. The
`ToolchainStore`-forwards-to-one-`ToolchainHome` rule (D-V14) is preserved by C-072's requirement that
the store forward the two new accessors like every other.

## Links

- Predecessor, amended here: [`adr_project_toolchain_links.md`](./adr_project_toolchain_links.md)
- Companion design record: [`system_design_toolchain_activation.md`](./system_design_toolchain_activation.md)
- Research: [`research_toolchain_activation_competitive.md`](./research_toolchain_activation_competitive.md), [`research_toolchain_activation_shell_session.md`](./research_toolchain_activation_shell_session.md), [`research_toolchain_activation_security.md`](./research_toolchain_activation_security.md)
- Related records: [`adr_shell_env_overhaul.md`](./adr_shell_env_overhaul.md), [`adr_declared_binaries_metadata.md`](./adr_declared_binaries_metadata.md), [`adr_lazy_package_loading.md`](./adr_lazy_package_loading.md), [`adr_windows_exe_shim.md`](./adr_windows_exe_shim.md), [`adr_self_setup.md`](./adr_self_setup.md), [`adr_two_env_composition.md`](./adr_two_env_composition.md), [`handshake_toolchain_cli.md`](./handshake_toolchain_cli.md)
- Issues: [ocx-sh/ocx#359](https://github.com/ocx-sh/ocx/issues/359), [ocx-sh/ocx#189](https://github.com/ocx-sh/ocx/issues/189), [ocx-sh/ocx#170](https://github.com/ocx-sh/ocx/issues/170), [ocx-sh/ocx#193](https://github.com/ocx-sh/ocx/issues/193)
- External: [mise — Shims](https://mise.jdx.dev/dev-tools/shims.html), [mise — IDE Integration](https://mise.jdx.dev/ide-integration.html), [mise GHSA-436v-8fw5-4mj8](https://github.com/jdx/mise/security/advisories/GHSA-436v-8fw5-4mj8), [mise v2026.3.18](https://newreleases.io/project/github/jdx/mise/release/v2026.3.18), [rustup Concepts](https://rust-lang.github.io/rustup/concepts/index.html), [rust-lang/rustup#261](https://github.com/rust-lang/rustup/issues/261), [rust-lang/rustup#4224](https://github.com/rust-lang/rustup/issues/4224), [ScoopInstaller/Shim](https://github.com/ScoopInstaller/Shim/blob/main/README.md), [pixi trampolines](https://pixi.prefix.dev/latest/global_tools/trampolines/), [prefix-dev/pixi#2462](https://github.com/prefix-dev/pixi/issues/2462), [winget Links directory](https://github.com/microsoft/winget-cli/discussions/5720), [safedep — npm Bin Entry Harvesting](https://safedep.io/google-dep-confusion-bin-harvesting/), [environment.d(5)](https://man7.org/linux/man-pages/man5/environment.d.5.html), [WM_SETTINGCHANGE](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-settingchange), [launchd.info](https://www.launchd.info/), [Flatpak sandbox](https://github.com/flatpak/flatpak/wiki/Sandbox), [per-user environment deployment](https://cdm.iamcloud.info/docs/Content/Configuration/EV_DeployingEnvironmentVariablesMI.htm)

---

## Changelog

| Date | Change |
|---|---|
| 2026-09-04 | Initial record. D1–D8 captured from the owner-approved decision brief, structured into component contracts, and stress-tested against the three research axes and the current tree. Three open questions raised against settled decisions. |
| 2026-09-05 | **Review round 1 applied** (spec, quality, security, SOTA). Blocks: trampoline body moved to a single-quoted concatenation plus a new group-name/`[tools]`-key charset validator; `owned_prefixes` narrowed to the consented in-scope project home with root/system-prefix and ownership refusals on `toolchain-dir`; a render stamp added so `bin` mode cannot emit an unrendered or foreign `bin/`, plus the two-entry ordering rule that keeps a bare `ocx` lookup off a repo-controlled directory; the macOS LaunchAgent gained a composed-value contract (launchd runs no shell); `deregister_session_path` added as a library contract with the three manual removal locations documented. Highs: `ToolchainStore` (global field) split from `ToolchainHome` (project value) and reconciled across all three records; `env` mode never emits the trampoline dir; case folding on every reserved-name check and on case-insensitive-filesystem dedupe; the denylist WARN deleted in favour of hard refusals for `ocx` and five privilege names; the `bin_scan` fallback dropped as YAGNI; `interface_shim_names` refactored to carry ownership; per-format encoding contracts for the three session-PATH writers; the Windows junction "atomic" claim corrected; `toolchain-dir` interaction with the hardcoded IDE recipe stated with `ocx shell state --format json` as the query contract; a no-self-referential-loop validation item for the mise v2026.3.18 hang class. Warns: Option A rescored (87, B still wins by 18) and Option C's security score justified with the privilege argument moved to a Portability NFR row; anchor and citation fixes (`launcher::shim_body`, second producer of `WIRE_SUBCOMMAND`, `env.rs:609-687`, `exec.rs:276-342`); `$OCX_HOME/bin` corrected to `ocx_install_bin_path` throughout and the old Q3 retired as factually resolved; pixi and winget added as prior art; Flatpak/Snap and the absent fleet trigger added to the cannot-promise and residual lists; three migration breaks enumerated with commit subjects. New Q3 raised: `activate` in `ocx.toml` means a project outranks the user. |
| 2026-09-05 | **Cross-model gate applied** (Codex `sol`, one-shot). C1 — the render stamp now fingerprints the sorted `<group>/<entry>` → digest-root pairs as well as `bin/`, and `bin` mode heals the default group's links (lock-only readlink walk, `lock_scoped` repoint, no compose, no metadata read) before emitting; two validation items added for a repointed link with `bin/` preserved and for a branch switch at the same path. C2 — the two global session entries (`ocx_install_bin_path` and `$OCX_HOME/toolchain/bin`) are **always desired and emitted first in every `activate` mode**, reversing round 1's H9, which would have had the first reconcile strip D5's registration; three validation items added for fresh shells and all six mode transitions. C3 — the macOS LaunchAgent became a `/bin/sh -c` **load-time merge** against the then-current PATH instead of a setup-time snapshot, and deregistration is subtractive on all three platforms with `launchctl unsetenv PATH` explicitly forbidden. C4 — `toolchain-dir` must resolve inside `$HOME`/`%USERPROFILE%` or `$OCX_HOME`, refused at parse otherwise; the writable-ancestor residual is stated and the component walk with reparse-point rejection and Windows effective-ACL inspection is deferred; R9 restated. C5 — WP-7 now depends on WP-3 and WP-4, propagated to WP-8/WP-9, with the contract stubs each prerequisite exports tabulated. |
| 2026-09-05 | **Accepted.** Status flipped under the owner's autonomous-mode directive to implement this record. Issues filed: [#413](https://github.com/ocx-sh/ocx/issues/413) `ocx self uninstall`, [#414](https://github.com/ocx-sh/ocx/issues/414) shadow-name warning tier. The D-9 scope growth (`.exec` sidecar, fallible `resolve_command`, `.shimref` producer in WP-5) is taken as priced. |
| 2026-09-05 | **Owner follow-up on the deferred list.** `OCX_LAZY_MODE` rename struck — lazy mode governs the package layer too, so the bare noun is correct. [#359](https://github.com/ocx-sh/ocx/issues/359) moves from *Deferred* to **closed by this ADR** (`activate = "bin"` is the hookless mode its second signal asked for). Composed-env cache gets an owner trigger: follow-up issue only above 10 ms measured re-entry overhead. `ocx self uninstall` and the shadow-name denylist become GitHub issues. **Q4 opened**: trampoline env — package closure (D2 as written) versus the configured toolchain env (owner expectation); recommendation recorded, decision pending. |
| 2026-09-05 | **Owner decisions applied; open questions go to zero.** D-1 the name set is metadata-declared `binaries` ∪ `entrypoints` of the roots **and every interface-admitted dependency**, never a directory scan, with the owner's wording recorded verbatim and D2's "dependency binaries excluded" gloss struck. D-2 the Windows `lazy-mode` floor (`lazy.rs:255-268`) is removed in WP-6 alongside the first `.shimref` producer, so Windows deferred loading ships here with its own acceptance item and commit subject. D-3 `activate` stays an `ocx.toml` key. D-4 the denylist is dropped entirely — no `ShimNameReserved`, no refusal, no warning tier; the shipped `ShimNameShadowsOcx` refusal (`prepare_lazy.rs:307-312`) is relaxed to a debug note in WP-5, flipping `interface_shim_names_refuses_the_literal_ocx_name` (`prepare_lazy.rs:666`), and name squatting is accepted as R4 with the npm bin-harvesting precedent as the revisit trigger. D-5 the handshake §4 reading is confirmed. D-6 naming rule — keys stay bare inside `ocx.toml`, the env floors become `OCX_TOOLCHAIN_ACTIVATE` / `OCX_TOOLCHAIN_PINNED` and the flag becomes `--toolchain-activate`, with `OCX_LAZY_MODE` noted as the untouched pre-existing exception and its rename deferred. D-7 the session-PATH work package ships with the rest. D-8 `ocx self uninstall` stays deferred. |
| 2026-09-05 | **D-9 applied — a trampoline runs in the configured toolchain environment.** *(Owner: "toolchain env is correct.")* D2 rewritten: the body is `unset OCX_GLOBAL OCX_PROJECT` then `exec ocx --project '<abs project root>' exec -- "$(basename "$0")" "$@"` (`--global` for the global home), with the selector baked because `toolchain-dir` puts the home where no `$0` walk can find the project, and the `unset` because `check_global_project_exclusivity` (`app/context.rs:1217-1228`) would otherwise make an exported `OCX_GLOBAL` exit 64 on every project trampoline. **Zero baked flags** — `pinned`, `lazy-mode`, group selection and project `[env]` are read at re-entry through the same ladders `ocx env` uses, so alignment is by shared code path and item 11 is the oracle; the owner's "should it pass `--activate env`/`--pinned`?" is answered **no**, and extensibility is an `ocx.toml` seam that touches no sidecar byte. Consequences applied throughout: the linked/pinned/deferred **sidecar split collapses** to one body per name; Windows gains a **third sidecar** `<stem>.exec` (same five shared read rules, clause = absolute path or the literal `global`, verb `WIRE_SUBCOMMAND_EXEC`, root-flag-first child line, plus a `SetEnvironmentVariableW` strip of both selectors) — the earlier "no new grammar" clause is superseded because `.shim`'s extension *is* its `launcher exec` verb; **D-2's `.shimref` producer is re-anchored** from the trampoline to the Windows shim-slot arm of `prepare_lazy` (WP-5), with WP-6's floor removal conditional on it; **item 22 rewritten** as a contract this work must write — the lookup PATH excludes both trampoline directories and `resolve_command`'s bare-name OS fallback (`env.rs:825-829`) becomes `CommandResolutionError` (65), with `update_check.rs:511` keeping the old behaviour explicitly at its own call site; **item 26's trampoline arm struck** (link targets stay in the fingerprint for the dereference consumers and the heal, not for dispatch); item 33 inverted (`pinned` leaves `bin/` byte-identical and takes effect with no re-render); items 1, 2, 12, 15, 15a, 27, 36 adjusted; items **37** (re-entry overhead — the owner's 10 ms trigger) and **38** (the baked selector is the only selector) added; the staleness matrix's last column re-headed *Trampoline: `ocx exec` re-entry (composing)* and every cell rewritten; DD6's asymmetry, DD7, D-5, R3, R7, the errors table, the NFR rows and the `windows-sys` feature count updated. Q4 closed as **D-9**; Open Questions returns to none. |
| 2026-09-05 | **§ Testing Strategy added** (owner request), centred on staleness. States the convergence invariant once — every lock-reading trigger converges the tree to `render(lock, surface, config)`, additions and deletions, links and trampolines, never partially, stamp written last — and names the four orphan classes so prune is part of heal rather than an afterthought. Adds a mutation-by-trigger matrix (twelve mutation classes against six triggers, composing versus non-composing) whose cells give the on-disk delta and the PATH effect; states the **`bin`-mode stale window** as designed rather than accidental (stamp mismatch emits nothing plus a hint, and the prompt path never prunes) and the **abandoned-tree rule** for a changed `toolchain-dir` (render and prune act only inside the resolved home; a tree at a no-longer-resolved location is never deleted). Adds a six-layer test table folding the existing validation items in by number, and a negative-control table naming the mutation that must red each layer. Validation items 31–36 added for prune exactness, stamp coverage and mtime independence, the `pinned` flip, the abandoned tree, the stale window, and project deletion. Item 16 rewritten — it still asserted the denylist refusals that decision D-4 removed. |
| 2026-09-06 | **A-12 recorded: the global toolchain tier honours `activate`.** The per-prompt hook resolves the ladder over `$OCX_HOME/ocx.toml` through `activation::activate_mode` and composes the global tier only in `env` mode, closing the gap between D-3's promise and the shipping code. The gate sits at the hook, never in `resolve_global_pinned_env`, so `ocx --global env` / `ocx --global exec` — explicit user requests — keep composing under any mode. A malformed global file leaves the file tier absent and still composes. Consequence stated: at the global tier `bin` and `none` produce the same `PATH`, because C-059 keeps both session directories desired in every mode. § B renumbered to D-V1 … D-V40 — the two `D-V27`/`D-V28` collisions become **D-V39** (LaunchAgent `__OCX_TESTING_LAUNCHCTL` seam) and **D-V40** (`environment.d` refusal set). |
| 2026-09-06 | **Item 37 measured and answered — the 10 ms trigger becomes a GATE, and no composed-env cache is built.** The NFR row *Latency — trampoline exec* read "Unmeasured; accepted, escalate on measurement"; it is now measured. [#423](https://github.com/ocx-sh/ocx/issues/423) recorded a 10.046 ms median (8.529-14.290 ms, eight observations) and filed the follow-up the trigger asks for. [#424](https://github.com/ocx-sh/ocx/issues/424)'s store probe — `PackageManager::find` answering an already-stored digest from path arithmetic instead of resolving — brought it to an **8.069 ms median (7.800-8.569 ms, eight observations)**, with the spread collapsing 5.761 -> 0.769 ms. **#423 is therefore closed without the cache**: the budget is met, and an unbuilt cache has no invalidation bug, where a real one is keyed on the lock, the config (including `activate` and `toolchain-dir`), the render stamp, the selected groups, the tier and the platform — a stale-environment surface that fails silently. What ships instead is the *budget as an assertion*: `REENTRY_OWNER_TRIGGER_MS` is a third gate in `_reentry_gates` (`test/bench/shell_latency.py`), so the win cannot regress unobserved. Pinning the budget rather than the mechanism is deliberate — it stays true whether a store probe meets it today or a cache meets it later. **Note for a future reader**: the bench forces `OCX_OFFLINE` on all four series, so #424's ~175 ms index dial was never in this number; what moved was `resolve_top_manifest`'s blob read and JSON parse plus a `refs/blobs` upsert, per tool, per invocation. That store probe is load-bearing for this budget. A slower runner abstains rather than flakes — `_budget_gate` rule 3 returns INCONCLUSIVE when the bare-exec floor scatters wider than the margin. |
| 2026-09-07 | **A-15 recorded: the login stream honours `activate` too, and carries the session directory itself.** A-12 gated the per-prompt emitter; the login stream `ocx self activate` emits at shell start kept composing the global environment in every mode, so `activate = "bin"` was inert for every process that never reaches a prompt — scripts, `ssh host cmd`, git hooks, the `sh` arm. The same resolver now gates both emitters. Separately, that stream prepends `$OCX_HOME/toolchain/bin` unconditionally (behind `ocx_install_bin_path`), so C-059's session directory no longer depends on the OS registration alone. `ocx --global env` / `ocx --global exec` unchanged. |
| 2026-09-07 | **A-16 recorded: the tiers now read project pin ▸ global pin ▸ installed binary.** *(Owner: "i cannot overwrite my ocx version via the global toolchain, but this should work" … "yes dropping 1 is the right call".)* A-2's install-ahead-of-project ground is **withdrawn** — it contradicted D-4, which removed the `ShimNameShadowsOcx` refusal so a toolchain may pin its own `ocx`; the old order left every such pin rendered and unreachable. Its bare-word residual survives, defended by `resolve_command_excluding`'s lookup-copy exclusion and the independent `is_ocx_trampoline` re-check. All three emitters moved in lockstep. The emitted `ocx` wrapper function follows the pin (it shadows `PATH` outright, so the reorder would otherwise be invisible at an interactive prompt); the per-prompt hook body deliberately stays on the installed binary. |
| 2026-09-07 | **Item 37's trigger is asserted above the bare-exec floor — the raw form was unmeetable on macOS.** The 2026-09-06 row above closed with "a slower runner abstains rather than flakes"; the first macOS run of that gate falsified it ([run 34115369610](https://github.com/ocx-sh/ocx/actions/runs/34115369610), `macos-26-arm64`). A trampoline `exec`s a whole ocx, so its overhead contains one bare-exec floor **by construction**, and that runner's floor is 11.242 ms — over the 10 ms trigger on its own, before ocx does any work at all. The run read 20.651 ms and missed by 10.651 ms against 5.406 ms of floor scatter, so `_budget_gate` rule 3 correctly declined to excuse a *resolvable* miss and the gate went red on a state no ocx change of any size could have made green. Abstention protects against noise; a platform tax is not noise, and a gate whose green is unreachable on the platform it runs on has stopped measuring the code. `_reentry_gates` now observes `trampoline_overhead_ms - floor_ms` against `REENTRY_OWNER_TRIGGER_MS` — the same `exec_floor + Δ` form every other C-044 budget takes, and the part a composed-env cache could actually remove; the macOS run reads **9.409 ms** on it. **The NFR row's meaning is unchanged**: the raw overhead and `over_owner_trigger` are still recorded and still carry the owner's escalation — above 10 ms of raw re-entry the composed-env-cache issue is filed — so a green gate beside a set flag is a real state (a slow platform) and is pinned as its own self-check case. Cost: one bare-exec floor of headroom per platform. |
| 2026-09-07 | **Layout addendum: the closed depth-1 tree.** Every user-supplied name moves one level down, so depth 1 becomes a tree-owned set and C-013/C-015's `bin`/`.gitignore` reservation is retired by construction rather than enforced by a validator — the shipped `[group.bin]` refusal is deleted, not deprecated, and the two raw `root().join(<group>)` sites at `render_toolchain.rs:1437` and `:1743` route through an accessor. Four options weighed (do-nothing 97, the owner's `active`+`links/`+`shells/` shape 96, `links/`-only 108, platform-divergent 84). **Decision of record is the owner's shape; the recommendation is `links/`-only**, and the contracts are split so striking Block 2 (C-078…C-082) yields it with no edit to Block 1. Twelve contracts C-071…C-082 and eight validation items 39…46, the load-bearing ones being: the render stamp gains the raw `read_link` value of `active` and the prompt gate checks its target *and* its shape before reading through it (without which a foreign link escapes the very gate the stamp exists to be); the dir→symlink conversion is spelled out because neither `symlink::update` nor `replace_atomic` can perform it; `ocx self setup` retires the stranded `<root>/bin` session entry, which Windows and macOS merge-but-never-subtract while Linux self-heals — so a Linux-only test of that item is a green that cannot go red. `shells/<name>` other than the rendered one is deliberately not scanned; no new delete primitive is introduced, and a legacy tree is `Skipped` with its remedy in the reason. |
| 2026-09-07 (latest) | **Defensive layout folded into the addendum (owner mandate), and the addendum's own first draft corrected.** The tree must be correct from any on-disk state, not only from the state it wrote: an ordinary copy destroys the depth-1 link, because `cp -rL`, Docker `COPY`, most zip extractors and `rsync` without `-l` dereference symlinks, and a Windows junction's absolute target survives no copy at all. **The correction**: `active`'s legal target is now *derived* from the home root and the shell name, not recorded in the render stamp — a copied `$OCX_HOME` carries `state/` with it, so a stamped comparison passes on exactly the state it exists to catch (item 48). One `RenderStamp` field dropped, no wire-format change, and containment stops being a separate test because equality with the derived value *is* containment. C-079/C-080/C-081 rewritten as derive → validate → heal-by-observed-kind, silent at debug for every healable state (a warning on a state reached by copying a directory is a warning on a common benign state); C-082 extends the same kind-dispatch to `<group>/<entry>`, where it fixes a **shipped** defect — a dereferenced copy is unhealable today because `publish_link_within:1564`'s `replace_atomic` rename errors `EISDIR` on a real directory, empty or not (`symlink::update` is *not* on this path; corrected 2026-09-08) — and C-083 fixes the ordering. `remove_dir_all` is carved out for `<root>/active` alone under a rule a reviewer can apply: recursion only on a path no untrusted string contributed to; the link tree keeps RUL-32 in full, and item 49 pins the asymmetry. **Option D rejected** rather than deferred (R13): a `cfg`-branched validity predicate is the unreachable-red class RUL-10/C-025 already refused. Items 47–50 added for the copied project, the copied `$OCX_HOME`, the recursion bound and the four interruption points. C-073 now names the three surfaces the rename falsifies — `configuration.md:1670-1684` and the shipped `'bin' is reserved …` string die with the variant — and refutes the claim that `links`/`shells`/`active` need reserving: a group name is a component of `links/<group>/<entry>`, one level below every tree-own name, so `[group.links]` collides with nothing. The mandate moved the option table's resilience row against B (4 → 3): under C the PATH-facing directory is a real directory already, so none of this class touches it. Totals now A 97, B 91, C 108, D 84. |
| 2026-11-26 | Amended by adr_unified_launcher.md |

## Rationale from code: render_toolchain

`heal_links` widens C-051's original `heal_links(home, lock, groups) -> Result<usize>`
signature on both ends, moved here from the function's doc comment:

- **Return type.** `usize` cannot distinguish "refused, tree never entered" from
  "walked it, nothing was stale" — both are `Ok(0)`. That collision is a
  security defect, not a style choice: a hostile clone that commits
  `.ocx/toolchain` as a symlink gets every *write* refused, then the composer
  reads *through* the same symlink into `PATH` on the strength of the
  indistinguishable `Ok(0)`. `HealOutcome` (`#[must_use]`) fixes every caller,
  present and future, rather than one call site.
- **`groups` as a parameter, not a fixed set.** The bin-mode prompt path passes
  the default group only (cost-bounded, safe because `bin/` exposes only that
  group); a composing emitter passes every group the invocation selected. An
  empty `groups` is a documented vacuous no-op (`Healed(0)`) rather than a
  refusal, because C-070's actual failure mode is a non-empty wrong set, and a
  refusal would put an error on the one path C-051 says never errors.
- **`scope` as an added input.** It is what lets the function run
  `refuse_symlinked_project_path` — a bare `ToolchainHome` cannot tell a
  project's own `.ocx/toolchain` from a configured `toolchain_dir`/global
  home, which is exactly the distinction between an attack and an ordinary
  setup.
- **The first draft's `# Errors` section was wrong and is not restored**: it
  listed lock-acquisition failure as an error, contradicting "a mismatch is
  never an error" (RUL-36). Under the wrong reading, two shells composing at
  once on `ocx env`'s critical path would fail one outright instead of
  degrading — the opposite of this function's design premise.
- **An absent link is created, not skipped (RUL-29).** "Heal" covers three
  states, not two: a link pointing at the wrong digest root is repointed, a
  link pointing at the right one is left alone, and an absent link is
  created. The absent case is not an edge — it is the commonest
  post-`git pull` state, since a lock that gained an entry has no link for
  it until something writes one, and on the composing path (C-070) nothing
  else will before the emit. Skipping it would leave the one purpose C-070
  states — that the composing emitter can trust the link it is about to
  emit — unsatisfied precisely when it matters.

`PackageManager::render_toolchain`, moved here from its doc comment:

- **The stamp is written last**, so a crash mid-render leaves a tree
  detectably incomplete: the prompt gate finds it absent or mismatched and
  withholds the PATH entry rather than exporting a half-written `bin/`
  (`FAULT_AFTER_FIRST_ENTRY_WRITE` makes that reachable in a test). A
  render that skipped entries still stamps — see `RenderReport::stamp_written`.
- **Idempotent**: `render(render(x)) == render(x)`, byte-identical across
  two runs. An already-correct entry is left exactly as it is
  (`RenderOutcome::Unchanged`), never rewritten with fresh bytes, which
  would match in content but not inode and invalidate every stat gate
  downstream.
- **Name collisions never refuse or warn from this function**: last walked
  wins, the losing claim lands on the winner's `NameOwner::shadowed`, and
  the one debug line belongs to `toolchain_names::record_claim`'s collision
  branch — a renderer that emitted its own would log every collision twice.
- **A `<group>/<entry>` link's leaf digest is never an exact key lookup on
  `request.platform`**: it comes from `LockedTool::platforms` via the
  shared `select_best`/`is_compatible` helper, the same rule `heal_links`
  uses — an exact-lookup renderer and a `select_best` heal would otherwise
  disagree on a *compatible but non-identical* key, oscillating a
  `readlink`+rename every invocation and never converging the stamp's
  `link_fingerprint`. No compatible key (`Selection::None`) skips the entry
  silently — a lock legitimately carries tools with no build for this
  platform.
- **The case-fold probe runs once**, against `request.home` after
  `ensure_home_root` creates it, and its answer is handed to `render_with`
  for `fold_case_insensitive` to apply. **A probe that fails is a skip, not
  a boolean default**: the probe writes into the home this call is about to
  render, so inventing an answer would pick silent corruption instead —
  `false` on a case-insensitive host writes two names that are one file;
  `true` on a case-sensitive host silently drops a tool from `bin/`.
- **A write or removal failure is `RenderOutcome::Skipped`, never an
  error**: the render continues and returns `Ok` (exit 0), since a
  read-only checkout is ordinary for a CI container. The same applies to a
  lock timeout, a symlink at the home root or a tree-owned directory
  (warned loudly, not a benign state), an orphan directory the render
  cannot remove, and a home-root creation failure on a checkout with no
  `.ocx/toolchain` yet — an unsound `toolchain_dir` is already refused at
  resolve time (exit 78), so a creation failure after a passing resolve
  carries no further policy content.

`render_with`, the render body, with the two ambient answers made
parameters, has its own arguments, moved here from its doc comment (which
used to carry a "# Preconditions the caller establishes, and this function
assumes" section):

- **Parameters over resolving `case_insensitive`/the fault stage inside.**
  `PackageManager::render_toolchain` resolves both once — the case-fold probe
  and the fault stage — and delegates here, so the Specify phase can drive
  `case_insensitive` both ways and the fault both present and absent on
  either host, with no `cfg!(target_os)` anywhere and **no in-process
  environment write**. That last point is not incidental:
  `ocx_util::env::overrides::EnvLock`'s override table is consulted only by
  `ocx_util::env::var`, never by `std::env::var_os`, so an env-only seam
  would have forced `unsafe { std::env::set_var }` into the test.
- **Free function taking `&FileStructure` rather than a method on
  `PackageManager`.** Per `subsystem-package-manager.md`: only the facade's
  `pub` surface belongs on the shared `impl`, and this makes the store-root
  dependency `RenderRequest` documents — the `ocx` binary a trampoline body
  bakes, and the `projects/` GC ledger it registers into — a parameter
  instead of ambient state.
- **The home-root-creation hoist is a correctness fix, not tidying.** With
  the creation inside this function, the case-fold probe above it ran
  against a home that did not exist yet, failed, and routed a first-ever
  `ocx pull` to the lock-timeout-style skip — a fresh home never rendered.
  Nothing is passed down to carry the hoisted work, because nothing in this
  body reads it; the preconditions are the contract instead.
- **Why the render lock is not acquired inside `render_with`.** Steps 2-4 of
  the module doc's order have already run when this is entered, and none of
  them is repeated here: `request.home`'s root exists, is a real directory
  rather than a symlink, and was created owner-only-write
  (`ensure_home_root`, RUL-33); `.gitignore` is present (C-004); and the
  render lock is held by the caller for the whole of this call (RUL-30). Not
  acquired here because the lock must cover the stamp write too, and a guard
  scoped to the reconcile passes inside this function would leave it
  outside. It is emphatically *not* because the lock covers the home-root
  creation — it does not, and cannot: the lock is taken **after** that
  creation (module doc step 4), since `lock_scoped` keys on the guarded
  directory's file identity and needs the directory to exist first.

`windows_pair_unchanged` compares the sidecar's bytes and the `.exe`'s file
identity, never the `.exe`'s mere existence — moved here from its doc
comment:

- **The existence-only form defeats the ADR's R1 mitigation.** A sidecar
  body is one line — the absolute project root plus `\n` — so it is
  predictable on a CI runner, and a hostile clone shipping a substituted
  `bin/<name>.exe` beside a matching `<name>.exec` would be reported
  `RenderOutcome::Unchanged`, never republished, and would land in `landed`
  — where `fingerprint_bin` stamps it and the prompt gate then blesses an
  attacker-authored executable onto `PATH`. The POSIX arm has no such hole:
  it byte-compares the body.
- **The identity is derived through `BinEntryStamp::from_metadata`**, the
  one derivation the stamp itself uses, so the publish-time compare and the
  prompt gate cannot disagree about what "the same file" means.
- **`blob` is `None` only under a dry run**, which must not `ensure()` the
  blob into existence; the predicate then falls back to the weaker
  is-a-regular-file half, which is sound there because a dry run writes no
  stamp and blesses nothing.
- **Not `#[cfg(windows)]`, for the reason `publish_windows_trampoline`
  states at length**: a `cfg`-gated seam puts the property behind a `cfg`
  the CI leg that actually runs never compiles.

`reconcile_links`'s depth-1 prune, moved here from the doc comment:

- **A closed-set comparison against the tree's own names, and nothing
  else.** The lock is deliberately not consulted here — groups are no
  longer depth-1 entries, so a directory named after a locked group is a
  leftover of the pre-`links/` layout and is pruned like any other, not kept
  because the lock happens to mention its name.
- **`TREE_OWN_DEPTH1_NAMES`, never a name derived from an accessor**:
  `Path::file_name` yields the string `"bin"` for `bin()` and for
  `shell_bin()` alike, so a keep-set built that way would keep a legacy
  `bin/` at the root forever and no rename of the accessor could red it.
- **The fold is unconditional, unlike `is_expected`'s**: `LINKS` beside
  `links` is the same directory on a case-insensitive host, and a
  case-sensitive comparison there would report the tree's own directory as
  an orphan and `remove_dir` it.
- **Its mirror consequence is accepted rather than overlooked**: on a
  case-**sensitive** host a committed `LINKS/` or `Active` is a genuinely
  distinct name, and the fold keeps it forever — never reported, never
  removed. Nothing in the tree reads those names, so the residual is
  unread attacker-committed state and not a route
  anywhere; the alternative is a host-dependent comparison that deletes the
  tree's own directory on the other kind of filesystem.

`bin/`'s whole-directory reconcile, moved here from the module doc:

- `bin/` is a whole-directory reconcile — computed name set written, every
  stale name pruned per-file, no completeness marker, no atomic
  directory-level publish (unlike `prepare_lazy`,
  whose shim tree lands by one `rename` behind a `bin/` marker). A
  directory-level publish here would go through
  `move_dir`, whose `remove_dir_all` on the
  destination would hit a live directory a running shell already has on
  `PATH`.

Preceding heading in the module doc, "Everything this module writes stays inside the resolved home": render and prune act only inside `RenderRequest::home`. A tree at a location `ocx` no longer resolves to (a `toolchain_dir` change, a `[managed]` fleet push) is left in place, never deleted: this module has no delete path reaching outside the home it was handed, guarded by the one seam `prune_within`.

The `refs/symlinks/` back-reference render deliberately never takes, moved here from the module doc:

Heading in the doc comment: "No `refs/symlinks/` back-reference, ever".

- A `<group>/<entry>` link is written with
  `symlink::replace_atomic`, never
  through `ReferenceManager`
  — the shipped helper would pin every rendered package forever; see the
  carve-out in
  `toolchain_store`.

`RenderRequest` takes no store-root field, moved here from its doc comment:

- **The store root is a fourth input to a render, deliberately not a field on
  `RenderRequest`**: every trampoline body bakes an absolute `ocx` path via
  `trampoline_ocx_binary`'s ladder — (1)
  `<file structure root>/symlinks/<ocx cli id>/current/content/bin/ocx` when
  absolute and it exists, else (2) [`std::env::current_exe`] under the same
  probe, else (3) the bare name `ocx`. Every golden-tree test must seed rung
  1's file, or the render falls to rung 2 and bakes the test binary's own
  machine-specific path — a body-byte mismatch invisible locally that reds
  only on CI.
- The first half is what makes two consecutive renders idempotent and the
  golden-tree snapshots reachable without a registry. The second half is
  why `RenderOutcome::Unchanged`/`RenderOutcome::Pruned` are *defined*
  by what was already on disk, not by varying this struct.
- Everything one `PackageManager::render_toolchain` call needs, and
  nothing it can re-derive — a borrowed struct rather than eight positional
  parameters, which at the call site would read as two paths, two slices,
  two booleans and a platform.

`RenderRequest::scope` is one field, not three, moved here from its doc comment:

The rest of that doc comment, text unchanged, `[...]` link markup dropped:

**This field carries a path; the stamp is addressed by a 16-hex key.**
`StateStore::set_render_stamp`'s
`RenderStampTarget::Project`
arm is that key, bridged here — and nowhere else — via
`ReferenceManager::name_for_path`.
**`dir` must already be the canonical project directory**
(`project::consent::canonical_project_dir`'s answer, matching what
`ConsentStamp` records): hashing a
non-canonical spelling produces a second `state/projects/<key>/` for
the same project, so the consent stamp and render stamp land under
different keys, `ocx clean` sweeps only one, and a stamp-comparison
gate never matches.

- **One field with three consumers** — the stamp scope, the selector
  [`trampoline_target`] maps every body from, and whether this render
  registers the project in the `projects/` GC ledger — **kept as the
  persisted `RenderStampScope`
  rather than a fourth isomorphic type**, so the tier has one spelling
  instead of three that could drift apart.

`RenderedArtifact` carries plain `String`s, not `OsString`, moved here from its doc comment:

- **An `OsString` here would make every consumer (CLI warn lines, report
  filters, golden snapshots) lossy-convert at display time**, and a
  non-UTF-8 `bin/` entry is inert on the composing side too — it matches no
  `BinaryName` and no group key, so it
  survives as an untouched foreign file, the same as
  [`RenderOutcome::Skipped`] minus the warn line.
- **`Trampoline` is one value per on-disk file, not per exposed name**: on
  Windows a name is two entries, `<name>.exe` and `<name>.exec`. It is a
  plain `String`, not a `BinaryName`, because a hostile clone's committed
  entry (`CON.exe`, `.hidden`, a whitespace-bearing name) fails
  `BinaryName`'s grammar, so a typed variant could construct neither
  `RenderOutcome::Pruned` nor the `Skipped` that reports "could not remove
  it". `Link` uses `String`s for the same reason.
- **`GroupDirectory` is its own variant** because `Link` names only an
  entry *inside* a group: a group directory surviving after every entry was
  pruned would otherwise have no representation for `prune_within` to
  handle. Its `String` is the on-disk directory name exactly as `read_dir`
  yielded it, not a validated component, since the orphans worth naming
  include names `ToolchainHome::entry`'s `validate_component` would refuse.
- **`RootEntry` is a separate variant from `GroupDirectory`**: a group
  directory is `<root>/links/<name>`, this is `<root>/<name>`, and folding
  them would silently delete a `links/`-parented orphan at the root or a
  root name from under `links/`. It is not a group — depth 1 is closed and
  tree-owned, so anything found here is a pre-`links/` leftover, a leaked
  case probe, or a third party's file. A populated one is reported and
  never deleted (`prune_within`'s `remove_dir` is non-recursive, so it
  fails `ENOTEMPTY`); only the leaked probe is ever actually removed.

`RenderReport::stamp_written` — whether the call wrote the render stamp, moved here from its doc comment:

- Written **last**, so `false` beside non-empty `items` is the
  detectably-incomplete state a crash mid-render leaves
  (`FAULT_AFTER_FIRST_ENTRY_WRITE` injects it on demand).
- **The stamp describes the tree as it stands on disk, never the intended
  tree**: a partially-skipped render stamps only what landed, forced by
  `RenderStamp::names` deriving from `bin_fingerprint`'s keys, since
  stamping the intended set on a read-only checkout would mismatch the
  prompt gate's `readdir` forever. Under `RenderRequest::pinned` the link
  pass writes nothing, but the stamp still records the default group's
  links via one `readlink` pass over what is already on disk (the same
  arithmetic `heal_links` uses) — an empty `link_fingerprint` would leave a
  correctly-rendered pinned project permanently un-activatable. A dry run
  writes no stamp, because it wrote no tree.
- Only a dry run and a failed stamp write produce `false` (the latter warns
  and leaves the prompt gate to withhold, the conservative default).
  **`FAULT_AFTER_FIRST_ENTRY_WRITE` is not a third**: it propagates `Err`
  all the way out, so no `RenderReport` is built on that path — the
  crash's evidence is the unwritten stamp beside a non-empty `bin/`, read
  by the prompt gate and asserted by the seam's test.

`toolchain_surface` exists as its own facade method, moved here from its doc comment:

- **Exists because nothing else in `ocx_lib`'s public API yields the merged
  closure `RenderRequest::surface` takes**: `ClosureNode` is nameable, but
  `ComposeRoots::roots` is a
  `Vec<Arc<InstallInfo>>`, `PreparedLazy::closure`
  is one deferred tool's closure, and
  `InspectClosure::nodes` is per-package
  from a different walk — without this method `ocx_cli` could name every
  other [`RenderRequest`] field and still not build one.
- **Deliberately not folded into `render_toolchain`**:
  the walk reads metadata and may reach the network, the renderer reads
  neither, and folding it in would put a registry between the golden-tree
  snapshots and the tree they assert on.
- A facade, not a second walker: every root goes through
  `common::walk_closure_nodes`, the
  same walk `ocx package inspect --closure` and
  `prepare_lazy` use.

`prune_within` removes one artifact from inside `home`, and nowhere else —
the module's only delete path — taking a [`ToolchainHome`] rather than a
computed path, moved here from its doc comment:

- Every *write* path in this module has a named, separately-testable seam;
  without this one, "act only inside the resolved home" would be a property
  of the render body rather than of any signature, and the Specify phase
  would have nothing to red. It takes the [`ToolchainHome`] rather than a
  computed path for exactly that reason: the containment is re-derived here,
  from the home the caller was handed, and cannot be smuggled in as an
  already-joined path.
- **The containment check canonicalises; it is not `starts_with`.** Both
  sides are resolved before they are compared — the home root and the
  artifact's computed path — and the refusal fires when the resolved
  artifact is not under the resolved home. A lexical `starts_with` on the
  joined path is the obvious implementation and it is wrong, because three
  committed shapes satisfy it while resolving outside the home:
  - `<project>/.ocx/toolchain` itself committed as a symlink to `$HOME` —
    the shape [`ensure_home_root`] refuses on the write side, and this is
    the same refusal on the delete side, so neither depends on the other
    having run;
  - the trampoline directory committed as a symlink, which makes every
    `bin/<name>` removal land in the link's target directory;
  - `links/`, or a `links/<group>` directory, that is itself a symlink out
    of the home, which does the same for every entry below it.

  Every one of those makes `<home>/…` a prefix of the *spelled* path and of
  nothing that is actually removed. Stating the canonicalisation as a
  contract is what lets a Specify test red it by substituting `starts_with`
  and watching the planted-symlink cases pass.
- **The whole-`<group>/` orphan, and what is never done to it.** This is
  where validation item 31's fourth orphan class lands —
  [`RenderedArtifact::GroupDirectory`], the orphan that is a directory
  rather than a file — and the rule is narrow: an **empty** orphan group
  directory is removed with a non-recursive `remove_dir`. **Never
  `remove_dir_all`, under any condition.** A directory under the home is a
  tree this ADR itself calls attacker-controlled, and a recursive delete
  primitive reachable from a hostile `ocx.lock` is not worth the convenience
  of tidying one directory (`move_dir` is banned here for the same reason).
  A group directory **holding a foreign file** therefore fails its
  `remove_dir` with `ENOTEMPTY`, and the caller reports
  [`RenderOutcome::Skipped`] naming the path — the foreign file survives,
  which is the correct outcome: the render did not put it there and cannot
  know what it is. A group directory whose name
  `ToolchainHome::entry`'s
  `validate_component` would refuse — a `:` on Windows, a trailing dot, a
  control byte — is **never removed**: it cannot be addressed through the
  home's own grammar, and a raw join around that grammar is precisely the
  bypass the type signposts against. It is reported `Skipped` with the
  refusal as its reason, so a hostile clone's committed `bin./` shows up in
  the report instead of vanishing from it.
- **A `<group>/<entry>` is removed only when it is a link.**
  [`RenderedArtifact::Link`] is removed with
  [`ocx_util::fs::symlink::remove`], which on Unix is
  `std::fs::remove_file` — it would take a foreign file at that name as
  happily as a link. A name that is not a symlink is therefore refused here,
  for both sweeps at once, and reported [`RenderOutcome::Skipped`]: ocx
  removes what it wrote, and the dereferenced package copy survives
  byte-for-byte.
- **No arm of this `match` deletes a regular file ocx did not write.** The
  rule above is the *function's*, not that one variant's. A
  [`RenderedArtifact::GroupDirectory`] or [`RenderedArtifact::RootEntry`]
  that is neither a symlink nor a directory earns the same
  [`refuse_not_a_link`] refusal — a regular file at `<home>/<name>` or
  `<home>/links/<name>` survives byte-for-byte and is named, rather than
  being deleted on an ordinary `ocx pull` by a report (`Pruned`) that
  carries no warn line. The one exception is the probe file this module
  itself writes and [`is_leaked_case_probe`] recognises by name.
- **The home root's own entries, which are not groups.**
  [`RenderedArtifact::RootEntry`] takes the same non-recursive treatment,
  for a different reason: depth 1 is closed and tree-owned, so a name there
  is a leftover of the pre-`links/` layout, a leaked case probe, or
  something a third party put there. A **populated** one — a legacy `bin/`
  holding trampolines, a legacy `<group>/` holding links — fails
  `remove_dir` with `ENOTEMPTY` and is reported `Skipped`, on **every**
  render, with the contents byte-for-byte intact. A name that is **not a
  directory at all** — a foreign regular file, a FIFO — gets the same
  answer for the reason above, and only a leaked case probe is removed:
  reported with its remedy, never deleted, whatever kind it is. **Depth 1
  gets no child sweep**, unlike a departed `links/<group>` (see
  [`reconcile_links`]): the renderer publishes nothing under a depth-1 name
  in this layout, so its children are not links ocx wrote but a
  pre-`links/` leftover or a third party's files, and sweeping them would
  be a delete primitive over children ocx cannot vouch for.

`publish_windows_trampoline`'s write is every new-byte Windows write in the
renderer — the `.exec` sidecar in particular — and is this function's own
scope. It follows the shipped `launcher::generate::write_shim_exe_then_sidecar`
in mechanism — `ShimBinStore::ensure` publishes the content-addressed blob
once, then `hardlink::create` links it, so
`<name>.exe` is byte-identical to the blob by construction and the
Authenticode verbatim-copy property survives; a cross-device store surfaces as
`CrossesDevices` and propagates, with no copy fallback. The sidecar lands
first, and that inverts the precedent. Moved here from its doc comment:

- **Ordering postcondition — the only recoverable partial state this function
  can leave is `.exec`-present / `.exe`-absent, never the reverse.** The two
  writes are sequenced for that reason, not merely for convenience.
- **The shipped precedent for a similar pair orders them the other way, and
  states why: it sequences the link before the sidecar so the only
  recoverable partial state on a mid-generate fault is `.exe`-present /
  `.shim`-absent, recoverable by re-running `generate()`, never the reverse —
  a `.shim` without its `.exe` is the worse state. That rationale does not
  transfer, because its premise is false here.** It holds for `prepare_lazy`'s
  `entrypoints/` tree, which is staged and then published by one `rename`
  behind a marker — nobody's `PATH` contains it while it is half-written, so
  an `.exe`-without-`.shim` window is never observed and the recoverability
  argument is the only one left.
- **`bin/` is the opposite case**, and it is the reason this module reconciles
  per-file instead of publishing a directory at all: it is a live directory a
  running shell already has on `PATH`. There, `.exe`-present / `.exec`-absent
  is directly observable and actively harmful — `which cmake` resolves
  `cmake.exe`, the shim runs, finds no selector sidecar, and fails at
  invocation, which is worse than the `PATH` lookup it replaced. The inverse
  window is inert: `.exec` is on no ordinary `PATHEXT`, so an orphan sidecar
  is a file nothing resolves, and the next render completes the pair.
- **Not `#[cfg(windows)]`, deliberately.** Both writes are cross-platform
  primitives, and a `cfg`-gated seam would put this ordering postcondition —
  the one property here worth a test — behind a `cfg` the CI leg that
  actually runs never compiles, which is the unreachable-red class this
  module's case-fold probe already refuses. Only the caller branches on the
  host.

The module doc's render order, Windows stamping and containment rules, moved here — text unchanged from the doc comment, `[...]` link markup dropped:

Depth 1 is a closed, tree-owned set — the four names above and nothing
else — so the root orphan scan is a closed-set comparison, never
lock-derived. `bin/` has two accessors that must not be confused:
`ToolchainHome::bin()` is the PATH-facing `<root>/active/bin`;
`shell_bin()` is the physical `<root>/shells/<shell>/bin` this module
writes, prunes and stamps through, so a repointed `active` cannot
redirect any of that.

# The order one render runs in

Fixed; each step's position is forced by the one after it:

1. A dry run returns here — every later step writes (`RenderRequest::dry_run`).
2. `refuse_symlinked_home` then `ensure_home_root`, before the
   case-fold probe: the probe writes *into* the home, so probing first
   would make a first-ever `ocx pull` find no home, fail the probe and
   skip forever. Also refuses a symlinked component above the home root
   or at any depth-1 directory.
3. `ToolchainHome::ensure_gitignore`
   only after step 2: it `create_dir_all`s under the ambient umask, so run
   first it would create the root with whatever the umask allows,
   defeating owner-only-write on a fresh `toolchain_dir` root.
4. One `lock_scoped` over the home for the
   whole body, after step 2 because it keys on the guarded directory's
   file identity: two unlocked `ocx pull` runs would interleave writes
   and prunes and race the stamp into a mismatch no later render clears.
   A lock timeout skips the render; it is never an error.
5. The case-fold probe (`filesystem_is_case_insensitive`).
6. `ensure_shell_tree` then `heal_active`, in that order — `active`
   must never publish as a link into a directory that does not exist yet,
   so an interruption leaves `active` absent (a lookup miss) rather than
   a link into nothing.
7. `render_with`, which performs steps 8 and 9 itself at the end of its
   own body, so nothing outside can observe the moment between them.
8. For a project scope, best-effort `projects/` GC ledger registration —
   a swallowed `warn!` on failure, not a `RenderReport` item (the
   ledger is not part of the rendered tree).
9. The stamp, last.

# `bin/` on Windows is two files per name, and both are stamped

A Windows trampoline is `<name>.exe` (a hardlink to the
`ShimBinStore` blob) plus
`<name>.exec`, the sidecar carrying the baked selector and, on its second
line, the absolute `ocx` this render resolved. Both get their own
`bin_fingerprint`
entry keyed by on-disk file name: `RenderStamp::names` is the on-disk
entry set the stamp gate `readdir`s against, so one entry per *name*
instead of per *file* is a permanent Windows mismatch (PATH withheld, the
`ocx pull` hint printed forever). The `.exe` entry's
`file_id` verifies
hardlink identity; the `.exec` entry's `content_hash` verifies the sidecar.

# Why the tree is reconciled and not republished

`bin/` is a whole-directory reconcile, never an atomic directory-level
publish — see `adr_toolchain_activation.md` § Rationale from code:
render_toolchain for why.

`RenderRequest::surface`, `::groups`, `::pinned` and `::dry_run`, moved here from their field docs — text unchanged, `[...]` link markup dropped:

The **default group's** merged multi-root closure — every default-group
root and every interface-admitted dependency of each, concatenated in
root order with each root's own closure in walk order (deps before
dependents, root last). Produced only by `PackageManager::toolchain_surface`.

**The default-group restriction is a contract this bare slice cannot
express**: passing the closure of `-g ci`'s roots compiles, renders
`bin/` for the wrong group, and fails silently, since `bin/` covers
`DEFAULT_GROUP` and nothing else whatever
`Self::groups` holds — asserted by the Specify phase instead of a
newtype (not worth minting for one field, one producer).

Consumed by `exposed_names` under `NotEnumerablePolicy::Skip`,
never a directory scan, so a package with no `binaries` claim gets no
trampolines and one call over the merged slice gives "last walked
wins" a well-defined order. (`surface`)

Which groups get `<group>/<entry>` links, following `pull`'s shipped
`-g` default: bare `ocx pull` passes every group in the lock, `-g`
narrows.

**`bin/` is reconciled only when the default group is selected**:
`DEFAULT_GROUP` ∈ `groups` runs the whole-directory reconcile;
`DEFAULT_GROUP` ∉ `groups` leaves `bin/` entirely untouched (no
writes, no prunes, no `readdir`, `RenderReport::bin_in_scope` is
`false`) — reconciling from an unselected group would force
`Self::surface`'s closure walk to resolve the default group's
metadata and reach the network, so a narrowed `ocx pull -g ci` would
grow a dependency it never asked for. The resulting window where
`bin/` is older than the lock is deliberate: the prompt path only
hints in it, never prunes. (`groups`)

Governs the `<group>/<entry>` links **only**.

**`pinned = true` suppresses the whole link pass — no writes, no
prunes** — rather than reconciling against an empty computed set,
since links are not consulted under `pinned`, never removed by it.
Toggling it takes effect with no re-render: reconciling instead would
make the flip asymmetric (on deletes the tree, off then needs one).

Every trampoline body stays byte-identical either way (a body bakes
only the home selector); no trampoline reads `pinned` at runtime — it
is resolved again at re-entry, from `ocx.toml`. (`pinned`)

Report the delta and write nothing.

**Performs no heal either** — a poisoned link stays present
afterwards; repairing it would report a delta the run already closed.

**"Writes nothing" is exhaustive**: no home root, `.gitignore`, render
lock, `state/projects/<key>/` directory, `projects/` GC ledger entry,
stamp, or case-fold probe file — module doc step 1 returns before
`ensure_home_root` on `dry_run == true`, never inside
`render_with`. **The ledger is included on purpose**: registering it
would make `ocx pull --dry-run` a GC-visible mutation of a store
under `$OCX_HOME`, outside the rendered home, the user asked not to
touch. **The probe is included because it writes into the directory
it judges** — probing the nearest existing ancestor left a
`.ocx-case-probe-<pid>-<nanos>` file on every dry run, and narrowing
to an existing home root still moved that root's `mtime`, a write an
acceptance snapshot observes. So a dry run never probes and predicts
against the unfolded name set: on a case-insensitive host it may
over-report two `Written` case twins where a real render writes one,
because only a real render probes and folds. (`dry_run`)

## Rationale from code: ocx_config

Moved from the doc comments of `ToolchainRoot` and `ToolchainRoot::resolve` in
`crates/ocx_config/src/lib.rs`.

**The funnel, enforced by the type and not by memory.** The inner path is private and
`Self::resolve` is the only constructor — there is no `new`, no `From<PathBuf>`, no public
field and no `Deref`. So, to any module outside `crate`, a value of this type cannot exist
without having been expanded, canonicalised, contained inside `$HOME` or `$OCX_HOME`
component-wise, checked against the system-prefix set, checked against
`$OCX_HOME/toolchain`, confirmed to be a directory as far as it exists, and checked for
owner-ownership and group/world writability. Whatever tier supplied it.

The qualifier is exact, not defensive: `root` is module-private, so `loader` and every
other descendant module could write the struct literal directly and skip every refusal.
Nothing does. Moving the type to its own module would make the module boundary the funnel
and remove even that; it costs one file and is the upgrade path if a second module ever
needs to hold one of these.

`Self::resolve` reads the `OCX_TOOLCHAIN_DIR` environment variable itself rather than
taking it as a parameter, and resolves `$HOME` / `$OCX_HOME` itself through the shipped
`home_dir` and `default_ocx_root`. So a caller outside `crate` has no way to hand in an
unchecked value for either the input or the containment anchors — which is what makes
`OCX_TOOLCHAIN_DIR=/tmp/x` refuse exactly like the identical `config.toml` value instead of
bypassing the check.

The qualifier carries the same weight as the struct-literal one above, and for the same
reason: `Self::resolve_with_anchors` is module-private, so every descendant module can name
its own anchors. Nothing outside this file does — the seam exists so a test can produce the
two anchor states no process environment can (no home directory at all; a symlinked one).

The one bypass this type cannot close is `Config::toolchain_dir`, which by its mandated
signature hands back a bare `Option<&Path>` that `resolve_toolchain_home` would accept.
That accessor's contract says so in as many words; feeding it to a home resolver is a
review finding, not a compile error.

**What "checked for owner-ownership" means per platform.** On Unix, both halves of the
ownership check run: `st_uid` against `geteuid`, and the mode against `0o020` / `0o002`.
On Windows neither runs. The mode half has nothing to read — permissions are an ACL — and
the owner half needs `GetNamedSecurityInfoW` from `windows-sys`'s
`Win32_Security_Authorization` feature, which is not enabled in this workspace. So on
Windows the guarantee above is containment, the system-location set, directory-ness and a
`checked` path that can be stat'd — the one metadata read runs on every platform, so
`ToolchainRootError::Inaccessible` is reachable there too — and nothing about who owns the
directory. The directory-ness refusal is on the other side of that platform line:
`metadata.is_dir()` needs no platform API, so `ToolchainRootError::NotADirectory` fires
everywhere.

**Resolution on Windows.** The system-location step is complete there: `%SystemRoot%`,
`C:\Program Files`, `C:\Program Files (x86)` and `C:\ProgramData` are checked, through
`windows_system_prefixes` and the injectable `is_system_location_among` — which is what
lets a Linux CI runner exercise the clause, since those directories are a host property no
POSIX machine has. A bare drive root and a UNC share root are covered by the parentless
test, as `C:\` cannot be spelled as a constant.

**Resolution order.** Normalise lexically, then apply the system locations, the
anchor-itself refusal, the `$OCX_HOME/toolchain` exclusion, "no anchor resolved" and
containment — in that order, most specific diagnosis first, and component-wise
(`Path::starts_with`, which is already component-wise; never a string prefix). The
system-location check runs even when containment passed, and ahead of it: an absurd `$HOME`
of `/usr` is exactly the case it is defence in depth for. The two refusing comparisons run
ahead of the fail-closed arm because they hold whether or not the anchor resolves.

## Rationale from code: activation

**Why the session `PATH` puts `install_bin` backmost.** Because a toolchain that pins `ocx` has to be able to win. The toolchain-activation decision removed the
`ShimNameShadowsOcx` refusal so that a project — or the global tier — may
pin its own `ocx`, and an ordering that put the installed binary in front of
both made that pin unreachable by construction: the name rendered, and
nothing could ever resolve it. `ocx` therefore reads the same way as every
other name — project, then global, then the installed binary as the floor.

What used to justify the other order does not survive. A rendered trampoline
bakes an **absolute** `ocx` path (`launcher::generate`'s
`trampoline_ocx_binary`), so it does not resolve `ocx` through `PATH` at all,
and the one remaining bare-name case — a trampoline rendered when both rungs
of that ladder declined — is defended where the resolution actually happens
rather than by ordering: [`resolve_command_excluding`](ocx_config::env) drops
every trampoline directory from its **lookup copy** of `PATH`, and
`is_ocx_trampoline` re-checks the resolved answer independently.

**`activate_mode` — one resolver for both tiers.**

`cli ▸ file ▸ environment ▸ floor`, and this is the **only** site that
resolves it — the site [`Ladder::resolve`](ocx_project::ladder::Ladder::resolve)
names as where its review convention starts being checked. Two halves of that
convention:

- the floor is [`ACTIVATE_FLOOR`](ocx_project::activate::ACTIVATE_FLOOR), passed by
  name, never a re-spelled `ActivateMode::Env`;
- the `cli` tier is `None` **as a statement**, not an omission: there is no
  `--activate` flag by design (C-006/C-042 put the choice in `ocx.toml` and
  `ocx self setup`).

The environment tier is the **weakest**, below the file tier, and is read
through [`ActivateMode::from_env`](ocx_project::activate::ActivateMode::from_env)
so an unrecognised `OCX_TOOLCHAIN_ACTIVATE` warns and falls through to the
floor rather than short-circuiting to it.

Takes the already-deserialized config: the `ocx.toml` parse is C-028's
post-consent step, so this cannot become the thing that reads project bytes
early.

*Both tiers, one ladder.*

Three production call sites across two tiers, and the tier is decided
entirely by *which* `ocx.toml` the caller deserialized:

- the **project** tier — [`project_contribution`], over a consenting
  project's own file, after C-028's consent step;
- the **global** tier — the per-prompt hook
  (`ocx_cli::command::self_group::activate`), over `$OCX_HOME/ocx.toml`,
  which ADR `adr_toolchain_activation.md` D-3 makes the clean-shell case's
  own control;
- **either** tier — `ocx shell state`, over the manifest belonging to the
  scope it reports. It is the command whose product is *"why does my shell
  do nothing"*, so it must answer from the resolver the prompt obeyed and
  never from a second copy of the ladder.

A tier that re-spelled the ladder rather than calling this would be a second
floor no reader of [`ocx_project::activate::ACTIVATE_FLOOR`] can see — the drift
[`ocx_project::activate`]'s module doc warns about.

**`bin_stamp_matches` — the render-stamp gate.**

C-061's stamp gate: does `bin_dir` still hold exactly what `stamp` recorded?

**No compose, no metadata read, no network** — one `readdir` over `bin/` plus
one `fstatat` per entry, and a content hash only for the entries the cheap
comparison already found suspect.

*What "matches" means (RUL-67 — set equality, both directions).*

[`RenderStamp::names`](ocx_store::file_structure::RenderStamp::names) documents itself as *the on-disk entry set*, and this
honours that literally:

- every name the stamp records must be present, **and**
- every name present must be recorded by the stamp.

A one-way lookup over [`RenderStamp::bin_fingerprint`](ocx_store::file_structure::RenderStamp::bin_fingerprint)'s keys passes the
moment every recorded entry matches — which is precisely S-003, where a
hostile clone force-commits an extra `bin/cmake` beside a legitimate tree.
That file would reach `PATH` through the gate built to stop it.

*The stat pair gates the hash; it never substitutes for it.*

`(size, file id)` from [`BinEntryStamp`](ocx_store::file_structure::BinEntryStamp) decides *what to hash*, never *what
to trust*: an entry whose stat pair differs is hashed and compared, an entry
whose stat pair agrees is taken as unchanged. **mtime is not consulted**
(C-003) — it is forgeable and is preserved by an in-place overwrite, so it
reports "unchanged" for exactly the edit the stamp exists to notice. The
accepted residual of the cheap half is on [`BinEntryStamp`](ocx_store::file_structure::BinEntryStamp) itself (R-W4):
a same-name, same-size, same-inode in-place overwrite passes.

A `file_id` of `None` — the platform or filesystem would not report one —
falls through to the content hash rather than guessing.

*Not this function's job.*

The **identity** check — that the stamp's [`RenderStamp::scope`](ocx_store::file_structure::RenderStamp::scope) names this
project and its `home` names this home — belongs to the caller
([`bin_mode_entry`]), which is the level that holds both. Two projects
colliding in the 64 bits of `name_for_path` under one `toolchain_dir` share a
stamp, and this function compares a directory against a stamp it is handed;
it cannot know whose.

*Never an error.*

An unreadable `bin/`, an entry that vanished mid-walk, a name that is not
UTF-8 — every one of them is a **mismatch**, which is the fail-closed answer:
the entry is withheld and `PATH` does not change. A prompt has nothing useful
to do with an `Err` here, and C-061's two negative outcomes ("no stamp" and
"a mismatch") already collapse to one behaviour.

**`bin_mode_entry` — the `bin`-mode arm.**

Sequenced, and the order is the contract:

1. Read the render stamp for this home's tier
   ([`StateStore::render_stamp`](ocx_store::file_structure::StateStore::render_stamp)).
   Absent, unreadable, or at an unrecognised schema version — all of which
   that accessor already reports as absent — yields `Ok(None)`.
2. Check identity before content: the stamp's `home` must be this home and
   its [`RenderStampScope`](ocx_store::file_structure::RenderStampScope) must
   name this canonical project directory (D-V13). Under `toolchain_dir`, two
   projects colliding in `name_for_path`'s 64 bits share one home *and* one
   stamp, and the project half is what tells them apart — without it project
   B's prompt passes over trampolines that bake `--project '<A>'`.
3. Two gates, in order. First C-080: `<home>/active` must be the derived
   link, or the value step 5 returns names whatever a repoint chose — the
   CWE-426 primitive the clause exists to close. Then
   [`bin_stamp_matches`] over the **physical** `<home>/shells/<shell>/bin`,
   never through `active`. Either negative yields `Ok(None)`.
4. Only then, C-062: heal the **default group's** links
   ([`heal_links`](crate::tasks::render_toolchain)) so the
   trampolines the entry is about to expose dereference to the digests the
   lock names. Strictly after the gate, and strictly after consent — the
   caller cannot reach here without a [`ConsentProof`].
5. Return the PATH-facing `<home>/active/bin` — **unless the heal refused
   the tree**, which is one
   more `None`. A refusal means a symlink on the home root, on `bin/`, or on
   a component above them, and the return value of this function goes on
   `PATH`; the repair count is not consulted, only the refusal.

*C-064 — this path never prunes.*

There is no delete here and none may be added. The stale window between a
lock change and the next composing trigger is **designed**: emit nothing,
print one hint, leave the stale trampolines on disk. A prompt that pruned
would be a whole-directory delete inside an attacker-writable tree, running
before every command the user types, with no `--dry-run` in front of it.

*The hint is the caller's.*

Both negative outcomes are one `None`, because C-061 gives them one
behaviour: withhold the entry, say `ocx pull` once, change nothing. The
sentence rides [`Outcome::messages`] rather than `log::debug!` — every
emitted hook redirects this process's stderr to `/dev/null`, so a log line
here is a line nobody reads.

## Rationale from code: launcher trampolines

**The three wire vocabularies (`launcher/body.rs` module).**

Body output is byte-stable per `adr_package_entry_points.md` — every
literal substring is a One-Way Door commitment covered by the golden tests
at the bottom of this file.

Three wire vocabularies live here, one per kind of generated body:

- `launcher exec` + the positional shape `<pkg-root> -- <argv0> [args...]`
  — the launcher an *installed* package's entry points get.
- `launcher shim` + the positional shape `<pinned-id> -- <argv0> [args...]`
  — the shim a *deferred* tool's declared names get, which materializes the
  package on first invocation.
- a **root flag first**, then `exec` — `--project '<abs root>' exec --
  <argv0> [args...]`, or `--global exec -- <argv0> [args...]` — the
  toolchain **trampoline** a rendered `<home>/toolchain/active/bin/<name>` gets
  (`plan_toolchain_activation.md` C-028, C-032). It bakes only the home
  selector: no group, no entry, no digest, no flag beyond the selector.

All three are ABI: presentation flags, self-view selection, and OCX binary
pinning are hidden inside the subcommand, so bodies on disk are decoupled
from future evolutions of those internals.

Windows no longer emits a `.cmd` launcher: the native `.exe` shim
(`crates/ocx_shim`) is the sole Windows launcher and reads a one-line
sidecar to learn what to dispatch — [`shim_sidecar_body`] for a package
root, [`exec_sidecar_body`] for a toolchain home. The shim is the second
producer of every frozen wire string above (the `.sh` bodies are the
first); see `subsystem-package-manager.md` "Wire-ABI canary rule".

*Why every body resolves `argv0` with `${0##*/}`.*

`$(basename "$0")` forks a subshell and performs an **ambient-`PATH`
lookup for `basename` before the `exec` line runs** — on a `PATH` the
launcher itself has not yet composed. `${0##*/}` is POSIX 2.6.2 parameter
expansion: no fork, no lookup, identical output, equally portable across
dash, ash, ksh and bash-as-sh (`plan_toolchain_activation.md` D-V3).
Nothing rewrites launchers already on disk — each tree keeps the old form
until it is regenerated — so the payoff is source-level, taken rather than
knowingly leaving an ambient-`PATH` lookup in shipped code beside the safe
form.

**`unix_trampoline_body`.**

*Shape.*

```sh
#!/bin/sh
*ocx-toolchain-trampoline.*
unset OCX_GLOBAL OCX_PROJECT
__ocx_binary='<abs ocx>'
exec "${OCX_BINARY_PIN:-$__ocx_binary}" --project '<abs root>' exec -- "${0##*/}" "$@"
```

with `--global` (no value token) replacing `--project '<abs root>'` for the
global home.

*The marker is line two, and that is an anchor.*

[`ocx_config::env::TRAMPOLINE_MARKER`] is **imported**, never re-spelled: WP-2
owns the one canonical spelling beside the predicate that consumes it
([`ocx_config::env::is_ocx_trampoline`], D-V12). That predicate matches it as
**exactly the second line**, compared whole — not "somewhere in the head" —
so line two is a position this body must hit, not a budget it must stay
under. Emit the marker on line three and C-069 is disarmed for *every*
trampoline, at any checkout depth.

The read is additionally bounded to the first
[`ocx_config::env::TRAMPOLINE_PROBE_BYTES`] bytes, which the anchor already
satisfies here: line one is a fixed 9-byte shebang, so line two always
starts at byte 10, whatever the baked root's length. The bound bites only in
the other direction — it is why the marker may not be moved *after* the
baked absolute root, where a deep checkout would push it past the window
while every shallow-`tmp_path` test stayed green.

*The `unset` (S-009).*

`OCX_GLOBAL` and `OCX_PROJECT` are cleared before the `exec` because the
baked selector is the **only** selector. Without the `unset`, one exported
`OCX_GLOBAL=1` in the caller's environment makes every trampoline on that
`PATH` exit 64 from `check_global_project_exclusivity`, for flags the user
never typed. The two shipped bodies deliberately carry no `unset`: they bake
no tier selector, so they have nothing to shadow (D-V3).

*Why the absolute `ocx`, and why it is single-quoted.*

R-W12: a project may pin its own `ocx` (ADR D-4 removed the refusal), and in
`bin` mode the interactive shell has `toolchain/active/bin` **prepended** while
carrying no `OCX_BINARY_PIN`. A bare `${OCX_BINARY_PIN:-ocx}` fallback would
then make `/bin/sh` re-resolve the trampoline as itself — an infinite loop
**before any ocx process starts**, which no in-process guard can see
(precedent: [asdf#2166](https://github.com/asdf-vm/asdf/issues/2166)). So
the fallback is the absolute stable install path, as mise and rustup shims
do; `OCX_BINARY_PIN` still overrides it; `None` degrades to the bare name
only when that path does not exist at render time.

**Absoluteness of `ocx_binary` is the caller's to establish, and is not
re-checked here.** The one producer is
[`super::generate::trampoline_ocx_binary`], whose ladder refuses a relative
candidate at every rung before it can reach this argument — the check has to
live there anyway, since it is inseparable from the existence probe that
decides which rung wins. Re-stating it here would be a second gate with no
second input, and the project root's clause below exists only because that
value arrives from `ocx.toml`, not from a probe.

It is assigned through a **single-quoted** shell variable rather than
interpolated into `${OCX_BINARY_PIN:-…}` directly. Inside double quotes the
`:-` *word* is still expanded, so an `$` or a backtick anywhere in
`$OCX_HOME` would be a command substitution running at every trampoline
invocation — and [`LauncherSafeString`] deliberately **admits** `$`,
backtick, `\` and `%`. Assigning under single quotes and expanding
`"${OCX_BINARY_PIN:-$__ocx_binary}"` makes that rejection set sufficient for
*both* baked literals, which is exactly the argument C-030 makes for the
project root.

**`exec_sidecar_body`.**

Produces the body of a Windows `.exec` sidecar — the third sidecar grammar,
read by `crates/ocx_shim` beside a trampoline's `<stem>.exe` (C-031).

Contract: line one holds either the absolute project root or the literal
[`EXEC_SIDECAR_GLOBAL`]; line two, written only when `ocx_binary` resolved,
holds the absolute `ocx.exe` this render found. Each line ends in a single
`\n` (LF), UTF-8 with no BOM.

*The second line is the Windows half of `__ocx_binary` (V-9).*

[`unix_trampoline_body`] has always baked an absolute `ocx` and expanded it
under an overridable pin. Windows had no equivalent, so its shim resolved
the literal `ocx` and spawned with `lpApplicationName = NULL` — a search
that begins at **the directory the calling image loaded from**,
`<home>/toolchain/active/bin` itself. A package claiming the name `ocx` is
admitted by design (ADR D-4 removed `ShimNameShadowsOcx`), so `ocx pull`
renders `bin\ocx.exe` there and every trampoline beside it spawned *that* —
unbounded, and independent of `PATH`.

`None` degrades to the one-line form rather than refusing, which is the
same narrowing POSIX makes: `super::generate::trampoline_ocx_binary`
answers `None` only when the running `ocx` cannot be resolved at all, and
`super::generate`'s rung-ladder doc records that population's
self-resolution loop as accepted. Refusing here would refuse a render POSIX
performs.

A non-absolute candidate degrades the same way instead of being emitted:
the read side refuses a relative second line, so writing one would make
**every** trampoline in the home exit 78 — a hard break where POSIX, which
applies no absoluteness check to its own baked binary, merely misbehaves.

The sidecar carries **no containment**: the home is a project *selector*,
not a package root, so the shim's E3 allow-list has nothing to compare it
against and `ocx` re-resolves it through the ordinary project chain.

**Which `ocx` a trampoline bakes (`trampoline_ocx_binary`).** Two rungs, tried
in order, each a *different* way of knowing where `ocx` lives — and the third
answer is "we do not know".

The install tree comes first: `$OCX_HOME/symlinks/<ocx cli
id>/current/content/bin/ocx`, the same value `ocx self setup`'s private
`ocx_install_bin_path` computes from `SymlinkStore::current` and
`ocx_cli_identifier`, joined with the platform's binary name. Derived from
those two, never spelled as a literal: the identifier carries a test seam
(`__OCX_SELF_IMAGE`) and the symlink layout is the store's to change, so a
hard-coded string would be a second source of truth that drifts silently and
only on the machines where it matters. Preferred over the running binary
because it *floats*: `ocx self update` swaps `current` and every
already-rendered trampoline follows, where a baked `current_exe()` would pin
the version that happened to render it.

The running binary comes second: `std::env::current_exe`, the ocx that is
rendering this trampoline right now. This is the rung for the bare-binary
population: someone who downloaded one `ocx`, never ran `ocx self setup`, and
therefore has no install tree at all. Their `ocx` still has an absolute path,
and baking it is strictly better than emitting a bare name. Same fallback
shape `app::context::try_init` already uses to fill `OCX_BINARY_PIN`.

Each rung is probed rather than trusted. A trampoline that baked a path to a
binary that is not there would fail with a bare `No such file or directory`
from `/bin/sh`, worse than the `PATH` lookup it replaced. Each rung therefore
has to answer two questions before it wins: is the path **absolute** (a
relative one baked into a body that runs from an arbitrary CWD names an
arbitrary file), and does it **exist**? The probe is a single `stat` and it
deliberately does **not** dereference further: `current` is a symlink, so
`try_exists` follows it and answers `false` for a dangling one, which is the
state a half-uninstalled tree is in and the state the next rung is right for.
`current_exe()` gets the same treatment, and needs it: on Linux a
deleted-under-a-running-process binary still yields a path, spelled
`<path> (deleted)`, that names nothing.

`None` does not mean "the user never ran `ocx self setup`"; the running-binary
rung covers that population. `None` is reached only when `current_exe` itself
fails or answers something non-absolute or absent: a platform without the
syscall, a binary unlinked out from under a long-running process, a `/proc`
that is not mounted. There, `unix_trampoline_body` degrades to the bare-name
fallback and the self-resolution loop is accepted, for a population that is
now a rounding error rather than every bare-binary user.

## Amendment 2026-11-03 — render scope of bare `pull`

Amends the "Render and heal triggers" table and the `-g` default sentence under it; the original text stays as the record of the earlier decision.

- Bare `ocx [--global] pull` renders the **default group's** `links/` and leaves the `links/` of every other group untouched. `-g GROUP` selects the groups pulled and rendered, and `-g all` selects every group in the lock. `pull` is the one command whose `-g` narrows the render.
- `ocx {add,remove,lock,update}` still render every group in the lock, because each writes the lock and the render follows the lock, not a selection.
- Consequence: a bare `pull` after `pull -g all` keeps the non-default groups' links; it never prunes them.
