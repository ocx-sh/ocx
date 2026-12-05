# Goal: Patch and managed-config system, second generation

Source: .agents/discussions/patch-system-v2.md · Written: 2026-12-04 by /hex-loop

## Definition of done

- [x] "0.6.x keeps working" — evidence: `test/tests/test_compat_v06_config.py` and `test/tests/test_compat_v06_patches.py` (incl. `test_new_child_of_previous_parent_decides_its_own_patch_world`), run locally against the real release assets 0.6.0, 0.6.2, 0.6.3, 0.6.5, 0.6.8: 29, 29, 29, 28, 27 passed, every skip naming the release behaviour; CI job `previous-releases` in `.github/workflows/deep-repo.yml`; ADR § 11.
- [x] "config.v2 type, blob only" — evidence: `push_document_writes_layers_key_as_empty_array` in `crates/ocx_oci/src/client/document.rs`; `test/tests/test_config_v2.py`.
- [x] "extends, diamonds, parent override" — evidence: `test_config_v2_common_parent_override_settles_conflict` in `test/tests/test_config_v2.py`; `chain_exhaustive_small_graphs_match_oracle` in `crates/ocx_config/src/chain/exhaustive_tests.rs`.
- [x] "successor move with OCX gate" — evidence: `upgrade_state_matrix` and `offer_and_move_agree_when_the_original_seed_no_longer_loads` in `crates/ocx_package_manager/src/tasks/config_chain.rs`; `test/tests/test_config_upgrade.py`.
- [x] "patch.v2 rules match annotations" — evidence: `test_rule_matches_locked_install_offline_by_annotation` in `test/tests/test_patch_rule_sets.py`.
- [x] "matching semantics and mode" — evidence: `mode_matrix` in `crates/ocx_package_manager/src/patch/evaluate.rs`; `test/tests/test_patch_rule_sets.py`.
- [x] "Starlark matcher ships" — evidence: `test_script_and_declared_rule_agree_end_to_end` in `test/tests/test_patch_matcher_script.py`.
- [x] "push writes default annotations" — evidence: `publisher_library_path_writes_default_annotation` in `crates/ocx_package/src/publisher.rs`; `test/tests/test_package_push_annotations.py`; mirror branch `hex/patch-system-v2` in ocx-sh/ocx-mirror, verified by `task satellite:verify`.
- [x] "rolling tags, cascade for both" — evidence: `document_cascade_matrix` in `crates/ocx_package/src/publisher/document.rs`; `test_config_v2_rolling_tag_moves_and_host_follows` in `test/tests/test_config_v2.py`.
- [x] "signing supported and tested" — evidence: `document_trust_decision_matrix` in `crates/ocx_package_manager/src/tasks/document_trust.rs`; `test/tests/test_patch_rule_sets_signing.py`.
- [x] "GC, freeze, export, import intact" — evidence: `test_import_then_offline_compose_applies_v2_patches` and the module `test/tests/test_patch_v2_gc_freeze.py`.
- [x] "docs default, guide, glossary" — evidence: `website/src/content/docs/guides/move-to-config-v2.mdx`; `website/src/data/glossary.json`; `task website:reference:check` and `task website:glossary:check` exit 0 in the integration gate.
- [x] "heavy chain-resolution tests" — evidence: `chain_exhaustive_small_graphs_match_oracle` and `chain_seeded_random_graphs_match_oracle` in `crates/ocx_config/src/chain/exhaustive_tests.rs`; the 28 ADR § 15 chain tests in `crates/ocx_package_manager/src/tasks/config_chain.rs`; plan § Traceability.
- [x] "user waves with regression fixes" — evidence: four waves, records `.claude/artifacts/evidence/patch_config_v2/waves/uw1.md` to `uw4.md`; red-before-green tables `red_green_audit_a.md`, `_b.md`, `_c.md` in the same directory.
- [ ] PR merge-ready (DONE block only) — evidence: the PR URL, and the
  PR is not a draft.
- [ ] CI green per job (DONE block only) — evidence: every check run on
  the PR head SHA with its conclusion; every skipped job states its
  skip reason (its `if:` or path filter).
  A skip with no reason is not green.
