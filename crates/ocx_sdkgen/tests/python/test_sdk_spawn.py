# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The generated client against the fake child: version refusal, environment, stdin, limits, cancel, deadline, tree.

Reference semantics: `tests/sdk_rust.rs`, module `fake_child` (the spawn half). A raw, non-passthrough call is
`shell_completion`; a passthrough call is `exec`. The fake child ignores their argv when `FAKE_MODE` is set.
"""

import os
import sys
import threading
import time
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

import harness  # registered by run.py
from helpers import SKIP_WINDOWS, binary_json, client, handshake, temp_directory
from ocx_sdk_golden import (
    CallCancelledError,
    CancelToken,
    ContractMismatchError,
    ExecArgs,
    InvalidArgumentError,
    Limits,
    Ocx,
    OcxError,
    OutputTooLargeError,
    PackageAttestArgs,
    PackageExecArgs,
    PackageInstallArgs,
    PackagePushArgs,
    Raw,
    Secret,
    ShellCompletionArgs,
    SpawnError,
    TimedOutError,
    contract,
    spawn,
)


def spawns(log: Path) -> list[str]:
    """Return the logged invocations, one per line; none when nothing spawned."""
    return log.read_text(encoding="utf-8").splitlines() if log.exists() else []


def raw_call(ocx: Ocx) -> Raw:
    """Make a non-passthrough raw call."""
    return ocx.shell_completion(ShellCompletionArgs())


def passthrough_call(ocx: Ocx) -> Raw:
    """Make a passthrough call."""
    return ocx.exec(ExecArgs(["true"]))


def alive(pid: str) -> bool:
    """Probe a pid with signal 0."""
    try:
        os.kill(int(pid), 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    return True


def gone(pid: str) -> bool:
    """Return whether the process is gone for good: absent, or a zombie nobody reaped yet."""
    try:
        stat = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
    except OSError:
        return not alive(pid)
    return stat.rpartition(")")[2].lstrip().startswith("Z")


def wait_for(path: Path, seconds: float) -> bool:
    """Poll up to `seconds` for `path` to exist."""
    deadline = time.monotonic() + seconds
    while not path.exists() and time.monotonic() < deadline:
        time.sleep(0.005)
    return path.exists()


@SKIP_WINDOWS
class FakeChildSpawn(unittest.TestCase):
    """Version refusal, child environment, stdin, limits, cancel, grandchild, timeout and process tree."""

    def assert_gone(self, pid: str, what: str) -> None:
        """Wait up to two seconds for `pid` to be gone: a killed process leaves the table a moment later."""
        deadline = time.monotonic() + 2
        while not gone(pid) and time.monotonic() < deadline:
            time.sleep(0.01)
        self.assertTrue(gone(pid), f"{what} {pid} outlived the call")

    def test_a_command_whose_version_alone_changed_spawns_nothing_beyond_the_handshake(self) -> None:
        """A bumped command version is refused from the cached handshake, twice, with one spawn in all."""
        directory = temp_directory(self)
        ocx, log = client(directory)
        bumped = {name: version + (name == "package push") for name, version in contract.COMMANDS.items()}
        ocx = ocx.with_env("FAKE_HANDSHAKE", binary_json(bumped, contract.REPORTS, contract.ERRORS))

        for _ in range(2):
            with self.assertRaises(ContractMismatchError) as caught:
                ocx.package_push(PackagePushArgs())
            refused = caught.exception
            self.assertIn("package push", refused.subject)
            self.assertEqual(refused.found, refused.expected + 1)
        self.assertEqual(spawns(log), ["--format=json version"], "one handshake, cached for the second call")

        # The control: the same call at the matching contract does spawn the command, so the log counts spawns.
        matching, control_log = client(temp_directory(self))
        try:
            matching.package_push(PackagePushArgs())
        except OcxError:
            pass  # the fake prints no report; only the spawn count matters
        self.assertEqual(len(spawns(control_log)), 2, spawns(control_log))

    def test_a_report_whose_version_changed_is_refused_before_the_command_runs(self) -> None:
        """A bumped report version is refused after the handshake and before the command spawns."""
        ocx, log = client(temp_directory(self))
        bumped = {name: version + (name == "PushReport") for name, version in contract.REPORTS.items()}
        ocx = ocx.with_env("FAKE_HANDSHAKE", binary_json(contract.COMMANDS, bumped, contract.ERRORS))
        with self.assertRaises(ContractMismatchError) as caught:
            ocx.package_push(PackagePushArgs())
        self.assertIn("PushReport", caught.exception.subject)
        self.assertEqual(len(spawns(log)), 1)

    def test_a_refused_argument_never_reaches_the_child(self) -> None:
        """An identifier that reads as an option is refused before anything spawns."""
        ocx, log = client(temp_directory(self))
        with self.assertRaises(InvalidArgumentError):
            ocx.package_install(PackageInstallArgs(["--env=X=1"]))
        self.assertEqual(spawns(log), [], "a refused argument is raised before even the version check spawns")

    def test_a_hyphen_value_where_the_grammar_allows_it_reaches_the_child_verbatim(self) -> None:
        """`command` takes hyphen values, and the child sees them after `--`."""
        ocx, log = client(temp_directory(self))
        ocx.package_exec(PackageExecArgs(["cmake:3"], ["--version"]))  # the fake child exits 0
        self.assertEqual(spawns(log)[-1], "--format=json package exec cmake:3 -- --version")

    def test_the_child_environment_is_the_callers_plus_the_pin(self) -> None:
        """The child sees the caller's variable and the SDK's pin."""
        ocx, _ = client(temp_directory(self))
        done = raw_call(ocx.with_env("FAKE_MODE", "env").with_env("OCX_KEPT", "1"))
        printed = done.stdout.decode("utf-8")
        keys = {line.partition("=")[0] for line in printed.splitlines() if "=" in line}
        for key in ("OCX_BINARY_PIN", "OCX_KEPT"):
            self.assertIn(key, keys, f"{key} missing from {printed}")

    def test_stdin_is_null_unless_a_secret_is_sent(self) -> None:
        """No secret leaves stdin on /dev/null; a stdin secret arrives piped and is closed after."""
        ocx, _ = client(temp_directory(self))
        ocx = ocx.with_env("FAKE_MODE", "stdin")
        self.assertEqual(raw_call(ocx).stdout, b"null\n")
        sent = PackageAttestArgs(
            "predicate.json",
            "https://example.invalid/predicate",
            "example.invalid/none:1",
            identity_token_stdin=Secret("s3cret"),
        )
        self.assertEqual(ocx.package_attest(sent).stdout, b"piped\ns3cret")

    def test_output_over_the_limit_is_an_error_and_the_child_is_gone(self) -> None:
        """A flooding child ends the call with `OutputTooLargeError` and does not outlive it."""
        directory = temp_directory(self)
        pid_file = directory / "pid"
        ocx, _ = client(directory)
        ocx = (
            ocx.with_env("FAKE_MODE", "flood")
            .with_env("FAKE_PID_FILE", str(pid_file))
            .with_limits(Limits(max_stdout=64 * 1024))
        )
        with self.assertRaises(OutputTooLargeError) as caught:
            raw_call(ocx)
        self.assertEqual(caught.exception.stream, "stdout")
        self.assertEqual(caught.exception.limit, 64 * 1024)
        pid = pid_file.read_text(encoding="utf-8").strip()
        self.assertFalse(alive(pid), f"the child {pid} outlived the call")

    def test_a_zero_cancel_grace_does_not_fail_a_run_that_exited_normally(self) -> None:
        """Fifty calls that exit by themselves stay successes with no grace at all."""
        ocx, _ = client(temp_directory(self))
        ocx = ocx.with_env("FAKE_MODE", "env").with_limits(Limits(cancel_grace=0.0))
        for _ in range(50):
            raw_call(ocx)

    def cancelled_call(self, mode: str, grace: float) -> tuple[float, bool]:
        """Cancel once the child is in its final state; return the seconds taken and whether it saw an interrupt."""
        directory = temp_directory(self)
        pid_file = directory / "pid"
        ocx, _ = client(directory)
        token = CancelToken()
        ocx = (
            ocx.with_env("FAKE_MODE", mode)
            .with_env("FAKE_PID_FILE", str(pid_file))
            .with_cancel(token)
            .with_limits(Limits(cancel_grace=grace))
        )
        cancelled_at: list[float] = []

        def canceller() -> None:
            wait_for(pid_file, 10)
            cancelled_at.append(time.monotonic())
            token.cancel()

        thread = threading.Thread(target=canceller)
        thread.start()
        try:
            with self.assertRaises(CallCancelledError):
                raw_call(ocx)
        finally:
            thread.join()
        elapsed = time.monotonic() - cancelled_at[0]
        pid = pid_file.read_text(encoding="utf-8").strip()
        self.assertFalse(alive(pid), f"the child {pid} outlived the call")
        grandchild = directory / "pid.grandchild"
        if grandchild.exists():
            self.assert_gone(grandchild.read_text(encoding="utf-8").strip(), "the grandchild")
        return elapsed, (directory / "pid.interrupted").exists()

    def test_cancelling_interrupts_a_child_that_listens_without_waiting_out_the_grace(self) -> None:
        """A child that handles the interrupt exits at once, long before the grace."""
        elapsed, interrupted = self.cancelled_call("graceful", 20.0)
        self.assertTrue(interrupted, "the child never saw the interrupt, so it was killed outright")
        self.assertLess(elapsed, 5, f"took {elapsed}s, so the grace was waited out")

    def test_cancelling_kills_a_child_that_ignores_the_interrupt_after_the_grace(self) -> None:
        """A child that ignores the interrupt is killed once the grace has run out."""
        grace = 1.0
        elapsed, interrupted = self.cancelled_call("stubborn", grace)
        self.assertFalse(interrupted)
        self.assertGreaterEqual(elapsed, grace, f"killed after {elapsed}s, inside the grace")
        self.assertLess(elapsed, grace + 3, f"took {elapsed}s")

    def daemonised_call(self, grace: float, token: CancelToken | None) -> tuple[Raw | OcxError, float]:
        """Run a child that exits at once while a background process keeps its stdout open for a while."""
        ocx, _ = client(temp_directory(self))
        ocx = ocx.with_env("FAKE_MODE", "daemon").with_limits(Limits(cancel_grace=grace))
        if token is not None:
            ocx = ocx.with_cancel(token)
        started = time.monotonic()
        try:
            result: Raw | OcxError = raw_call(ocx)
        except OcxError as error:
            result = error
        return result, time.monotonic() - started

    def test_output_held_open_by_a_grandchild_ends_the_call_at_the_bound(self) -> None:
        """The call ends as a `SpawnError` within seconds, not when the grandchild lets go."""
        result, elapsed = self.daemonised_call(0.3, None)
        self.assertIsInstance(result, SpawnError)
        self.assertLess(elapsed, 3, f"the call waited {elapsed}s for the grandchild")

    def test_cancelling_returns_while_a_grandchild_still_holds_the_output(self) -> None:
        """A cancel ends the call as `CallCancelledError` while a grandchild still holds the pipe."""
        token = CancelToken()
        timer = threading.Timer(0.2, token.cancel)
        timer.start()
        try:
            result, elapsed = self.daemonised_call(30.0, token)
        finally:
            timer.join()
        self.assertIsInstance(result, CallCancelledError)
        self.assertLess(elapsed, 3, f"the call waited {elapsed}s for the grandchild")

    def test_a_default_call_has_no_deadline(self) -> None:
        """The default limits carry no timeout and an ordinary call completes."""
        self.assertIsNone(Limits().timeout)
        ocx, _ = client(temp_directory(self))
        raw_call(ocx.with_env("FAKE_MODE", "env"))

    def test_a_call_that_finishes_inside_its_timeout_returns_its_output(self) -> None:
        """A call that ends before its deadline returns its result."""
        ocx, _ = client(temp_directory(self))
        ocx = ocx.with_env("FAKE_MODE", "env").with_limits(Limits(timeout=60.0))
        raw_call(ocx)

    def timed_call(
        self, mode: str, *, passthrough: bool, timeout: float, grace: float
    ) -> tuple[OcxError | None, float, Path]:
        """Run `mode` for a call that outlives `timeout`; return the error, the seconds taken and the directory."""
        directory = temp_directory(self)
        ocx, _ = client(directory)
        ocx = (
            ocx.with_env("FAKE_MODE", mode)
            .with_env("FAKE_PID_FILE", str(directory / "pid"))
            .with_limits(Limits(timeout=timeout, cancel_grace=grace))
        )
        started = time.monotonic()
        error: OcxError | None = None
        try:
            (passthrough_call if passthrough else raw_call)(ocx)
        except OcxError as caught:
            error = caught
        return error, time.monotonic() - started, directory

    def test_a_call_past_its_timeout_returns_timed_out_and_the_child_is_gone(self) -> None:
        """A sleeping child is ended at the deadline with `TimedOutError` naming the command and the timeout."""
        timeout = 1.0
        error, elapsed, directory = self.timed_call("sleep", passthrough=False, timeout=timeout, grace=1.0)
        self.assertIsInstance(error, TimedOutError)
        assert isinstance(error, TimedOutError)
        self.assertEqual(error.timeout, timeout)
        self.assertGreaterEqual(elapsed, timeout, f"returned after {elapsed}s, before the deadline")
        self.assertLess(elapsed, timeout + 3, f"took {elapsed}s")
        pid = (directory / "pid").read_text(encoding="utf-8").strip()
        self.assertFalse(alive(pid), f"the child {pid} outlived the call")
        shown = str(error)
        self.assertIn("shell completion", shown)
        self.assertIn("1", shown)

    def test_a_timeout_kills_the_whole_process_tree_and_closes_the_output(self) -> None:
        """A grandchild that holds stdout open dies with the call; the call does not wait out its 60 seconds."""
        timeout, grace = 1.0, 1.0
        error, elapsed, directory = self.timed_call("tree", passthrough=False, timeout=timeout, grace=grace)
        self.assertIsInstance(error, TimedOutError)
        self.assertLess(elapsed, timeout + grace + 3, f"took {elapsed}s")
        grandchild = (directory / "pid.grandchild").read_text(encoding="utf-8").strip()
        self.assert_gone(grandchild, "the grandchild")

    def test_a_timeout_on_a_passthrough_call_kills_its_tree_too(self) -> None:
        """The same holds for a passthrough call."""
        error, _, directory = self.timed_call("tree", passthrough=True, timeout=1.0, grace=1.0)
        self.assertIsInstance(error, TimedOutError)
        grandchild = (directory / "pid.grandchild").read_text(encoding="utf-8").strip()
        self.assert_gone(grandchild, "the grandchild")

    def test_cancelling_kills_the_whole_process_tree_and_returns_promptly(self) -> None:
        """A cancel ends the call and the tree within the grace plus a margin."""
        grace = 1.0
        elapsed, _ = self.cancelled_call("tree", grace)
        self.assertLess(elapsed, grace + 3, f"took {elapsed}s")

    @SKIP_WINDOWS
    def test_an_argument_the_start_refuses_is_a_spawn_error_with_its_cause(self) -> None:
        """A NUL in an argument makes the start raise `ValueError`; the call raises `SpawnError` holding it."""
        ocx, _ = client(temp_directory(self))
        with self.assertRaises(SpawnError) as caught:
            ocx.package_exec(PackageExecArgs(["cmake:3"], ["sh\0"]))
        self.assertIsInstance(caught.exception.__cause__, ValueError)

    def test_a_stderr_handler_that_calls_the_client_does_not_deadlock_the_handshake(self) -> None:
        """The handler of the version check runs after the handshake lock is released."""
        ocx = Ocx(harness.FAKE_OCX)
        output = spawn.Output(status=0, stdout=handshake().encode(), stderr=b"warning")
        heard: list[str] = []

        def handler(command: str, stderr: bytes) -> None:
            heard.append(command)
            ocx.handshake()

        ocx = ocx.with_stderr_handler(handler)
        with mock.patch.object(spawn, "run", return_value=output):
            worker = threading.Thread(target=ocx.handshake, daemon=True)
            worker.start()
            worker.join(5)
        self.assertFalse(worker.is_alive(), "the handler deadlocked on the handshake lock")
        self.assertEqual(heard, ["version"])

    def test_a_partial_write_of_the_secret_is_continued(self) -> None:
        """An unbuffered pipe may take a few bytes per write; the writer loops until all are written."""
        written = bytearray()

        class Pipe:
            closed = False

            def write(self, data: memoryview) -> int:
                taken = data[:3]
                written.extend(taken)
                return len(taken)

            def close(self) -> None:
                self.closed = True

        pipe = Pipe()
        process: Any = mock.Mock(stdin=pipe)
        spawn._Writer(process, b"0123456789").run()
        self.assertEqual(bytes(written), b"0123456789")
        self.assertTrue(pipe.closed)

    def test_limits_that_no_call_could_meet_are_refused(self) -> None:
        """A negative or NaN limit is a `ValueError` naming the field."""
        for field, value in (
            ("timeout", -1.0),
            ("timeout", float("nan")),
            ("cancel_grace", -0.5),
            ("cancel_grace", float("nan")),
            ("max_stdout", -1),
            ("max_stderr", -1),
        ):
            with self.subTest(field=field, value=value), self.assertRaisesRegex(ValueError, field):
                limits: dict[str, Any] = {field: value}
                Limits(**limits)
        Limits(timeout=0.0, cancel_grace=0.0, max_stdout=0, max_stderr=0)

    @unittest.skipUnless(sys.platform == "linux", "reads the process group of a child; Linux only")
    def test_only_a_call_the_sdk_can_end_leaves_the_callers_process_group(self) -> None:
        """A bare passthrough call stays in the caller's group; a deadline or an ordinary call leads its own."""
        own = str(os.getpgrp())  # pyright: ignore[reportAttributeAccessIssue] # POSIX only: the fake child skips on Windows

        def group_of(*, passthrough: bool, limited: bool) -> str:
            ocx, _ = client(temp_directory(self))
            ocx = ocx.with_env("FAKE_MODE", "pgrp")
            if limited:
                ocx = ocx.with_limits(Limits(timeout=60.0))
            done = (passthrough_call if passthrough else raw_call)(ocx)
            return done.stdout.decode("utf-8").strip()

        self.assertEqual(group_of(passthrough=True, limited=False), own, "a bare passthrough call stays in the group")
        self.assertNotEqual(group_of(passthrough=True, limited=True), own, "a passthrough call with a deadline leads")
        self.assertNotEqual(group_of(passthrough=False, limited=False), own, "an ordinary call leads its own")


if __name__ == "__main__":
    unittest.main()
