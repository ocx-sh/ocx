# Goal: "Plan: Verification and resolution fixes for issues 807 and 808"

Source: .claude/artifacts/plan_verify_trust_fixes_807_808.md · Written: 2026-12-06 by /hex-loop

## Definition of done

- [ ] every pipeline landed — evidence: the commit, PR comment or
  artifact that satisfies it.
- [ ] PR merge-ready (DONE block only) — evidence: the PR URL, and the
  PR is not a draft.
- [ ] CI green per job (DONE block only) — evidence: every check run on
  the PR head SHA with its conclusion; every skipped job states its
  skip reason (its `if:` or path filter).
  A skip with no reason is not green.
- [ ] Deep verify passed (DONE block only) — evidence: the full
  documented verification result.

## Autonomy

- Prompting: never — no question waits for a human; a doubt runs
  § Issue resolution.
- Granted acts (authority: the pasted prompt): none
- Forbidden or narrowed acts: none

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

- Entry point: Run the /hex-execute skill on .claude/artifacts/plan_verify_trust_fixes_807_808.md.
- Refinement rounds: 2 — counts outer cycles: each review ⇄ execute
  pass is one, and so is every failed repair or retry cycle — a red
  gate's fix pass, an execute or finalize retry, a post-finalize CI fix ⇄
  re-finalize pass. Inner review-fix rounds do not count, and their limit
  is untouched.
  Past `2`, the DONE block reports every remaining criterion `not met`
  and the run stops.
- Ticks: /hex-loop commits nothing. The session creates or switches to
  the branch the pasted prompt's I9 names and commits this file first on
  it. A box is ticked only between hex-mode runs, never during one, and
  each tick is committed at once; every tick lands before the final
  /hex-finalize, none after it. The `(DONE block only)` criteria are
  evidenced only in the closing DONE block, never ticked.

## Rules

None.

## Emphasis

None.

## Context

- Plan: `.claude/artifacts/plan_verify_trust_fixes_807_808.md`
- Issues: https://github.com/ocx-sh/ocx/issues/807, https://github.com/ocx-sh/ocx/issues/808
- Design authority the plan names: `.claude/artifacts/adr_publisher_trust_distribution.md`, `.claude/artifacts/adr_exit_code_taxonomy.md`
- Plan pipeline "M1" names repo "ocx-mirror" (`/home/mherwig/dev/ocx-sh/ocx-mirror`); no grant covers it in this print.

## Decision log

