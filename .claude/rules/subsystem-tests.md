---
paths:
  - test/**
---

# Test Subsystem

Pytest acceptance tests at `test/`, each session against its own ephemeral zot registries.

## Design Rationale

Pytest (not Rust integration tests): acceptance tests exercise the real compiled binary against a real OCI registry — catches what mocked unit tests miss. Every pytest session starts its own **zot** registries (`pytest_configure` in the xdist controller, `test/src/zot.py`) on kernel-chosen ports, so concurrent sessions and Bazel targets share no registry state; xdist workers inherit the exported ports. UUID-prefixed repo names isolate inside the session's registry, no per-test cleanup. Pattern catalog → `arch-principles.md`.

## Structure

| Path | Purpose |
|------|---------|
| `test/tests/conftest.py` | Function-scoped fixtures (ocx, published_package, etc.) |
| `test/conftest.py` | Session-scoped fixtures (registry, ocx_binary) + `pytest_configure` / `pytest_unconfigure` (the zot stack) |
| `test/src/runner.py` | `OcxRunner`: subprocess wrapper with test isolation |
| `test/src/assertions.py` | Cross-platform assertion helpers |
| `test/src/helpers.py` | `make_package()`: build + push test packages |
| `test/src/registry.py` | OCI registry helpers (fetch manifest, extract platforms) |
| `test/taskfile.yml` | Task runner (default, quick, parallel, smoke, scoped; suite floor/ceiling checks) |
| `test/SUITE_FLOOR`, `test/SKIP_CEILING`, `test/XFAIL_CEILING`, `test/CONFORMANCE_FLOOR` | Plain-integer floor files the run is bracketed by (below) |

## Key Fixtures

| Fixture | Scope | Purpose |
|---------|-------|---------|
| `registry` | session | **zot** on a free port the session started (referrers-capable primary; `OCX_TEST_REGISTRY_PORT` is exported by `pytest_configure`, never read as an override) |
| `mirror_registry` | session | localhost:5001 registry:2 (mirror-test target; port override `OCX_TEST_MIRROR_PORT`; skips with a `no docker:` reason only on a job that declares `OCX_TEST_NO_DOCKER=1`, else a missing `docker` CLI or a dead service fails) |
| `legacy_registry` | session | localhost:5001 registry:2 — referrers-**negative** fixture (no Referrers API) for `test_referrers_capability.py` (#106); same service, same skip rule as `mirror_registry` |
| `ocx_binary` | session | Path to compiled `ocx` binary |
| `ocx_home` | function | Isolated temp dir for `OCX_HOME`; teardown gives directories under `tmp_path` their write permission back (read-only packages) |
| `ocx` | function | `OcxRunner` instance with test isolation |
| `unique_repo` | function | UUID-prefixed repo name (e.g., `t_a1b2c3d4_test`) |
| `published_package` | function | Pre-built + pre-pushed test package (v1.0.0) → `PackageInfo` |
| `published_two_versions` | function | Two versions (v1.0.0, v2.0.0) → `tuple[PackageInfo, PackageInfo]` |

**Registry topology (#195):** primary `registry` is **zot** because it serves the OCI 1.1 Referrers API natively — distribution's `registry:2`/`registry:3` do NOT (no `OCI-Subject` on push, 404 on `/v2/<name>/referrers/<digest>`), and OCX is referrers-only with no tag-schema fallback (#106). The single `registry:2` instance (`mirror-registry`, 5001) is both the mirror-test target and the permanent referrers-unsupported negative fixture. `test_referrers_smoke.py` proves the round-trip. Referrers push/list helpers: `src/registry.py`.

**Ephemeral zot.** `pytest_configure` (`test/conftest.py`, `test/src/zot.py`) starts the `registry`, `target` and `prod` zot instances from the project toolchain (`zot` on `PATH`, or `OCX_TEST_ZOT`; under Bazel `@tools//:zot` is a `data` input of every target), each with `http.port: "0"`. Port is parsed from zot's info-level log line; instance is up when `GET /v2/` answers 200 within 60 s, else `pytest.UsageError` names the log. Exports `OCX_TEST_{REGISTRY,TARGET,PROD}_PORT` and `OCX_INSECURE_REGISTRIES`. Skipped in xdist workers, for `--collect-only`, with `OCX_TESTS_NO_REGISTRY=1` and for the lint tier (`test/lint/`). A killed pytest leaves no zot: POSIX watchdog child holds a pipe and kills the process groups on EOF (no `preexec_fn`); Windows runs zot in a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. Only the `registry:2` mirror and the Sigstore stack still use Docker: `mirror_registry` / `legacy_registry` start the compose `mirror-registry` service on first use, `sigstore_stack` starts the `sigstore` profile. **`OCX_TEST_NO_DOCKER=1`** is the one switch that skips them: read in `skip_without_docker` (`test/src/helpers.py`) before any reachability probe; reason starts `no docker:`. A job declares it (deep tier's macOS and Windows legs via `acceptance.yml`'s `no-docker` input, `scripts/windows_local.sh` for the local Windows host), never inferred: unset, a missing `docker` CLI, dead daemon or silent service is a red, so Linux stays strict. CI needs `zot` on `PATH` (`setup-ocx`) and nothing else on a runner with no Docker.

**Sharding and the merged floor.** `scripts/accept_shard.py` splits `test/tests/test_*.py` (sorted by stem, shard `I` of `N` takes `modules[I::N]`, `I` 0-based); `task bazel:test:accept SHARD_COUNT=N SHARD_INDEX=I` and `task test:accept:native SHARD_COUNT=N SHARD_INDEX=I` both use it, so a module lands in the same shard on either path. Selector reads the flags first, then Bazel's `TEST_TOTAL_SHARDS` / `TEST_SHARD_INDEX` (touching `TEST_SHARD_STATUS_FILE` when set); exit 2 = bad request (count below 1, index outside `0..N-1`, one half of a pair), exit 1 = empty selection. A shard is a subset, so floors are never evaluated per shard: each writes its own JUnit file under `target/accept/junit/`, and `task test:accept:floor JUNIT_DIR=<dir>` (`scripts/accept_floor.py`, plus `conformance_floor.py`) applies `SUITE_FLOOR`, the ceilings and the conformance floor over the merged directory. Reports are named `shard-<I>-of-<N>.xml`; `EXPECT_SHARDS=N` requires indices `0..N-1`. Empty directory is red, as is a shard index past the module count. A skip / xfail ceiling more than `CEILING_SLACK` (2, in `scripts/accept_floor.py`) above its measured count is red too: lower it to the measured value, leave no room.

**Windows from WSL.** `task -x test:windows-local MODE=accept [SHARD_COUNT=N SHARD_INDEX=I] [EXE=<ocx.exe>] -- <pytest args>` (`scripts/windows_local.sh`) runs the suite on the Windows host without a CI round-trip: cross-builds the gnullvm `ocx.exe` (`cross:test:bin`) unless `EXE` is given, stages the git working tree to `%USERPROFILE%\ocx-wintest\<checkout>\` (venv and `test/bin` survive between runs), runs `test:accept:native` under `cmd.exe` through the staged `ocx.exe exec zot`; pytest starts its own zot there. Mirror port is `15001`, not 5001: WSL forwards its own compose stack on 5000..5004 to Windows `localhost`, so the default could reach the wrong registry. `-x` makes the exit status the child's (pytest's 1, 4 or 5); without it `task` reports 201 for any failed command. Exit 69 = not WSL with a `cmd.exe`, 2 = shard request the selector refuses, 64 = malformed call. `MODE=unit` runs the `cross:test:bundle` bundle instead, with one optional substring after `--`. Reports return to `target/windows-local/junit/`. `-n auto` through WSL localhost forwarding flakes now and then (WinError 10054): rerun the failed tests once before investigating.

## OcxRunner API

```python
runner = OcxRunner(binary, ocx_home, registry)
runner.run(*args, format="json", check=True)  # Run command, assert success
runner.json(*args)                             # Run + parse JSON stdout
runner.plain(*args)                            # Run without --format flag
```

Env: `OCX_HOME`, `OCX_DEFAULT_REGISTRY`, `OCX_INSECURE_REGISTRIES` set per instance.

## PackageInfo

Returned by `published_package` / `published_two_versions`:

| Field | Example |
|-------|---------|
| `repo` | `"cmake"` |
| `tag` | `"1.0.0"` |
| `short` | `"cmake:1.0.0"` |
| `fq` | `"localhost:<port>/cmake:1.0.0"` |
| `marker` | UUID-based unique string |

## make_package()

Creates, bundles, pushes, indexes test package:

```python
pkg = make_package(ocx, repo, tag, tmp_path,
    bins=["hello"],          # Binary names (default)
    env=[...],               # Custom metadata env entries
    cascade=True,            # Auto-tag latest/major/minor/patch
    size_mb=0,               # Random padding for progress bar tests
)
```

**Default env visibility in tests**: `make_package()` defaults env entries to `"visibility": "public"` (see `test/src/helpers.py` lines 160–165), matching in-tree mirrors and acceptance tests that verify env resolution. Tests asserting env output in `consumer` mode rely on this default. Tests for `private` or `interface` entries pass explicit `visibility` in the `env` list.

## Assertion Helpers

- `assert_path_exists(path)` — exists (file, dir, or symlink)
- `assert_dir_exists(path)` — is directory
- `assert_symlink_exists(path)` — is symlink or Windows junction
- `assert_not_exists(path)` — not exist and not symlink

**Always use `assert_symlink_exists()` instead of `path.is_symlink()`** for Windows junction compat.

## Test Isolation

- **Per-test OCX_HOME**: each test gets isolated `tmp_path` as `OCX_HOME`
- **UUID repo names**: `unique_repo` prevents collisions in the shared registry
- **Shared registry**: session-scoped; all tests push/pull the same instance
- **Minimal env**: OcxRunner strips ambient env; only PATH, HOME, OCX vars

## Running Tests

```bash
task test              # Build + registry + all tests
task test:quick        # Skip rebuild
task test:parallel     # pytest-xdist (-n auto)
task test:smoke        # The smoke tier only (-m smoke), ~5 s
task test:scoped -- tests/test_login.py   # The modules verify:scoped selected; every glob must collect >= 1 test

# Single test (runs prebuilt test/bin/ocx — a copy of Bazel's //crates/ocx_cli:ocx; refresh via `task test` after Rust changes):
cd test && uv run pytest tests/test_install.py::test_name -v
```

## Verification tiers

Four tiers (ADR `adr_test_speed_tiers.md` § C-TIER; plan `plan_test_speed_tiers.md` C-008…C-020):

| Tier | Runs | Trigger | Budget |
|---|---|---|---|
| **T0 lint** | `task test:lint:structure` (pytest over `test/lint/`, uncached) + `scripts/scoped_gate.py --check-coverage` (`task test:rows:check`) | verify phase 1; every `verify:scoped`, regardless of decision (an escalate reaches it through `verify`) | ≤ 140 CPU s summed over the controller and every xdist worker (`OCX_LINT_BUDGET_SECONDS`; wall only backs it up at 5x), floored on `test/LINT_FLOOR`, ceilinged on `test/LINT_SKIP_CEILING` / `test/LINT_XFAIL_CEILING` |
| **T1 inner** | T0 + `task bazel:test:unit` (cached, reverse-dependents — its `rust_doc_test` targets are the doctests) + `cargo clippy -p <crate>` per changed crate + the workspace `rust:doc:ratchet` + `test:smoke` + `test:scoped` over the plan's `acceptance_globs` | `task verify:scoped --force`, per task / review-fix iteration | ≤ 120 s on the first verification after a code-changing edit |
| **T2 full** | `task verify` (both phases, ending in `bazel:test:accept`) | `/hex-finalize`, any `verify:scoped` escalation, commits on `main` | unbounded, measured |
| **T3 deep** | `verify-deep.yml` (its `repo` job calls `deep-repo.yml`) | nightly cron, `workflow_dispatch`, the `run-deep` pull request label | CI, cold disk |

### Lint tier admission (`test/lint/`)

The previous-release `ocx` the nesting tests drive is pinned as `ocx-previous` in `[group.test.tools]`; `test/src/previous_release.py::resolve()` reads `OCX_TEST_PREVIOUS_OCX`, then that toolchain entry (`ocx --project <root>/ocx.toml env -g test`), otherwise **fails** — a skipped nesting proof reads as green. Only a leg that installs no `test` group sets `OCX_TEST_NO_PREVIOUS_OCX=1`, which skips naming that variable.

`test/lint/conftest.py` refuses a lint test that requests `ocx`, `ocx_binary`, `registry`, `mirror_registry`, `legacy_registry`, `target_registry`, `published_package` or `sigstore_stack`; it wraps `subprocess` so an argv resolving under `test/bin/` or spelled `task` raises. `git` and `sys.executable` stay allowed. Session budget `OCX_LINT_BUDGET_SECONDS` (default 140 CPU s, summed over controller and every xdist worker; wall above 5x the budget also reds, wall alone never does). `task test:lint:structure` also floors the collected count on `test/LINT_FLOOR`, as a `cmds:` entry (never `preconditions:`, so `--force` cannot skip it), and caps `skipped` / `xfailed` at `test/LINT_SKIP_CEILING` / `test/LINT_XFAIL_CEILING` through the acceptance tier's `.suite-ceilings`. `test_lint_tier_guards.py` drives both with `pytester` fixtures, red and green.

`test/lint/test_docs_real_packages.py` holds the docs to the real-package table `test/src/real_packages.py` (packages, tags, version output read from `ocx.sh` on its `SNAPSHOT` date): invented or mistyped `<ns>/<name>[:tag]` identifiers, `ocx.sh/<one segment>`, unknown `oci://ghcr.io/ocx-contrib/` repositories, states whose `DECLARED_PACKAGES` name an unknown package or tag, `$REPO_<KEY>:<tag>` in doc scripts, and `text`-fence version output that is not a recorded one. Findings predating the table sit in its shrink-only `BASELINE` (regenerate from the test's own output with an empty set; never add an entry by hand to make a page pass). Refresh the table with network and `OCX_HOME` naming a directory that does not exist yet: `ocx --remote index list <repository>` for tags, `ocx package exec <repository>:<tag> -- <bin> <args>` for output, then edit the literals and `SNAPSHOT`.

The `scripts/tests/` tooling session has the same shape: `OCX_TOOLING_BUDGET_SECONDS` (default 90 CPU s, 180 on hosted runners) caps CPU spent by controller plus every xdist worker; wall above 5x the budget also reds.

### `command` markers and `test/scoped_rows.toml`

Coverage guard (`scripts/scoped_gate.py --check-coverage`, `task test:rows:check`) reds unless: every acceptance module is reached by a `test/scoped_rows.toml` glob or a `@pytest.mark.command(...)` marker; every `crates/ocx_cli/src/command/*.rs` file is named by a marker, a `[verbs]` entry, or falls under `[security]`; `[security]` covers hex config's `reviewer:security` globs. Each reader is floored independently of the globs it checks — a table that collects nothing reds rather than passing vacuously.

**Adding a verb needs a `command` marker** on its acceptance test (`subsystem-cli-commands.md` § Command Summary), or `task test:rows:check` reds naming the file — at T0, before any build is spent.

`test/scoped_rows.toml` carries more than the ADR's original list: `[verbs]` escalates every multi-verb group file (`package`, `config`, `shell`, `self_group`, `index`, `patch`, `direnv`, `launcher`); `[security]` widens to every `build.rs`, `auto_verify.rs`/`verify.rs`, `consent.rs`, `shell_state.rs`, `self_group/{activate,setup}.rs`; every other path under `crates/ocx_cli/` escalates by default (permit-list, not deny-list); `test/lint/**` routes to the lint tier.

### `UNCACHED_MODULES` and the `external` tag

`test/bazel.bzl`'s `UNCACHED_MODULES` lists acceptance modules whose declared input closure `scripts/bazel_tag_guard.py` cannot yet certify complete; each carries `external`, the only tag that stops a cached verdict being reused, so it re-executes on every `bazel:test:accept` run. The list shrinks only by declaring the input, never by deleting a line. **One named residual**: `tests/test_windows_shim.py` — its `_find_shim_binary` fallback reads `target/{release,debug}/` on two adjacent lines, and `scripts/test_diff_guard.py`'s one-line-for-one-line `--allow` admits only a one-line-for-one-line hunk, so dropping both lines at once is refused by design and the only 1:1 rewrite would hide the read from the tag guard instead of fixing it. The module is `skipif(sys.platform != "win32")` as a whole, so on the Linux lane `external` costs one collection and hides no verdict.

`bazel:test:accept` runs its targets **concurrently**, each on zot registries of its own (no `exclusive` tag, no host locks but the per-target arena) — `test/bazel.bzl` § Concurrency. Module-author obligation: a file only some modules read (anything outside `conftest.py`, `src/`, the `tests/` helpers and the compose file) is declared in those modules' `module_data`, not in `:suite_inputs` — importing a helper counts as reading it. `scripts/bazel_tag_guard.py` reds a read its AST derivation can see; a read it cannot see (a `task` recipe, the lock beside a manifest) goes in the guard's hand-kept `HAND_DECLARED_READS` / `IMPLIED_READS`. A module that launches `task` or names by string a path under a `test/` directory holding no `:suite_inputs` member reds `tag-hand-read-unreviewed` until it has a `HAND_DECLARED_READS` entry (empty when review finds no read).

### `--tiered-shapes`

`scripts/test_diff_guard.py` sanctions extra shapes behind one opt-in flag, `task scripts:test-diff-guard -- --tiered-shapes`: a move into `test/lint/`, a new `test/lint/**` module, an added `@pytest.mark.command(...)` marker line, a `test/scoped_rows.toml` / floor-file edit, a fresh `// ported-from:` deletion (C-RUBRIC). Without the flag the guard behaves as before (crate-split DEC-10's default untouched). Whether the marker/config shapes become the default is an open owner decision (`plan_test_speed_tiers.md` § Deferred owner decisions, B2).

## Smoke Tier and Guards

Crate split (`plan_crate_split_workspace.md` DEC-10, C-012…C-014, C-069, C-077) makes the suite an unmodified proof while `ocx_lib` is taken apart. Four mechanisms:

- **`smoke` marker.** One `@pytest.mark.smoke` happy path per visible top-level `ocx` verb
  (25), registry only, never `sigstore_stack` / `identity_token`, never a `sign|attest|verify|cosign`
  test. `test/pyproject.toml` registers the marker and sets `--strict-markers`, so a misspelled
  marker is a collection error, not a silently unselected test. `task test:smoke` runs
  `-m smoke -n auto --dist loadgroup` under a 90 s wall-clock budget (target 60 s);
  `test/lint/test_smoke_coverage.py` reds a verb without a smoke test and a smoke test on the
  signing surface. `task test:scoped -- <glob>...` runs the acceptance modules `verify:scoped`
  selected (`scripts/scoped_gate.py`'s `acceptance_globs`, from `test/scoped_rows.toml` rows
  and `command` markers — moved off `test/taskfile.yml`'s old `SCOPED_ROWS`, C-012); every
  glob must collect at least one test, or the run fails.
- **Floor files.** `test/SUITE_FLOOR` (collected count, only ever rises — in the commit that
  adds the tests), `test/SKIP_CEILING`, `test/XFAIL_CEILING`. A platform with its own counts keeps the three
  in `test/limits/<os>/` (`macos`, `windows`, the `<os>-smoke` sets for `acceptance.yml`'s `marker: smoke` and the `*-release` sets the readiness gate judges), which each `acceptance.yml` merge job reads through `LIMITS_DIR`;
  `scripts/accept_floor.py` with no such file prints the counted cases, skips and xfails and reds, so a
  new platform's first run reports the numbers its limits are committed from. `task test` (and `test:quick` /
  `test:parallel`, which route through it) refuses below the floor before the run and above a
  ceiling after it, both as `cmds:` (`--force` skips `preconditions:`). `test/CONFORMANCE_FLOOR`
  is the minimum count of distinct `--format json` schema roots a full run validated; the
  conformance hook records them per case, with a `conformance_command` property for each
  report validated at exit 0, and `scripts/conformance_floor.py` reads the JUnit
  report and also requires one observed exit-0 document per report leaf of `cli.json` (the `test` taskfile's conformance-floor step and `bazel:test:accept`; a subset run is reported as not floored). That per-leaf check fails a run on the default profile only; a platform profile prints the leaves it did not observe.
- **Diff guard.** `scripts/test_diff_guard.py <base>..<head>` judges crate-split ranges only
  (`task scripts:test-diff-guard`: `merge-base(origin/main)..HEAD`, plus the series' own range when
  given). Not part of `task verify`. A range outside the split, such as the rules_rs
  migration, edits `test/` on purpose. Pass `--tiered-shapes` only on ranges that move or port
  tests (shapes: "Verification tiers" § `--tiered-shapes`); every other range runs without it.
  On a crate-split range it refuses any diff under `test/` except:
  an added `@pytest.mark.smoke` line (and the `import pytest` a module lacked); an added
  `@pytest.mark.xdist_group("<name>")` line — scheduling, the one mark that cannot change
  what a test asserts, and the only way to serialise writers of a registry-wide singleton
  such as the reserved `global` patch-descriptor repository; the group must be a string
  literal, so the slot being joined is greppable; a
  docstring/comment line that carries none of `assert`, `pytest.mark.skip`, `xfail`,
  `parametrize`, `pytest.fixture` or a `def` signature — the keyword check runs before the
  inertness check on purpose, so commenting an assertion out is refused exactly like deleting
  it; a wholly new test function or `Test*` class, or a new
  `test/tests/**/*.py` module (never `conftest.py`, `__init__.py`, `pytest.ini`, `tox.ini`,
  `setup.cfg`); a change to any `test/` file a taskfile invokes (tooling the repo drives —
  `test/scripts/*.sh` and friends — decided by scanning every taskfile's non-prose lines, with a
  file the collected suite *names* still frozen, so `docker-compose.yml` cannot be thawed by the
  task that starts it); edits to `test/pyproject.toml`, `test/taskfile.yml` and the three floor
  files.
  A new def or class is exempt from the line checks but not from the rebinding checks — the
  shapes `scripts/test_diff_guard.py`'s docstring names (that list is the authority; it
  widens as adversaries find shapes). One `--allow <path>:<line>` exempts a single
  one-line-for-one-line hunk (the trampoline blob path, DEC-10 d). The plan's own oracles
  (`test/lint/test_smoke_coverage.py`, `test/lint/test_logging_structure.py`,
  `test/lint/test_no_crate_path_assertions.py`) are the only modules exempt from
  the line checks. Its tests in `scripts/tests/` show every shape red and green.
- **Adding a verb** (`subsystem-cli-commands.md`): its acceptance test carries a `smoke`
  row and a `command` marker, or `test:rows:check` (T0) and
  `test/lint/test_smoke_coverage.py` (T0) both red; `SUITE_FLOOR` rises in the same commit.
- **Export / import modules** (blob directories, `adr_package_export_import.md`): `test_package_export.py`, `test_package_import.py`, `test_package_import_verify.py`, `test_blob_cache.py`, `test_package_copy_from_export.py`, `test_project_export_import.py`, `test_registry_guard.py`, `test_exec_registers_project.py`. Root `export` and `import` and the `cache` group are the added visible verbs, so the smoke count is 25.

## Unit-Test Duration Budget (Rust)

Not this suite — the *unit* suite, recorded here because it is the other half of the bracket around `cargo nextest`; the two are read together.

Every Rust unit test must run in **under 1.000 s**. `task rust:test:duration` (`scripts/unit_test_duration_gate.py`) asserts it over the run log `rust:test:unit` tee'd to `target/nextest/run.log`, inside the same `rust:test:floor` → `rust:test:unit` → `rust:test:ceiling` bracket: the floor step deletes the log, so a duration read there can only be that run's. No lane runs the live gate (its log left with the nextest bracket); its proof runs under `task scripts:self-test`.

- **What a green claims, exactly.** *Every unit test in the nextest run whose log the gate read is under 1 second.* Not every unit test on every platform — `platforms: [linux]`, the guard the sibling floor/ceiling tasks carry because cfg-gated tests make counts platform-dependent. Uncovered legs, named: Linux unit tests run as Bazel `rust_test` targets in `ci:test`, which print no per-test timing. The macOS and Windows legs (`deep-repo.yml`'s `unit-native`) run the cross-compiled test bundle through `task cross:test:run`. `launcher-build.yml` runs three crates through raw `cargo nextest`. A copy of this gate on any of them would be a green nobody could tell from one that never ran — the hole stays named.
- **Hard on CI, advisory elsewhere.** With `CI` set (GitHub Actions always sets it) an over-budget unlisted test fails the run; without it the same findings print and the run exits 0. Wall clock on a shared machine measures a test's neighbours: four tests at 6-190 ms quiet and 12-160 ms on CI measured 1.0-1.2 s on a 32-core box under load 27; allowlisting those files a false reason for tests fast everywhere it matters. No lane runs the live gate, so nothing in CI decides this budget; hard mode is reached only by a `CI=1` run by hand, and the advisory message says so. Both modes print which one they ran in, every run, green or red. Only the budget verdict is advisory: the reader floor and the unbounded-pattern refusal fail in both modes, being wiring faults rather than slow tests. A load-average check is deliberately **not** used — a nextest run saturates the box by design, so load at gate time describes the gate's moment, not the measurement's.
- **What it asserts.** Every timed result line is parsed (`PASS`, `FAIL`, `SLOW`, `LEAK`, `TIMEOUT`, `TRY n FAIL`, `FLAKY n/m`; `[>120.000s]` too), the slowest duration per test id wins, and any test at or above the budget that no allowlist line covers reds the gate, listed slowest first. Every numeric field nextest prints is right-aligned, counter included (`(   1/8215)`). The log comes in three spellings — plain, real `ESC`, and the `^[` plus line-prefix form `gh run view --log` hands you — all read, so a CI run can be investigated by hand.
- **Headroom.** 1.0 s is wall clock on the run's own log. ubuntu-latest measures roughly 2x this project's dev box for scan-heavy tests and worse for process-spawning ones, and a `CI=1` run is the verdict that counts — a test above ~0.7 s there is a latent red. After the current debt rows land fast the slowest unlisted test on CI is about 0.8 s. **The budget is never raised above 1.0 s to buy headroom; 1.0 s is the contract.**
- **Reader floor.** The gate refuses a log holding fewer timed lines than `crates/NEXTEST_FLOOR`, naming both numbers. A subset run, truncated log or nextest grammar reshape leaves a duration reader nothing to complain about — a reader that read nothing prints the same green as a fast suite. No flag lowers it, deliberately.
- **The allowlist.** `crates/NEXTEST_SLOW_ALLOWLIST`, one line per entry (`<binary id> <test name>`, exactly as nextest prints it after the progress counter), `#` comments ignored. A line is an `fnmatch` pattern; one with no metacharacter is plain equality. Use a pattern only for a family slow for one structural reason — `ocx_shell *live_*` is the whole live-interpreter family as one line that cannot rot into a dozen stale ones, spans both module paths the family lives in, and is anchored on the `live_` convention so an ordinary `ocx_shell` test that goes slow is still caught (slowest non-`live_` one: 0.271 s here, 0.020 s on CI). **An unbounded pattern is refused outright** — a line matching an id belonging to no crate allows the whole workspace, and one fat-fingered `*` would disable the gate while the file still read as a careful list. Every debt row stays an exact id so `grep TODO(fast-unit-tests)` remains the deletion list. An entry is a **debt, not a licence**: it needs a one-line reason above it, measured on CI, and the list only shrinks. Rows marked `# TODO(fast-unit-tests):` are being made fast. A line matching nothing at or above the budget prints as `stale allowlist candidate: <line>` rather than failing — `live_powershell_*` needs `pwsh` on PATH, and a machine-dependent red is worse than a stale line.
- **Never `#[ignore]` a test to get under the budget.** That lands on `rust:test:ceiling`, the gate for exactly that move. Making the test fake what it is waiting on is the fix.
- **Seeing it red.** `scripts/tests/test_unit_test_duration_gate.py` shows every state on throwaway fixture logs: red over budget, red under the reader floor, red on a pattern matching nothing, red on an unbounded pattern, green in all three log spellings and through a pattern entry, the same over-budget log failing under `CI=1` while printing the identical finding and passing without it; it then runs the shipped allowlist through the same reader. By hand against any run log (`CI=1` for the verdict CI will reach):

  ```sh
  python3 scripts/unit_test_duration_gate.py target/nextest/run.log \
      --allowlist /dev/null          # red: every slow test is now unlisted
  python3 scripts/unit_test_duration_gate.py <(head -n 5 target/nextest/run.log)
                                     # red: the reader floor
  ```

## Observing a Running Suite

An acceptance run gone quiet is either **slow** or **hung**; the two need opposite actions. Never guess — poll four fields and let the discriminator decide. Contention with another checkout's gate over CPU and disk is the usual cause of slow, and is indistinguishable from hung until measured.

Three checks lie here. Each produced a wrong verdict in this repo:

- **Never pipe a gate through `tail` / `head`.** The status you get back is the *pipeline's* — the pager's — always 0. `task claude:tests | tail -15` reported success over `29 failed`; `task website:build | tail` reported success over a hard failure. Redirect to a file, then read the file.
- **Never use `find -newermt` to test for recent activity.** Silent false negatives under this host's command proxy, so "nothing was touched" is evidence of nothing. Use `ls -lt` or `stat`.
- **Never read the parent's CPU time.** `uv run` and `pytest` both `wait()` on children, so both sit at `00:00:00` CPU through a healthy run. The work is always in a leaf `ocx` descendant.

| Field | Read it with | Means |
|---|---|---|
| Leaf process | `pgrep -a -P <pytest-pid>` | the `ocx` subprocess actually working. Legitimately absent *between* tests |
| Leaf age | `ps -o etime,time -p <leaf-pid>` | a package push older than ~5 min is wedged, not slow |
| Progress | `ls -1 <basetemp>/pytest-of-*/pytest-0/ \| wc -l` | test directories created; monotonic while progressing |
| Contention | `pgrep -c -f 'pytest tests/'` | `>1` means other sessions run on this host; each has its own zot, so the contention is CPU and disk, not the registry |

Verdict, across two polls 60-120s apart:

- Test-dir count rose → **slow**, not hung. Measure contention before killing anything.
- Count static, same leaf PID, leaf CPU static → **hung** in that subprocess.
- pytest alive, no leaf, count static → **hung inside pytest** — collection, a fixture, or a lock.

Scope a kill to your own checkout or basetemp (`pkill -f 'basetemp=<yours>'`). Never `pkill -f 'pytest tests/'` — it matches an identical run in every sibling worktree on this host.

## Adding a New Test

1. Create function in appropriate `test/tests/test_*.py` (or new file)
2. Use `ocx: OcxRunner` and `published_package: PackageInfo` fixtures
3. Call `ocx.json("command", pkg.short)` and assert results
4. Custom packages: `make_package()` with `unique_repo` and `tmp_path`
5. Run: `cd test && uv run pytest tests/test_file.py::test_name -v`

Shell-friendly assertions (exec output, file existence, exit-code branches): prefer `test/scenarios/` — see Platform Split.

`scripts/test_diff_guard.py` refuses an attribute call on a receiver the new code does not own unless the verb is a pure read, so some ordinary spellings red at merge. The verb is judged without the receiver's type — `shutil.copy` and `dict.copy`, `requests.get` and `dict.get`, `pickle.load` and `json.load` are the same name — so write:

| Instead of | Write |
|---|---|
| `os.environ.copy()` | `env = dict(os.environ)`, then mutate `env` |
| `os.environ.get("X")` | `dict(os.environ).get("X")`, or `os.environ["X"]` |
| `json.load(fh)` | `json.loads(p.read_text(encoding="utf-8"))` |
| `Path(p).write_text(...)` on a path outside `tmp_path` | don't — the suite's inputs are frozen |

`pickle`, `marshal`, `shelve` and `dill` are refused by name: unpickling is `exec` under another spelling, and a reviewer reading `loads(b"…")` sees a parsed fixture.

## Test Files

Test files cover: install, find, select, uninstall, purge, clean, offline, env, exec, package lifecycle, cascade, package pull, package description push, package description pull, inspect (candidates/metadata/resolution + `--closure` dependency closure + read-only no-index-growth contract), index, color, mirror, CI export, shell profile.

Embedded Starlark host API acceptance (`ocx.*`, `expect.*`, `ocx.os.*` / `ocx.arch.*` typed enums, `RunResult`/`Platform` typed values): `test/tests/test_package_test_script.py`. Host-API style rule those tests pin → [subsystem-script.md](./subsystem-script.md).

## Platform Split

Two harnesses with different platform reach:

| Harness | Platforms | Use for |
|---------|-----------|---------|
| Pytest (`test/tests/test_*.py`) | **Linux (whole suite) and macOS arm64 / Windows x64 (smoke tier) on every PR; the whole suite on macOS and Windows on the deep tier.** Linux runs the whole suite, Docker-backed fixtures included (`basic-repo.yml` → `acceptance.yml`). `basic-repo.yml`'s `acceptance-native` runs `-m smoke` on Windows x64 and macOS arm64 against the binaries `cross.yml` cross-built, one shard, with `test/limits/<os>-smoke/`. The deep tier's `acceptance-native` job runs the whole suite, four shards and a merge per OS, against the binaries `cross.yml` cross-built and the limits in `test/limits/<os>/`; neither runner has Docker (macOS runners lack the nested virtualization Docker/Colima needs; the `registry:2` image is unreliable on `windows-latest`), so the job declares `OCX_TEST_NO_DOCKER=1` and the `registry:2` mirror and Sigstore tests skip with a `no docker:` reason. Those tests run on Linux alone. Windows/macOS-only assertions (junction resolution, `.exe` shim behaviour, etc.) are `skipif`-gated and run in the whole-suite native run, on the deep tier only — nightly, on dispatch or with the `run-deep` label; an unlabelled pull request reaches them only where a smoke-marked test covers them. | JSON-output assertions, structured fixtures, anything where Python expressivity beats shell |
| Shell scenarios (`test/scenarios/*.sh`) | Linux + macOS only (Windows skipped via `pytestmark` in `test_scenarios_smoke.py`) | Exec output, marker grep, file/dir existence, exit-code branches — bash is the natural language |

Extending shell scenarios: reuse the harness in `test/src/scenarios/__init__.py` (`Scenario` base class, `# scenario: <Name>` header, registered subclasses for pre-publish state). Do not duplicate setup logic — extend the `Scenario` API.

A behaviour assertion belongs in **one** harness, not both. A pytest case expressible verbatim as a shell scenario → scenario; needs structured output parsing or Windows-specific paths → pytest.

## Shell-Activation Matrix (Docker)

Three self-contained (stdlib + pytest only) modules share one shell zoo: `test_shell_activation.py` (login-shell activation), `test_shell_reconcile.py` (per-prompt reconciler, tiers 2 and 3) and `test_shell_reconcile_edge_cases.py` (one named test per row of `analysis_shell_env_edge_cases.md`). Shared helpers: `test/src/shell_matrix.py`, imported top-level as `import shell_matrix` — `test/pyproject.toml` puts `src` on `pythonpath`, so the same import works inside the container.

**Six shells host a per-prompt hook: five through `registration` (bash, zsh, fish, PowerShell, elvish), nushell through its `pre_prompt` hook in the shim.** `crates/ocx_shell/src/shell/hook.rs::registration` returns `Some` for each of those five and `None` only for `Ash | Ksh | Dash | Nushell | Batch` — `ash`/`ksh`/`dash` have no append-safe prompt-hook point at all, and nushell cannot evaluate emitted text, so its `pre_prompt` hook is inlined in `env.nu` and applies the JSON plan (`NU_PLAN_APPLY` in `ocx_setup/src/shims.rs`). Tier 3 (a real pty, the hook firing on its own) drives bash, zsh (via the third-party prompt-framework coexistence rows), PowerShell and nushell's own `pre_prompt` hook (needs `controlling_tty=True`); elvish's is verified by hand instead — a non-interactive `elvish -c` binds no `edit:` namespace, so the emitted wrapper's `edit:add-var` raises before `ocx` is ever defined, and the pty rig has no dependency that drives an interactive elvish (see `hook.rs`'s `elvish_wrapper` test doc comment). Tier 2 (eval the emitted `self activate --reconcile` stream) reaches all nine arms.

`test/tests/test_shell_activation.py` proves `ocx self setup` activation survives an **unset `OCX_HOME`** in every login shell — the durable net for a regression class where the managed block sources `env.*` to locate ocx but `env.*` is what sets `OCX_HOME`. It runs the real activation path per shell in a "shell zoo" container and asserts: exit 0, no missing-`env.*` error, the ocx bin dir lands on `PATH`, and (POSIX/fish/pwsh) a second source does not duplicate it.

- **Files:** `test/docker/shells.Dockerfile` (Debian/glibc + nu/elvish/pwsh, plus starship / oh-my-zsh / powerlevel10k so the prompt-hook coexistence rows run rather than skip) and `test/docker/shells.alpine.Dockerfile` (Alpine/musl, busybox `ash`); `.github/workflows/shell-activation.yml` (build a static musl ocx once → run both image legs; triggers also include `shell.rs` and `command/self_group/**` so activation-logic changes run the matrix); local entrypoint `task test:shells` (Docker required).
- **Cross-platform (macOS + Windows):** `.github/workflows/shell-activation-deep.yml` — `workflow_dispatch` + weekly `schedule` (NOT per-PR; macOS/Windows minutes are costly). macOS reuses this self-contained matrix, installing the ocx-packaged shells (nushell/elvish/pwsh) via `ocx package env`. Windows runs `test/manual/test-windows-activation.ps1` under built-in Windows PowerShell 5.1, built-in pwsh 7, and ocx-installed pwsh 7, and the registry-free `test/manual/test-windows-git-bash-activation.sh` under Git Bash, MSYS2 zsh (zsh and fish installed with pacman into the preinstalled `C:\msys64`) and Cygwin bash and zsh, plus its fish twin `test/manual/test-windows-fish-activation.fish` under MSYS2 and Cygwin fish (Cygwin from `cygwin/cygwin-install-action`). Native nushell and elvish run `test/manual/test-windows-nu-activation.nu` and `test/manual/test-windows-elvish-activation.elv`; one `ocx self setup` step asserts the profile file of every shell it found. On Windows, `test_toolchain_env.py`'s bash activation tests (one `smoke`-marked) run under Git Bash; the 20 tests under `_WINDOWS_NO_BASH` in `test_toolchain_activate.py` stay skipped because their harness assumes POSIX paths throughout. cmd/batch PATH idempotency is covered by the `live_batch_*` unit test on the `verify-deep.yml` windows-latest `nextest` leg — also not per-PR (`workflow_dispatch`, the merge queue and pushes to `main`; see subsystem-ci.md "Verification tiers").
- **Self-contained:** resolves the binary from `$OCX_ACTIVATION_BINARY` / `$OCX_COMMAND` / `test/bin/ocx`, uses `shutil.which` to **skip-if-absent**, so a host `uv run pytest` stays green while the container runs the full matrix. Needs a clean child env (no `OCX_*` leakage such as a stale `OCX_HOME`) so the unset-`OCX_HOME` path is exercised; activation carries no guard variable and the prepend is idempotent move-to-front, so a re-source never duplicates it.
- **Pty driving does not shell out to `script(1)`.** `test/src/shell_matrix.py`'s `pty_session` (plus its `line_editor_is_reading` keystroke-timing helper) drives real ptys with stdlib `pty`/`termios` directly — avoids the macOS/BSD-vs-util-linux `script` argument/stdin-forwarding split and an undeclared transitive dependency neither shell-zoo image ships (Debian moved `script` to `bsdextrautils`). `line_editor_is_reading` reads whether the pty's line discipline is out of canonical mode — the direct signal that a line editor (readline/ZLE/PSReadLine) is at a prompt reading keystrokes — so a line is fed only once the previous one went quiet **and** a line editor owns the pty, never on a wall-clock guess alone.
- **Known gaps (xfail/skip, tracked separately):** nushell applies the reconcile plan through the shipped `NU_PLAN_APPLY`, which `shell_matrix.prompt("nushell")` reads out of the `env.nu` the binary under test writes, so every project-scope row runs on nushell. One `self activate` arm still emits a bare `ocx` rather than the absolute binary — nushell's `which` probe in the `self activate --shell=nushell` stream — pinned as a strict xfail (`test/tests/test_shell_reconcile.py::_BARE_OCX_XFAIL`). The elvish pin was removed: its global-env line now probes `?(test -x '<path>')` and calls the resolved absolute binary, so it had to gain an `ocx` wrapper (`has-external ocx` is a name lookup that finds a function).

## Benchmark Harness {#bench-harness}

`test/bench/` is a standalone performance harness, separate from the pytest acceptance suite; not pytest-collected for normal runs.

| File | Role |
|------|------|
| `harness.py` | Entry point; owns session lifecycle (toxiproxy proxy, reachability, teardown) |
| `scenarios.py` | 21-row scenario matrix v3 + `SCALING_GROUP_ANCHORS` + `SUITE_BUDGET_SECONDS` |
| `baseline.py` | curl+tar floor command builder |
| `compare.py` | Pure comparison function + `__main__` exit-code handler |
| `report.py` | Pure `generate_report()` + `__main__` file-IO wrapper |
| `conftest.py` | Smoke-validation fixtures only (no Docker required) |
| `dashboard/template.html` | Vue 3 single-file app template for generated HTML report |
| `dashboard/vendor/vue.global.prod.js` | Vue 3.5.x global prod build (inlined into output) |
| `shell_latency.py` | Per-prompt reconcile latency gate (C-044): `exec_floor + Δ`, artifact-emitting, `task test:shell-latency` |
| `test/tests/test_bench_smoke.py` | pytest-collected smoke tests for harness internals |

Task targets: `task test:bench:setup`, `task test:bench`, `task test:bench:baseline`, `task test:bench:teardown`, `task test:bench:quick`, `task test:bench:large`, `task test:bench:scenario`, `task test:bench:report`. The `bench` Docker Compose profile is isolated — `task test` never starts toxiproxy. Usage → `test/bench/README.md`.

## Test-Only Seams (`__testing` feature + `__OCX_*` env overrides)

When an acceptance test must force internal state production code derives at runtime (running self-image, detected host libc, …), **do not invent a new env var or a plain `cfg(test)` gate.** Reuse the one convention:

1. **Cargo feature `__testing`** — declared `__testing = []` in each seam crate's `Cargo.toml` and forwarded from `crates/ocx_cli/Cargo.toml` (the list `testing_feature_forward_list_matches_grep` checks). Rust-ecosystem `__name` convention (axum `__private`, reqwest `__tls`): internal, no stability guarantee, never enabled by downstream code.
2. **Gate every seam** `#[cfg(any(test, feature = "__testing"))]` — `test` covers unit tests, `feature = "__testing"` the acceptance binary. **Release artifacts physically lack the code path.**
3. **Env-var name is `__OCX_*`** (e.g. `__OCX_TESTING_SELF_IMAGE`, `__OCX_TESTING_LIBC`) — the prefix signals "private test seam, not user-facing config." NOT documented in the generated `website/src/content/docs/reference/environment.md`; no `Propagation` class in user docs (`Visibility::Testing`).
4. **Defense-in-depth assert inside the gate** where misuse is dangerous — e.g. `__OCX_TESTING_SELF_IMAGE` asserts the override targets a loopback registry, so even a build with the feature on cannot be coerced against a real registry.

The acceptance harness already builds with the feature: the binary under test is Bazel's `//crates/ocx_cli:ocx`, and every tier crate's `rust_library` in `crates/*/BUILD.bazel` sets `crate_features = ["__testing"]`. A new seam needs **no build change** — gate it and read the `__OCX_*` var. Reference: `crates/ocx_package_manager/src/tasks/update_check.rs::ocx_cli_identifier` (the `__OCX_TESTING_SELF_IMAGE` seam). Acceptance usage: `test/tests/test_self_update.py`.

Blob cache seams: `__OCX_TESTING_CACHE_LOCK` (`hang`: the lock request never returns; `unsupported`: no locks), `__OCX_TESTING_CACHE_PRUNE_PAUSE` (a path; the prune appends to `<path>.reached` after the listing and after the first removal, then waits for `<path>.go-listed` / `.go-removed`), `__OCX_TESTING_CACHE_CLOCK_OFFSET` (seconds added to this machine's clock as the cache reads it). Behaviour on real network drives: the manual runner in `test/manual/network-drive/`.

**Release bytes.** Release builds lack `__testing`, so a test driving a seam cannot pass on them. A `test/tests/test_*.py` module that names a `__OCX_TESTING_[A-Z_]+` variable, or imports a `tests/` or `src/` file that does, carries `pytestmark = pytest.mark.requires_testing_build` (merged into an existing `pytestmark`). A module whose seam reach is limited to some tests decorates just those, so the rest still run on release bytes. `test/lint/test_testing_marker.py` decides per test, following requested fixtures (conftest re-exports included), helpers and import-time code, and reds a test that reaches a seam unmarked; it accepts a module-level mark on a module that imports a seam-holding file. `OCX_TEST_RELEASE_BINARY=1` makes `test/conftest.py` skip every marked test with a reason starting `release bytes:`; `scripts/windows_local.sh` forwards the variable to the Windows side. The readiness run reads `test/limits/<os>-release/`: floor and xfail as the non-release limits. Each `SKIP_CEILING` started as the most skips any merge job of readiness run 40114190319 observed for that OS, plus bootstrap slack (845 linux, 1068 macos, 1951 windows). Per-test marking then freed 228, 228 and 132 cases, so 617, 840 and 1819 are committed. A ceiling more than `CEILING_SLACK` (2) above the measured count reds, so slack is not carried past bootstrap. The arm64 legs read the same x64 `*-release` limits (the `limits` matrix field of `release-readiness.yml`): each arm64 leg skipped exactly as many as its x64 twin. A leg that drifts more than 2 from its twin gets its own limits directory.

### Version selection: start log, second build, frozen fixtures

- **Count OCX starts** with `__OCX_TESTING_START_LOG` (`app/start_log.rs`, one line per start; helpers in `test/src/use_version.py`). Assert the number of starts and the version that ran, and give every started process a time limit; reaching it is a failure, never a skip or retry.
- **A second real version** is Bazel `//crates/ocx_cli:ocx_next` (version 0.7.99, test-only feature `__next`, never in a release). It takes retired spellings again so a test can tell which build ran: one (spelling, module) pair per use in `SECOND_BUILD_HITS` (`test/lint/test_deprecated_spellings.py`), never a file pattern.
- **Frozen fixtures** (`crates/{ocx_cli,ocx_project}/tests/frozen/`) are never edited. A red test there means the code is wrong. A new form is a new file with its reader and its checksum in `test/lint/frozen_checksums/`.

