# Discussion: Select the OCX version per project and per call

State: handed-off → architect · Updated: 2026-12-30
Ratified: 2026-12-30 → architect
Settled: 33 settled, 14 tentative, 6 open
Confidence: ratified by the owner with a typed "yes" to the numbered restate on 2026-12-30; the name of the flag pair on `ocx update` was left out of that yes and stays tentative. Research vintage 2026-12-25 (codebase recon, prior art); behaviour of 0.6.8 and of a 0.7.0 canary measured up to 2026-12-29.

## Intent

Source: [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897). A project pins every tool except
OCX itself, so teammates and CI can run different OCX versions on the same `ocx.toml` and `ocx.lock`.

Owner, 2026-12-25: an installed OCX that is too old to read the project toolchain file must still be
able to read this one key, and then dispatch directly to the new version, which can read the project
toolchain.

What a user sees (names agreed on 2026-12-29, output is an example):

```text
# ocx.toml, the key stands above the first table      # ocx.lock, written by OCX
use-version = "0.8"                                   [self]
                                                      declared = "0.8"
[tools]                                               version = "0.8.3"
node = "ocx.sh/nodejs/node:24"                        digest = "sha256:..."

~ $ ocx version                    0.9.1     the installed version
~/app $ ocx version                0.8.3     the version locked by the project
~/app $ ocx exec -- node --version v24.21.0  no extra output from OCX

ocx update                         OCX and the default tools
ocx update --self                  only the project's OCX
ocx update --no-self               the default tools, not OCX
ocx update node                    only node
ocx update --self node             OCX and node
ocx self update                    the OCX installed on this machine, as today

ocx --use-version 0.9.1 package exec nodejs/node:24 -- node --version    one call
ocx --use-version none pull                                              the installed version, once
export OCX_USE_VERSION=0.9.1                                             a shell or a CI job
```

## Non-goals

- [settled · agent] Self-contained project launchers. A launcher that asks `ocx` follows `ocx.lock` on every call; a self-contained one keeps the old tool version after a branch switch until the next `ocx pull`.
- [settled · agent] A minimum version or a range in `ocx.toml`. `requires.ocx` in the managed config stays what it is, a range that only refuses.
- [settled · agent] The signature check of locked installs. It is its own issue, [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902).

## Requirements

- [settled · human] An installed OCX that cannot parse the rest of `ocx.toml` or `ocx.lock` still reads the version and starts it. A check that only refuses is not enough.
- [settled · human] The key and the full handover ship in 0.7.0.

## Decisions