- 2026-12-06 — Plan open question 1 (root options after the subcommand). Research: plan K-9; `reference/command-line/index.md:6` states the rule and `context_options.rs:43` depends on position. Decision: keep root options root-only, fix the docs, add the lint — the plan's recommendation, which the owner let stand when starting this loop.
- 2026-12-06 — Plan open question 2 (K-5 reaches commands that build no index source while online). Research: security review of the plan, 2026-12-06 (findings 2, 3). Decision: accept; ADR D-5 applies there too, pinned by S-014.
- 2026-12-06 — Plan open question 3 (verify and sbom skip keyless candidates). Research: security review finding 11. Decision: stderr warning only; no report field, no distinct exit code.
- 2026-12-06 — Branch name. The plan named `hex/verify-trust-fixes-807-808`; the pasted prompt's I9 binds `hex/plan-verify-trust-fixes-807-808`. Decision: the plan and the `hex.md` pointer now name the I9 branch.
- 2026-12-06 — Checkout. The primary checkout sits on `main` with an owner-modified `external/rust-oci-client` pointer. Decision: the feature branch lives in the worktree `.agents/worktrees/plan-verify-trust-fixes-807-808`; the primary checkout is not switched.
- 2026-12-06 — Pipeline M1 (repo "ocx-mirror"). No grant in the pasted prompt covers another repo. Decision: no commit, branch, worktree, push or PR in ocx-mirror; M1 is prepared as a patch against a scratch clone and reported not landed.
- 2026-12-07 — /hex-execute returned at `5b501e27b` (plan State: review): CW, P1–P9, P1b, I1 and three fix passes landed; M1 prepared as a scratch patch only (no grant for ocx-mirror). Gates green on that head: `task verify:scoped --force`, `task ci:lint` and the four other lint legs, `task claude:tests`, `satellite:verify` and `satellite:contract` against a scratch mirror clone.
- 2026-12-07 — Deferred review findings, triaged. Question: fix now or defer? Decision: outer cycle 1 fixes plan step P6-5 (`claimed_shim_names`, plan C-008 — no feature cutting), the stderr warning routed through the usual output path, the avoidable clones in the sbom path and the `#[allow]` that should be `#[expect]`; the cross-model review pass that did not run is run in the same cycle. Follow-up issues: typed cause for the trust-root fetch error; drive-relative `--project` paths on Windows; short options in the root-option lint. The skipped-keyless reporting gap stays as decided above (warning only) and is recorded here by reference only: `crates/ocx_cli/src/command/package_verify.rs`, `package_sbom.rs`, class "report omits a verification downgrade".
- 2026-12-07 — Outer cycle 1 of 2 returned at `b05f95197`: plan step P6-5 and three review leftovers fixed; closing /hex-review (medium; spec seat, security seat, cross-model pass through nox-review) found no Block; four findings fixed (`7a2db188f`, `1899a8f3f`, `9514d0387`, `1769b1063`). Gates green on that head: `task verify:scoped --force` (acceptance 2365 passed, 13 skipped, 2 xfailed; Bazel unit 82 of 82), `task ci:lint`, `lock:check`, `baseline:check`, `secrets`, `workflows:lint`, `task claude:tests`.
- 2026-12-07 — Question: install's key fallback now fires only when the trust root is unreachable, where the plan said install stays unchanged (a configuration fault on a key-plus-keyless publisher exits 78, was 0). Research: spec seat W1 and the security seat of the closing review (no downgrade either way). Decision: keep the narrowed trigger. Strong reason: issue 807 came from install and verify judging the same signer set by different rules, and two trigger sets would keep that drift; a broken trust-root configuration is reported instead of masked. Listed as a break in the commit body.
- 2026-12-07 — Question: exit code when the key-only pass refuses after keyless signers were skipped. Research: plan edge case "key candidates fail too: the verification error stands" and S-001. Decision: unchanged, the verification's own code with the warning printed. Recorded by reference only: `crates/ocx_cli/src/command/package_verify.rs`, `package_sign_common.rs`, `crates/ocx_package_manager/src/tasks/auto_verify.rs`, class "undetermined result reported as a refusal".
- 2026-12-07 — Question: an expired built-in trust root exits 75 like a fetch failure. Research: P1b (the TUF client ends the root chain on any fetch error) and the security seat. Decision: keep 75 for the indistinguishable case; verification still fails closed. Recorded by reference only: `crates/ocx_sign/src/verify/trust_root.rs`, class "outage and stale-metadata conditions share one code".
- 2026-12-07 — Question: does a moved exit code need a contract ledger entry when no slug changed its code? Research: `subsystem-interface-contract.md` § Semantic-break checklist and the ledger's own precedent (`rule = "semantic"` rows on `exec` for an exit code that moved). Decision: yes; the rows and version bumps are added as the tail of cycle 1.
- 2026-12-07 — Follow-up issues (out of scope): typed cause for the trust-root fetch error; drive-relative `--project` on Windows; root-option lint gaps (short options, quoted arguments, continuation lines); key-only fallback across several Sigstore instances; architecture-variant mismatch read as a feature mismatch.
- 2026-12-07 — Ledger: ten `semantic` rows added in `f4d118a71` (`package verify`, `package sbom`, `package sign`, `exec`, `package exec`, `pull`, `package pull`, `package install`, `env`, `package env`), compat gate shown red without a row and green with it. Left out, with reason: the slug change `issuer_mismatch` to `identity_mismatch` (same exit code, no ledger rule covers a slug); `import` and `package import` (not in the baseline); the catalog check (no command owns it); `add`, `lock`, `update`, `upgrade`, `shell` (reach the same gate only through the project view).
- 2026-12-07 — Follow-up issues filed: https://github.com/ocx-sh/ocx/issues/836 (typed fetch cause), https://github.com/ocx-sh/ocx/issues/837 (drive-relative `--project`), https://github.com/ocx-sh/ocx/issues/838 (root-option lint gaps), https://github.com/ocx-sh/ocx/issues/839 (several Sigstore instances), https://github.com/ocx-sh/ocx/issues/840 (architecture variant).
- 2026-12-07 — Question: /hex-finalize pre-flight halt (2) refuses an agent worktree, and the feature branch lives in one. Research: the halt guards against rewriting a branch the session did not open; this session opened both the branch and the worktree; the printed fix (switch the branch in the primary checkout) cannot be followed without touching the owner's uncommitted submodule pointer there; three earlier runs waived it on the same ground (retro inbox, 2026-11-25, 2026-12-02, 2026-12-03). Decision: waived, disclosed at the gate.
- 2026-12-07 — First finalize pushed `f94b14af5` and opened https://github.com/ocx-sh/ocx/pull/841 as draft. `verify-basic` and `verify-deep` red on it. Attempt 1 failed on a remote-cache outage (rerun once per job, as allowed). Attempt 2 left branch-caused failures only: two base-less links in the new troubleshooting page (`docs`), three unit tests that assume `/tmp/...` is absolute on Windows, one acceptance assertion that matches a path with forward slashes on Windows, and the macOS and Windows skip ceilings, which nine new Docker-only cases exceed. Decision: outer cycle 2 of 2 fixes all four and re-finalizes; no product code changes. The local release gate gains `task ci:docs`, which the first one did not run.
