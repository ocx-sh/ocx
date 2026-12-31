# Plan: Shell hook says why a project is not active, and notices when it is fixed

## Status

- State:   done
- Feature-branch: hex/shell-hook-notices
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-31
- Next:    none
- Reviewed: 57627abca5460e42962e6798845fd09a3705ad20
- Finalize: 2026-12-31, result in the pull request
- **Plan:** plan_shell_hook_notices
- **Active phase:** 1 - contract wave, three pipelines, integration
- **Step:** awaiting /finalize
- **Last update:** 2026-12-31 (after 57627abca: chore: only a composed prompt clears the recorded directory (shell output rule))

---

## Overview

**Status:** Approved by the owner on 2026-12-31
**Author:** hex-plan
**Date:** 2026-12-31
**Issue/Ticket:** closes [ocx-sh/ocx#906](https://github.com/ocx-sh/ocx/issues/906)
**Related ADR:** [`adr_shell_env_addenda.md`](./adr_shell_env_addenda.md), A-21 clause 4 and A-50, both amended here by a new addendum
**Related rule:** [`subsystem-cli.md`](../../agentic/rules/subsystem-cli.md) § Cross-Cutting: Shell Startup and Prompt Output

## Objective

```text
                                       today                    after (output proposed)
cd into project, no host build         nothing                  ocx: no 'linux/amd64…' leaf for binding 'shfmt' …
cd into project, tool not installed    nothing                  ocx: shfmt is not installed; run `ocx pull`
cd A, then cd broken                   A's tools stay active    A's tools removed, one line
project breaks while you are in it     env kept, silent         env kept, one line
open terminal in any broken project    some notices print       nothing; the line comes at the second prompt
mv the lock back / package install     noticed after re-cd      noticed at the next prompt
```

## Scope

### In Scope

C-001 to C-007 below, the tests, the ADR addendum, the pages and the rule paragraph.

### Out of Scope

- The "ocx stopped updating this shell" line of a state an older or newer ocx wrote. It still prints at the first
  prompt; it needs its own code in every shell (owner approved a separate issue).
- Tools of the **global** toolchain that are skipped (no host build, not installed). `toolchain_env.rs` is not touched.
- An old `ocx.toml` moved into a directory that had none: that file is not watched, because no project resolved.
- elvish and nushell do not watch files. A fix made in another terminal still needs a `cd` or an `ocx` command there.
- A package that becomes usable without a new install, such as one whose signature is verified later. No stamp moves.
- An `env.nu` written by an older ocx keeps printing before the first prompt until setup or an update rewrites it.
- A `.zshrc` that runs `ocx` through the wrapper uses up the quiet first run.

## Research

N/A. The root cause analysis of the issue settled the cause of each row with a real emitted hook (bash, 0.7.0):

| Finding | Where |
|---|---|
| Every error but a lock error reaches only `log::debug!` | `crates/ocx_cli/src/command/self_group/activate.rs` `execute`, `run_reconcile` |
| Skipped tools are returned in `ComposeRoots::omitted` and never read | `crates/ocx_package_manager/src/activation.rs` `project_entries` |
| A refusal carries the state forward verbatim, another project's layer included | `activation.rs` `announced` |
| `announced` already writes `fp = "refused"` when `fp` is empty, so "not the first prompt, not finished" exists | `activation.rs` `announced` |
| An absent watched file gets no term in the hook gate | `crates/ocx_shell/src/shell/hook.rs` `watch_terms` |
| No package path is watched; every install ends in one `move_dir` | `crates/ocx_package_manager/src/tasks/pull.rs` `move_temp_to_object_store` |

## Component Contracts

Terms: the **first prompt** is a reconcile whose state, after `claim_session`, has an empty `session.fp`. A **refused**
prompt is one whose composition failed. A **checkpoint** is `hook::checkpoint`, or `gate_entry` in the nushell plan.

- **C-001 Every failure prints.** An error from `Context::try_init`, `global_prompt_entries` or `activation::session`
  prints one line on stderr through the refusal path, once per change of text, exit 0, no checkpoint. The line starts
  with `ocx: `, holds no line break, and names the file for a parse error (a TOML error is several lines today: keep
  file, position and reason, drop the source excerpt). The error chain is printed once, without a repeated cause.
  A refused prompt still redefines the gate and records `session.ws` when the watch set changed, or the hook would go on
  watching the files of before the failure. A pending truncation notice is not lost on this path.
  Silent as today: an indeterminate project walk (A-11), and errors of the shell-start stream.
- **C-002 Leaving means leaving.** When `activation::session` fails under `FollowCwd`, and the state's
  `session.project` is not the project the prompt resolved, the recorded project layer is removed, the global layer is
  composed as usual, `session.project` is cleared, and the one refusal line prints without the `+PATH` summary. When it
  is the same project, the layer is kept and the state changes only in its message fields (A-50). A `Pinned` state
  (`ocx shell`) keeps its layer in every case. No recorded project counts as another project, and the next prompt in the
  same broken project prints nothing and changes nothing. A `try_init` or global-tier error is not the project's error and keeps
  everything.
- **C-003 Quiet start.** The first prompt prints zero bytes on stdout and stderr of the terminal in every project state.
  When a line is due there, the environment change and the state are still written, `session.messages_fp` keeps its
  previous value, `session.fp` gets the non-empty "not finished" value, and no checkpoint is emitted, so the second
  prompt runs in full and prints it once. When nothing is due, the first prompt checkpoints as today. The one exception:
  a state too large to be written at all (`StateWrite::value` is `None`) prints at once, because the next prompt could
  not know that a line is owed. nushell reconciles once while it loads `env.nu` and fires `pre_prompt` before it draws the
  first prompt; that first firing after the load does nothing, so the line comes at the second drawn prompt there too.
- **C-004 Missing tools are named.** Tools in `ComposeRoots::omitted` produce one line with their binding names in
  `ocx.toml` order: ``ocx: shfmt is not installed; run `ocx pull` `` and
  ``ocx: shfmt, jq are not installed; run `ocx pull` ``. The other tools are applied. The prompt is a normal success and
  checkpoints. A deferred tool counts only when it is in `omitted`, that is when not even its shim could be prepared
  from local data. The line exists in `activate = "env"` mode of a consented project only, where tools are composed.
- **C-005 Reappearing files count.** In bash, zsh, fish and PowerShell a watched file that was absent when the watch set
  was sampled fires the gate as soon as it exists, whatever its mtime. The run that follows, a refused one included, samples it as present and redefines the
  gate, so it fires once. A path that does not round-trip as text, or that is a dangling symlink when sampled, gets no
  such term: the shells disagree on whether a dangling link exists.
- **C-006 Installs are noticed.** Publishing a package into the package store touches `state/packages.stamp`, after the
  rename. It is a member of the watch set directly after the patch stamp. A package written elsewhere
  (`dest_override`) does not touch it, and a failed touch never fails the install.
- **C-007 `ocx shell state` agrees.** It stays read-only: no shim tree, no launcher, no link is written.
  - `lock_refusal` is also set when the lock has no build, or no single build, for this host, in the words the prompt
    uses. The key and its type do not change; its description says so and drops "exits 65".
  - Tools that are not installed are one entry in `notes`, a new `kind`, with the same words as C-004.
  - Both appear only where the prompt would say them: a consented project in `activate = "env"` mode, plus the lock
    causes `bin` mode has today.
  - Plain text: the verdict is `active: yes` only when the recorded layer is this project's. With another project's
    layer and a refusal it is `active: no` with the reason. With this project's own older layer and a refusal it says
    that the environment is from before the change, with the reason.
  - The fix line names `ocx lock` for a missing or stale lock. For a missing host build it says to pick a version with a
    build for this platform, or to remove the tool.

## User-Experience Scenarios

- **S-001** Open a terminal in a project with a stale lock, press Enter: nothing, then one line, then nothing.
- **S-002** `cd` from a working project into one without a host build: one line at once, `which` no longer finds the first
  project's tools, global tools stay.
- **S-003** In that project, run `ocx lock` after fixing `ocx.toml`: the next prompt applies it, without `cd`.
- **S-004** A tool is not installed; `ocx package install` of it in another terminal: the next prompt here has it.
- **S-005** zsh with powerlevel10k instant prompt in a stale-lock project: no instant-prompt warning.

## Interface changes

::::interface-change[lock_refusal also covers a lock without a build for this host]{#ic-lock-refusal surface=json kind=changed compat=compatible}
The meaning "why the project's `ocx.lock` refuses composition" stays; two more causes are reported under it. No key is
added, renamed or removed. `notes` gains one `kind` for tools that are not installed; `kind` is an open set.

:::example[A project without a build for this host]{#ex-lock-refusal mode=pseudo side=after shape=code}
```json
{
  "lock_refusal": "no 'linux/amd64' leaf for binding 'shfmt' …",
  "notes": [{ "kind": "tools_not_installed", "message": "shfmt is not installed; run `ocx pull`" }]
}
```
:::

:::not-verified
- The exact message text is proposed; the compat gate runs at integration.
:::
::::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| MSG | C-001, C-002, C-003, C-004, C-007; S-001, S-002, S-005 | `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_cli/src/api/data/shell_state.rs`, `crates/ocx_setup/src/shims.rs`, `test/tests/test_toolchain_activate.py`, `test/tests/test_hardening_shells.py`, `test/tests/test_shell_hook.py`, `test/tests/test_pinned_project_vanished.py`, `test/tests/test_toolchain_env.py`, `test/tests/test_shell_reconcile.py`, `test/tests/test_shell_reconcile_edge_cases.py`, `test/tests/test_shell_session.py`, `test/tests/test_shell_activation.py`, `test/tests/test_shell_state_report.py` | 1 | — | | merged |
| FIX | C-005, C-006; S-003, S-004 | `crates/ocx_shell/src/shell/hook.rs`, `crates/ocx_shell/src/shell/reconcile/fingerprint.rs`, `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_package_manager/src/tasks/pull.rs` | 1 | — | | merged |
| DOC | C-001, C-002, C-003, C-004, C-005, C-006, C-007 | `.claude/artifacts/adr_shell_env_addenda.md`, `.claude/artifacts/analysis_shell_env_edge_cases.md`, `agentic/rules/subsystem-cli.md`, `agentic/rules/subsystem-file-structure.md`, `website/src/content/docs/troubleshooting/shell.mdx`, `website/src/content/docs/explanation/shell-integration.mdx`, `website/src/content/docs/explanation/storage.mdx` | 2 | MSG, FIX | | merged |

```mermaid
graph TD
    accTitle: Contract wave, two parallel pipelines, documents, integration
    accDescr: The contract wave commits the failing acceptance tests. MSG and FIX then run in parallel. DOC starts when both are complete, integration follows.
    CW[Contract wave: failing tests]
    subgraph W1["Wave 1, parallel"]
        MSG[MSG messages, removal, state]
        FIX[FIX gate and install stamp]
    end
    subgraph W2["Wave 2"]
        DOC[DOC addendum, pages, rule]
    end
    INT[Integration: goldens, floors, gate, review]
    CW --> MSG & FIX
    MSG & FIX --> DOC
    DOC --> INT
```

**Critical path:** MSG → DOC

**Shippable after wave:** 1 — behaviour and tests are complete; wave 2 is documents only.

**Parallelization justification:** C-001 to C-004 and C-007 change the same two files, so they are steps of one pipeline.

## Implementation Steps

Each step sees its tests fail first, then runs only the tests it touched. Commits use `--no-verify`; the integration gate
checks everything. Rust comments follow `code-docs.md`: no plan or contract ID in a comment or a test name.

### Contract wave

- [x] **Step CW.1:** Write the acceptance tests of every contract
  - Files: `test/tests/test_shell_notices.py`, `test/BUILD.bazel`, `scripts/bazel_gate_proofs.py`
  - Covers: C-001, C-002, C-003, C-004, C-005, C-006, C-007
  - Details: Drive the real emitted hook in bash, zsh and nushell through `test/src/shell_matrix.py` (`which_arm`, `clean_env`,
    `write_project`, `run_lock`, `lock_tool`): `eval` the startup stream with `--hook --interactive --shell-pid $$`, then
    call `__ocx_prompt_hook` per prompt, with a marker on each stream between prompts. One parametrised table of project
    states (healthy, stale lock, missing lock, not consented, no host build, tool not installed, broken `ocx.toml`,
    broken user `config.toml`): zero bytes on both streams through the first prompt, the line exactly once at the
    second, nothing at the third; and `cd` into the same state later prints at once. Then: A to broken B removes A's
    variable and `PATH` entry and keeps the global tier; A broken in place keeps them; a pinned `ocx shell` state keeps
    them; `mv` of a lock with an old mtime is noticed at the next prompt and the prompt after it runs no `ocx`; an install through `ocx package install` in another process is noticed; a healthy project whose lock is moved away,
    then back with its old mtime, recovers; a project that stays broken prints nothing more; nushell, through the real
    `env.nu`, is as quiet as the others up to the first drawn prompt; `ocx --format json shell state` gives the same
    reason and creates no file below `$OCX_HOME`. A healthy project is the positive control of every silent assertion:
    its variable must be set. Mark tests that are red today with nothing; they stay red until MSG and FIX land. Module
    marker `command("shell_state", "self_group/activate")`. Update the module count (254 to 255) and the sums derived
    from it in `scripts/bazel_gate_proofs.py`.
  - Commit subject: `test(cli): what the shell hook prints for a project it cannot activate`

Check: the module collects, and every red test fails on its own assertion, not on its fixture.

### Pipeline steps

#### MSG: messages, removal and shell state

- [x] **Step MSG.1:** Print every failure once, and nothing at the first prompt
  - Files: `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `crates/ocx_setup/src/shims.rs`, `test/tests/test_shell_reconcile.py`, `test/tests/test_shell_reconcile_edge_cases.py`, `test/tests/test_shell_session.py`, `test/tests/test_shell_activation.py`, `test/tests/test_toolchain_activate.py`, `test/tests/test_hardening_shells.py`, `test/tests/test_shell_hook.py`, `test/tests/test_pinned_project_vanished.py`, `test/tests/test_toolchain_env.py`
  - Covers: C-001, C-003
  - Details: `refusal_parts` takes the rendered line instead of a `SessionError`; the arms for `try_init`,
    `global_prompt_entries` and every `SessionError` reach it, on both the shell-code and the nushell plan channel.
    `printable` escapes a line break, so the one-line form is made before it. For the hold, name the `"refused"` literal as
    a constant and add one helper in `activation.rs` that takes the next state and the previous one and leaves the
    message owed; both the refusal and the success path use it. The gate redefinition is still emitted on a held prompt.
    The truncation notice of a held prompt returns at the second one through `truncation_notice(state.truncated, …)`;
    assert it. Existing tests that expect a line at the first prompt now expect it at the second: change the prompt they
    read, never the text they assert. An absence assertion after one prompt, such as
    `test_the_stale_window_closes_at_the_next_pull`, needs a second prompt too or it proves nothing. The refusal path
    emits `hook::redefinition` and `ws` like the success path. In `env.nu`, the load sets one marker variable and the
    closure's first run hides it and returns; the shared plan applier text stays identical in both copies.
  - Commit subject: `fix(cli): the shell hook names every reason a project is not active, and a new terminal prints nothing`
- [x] **Step MSG.2:** Remove the previous project when the new one cannot compose, and name missing tools
  - Files: `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `test/tests/test_shell_reconcile.py`, `test/tests/test_shell_reconcile_edge_cases.py`
  - Covers: C-002, C-004
  - Details: On an error in another project, compose again with the project left out of the composition; that returns the
    global tier alone and the ordinary plan then retires the project layer. No second planner. Compare by project key,
    never by path text. Put the refusal line and the target's
    notices into `outcome.messages` before `next_state`, so `messages_fp` covers them and the line prints once. Leave out
    the summary, redefine the gate, write the "not finished" value and no checkpoint.
    `project_entries` maps `omitted` back to binding names through the `ResolvedTool` list. Unit tests: other project,
    same project, no recorded project, pinned.
  - Commit subject: `fix(cli): entering a project that cannot be activated removes the previous project's tools`
- [x] **Step MSG.3:** Give `ocx shell state` the same answer
  - Files: `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_cli/src/api/data/shell_state.rs`, `test/tests/test_shell_state_report.py`
  - Covers: C-007
  - Details: Never call `compose_roots`: it writes shims and launchers. Put one read-only check in `activation.rs` that
    runs `compose_tool_set` on the lock consent decided on and probes each eager tool through the read that
    `Materialization::LocalOnly` uses (`local_root`), and each deferred tool through the reads `prepare_lazy` does before
    it writes; the words
    of C-004 come from one function both callers use. A new note is a variant of `Note`. The recorded project comes from
    `session.project` and is not serialized. Goldens are red until integration.
  - Commit subject: `fix(cli): shell state gives the reason the prompt gives, and no longer calls another project's tools active`

#### FIX: gate and install stamp

- [x] **Step FIX.1:** Fire the gate when an absent watched file appears
  - Files: `crates/ocx_shell/src/shell/hook.rs`, `crates/ocx_shell/src/shell/reconcile/fingerprint.rs`
  - Covers: C-005
  - Details: `watch_terms` passes a third term, "now exists", used for members absent at sampling; all three callers
    (POSIX, fish, PowerShell). Rewrite the doc comment that says an absent member carries no term, and keep the reason a
    "gone" term on it would fire every prompt. `WatchSet::sample` tells an absent path from a dangling symlink, which gets
    no term. Unit test per arm, one for the dangling link, and one that a second sample drops the term.
  - Commit subject: `fix(cli): the shell hook notices a lock that is moved back into place`
- [x] **Step FIX.2:** Touch a stamp after each install and watch it
  - Files: `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_shell/src/shell/reconcile/fingerprint.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`
  - Covers: C-006
  - Details: `StateStore::packages_stamp()` beside `patch_state_stamp()`, touched with `StateStore::touch` in
    `move_temp_to_object_store` after `move_dir`, only without `dest_override`. Unit tests: moved after the rename, not
    touched with an override, member order in `watch_paths`.
  - Commit subject: `fix(cli): the shell hook picks up a tool installed in another terminal`

#### DOC: addendum, pages and rule

- [x] **Step DOC.1:** Record the decision and close the rule paragraph
  - Files: `.claude/artifacts/adr_shell_env_addenda.md`, `.claude/artifacts/analysis_shell_env_edge_cases.md`, `agentic/rules/subsystem-cli.md`, `agentic/rules/subsystem-file-structure.md`
  - Covers: C-001, C-002, C-003, C-005, C-006
  - Details: Addendum A-53 in the form of A-52: what A-50 keeps (same project) and what changes (another project), the
    second prompt instead of the first in A-21 clause 4 and EC-HOOK-010, the "now exists" term, the install stamp and its
    cost (each open shell runs ocx once after an install). One pointer line at A-21, A-50 and EC-HOOK-010. In the rule,
    replace the "Not met yet" paragraph by the one exception left, the stand-down line; add the stamp row to the file
    structure rule. Edit `agentic/` only; the renders come from `task agentic:check` at integration.
  - Commit subject: `chore: record what the shell hook prints and when it removes a project`
- [x] **Step DOC.2:** Update the two pages
  - Files: `website/src/content/docs/troubleshooting/shell.mdx`, `website/src/content/docs/explanation/shell-integration.mdx`, `website/src/content/docs/explanation/storage.mdx`
  - Covers: C-002, C-003, C-004, C-006
  - Details: The powerlevel10k tip no longer says that notices print at the start. Say in plain words that a new terminal
    prints nothing and the reason comes at the second prompt, that entering a project that cannot be activated removes
    the previous project's tools, and that `ocx shell state` gives the reason at any time. `storage.mdx` lists the stamps of `state/`: add
    `packages.stamp`. No migration prose.
  - Commit subject: `docs(website): when the shell hook prints a reason and which tools stay active`

### Integration and review

1. Regenerate once: `crates/ocx_schema/tests/golden/reports.json`, the `ocx_sdkgen` goldens, the pages under
   `website/src/content/docs/reference/`, the agentic renders and `grimoire.lock`, `test/SUITE_FLOOR`.
2. Gate: `task verify:scoped --force`; in parallel `test/tests/test_shell_*.py` on the freshly built binary, the prompt
   latency gate of `shell-activation.yml` in its local form, and the zsh with powerlevel10k run in the image of
   `test/docker/shells.Dockerfile` (S-005). fish, PowerShell, elvish and nushell run there too.
3. One `/hex-review` over the branch.

## Risks

| Risk | Mitigation |
|---|---|
| [#905](https://github.com/ocx-sh/ocx/pull/905) (draft, conflicting) and the `hex/tool-platform-filter` branch edit the same files | This lands first, they rebase (owner approved) |
| A held first prompt runs ocx a second time | Only when a line is due; the latency gate measures the healthy case |
| The gate fires on every prompt because the shell and the sample disagree on "exists" | A dangling link gets no term, and FIX.1 tests that the term is gone after one run |
| The hook runs when a CI job installs many packages | The stamp only matters to a shell that draws prompts |

## Rollback Plan

Revert the merge. The state keeps its format; `state/packages.stamp` is an unused empty file for an older ocx.
