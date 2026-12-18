# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Self-test of run.py: its preconditions fail loudly, before the SDK is imported."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

RUN = Path(__file__).absolute().parent / "run.py"


def run(*args: str) -> subprocess.CompletedProcess[str]:
    """Run run.py under the current interpreter and capture its output."""
    return subprocess.run([sys.executable, "-I", str(RUN), *args], capture_output=True, text=True, check=False)


def corpus(root: Path, decode: int, spawn: int) -> Path:
    """Write a stub corpus with `decode` case directories and `spawn` spawn cases."""
    for index in range(decode):
        case = root / f"case_{index}"
        case.mkdir(parents=True)
        (case / "expect.json").write_text("{}", encoding="utf-8")
    (root / "spawn").mkdir(parents=True, exist_ok=True)
    (root / "spawn" / "cases.json").write_text(json.dumps({"cases": [{}] * spawn}), encoding="utf-8")
    return root


class RunnerPreconditions(unittest.TestCase):
    """The runner never turns a missing precondition into a pass or a skip."""

    def setUp(self) -> None:
        """Make a scratch directory holding a stub SDK package."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.sdk = self.tmp / "sdk"
        self.sdk.mkdir()
        (self.sdk / "__init__.py").write_text("", encoding="utf-8")

    def test_an_empty_corpus_fails_naming_the_floor(self) -> None:
        """An empty corpus is below both floors."""
        result = run("--sdk", str(self.sdk), "--corpus", str(corpus(self.tmp / "c", 0, 0)))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("decode case floor", result.stderr)
        self.assertIn("spawn case floor", result.stderr)

    def test_a_missing_sdk_directory_fails_naming_it(self) -> None:
        """A missing SDK directory is named in the failure."""
        missing = self.tmp / "no-such-sdk"
        result = run("--sdk", str(missing), "--corpus", str(corpus(self.tmp / "c", 35, 8)))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(str(missing), result.stderr)

    def test_34_decode_cases_fail_the_35_case_floor(self) -> None:
        """One case short of the decode floor fails, and the spawn floor is not blamed."""
        result = run("--sdk", str(self.sdk), "--corpus", str(corpus(self.tmp / "c", 34, 8)))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("decode case floor: 34", result.stderr)
        self.assertIn("at least 35", result.stderr)
        self.assertNotIn("spawn case floor", result.stderr)

    def test_7_spawn_cases_fail_the_8_case_floor(self) -> None:
        """One case short of the spawn floor fails."""
        result = run("--sdk", str(self.sdk), "--corpus", str(corpus(self.tmp / "c", 35, 7)))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("spawn case floor: 7", result.stderr)

    @unittest.skipIf(sys.platform == "win32", "a symlink needs a privilege on Windows")
    def test_the_defaults_stay_where_the_runner_is_linked_not_where_the_link_points(self) -> None:
        """Bazel links the runner into its runfiles; the golden and corpus it reads are the declared ones there."""
        linked = self.tmp / "runfiles" / "crates" / "ocx_sdkgen" / "tests" / "python"
        linked.mkdir(parents=True)
        (linked / "run.py").symlink_to(RUN)
        result = subprocess.run(
            [sys.executable, "-I", str(linked / "run.py")], capture_output=True, text=True, check=False
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(str(linked.parent / "golden" / "python"), result.stderr)
        self.assertIn(str(self.tmp / "runfiles" / "crates" / "ocx_schema" / "contract" / "conformance"), result.stderr)


if __name__ == "__main__":
    unittest.main()
