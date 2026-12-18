# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Smoke test of fake_ocx.py: each mode shows its observable effect when spawned directly."""

import os
import select
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from typing import Any

FAKE = Path(__file__).absolute().parent / "fake_ocx.py"


def wait_for(path: Path) -> str:
    """Return the text of `path` once it exists."""
    deadline = time.monotonic() + 10
    while not path.exists():
        if time.monotonic() > deadline:
            raise AssertionError(f"{path} never appeared")
        time.sleep(0.02)
    return path.read_text(encoding="utf-8").strip()


@unittest.skipUnless(os.name == "posix", "the fake child is POSIX only")
class FakeOcx(unittest.TestCase):
    """Every mode of the fake child."""

    def setUp(self) -> None:
        """Make a scratch directory for the pid and log files."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.pid_file = self.tmp / "pid"

    def popen(self, *args: str, mode: str | None = None, **kwargs: Any) -> subprocess.Popen[Any]:
        """Start the fake with `FAKE_MODE` set to `mode` and a pid file; kill it at cleanup."""
        env = {**os.environ, "FAKE_PID_FILE": str(self.pid_file), "FAKE_LOG": str(self.tmp / "log")}
        env.pop("FAKE_MODE", None)
        if mode:
            env["FAKE_MODE"] = mode
        proc = subprocess.Popen([sys.executable, str(FAKE), *args], env=env, start_new_session=True, **kwargs)
        self.addCleanup(self.reap, proc)
        return proc

    @staticmethod
    def reap(proc: subprocess.Popen[Any]) -> None:
        """Kill the process group of `proc` and collect it."""
        try:
            os.killpg(proc.pid, signal.SIGKILL)  # pyright: ignore[reportAttributeAccessIssue] # POSIX only: the fake child skips on Windows
        except ProcessLookupError:
            pass
        proc.wait()
        for stream in (proc.stdin, proc.stdout, proc.stderr):
            if stream:
                stream.close()

    def test_the_handshake_is_answered_and_logged(self) -> None:
        """`--format=json version` prints FAKE_HANDSHAKE and the argv is logged."""
        env = {**os.environ, "FAKE_HANDSHAKE": '{"v":1}', "FAKE_LOG": str(self.tmp / "log")}
        done = subprocess.run(
            [sys.executable, str(FAKE), "--format=json", "version"], env=env, capture_output=True, check=False
        )
        self.assertEqual((done.returncode, done.stdout), (0, b'{"v":1}'))
        self.assertEqual((self.tmp / "log").read_text(encoding="utf-8"), "--format=json version\n")

    def test_the_default_prints_and_exits_as_told(self) -> None:
        """Without a mode, FAKE_STDOUT, FAKE_STDERR and FAKE_EXIT apply."""
        env = {**os.environ, "FAKE_STDOUT": "out", "FAKE_STDERR": "err", "FAKE_EXIT": "7"}
        env.pop("FAKE_MODE", None)
        done = subprocess.run([sys.executable, str(FAKE), "other"], env=env, capture_output=True, check=False)
        self.assertEqual((done.returncode, done.stdout, done.stderr), (7, b"out", b"err"))

    def test_the_first_argument_selects_the_mode(self) -> None:
        """With FAKE_MODE unset the first argument is the mode."""
        proc = self.popen("pgrp", stdout=subprocess.PIPE)
        self.assertEqual(proc.communicate()[0].strip(), str(proc.pid).encode())

    def test_stdin_mode_tells_null_from_piped(self) -> None:
        """/dev/null reads `null`; a pipe reads `piped` and is echoed."""
        null = self.popen(mode="stdin", stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
        self.assertEqual(null.communicate()[0], b"null\n")
        piped = self.popen(mode="stdin", stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.assertEqual(piped.communicate(b"secret")[0], b"piped\nsecret")

    def test_env_mode_dumps_the_environment(self) -> None:
        """The dump holds the variables the child was given."""
        out, _ = self.popen(mode="env", stdout=subprocess.PIPE).communicate()
        self.assertIn(f"FAKE_PID_FILE={self.pid_file}".encode(), out.splitlines())

    def test_flood_mode_writes_without_end(self) -> None:
        """The child writes at least a megabyte and records its pid."""
        proc = self.popen(mode="flood", stdout=subprocess.PIPE)
        assert proc.stdout is not None
        self.assertEqual(len(proc.stdout.read(1 << 20)), 1 << 20)
        self.assertEqual(wait_for(self.pid_file), str(proc.pid))

    def test_graceful_mode_notes_the_interrupt_and_exits(self) -> None:
        """SIGINT leaves the `.interrupted` marker and exit status 0."""
        proc = self.popen(mode="graceful")
        wait_for(self.pid_file)
        proc.send_signal(signal.SIGINT)
        self.assertEqual(proc.wait(timeout=10), 0)
        self.assertEqual(wait_for(Path(f"{self.pid_file}.interrupted")), "interrupted")

    def test_stubborn_mode_ignores_the_interrupt(self) -> None:
        """The child outlives SIGINT."""
        proc = self.popen(mode="stubborn")
        wait_for(self.pid_file)
        proc.send_signal(signal.SIGINT)
        time.sleep(0.3)
        self.assertIsNone(proc.poll())

    def test_daemon_mode_exits_while_stdout_stays_open(self) -> None:
        """The child exits 0 but the pipe holds no end-of-file while the sleeper lives."""
        proc = self.popen(mode="daemon", stdout=subprocess.PIPE)
        assert proc.stdout is not None
        self.assertEqual(proc.wait(timeout=10), 0)
        self.assertEqual(select.select([proc.stdout], [], [], 0.3)[0], [])

    def test_pgrp_mode_prints_its_process_group(self) -> None:
        """Started in a new session, the group is the pid."""
        proc = self.popen(mode="pgrp", stdout=subprocess.PIPE)
        self.assertEqual(proc.communicate()[0].strip(), str(proc.pid).encode())

    def test_selfkill_mode_dies_by_sigkill(self) -> None:
        """The status is -SIGKILL."""
        self.assertEqual(self.popen(mode="selfkill").wait(timeout=10), -signal.SIGKILL)  # pyright: ignore[reportAttributeAccessIssue] # POSIX only: the fake child skips on Windows

    def test_sleep_mode_records_its_pid_and_idles(self) -> None:
        """The pid file holds the child's pid and the child keeps running."""
        proc = self.popen(mode="sleep")
        self.assertEqual(wait_for(self.pid_file), str(proc.pid))
        self.assertIsNone(proc.poll())

    def test_tree_mode_starts_a_live_grandchild(self) -> None:
        """The grandchild pid is written first and the process exists."""
        proc = self.popen(mode="tree")
        wait_for(self.pid_file)
        grandchild = int(wait_for(Path(f"{self.pid_file}.grandchild")))
        self.assertNotEqual(grandchild, proc.pid)
        os.kill(grandchild, 0)


if __name__ == "__main__":
    unittest.main()
