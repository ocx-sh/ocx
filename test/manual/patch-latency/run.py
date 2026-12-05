"""Latency rows of ADR patch_config_v2 section 13.1 against one `ocx` binary.

    uv run --directory test python manual/patch-latency/run.py --bin PATH --work DIR [options]

The method is the one `p3_latency.md` states: variants interleaved in shuffled order each round, warm-up rounds
discarded, added CPU and wall p50 / p95 over the row's baseline, and an A/A control (the baseline run twice).
Exit status: 0 all rows timed, 1 a failure, 3 a row skipped because the host never got quiet, 4 a --limit exceeded.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))  # the test directory: `src.*`
sys.path.insert(0, str(Path(__file__).resolve().parent))

import timing
import world as fx
from budget import UsageError, effective_limit, parse_references, scale_factor
from timing import Variant

ROWS = {
    "config": "config load, chains of 1, 4 and 16 documents of 8 KiB",
    "launcher": "rule-set read on `launcher exec`, 2x256, 4x128 and 4x256 rules",
    "reconcile": "rule-set read on `self activate --reconcile`, same sets",
    "matching": "declarative matching, 50 packages x 50 rules (not indexable and indexable)",
    "starlark": "Starlark matching, 10 rules with 2 scripts",
}


class Fixtures:
    def __init__(self, world: fx.World) -> None:
        self.world = world
        self.homes: dict[str, object] = {}

    def entry_home(self, name: str, sources: list[str] | None = None, managed: str | None = None):
        """A home with the entry package installed and its one-tool project locked, pulled and consented."""
        if name in self.homes:
            return self.homes[name]
        w = self.world
        ocx = w.home(name)
        pkg = w.entry_package()
        ocx.plain("package", "install", pkg.short)
        if managed:
            ocx.env["OCX_MANAGED_CONFIG"] = managed
            ocx.run("config", "update", format=None)
        if sources:
            fx.point_at_sources(ocx, sources)
        w.lock_and_pull(ocx, w.project("one", [pkg]))
        self.homes[name] = ocx
        return ocx

    def many_home(self, name: str, sources: list[str]):
        if name in self.homes:
            return self.homes[name]
        w = self.world
        ocx = w.home(name)
        packages = w.many_packages(50)
        project = w.project("fifty", packages)
        w.lock_and_pull(ocx, project)
        fx.point_at_sources(ocx, sources)
        self.homes[name] = ocx
        return ocx

    def rule_sets(self, prefix: str, count: int, rules: int, *, indexable: bool = False) -> list[str]:
        docs = [fx.rule_document(f"{prefix}{i}", rules, self.world.registry, indexable=indexable) for i in range(count)]
        return self.world.publish_rule_sets(prefix, docs)


def variant(ocx, name: str, args: list[str], cwd: Path) -> Variant:
    return Variant(name, [str(ocx.binary), "--offline", *args], dict(ocx.env), str(cwd))


def launcher_variant(ocx, name: str, pkg) -> Variant:
    root = ocx.json("package", "which", pkg.short)["paths"][pkg.short]["path"]
    return variant(ocx, name, ["launcher", "exec", root, "--", "hello"], ocx.ocx_home)


RECONCILE = ["self", "activate", "--reconcile", "--shell=bash", "--shell-pid", "1"]


def build_row(row: str, fixtures: Fixtures) -> tuple[str, list[Variant], list[str]]:
    """The row's baseline name, its variants (baseline first) and the names that are measured against it."""
    w = fixtures.world
    one = w.project("one", [w.entry_package()])
    if row == "config":
        variants = [variant(fixtures.entry_home("cfg_base"), "base", ["env"], one)]
        for length in (1, 4, 16):
            leaf = w.publish_config_chain(f"p3cfg{length}", length)
            variants.append(variant(fixtures.entry_home(f"cfg_{length}", managed=leaf), f"chain_{length}x8KiB", ["env"], one))
        return "base", variants, [v.name for v in variants[1:]]
    if row in ("launcher", "reconcile"):
        shapes = {"2x256": (2, 256), "4x128": (4, 128), "4x256": (4, 256)}
        pkg = w.entry_package()
        base = fixtures.entry_home("rs_base")
        homes = {"base": base}
        for label, (count, rules) in shapes.items():
            homes[label] = fixtures.entry_home(f"rs_{label}", sources=fixtures.rule_sets(f"p3rs{label.replace('x', '_')}", count, rules))
        if row == "launcher":
            variants = [launcher_variant(ocx, label, pkg) for label, ocx in homes.items()]
        else:
            variants = [variant(ocx, label, RECONCILE, one) for label, ocx in homes.items()]
        return "base", variants, list(shapes)
    if row == "starlark":
        pkg = w.entry_package()
        base = fixtures.entry_home("rs_base")
        decl = fixtures.entry_home("sl_decl", sources=fixtures.rule_sets("p3sldecl", 1, 10))
        script_ref = w.publish_rule_sets("p3slscript", [fx.scripted_document(w.registry)])
        scripted = fixtures.entry_home("sl_script", sources=script_ref)
        variants = [launcher_variant(base, "base", pkg), launcher_variant(decl, "decl10", pkg), launcher_variant(scripted, "script10", pkg)]
        return "base", variants, ["decl10", "script10"]
    if row == "matching":
        fifty = w.project("fifty", w.many_packages(50))
        base = fixtures.many_home("m_base", fixtures.rule_sets("p3m1", 1, 1))
        plain = fixtures.many_home("m_50", fixtures.rule_sets("p3m50", 1, 50))
        indexed = fixtures.many_home("m_50idx", fixtures.rule_sets("p3m50i", 1, 50, indexable=True))
        variants = [variant(base, "base", ["env"], fifty), variant(plain, "rules50", ["env"], fifty), variant(indexed, "rules50_indexable", ["env"], fifty)]
        return "base", variants, ["rules50", "rules50_indexable"]
    raise SystemExit(f"unknown row {row}")


