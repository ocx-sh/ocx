# hex Worktree Mechanics

A topic file of the hex swarm protocol; the spine is
[`protocol.md`](protocol.md).

## Pipeline worktree mechanics

The spine owns these mechanics: `hex worktree add | commit | merge-order |
reap`, `hex brief` and `hex next` (`hex worktree --help`, `hex brief --help` and
`hex next --help` are the contract). This section names what they hold, so a reader need not open the
code; the federated hand path below still runs them by hand.

- **One feature branch per plan**: the plan's recorded `- Feature-branch:`
  line, else the checked-out non-trunk branch, else `hex/<plan-slug>` from
  HEAD, recorded by the first `worktree add`. **One branch and worktree per chain**:
  `hex/<plan-slug>--<pipeline-slug>` (hyphenated, because git refs are paths
  and `hex/<plan-slug>` cannot also be a ref directory), worktree
  `.agents/worktrees/<plan-slug>--<pipeline-slug>/` by default (a deviation is
  documented in project context, cached in `hex.md › Pointers`). Two plans may
  use the same pipeline ids. A worktree an older version made at
  `.agents/worktrees/<pipeline-slug>/` stays valid until its run is reaped. The
  contract wave is
  the chain `wave`; a pipeline branches from its producers' tips (the wave's,
  or its dependencies'), so it starts from committed contracts, never from a
  moving base. A chain's steps share its worktree and commit on its branch,
  serially.
- **Disjoint file sets.** Concurrently running pipelines own disjoint file
  sets. `worktree commit` is the step agents' only commit path: it stages
  exactly the named paths, refuses a path outside the pipeline's declared set
  (which also keeps a pipeline off contract-wave files), refuses the main
  checkout and a branch under an armed finalize, and commits with
  `--no-verify` and the step trailers (State of record, below).
  A step's `Files:` and `Stubs:` bullets both count as its files. A named path
  that does not exist is skipped and reported. A step whose `Files:` says
  `none` is recorded as an empty commit, without paths.
- **Plan of record for a commit.** `worktree add` notes the plan file it was
  given. `worktree commit` reads the declared files from that file, so a plan
  edit in the checkout that ran `add` applies at once.
- **Hub and generated files** (lockfiles, baselines, goldens; `/hex-init`
  lists them in project context) are never committed by a pipeline. They
  are regenerated **once, at integration, minimally** (no dependency
  upgrade), as one commit on the feature branch.
