# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Runs the Python SDK golden's tests with the standard library only; see `--help` for the options.

Before it imports the SDK it fails, never skips, on Python older than 3.12, a missing SDK directory, or fewer than 35
decode or 8 spawn cases. It loads the SDK as the package `ocx_sdk_golden`, then registers a `harness` module with
`CORPUS`, `SPAWN_CASES`, `OCX` (the `--ocx` path or None), `FAKE_OCX` (a POSIX wrapper running fake_ocx.py under this
interpreter) and `SDK_DIR`, and runs each selected test module (default: every entry of MODULES).
"""

import argparse
import importlib.util
import json
import os
import shlex
import sys
import tempfile
import unittest
from pathlib import Path

# Absolute, never resolved: under Bazel this file is a symlink into the runfiles, and following it would read the
# golden and the corpus from the source tree instead of the data the target declares.
HERE = Path(__file__).absolute().parent
DEFAULT_SDK = Path(os.path.normpath(HERE / "../golden/python"))
DEFAULT_CORPUS = Path(os.path.normpath(HERE / "../../../ocx_schema/contract/conformance"))

DECODE_FLOOR = 35
SPAWN_FLOOR = 8
MODULES = (
    "test_conformance",
    "test_spawn_conformance",
    "test_sdk_argv",
    "test_sdk_spawn",
    "test_sdk_outcomes",
    "test_sdk_pickle",
    "test_sdk_real",
)
GROUPS = {"real_binary": ("test_sdk_real",)}


def preflight(sdk: Path, corpus: Path) -> list[str]:
    """Return one message per unmet precondition; an empty list means the run may import the SDK."""
    problems: list[str] = []
    if sys.version_info < (3, 12):  # noqa: UP036 - the runner must say so on an old interpreter, not crash
        problems.append(f"Python 3.12 or newer is required, this is {sys.version.split()[0]}")
    if not sdk.is_dir():
        problems.append(f"SDK directory not found: {sdk} (generate it with ocx_sdkgen --lang python)")
    decode = sum(1 for case in corpus.glob("*/expect.json")) if corpus.is_dir() else 0
    if decode < DECODE_FLOOR:
        problems.append(f"decode case floor: {decode} cases under {corpus}, need at least {DECODE_FLOOR}")
    spawn = 0
    try:
        spawn = len(json.loads((corpus / "spawn" / "cases.json").read_text(encoding="utf-8"))["cases"])
    except (OSError, ValueError, KeyError, TypeError):
        pass
    if spawn < SPAWN_FLOOR:
        problems.append(f"spawn case floor: {spawn} cases under {corpus / 'spawn'}, need at least {SPAWN_FLOOR}")
    return problems


def load_sdk(sdk: Path) -> None:
    """Import `sdk` as the package `ocx_sdk_golden`."""
    spec = importlib.util.spec_from_file_location(
        "ocx_sdk_golden", sdk / "__init__.py", submodule_search_locations=[str(sdk)]
    )
    if spec is None or spec.loader is None:
        raise ImportError(f"{sdk} is not a package (no __init__.py)")
    package = importlib.util.module_from_spec(spec)
    sys.modules["ocx_sdk_golden"] = package
    spec.loader.exec_module(package)


def fake_child_wrapper(directory: Path) -> Path:
    """Write an executable that runs fake_ocx.py under this interpreter, not whatever `python3` the PATH names."""
    wrapper = directory / "fake_ocx"
    script = shlex.quote(str(HERE / "fake_ocx.py"))
    wrapper.write_text(f'#!/bin/sh\nexec {shlex.quote(sys.executable)} {script} "$@"\n', encoding="utf-8")
    wrapper.chmod(0o755)
    return wrapper


def main(argv: list[str]) -> int:
    """Check the preconditions, load the SDK, run the selected modules; return the exit status."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0] if __doc__ else None)
    parser.add_argument("--sdk", type=Path, default=DEFAULT_SDK)
    parser.add_argument("--corpus", type=Path, default=DEFAULT_CORPUS)
    parser.add_argument("--ocx", default=None)
    parser.add_argument("--module", action="append", default=None, choices=MODULES)
    parser.add_argument("--exclude", action="append", default=[], choices=sorted(GROUPS))
    args = parser.parse_args(argv)

    with tempfile.TemporaryDirectory() as scratch:
        return run(args, Path(scratch))


def run(args: argparse.Namespace, scratch: Path) -> int:
    """Run the selected modules with the fake child wrapper written under `scratch`."""
    sys.dont_write_bytecode = True  # a `__pycache__` in the golden would differ from what the generator writes
    sdk, corpus = Path(os.path.abspath(args.sdk)), Path(os.path.abspath(args.corpus))
    problems = preflight(sdk, corpus)
    if problems:
        print("\n".join(f"run.py: FAIL: {problem}" for problem in problems), file=sys.stderr)
        return 1

    sys.path.insert(0, str(HERE))
    import harness

    harness.CORPUS = corpus
    harness.SPAWN_CASES = corpus / "spawn" / "cases.json"
    harness.OCX = args.ocx
    harness.FAKE_OCX = fake_child_wrapper(scratch) if os.name == "posix" else HERE / "fake_ocx.py"
    harness.SDK_DIR = sdk
    try:
        load_sdk(sdk)
    except Exception as error:
        print(f"run.py: FAIL: cannot import the SDK at {sdk}: {type(error).__name__}: {error}", file=sys.stderr)
        return 1

    excluded = {name for group in args.exclude for name in GROUPS[group]}
    selected = [name for name in (args.module or MODULES) if name not in excluded]
    missing = [name for name in selected if not (HERE / f"{name}.py").is_file()]
    for name in missing:
        print(f"run.py: FAIL: test module {name} does not exist ({HERE / (name + '.py')})", file=sys.stderr)
    suite = unittest.TestLoader().loadTestsFromNames([name for name in selected if name not in missing])
    result = unittest.TextTestRunner(verbosity=1).run(suite)
    if result.testsRun == 0:
        print("run.py: FAIL: no test ran", file=sys.stderr)
        return 1
    return 0 if result.wasSuccessful() and not missing else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
