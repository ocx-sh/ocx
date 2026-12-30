# Goal: Cache limits, read-only caches and `ocx cache prune`

Source: .claude/artifacts/adr_runner_cache_and_package_data.md · Written: 2026-12-29 by /hex-loop
PR: https://github.com/ocx-sh/ocx/pull/904

## Definition of done

- [x] Durations, sizes and the prune interval are read the same way in every setting and flag, and every value accepted today keeps its meaning (C-001 to C-009) — evidence: the commit, and the tests for accepted and refused values.
- [x] `[cache] max_age`, `max_size` and `prune_interval` limit the cache by last use, and without a limit nothing is removed (C-020 to C-023, C-029, C-031, C-032, C-034) — evidence: the commit, and the tests for removal order, half entries and refused directories.
- [x] `ocx cache prune` has the flags, report, exit codes and error identifiers of the design with its amendment (C-025 to C-027, C-033) — evidence: the commit, the acceptance tests, and the entries in the interface files.
- [x] `[cache] read_only` works, and a cache that cannot be written warns with the real reason (C-030, C-035) — evidence: the commit, and tests on a directory without write permission and on a read-only mount.
- [x] A read error no longer removes a good cache entry, and wrong bytes still do (C-012) — evidence: a regression test that failed before the fix, and the commit.
- [x] Several processes on a local disk are safe: pulls against a prune, two prunes at once, a killed prune, a lock request that hangs (C-024, C-028) — evidence: acceptance tests with real processes, each seen failing once.
- [x] Several machines on one network drive are tested on NFS 4, NFS 3, SMB and NFS with `nolock`, and the guide promises only what passed (C-028, C-036) — evidence: the run of the network drive tests with two clients, and the guide.
- [x] The limits, the flags and the selection are shared parts that a later `ocx clean` can use, and `ocx clean` itself is unchanged (C-037) — evidence: the commit, and the test that the schema shows the flattened keys in `[cache]`.
- [x] The guide and the reference pages cover the limits, read-only caches, network drives and value formats (C-080) — evidence: the commit, and the documentation checks.
- [ ] PR merge-ready (DONE block only) — evidence: the PR URL, and the PR is not a draft.
- [ ] CI green per job (DONE block only) — evidence: every check run on the PR head SHA with its conclusion; every skipped job states its skip reason (its `if:` or path filter). A skip with no reason is not green.
- [ ] Documented verification passed (DONE block only) — evidence: the full documented verification result.

## Permissions

Allowed:

- `force-push`: force-push the goal branch, with a lease
- `pr`: create and update its one pull request
- `ready`: mark that pull request ready for review
- `dispatch`: run the documented release-grade workflows
- `dep.manifest`: change dependencies
- `dep.lock`: change lock files
- `.github/workflows/`: change CI workflows
- `ci.config`: change CI workflows without a decision
- `gate.files`: change task files
- `iface.schema`: change schemas
- `agent.config`: change agent config
- `owner`: "May comment on ocx-sh/ocx issue 50."

Stops for the owner:

- merge, trunk push, release, publish, tag
- one-way doors: build files, licence

## Issue resolution

Every doubt — an ambiguous requirement, a design question, a failure with an unclear cause — runs this protocol:

1. Delegate the research to a sub-orchestrator.
2. Record question → research → decision in this file or in the PR.
3. Defer only in hard cases — the research ends with no decision, or the decision needs an act § Permissions does not allow. Defer to an issue when it allows `issues`, else to a § Would-be issues entry; the issue link or the entry is the recorded decision.
4. Every doubt not deferred ends in an action.
5. A pre-existing failure that blocks done is in scope and runs this protocol.
6. Findings outside this goal's scope become follow-up issues when § Permissions allows `issues`, else § Would-be issues entries.
7. Secrets and credential-bearing logs are never written to any committed file, commit message, PR text, PR comment or review comment, or issue. Security findings are never filed as issues or would-be issues: this file records them by reference only — location and class, no secret value or exploit detail — and only the DONE block reports them in full.

### Would-be issues

**ocx-sh/ocx-mirror: `sync`, `plan` and `bundle` crash on `--format` with the current ocx**