- **Job budget**: [`protocol.md` § Worker coordination](protocol.md#worker-coordination).
- **Merge back onto the feature branch, serialized**: one chain at a time in
  `worktree merge-order`'s order, `git merge --no-ff --no-verify`, with **no
  gate and no check** after it ([commits and hooks](verify.md#commits-and-hooks));
  the integration gate runs once, after the last merge and the hub-file
  regeneration ([the two gates](verify.md#the-two-gates)). `merge-order`
  re-validates each chain's own commits against its declared set; a chain
  with files outside it is not merged until the plan's table justifies them
  or the pipeline is re-scoped.
- **Merge conflict playbook** — on a merge conflict the orchestrator judges
  the collision semantically (a real design conflict versus a textual
  overlap) and applies at most **one** fix pass on the feature branch. It
  does not loop past the one pass, force-push, or rebase a published
  pipeline branch, because each of those rewrites work another chain built
  on. A resolution stages only the resolved paths, by name
  ([universal rule 5](workers.md#universal-worker-protocol)), and before
  committing checks that the merge adds no file absent from both parents.
  The check runs under any POSIX `sh`:

  ```sh
  list=$(git -c core.quotePath=false diff --cached --no-renames --name-only --diff-filter=A HEAD) && printf '%s\n' "$list" | { n=0; bad=0; while IFS= read -r p; do [ -n "$p" ] || continue; n=$((n+1)); git cat-file -e "MERGE_HEAD:$p" 2>/dev/null || { echo "FOREIGN: $p"; bad=1; }; done; echo "checked $n files"; [ "$bad" -eq 0 ]; }
  ```

  It passes only on exit 0 with a `checked N files` line; a missing line
  or a non-zero exit is a failure. `--no-renames` keeps a foreign file from
  passing as a rename. A `FOREIGN:` file is unstaged and reported, not
  committed. A failing integration gate follows
  [the two gates](verify.md#the-two-gates), not this playbook.
- **Teardown** is the top orchestrator's, never a worker's: `worktree reap`
  removes a worktree only when its branch is merged into the feature branch
  and `git status --porcelain` is empty, through `git worktree remove`
  (`--force` only for a clean tree git refuses, as it does one holding a
  submodule), then deletes the branch; it never deletes a path recursively
  and reports everything it keeps
  ([`resources.md` § Worktree cleanup](resources.md#worktree-cleanup) owns
  the daemons and containers a run started). Removing a worktree removes its
  build outputs. The feature branch survives; landing it is the human's step,
  and hex never pushes except `/hex-finalize`'s force-push of the one branch
  it was invoked on ([`finalize.md`](finalize.md#scope)).
- **State of record.** A step is done when a commit on its chain's branch or
  the feature branch carries both step trailers, `Hex-Step: <step id>` and
  `Hex-Plan: <repo-relative plan path>`. Step ids repeat across plans, so
  another plan's commit never counts. A commit of an older version has no
  `Hex-Plan:`. It counts for a plan only when that plan's pipeline branch
  brought it: a merge names or merged the branch, or only the branch holds
  the commit. `hex next` lists any other such commit as `not counted`; tick
  the step's box if it is this plan's work. One that is on the trunk already
  is listed only when it keeps to the chain's files. A chain is merged when
  its branch tip is an ancestor of the feature branch. The plan table's
  Status column records what git cannot: `failed`, written by the
  orchestrator for a chain that ended in residue, and `merged`, written by
  `reap`. A `failed` pipeline strands its dependents and does not stop the
  run.

**Presence checks, not a version field.** Optional plan fields — the
`Reviewed:` Status line and the `Repo` column — are read by presence: absent
`Reviewed:` ⇒ never reviewed ⇒ a full-branch review. None is an error, and a
plan without them is a permanently valid shape, not a migration backlog.

Which paths git ignores and which it tracks is
[`memory.md` § Version control](memory.md#version-control)'s alone.

**Federation — a plan carrying a `Repo` column.** Everything above is
per repo; a federated plan spans the lead (`.`) and one or more satellite
repos named by the lead's `Federation:` pointers
([`memory.md`](memory.md#the-three-sections)). Absent a `Repo` column every
clause below is inert and single-repo behaviour is byte-identical.

- **`Repo` column** — the plan table's second column names the repo
  each pipeline runs in: a Federation key, or `.` (the empty-cell default)
  for the lead. `Expected Files` are **repo-relative to that repo**, because
  merge-time re-validation runs `git -C <repo> diff --name-only`. A pipeline
  lives in one worktree, so it runs in one repo; a cross-repo split is at
  pipeline grain. No schema-version marker — the column's presence is the
  signal.
- **Pre-flight access invariant** — no cross-repo mutation (branch,
  worktree, commit, back-pointer) occurs until, for **every** Federation key
  the plan uses, six halting clauses pass. It is a **barrier over all keys,
  not a per-repo gate**: a partially accessible or partially writable cluster
  produces zero writes.
  - (i) `git -C <path> rev-parse --show-toplevel` **must equal `<path>`** —
    `git -C` walks *up*, so a non-repo path nested in another repo silently
    reports the enclosing repo (the one clause here whose omission is silent).
  - (ii) `git -C <path> rev-parse --path-format=absolute --git-common-dir`
    **must differ from the lead's** — equality means `<path>` is another
    *worktree of the lead*, not a separate repo.
  - (iii) `git -C <path> status --porcelain` must succeed (hex's own
    uncommitted back-pointer never counts as blocking).
  - (iv) a **non-destructive write probe** must succeed — a zero-byte file
    created and removed under `<path>/.agents/`, plus
    `update-ref refs/hex/write-probe HEAD` created and deleted — because
    (i)–(iii) prove readability only and every federated write comes later.
  - (v) the repo's trunk must resolve, per the trunk discovery order of the shared-slug rule below.
  - (vi) `git -C <path> check-ignore -q .agents/worktrees/` must succeed — a
    satellite may never have run `/hex-init` (exempt there), so nothing
    guarantees the path is ignored; on a miss, halt and offer to add
    `.agents/worktrees/` — and only that line
    ([`memory.md` § Version control](memory.md#version-control)).

  Any failure **halts** with an `Error:`/`Fix:` pair carrying a pasteable
  `--add-dir` relaunch line — never degrade, never skip a repo. The outputs
  are **echoed per key** into the announce block so clause (i) is auditable.
  The step-by-step procedure is `/hex-execute`'s (Dispatch step 1) and
  cross-references this invariant; satellite worktree creation and merge serialization depend on it.
- **Shared-slug branch rule** — `<plan-slug>` is the git-level join
  key and is **identical in every participating repo**. The lead resolves its
  feature branch unchanged (above). A **satellite always creates
  `hex/<plan-slug>` from its own trunk, never from a checked-out non-trunk
  branch** — the checked-out-branch clause is suspended for satellites; a
  satellite found on a non-trunk branch is announced at the gate as unrelated
  in-flight work. **Trunk is discovered, never assumed to be `main`**, in the
  pre-flight, in order: (1)
  `git -C <path> symbolic-ref --short refs/remotes/origin/HEAD`, stripping
  the remote prefix, authoritative when present; (2) else the trunk documented
  in that repo's **project context**, read explicitly (reading
  its swarm memory is forbidden: [`memory.md`](memory.md#destination-of-knowledge)); (3) else **halt and ask**, naming the repo. Whatever (1)
  or (2) yields must exist as a local ref
  (`git -C <path> rev-parse --verify refs/heads/<trunk>`) or the same halt
  fires. The resolved trunk and its source are echoed in the pre-flight line.
- **Satellite worktree mechanics** —
  `git -C <path> branch hex/<plan-slug> <base>` (the frozen base SHA from the
  plan's `Repos:` ledger — never a branch name), then
  `git -C <path> worktree add .agents/worktrees/<plan-slug>--<pipeline-slug> hex/<plan-slug>--<pipeline-slug>`.
  The worktree lives under the **satellite's** own `.agents/worktrees/` — the
  owning repo records the checkout and already gitignores that path. Removal
  and branch delete after merge, as today. hex never fetches.
- **Merge serialization spans repos** — **one merge in flight at a
  time, across all repos.** *Correctness* needs only per-repo serialization
  (each merge moves the base under the next); global one-at-a-time is an
  operability choice — one sequential orchestrator, resume reconstructible
  from the Status column — and is the first rule to relax if merge
  wall-clock ever dominates. Each merge is `git -C <repo> merge --no-verify`
  onto that repo's `hex/<plan-slug>`, with no gate after it. The owning
  repo's documented verification, read by an **explicit `Read`** of that
  repo's project context (never ambient — `--add-dir` does not load a
  satellite's `CLAUDE.md`), runs at the integration gate, as a row of the
  cross-repo table ([Verification](verify.md#verification)). The job budget
  is per repo.
- **`Hex-Plan:` commit trailer** — every commit hex makes in a
  satellite carries `Hex-Plan: <remote-slug>:<repo-relative plan path>` in the
  trailer block. Ordinary git-trailer syntax, no new format,
  `git interpret-trailers`-compatible, recoverable via
  `git -C <repo> log --grep`. The pipeline is derivable from the branch
  name, not the trailer. This is the only satellite-side record of the plan —
  there is never a plan copy. The prefix names another repo's plan: a lead
  commit carries the path alone (State of record, above).
- **`(Repo, path)` disjointness key** — the concurrent-pipeline
  invariant above ("disjoint file sets") compares **`(Repo, path)` pairs**,
  not bare paths: `Expected Files` are repo-relative, so satellites routinely
  declare textually identical paths (`Cargo.toml`, `src/**`) that are
  nonetheless disjoint across repos — FM5's free parallelism. Merge-time
  re-validation is unchanged and already repo-scoped (`git -C <repo> diff
  --name-only` against that pipeline's satellite-relative set). Vacuous
  single-repo: every pair is `(., p)`. The plan-time set-intersection check
  states the same key — see [`decompose.md`](decompose.md).
- **One frozen base per participating repo** — the frozen-base rule
  above is per feature branch, and the shared-slug rule gives a federated plan one feature
  branch per repo, so there are **N frozen bases**, one per participating
  repo, **all resolved together in the pre-flight pre-gate step** — never lazily at
  first touch, which would branch a satellite pipeline from a moving
  baseline. Each is **persisted as a full 40-character SHA in the plan's
  `Repos:` ledger** so resume, review, merge-time re-validation and
  convergence all read the same `<base>` rather than re-resolving a trunk ref
  that may have moved. A pipeline's base is its own repo's row.