- [settled · human] The version in use is exact. Every other installed version hands over, up and down.
- [settled · human] The declared value may float (`0.8`). `ocx.lock` records what it stands for, and it stays until someone updates.
- [settled · human] A plain `ocx update` moves OCX together with the default tools. `ocx update <tool>` and `-g <group>` leave OCX unchanged. A flag pair updates only OCX, or adds it beside named tools and groups, or leaves it out. Its name is under Assumptions.
- [settled · human] Names: `use-version` in `ocx.toml`, `--use-version` and `OCX_USE_VERSION` for a call, `[self]` in `ocx.lock`. Reason: file, flag and variable share one name as `lazy-mode`, `--lazy-mode` and `OCX_LAZY_MODE` do, and `self` always means OCX itself.
- [settled · human] The order is flag, variable, `ocx.lock`, installed version. A call with the flag leaves the project's own version unchanged, and works without a project.
- [settled · human] The value `none` runs the installed OCX: `--use-version none` for a call, `OCX_USE_VERSION=none` for a shell or CI job. Reason: one setting keeps one name, and the interface rules prescribe `none` for clearing a lower layer (SEAM-02, SEAM-07), as `OCX_TOOLCHAIN_ACTIVATE=none` does. A `NO_` variable was dropped because `NO_` negates on/off switches only (ARGS-VAL-03).
- [settled · agent] An empty `OCX_USE_VERSION` counts as unset. `use-version = "none"` in `ocx.toml` is refused, because leaving the key out says the same.
- [settled · human] The version chosen for a call also applies to every `ocx` that the started tool calls.
- [settled · human] Inside a project every command hands over, except `ocx self ...` and `--global`. The handover therefore runs before argument parsing.
- [settled · human] A tool that calls a bare `ocx` outside the project directory finds the project's version, whose directory is on the tool's `PATH` before the installed one.
- [settled · human] A command downloads the version without asking. The shell hook never downloads.
- [settled · human] The handover prints nothing, because a line on every call looks like output of the tool that runs. A first download shows the same progress as any tool.
- [settled · human] Who may sign OCX is managed in the package index, as for every package. The release identity built into the binary, which the issue proposes, is dropped. OCX gets no exception from the rule for locked installs and relies on [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902).
- [settled · agent] The value is a tag (`0.8`, `0.8.3`, `0.7.0-canary_20261224155959`), a digest (`sha256:...`) or both (`0.8.3@sha256:...`), always of `ocx.sh/ocx/cli`. No other repository can be named. The same forms work in the file, the flag and the variable. With both, the digest decides and the tag is a label; `ocx self setup` compares the two and exits 65 instead, which would break a project when a release is rebuilt. The digest is the one for all platforms, on the first line of `ocx package inspect`; the digest of one platform is refused. All forms have to work in 0.7.0, because 0.7.0 can never learn a form that is added later.
- [settled · agent] `[self]` holds the declared text, the exact version and one digest for all platforms (the image index digest). The digest decides. The shape of `use-version` and `[self]` is frozen from 0.7.0 on, and both are read before the rest of their files.
- [settled · human] The lock block is called `[self]`. Owner, 2026-12-29: "I would go with self", sees no clash. The agent had proposed `[use_version]` and withdrew it: the lock has no other member with that meaning (only `[metadata]` and `[[tool]]`; no ADR, plan or open issue adds one, searched 2026-12-29), and `${self.installPath}` is in package metadata, another file.
- [settled · agent] To keep it that way: in `ocx.toml` and `ocx.lock`, `self` always means OCX. Anything about the project itself gets another name. The three fields of `[self]` never change, new fields may be added, and the read before the handover ignores fields it does not know.
- [settled · agent] The project's version is changed in `ocx.toml`, then `ocx lock` resolves it and leaves unchanged tools as they are (measured with 0.6.8: an unchanged tool keeps its locked digest, `ocx update` moves it). `ocx update --self` moves within the declared value. `--use-version` and `OCX_USE_VERSION` never write `use-version`: `ocx --use-version 0.9.1 update` runs the update with 0.9.1, and the project stays on its declared value. No command writes the key in 0.7.0; one can be added later.
- [settled · human] `lock_version` stays 4. Owner, 2026-12-29: no bump in general.
- [settled · agent] `[self]` is written only when `ocx.toml` has `use-version`, so the lock of every other project does not change. Drift is found by comparing `[self] declared` with the key, and `declaration_hash` does not cover the key. A bump would help nobody: 0.6.8 refuses `use-version` in `ocx.toml` (measured, exit 78), and it refuses `[self]` in a version 4 lock too (measured, exit 78, `unknown field`).
- [settled · agent] The new version writes the lock. `ocx lock` and `ocx update` resolve the OCX version first and hand over; the started version resolves the tools and writes `ocx.lock` in its own format. The same happens when the declared text no longer matches the lock.
- [settled · agent] A project cannot declare a version older than 0.7.0, because that version rejects the key. A single call outside a project can use an older one; the flag is removed from the arguments before the handover.
- [settled · agent] A version that is not installed is refused under `--offline`, naming the version, and never replaced by another one. `--frozen` still downloads a locked version, as it does for tools.
- [settled · agent] A project launcher records the installed OCX, not the project's version, whose path is gone after an update and a clean. When the installed OCX is outside `$OCX_HOME`, the handover passes its path on. `ocx launcher exec` and `ocx launcher shim` do not choose a version by working directory.
- [settled · agent] The shell hook runs as the installed OCX and takes the project part from the project's version when that is installed. Otherwise it prints one hint.
- [settled · agent] `ocx clean` keeps the locked OCX version of every registered project.
- [settled · agent] The installed OCX does not parse a command line it hands over. It passes every argument on unchanged, so commands and flags it does not know reach the project's version, which runs them or reports the error, and which also finds the plugins (`ocx-<name>`). Before the handover it looks only at the arguments ahead of the command word, for `--use-version`, `--project`, `--global` and `-g`, and at whether the command word is `self`. That set is frozen like the key. `-g` after the command word means a group. The check runs before the one for removed spellings and before plugin dispatch in `crates/ocx_cli/src/app.rs`.
- [settled · agent] The guard against endless handover names the version it was started for. A plain marker would block a call into a second project with another version.

