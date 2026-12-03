# Discussion: Which variables `ocx exec` and a vendored launcher remove from, or write into, the child environment

State: handed-off → plan · Updated: 2026-12-03
Ratified: 2026-12-03 → plan
Confidence: ratified by the owner with an explicit "yes" to the six-part restate on 2026-12-03; the three rulings under Decisions are the owner's, the "no strip flag" row is Claude's and was named as such at the restate. Research vintage 2026-12-03: the codebase file was read from code and tests with nothing run; the prior-art file has unverified cells.
Participants: the owner and Claude; one session, 2026-12-03; source [ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801)

## Intent

The owner, preparing 0.7: less environment magic. A tool started through `ocx exec` or a vendored launcher should not silently lose a variable it needs. The set of variables ocx touches at a spawn should be small and each should have one stated reason. A project whose `ocx.toml` pins another `ocx` version must not end up with broken telemetry or a surprising binary.

## Requirements

Provisional, in prose; the receiving orchestrator assigns IDs.

- `ocx exec` and the vendored launcher stop removing the five credential variables from a child: `OCX_SIGNING_KEY`, `OCX_KEY_PASSWORD`, `OCX_IDENTITY_TOKEN`, `OCX_TELEMETRY_HEADERS`, `OCX_ANNOUNCE_GIT_TOKEN`. They pass through like `OCX_AUTH_*` and `OCX_ANNOUNCE_TOKEN` already do.
- The five stay secret: never recorded in `__OCX_ENV_STATE`, never printed.
- `ocx exec` keeps writing `OCX_BINARY_PIN` on every spawn, pointing at the running binary.
- The vendored launcher stops removing `OCX_BINARY_PIN`. An outer pin passes through unchanged.
- The vendored launcher keeps removing `__OCX_ENV_STATE`. It cannot write a new one, and a kept one would describe values it did not apply.
- `__OCX_ENV_PWD` and `__OCX_ENV_STOOD_DOWN` keep being removed at every spawn.
- After the change the vendored launcher's `unset` list is `__OCX_ENV_STATE`, `__OCX_ENV_PWD`, `__OCX_ENV_STOOD_DOWN`, and it still equals what `ocx exec` removes; a unit test holds the two equal.
- No new flag. A caller who wants a variable kept from one child writes `ocx exec -- env -u NAME <cmd>`.

Resulting table:

| Variable | Before | After |
|---|---|---|
| the five credentials above | removed from every child | passed through |
| `OCX_BINARY_PIN` | set by `ocx exec`; removed by the vendored launcher | set by `ocx exec`; passed by the vendored launcher |
| `__OCX_ENV_STATE` | replaced by `ocx exec`; removed by the vendored launcher | unchanged |
| `__OCX_ENV_PWD`, `__OCX_ENV_STOOD_DOWN` | removed | unchanged |
| `__OCX_LAUNCHER_DEPTH` | carried, `--clean` included | unchanged |
| every other variable | passed | unchanged |

## Decisions

| Decision | Reason | By |
|---|---|---|
| The five credential variables pass to child processes. | The removal protected little: `OCX_AUTH_*`, `OCX_ANNOUNCE_TOKEN`, `GITHUB_TOKEN` and `ACTIONS_ID_TOKEN_*` already pass, and the two exceptions were accidents of the list, not policy (`.claude/rules/subsystem-cli.md:431-432`). It broke nested sign, git announce and telemetry without a message. Tool runners that are not a trust boundary pass credentials (mise, direnv, uv). Counter named once and not taken: `OCX_SIGNING_KEY` with `OCX_KEY_PASSWORD` lets a package tool forge a release offline. | owner, 2026-12-03 ("yes pass them") |
| `OCX_BINARY_PIN` stays. When a project pins another `ocx`, a launcher re-entry runs the running binary, as today. | Package launcher records bake no `ocx` path and exit 78 without the pin (`crates/ocx_shim/src/core.rs:341`). The running binary wrote the state the re-entry reads. | owner, 2026-12-03 |
| The vendored launcher stops removing `OCX_BINARY_PIN`; it still removes `__OCX_ENV_STATE`. | The launcher never reads the pin. Passing it matches `ocx exec` and drops one rule. | owner, 2026-12-03 |
| No opt-in strip flag. | Claude's position, not ruled on: nothing in `cli.json` has such a flag today, and `env -u` inside the child command does it. | Claude |

Facts the decisions rest on, all from `.agents/research/research_exec-child-env-removals-codebase.md`:

