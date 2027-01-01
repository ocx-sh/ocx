#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Pin the shape of the acceptance suite, so a `passed` that moved for the
right reason cannot cover one that moved for the wrong reason (DEC-38).

    scripts/suite_census.py --check
    scripts/suite_census.py --print

Its proofs run as pytest, from `scripts/tests/test_suite_census.py`.

The crate split's acceptance invariant is that `skipped` and `xfailed` never
move and no test is added, removed, renamed or re-marked. `passed` *does* move:
`test/tests/test_logging.py` parametrizes over `LIBRARY_TARGETS`, so it went
3643 -> 3645 in batch B5 as `ocx_util` and `ocx_console` became library
targets, and twelve library targets remain.

That is the whole problem. A `+2` from a parametrized structural census
gaining two targets and a `+2` from two new behavioural tests are
**byte-identical in the summary line**. Until this script, the only thing
separating them was a census one reviewer chose to run once, by hand — an
invariant that depends on somebody remembering is the same shape as a check
whose green cannot be told from never having run. Twelve targets left is
twelve chances to not remember.

So the four numbers are pinned here and compared on every full verify. A
behavioural test smuggled in under cover of a census bump moves `TESTS` and
reds; reconciling it — in `plan_crate_split_workspace.md`, in the commit that
causes it — is what turns it green again.

**Scope.** Every `.py` under `test/` whose path contains no dot-prefixed
directory. That exclusion is load-bearing rather than tidy: `test/.venv` holds
1069 files and counting them reports 3409 tests, so a walk that took the whole
tree would be measuring uv's virtualenv and would move whenever a dependency
did. `test_suite_census.py` proves the exclusion by planting a file under a dot
directory and asserting the walk does not see it.

**Definitions**, stated because a count nobody can reproduce is not evidence:

- `TESTS` — `def`/`async def` whose name starts with `test_`, anywhere in the
  module (a method of a `Test*` class included).
- `SKIPPED` — decorators on a function or a class whose text contains
  `mark.skip`, which is both `skip` and `skipif`.
- `XFAILED` — decorators whose text contains `xfail`.
- `PARAMETRIZED` — decorators whose text contains `parametrize`.

Decorators only. A `pytest.skip()` inside a body is a runtime decision the
suite's own `skipped` count already ratchets through `test/SKIP_CEILING`, and
a module-level `pytestmark` applies to a whole file rather than to a test.

**The unit is the decorator, not the thing decorated.** The distinction is
invisible until a function carries two of the same mark, and then it is the
whole count: per-decorator this tree is 105 / 150, per-node it is 104 / 144.
Seven functions account for both gaps. Six carry two `@parametrize` each --
`test_exec_modes.py::test_all_surfaces_carry_self_flag`,
`test_shell_reconcile.py::test_shell_state_output_is_never_eval_able`,
`test_toolchain_activate.py::test_the_activate_pinned_matrix_emits_the_contracted_set`,
and three in `test_sign_platforms.py`
(`test_push_sign_writes_one_signature_per_platform_then_verify_per_platform`,
`test_sign_tags_file_over_an_index_then_verify_on_the_tag`,
`test_sign_dash_p_narrows_to_that_platform`) -- so 150 - 144 = 6. One carries
two skip decorators, `test_assembly.py::test_shared_layer_disk_usage_is_not_doubled`,
so 105 - 104 = 1.

Per-decorator is the unit this instrument needs, and not as a tiebreak:
**adding a second `parametrize` to an existing function is a census change
that a per-node count cannot see.** It multiplies the collected total while
leaving every per-node figure identical -- which is exactly the shape DEC-38
exists to close, a `passed` that moved for a reason the census does not
record. Per-node answers "how many tests carry this mark"; only per-decorator
answers "how many ways is the suite's shape declared".

