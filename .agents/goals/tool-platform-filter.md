# Goal: "Declare the platforms a tool is needed on in ocx.toml"

Source: .agents/discussions/tool-platform-filter.md · Written: 2026-12-31 by /hex-loop

## Definition of done

- [x] "On a host the declaration excludes, every command that composes a whole scope skips the tool" — evidence: `test/tests/test_project_groups.py`:
  `test_pull_skips_a_tool_listed_for_another_platform`, `test_the_list_leaves_the_tool_out`,
  `test_the_global_environment_leaves_the_tool_out`, `test_a_libc_in_the_list_is_compared_with_the_target`,
  `test_export_import_and_vendor_succeed_with_every_tool_skipped`.
- [x] "Asking for a skipped tool by name fails and says that `ocx.toml` excludes it here" — evidence: `test/tests/test_project_groups.py`:
  `test_asking_for_a_skipped_tool_by_name_is_refused` (exit 78, `tool_skipped_on_platform`; exec, pull, inspect,
  vendor), `test_the_refusal_names_the_lists_of_every_selected_group`.
- [x] "`ocx status` shows the tool as skipped" — evidence: `test/tests/test_project_groups.py`:
  `test_status_marks_a_skipped_tool` (plain and JSON, with and without a lock).
- [x] "The same syntax works in `[group.<name>.tools]`" — evidence: `test/tests/test_project_groups.py`:
  `test_a_list_in_a_group_skips_the_tool`, `test_a_from_entry_takes_over_the_list`,
  `test_one_selected_group_that_needs_the_tool_is_enough`, `test_platforms_beside_from_is_a_config_error`.
- [x] "A project can name the platforms its lock must cover, libc included, and `ocx lock` enforces it" — evidence: the
  key is `required-platforms`. `mutation.rs`: `a_commit_missing_a_required_build_writes_neither_file`. `test/tests/test_lock.py`:
  `test_lock_refuses_a_required_platform_without_a_build`, `test_a_tools_list_narrows_the_required_platforms`,
  `test_a_required_value_without_the_builds_libc_is_refused_with_a_hint`,
  `test_lock_check_reports_edits_of_either_list_but_not_their_order`,
  `test_lock_check_refuses_a_gap_behind_a_matching_hash_offline`.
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

Stops for the owner:

- merge, trunk push, release, publish, tag
- one-way doors: dependencies, build, CI and gate files, agent config, schemas, licence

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

Open questions:

- "What does rules_ocx do when every tool is skipped for one platform?" Answered on 2026-12-31: it builds. A scratch
  copy of rules_ocx `a58283e` (`examples/project`, both tools listed for `linux` only, platforms `linux/amd64` and
  `darwin/arm64`) ran with a build that has the key. The linux tool ran, and the darwin set loaded with
  `"packages": []`. No change to rules_ocx is needed.

Decisions:

- "Which spelling does the root key get, `required-platforms` or `required_platforms`?" The owner ruled on
  2026-12-31: `required-platforms`, as the discussion settled it. Every key of `ocx.toml` uses hyphens, new ones too.
  The ruling is written into IC-06 and pin K4, and the lint lane pins the key.
- "May this run push and open its pull request although `hex goal start` was refused?" hex keeps one goal session per
  repository, so the loop of another worktree blocked this one. The owner ruled on 2026-12-31 that every worktree has
  its own loop, had the defect filed in the arcana retro inbox and told the run to continue. The push, the pull request
  and its checks go on that word. `hex goal check` cannot report DONE until the other loop ends.

### Would-be issues

Found by reading the code in the review of this branch. The code is the same on `origin/main`, and none was run as a
reproduction.

1. **`ocx pull` can overwrite a concurrent `ocx update`.** `pull` saves the lock it read at its start to move the file
   time, so that direnv fires again (`crates/ocx_cli/src/command/pull.rs`, "Re-saved byte-identical"). An `ocx update`
   that commits in between is lost. Direction: move the file time without writing the content.