## Unfalsifiable Greens

Shapes that pass without proving anything. General rule and Block-tier → "Unchecked Green" in [quality-core.md](./quality-core.md).

| Shape | Why it passes anyway | Instead |
|---|---|---|
| **Arbitrary selection** — `next(x.glob(...))`, `[0]` off an iterator, an incidental sort key | Guarding emptiness is not guarding ambiguity. `rglob` order is directory order, not a contract, so the pick moves when a sibling file appears | Select by identity (a path the command reported, a predicate on the name); or assert cardinality where identity is unreachable |
| **Negative assertion over an empty iteration** | `for x in glob(...): assert not bad(x)` proves the negative vacuously when the glob matches nothing — a drifted path is exactly how it matches nothing | Assert the collection is non-empty first |
| **Input and output share a path** | The assertion reads a file the command never had to touch | Check the asserted content differs from what the fixture authored |
| **Exit-code tolerance band** — `rc in (64, 65, 74)` | Cannot tell "still a stub" from "the binary rejected my input" | Assert the one exit code the contract names |
| **Text grep where a parser exists** — `assert "foo:" in content` | Passes against a file no parser accepts | Run the real parser and assert on its output |
| **A skip naming an assumed condition** | "skipped: X unimplemented" outlives X being implemented; the reason was never observed | Assert the condition, or observe it before skipping |

A whole file skipping itself away is indistinguishable from a pass — prefer a failed assert on a missing prerequisite over `pytest.skip`.

## Quality Gate

Gate list and verify levels → `subsystem-taskfiles.md` § Verify Tiers and the Verify Mark. Test-specific: per task / review-fix iteration run `task verify:scoped --force`. Direct `uv run pytest` never builds: it runs the existing `test/bin/ocx` (stale after Rust changes — refresh via `task test` / `task test:parallel`, which `bazel build` `//crates/ocx_cli:ocx` and copy it there; `task bazel:test:accept` runs that Bazel output directly and reads nothing from `test/bin/`).

**Never run `task website:build` while an acceptance suite is running.** Its `website:recordings:ensure-binary` step runs `rust:build`, which republishes `test/bin/ocx` under the running suite; wait for the suite to end.
