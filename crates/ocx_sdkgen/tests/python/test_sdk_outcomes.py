# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The generated client's outcomes and decoding: failed outcomes, error documents, exits, unknown tags and codes.

Reference semantics: `tests/sdk_rust.rs`, module `fake_child` (the outcome half) and module `decoding`.
"""

import json
import unittest
from typing import Any

from helpers import SKIP_WINDOWS, client, temp_directory
from ocx_sdk_golden import (
    CommandError,
    DecodeError,
    ExecArgs,
    ExitedError,
    Failed,
    Ocx,
    PackageSignArgs,
    PackageTestArgs,
    PullArgs,
    Raw,
    ShellCompletionArgs,
    Success,
    contract,
    types,
)
from ocx_sdk_golden import exit as sdk_exit


def signature_report(*, failed_leg: bool) -> dict[str, Any]:
    """Return a `SignatureReport` document whose second leg failed when `failed_leg` is set."""
    ok = {"signature_format": "bundle", "manifest_digest": f"sha256:{'a' * 64}"}
    second: dict[str, Any] = {"signature_format": "simplesigning"}
    if failed_leg:
        second["message"] = "registry refused"
    else:
        second["manifest_digest"] = f"sha256:{'a' * 64}"
    return {
        "schema_version": 3,
        "identifier": "ocx.sh/cmake:3",
        "pinned_identifier": f"ocx.sh/cmake:3@sha256:{'b' * 64}",
        "digest": f"sha256:{'b' * 64}",
        "key_backend": "keyless",
        "legs": [ok, second],
        "signer": "keyless-fulcio",
    }


def error_document(command: str) -> str:
    """Return a genuine `not_found` error document for `command`."""
    return json.dumps(
        {
            "schema_version": contract.ERRORS,
            "command": command,
            "exit_code": 79,
            "error": {"kind": "not_found", "message": "gone", "retryable": False, "context": {}},
        }
    )


def exit_code(value: int) -> types.ExitCode | types.Unknown[int]:
    """Return the decoded exit code of `value`, known or not."""
    return types.ExitCode.from_value(value)


@SKIP_WINDOWS
class FakeChildOutcomes(unittest.TestCase):
    """What the client returns or raises for each shape of child output and exit status."""

    def fake(self, stdout: str, exit: int) -> Ocx:
        """Return a client whose fake child prints `stdout` and exits with `exit`."""
        ocx, _ = client(temp_directory(self))
        return ocx.with_env("FAKE_STDOUT", stdout).with_env("FAKE_EXIT", str(exit))

    def sign(self, stdout: object, exit: int) -> Raw:
        """Run `package sign` against a child that prints the JSON `stdout`."""
        return self.fake(json.dumps(stdout), exit).package_sign(PackageSignArgs("ocx.sh/cmake:3"))

    def test_a_partial_sign_is_a_failed_outcome_carrying_its_report(self) -> None:
        """A report with a failed leg and exit 65 is `Failed` with the report; a clean one is `Success`."""
        raw = self.sign(signature_report(failed_leg=True), 65)  # a failed exit is not an error yet
        outcome = raw.outcome(types.SignatureReport)
        self.assertIsInstance(outcome, Failed)
        assert isinstance(outcome, Failed)
        self.assertEqual(outcome.exit_code, exit_code(65))
        self.assertEqual(len(outcome.report.legs), 2)
        clean = self.sign(signature_report(failed_leg=False), 0)
        self.assertIsInstance(clean.outcome(types.SignatureReport), Success)

    def test_a_mixed_sweep_is_a_failed_outcome_and_its_unknown_status_is_not_success(self) -> None:
        """A sweep with a failed row is `Failed`; a status the SDK does not know is kept and is not success."""
        sweep = {
            "schema_version": 3,
            "items": [
                {"tag": "1", "status": "succeeded", "report": signature_report(failed_leg=False)},
                {"tag": "2", "status": "failed", "kind": "io_error", "message": "boom"},
                {"tag": "3", "status": "quarantined"},
            ],
        }
        outcome = self.sign(sweep, 65).outcome(types.SignatureReportSweep)
        self.assertIsInstance(outcome, Failed, "a sweep with a failed row and a non-zero exit is a failed outcome")
        assert isinstance(outcome, Failed)
        self.assertEqual(outcome.exit_code, exit_code(65))
        statuses = [row.status for row in outcome.report.items]
        self.assertEqual(
            statuses,
            [
                types.SweptStatus.from_value("succeeded"),
                types.SweptStatus.from_value("failed"),
                types.SweptStatus.from_value("quarantined"),
            ],
        )
        self.assertEqual([sdk_exit.is_success(status) for status in statuses], [True, False, False])
        self.assertEqual(outcome.report.unknowns(), ["/items/2/status"])

    def test_an_error_document_is_the_typed_error_whatever_the_command(self) -> None:
        """An error document on a report command raises the `CommandError` of its exit code."""
        with self.assertRaises(CommandError) as caught:
            self.fake(error_document("package sign"), 79).package_sign(PackageSignArgs("ocx.sh/cmake:3"))
        self.assertIsInstance(caught.exception, sdk_exit.error_class(exit_code(79)))

    def test_a_report_command_that_exits_non_zero_without_its_report_is_an_error(self) -> None:
        """A document makes the typed error; bare output makes `ExitedError` with the status."""
        document = json.dumps(
            {
                "schema_version": contract.ERRORS,
                "command": "pull",
                "exit_code": 1,
                "error": {"kind": "internal", "message": "boom", "retryable": False, "context": {}},
            }
        )
        with self.assertRaises(CommandError):
            self.fake(document, 1).pull(PullArgs())
        with self.assertRaises(ExitedError) as bare:
            self.fake("", 1).pull(PullArgs())
        self.assertEqual(bare.exception.status, 1)

    def test_a_failed_call_carries_its_command_words(self) -> None:
        """`ExitedError.command` is the contract's command path, spaces included."""
        with self.assertRaises(ExitedError) as pull:
            self.fake("", 1).pull(PullArgs())
        self.assertEqual(pull.exception.status, 1)
        self.assertEqual(pull.exception.command, "pull")
        with self.assertRaises(ExitedError) as completion:
            self.fake("", 1).shell_completion(ShellCompletionArgs())
        self.assertEqual(completion.exception.command, "shell completion")
        # The words are the contract's, so the retry sets can be matched against them.
        self.assertIn("shell completion", contract.COMMANDS)

    def test_a_call_that_the_signal_ended_carries_its_command_too(self) -> None:
        """A child ended by a signal has no status and still names its command."""
        ocx, _ = client(temp_directory(self))
        with self.assertRaises(ExitedError) as ended:
            ocx.with_env("FAKE_MODE", "selfkill").pull(PullArgs())
        self.assertIsNone(ended.exception.status)
        self.assertEqual(ended.exception.command, "pull")

    def test_a_command_that_runs_another_program_returns_its_exit(self) -> None:
        """The child's own exit is the result; only ocx's own refusal is an error."""
        raw = self.fake("child output", 1).exec(ExecArgs(["false"]))
        self.assertEqual(raw.exit_code, exit_code(1))
        self.assertEqual(raw.stdout, b"child output")
        with self.assertRaises(CommandError, msg="ocx's own refusal"):
            self.fake(error_document("exec"), 79).exec(ExecArgs(["false"]))

    def test_a_passthrough_child_that_prints_a_look_alike_error_document_keeps_its_output(self) -> None:
        """Only a typed error document that names this very command is ocx's refusal."""

        def package_test(stdout: str) -> Raw:
            return self.fake(stdout, 1).package_test(PackageTestArgs("example.invalid/none:1"))

        # Three keys of ocx's error document, but not the document: no `schema_version`, no typed `error`.
        loose = '{"command":"build","exit_code":1,"error":"failed"}'
        raw = package_test(loose)  # a child's own JSON is its output, not ocx's refusal
        self.assertEqual(raw.exit_code, exit_code(1))
        self.assertEqual(raw.stdout, loose.encode())
        # A genuine ocx error document, but for another command: still the child's output.
        other = error_document("exec")
        self.assertEqual(package_test(other).stdout, other.encode())
        # The control: the same document naming this command is ocx's refusal.
        with self.assertRaises(CommandError):
            package_test(error_document("package test"))

    def test_a_shell_stream_command_that_exits_non_zero_is_an_error(self) -> None:
        """A shell stream command with a non-zero exit is never a result."""
        with self.assertRaises(ExitedError) as bare:
            self.fake("partial script", 79).shell_completion(ShellCompletionArgs())
        self.assertEqual(bare.exception.status, 79)
        with self.assertRaises(CommandError):
            self.fake(error_document("shell completion"), 79).shell_completion(ShellCompletionArgs())

    def test_a_report_command_that_also_runs_a_child_keeps_the_childs_failed_output(self) -> None:
        """A failing child in passthrough mode is the result, not an error."""
        raw = self.fake("child output", 1).package_test(PackageTestArgs("example.invalid/none:1"))
        self.assertEqual(raw.exit_code, exit_code(1))
        self.assertEqual(raw.stdout, b"child output")


class Decoding(unittest.TestCase):
    """Union tags and exit codes the SDK does or does not know."""

    def test_a_known_union_tag_missing_a_required_field_is_an_error_not_unknown(self) -> None:
        """A known tag with a missing field is a `DecodeError` naming the tag; an unknown tag decodes."""
        with self.assertRaises(DecodeError) as missing:
            types.Note.from_json({"type": "active_via_paths_grant"})  # `entry` is required by the known tag
        self.assertIn("active_via_paths_grant", str(missing.exception))
        unknown = types.Note.from_json({"type": "from_the_future", "x": 1})
        self.assertIsInstance(unknown, types.UnknownVariant)
        assert isinstance(unknown, types.UnknownVariant)
        self.assertEqual(unknown.tag, "from_the_future")
        self.assertEqual(unknown.raw["x"], 1)

    def test_only_success_is_success_for_a_known_failure_and_an_unknown_code(self) -> None:
        """Zero is success; a known failure and an unknown code are not."""
        self.assertTrue(sdk_exit.is_success(exit_code(0)))
        self.assertFalse(sdk_exit.is_success(exit_code(65)))
        self.assertFalse(sdk_exit.is_success(exit_code(99)))


if __name__ == "__main__":
    unittest.main()
