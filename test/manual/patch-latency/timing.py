"""Interleaved process timing: the measurement core of the patch/config latency rows.

Each round runs one process of every variant in a shuffled order, so slow load drift reaches every variant alike.
CPU time is `ru_utime + ru_stime` from `wait4`; wall time is `perf_counter_ns` around spawn and `wait4`.
"""

from __future__ import annotations

import math
import os
import random
import subprocess
import time
from dataclasses import dataclass, field


@dataclass(frozen=True)
class Variant:
    name: str
    argv: list[str]
    env: dict[str, str]
    cwd: str


@dataclass
class Samples:
    cpu_ms: list[float] = field(default_factory=list)
    wall_ms: list[float] = field(default_factory=list)


def run_once(variant: Variant) -> tuple[float, float, int]:
    """One process: (cpu ms, wall ms, exit status). Output goes to /dev/null."""
    start = time.perf_counter_ns()
    process = subprocess.Popen(
        variant.argv,
        env=variant.env,
        cwd=variant.cwd,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    _, status, usage = os.wait4(process.pid, 0)
    wall = (time.perf_counter_ns() - start) / 1e6
    process.returncode = 0  # reaped by wait4 above; Popen must not wait again
    cpu = (usage.ru_utime + usage.ru_stime) * 1e3
    return cpu, wall, os.waitstatus_to_exitcode(status)


def measure(variants: list[Variant], rounds: int, warmup: int, seed: int) -> dict[str, Samples]:
    """`warmup` discarded rounds, then `rounds` recorded ones. Any non-zero exit aborts the row."""
    rng = random.Random(seed)
    samples = {v.name: Samples() for v in variants}
    order = list(variants)
    for index in range(warmup + rounds):
        rng.shuffle(order)
        for variant in order:
            cpu, wall, code = run_once(variant)
            if code != 0:
                raise RuntimeError(f"{variant.name} exited {code}: {' '.join(variant.argv)}")
            if index >= warmup:
                samples[variant.name].cpu_ms.append(cpu)
                samples[variant.name].wall_ms.append(wall)
    return samples


def percentile(values: list[float], p: float) -> float:
    """Nearest rank: the value at rank ceil(p/100 * n) of the sorted values."""
    ordered = sorted(values)
    return ordered[max(0, math.ceil(p / 100 * len(ordered)) - 1)]


def summarize(samples: Samples) -> dict[str, float]:
    return {
        "cpu_p50": percentile(samples.cpu_ms, 50),
        "cpu_p95": percentile(samples.cpu_ms, 95),
        "wall_p50": percentile(samples.wall_ms, 50),
        "wall_p95": percentile(samples.wall_ms, 95),
        "runs": len(samples.cpu_ms),
    }


def added(variant: dict[str, float], baseline: dict[str, float]) -> dict[str, float]:
    """The variant's percentiles minus the baseline's."""
    return {key: variant[key] - baseline[key] for key in ("cpu_p50", "cpu_p95", "wall_p50", "wall_p95")}


def load_average() -> float:
    """The 1-minute load average."""
    with open("/proc/loadavg", encoding="ascii") as handle:
        return float(handle.read().split()[0])