## Assumptions

- [tentative · human] The flag pair on `ocx update` is called `--[no-]self`. Owner, 2026-12-29: picked it, but is undecided, "not sure that is really the best, but cannot think of any other". For it: `ocx self update` and `[update] self` use the word for OCX. Against it: six commands (`ocx package exec`, `env`, `deps`, `test`, `ocx patch test`, `ocx patch why`) use `--self` for the package's private view, and FAM-VOC-02 (MUST) wants one meaning per flag name. The repository's check compares value types only and stays green. Checked alternative: `--[no-]ocx`, one meaning, but a tool may be called `ocx`.
- [tentative · recon] The handover is behaviour of the installed binary, so it only works from the first release that contains it. 0.6.8 and older reject the key (measured with 0.6.8: `unknown field`). The workspace is 0.7.0 and unreleased; the latest release is v0.6.8 (2026-12-29).
- [tentative · recon] Below `[tools]`, TOML reads the key as a tool, and 0.6.8 refuses that (`is missing a registry`). The new message should say where the line belongs.
- [tentative · recon] `ocx.toml` and `ocx.lock` refuse unknown keys (`crates/ocx_project/src/config.rs`, `crates/ocx_project/src/lock.rs`), and arguments are parsed before any project read (`crates/ocx_cli/src/app.rs`). A tolerant read of one version key before the typed parse exists for the managed config (`crates/ocx_config/src/document.rs`, `crates/ocx_package/src/requires_gate.rs`).
- [tentative · recon] The value grammar exists for `ocx self setup VERSION` (`crates/ocx_setup/src/version_spec.rs`). Its digest check compares one platform (`crates/ocx_setup/src/bootstrap.rs`, `resolve_pinned_digest`), which does not fit a file shared by several platforms.
- [tentative · recon] Measured with 0.6.8: `ocx package exec ocx.sh/ocx/cli@<image index digest>` runs. Tag `0.7.0-canary_20261224155959` reports `0.7.0-canary+20261224155959`, but tag `0.6.8_20261115222333` reports only `0.6.8`.
- [tentative · recon] Measured: a 0.7.0 canary started by path with 0.6.8 installed gives its tools `OCX_BINARY_PIN` = canary, but a bare `ocx` on `PATH` is 0.6.8, and tools below that bare `ocx` get 0.6.8 as pin.
- [tentative · recon] Only vendored launchers run without OCX. Package, deferred and toolchain launchers start the pin, then the recorded `ocx`, then the one on `PATH` (`crates/ocx_shim/src/core.rs`). A project launcher whose recorded `ocx` is gone fails with exit 74 (measured with the canary). Without an installed OCX under `$OCX_HOME`, a launcher records the running binary (`crates/ocx_package_manager/src/launcher/generate.rs`).
- [tentative · recon] `__OCX_ENV_STATE` has a major version, and the hook stands down on another major (`.claude/artifacts/adr_exec_env_model.md`, C3). The installed OCX has to undo values that the project's version applied.
- [tentative · recon] `ocx clean` keeps everything while a registered project file or lock is unreadable (`crates/ocx_package_manager/src/tasks/clean.rs`). Inferred, not proven: it can collect blobs that only a deferred tool of another launcher generation references.
- [tentative · recon] The live index entry of `ocx.sh/ocx/cli` lists no signers yet, so nothing is checked until it does. Release builds are signed by `.github/workflows/release.yml`, older versions by `.github/workflows/backfill.yml`. Only the newest three canaries stay published.
- [tentative · recon] A tool in `[tools]` may be called `ocx` today. Measured with 0.6.8 and `ocx.sh/ocx/cli:0.6.6`: `ocx exec -- ocx version` gives 0.6.6, `ocx version` gives 0.6.8. Making that tool the project's OCX was weighed and dropped for the separate key.
- [tentative · recon] Go, rustup and Bazelisk switch before they parse arguments. Most switching tools have an opt-out. rustup pairs `rustup self update` with `rustup update --no-self-update`, and devbox has `DEVBOX_USE_VERSION`. No tool found promises that its version key stays readable.
- [tentative · agent] `setup-ocx`, `rules_ocx`, `find_ocx` and the dev container feature stay correct without a change: whatever version they install from 0.7.0 on hands over. Reading the locked version only saves them a download. The effect of `[self]` on their own use of `ocx.lock` is to be tested, not assumed.

