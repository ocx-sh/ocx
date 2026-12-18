# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The generated client against the real `ocx` binary named by `run.py --ocx`.

Reference semantics: `tests/sdk_rust.rs`, module `real_binary`. Every test fails without `--ocx`, so a run with no
binary reports red instead of passing on nothing; exclude the group with `run.py --exclude real_binary`.
"""

import tempfile
import unittest
from pathlib import Path

import harness  # registered by run.py
from ocx_sdk_golden import (
    CommandError,
    GlobalOptions,
    Ocx,
    PackageExecArgs,
    PackageWhichArgs,
    UsageError,
    contract,
    types,
)
from ocx_sdk_golden import exit as sdk_exit


class RealBinary(unittest.TestCase):
    """Everything here runs the real `ocx` offline in an empty home."""

    def client(self) -> Ocx:
        """Return a client on the real binary with a fresh `OCX_HOME`, offline."""
        if harness.OCX is None:
            self.fail("run.py --ocx PATH names the ocx binary under test; pass it, or exclude real_binary")
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        return Ocx(Path(harness.OCX)).with_env("OCX_HOME", home.name).with_globals(GlobalOptions(offline=True))

    def test_the_binary_speaks_the_contract_the_sdk_was_generated_for(self) -> None:
        """The handshake's contract carries every command and report version, and the errors version."""
        reported = self.client().handshake()
        self.assertEqual(reported.contract.errors, contract.ERRORS)
        for name, version in contract.COMMANDS.items():
            self.assertEqual(reported.contract.commands.get(name), version, f"command {name}")
        for name, version in contract.REPORTS.items():
            self.assertEqual(reported.contract.reports.get(name), version, f"report {name}")

    def test_a_report_command_decodes_into_its_typed_report(self) -> None:
        """`about` returns the typed report."""
        about = self.client().about()
        self.assertIsInstance(about, types.About)
        self.assertTrue(about.version)

    def test_a_multiword_exec_command_is_parsed_by_the_binary_not_rejected_as_usage(self) -> None:
        """An unresolvable package is refused with its error document, never as a usage error."""
        for command in (["sh", "-c", "true"], ["--env=LD_PRELOAD=x", "--", "sh"]):
            with self.subTest(command=command):
                try:
                    ran = self.client().package_exec(PackageExecArgs(["example.invalid/none:1"], command))
                except CommandError as error:
                    self.assertNotIsInstance(error, UsageError, f"{command} was a usage error: {error}")
                else:
                    self.assertNotEqual(ran.exit_code, types.ExitCode.from_value(64), f"{command} was a usage error")

    def test_a_failing_command_is_the_typed_error_document(self) -> None:
        """Nothing is installed in an empty home, so `package which` raises the typed error for its command."""
        with self.assertRaises(CommandError) as failed:
            self.client().package_which(PackageWhichArgs(["example.invalid/none:1"]))
        self.assertFalse(sdk_exit.is_success(failed.exception.exit_code), str(failed.exception))
        self.assertEqual(failed.exception.command, "package which")


if __name__ == "__main__":
    unittest.main()