- [ ] Deep verify passed (DONE block only) — evidence: the full documented verification result.

## Autonomy

- Prompting: never — no question waits for a human; a doubt runs
  § Issue resolution.
- Granted acts (authority: the pasted prompt): After the ADR, for this run only, one Fable subagent at maximum reasoning effort reviews the architecture and refines the ADR before planning; Fix findings rather than opening follow-up issues; You may create one feature branch in every ocx-sh repository, force-push to that branch, and dispatch deep verification workflows on it
- Forbidden or narrowed acts: Fix findings rather than opening follow-up issues.

## Issue resolution

Every doubt — an ambiguous requirement, a design question, a failure
with an unclear cause — runs this protocol:

1. Delegate the research to a sub-orchestrator.
2. Record question → research → decision in this file or in the PR.
3. Defer to a GitHub issue only in hard cases — the research ends with no
   decision, or the decision needs an act outside the grants; the issue
   link is the recorded decision.
4. Every doubt not deferred ends in an action.
5. A pre-existing failure that blocks done is in scope and runs this
   protocol.
6. Findings outside this goal's scope become follow-up issues.
7. Secrets and credential-bearing logs are never written to any committed
   file, commit message, PR text, PR comment or review comment, or issue.
   Security findings are never filed as issues:
   this file records them by reference only — location and class, no
   secret value or exploit detail — and only the DONE block reports them
   in full.

## Loop shape

- Entry point: Run the /hex-architect skill on .agents/discussions/patch-system-v2.md at tier high or above, then the /hex-plan skill on its ADR.
- Refinement rounds: 6 — counts outer cycles: each review ⇄ execute
  pass is one, and so is every failed repair or retry cycle — a red
  gate's fix pass, an execute or finalize retry, a post-finalize CI fix ⇄
  re-finalize pass. Inner review-fix rounds do not count, and their limit
  is untouched.
  Past `6`, the DONE block reports every remaining criterion `not met`
  and the run stops.
- Inner loop: Run a further review and execute round only while the findings converge; the last review may be followed by one more execute pass that fixes warnings only.
- Ticks: /hex-loop commits nothing. The session creates or switches to
  the branch the pasted prompt's I9 names and commits this file first on
  it. A box is ticked only between hex-mode runs, never during one, and
  each tick is committed at once; every tick lands before the final
  /hex-finalize, none after it. The `(DONE block only)` criteria are
  evidenced only in the closing DONE block, never ticked.

## Rules

None.

## Emphasis

- Use far more subagents in parallel than usual.
- Run waves of five to ten Sonnet subagents that act as users, try to break the feature and hunt edge cases; each finding gets a regression test first, then the fix, as in the bug-fix workflow.
- Test very heavily: rolling tags, graph resolution of transitive extends, diamonds and the override of a parent's version.
- Documentation: the new patch system is the default case, with user examples and a guide for moving from the old system; keep the glossary current.

## Context

- Source: `.agents/discussions/patch-system-v2.md` — criterion n above is bullet n of its `## Requirements`, which holds the full text; the titles here are shortened to fit the prompt; `## Decisions` separates owner decisions from owner leans; `## Open questions` carries one open point and the details; `## Verification` lists the tests asked for.
- Research: `.agents/research/patch-system-v2-codebase-recon.md`, `-community.md`, `-competitive.md`, `-prior-art.md`, `-repo-archaeology.md` (same stem).
- Overview page of the design idea: https://claude.ai/artifact/BNgpoyxye3T9aGzV6tKviH
- Follow-ups already filed, out of this goal's scope: https://github.com/ocx-sh/ocx-mirror/issues/130, https://github.com/ocx-sh/ocx/issues/821, https://github.com/ocx-sh/ocx/issues/822
- Related: https://github.com/ocx-sh/ocx/issues/224, https://github.com/ocx-sh/ocx/issues/480, https://github.com/ocx-sh/ocx/issues/690; `.claude/artifacts/adr_managed_config_tier.md`, `.claude/artifacts/adr_infrastructure_patches.md`