> With `external/ocx` at the head of `ocx-sh/ocx` main, five acceptance tests fail, four of them with "Mismatch between definition and access of `format`. Could not downcast to ocx_console::options::format::FormatMode, need to downcast to ocx_mirror_pipeline::options::OutputFormat". `Cli` flattens the shared `Format` option of `ocx_console`, and `crates/ocx_mirror_pipeline/src/options.rs` defines a second argument with the id `format`. Drop the second definition and read the shared one. The fifth test, `test_pipeline_cascade_reports_then_repairs_the_aliases_a_partial_push_left`, gets exit code 88 from `ocx package cascade repair`; its cause is not studied. The local branch `uno` no longer defines the second argument; whether it passes is not tested. Until then the job `Satellite Contract (ocx-mirror)` in ocx is red, on `main` too (ocx-sh/ocx#851).

### Decisions taken during the run

Each one can be changed later without breaking a user's setup.

| Question | Research | Decision |
| --- | --- | --- |
| When is an entry removed on NFS while a reader still holds its file? | Full drive run on NFS 4.2, NFS 3 and SMB 3.1.1: after the rename no reader finds the entry, but the server keeps the open file. | The rename counts as the removal. What is left in `blobs/.tmp/prune-*` goes with a later prune. A stale file handle means that another machine removed the entry. |
| What happens on SMB to an entry the pruning machine reads itself? | The server refuses the rename. | The entry stays, the report says `failed`, the exit code is 77, and the next prune removes it. |
| What happens on SMB when a job publishes over a file the same machine has open? | The entry can be lost, seen in the drive run. | Accepted: a miss, and the blob is downloaded again. |
| Do two machines with different limits both get their way? | One recorded time serves all machines, so a prune with a looser limit can make the stricter machine skip its own. | The guide says to set the limits on one machine. A record of the applied limits is not added. |
| Is a damaged file on SMB removed when it is found? | The second machine reported the old size or time when it opened a file another machine had changed, so OCX took the file for a replacement and kept it (6 of 6 runs). Opening it once before made the case pass. | On Unix OCX goes by the file number alone. Fixed in `72f78377b`; the case passes on SMB. Windows still goes by size and time. |
| Can a pull on SMB hang? | Seen in 1 of 25 runs of "ten pulls beside a prune loop" on the emulated machine and once on a GitHub machine; `umount -f -l` hung too. The same file operations in Python, without OCX, hung after 186 s, in `SMB2_open` at `wait_for_response`: the server never answered. | The drive is the cause, and OCX cannot prevent it. The guide says so and asks for a time limit for the job. The case runs one round on SMB and accepts only this wait; a process stuck anywhere else fails it. |
| Why did an offline pull fail with exit code 81 instead of 79 on a GitHub machine, in 1 of 64 checks? | On NFS, a file written into an entry that a prune just moved away lands in `blobs/.tmp/prune-*`, and its writer goes on reading it there. Shown without OCX, by the steps of a prune and a pull alone, and with OCX: the case named `prune-3dKzsk/entry/data` and took 23 s until both clients agreed. | Two changes. A prune leaves an entry without `data` alone for a day (`an_entry_still_being_written_stays`), and it empties a moved entry again, up to four times, when a file arrived meanwhile (`a_file_that_arrives_while_the_moved_entry_is_emptied_goes_too`). Without OCX, the second one took the files left from 8 to 0. The case accepts both codes, since both mean a missing blob, and asks for up to 90 s until both clients see an empty cache. The guide states the delay. |
| Can ten installs on SMB prune twice? | Seen once in four runs on GitHub machines: 2 prunes instead of 1. The likely cause is an old version of `ocx-cache.json` read under the lock; not proven. | Accepted, at most one prune per machine, as without locks. It costs a second listing and removes nothing more. |
| Why did a prune on NFS 4.2 report nothing while the server still had one entry? | Seen twice in a row in one run on a GitHub machine, never on the emulated one. | Not proven. The case now measures how long it lasts, and fails after 90 s. |
| Is the overdue warning shown while another process holds the lock on Windows? | The lock blocks reading the last prune time there, and on SMB. | The time the file was last written is used instead. |
| Must the job `Satellite Contract (ocx-mirror)` be green for this goal? | The same five tests fail on `main` without this branch; the defect is in the mirror repository. | Deferred to § Would-be issues, because § Permissions covers no other repository. |
| Must a prune end below `max_size`? | An entry used after the listing is kept, and others may be added meanwhile. | No. The report shows what remains, and the next prune goes on. The guide says so. |
| Must the error for `OCX_UPDATE_CHECK_INTERVAL` quote the value? | An existing rule keeps values of environment variables out of errors. | The rule wins, so the error names the variable only. |
| Does `[managed] interval` use the shared type in the schema? | It accepts all the new forms, but its schema entry is a plain string. | Left as it is, because the parser is shared and the schema stays compatible. |

### Evidence of the met criteria

- C-001 to C-009: `1837443d4`, `f10919122`, `58d6bd66b`; `every_row_of_the_table` in `duration.rs` (77 rows) and `size.rs` (29 rows), `every_value_accepted_before_keeps_its_meaning`, `test_value_formats.py`.
- C-020 to C-023, C-029, C-031, C-032, C-034: `29f693342`, `4b2017cda`, `89f41b524`; `equal_times_go_by_key_whatever_the_input_order`, `what_changed_after_the_listing_is_not_removed`, `a_cache_that_may_be_something_else_is_refused`, `test_without_a_limit_entries_stay_and_stderr_says_why`.
- C-025 to C-027, C-033: `0deeee826`, `1a61a8fdf`, `17c74baa3`; `test_cache_prune.py` (21 passed), slugs in `exit/detail_rows.txt`, `contract:lint` green.
- C-030, C-035: `be4608151`; `test_every_command_on_a_cache_it_can_only_read` (no write permission, read-only mount), `test_a_cache_that_cannot_be_written_warns_once`.
- C-012: `0b0c7b4e3`; `read_error_in_the_middle_of_a_layer_is_not_a_digest_mismatch` and `read_error_after_the_last_archive_member_is_not_a_digest_mismatch`, both red with the old behaviour put back on 2026-12-30.
- C-024, C-028: `f03347de7`, `8590f1b9e`; `test_cache_processes.py`; the body of `f03347de7` names the guard removed for each red run.
- C-028, C-036: `317953a39`, `0c0938f48`, `391710bd7`, `72f78377b`, `92cf6daa8`; run of 2026-12-30 with two clients: 16 of 16 on each of the four drives; guide section `#network-drives`.
- C-037: `4b2017cda`, `29f693342`, `1a61a8fdf`; `cache_limit_keys_reference_one_definition_per_format`, `test_clean_ignores_the_cache`.
- C-080: `fd257790c`, `ac55b43cb`, `6410825b7`, `c857abd73`, `92cf6daa8`; `website:build` and `website:check` green, `every_duration_and_size_links_its_format`.

## Loop shape

- Entry point: Run the /hex-plan skill on "Cache limits, read-only caches and ocx cache prune, per .claude/artifacts/adr_runner_cache_and_package_data.md".
- Refinement rounds: 2 — counts outer cycles: each review ⇄ execute pass is one, and so is every failed repair or retry cycle — a red gate's fix pass, an execute or finalize retry, a post-finalize CI fix ⇄ re-finalize pass. Inner review-fix rounds do not count, and their limit is untouched. Past `2`, the DONE block reports every remaining criterion `not met` and the run stops.
- Ticks: /hex-loop commits nothing. The run creates or switches to the branch the pasted prompt names and commits this file first on it. A box is ticked only between hex-mode runs, never during one, and each tick is committed at once; every tick lands before the final /hex-finalize, none after it. The `(DONE block only)` criteria are evidenced only in the closing DONE block, never ticked.

## Rules

- Run rules:
  - None.

## Emphasis

None.

## Context

- Source: `.claude/artifacts/adr_runner_cache_and_package_data.md`, above all its amendment of 2026-12-29, which wins over the text above it.
- Contracts: `.claude/artifacts/system_design_runner_cache_and_package_data.md`, sections 5.1 to 5.9 and phase 5 of section 12.
- Prior art: `.agents/research/cache-limits-interface-prior-art.md`.
- When this file was written, the amendment, the links to it in the design, its line in `.agents/memory/hex.md` and the prior art were uncommitted changes in the worktree `ocx/duo`. The goal branch needs them. This file and the prior art lie below an ignored path, so git needs `add -f`, as for their tracked siblings.
- Draft with the order of work and the test list: `/home/mherwig/.claude/plans/5d4ebf4c-7143-403e-9752-e86b146535c7-drafts/plan-for-review.md` on the owner's machine.
- Not part of this goal. Decision C (read-only packages) is on `main`: https://github.com/ocx-sh/ocx/pull/891. Decision B (data directory) is for a later 0.7.x. Decision D (compiled Python files) is work in the mirror repositories.
- Closed by this goal: https://github.com/ocx-sh/ocx/issues/760. Prepared by it, and to be named in the pull request: https://github.com/ocx-sh/ocx/issues/50.
