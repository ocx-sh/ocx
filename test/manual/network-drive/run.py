#!/usr/bin/env python3
"""Two clients on one NFS or SMB drive. Run as root, on a machine you can throw away (`vm.sh` starts one):

    python3 run.py --throwaway-machine [--ocx PATH] [--drive NAME] [--case TEXT]
                   [--report PATH] [--break-proof DRIVE]

Exit status: 0 every row passed, 1 a row failed or did not run, 64 refused, 130 interrupted.
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import sys
import time
from errno import EAGAIN
from pathlib import Path

from cases import CASES, Context
from drives import DRIVES, MOUNT, Drive, Machine

REFUSAL = (
    "run.py installs servers and changes the network of the machine it runs on, so it only runs with "
    "--throwaway-machine (vm.sh starts such a machine)."
)


def describe(errno: int | None) -> str:
    return "the lock" if errno is None else f"refused with {os.strerror(errno)!r}"


def prove_setup(context: Context, *, broken: bool = False) -> None:
    """The two clients really are two: each sees the other's file, and its lock unless the drive has none."""
    drive = context.drive
    for client in (context.first, context.second):
        table = client.run("findmnt", "-n", "-o", "OPTIONS", str(MOUNT)).stdout.strip()
        assert drive.negotiated in table.split(","), (
            f"{client.name} mounted with {table}"
        )

    path = f"{MOUNT}/proof"
    first, second = context.first.agent(), context.second.agent()
    first(f"open('{path}', 'w').write('client1')")
    seen = second(f"open('{path}').read()")
    assert seen == "client1", f"client 2 read {seen!r}"

    # Client 2 holds the file open first: the only opener of an NFS 4 file gets a delegation and then locks
    # without asking the server.
    second(f"held = open('{path}', 'r+b', buffering=0)")
    first(
        f"held = open('{path}', 'r+b', buffering=0); fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)"
    )
    try:
        second("fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)")
        got = None
    except OSError as error:
        if error.errno is None:
            raise
        got = error.errno
    expected = drive.lock_errno
    if broken:
        expected = None if expected else EAGAIN
    assert got == expected, (
        f"client 2 got {describe(got)}, expected {describe(expected)}"
    )


Row = tuple[str, str, str, str, str]  # drive, case, result, seconds, detail


def run_drive(
    machine: Machine,
    drive: Drive,
    ocx: Path | None,
    broken: bool,
    wanted: list[str] | None,
) -> list[Row]:
    """One row per proof and case. A case left out by `wanted` is not run; the proof always runs."""
    rows: list[Row] = []
    context = Context(machine, drive, *machine.clients, ocx)
    proof = ("set-up proof", lambda c: prove_setup(c, broken=broken))
    for name, step in [proof, *CASES]:
        reason = None
        if rows and rows[0][2] != "pass":
            reason = "the set-up proof failed"
        elif rows and wanted and not any(text in name for text in wanted):
            reason = "not selected"
        if reason:
            rows.append((drive.name, name, "not run", "", reason))
            continue
        print(f"{drive.name}: {name}", flush=True)
        begun = time.monotonic()
        try:
            with machine.mounted(drive):
                result, detail = "pass", step(context) or ""
        except Exception as error:  # noqa: BLE001 - a failed case is a row, and the next one still runs
            result, detail = (
                "FAIL",
                " ".join(f"{type(error).__name__}: {error}".split()),
            )
        rows.append(
            (drive.name, name, result, f"{time.monotonic() - begun:.0f}", detail)
        )
        print(f"{drive.name}: {name}: {result} {detail}", flush=True)
    return rows


HEADER = ("drive", "case", "result", "seconds", "detail")


def table(rows: list[Row]) -> str:
    lines = [HEADER, ("---",) * len(HEADER), *rows]
    return "\n".join(
        "| " + " | ".join(cell.replace("|", "\\|") for cell in line) + " |"
        for line in lines
    )


def interrupt(*_signal) -> None:
    raise KeyboardInterrupt


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--throwaway-machine",
        action="store_true",
        help="this machine may be changed and discarded",
    )
    parser.add_argument("--ocx", type=Path, help="the `ocx` binary the cases run")
    names = [drive.name for drive in DRIVES]
    parser.add_argument(
        "--break-proof",
        choices=names,
        help="expect the wrong lock result, to see the run fail",
    )
    parser.add_argument(
        "--drive",
        action="append",
        choices=names,
        help="run only this drive; may repeat",
    )
    parser.add_argument(
        "--case",
        action="append",
        help="run only cases whose name holds this text; may repeat",
    )
    parser.add_argument(
        "--report", type=Path, help="write the result table to this file as JSON"
    )
    arguments = parser.parse_args()
    if not arguments.throwaway_machine:
        print(REFUSAL, file=sys.stderr)
        return 64
    if os.geteuid() != 0:
        print("run.py needs root on the throwaway machine.", file=sys.stderr)
        return 64
    ocx = arguments.ocx.resolve() if arguments.ocx else None
    if ocx and not os.access(ocx, os.X_OK):
        parser.error(f"--ocx {ocx} is not an executable file")

    for number in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, interrupt)
    rows: list[Row] = []
    begun = time.monotonic()
    try:
        with Machine() as machine:
            try:
                for drive in DRIVES:
                    if arguments.drive and drive.name not in arguments.drive:
                        names = ["set-up proof", *(name for name, _ in CASES)]
                        rows += [
                            (drive.name, name, "not run", "", "not selected")
                            for name in names
                        ]
                        continue
                    broken = drive.name == arguments.break_proof
                    rows += run_drive(machine, drive, ocx, broken, arguments.case)
            finally:
                signal.signal(
                    signal.SIGINT, signal.SIG_IGN
                )  # a second Ctrl-C must not cut the teardown short
    except KeyboardInterrupt:
        print("interrupted", file=sys.stderr)
        return 130
    print(table(rows), flush=True)
    print(f"{time.monotonic() - begun:.0f} s", flush=True)
    if arguments.report:
        arguments.report.write_text(
            json.dumps([dict(zip(HEADER, row, strict=True)) for row in rows], indent=2)
            + "\n"
        )
    return 0 if all(row[2] == "pass" for row in rows) else 1


if __name__ == "__main__":
    sys.exit(main())
