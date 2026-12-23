# hex Decomposition

A topic file of the hex swarm protocol; the spine is
[`protocol.md`](protocol.md).

## Parallel-by-default decomposition

A plan is a few **pipelines** cut along contracts. A pipeline is an ordered
chain of **steps** in one worktree; each step is a fresh agent with a small
brief. Inside a pipeline: serial, shared state, no merge, no review, no gate
between steps. Across pipelines: parallel, sharing only contracts.

- **Cut pipelines along contracts** — a directory, module, package or
  data-model boundary whose interface can be fixed up front — never by
  user-facing feature slice. Where no contract can be fixed up front, the
  work is steps of **one** pipeline. Splitting into steps is cheap; splitting
  into pipelines buys parallelism and is done only where a contract allows it.
- **Step sizing is by context, never by risk.** A step is what one fresh agent
  holds comfortably in a small brief. Split a pipeline into more steps to keep
  contexts small, never to add a check.
- **Every pipeline declares its expected file set at planning time.** Two
  pipelines may run together only if their file sets are disjoint. Two tasks
  that need the same file are steps of **one** pipeline, or of pipelines
  ordered by `Depends on`: the later one branches from the earlier one's tip.
  **When the plan carries a `Repo` column** the comparison is over
  `(Repo, path)` pairs — satellites routinely declare textually identical
  repo-relative paths that are disjoint across repos; with no `Repo` column
  every pair is `(., p)` (same key, worktree side:
  [Pipeline worktree mechanics](worktree.md#pipeline-worktree-mechanics)).
- **Hub and generated files belong to no pipeline** — lockfiles, baselines,
  goldens (`/hex-init` lists them). They are regenerated once, minimally, at
  integration.
- **Contract wave first.** Stubs **plus contract tests** for every pipeline,
  committed once by the first chain, `wave`, which every pipeline runs after.
  A pipeline cannot commit a contract-wave file outside its own declared set
  (`hex worktree commit` refuses it); a step that needs a contract changed
  returns `infeasible`, and the orchestrator re-plans.
- **Small task = one pipeline.** No contract wave (one worktree still); one review call; the
  integration gate is the only gate before `/hex-finalize`.
- **Marks, rare.** The plan's `Marks` cell is empty, `hard` (the pipeline's
  steps start at `standard-high`; at most 1 pipeline in 4) or `review` (the
  pipeline is reviewed on its own before it lands). Everything else runs at
  `standard`; only the orchestrator escalates ([`models.md`](models.md)).
- **The Parallelization table** carries one row per pipeline:
  `Pipeline | Repo | Scope | Expected Files | Wave | Depends on | Marks | Status`.
  `Repo` is present only in a federated plan; `Scope` cites the C-/S-IDs the
  pipeline delivers; the pipeline's steps are an ordered list in the plan.
  Statuses are `pending | active | merged | failed`. Legacy `Size`, `Review`
  and `Verify` columns and dotted sub-rows are read and ignored.
- **Launch on dependency-ready; waves are a derived reporting view.** A
  pipeline is in wave N iff every pipeline it depends on sits in an earlier
  wave and N is minimal; wave 1 = no dependencies. A pipeline becomes eligible
  the instant every pipeline in its `Depends on` has committed all its
  steps; it branches from their tips. `hex next` derives the ready set,
  critical path first, within the width
  ([Worker coordination](protocol.md#worker-coordination) owns the width and
  the build-job budget). Merge stays serialized in a valid topological order
  (`hex worktree merge-order`).
- **The critical path** — the longest dependency chain — is identified and
  marked; it bounds wall-clock time no matter how wide the waves are.
- **Under-parallelization is justified, never silent**: fewer parallel
  pipelines than file-disjointness allows carries a one-line justification in
  the plan's Parallelization section.
- **Progress surface.** Live state comes from `hex next`: steps left,
  the ready batch, complete, merged, failed and stranded chains. Surface only,
  never speculative re-execution.
- **Run history is git's.** Each step is a commit with the step trailers
  ([State of record](worktree.md#pipeline-worktree-mechanics)) and each merge
  a `--no-ff` merge commit on the feature branch, so bisection needs no log.
  A `## Schedule log` an earlier run wrote stays as it is; no run appends to
  it.
- **Failure cascade — a `failed` pipeline blocks its dependents without
  stopping the run.** The ready-set rule already makes a dependent of a
  `failed` pipeline ineligible, and independent siblings keep flowing.
  Strandedness is derived, never stored: one pass over the static `Depends on`
  edges at report time, no fifth status. Report the failed pipeline(s) first,
  then one line per stranded pipeline naming its **direct** blocker —
  `P7 — blocked by P4 (stranded) ← P2 (failed)` — plus what did complete, read
  from the plan's `Shippable after wave` line. **A run that ends with a
  non-empty stranded set never presents a green final gate as plan completion
  and never reaches the plan's terminal review state** — `done`, or `landing`
  for a plan carrying a `Repo` column; `/hex-review` remains the sole writer
  of that state and gains this precondition.