def wait_quiet(limit: float, wait_seconds: float, on_busy: str) -> tuple[bool, float]:
    """True when the row may be timed. `on_busy` is wait (poll up to `wait_seconds`, then skip), skip or run."""
    deadline = time.monotonic() + (wait_seconds if on_busy == "wait" else 0)
    while True:
        load = timing.load_average()
        if load <= limit or on_busy == "run":
            return True, load
        if time.monotonic() >= deadline:
            return False, load
        time.sleep(15)


def host_facts(binary: Path) -> dict:
    cpuinfo = Path("/proc/cpuinfo").read_text().splitlines()
    cpu = next((line.split(":", 1)[1].strip() for line in cpuinfo if line.startswith("model name")), "unknown")
    head = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=False).stdout.strip()
    return {
        "cpu": cpu,
        "threads": os.cpu_count(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "binary_bytes": binary.stat().st_size,
        "git_head": head,
        "load_at_start": timing.load_average(),
    }


def table(row: str, baseline: str, targets: list[str], summary: dict, load: tuple[float, float]) -> str:
    base = summary[baseline]
    lines = [
        f"Row `{row}`, {base['runs']} runs per variant, load average {load[0]:.2f} at the start and {load[1]:.2f} at the end.",
        "",
        "| Variant | CPU p50 / p95 (ms) | Wall p50 / p95 (ms) | Added CPU p50 / p95 | Added wall p50 / p95 |",
        "|---|---|---|---|---|",
    ]
    for name in [baseline, *targets, "aa"]:
        s = summary[name]
        d = timing.added(s, base) if name != baseline else None
        extra = f"{d['cpu_p50']:.2f} / {d['cpu_p95']:.2f} | {d['wall_p50']:.2f} / {d['wall_p95']:.2f}" if d else "- | -"
        lines.append(f"| {name} | {s['cpu_p50']:.2f} / {s['cpu_p95']:.2f} | {s['wall_p50']:.2f} / {s['wall_p95']:.2f} | {extra} |")
    return "\n".join(lines)


def parse_limits(specs: list[str]) -> dict[str, dict[str, float]]:
    limits: dict[str, dict[str, float]] = {}
    for spec in specs:
        target, _, value = spec.partition("=")
        row, _, name = target.partition(":")
        if row not in ROWS or not name or not value:
            raise SystemExit(f"bad --limit {spec!r}, expected ROW:VARIANT=MS")
        limits.setdefault(row, {})[name] = float(value)
    return limits


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--bin", required=True, type=Path)
    parser.add_argument("--work", required=True, type=Path, help="scratch directory (OCX_HOME of every variant lives here)")
    parser.add_argument("--rows", default=",".join(ROWS), help=f"comma list of: {', '.join(ROWS)}")
    parser.add_argument("--rounds", type=int, default=250)
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--max-load", type=float, default=3.0, help="1-minute load average above which a row is not timed")
    parser.add_argument("--on-busy", choices=("wait", "skip", "run"), default="wait")
    parser.add_argument("--wait-seconds", type=float, default=600)
    parser.add_argument(
        "--limit",
        action="append",
        default=[],
        metavar="ROW:VARIANT=MS",
        help="fail (exit 4) when the variant's added CPU p95 over its row baseline exceeds MS; repeatable",
    )
    parser.add_argument(
        "--reference-base",
        action="append",
        default=[],
        metavar="ROW=MS",
        help="base CPU p50 of the reference machine for ROW; when this run's base is slower, every --limit of ROW "
        "is scaled by base / MS (never below 1); repeatable",
    )
    parser.add_argument("--out", type=Path, help="write the results as JSON here")
    args = parser.parse_args()

    binary = args.bin.resolve()
    work = args.work.resolve()
    if Path.home() / ".ocx" in work.parents:
        raise SystemExit("refusing to work under ~/.ocx")
    work.mkdir(parents=True, exist_ok=True)
    os.environ["OCX_COMMAND"] = str(binary)  # the fixtures' `src.runner` reads the binary from here
    world = fx.World(binary, work)
    results: dict = {"host": host_facts(binary), "rows": {}}
    skipped = False
    selected = [r for r in args.rows.split(",") if r]
    try:
        limits = parse_limits(args.limit)
        references = parse_references(args.reference_base, selected)
    except UsageError as err:
        print(err, file=sys.stderr)
        return 2
    exceeded: list[str] = []
    try:
        fixtures = Fixtures(world)
        for row in selected:
            baseline, variants, targets = build_row(row, fixtures)
            quiet, start_load = wait_quiet(args.max_load, args.wait_seconds, args.on_busy)
            if not quiet:
                print(f"SKIPPED row {row}: load average {start_load:.2f} above {args.max_load}", flush=True)
                results["rows"][row] = {"skipped": True, "load": start_load}
                skipped = True
                continue
            by_name = {v.name: v for v in variants}
            timed = [*variants, Variant("aa", by_name[baseline].argv, by_name[baseline].env, by_name[baseline].cwd)]
            samples = timing.measure(timed, args.rounds, args.warmup, args.seed)
            summary = {name: timing.summarize(s) for name, s in samples.items()}
            end_load = timing.load_average()
            results["rows"][row] = {"baseline": baseline, "summary": summary, "load": [start_load, end_load]}
            base_p50 = summary[baseline]["cpu_p50"]
            reference = references.get(row)
            try:
                factor = scale_factor(base_p50, reference)
            except UsageError as err:
                print(f"row {row}: {err}", file=sys.stderr)
                return 2
            if reference is not None:
                print(f"Row `{row}` base CPU p50 {base_p50:.2f} ms, reference {reference:.2f} ms, limit factor {factor:.2f}.", flush=True)
            for name, limit in limits.get(row, {}).items():
                over = timing.added(summary[name], summary[baseline])["cpu_p95"]
                effective = effective_limit(limit, base_p50, reference)
                if over > effective:
                    exceeded.append(f"{row}:{name} added CPU p95 {over:.2f} ms exceeds {effective:.2f} ms (stated {limit:.2f} ms)")
            print(table(row, baseline, targets, summary, (start_load, end_load)), "\n", flush=True)
    finally:
        world.close()
    if args.out:
        args.out.write_text(json.dumps(results, indent=2), encoding="utf-8")
    for line in exceeded:
        print(f"OVER LIMIT {line}", flush=True)
    return 4 if exceeded else 3 if skipped else 0


if __name__ == "__main__":
    sys.exit(main())
