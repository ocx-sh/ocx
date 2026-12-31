# Goal: "Select the OCX version per project and per call"

Source: .agents/discussions/ocx-version-selection.md · Written: 2026-12-30 by /hex-loop
PR: https://github.com/ocx-sh/ocx/pull/905

## Definition of done

- [x] "An installed OCX that cannot parse the rest of `ocx.toml` or `ocx.lock` still reads the version and starts it" — evidence: `ocx_project frozen::frozen_fixtures_are_read` and `test/tests/test_use_version.py::test_future_files_hand_over` (an unknown key, a higher lock version); [verify-basic on Linux](https://github.com/ocx-sh/ocx/actions/runs/53013336086), [verify-deep on macOS and Windows](https://github.com/ocx-sh/ocx/actions/runs/53017184176).
- [x] "The key and the full handover are ready for 0.7.0" — evidence: the feature commit of the PR, the ADR's freeze list with `test/lint/test_frozen_version_fixtures.py`, and the third review (approve, no open block or warning).
- [x] "No endless handover, the flag and the variable given together included" — evidence: the acceptance tests for § Emphasis › Endless handover, one per row, and their passing CI run. Met by `test/tests/test_use_version_endless.py`, green in [verify-basic on Linux](https://github.com/ocx-sh/ocx/actions/runs/53013336086) and [verify-deep on macOS and Windows](https://github.com/ocx-sh/ocx/actions/runs/53017184176).
- [x] "A command line with unknown commands or options reaches the started version unchanged, and that version handles everything else" — evidence: the results of the three checks in § Emphasis › Forwarding, each named with its test file. Met by `test_use_version_arrival.py` (what arrives), `test_use_version_result.py` (what comes back) and `test_use_version_generated.py` (any input), green in the same runs.
- [x] "Every settled decision has an acceptance test" — evidence: a table in the PR that names the test for each bullet of the source's § Decisions and § Verification; a bullet without one states why. Met by the table in the PR text (§ Tests), 42 rows, 40 with a test.
- [ ] PR merge-ready (DONE block only) — evidence: the PR URL, and the
  PR is not a draft.
- [ ] CI green per job (DONE block only) — evidence: every check run on
  the PR head SHA with its conclusion; every skipped job states its
  skip reason (its `if:` or path filter).
  A skip with no reason is not green.
- [ ] Documented verification passed (DONE block only) — evidence: the full
  documented verification result.

## Permissions

Allowed:

- `force-push`: force-push the goal branch, with a lease
- `pr`: create and update its one pull request
- `ready`: mark that pull request ready for review
- `dispatch`: run the documented release-grade workflows
- `agent.config`: change agent config
- `dep.manifest`: change dependencies
- `dep.lock`: change lock files

Stops for the owner:

- merge, trunk push, release, publish, tag
- one-way doors: build, CI and gate files, schemas, licence

## Issue resolution

Every doubt — an ambiguous requirement, a design question, a failure
with an unclear cause — runs this protocol:

1. Delegate the research to a sub-orchestrator.
2. Record question → research → decision in this file or in the PR.
3. Defer only in hard cases — the research ends with no decision, or the
   decision needs an act § Permissions does not allow. Defer to an issue
   when it allows `issues`, else to a § Would-be issues entry; the issue
   link or the entry is the recorded decision.
4. Every doubt not deferred ends in an action.
5. A pre-existing failure that blocks done is in scope and runs this
   protocol.
6. Findings outside this goal's scope become follow-up issues when
   § Permissions allows `issues`, else § Would-be issues entries.
7. Secrets and credential-bearing logs are never written to any committed
   file, commit message, PR text, PR comment or review comment, or issue.
   Security findings are never filed as issues or would-be issues:
   this file records them by reference only — location and class, no
   secret value or exploit detail — and only the DONE block reports them
   in full.

Open questions (the source's § Open questions holds the recommendation for each):

- Is `--[no-]self` the final name of the flag pair on `ocx update`?
- How does the running OCX know that it already is the locked version?
- Which rule holds for several OCX versions that share one `$OCX_HOME`?
- Does OCX name both versions when it rejects a command line?
- What does `--use-version` do beside `ocx self ...` or `--global`?
- What happens when a project has `use-version` and also a tool called `ocx`?
- Not in the source: how is `ocx --new-flag x --use-version 0.9.1 <command>` read? The installed OCX does not know that `x` is the value of `--new-flag`, takes it for the command word, and so misses `--use-version`. The ADR or the plan states the rule before any code.

### Recorded decisions

- 2026-12-30, after `/hex-architect` (`.claude/artifacts/adr_ocx_version_selection.md`, commit `29565d4e5`). Every open question above is answered there under "The remaining open questions of the discussion", each with its researched options. The last one: `x` counts as the command word, and from 0.7.0 on a new root option takes its value only as `--name=value`.
- 2026-12-30, the four points the ADR leaves to the owner run on the ADR's recommendation, because each can still change until 0.7.0 is released: the name `--[no-]self`; a command that only reads the lock exits 65 when `use-version` was edited but not locked; the project's OCX is downloaded before a `required` managed config is enforced; a version outside `requires.ocx` without `required` only warns, as today. The DONE block lists them.
- 2026-12-30, the ADR's five divergences from the ratified text are accepted. Each narrows or completes a decision, and none changes which version runs.
- 2026-12-30, the release gate of freeze item 8 needs edits under `.github/workflows/`, which stop for the owner. The plan keeps it as a step of its own that blocks nothing else.
- 2026-12-30, `hex goal start` was refused, because another loop of this repository was live. Work that stays local went on without it, and remote acts wait until it succeeds.

- 2026-12-31, after the first closing review (commit `fe9511c05`: one block, eleven warnings). All are fixed on this branch, in refinement round 1. Four of them needed a decision. Each runs on the recommendation, because it can still change until 0.7.0 is released, and the DONE block lists it:
  - A value of an `OCX_*` variable that the installed OCX cannot read does not stop the download of the chosen version. Variables that decide trust, network access or a place on disk stay strict. A config file stays strict too, because a config loads whole or not at all. So a later release gives a new ability a new config key, not a new value of an old key.
  - A `use-version` text that the installed OCX cannot parse starts the locked version when `declared` in `[self]` equals it. Without this, no later release could add a form of the value.
  - `ocx shell revoke` hands over like every other command. The error for a version that cannot be started names `OCX_USE_VERSION=none` as the way out.
  - A value of `activate` that the hook cannot read activates nothing and gives one hint. Before, it activated the full environment.

- 2026-12-31, after the second review (fix range `fe9511c05..aa3cb4a89`: no block, eight warnings, five suggestions). All are fixed in refinement round 2. The current state goes out early as a draft pull request, so that the first CI results on Windows and macOS are fixed in the same round. Two points needed a decision:
  - A managed config whose `requires.ocx` the installed OCX does not meet is not used at all for the download, its mirrors included, because a config loads whole or not at all. The ADR's text about it was wrong and is corrected. When the download then fails, the error names the config that was left out.
  - A `use-version` text that the installed OCX cannot parse and that names a hash algorithm starts the locked version only if the locked digest stands in it.

### Would-be issues

- Without a home directory, commands such as `ocx index list` panic with exit 101 (`crates/ocx_store/src/file_structure.rs:68`). Older than this work.
- Three acceptance tests are red on main in some setups: `test_trampoline_exec` (`test_vl07_a_toolchain_launcher_without_a_pin_starts_the_record_ocx_not_the_path`) and `test_index_signature` (`test_an_unsigned_catalog_warns_on_index_update_and_not_on_an_environment_command`) through Bazel, and `test_secret_reference` (`test_a_missing_token_file_fails_the_pull_instead_of_going_anonymous`) in a worktree with a long path.
- The unit test targets of `ocx_shell`, `ocx_sign` and `ocx_package_manager` run their cases one after another and come close to Bazel's limit of 300 seconds. In CI on main, `ocx_shell_test` took 236 and 253 seconds and `ocx_sign_test` 232 and 255. On a slow runner `ocx_shell_test` reached the limit (run 52942065176, first attempt).
- `task scripts:lint` is red on main with nine findings (five missing executable bits, one import order, two unused `noqa`, one `subprocess.run` without `check`). No CI job runs it.
- The recorder of the terminal recordings (`test/recordings`) loses an erase when the first spinner frame arrives as an event of its own. Then `test_record[package-layer-reuse]` is red. Measured under load: 2 of 10 runs on main, 3 of 10 on this branch.
- `ocx self update` cannot be used from a release candidate such as `0.8.0-rc.1`: its version counts as unparseable (`crates/ocx_package_manager/src/tasks/update_check.rs`, `query_installed_version`). Older than this work.
- Two tests failed once without a cause that was found: `test_seeded_branch_fixture_reaches_ahead_and_diverged` (404 from its test git server, then green 7 of 7) and, in main's deep run 52950941212 on Windows, `test_dead_collector_never_changes_outcome[status=503-failing-exit-79]`.
- The owner allowed the edit of `test/taskfile.yml` on 2026-12-31, for step OWN.2: the Linux job of a pull request also builds the second OCX. OWN.1 is dropped, see the last entry.
- 2026-12-31, for the merge of main (`fc7f16853`, cache limits and `ocx cache prune`). The merge itself waits for the owner, because main's commit adds a CI job. How both features work together, each changeable until 0.7.0:
  - A start of another version never prunes the cache. `ocx lock` and `ocx add` prune by the ordinary rule when they fetch an OCX, as they do for a tool.
  - The warning about a cache directory that cannot be used stands once. The installed OCX holds it back during the download, because the started version prints it.
  - Warnings about a single blob of the download come from the installed OCX, once. The started version does not repeat them.
  - A value of `max_age`, `max_size` or `prune_interval` that an OCX cannot read does not stop the config file. A wrong `read_only` does. The ADR text (C-009) is corrected to say so.
  - The skip limits of the three release sets rise by the nine cases that both features add together.
- 2026-12-31, the owner: "You don't need to merge main and you finalize, you can force push to the PR and just rebase on main. And that should be done. Do not prepare any release that's none of your business." So main comes in through a rebase, with its CI job as part of the base. Step OWN.1 (the release check in `.github/workflows/release-readiness.yml`) is dropped.
- 2026-12-31, the deep run of the rebased branch (53017184176) was red on Windows for two tests. The launcher test of this work started a program without `SYSTEMROOT`. The other, `test_ten_pulls_beside_a_prune_loop_all_succeed`, is red the same way on main since `fc7f16853`; no other session has a fix, so it is fixed here as a commit of its own, because it blocks a green CI.

## Loop shape

- Entry point: Run the /hex-architect skill on "Select the OCX version per project and per call, per .agents/discussions/ocx-version-selection.md", then the /hex-plan skill on its ADR.
- Refinement rounds: 2 — counts outer cycles: each review ⇄ execute
  pass is one, and so is every failed repair or retry cycle — a red
  gate's fix pass, an execute or finalize retry, a post-finalize CI fix ⇄
  re-finalize pass. Inner review-fix rounds do not count, and their limit
  is untouched.
  Past `2`, the DONE block reports every remaining criterion `not met`
  and the run stops.
- Ticks: /hex-loop commits nothing. The run creates or switches to
  the branch the pasted prompt names and commits this file first on
  it. A box is ticked only between hex-mode runs, never during one, and
  each tick is committed at once; every tick lands before the final
  /hex-finalize, none after it. The `(DONE block only)` criteria are
  evidenced only in the closing DONE block, never ticked.

## Rules

- Run rules:
  - Code that starts another OCX version or passes arguments on lands only together with its acceptance tests.
  - Each of these tests was seen failing first, against a build without the behaviour or with it broken on purpose. The step report shows that failing run.
  - A test that could hang has a time limit, and a run that reaches it is a failure, never a skip or a retry.

## Emphasis

- A handover prints nothing. A line of its own on `ocx exec` would look like output of the tool that runs.
- The shape of `use-version` and `[self]`, and what is read before the handover, can never change after 0.7.0.
- Owner, 2026-12-30: "take addition caution on well covered accpetance tests here? Especially stuff like no setup infinite if env and cli flags are given and the command line forwarding with unknown commands line options. the latter may should be triple checked that everything else is then still handled by the dispatched cli"

The two lists below are the least that has to be covered. The plan may add rows; it drops none.

### Endless handover

Each test counts the OCX processes that start and compares the count and the version that runs with the expected ones.

- Flag and variable together, with the same and with different versions. The flag wins, and the started version does not hand back to the variable's.
- Every combination of flag (absent, version A, version B, `none`), variable (absent, empty, A, B, `none`), project (none, locked to A, locked to B) and installed version (A, B).
- A version whose tag is not the version it reports (`0.6.8_20261115222333` reports `0.6.8`), and two builds that report the same version with different digests.
- Each value form, in the flag and in the variable: floating tag, exact tag, digest, tag with digest.
- A tool that calls `ocx` again: in the same project, in a second project with another version, and from there back in the first.
- A started version older than 0.7.0, which knows neither the flag nor the variable.
- A start through a project launcher, a package launcher, a plugin and the shell hook, with the variable set.
- A started version that is missing, damaged or not executable ends in one error.

### Forwarding

Three independent checks. None of them replaces another.

1. What arrives: a stand-in OCX records its arguments, working directory, environment and standard input, and the test compares them with what was sent (`write_stub_ocx` in `test/src/launcher_fixtures.py` is a start; it is POSIX only, and Windows needs one too).
2. What comes back: two real builds, where the declared one has a command and an option that the installed one lacks. For those and for every command in the declared version's `cli.json`, stdout, stderr and exit code equal those of a direct start of the declared version.
3. Any input: generated argument lists. The installed OCX removes only `--use-version` and its value ahead of the command word, changes nothing else, and never reports a usage error of its own about the rest.

Cases that checks 1 and 2 contain at least:

- An unknown command, an unknown subcommand of a known command, and an unknown value of a known option.
- An unknown option ahead of the command word and after it, as `--new-flag`, `--new-flag=x`, `--new-flag x` and `-X`, alone and beside `--use-version`, `--project` and `--global`.
- `--use-version` after the command word or after `--` belongs to the started version or to the tool, and arrives unchanged.
- Empty arguments, spaces, quotes, line breaks, `--`, and on Unix bytes that are not UTF-8.
- A command that the installed version has removed, renamed or still has in an older form.
- `ocx` alone, `--help`, `help <command>`, `--version`, `version`, shell completion, and a plugin (`ocx-foo`).
- `--format json` with a usage error: the error document comes from the started version.
- Piped standard input, a terminal, Ctrl-C and a signal sent to the installed OCX alone.

## Context

- Source: `.agents/discussions/ocx-version-selection.md` — its `settled` § Decisions and § Non-goals say how the two requirements are met, § Verification lists the tests.
- Assumptions (not done criteria): the source's § Assumptions, the flag name `--[no-]self` included.
- Research: `.agents/research/research_ocx-version-selection-codebase-recon.md`, `.agents/research/research_ocx-version-selection-prior-art.md`
- Issue: https://github.com/ocx-sh/ocx/issues/897
- Not part of this goal: https://github.com/ocx-sh/ocx/issues/902 (the signature check of locked installs).
