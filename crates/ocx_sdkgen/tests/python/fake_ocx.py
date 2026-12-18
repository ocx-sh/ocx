#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""A stand-in for `ocx` that the SDK's runtime tests spawn, ported from `fixtures/fake_ocx.sh`. POSIX only.

`FAKE_MODE` (else the first argument) picks one fixed behaviour; see `MODES` and `fixtures/fake_ocx.sh` for each.
Environment: `FAKE_LOG` gets one argv line per call, `FAKE_HANDSHAKE` answers `--format=json version`,
`FAKE_STDOUT`, `FAKE_STDERR` and `FAKE_EXIT` shape any other call, and `FAKE_PID_FILE` receives the pid once a mode
reaches its final state (`tree` writes the grandchild's pid to `$FAKE_PID_FILE.grandchild` first).
"""

import os
import signal
import subprocess
import sys
import time

SLEEPER = [sys.executable, "-c", "import time; time.sleep(60)"]


def write_atomic(path: str, text: str) -> None:
    """Publish `text` at `path` so a reader never sees a partial file."""
    with open(path + ".tmp", "w", encoding="utf-8") as handle:
        handle.write(text)
    os.replace(path + ".tmp", path)


def pid_file() -> str:
    """Return the pid file path, which the modes that run on require."""
    return os.environ["FAKE_PID_FILE"]


def idle(seconds: float) -> None:
    """Sleep forever in `seconds` steps."""
    while True:
        time.sleep(seconds)


def mode_stdin() -> None:
    """Say whether stdin is /dev/null; when piped, echo it."""
    if os.path.samestat(os.fstat(0), os.stat(os.devnull)):
        print("null")
    else:
        print("piped")
        sys.stdout.flush()
        sys.stdout.buffer.write(sys.stdin.buffer.read())
        sys.stdout.flush()


def mode_env() -> None:
    """Dump the environment as `KEY=value` lines."""
    sys.stdout.write("".join(f"{key}={value}\n" for key, value in os.environ.items()))


def mode_flood() -> None:
    """Write stdout without end."""
    write_atomic(pid_file(), f"{os.getpid()}\n")
    chunk = b"y\n" * 4096
    while True:
        os.write(1, chunk)


def mode_graceful() -> None:
    """Note an interrupt and exit 0."""

    def on_interrupt(_signal: int, _frame: object) -> None:
        write_atomic(pid_file() + ".interrupted", "interrupted\n")
        os._exit(0)

    signal.signal(signal.SIGINT, on_interrupt)
    write_atomic(pid_file(), f"{os.getpid()}\n")
    idle(1)


def mode_daemon() -> None:
    """Exit at once while a sleeper keeps the inherited stdout open."""
    subprocess.Popen([sys.executable, "-c", "import time; time.sleep(5)"])


def mode_pgrp() -> None:
    """Print the process group."""
    print(os.getpgrp())  # pyright: ignore[reportAttributeAccessIssue] # POSIX only: the fake child skips on Windows


def mode_selfkill() -> None:
    """End with SIGKILL."""
    os.kill(os.getpid(), signal.SIGKILL)  # pyright: ignore[reportAttributeAccessIssue] # POSIX only: the fake child skips on Windows


def mode_sleep() -> None:
    """Idle until killed."""
    write_atomic(pid_file(), f"{os.getpid()}\n")
    idle(60)


def mode_tree() -> None:
    """Start a background sleeper and wait on it."""
    grandchild = subprocess.Popen(SLEEPER)
    write_atomic(pid_file() + ".grandchild", f"{grandchild.pid}\n")
    write_atomic(pid_file(), f"{os.getpid()}\n")
    grandchild.wait()


def mode_stubborn() -> None:
    """Ignore the interrupt."""
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    write_atomic(pid_file(), f"{os.getpid()}\n")
    idle(1)


MODES = {
    "stdin": mode_stdin,
    "env": mode_env,
    "flood": mode_flood,
    "graceful": mode_graceful,
    "daemon": mode_daemon,
    "pgrp": mode_pgrp,
    "selfkill": mode_selfkill,
    "sleep": mode_sleep,
    "tree": mode_tree,
    "stubborn": mode_stubborn,
}


def main(argv: list[str]) -> int:
    """Log the call, answer the handshake or run the selected mode; return the exit status."""
    if os.environ.get("FAKE_LOG"):
        with open(os.environ["FAKE_LOG"], "a", encoding="utf-8") as log:
            log.write(" ".join(argv) + "\n")
    if argv == ["--format=json", "version"]:
        sys.stdout.write(os.environ.get("FAKE_HANDSHAKE", ""))
        return 0
    mode = os.environ.get("FAKE_MODE") or (argv[0] if argv else "")
    if mode in MODES:
        MODES[mode]()
        sys.stdout.flush()
        return 0
    sys.stderr.write(os.environ.get("FAKE_STDERR", ""))
    sys.stdout.write(os.environ.get("FAKE_STDOUT", ""))
    return int(os.environ.get("FAKE_EXIT", "0"))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
