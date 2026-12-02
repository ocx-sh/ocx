# Goal: "Signing dogfood, mirror loop — SBOMs for mirrored packages, signed registry mirroring and subsets"

Source: .agents/discussions/signing-dogfood-mirror.md · Written: 2026-12-01 by /hex-loop

## Definition of done

- [x] "SBOMs" — evidence: pass J on the dev build of ocx-mirror `a0febe7` (generation g6; run table in the plan, section "E1 record"). Bullet 1: [url-index-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850116374), [asset-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850131930), client checks v01 and v02 in [all-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46852823742). Bullet 2: [command-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850143740), [command-broken](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850148633), [command-broken-invalid](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850153854). Bullet 3: [minimal-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850159820), check v06 in [all-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46852823742). Bullet 4: [pypi-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850984916), check v08 in [all-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46852823742). Bullet 5: [pypi-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850984916), [v09-report](https://github.com/ocx-sh/e2e-mirror/actions/runs/46851485893), check v09 in [all-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46852823742). Unit level only: the backfill's use of an upstream SBOM ([`a6f3890`](https://github.com/ocx-sh/ocx-mirror/commit/a6f3890)). Scope: bullets 1 to 5 of the source's `## Requirements` ("Upstream SBOM carried.", "SBOM command.", "Minimal generator.", "OCX dependencies in an SBOM.", "PyPI SBOM from a scanner.").
- [x] "One workflow" — evidence: pass J on the dev build of ocx-mirror `a0febe7` (generation g6; run table in the plan, section "E1 record"). Bullet 6: [v10-backfill](https://github.com/ocx-sh/e2e-mirror/actions/runs/46851858688) (one workflow file, one signer identity for mirror and backfill), [backfill-1](https://github.com/ocx-sh/e2e-mirror/actions/runs/46851641092), [v12-converged](https://github.com/ocx-sh/e2e-mirror/actions/runs/46852083346), [v11](https://github.com/ocx-sh/e2e-mirror/actions/runs/46851456594). Scope: bullet 6 of the source's `## Requirements` ("One generated workflow per package, with SBOM and backfill.").
- [x] "Registry sync" — evidence: pass J on the dev build of ocx-mirror `a0febe7` (generation g6; run table in the plan, section "E1 record"). Bullet 7: [sync-full](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850014350), [sync-full-default](https://github.com/ocx-sh/e2e-mirror/actions/runs/46850907718), client checks v13 to v15 in [all-registry](https://github.com/ocx-sh/e2e-mirror/actions/runs/46864167228). Bullet 8: [sync-subset-signed](https://github.com/ocx-sh/e2e-mirror/actions/runs/46853307874), [sync-subset-tags](https://github.com/ocx-sh/e2e-mirror/actions/runs/46854121922), [sync-subset-libc-miss](https://github.com/ocx-sh/e2e-mirror/actions/runs/46861136045), client checks v16 and v17 in [all-registry](https://github.com/ocx-sh/e2e-mirror/actions/runs/46864167228). Scope: bullets 7 and 8 of the source's `## Requirements` ("Registry sync carries signatures and SBOM attestations, proven.", "Subsets.").
- [x] "Re-signing" — evidence: pass J on the dev build of ocx-mirror `a0febe7` (generation g6; run table in the plan, section "E1 record"). Bullet 9: [sync-resign-key](https://github.com/ocx-sh/e2e-mirror/actions/runs/46855658447) (second attempt; the first met a registry write refusal, https://github.com/ocx-sh/ocx/issues/814), [sync-resign-tampered](https://github.com/ocx-sh/e2e-mirror/actions/runs/46856846995), client checks v19 and v20-offline in [all-registry](https://github.com/ocx-sh/e2e-mirror/actions/runs/46864167228). Key-file signer only; a keyless signer has no end-to-end case. Scope: bullet 9 of the source's `## Requirements` ("Re-signing.").
- [x] "Signed index" — evidence: pass J on the dev build of ocx-mirror `a0febe7` (generation g6; run table in the plan, section "E1 record"). Bullet 10: [sync-subset-signed](https://github.com/ocx-sh/e2e-mirror/actions/runs/46853307874), [sync-subset-nosigner](https://github.com/ocx-sh/e2e-mirror/actions/runs/46856467787), [sync-subset-unsigned](https://github.com/ocx-sh/e2e-mirror/actions/runs/46855021228), client checks v22 and v23 in [all-registry](https://github.com/ocx-sh/e2e-mirror/actions/runs/46864167228). Scope: bullet 10 of the source's `## Requirements` ("The mirror's index is signed.").
- [x] "e2e-mirror" — evidence: bullet 11: the repository https://github.com/ocx-sh/e2e-mirror at [`ae6205c`](https://github.com/ocx-sh/e2e-mirror/commit/ae6205c); pass J on the dev build of ocx-mirror `a0febe7` (generation g6; run table in the plan, section "E1 record"): all 44 dispatched results match, 40 at the first attempt ([all-sbom](https://github.com/ocx-sh/e2e-mirror/actions/runs/46852823742), [all-registry](https://github.com/ocx-sh/e2e-mirror/actions/runs/46864167228), [backfill-1](https://github.com/ocx-sh/e2e-mirror/actions/runs/46851641092)). Scope: bullet 11 of the source's `## Requirements` ("`ocx-sh/e2e-mirror`.").
- [x] "Compat, docs" — evidence: https://github.com/ocx-sh/ocx-mirror/pull/125. Bullet 12: [`28da303`](https://github.com/ocx-sh/ocx-mirror/commit/28da303) with the test `test_a_spec_without_tags_or_platforms_still_mirrors_a_tagless_package`, [`a01e5af`](https://github.com/ocx-sh/ocx-mirror/commit/a01e5af) (the short-circuit of a spec without `tags` and `platforms` is unchanged); golden files changed only by additions (plan, records I1 and B1). Bullet 13: [`b8d8177`](https://github.com/ocx-sh/ocx-mirror/commit/b8d8177), [`8fbad8f`](https://github.com/ocx-sh/ocx-mirror/commit/8fbad8f), [`eac194e`](https://github.com/ocx-sh/ocx-mirror/commit/eac194e), [`bd1bbee`](https://github.com/ocx-sh/ocx-mirror/commit/bd1bbee), [`a0febe7`](https://github.com/ocx-sh/ocx-mirror/commit/a0febe7). Both bullets are proven at the pull-request level, not end to end. Scope: bullets 12 and 13 of the source's `## Requirements` ("Existing specs keep working.", "Reference documentation.").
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
- Granted acts (authority: the pasted prompt): You may create the public repository ocx-sh/e2e-mirror; In ocx-sh/e2e-mirror, ocx-sh/e2e-index and ocx-sh/e2e-package you may push, force-push, tag, release, change settings and set secrets, and e2e-mirror workflows may write packages under ghcr.io/ocx-sh/e2e-mirror; In ocx-sh/ocx-mirror, ocx-sh/ocx-mirror-sdk and ocx-sh/ocx you may push the loop's branch and open a pull request; You may dispatch release.yml in dev mode in ocx-sh/ocx-mirror, publishing to ghcr.io/ocx-sh/dev/mirror only; Never merge, never cut a production release, tag or backfill, never release the SDK to PyPI, never push to ocx-contrib, never write to ocx.sh
- Forbidden or narrowed acts: Never merge, never cut a production release, tag or backfill, never release the SDK to PyPI, never push to ocx-contrib, never write to ocx.sh. The `release.yml` dispatch in ocx-sh/ocx-mirror is dev mode only, publishing to ghcr.io/ocx-sh/dev/mirror only.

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

- Entry point: Run the /hex-plan skill on "Signing dogfood, mirror loop — SBOMs for mirrored packages, signed registry mirroring and subsets, per .agents/discussions/signing-dogfood-mirror.md".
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

From the source, as pointers; the source's own text governs.

- Each criterion's scope is every bullet of the source's `## Requirements` that its line names, not its short title. The thirteen bullets are grouped into seven criteria so that the pasted prompt fits its 4,000-character budget. A criterion is met only when every bullet in its scope is met, and its evidence names each bullet.
- Before the plan, the source's "Start here when the first loop has finished" block, steps 1 to 4: take the real names from the first loop's goal file, ADR and plan (the index signature's file name, the keys of a `[sigstore."<host>"]` table, `index_publishers`, `index_signature`, the flags of `ocx index sign`, the library entry point that signs an index); confirm the first loop is on `ocx-sh/ocx` `main`; settle whether an unfiltered `registry sync` serves the upstream's `c/index.json` byte for byte; repeat the access probes.
- Every key name the source writes for `mirror.yml`, `registry.yml` and the url-index document is a placeholder until the plan fixes it.
- Non-breaking as the source's `## Intent` defines it. One named break rides under Open questions: a filtered `registry.yml` against a signed upstream.
- The source's `## Intent` lists what is out of scope: index signing and the `ocx.sh` signing job, vulnerability scanning, a real ocx-mirror release or a backfill on production tags, `enforce` on `ocx.sh`, the rollout to the mirror fleet repositories, a mode that replaces upstream `publishers`, a `syft` keyword in the mirror spec, a signature on the managed configuration, the Sigstore TUF mirror, and merging.
- The source's `## Decisions` are closed positions. Its `## Open questions` are this run's docket; each carries a default the owner confirmed as the working answer, and the plan overturns one only with evidence, and reports it.
- The SBOM command runs code fetched at run time. It runs in a job that holds no signing permission and hands one CycloneDX JSON document to the push job, which validates and attests it.
- ocx-mirror's own release, SBOM and backfill workflows exist from loop A and are reused, not rebuilt.
- The source's `## Verification` names the acceptance cases; each is shown red on the failing case and green on the passing one. Cases that need a real certificate, a real registry or a served index run in `ocx-sh/e2e-mirror`, dispatched, never per pull request.
- The source marks what was not read or measured: its `Confidence:` line, whether a scanner's document lists the shared libraries bundled in a wheel and carries the wheel hashes, and whether the index an unfiltered sync writes is byte-identical to the upstream's.
- Decisions › Loop shape describes the phases the owner wants (integrate, end-user break attempts, coarse reviews). The cycle cap is this file's `Refinement rounds:` line and the pasted prompt, not the numbers given there.
- Unreleased inputs: ocx-mirror's `external/ocx` pins a commit of `ocx-sh/ocx` `main`, the SDK is consumed by a git reference, and the move to released versions is a follow-up the owner triggers. Risk to watch: the `ocx` tool pin in ocx-mirror's `ocx.toml` is a canary, and the index keeps only the newest three (Context).
- The login's token cannot push or delete a package on `ghcr.io`, so every registry write happens in a workflow (the source's Decisions › Access checked).
- New commands, modes, flags and spec keys are interface changes of ocx-mirror and its SDK; their reference pages are a criterion of their own.

## Context

- Source discussion: `.agents/discussions/signing-dogfood-mirror.md`, on `main` at `d11efad6`.
- First loop: goal file `.agents/goals/signing-dogfood-index-signing.md`, with the ADR and plan it names. It landed as https://github.com/ocx-sh/ocx/pull/779 (`d11efad6` on `main`); the ocx-mirror lockstep landed as https://github.com/ocx-sh/ocx-mirror/pull/123 (`7fcec61` on that repository's `main`).
- State on 2026-12-01: https://github.com/ocx-sh/index/pull/1606 (draft) and https://github.com/ocx-sh/indexbot/pull/12 are open, and `https://index.ocx.sh/c/index.json` carries no `expires` and has no signature beside it, so the production index is unsigned. ocx-mirror's `[tools].ocx` pins `ocx.sh/ocx/cli:0.6.8-canary_20261130111742`, the newest canary that day; the owner moves that pin after the next ocx release. `ocx-sh/e2e-mirror` answered 404.
- Sibling discussions: `.agents/discussions/signing-dogfood-index-signing.md` (the first loop's source), `.agents/discussions/signing-dogfood-index-catalog.md` (parked, not part of this run).
- Earlier loop of the effort: `.agents/goals/signing-dogfood.md` (loop A, which built ocx-mirror's dispatched release, its SBOM and backfill workflows and the dev channel).
- Research: the list under the source's `## Research`, of which `.claude/artifacts/research_sbom_generator_contracts.md`, `.claude/artifacts/research_mirror_signature_practice.md` and `.claude/artifacts/research_signing_dogfood_prior_art.md` bear on this run most.
- Related designs: the list under the source's `## Related`, including `.claude/artifacts/adr_publisher_trust_distribution.md`, `.claude/artifacts/system_design_publisher_trust.md`, and in the `ocx-mirror` repository `.agents/discussions/mirror-signing.md`, `adr_mirror_signing.md` and `adr_registry_mirror_sync.md`.
- Repositories: https://github.com/ocx-sh/ocx-mirror, https://github.com/ocx-sh/ocx-mirror-sdk, https://github.com/ocx-sh/e2e-package, https://github.com/ocx-sh/e2e-index, and the new `ocx-sh/e2e-mirror`. Which of them have a local checkout is in the source's Decisions › Access checked.
- Related issues: https://github.com/ocx-sh/ocx/issues/694, https://github.com/ocx-sh/ocx/issues/403.
- Security findings recorded by reference (location and class only; reported in full in the DONE block). Pre-existing in ocx-mirror's workflow renderer, not fixed by wave 1:
  - `ocx-mirror`, `src/command/package/pipeline/generate/templates/workflow.yml:13`: excess default token permission (no top-level `permissions:`; reachable because the `test` job runs upstream binaries with the token at default scope).
  - `ocx-mirror`, `src/command/package/pipeline/generate/templates/workflow.yml:26,72,106,181,278`: persisted checkout credential before upstream code runs (CWE-522).
  - `ocx-mirror`, `src/command/package/pipeline/generate/templates/workflow.yml:107-112`: cache shared between a job that runs upstream code and privileged jobs (not verified).
  - `ocx-mirror`, `pypi.rs:216-239`: upstream-derived version interpolated into a `run:` body on the PyPI path (not verified; an allowlist is planned at integration).
  - `ocx-mirror`, `permissions.rs:39-40,53,74`: `checks` and `pull-requests: write` beside `id-token`.
  - `ocx-mirror`, `src/command/package/pipeline/generate/templates/workflow.yml:113-117,186-195`: pattern artifact download across matrix legs.
  - Fixed in wave 1, in `sbom:` workflows: excess default token permission, cache shared with privileged jobs, persisted checkout credential, upstream-derived value in a `run:` body, and pattern artifact download (renderer, `workflow.yml` and `generate/ci/permissions.rs`); fixed.
  - Fixed in wave 1: registry write token held in the same job as fetched code on the non-GHCR backfill path (workflow renderer); fixed.
  - Fixed in wave 1: a fetched-code job able to plant an artifact into the push job's download (workflow renderer); fixed.
  - Fixed in wave 1: url-index generator run inside the signing backfill job with full credentials (workflow renderer); fixed.
  - Fixed in wave 1: stderr drain outside the timeout, blocking FIFO open, and version-directory collision in the SBOM command runner (`sbom/command.rs`, `sbom/attach.rs`); fixed.
  - Fixed in wave 1: trust-root state under the persisted cache root (CWE-349), `registry_sync/index_check.rs` and `cache.rs`; fixed.
  - Fixed at integration (I1 part B): `ocx-mirror`, `registry_sync/cache.rs:464` (CWE-863), `registry_sync/stage.rs:82` (CWE-345, wording) and `registry_sync/stage.rs:196` (CWE-367, CWE-59), all in the served-index adoption path; fixed.
  - Open, outside the grant: organization Actions secrets are readable by workflows of the public fixture repositories (organization secret visibility; CWE-668). The generated `mirror-specs-*`, `patch-specs-*` and `cascade-specs-*` workflows name two of them. In `ocx-sh/e2e-mirror` those two names are shadowed by inert repository secrets (README, Required settings); the visibility setting itself is the owner's.
  - Fixed in wave 1: short-circuit digest written before the rollback mark (fail-open), `registry_sync/cache.rs`; fixed.
  - Fixed in wave 1: upstream text unescaped in logs (CWE-117), `registry_sync/index_check.rs`; fixed.
  - Fixed in wave 1: predictable `/tmp` state directory (CWE-377), `registry_sync/resign/live.rs`; fixed.
  - Fixed in wave 1: credentials sent to a lookalike upstream host (CWE-522), `registry_sync/resign.rs`; fixed.
  - Fixed in wave 1: self-check able to pass on an upstream signature, signatures past ocx's 8-candidate verify window, and unbounded work in re-signing (CWE-400), `registry_sync/resign.rs`; fixed.
  - Fixed in wave 1: concurrent runs deleting each other's stage (CWE-362/367), `registry_sync/stage.rs` and `registry_sync.rs`; fixed.
  - Fixed in wave 1: ambient token reaching the signing child (CWE-526), `ocx_cli/index_sign.rs`; fixed.
  - Fixed in wave 1: symlinked stage followed in marker recovery (CWE-59), `registry_sync/stage.rs`; fixed.
  - Fixed in wave 1: catalog key landing on another root (CWE-22), `registry_sync/serve.rs`; fixed.
  - Fixed in wave 1: seed signed without an integrity check (CWE-345, consistency check only; the trust anchor is a mandatory integration item), `registry_sync/serve.rs` and `stage.rs`; fixed in part.
  - Fixed in the review's first fix pass: `ocx-mirror`, `crates/ocx_mirror_pipeline/src/sbom/upstream.rs` (CWE-522, CWE-319), credential handling of the upstream SBOM fetch; fixed.
  - Open, pre-existing, outside this branch: `ocx-mirror`, `download.rs:20` (CWE-522), the same class in the asset download path; left for the owner's decision.
  - Fixed in the review's first fix pass: `ocx-mirror`, `registry_sync/resign.rs` (CWE-636), a truncated verdict passing through to signing; fixed.
  - Introduced by the first fix pass, removed by the second: `ocx-mirror`, `registry_sync/stage.rs` and `registry_sync.rs` (CWE-367, CWE-59, CWE-732), a permission repair over the served tree; removed.
  - Fixed in the review's second fix pass: `ocx-mirror`, `ocx_mirror_source/src/resolver.rs` and `plan.rs` (CWE-532), an SBOM reference carrying user information; `sbom/upstream.rs` (CWE-494, CWE-319), an SBOM over plain http without a digest; fixed. `registry_sync/stage.rs`, the served-signature probe accepting a bundle without signatures (availability); fixed in part.
  - Open after the final review: `ocx-mirror`, `registry_sync/stage.rs:478-584` (CWE-367, CWE-59), the stage directory when `output:` is writable by another local user; `docs/reference/registry-yml.md:832` (CWE-732 class), mode reset on staged trees understated; `sbom/upstream.rs` and `plan.json` (CWE-532), query strings kept in error text; `sbom/upstream.rs:113` (CWE-200 class), the `Referer` header on a redirect.
  - Residual, fails closed: `ocx-mirror`, `registry_sync/resign.rs` with the vendored verifier's scan budget (CWE-400 class), a self-check that can fail only after the signature is pushed.
  - Fixed in E1: `ocx-mirror`, the interpreter lookup through `ocx package inspect` (CWE-20), a parsed reference naming another repository; fixed.
  - Fixed in the review's third fix pass (owner-authorized): `ocx-mirror`, `src/command/package/pipeline/sign.rs` and `crates/ocx_mirror_pipeline/src/sbom/backfill.rs` (CWE-345 class), a refused upstream SBOM reference falling through to another document in backfill; fixed for every `build_timestamp` setting. `docs/reference/registry-yml.md`, the mode reset on staged trees and the writable-`output:` requirement; documented.
  - Open after the third fix pass: `ocx-mirror`, `crates/ocx_mirror_pipeline/src/sbom/backfill.rs` `upstream_for` (CWE-345 class), the choice of upstream document when one manifest carries tags of two upstream versions, and the build-part assumption for a repository that changed its `build_timestamp` setting.
