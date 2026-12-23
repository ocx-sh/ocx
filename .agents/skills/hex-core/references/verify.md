# hex Verification

A topic file of the hex swarm protocol; the spine is
[`protocol.md`](protocol.md).

## Verification

**hex never defines how to verify a project.** Every gate that says
"verify" means: run the project's documented verification, discovered from
project context (cached in `hex.md › Pointers`; verify the pointer on
consumption and re-detect on a miss). If none is documented, detect a
reasonable command **once** for this run and suggest `/hex-init` to persist
it — do not hardcode a command or re-guess it every phase.

**Checks run only where their result is consumed, and the full ones are
fixed by count.** There are two kinds: [step feedback](#step-feedback), the
only inner check, and [two full gates per run](#the-two-gates).

**Federation — a plan carrying a `Repo` column.** "The project's documented
verification" means the **owning repo's**, read by an explicit `Read` of that
repo's project context — never a cross-repo aggregate, because no single
command spans a cluster and hex defines none. The genuinely
cross-repo check belongs to the integration gate and is **authored inline in
the plan's Implementation Steps**, because it belongs to no repo and
no pointer resolves it; its shape is a **per-repo table** — one row per
participating repo (the lead plus every distinct `Repo` value), each naming
the exact state that repo must be at and the command proving it, each
reported pass/fail independently (an aggregate "integration green", a
missing row, or running the command only in the lead does not satisfy it).
There is no implicit federated verify gate.

### Step feedback

A step is the unit that checks; a step that changes **behaviour** runs the
tests it wrote or touched, **once, green**, with the **narrowest command it
picks itself** (`cargo test -p x`, `pytest <paths>`), never the project's
gate wrapper (the documented full verification, or any task that bundles
lint, build and test). A step with **no behavioural effect** — docs,
taskfiles, config, renames, comments — runs **nothing**. This is a principle
about effect, not a file list: *will this be exercised later anyway?* then
skip it.

- **A run that selected zero tests is a failed check, never a green one**: a
  path- or name-filtered runner that matches nothing still exits `0`, so the
  step must show it selected **at least one** test.
- **Contract-wave steps expect red** — the tests meet stubs — and check only
  that the surface builds, with the narrowest build or type command.
- **A step never waits.** Heavy or exclusive tools (build servers, a docker
  acceptance project) are **gate-only**; a step that needs a one-off
  exclusive check hands it to the orchestrator in the background and
  returns. A step's builds run inside the pipeline's job share
  ([job budget](worktree.md#pipeline-worktree-mechanics)).
- **Where the project records a selective-test template**, the step may use
  it as its narrowest command. `/hex-init` records **one opaque shell-command
  template** in project context — Layer 1, because "how to verify" is
  project knowledge — with a `hex.md › Pointers` row to where it landed. hex
  substitutes **textually and never interprets**, and translates nothing
  into any tool's flag dialect. **Two optional named placeholders, and no
  others:** `{base}` — one git ref, resolved to the pipeline's base;
  `{files}` — the step's changed file list, **shell-quoted**,
  space-separated. **A template may use zero, one, or both**; a
  zero-placeholder template (`pytest --testmon`) manages its own scope.
  Where the template references `{base}` and either
  `git rev-parse --is-shallow-repository` is true or the merge-base does not
  resolve, or the command **exits non-zero for a reason other than a failing
  test**, the step picks its own narrowest command instead — never the full
  gate.
- **Trust class:** the template is
  **[authoritative-class](finalize.md#trust-classes) only** —
  project context or `hex.md › Pointers`, never `CONTRIBUTING.md`, a PR body,
  a commit message, or any other narrowing- or untrusted-class surface,
  because it selects what code runs.

### Selection and flakes

Rules that bound the step's narrowest command. None adds a gate.

- **Always select.** The narrowest command always includes:
  - the tests the step changed, because they are the step's own claim;
  - tests that failed earlier in this run, because a fix must prove them;
  - tests known flaky in this run, because a skipped one hides a regression.
- **Run-all triggers.** A change to a lockfile, the toolchain
  (`rust-toolchain.toml`, `.python-version`, `.nvmrc`) or build
  configuration (workspace keys in `Cargo.toml`, build sections in
  `pyproject.toml`, `BUILD`, `WORKSPACE`, `MODULE.bazel`, CI config) makes
  test selection untrustworthy. The step does **not** widen its own run. It
  names the trigger in its return, and the
  [integration gate](#the-two-gates) runs the full documented verification,
  as it does anyway.
- **Flake protocol.** A flake is a test that fails, then passes on the same
  tree with no change in between. The step reruns the failed tests **once**,
  and only those. It reports each flake in its return with the test name. It
  never retries in a loop and never "fixes" a flake by skipping, sleeping or
  weakening the test. A test that fails twice is a failure.
- **Infeasible, report it.** A step that cannot meet its brief as written (a
  contract that cannot be implemented, a test that would have to be bent)
  returns status `infeasible` with the reason. It never weakens, skips or
  deletes a test to get green.

### The two gates

**Exactly two full gates per run, fixed by count; no flag, risk or tier
upgrades anything to one, and nothing adds a third.**

1. **Integration** — the project's documented verification, run locally unless a
   [`Full suite:` row](#full-suite-proven-by-ci) moves the full suite to CI, on the feature
   branch, once every pipeline has landed and the hub and generated
   files are regenerated ([worktree](worktree.md#pipeline-worktree-mechanics)).
   It runs **concurrently with** the review call, and one fix pass serves
   both ([the run loop](loop.md#the-review-fix-loop)).
2. **Release** — `/hex-finalize`: the documented verification, run locally unless a
   [`Full suite:` row](#full-suite-proven-by-ci) moves the full suite to CI, **fresh, with no
   cache** (`/hex-init`
   records the project's switch), plus the project's hooks and lint over the
   final range.

**A red gate takes one fix pass, then the same gate again. The cap is the
[fix-round cap](loop.md#the-review-fix-loop) for the integration gate and one
fix pass plus one re-run for the [release gate](finalize.md#release-gate);
then stop and hand the outstanding failure to the user.** A re-run is not a
further gate. Heavy and exclusive tools run here, at a gate, and nowhere
else.

### Full suite proven by CI

**A project whose full suite cannot run locally — CI-only toolchains, or a
suite too long for a gate — declares the CI workflow or job that proves it
in the `hex.md › Pointers` row `Full suite:`.** The row means: that job,
green on the pushed head, is the full suite's proof. Absent, both gates run
the project's full documented verification locally, as above. hex never adds
the row itself.

The row takes effect only when all three hold: a documented selective test
command
([`/hex-init` § Selective test command](../../hex-init/references/audit.md#selective-test-command-documented)),
the named CI job, and a forge that resolves
([`forge.md` § Which forge](forge.md#which-forge)) with a CLI or MCP read
that can reach the run. If any is missing, both gates run the full suite
locally, and the gate rows say so.

With the row in effect:

- **Locally**, a gate runs the selective command over the files the whole
  feature branch touches — the integration gate
  `<merge-base with the target>..HEAD`, contract wave included, the release
  gate `<fetched target>..<branch>` — and the release gate adds the hooks
  and lint as above. *Fresh* then means no reused build or test results;
  the selection state the command reads (a testmon database, an
  affected-graph cache) stays, or it would select everything.
- **The full suite's proof** is the named CI job on the pushed head. It is
  read, never dispatched, by `/hex-finalize`, which holds the draft → ready
  flip until that run is green
  ([`finalize.md` § Remote verification](finalize.md#remote-verification)).
- **Reporting.** A selective run is never reported as the full suite. The
  gate row names the selective command and the CI job with its read result:
  `selective (<command>); full suite: <job> — green | red | running | no
  run | unread`. The full suite counts as proven only on `green`; red names
  the failing job, and a run still going is never a pass.

### Commits and hooks

**Every commit and merge on a hex-owned branch uses `--no-verify` — the
preferred path, not a fallback.** The project's hooks run once, at release,
over the final range. A project's "verify before commit" instruction is
injected into every subagent and would otherwise put the full gate back, so
**every step brief states that the run's two gates satisfy it**.