## Open questions

- [NEEDS CLARIFICATION: Is `--[no-]self` the final name of the flag pair on `ocx update`?]
  Recommended: yes, with the second meaning recorded as an exception to FAM-VOC-02 — the word already means OCX in `ocx self update`, and no better name was found.
- [NEEDS CLARIFICATION: How does the running OCX know that it already is the locked version?]
  Recommended: by digest when it runs from the store, else by the exact reported version — two builds can report the same number, and a binary outside the store has no package digest.
- [NEEDS CLARIFICATION: Which rule holds for several OCX versions that share one `$OCX_HOME`?]
  Recommended: from 0.7.0 on they read each other's store and shell state, and `ocx clean` keeps what it does not know — `website/src/content/docs/stability.md` allows the layout to change in any release today.
- [NEEDS CLARIFICATION: Does OCX name both versions when it rejects a command line?]
  Recommended: yes, only when OCX itself reports the usage error — it explains an unknown flag without touching the output of tools.
- [NEEDS CLARIFICATION: What does `--use-version` do beside `ocx self ...` or `--global`?]
  Recommended: the flag is refused as a usage error and the variable is ignored — both always run the installed OCX.
- [NEEDS CLARIFICATION: What happens when a project has `use-version` and also a tool called `ocx`?]
  Recommended: the tool stays an ordinary tool and wins on the `PATH` of started tools — the user asked for it by name.

## Verification

- Two builds with different versions drive every case below, one installed and one declared. From 0.7.1 on, the published 0.7.0 is the installed one (`test/src/previous_release.py`).
- An `ocx.toml` with `use-version` and an unknown key, and an `ocx.lock` with `[self]` and a higher `lock_version`, both hand over. The same files without the version fail as today.
- A flag that only the declared version knows reaches it.
- Without `use-version`, 0.7.0 writes a lock that 0.6.8 reads, with `lock_version = 4` and no `[self]`.
- `ocx exec` with the version installed writes 0 bytes of its own to stdout and stderr.
- Committed fixtures of `use-version` and `[self]` are never edited; a change that cannot read them fails a test.
- Every value form resolves as described, in the file, the flag and the variable, and the digest of one platform is refused.
- `ocx update`, the flag pair, a named tool and `-g` move exactly the entries listed above.
- Flag, variable, lock and installed version win in that order, and the switch-off works from the flag and the variable; an inner `ocx` call and a call into a second project run the expected version, and no case loops.
- A version signed by nobody on the list is refused, on an empty `$OCX_HOME` too (needs [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902)).
- `--offline` without the version installed is refused and names it. The shell hook makes no request.
- Project launchers still start after `ocx update --self` and `ocx clean`.
- `setup-ocx`, `rules_ocx`, `find_ocx` and the dev container feature run against a project with `use-version`.
- The time a handover adds to a call is measured and written into the ADR. The issue measured 50 to 60 ms for a nested call on Windows.

## Research

- `.agents/research/research_ocx-version-selection-codebase-recon.md` (2026-12-25)
- `.agents/research/research_ocx-version-selection-prior-art.md` (2026-12-25)

## Related

- [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897), split from [ocx-sh/ocx#895](https://github.com/ocx-sh/ocx/issues/895); [ocx-sh/ocx#896](https://github.com/ocx-sh/ocx/issues/896) adds a key that old versions cannot parse; [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902) is the signature check this feature relies on.
- `.claude/artifacts/adr_patch_config_v2.md` (sections 7.5 and 7.8.4), `.claude/artifacts/adr_self_update_handoff.md`, `.claude/artifacts/adr_exec_env_model.md`, `.claude/artifacts/adr_unified_launcher.md`.
- Surfaces: `ocx.toml`, `ocx.lock`, the root flags, `ocx update` (`crates/ocx_cli/src/command/update.rs`), the environment variables, `website/src/content/docs/reference/project-file.md`.
