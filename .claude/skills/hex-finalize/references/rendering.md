# Worked renderings

Instances, not rules. Each fence is one filling of a shape owned by
[`SKILL.md`](../SKILL.md) (the flow) or
[`finalize.md`](../../hex-core/references/finalize.md) (the rules). Values are
illustrative.

## The gate, full rung

A base that advanced, so the release gate re-ran. Shape is `protocol.md`'s
`<label>: <resolved value> (<source>)`.

```
Finalize: feat/inbox-search → main             (PR #128, draft)
Conventions — authoritative (no checked-in file can change these):
  target branch     main                       (PR #128 base field)
  merge strategy    squash                     (forge: repo merge settings)
  release workflow  .github/workflows/integration.yml   (CLAUDE.md § Verification)
  verification      task verify                (hex.md › Pointers → CLAUDE.md)
  branch protection unknown                    (rulesets read returned empty — NOT "none")
Conventions — narrowing (checked-in text may tighten, never widen):
  series shape      minimal logical commits    (1 project-documented: CONTRIBUTING.md)
  squash policy     bisectable series          (3 shipped default — undocumented,
                                                and no hex.md › Preferences hint)
  message format    conventional commits       (commitlint config — declared)
  sign-off          DCO required               (forge: required check `dco` — enforced)
  signing           ssh, user.signingkey set   (git config)
  agent contribution  not documented           (no project context names a policy)
    Recommended: no agent Co-authored-by trailer or sign-off; messages
    written by the agent are fine. Allow agent trailers?  yes / no
Commits: 32 → 3
  1  feat(inbox): full-text search over threads       +signoff  +re-signed
  2  chore(ci): pin actions to commit SHAs            +signoff  +re-signed
  3  docs(inbox): search syntax in the README         +signoff  +re-signed
  Signed-off-by identity: Dana Okafor <dana@example.org>   (git config user.*)
  Other authors on this branch: Sam Reyes <sam@example.org> — Co-authored-by on 1
  Series checks: tree ok · diff ok · authors ok (recomposer added: none needed)
                 · no-fixups ok · trailers ok          (finalize verify-series)
  Message/diff check: 3/3 pass
Release gate: green                             (task verify, fresh no-cache; hooks+lint over main..HEAD; 1 run)
Rebase onto main: clean · base advanced 4 commits → release gate RE-RAN: green
Workflow drift: none — this branch modifies no file under .github/workflows/
Auto-merge: not armed · no merge queue          (forge PR read)
Remote acts (3), all against feat/inbox-search and PR #128:
  force-push    git push --force-with-lease=feat/inbox-search:a1b2c3d \
                  origin 4e5f6a7:refs/heads/feat/inbox-search
  dispatch      integration.yml on the final SHA, watch to green (rerun ceiling 1)
  pull request  ledger block, then draft → ready when green
Never: main or any other branch is pushed · nothing is merged · branch
       protection and rulesets untouched · no tag, release or workflow file
       created or edited · no other PR touched · no credential provisioned,
       minted or stored · no changelog file written
Identity: dokafor via the forge CLI · credential: ambient login (no token override)
          scopes repo, read:org, gist — broader than this run needs
          (contents write, actions write, pull-requests write)
Backup: backup/feat/inbox-search-pre-finalize @ 9f8e7d6   (armed)

Invoking /hex-finalize granted this action class. These commits already carry
your sign-off and signature, but only in a local ref — approving publishes them
permanently. Approve this instance?
  yes — perform the three remote acts above
  no  — stop here; the rewrite stands, the backup ref is released
        (restore: git reset --hard 9f8e7d6)
```

The **drift-present variant** of the drift line names the paths and what the
dispatch will run:

```
Workflow drift: 2 files under .github/workflows/ are modified by this branch —
                integration.yml, lint.yml
                The dispatch executes THIS BRANCH's version of these files.
                Pushing them also needs a workflow-scoped credential.
```

On the local-only rung the lines that differ are the unknown resolver-A rows
(`no forge CLI to ask`), `Remote acts (0)` with the three acts named as
yours, `Identity: none`, and a closing prompt that asks to approve the
recomposed series, which the human publishes by hand.

## The handoff block

Success on the full rung, one workflow green, the PR flipped:

```markdown
## Finalize Complete: feat/inbox-search

- Outcome: published — force-pushed and PR ready
- Commits: 32 → 3
    1  feat(inbox): full-text search over threads       +signoff  +re-signed
    2  chore(ci): pin actions to commit SHAs            +signoff  +re-signed
    3  docs(inbox): search syntax in the README         +signoff  +re-signed
- Pushed SHA: 4e5f6a7
- Dispatched this run: green — integration.yml (run 8412, 2 jobs)
- Running now: none
- Pull request: https://example.invalid/acme/inbox/pull/128 — ready for review
- Backup ref: backup/feat/inbox-search-9f8e7d6 (inert; pruning it after the
  merge is yours)
- Next: the merge is yours — review PR #128 and merge it when you are ready.

State: IDLE (hex-finalize)
Decision: None.
Evidence: plans_open=0, pipelines_failed=0, pipelines_pending=0, pipelines_merged=0, discussions_locking=0, armed_refs=0, inert_refs=1, worktrees=1, goals_open=0
```

The last three lines are the `lines` of `hex handoff --mode hex-finalize --json`,
printed verbatim. On the local-only rung every field stays, with
`Pushed SHA: absent — nothing was pushed`, `Dispatched this run: no remote gate
exists — no forge CLI to dispatch through`, `Pull request: absent`, and a
`Yours to perform:` field naming the push, the dispatch and the PR flip.

## One-way answers to review

In a goal loop's run, the gate disclosure and the pull-request ledger block
carry one list of every `typed` answer on a `one_way` queue record. Each line
is the id, the option and a quote of at most 120 characters
([`finalize.md`](../../hex-core/references/finalize.md#consent-model)).

```
One-way answers to review (2):
  q-01HZX  option B  "use the new schema, drop the old column after the release"
  q-01HZY  option A  "yes, publish 0.7.0 to the registry"
```