- Only one state variable exists, `__OCX_ENV_STATE`. `__OCX_ENV_STOOD_DOWN` holds a state ocx could not decode, so it cannot live inside one. `__OCX_LAUNCHER_DEPTH` must be readable by `ocx_shim`, which links no decoder. `__OCX_CREDENTIAL_HELPER` no longer exists.
- With a project pinning another `ocx`, a bare `ocx` in the child comes from the composed `PATH` and a package launcher re-enters the pinned, running binary. One child can run two versions. Partly inferred.
- A state written by another major is not silent: header honoured, payload ignored, one warning on stderr (`crates/ocx_config/src/exec_state/decode.rs:77-79`).

## Research

- `.agents/research/research_exec-child-env-removals-prior-art.md` (2026-12-03) — prior-art web scan: how comparable runners treat their own credentials, their state variables and self-binary pinning in a child environment. Several cells are unverified; see the file's `negative:` list.
- `.agents/research/research_exec-child-env-removals-codebase.md` (2026-12-03) — codebase recon, read from code and tests, nothing run: every variable written, removed or replaced per spawn path; readers of `OCX_BINARY_PIN`; version skew under a project-pinned `ocx`; why each hook-local variable is separate; what `__OCX_ENV_STATE` carries. Items marked "inferred" in the file were not read directly.

## Related

- [ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801), the issue this decides. [ocx-sh/ocx#784](https://github.com/ocx-sh/ocx/pull/784), which it follows.
- `.agents/discussions/exec-env-model.md`, `.agents/discussions/vendor-exec-alignment.md` (its line 497 still lists the removed `__OCX_CREDENTIAL_HELPER`).
- Code, read: `crates/ocx_package_manager/src/exec_env.rs` (`unforwarded_keys`, `unset_keys`), `crates/ocx_package_manager/src/launcher/direct.rs:78-85`, `crates/ocx_env/src/lib.rs:85` (`Propagation`), `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/vars/tests.rs:316`, `crates/ocx_launch/src/launch.rs:1144` (golden sidecar).
- Expected to move with it, not read in this discussion: `crates/ocx_schema/contract/conformance/spawn/cases.json`, `crates/ocx_sdkgen/templates/rust/spawn.rs` and its goldens, `test/tests/` cases that assert a credential is absent from a child.
- Records to change: `.claude/artifacts/adr_exec_env_model.md`, `.claude/artifacts/adr_otel_telemetry.md` D-3, `.claude/rules/subsystem-cli.md` § "Credential exemption", `website/src/content/docs/reference/environment.md`.
- The sidecar `unset` list is a persisted format read by lockstep consumers of `ocx_launch` (rules_ocx); `task satellite:verify` applies.

## Out of scope

- Any change to what `__OCX_ENV_STATE` carries or to its format.
- Folding `__OCX_ENV_PWD` into the state.
- A new flag on `ocx exec` or the launcher.
- Changing which binary a bare `ocx` in a child resolves to.
- `OCX_AUTH_*` and `OCX_ANNOUNCE_TOKEN`, which already pass.
- Already-generated vendored launchers on disk: they keep their recorded `unset` list until regenerated.

## Open questions

- [NEEDS CLARIFICATION: does `Propagation::Credential` survive as a class once nothing is removed for it?]
  Recommended: merge it into `SecretInput` — both then mean "secret, never recorded, inherited".
- [NEEDS CLARIFICATION: `crates/ocx_launch/src/launch.rs:1144` shows 7 `unset` keys, the launcher writes 9 (`launcher/direct.rs:78-85`). Hand fixture or drift?]
  Recommended: regenerate it from the writer when the list changes.
- [NEEDS CLARIFICATION: do `ocx-mirror`, `setup-ocx` or rules_ocx depend on a credential being absent from a child?]
  Recommended: grep the three before landing; none was searched.
- [NEEDS CLARIFICATION: does the ocx package put `bin/ocx` on the composed `PATH`? It decides which binary a bare nested `ocx` runs.]
  Recommended: check on a built binary; it does not change the decisions.
- Nothing was run on Windows or macOS.

## Verification

- Acceptance test, both spawn paths: a child of `ocx exec` and a child of a vendored launcher each see all five credential variables when the caller set them.
- Acceptance test: a nested `ocx` behind `ocx exec` exports telemetry with its header token; `adr_otel_telemetry.md` D-3 no longer describes a loss.
- Acceptance test: a child of a vendored launcher sees the caller's `OCX_BINARY_PIN` and no `__OCX_ENV_STATE`.
- Unit test: the launcher's `unset` list equals `unset_keys()`, and it holds exactly the three names above.
- State test: none of the five credentials appears in an encoded `__OCX_ENV_STATE`.
- The interface break is carried by the commit subject (`!`), and by a contract ledger entry if a gated document changes.
- `task verify:scoped --force`, then CI and `task satellite:verify`.