2. **A lock entry with an older `declared` tag passes under a matching hash.** The lookup compares registry and
   repository only (`declaration_of` in `crates/ocx_project/src/lock.rs`). A hand-merged `ocx.lock` can hold the new
   hash and the old pin. Direction: compare the declared identifier too.
3. **Changing a tool to `{ from = "default" }` can keep a second pin.** The reconcile keeps an entry whose declared
   identifier did not change (`resolve_lock_reconcile` in `crates/ocx_project/src/resolve.rs`), so the group and the
   default set can stay on two digests of one tag. Direction: re-resolve an inherited entry that differs from its
   source.
4. **`ocx clean` can collect the patch companion of a package for another platform.** Patch bases are found through the
   build for the host only (`lock_bases` call in `crates/ocx_package_manager/src/tasks/clean.rs`). Direction: use every
   locked build that is present.
5. **`ocx pull -p <other platform>` replaces the launchers of the host.** The render stamp records no platform
   (`v2_gate_passes` in `crates/ocx_package_manager/src/activation.rs`), so `active/bin` can hold the set of the other
   platform until the next pull. Direction: record the platform and check it on activation.

## Loop shape

- Entry point: Run the /hex-plan skill on "Declare the platforms a tool is needed on in ocx.toml, per
  .agents/discussions/tool-platform-filter.md".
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
  - One review ⇄ execute round over the whole branch, as the owner asked. The other round is kept for a red gate or
    red CI. A serious finding still open after the review round is reported, not sent into a second one.
  - The goal branch starts at the tip of `tri` (3a45285e2, which holds the source and its research) and is rebased
    onto `origin/main` before the first code change. Never push `tri`.
  - Do not wait for ocx-sh/ocx#905. When it reaches main first, rebase onto it before the finalize.
  - Do not add the new keys to this repository's own `ocx.toml`: CI reads it with a released ocx that refuses them.
    Prove that case on a scratch copy.
  - `.agents/` is gitignored: add the goal file, the plan and the ADR with `git add -f`.

## Emphasis

- Both list keys are rules and not command lists. Every place that finds a tool's build for a platform applies the
  skip, and every changed lock passes the refusal.
- Every acceptance test is seen red before the change. The frozen `declaration_hash` corpus stays byte-identical.

## Context

- Source: `.agents/discussions/tool-platform-filter.md`; its § Decisions bind, and its § Verification lists the cases.
- Research: `.agents/research/research_tool-platform-filter-codebase-recon.md`, `-prior-art.md`, `-competitive.md`,
  `-community.md`.
- Issue: https://github.com/ocx-sh/ocx/issues/896. Related: https://github.com/ocx-sh/ocx/pull/905, a draft with
  merge conflicts on 2026-12-31 that changes `config.rs`, `lock.rs`, `compose.rs`, `mutation.rs` and `mutate.rs` in
  `crates/ocx_project/src/`.
- ADR: a short one from the source's settled items, in the ADR home `hex status` names (`.agents/adrs`), because
  `.claude/` is agent config and stops for the owner.
- Plan draft the owner read on 2026-12-31, as input for /hex-plan:
  - A type that is the lock as one platform sees it (working name `PlatformLock`), with skipped tools already removed.
    A tool's build is found only through it, so a new command cannot forget the filter. Today `link_target`,
    `default_group_roots`, `select_bound`, `changed_host_identifiers` and `lock_pins` read the lock without
    `ocx.toml`.
  - The refusal is one function, called in `MutationGuard::commit` beside the hash check and by `ocx lock --check`.
  - Order: shared types with failing tests; `ocx_project`; then `ocx_package_manager` and `ocx_cli` in parallel; the
    docs from the first step on; then schema and SDK goldens, acceptance tests and `task satellite:verify`.
  - `{ package = "…" }` without `platforms` means the same as the plain string, and `ocx export` without `-p` still
    exports every platform.

Assumptions (not done criteria):

- "On a host the declaration covers but that has no build, the current error stays."
- "The plain string form keeps its meaning: needed everywhere."