`review-b5r` ran an independent census at `a6296b8a` and got 2857 / 115 / 4 /
150. Three of the four agree exactly with this script, which is the
corroboration that matters: the scope and the `test_`, `xfail` and
`parametrize` rules are the same two ways round. Its 115 does not reproduce
under any decorator rule recoverable from the report -- function decorators
give 105, adding module-level `pytestmark` gives 127, and `marks=` inside
`parametrize` params adds none -- so 105 is pinned under the definition above
rather than a number this script cannot produce. The 104 / 144 pair is a
different thing and reproduces exactly: one census under two stated rules, one
decorator apart.
"""

from __future__ import annotations

import argparse
import ast
import sys
from collections import Counter
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SUITE = REPO_ROOT / "test"

#: The census as of the ocx#477–#494 batch: `tests` 2859 -> 2904 with the
#: batch's 45 rows, `skipped` 108 -> 110 with two more POSIX-only gates
#: (`flock(2)` advisory contract, SIGKILL mid-add). 2904 -> 2906 with the two
#: rows of `lint/test_patch_global_slot.py`, which keep every patch tier off
#: the bare registry's `global` slot outside its xdist group. 2906 -> 2915
#: with the eight rows `tests/test_exec_forwarding.py` gains for the bare
#: `--env NAME` pass-through and for the four ambient-only resolution knobs
#: a `--clean` child now inherits, plus the project-tier pass-through row
#: added beside the retargeted refusal row in `tests/test_project_env.py`.
#: 2927 / 151 as the tree stood before C-020 (the floors had not been raised
#: past 2915 / 150); 2922 / 150 once `tests/test_schema_generation.py` (five
#: test functions, one `parametrize`) was ported into
#: `crates/ocx_schema/tests/schema_outputs.rs` and deleted
#: (plan_test_speed_tiers.md C-020). 2885 / 147 once the WP-13 pilot ported
#: 37 test functions (three of them parametrized) out of `test_status.py`,
#: `test_config_test.py` and `test_platform_pairs.py` into `ocx_cli` and
#: `ocx_package` crate tests and deleted them (C-025).
#: skipped 113 -> 121: the eight self-apply cases in `test_self_update.py`
#: need a pty, so each skips on Windows; the env-contract tests also add a
#: `win32` skip for POSIX-only bash output (re-measure).
#: skipped 122 -> 127: five `win32` skips for POSIX-only behaviour, added when
#: the full suite started running natively on Windows (project concurrency,
#: shell hook, toolchain env, trampoline exec, git transport permission bits).
#: skipped 127 -> 130: three `win32` skips in `test_shell_open.py`, whose stub
#: shell is a POSIX script; its smoke case runs on Windows too.
#: 2885 / 130 / 4 / 147 -> 3419 / 143 / 4 / 201 with the exec-env state model:
#: `tests` +534, `skipped` +13, `parametrized` +54, `xfailed` unchanged.
#: -> 3526 / 144 / 4 / 224 with the five `test_hardening_*.py` modules and the
#: HFIX param rename: `tests` +107, `skipped` +1, `parametrized` +23.
#: skipped 144 -> 145: `test_user_file_publish.py` skips on `win32`, which has no umask or POSIX mode to carry.
#: skipped 145 -> 146: the `--quiet` skipped-profile case in `test_self_setup.py` needs a dangling symlink,
#: which takes a privilege on `win32`.
#: -> 3800 / 147 / 2 / 268 with the telemetry acceptance modules: `tests` +274, `parametrized` +44,
#: `skipped` +1 (the read-only `state` dir case in `test_telemetry_export.py` needs POSIX and a non-root
#: user); `xfailed` is the live count, which was already below the pin.
#: skipped 147 -> 155: the launcher acceptance cases skip on the platform that has no such launcher
#: (`test_entrypoints.py` Unix-only entry point scripts, `test_entrypoints_crossplat.py` one more
#: per-platform launcher case, `test_exec_env_compat.py` the `.exec` trampoline on non-Windows,
#: `test_lazy_loading.py` the `/bin/sh` stub ocx on `win32`); two skips were renamed, none hide a red.
#: This pin counts static skip markers on every platform; `test/SKIP_CEILING` counts runtime skips on Linux, so the
#: pin moved by 8 where the ceiling moved by 3.
#: -> 3803 / 157 with three `test_lazy_loading.py` cases for deferred-tool launchers of an older release or another
#: launcher generation: `tests` +3, `skipped` +2 (the older release's launcher is a POSIX shell script, so two of the
#: three skip on `win32`).
#: -> 3806 / 158 with three more `test_lazy_loading.py` cases (a deferred tool surviving `ocx clean`, the refusal of a
#: hand-removed manifest, the re-exec loop guard through an older tree): `tests` +3, `skipped` +1 (the last skips on
#: `win32`).
#: skipped 159 -> 161: two new telemetry cases skip on `win32` from the start: the trace-context case in
#: `test_exec_layering.py` reads the child through a POSIX shell helper, and the `ocx package test` case in
#: `test_telemetry_commands.py` runs the POSIX `true` command as its child.
#: skipped 161 -> 172: eleven `skipif` markers in `test_exec_modes.py` for the `default` env modifier cases, which
#: skip on `win32` from the start because each reads the child through a POSIX `sh` probe.
#: skipped 172 -> 173: the `flag-drive-relative` parameter in `test_exec_layering.py` runs on `win32` only and
#: skips everywhere else.
#: skipped 173 -> 176: three `win32` `skipif` markers in `test_plugin_dispatch.py` (two) and
#: `test_exit_codes.py` (one); each plants a `#!/bin/sh` plugin.
#: skipped 176 -> 177: one `win32` `skipif` marker in `test_toolchain_activate.py`, whose nested shell starts
#: from a POSIX `PATH`.
#: skipped 177 -> 191: the read-only package and runner cache cases need POSIX modes, links, signals or a shell, a
#: user other than root, or (one case) macOS code signatures; every marker is on a new test, none hides an old one.
#: skipped 192 -> 193: one `win32` `skipif` marker in `test_plugin_dispatch.py`, a case on POSIX signals.
#: skipped 193 -> 195: two new cases skip on `win32` from the start: a cache without write permission needs POSIX
#: modes, and a cache entry name with control characters cannot exist there.
#: skipped 195 -> 196: one marker on a new case of `test_package_test.py` that needs a Linux kernel setting.
#: skipped 196 -> 197, tests 3806 -> 5076, parametrized 268 -> 508: `test_streams_and_interrupts` has one case for
#: Unix only and one for Windows only, so each system runs its own; the floors follow the tests added since.
#: skipped 197 -> 199, tests 5076 -> 5103, parametrized 508 -> 514: two new cases of `test_use_version.py` skip on
#: `win32`. `test_a_named_project_counts_in_a_deleted_directory` needs a working directory that is gone, and Windows
#: keeps a directory that a process works in; `test_the_first_download_shows_progress` reads a pseudo terminal, and
#: the tests have none on Windows. The floors follow the tests added since.
#: skipped 199 -> 200: `test_a_terminal_says_ocx_moved` in `test_use_version_lock.py` reads a pseudo terminal, and the
#: tests have none on Windows. The same line is checked there without a terminal.
#: tests 5103 -> 5120, parametrized 514 -> 521: the floors follow the tests added since.
#: tests 5120 -> 5166, parametrized 521 -> 533: the floors follow the tests of the cache limits and of a killed ocx.
#: tests 5166 -> 5173: the tests of a chosen OCX version together with those limits.
#: tests 5173 -> 5174: a chosen OCX version whose program is gone, at the prompt.
#: skipped 200 -> 202: two cases in `test_publisher_trust_offline.py` need permission bits the host enforces.
PINNED = {"tests": 5174, "skipped": 202, "xfailed": 2, "parametrized": 533}

#: Which way each number may move on its own. DEC-38 pinned all four to
#: equality for the duration of the crate split, so that a refactor could not
#: change the suite underneath itself. That split has landed, and equality had
#: outlived it: it refused a test *added*, which is ordinary work.
#:
#: What it is still worth refusing is a test going away or going quiet —
#: deleting, skipping or xfailing a test is how a red is silenced, and the
#: summary line cannot tell that from honest work. So: counts that should only
#: grow are floors, counts that should only shrink are ceilings, and a
#: deliberate move is recorded by editing PINNED in the same commit.
DIRECTION = {"tests": "floor", "parametrized": "floor", "skipped": "ceiling", "xfailed": "ceiling"}

#: A floor on the walk itself. A scope that stopped matching reports zero of
#: everything, which looks like a suite that vanished rather than like a
#: scanner that did — and the `--check` below would then red for the wrong
#: reason, or a future `>=` reading of it would not red at all.
MIN_FILES = 100


def census(suite: Path = SUITE) -> tuple[Counter[str], list[Path]]:
    """The four counts, and the files they were taken over."""
    files = [
        path
        for path in sorted(suite.rglob("*.py"))
        if not any(part.startswith(".") for part in path.relative_to(suite).parts)
    ]
    counts: Counter[str] = Counter({key: 0 for key in PINNED})
    for path in files:
        tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
        for node in ast.walk(tree):
            if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                continue
            if not isinstance(node, ast.ClassDef) and node.name.startswith("test_"):
                counts["tests"] += 1
            for decorator in node.decorator_list:
                text = ast.unparse(decorator)
                if "mark.skip" in text:
                    counts["skipped"] += 1
                if "xfail" in text:
                    counts["xfailed"] += 1
                if "parametrize" in text:
                    counts["parametrized"] += 1
    return counts, files


def check(suite: Path = SUITE, pinned: dict[str, int] | None = None) -> int:
    pinned = PINNED if pinned is None else pinned
    counts, files = census(suite)
    if len(files) < MIN_FILES:
        print(
            f"suite census: walked {len(files)} .py file(s) under {suite} — the scope stopped "
            f"matching, and a census over nothing is not a census",
            file=sys.stderr,
        )
        return 1
    moved = {
        key: (pinned[key], counts[key])
        for key in pinned
        if (counts[key] < pinned[key] if DIRECTION[key] == "floor" else counts[key] > pinned[key])
    }
    if moved:
        print(
            f"suite census: {len(moved)} of {len(pinned)} number(s) moved the wrong way over "
            f"{len(files)} file(s) — {{key: (pinned, live)}} {moved}.\n"
            "`tests` and `parametrized` are floors: the suite may grow, never shrink. `skipped` "
            "and `xfailed` are ceilings: a test may be un-skipped, never quietly skipped. A move "
            "that is the work, not a silenced red, is recorded by editing PINNED in this file in "
            "the same commit that causes it.",
            file=sys.stderr,
        )
        return 1
    print(f"suite census: {dict(sorted(counts.items()))} over {len(files)} file(s), as pinned")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="fail when any of the four numbers moved")
    mode.add_argument("--print", action="store_true", help="print the live census, for recording a move")
    args = parser.parse_args()
    if args.print:
        counts, files = census()
        print(f"{dict(sorted(counts.items()))} over {len(files)} file(s)")
        return 0
    return check()


if __name__ == "__main__":
    raise SystemExit(main())
