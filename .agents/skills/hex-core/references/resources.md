# hex resource knob sheet

## Scope

**Conditional-load: read this file only when a run will build or test in
parallel.** A parse-only project (arcana's own `grim build <skill-dir>`)
never reaches it.

**This is a knob sheet plus three rules.** The sheet records what a tool's
knob is *called* and where its artifacts land — never which value a project
should choose, and never which command it should run. **hex never defines
how to verify a project**: that rule has one home, in
[`verify.md` § Verification](verify.md#verification), linked here and never
copied.

## Job budget

**Parallel builds share one build's budget:** live pipelines × jobs per
pipeline ≤ the project's single-build jobs (its own build config; `/hex-init`
records it). The orchestrator sets each pipeline's job knob (the sheet below
names it) to `floor(single-build jobs / live pipelines)`, at least 1, in the
step brief. RAM then stays at about one build with no measurement. Shared
caches do not substitute: a project can have them and still serialize.

## Gate-only tools

Heavy or exclusive tools (build servers, container-backed acceptance
projects, full suites, anything that cannot share a host with a second copy
of itself) run **only at a gate**. A step that needs a one-off exclusive
check hands it to the orchestrator in the background and returns. It does not
wait for the result.

## Never wait

**A worker never waits on a lock, a gate or a poll — it returns.** No shipped
text and no learned project lesson may add a worker-side lock or semaphore;
`/hex-init` flags one it finds in project memory or brief files. The
orchestrator's main loop only dispatches and merges; anything slow runs in
the background.

## Worktree cleanup

**Whoever creates a worktree removes it** when the work lands, with its build
outputs: the worktree's artifact directory (sheet below). It stops the
daemons and removes the containers it started by rules 2 and 3 and nothing
else; any other path outside the worktree is reported, never deleted. Rules:

1. **Delete only what this run created.** A target that does not resolve —
   after symlink resolution — under the run's own worktree or scratch root
   is reported and skipped. Another run's leftovers are swept and reported,
   never deleted. Ambiguity means report, not delete.
2. **Containers: by name or label only**
   ([universal rule 12](workers.md#universal-worker-protocol)). Remove the
   names this run gave, or run `docker container prune -f --filter
   label=<the run's label>` where the run set that label. Where it set
   neither, report the leftovers and delete nothing. Never `docker system
   prune -f --volumes` — it destroys unrelated work on the machine.
3. **Daemons stop with the worktree** (`./gradlew --stop`), so no daemon
   outlives the tree it serves.
4. **No recursive path deletion; removal goes through the VCS.** Remove a
   worktree only with `git worktree remove`, never by deleting its
   directory. First verify it clean: `git -C <path> status --porcelain`
   prints nothing — no tracked modifications, no untracked non-ignored
   files; ignored build output does not count. Dirty: report the paths
   and leave the worktree (rule 1), never force it. Clean: run
   `git worktree remove <path>`, and only if git refuses a clean tree
   (it always refuses one that contains a submodule) repeat it with
   `--force`; then `git worktree prune`. Removal deletes the tree's
   ignored build outputs with it. Put other transient files under the
   run's scratch root, so nothing outside a worktree needs deleting;
   whatever still lies outside is reported, never deleted by the run.

## Per-ecosystem knob sheet

What the orchestrator sets per pipeline. **Every cell names a knob, never a
value a project should choose.**

| Ecosystem | Parallelism default | Cap knob | Per-worktree artifact | Share / redirect | Retention |
|---|---|---|---|---|---|
| cargo | `-j nproc` | `CARGO_BUILD_JOBS`, `[build] jobs` | `target/`, 2–20 GB | do **not** share the target dir; `sccache` + `SCCACHE_BASEDIRS`; `build.build-dir` moves intermediates to a separate dir without shrinking them | `cargo sweep --time N`; delete with the worktree |
| nextest / `cargo test` | ncpu | `--test-threads`, `--jobs`, `RUST_TEST_THREADS`, `threads-required` | tempfiles under `TMPDIR` | `TMPDIR` | — |
| pytest | xdist `-n auto` | `-n K` | `/tmp/pytest-of-*`, `.hypothesis`, `.coverage.*`, reports | `--basetemp`, `TMPDIR`, `HYPOTHESIS_DATABASE_FILE` | `tmp_path_retention_policy=failed`, `count=1`; `coverage combine && erase` |
| Jest | `cores-1` | `--maxWorkers`, `--workerIdleMemoryLimit` | `cacheDirectory` (OS tmp) | per-worktree `cacheDirectory` | `--clearCache` |
| Node deps | — | — | `node_modules`, ~2 GB | pnpm store + `node-linker=hardlink` | `pnpm store prune` |
| tsc | one V8 heap per process | `NODE_OPTIONS=--max-old-space-size` | — | — | — |
| Gradle | workers = ncpu; one daemon per JVM-args combo | `--max-workers`, `maxParallelForks`, `--no-daemon` | `.gradle/` | identical `org.gradle.jvmargs`; `~/.gradle/caches` shared | `./gradlew --stop` at cleanup |
| Go | `-p NumCPU` | `GOFLAGS=-p=K` | — | `GOCACHE` / `GOMODCACHE` shared by default | `go clean -cache` |
| Bazel | one server per output base; each defaults to all host CPUs and most RAM | `--local_resources`, `--max_idle_secs` | one `--output_base` per worktree | `--disk_cache` shared; `--output_user_root` and repo cache shared | `bazel shutdown` + `clean --expunge` at cleanup |
| Docker / testcontainers | — | — | containers, anonymous volumes, build cache | name every container the run starts with a run prefix, or label it | remove by name, or a label-filtered container prune, at cleanup |
| Playwright | — | — | 1.2 GB of browsers *if* `PLAYWRIGHT_BROWSERS_PATH=0` | leave the default `~/.cache/ms-playwright` | — |

A Bazel server is a heavy tool: its server per output base is gate-only
([above](#gate-only-tools)) unless the orchestrator has divided
`--local_resources`.

Do not export `CI=1` (or `CI=true`) in inner-loop step commands: many tools
switch to slower or non-interactive CI behaviour under it.

`/tmp` is commonly a tmpfs sized at half of RAM: test artifacts written
there are memory. Point `TMPDIR` at a disk-backed directory where a suite
writes a lot.
