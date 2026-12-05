#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
# ruff: noqa: S311, PLR0913, PLR0917
"""Deterministic synthetic telemetry for the query recipes (TEL-QRY-04, TEL-QRY-11). stdlib only.

    python3 -I gen.py --out DIR [--end-epoch N]

Writes prices.csv (Q13), traces.jsonl, logs.jsonl and metrics.jsonl (one OTLP JSON request per line, the
shape a Collector file exporter writes, see collector.yaml) and manifest.csv into DIR.
Seeded with random.Random(42); only the absolute clock moves with --end-epoch.

Two fictional tools: "example" (attributes com.example.*, metrics example.*) and "sample"
(org.sample.*, sample.*), one CI pipeline and one build tool. Never commit the output.
"""

from __future__ import annotations

import argparse
import collections
import csv
import json
import random
import time
from pathlib import Path

# fmt: off
# The generator is hand-wrapped at 120 columns: it is a dense data builder, not code to reformat.
R = random.Random(42)
SPAN_SECS = 55 * 60  # one story inside the window a metrics backend accepts
LOSS = 0.06  # simulated delivery loss of example's CI records, so the count check has a finding
ERRS = ["not_found", "auth_failed", "network_timeout", "digest_mismatch"]
TOOLS = {  # reverse-domain prefix, versions, commands (name, weight, base seconds)
    "example": ("com.example", [("0.9.0", 0.7), ("0.8.0", 0.3)],
                [("fetch", 0.30, 1.2), ("build", 0.15, 2.5), ("status", 0.15, 0.08), ("sync", 0.10, 0.9),
                 ("find", 0.10, 0.2), ("remove", 0.05, 0.3), ("lock", 0.10, 0.6), ("clean", 0.05, 0.4)]),
    "sample": ("org.sample", [("0.15.0", 0.6), ("0.14.2", 0.4)],
               [("build", 0.4, 1.1), ("sync", 0.2, 1.6), ("find", 0.15, 0.3), ("add", 0.15, 0.5), ("status", 0.1, 0.1)]),
}
JOBS = [  # name, dependencies, steps (name, base seconds)
    ("lint", [], [("checkout", 6), ("setup", 12), ("clippy", 55)]),
    ("build", [], [("checkout", 6), ("setup", 12), ("compile", 140), ("upload artifact", 9)]),
    ("test", ["build"], [("checkout", 6), ("download", 8), ("unit tests", 70), ("integration tests", 120)]),
    ("package", ["test", "lint"], [("checkout", 6), ("download", 8), ("example fetch", 20), ("publish", 25)]),
]
CALLS = {"build": 2, "test": 3, "package": 4, "lint": 1}  # expected example invocations per job


def kv(k, v):
    kind = {bool: "boolValue", int: "intValue", float: "doubleValue"}.get(type(v), "stringValue")
    return {"key": k, "value": {kind: v if kind in ("boolValue", "doubleValue") else str(v)}}


def attrs(d):
    return [kv(k, v) for k, v in d.items() if v is not None]


def hexid(n):
    return f"{R.getrandbits(n * 8):0{n * 2}x}"


def uuid4():
    h = hexid(16)
    return f"{h[:8]}-{h[8:12]}-4{h[13:16]}-8{h[17:20]}-{h[20:]}"


def ns(t):
    return str(int(t * 10**9))


def wchoice(pairs):
    x, acc = R.random(), 0.0
    for v, w in pairs:
        acc += w
        if x < acc:
            return v
    return pairs[-1][0]


def span(ids, name, t0, t1, a, status=1, links=None):
    """ids = (trace id, span id, parent span id or None)."""
    s = {"traceId": ids[0], "spanId": ids[1], "name": name, "kind": 1, "status": {"code": status}}
    s |= {"startTimeUnixNano": ns(t0), "endTimeUnixNano": ns(t1), "attributes": attrs(a)}
    return s | ({"parentSpanId": ids[2]} if ids[2] else {}) | ({"links": links} if links else {})


def batch(res, scope, spans):
    rs = {"resource": {"attributes": attrs(res)}, "scopeSpans": [{"scope": {"name": scope}, "spans": spans}]}
    return {"resourceSpans": [rs]}


def step_span(tid, jid, ctx, name, cur, dur, result):
    run_id, attempt, job = ctx
    a = {"cicd.pipeline.task.name": name, "cicd.pipeline.task.run.id": f"{run_id}-{attempt}-{job}-{name}"}
    a |= {"cicd.pipeline.task.run.result": result, "com.example.ci.step": True}
    a |= {"error.type": "test_failure"} if result == "failure" else {}
    return span((tid, hexid(8), jid), name, cur, cur + dur, a, 1 if result == "success" else 2)


def pipeline(run_no, t_start, commit, regress, out):
    """One CI run: about 30 percent fail in the first attempt and get a linked rerun."""
    run_id, flaky, prev, t0, rows = str(9000000000 + run_no), R.random() < 0.30, None, t_start, []  # CI run id
    res = {"service.name": "ci-pipeline", "cicd.pipeline.name": "ci", "vcs.ref.head.revision": commit}
    for attempt in (1, 2):
        tid, root = hexid(16), hexid(8)
        spans, job_end, failed = [], {}, False
        for name, deps, steps in JOBS:
            js = max([job_end[d] for d in deps], default=t0 + 2) + R.uniform(0.5, 3)  # queue delay
            jid, cur = hexid(8), js
            for st, base in steps:
                dur = base * R.uniform(0.85, 1.15)
                dur *= 1.4 if regress and (name, st) == ("test", "integration tests") else 1
                dur *= 1.12 if regress and (name, st) == ("build", "compile") else 1
                dur *= 0.25 if attempt == 2 and (name, st) == ("build", "compile") else 1  # warm cache
                bad = flaky and attempt == 1 and (name, st) == ("test", "integration tests")
                dur *= 0.6 if bad else 1
                spans.append(step_span(tid, jid, (run_id, attempt, name), st, cur, dur, "failure" if bad else "success"))
                cur += dur + R.uniform(0.1, 0.6)
                if bad:
                    failed = True
                    break
            job_end[name] = cur
            ja = {"cicd.pipeline.task.name": name, "cicd.pipeline.task.run.id": f"{run_id}-{attempt}-{name}"}
            ja |= {"cicd.pipeline.task.run.result": "failure" if failed else "success", "com.example.ci.job": True}
            ja |= {"com.example.ci.runner.name": f"runner-{R.randrange(1, 5)}"}
            ja |= {"error.type": "test_failure"} if failed else {}
            spans.append(span((tid, jid, root), name, js, cur, ja, 2 if failed else 1))
            rows.append((js + 1, run_id, name, attempt))
            out["manifest"][(run_id, attempt)] += CALLS[name]
            if failed:
                break  # downstream jobs are skipped
        end = max(job_end.values())
        link = [{"traceId": prev, "attributes": attrs({"com.example.ci.link.type": "previous_attempt"})}] if prev else None
        ra = {"cicd.pipeline.run.id": run_id, "cicd.pipeline.name": "ci", "com.example.ci.run.attempt": attempt}
        ra |= {"cicd.pipeline.result": "failure" if failed else "success"}
        ra |= {"com.example.ci.event": "push" if run_no % 3 else "pull_request"}
        ra |= {"error.type": "test_failure"} if failed else {}
        spans.append(span((tid, root, None), "RUN ci", t0, end, ra, 2 if failed else 1, link))
        out["traces"].append((t0, batch(res, "ci-pipeline-sample", spans)))
        prev = tid
        if not flaky:
            break
        t0 = end + R.uniform(30, 120)
    return rows


def builds(start, out):
    """Twelve build traces; the last six hit the remote cache."""
    targets = [f"//{p}:{n}" for p in ("core", "cli", "oci", "index", "auth", "util") for n in ("lib", "test")]
    for b in range(12):
        warm, t0, tid, root = b >= 6, start + 300 + b * 200, hexid(16), hexid(8)
        t, spans = t0 + 1.5, []
        for tg in targets:
            hit = R.random() < (0.85 if warm else 0.15)
            dur = R.uniform(0.01, 0.06) if hit else R.uniform(0.8, 7.5) * (2.5 if "cli" in tg else 1)
            a = {"bazel.target": tg, "bazel.cache.hit": hit, "bazel.cache.kind": "remote" if hit else "none"}
            spans.append(span((tid, hexid(8), root), "target " + tg, t, t + dur, a))
            t += dur + 0.02
        ra = {"bazel.invocation.id": hexid(16), "bazel.command": "build", "com.example.build.warmth": "warm" if warm else "cold"}
        spans.append(span((tid, root, None), "bazel build //...", t0, t + 1, ra))
        out["traces"].append((t0, batch({"service.name": "bazel", "service.version": "8.4.0"}, "bep-sample", spans)))


def invocation(d, out, inst_ids):
    tool = d["tool"]
    pfx, versions, cmds = TOOLS[tool]
    ver = wchoice(versions)
    cmd, _, base = wchoice([((c, w, b), w) for c, w, b in cmds])
    cached = tool == "example" and cmd in ("fetch", "build")  # these commands consult the package cache
    hit = (R.random() < (0.75 if d["ci"] else 0.5)) if cached else None
    dl, ex = (0.0, 0.0) if hit is None or hit else (round(R.uniform(0.8, 6.0), 3), round(R.uniform(0.2, 1.5), 3))
    dur = base * (0.8 if d["ci"] else 1) * R.lognormvariate(0, 0.45) * (1.25 if ver == "0.9.0" and cached else 1) + dl + ex
    err = R.random() < (0.04 if ver in ("0.9.0", "0.15.0") else 0.09) * (1.8 if d["ci"] else 1)
    etype, t = (R.choice(ERRS) if err else None), d["t"]
    res = {"service.name": tool, "service.version": ver, "service.instance.id": uuid4(), "os.type": "linux"}
    ev = {f"{pfx}.command.name": cmd, f"{pfx}.command.duration": round(dur, 4), "error.type": etype}
    ev["process.exit.code"] = R.choice([1, 69, 74]) if err else 0
    if tool == "example":
        res["com.example.interactive"] = (not d["ci"]) and R.random() < 0.85
        if d["ci"]:
            res |= {"com.example.ci.provider": "github", "cicd.pipeline.run.id": d["run"]}
            res |= {"cicd.pipeline.task.name": d["job"], "com.example.ci.run.attempt": d["attempt"]}
        else:
            res |= {"com.example.installation.id": inst_ids[R.randrange(25)], "host.name": f"dev-{R.randrange(1, 8)}"}
    else:
        res[f"{pfx}.installation.id"] = inst_ids[R.randrange(25)]
        ev |= {f"{pfx}.ci": d["ci"], f"{pfx}.scope": R.choice(["project", "global"])}
    recs = [{"timeUnixNano": ns(t), "severityNumber": 9, "eventName": f"{pfx}.command", "attributes": attrs(ev)}]
    if hit is not None:
        pa = {f"{pfx}.package": f"tool-{R.choice('ab')}@{R.choice(['3.31', '4.0'])}", f"{pfx}.package.store_hit": hit}
        pa |= {} if hit else {f"{pfx}.package.download.duration": dl, f"{pfx}.package.extract.duration": ex}
        recs.append({"timeUnixNano": ns(t), "severityNumber": 9, "eventName": f"{pfx}.package", "attributes": attrs(pa)})
    if not (tool == "example" and d["ci"] and R.random() < LOSS):
        scope = [{"scope": {"name": tool, "version": ver}, "logRecords": recs}]
        out["logs"].append((t, {"resourceLogs": [{"resource": {"attributes": attrs(res)}, "scopeLogs": scope}]}))
    # metrics: delta, one point per invocation, minimal resource, no per-user or per-run dimension
    bounds = [0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30]
    slot = next((j for j, b in enumerate(bounds) if dur <= b), len(bounds))
    dp = {"startTimeUnixNano": ns(t - dur), "timeUnixNano": ns(t)}
    h = dp | {"count": "1", "sum": dur, "min": dur, "max": dur, "explicitBounds": bounds}
    h |= {"bucketCounts": [str(int(i == slot)) for i in range(len(bounds) + 1)]}
    h |= {"attributes": attrs({f"{pfx}.command.name": cmd, "error.type": etype})}
    metrics = [{"name": f"{tool}.command.duration", "unit": "s", "histogram": {"aggregationTemporality": 1, "dataPoints": [h]}}]
    if hit is not None:
        ca = attrs({"com.example.cache.name": "package", "com.example.cache.result": "hit" if hit else "miss"})
        sums = {"aggregationTemporality": 1, "isMonotonic": True, "dataPoints": [dp | {"asInt": "1", "attributes": ca}]}
        metrics.append({"name": "example.cache.lookups", "unit": "{lookup}", "sum": sums})
    mres = {"resource": {"attributes": attrs({"service.name": tool, "service.version": ver})}}
    out["metrics"].append((t, {"resourceMetrics": [mres | {"scopeMetrics": [{"scope": {"name": tool}, "metrics": metrics}]}]}))


def agent_tokens(start, out):
    """Fixed agent token counters (no draw from R, so the other signals stay byte-identical) and a dated price table for Q13."""
    res = {"resource": {"attributes": attrs({"service.name": "agent-demo"})}}
    for i, (model, tin, tout) in enumerate([("model-a", 120000, 30000), ("model-a", 80000, 20000), ("model-b", 500000, 100000)]):
        dp = {"startTimeUnixNano": ns(start + i * 60), "timeUnixNano": ns(start + i * 60 + 60)}
        ma = attrs({"gen_ai.request.model": model, "gen_ai.provider.name": "demo"})
        ms = [{"name": f"gen_ai.client.inference.usage.{k}_tokens", "unit": "{token}",
               "sum": {"aggregationTemporality": 1, "isMonotonic": True, "dataPoints": [dp | {"asInt": str(v), "attributes": ma}]}}
              for k, v in (("input", tin), ("output", tout))]
        out["metrics"].append((start, {"resourceMetrics": [res | {"scopeMetrics": [{"scope": {"name": "agent-demo"}, "metrics": ms}]}]}))
    done = [{"name": "sample.agent.task.outcome", "unit": "{task}", "sum": {"aggregationTemporality": 1, "isMonotonic": True, "dataPoints": [
        {"startTimeUnixNano": ns(start), "timeUnixNano": ns(start + 600), "asInt": str(n), "attributes": attrs({"sample.task.result": r})}
        for r, n in (("success", 7), ("failure", 3))]}}]
    out["metrics"].append((start, {"resourceMetrics": [res | {"scopeMetrics": [{"scope": {"name": "agent-demo"}, "metrics": done}]}]}))
    out["prices"] = [("model-a", 3.0, 15.0, "2026-01-01"), ("model-b", 1.0, 5.0, "2026-01-01")]


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--out", type=Path, required=True, help="directory for the .jsonl files and manifest.csv")
    ap.add_argument("--end-epoch", type=int, default=int(time.time()) - 120)
    args = ap.parse_args()
    start, ci_rows = args.end_epoch - SPAN_SECS, []
    out = {"traces": [], "logs": [], "metrics": [], "manifest": collections.Counter()}
    inst_ids = [uuid4() for _ in range(25)]
    for n in range(24):
        sha, regress = ("a1b2c3d", False) if n < 12 else ("e4f5a6b", True)
        ci_rows += pipeline(n + 1, start + 30 + n * 78 + R.uniform(0, 20), sha, regress, out)
    builds(start, out)
    invocs = [{"t": start + R.uniform(0, SPAN_SECS - 30), "tool": "example", "ci": False} for _ in range(260)]
    for t, run_id, job, attempt in sorted(ci_rows):
        invocs += [{"t": t + 3 + j * 9 + R.uniform(0, 3), "tool": "example", "ci": True, "run": run_id, "job": job, "attempt": attempt}
                   for j in range(CALLS[job])]
    invocs += [{"t": start + R.uniform(0, SPAN_SECS - 30), "tool": "sample", "ci": R.random() < 0.25} for _ in range(90)]
    for d in sorted(invocs, key=lambda d: d["t"]):
        invocation(d, out, inst_ids)
    agent_tokens(start, out)
    traces = sorted(out["traces"], key=lambda x: x[0])
    traces.append(traces[3])  # one batch delivered twice (a retry after a timeout): the duplicate check finds it
    args.out.mkdir(parents=True, exist_ok=True)
    for sig, items in {"traces": traces, "logs": out["logs"], "metrics": out["metrics"]}.items():
        lines = (json.dumps(b, separators=(",", ":")) + "\n" for _, b in items)
        (args.out / f"{sig}.jsonl").write_text("".join(lines))
    with (args.out / "prices.csv").open("w", newline="") as f:  # fictional USD per million tokens, dated
        w = csv.writer(f, lineterminator="\n")  # LF: git normalises the committed manifest
        w.writerow(["model", "input_usd_per_mtok", "output_usd_per_mtok", "effective_from"])
        w.writerows(out["prices"])
    with (args.out / "manifest.csv").open("w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")  # LF: git normalises the committed manifest
        w.writerow(["run_id", "attempt", "expected_calls"])
        w.writerows((rid, att, c) for (rid, att), c in sorted(out["manifest"].items()))
    print({k: len(v) for k, v in out.items() if k not in ("manifest", "prices")})
# fmt: on


if __name__ == "__main__":
    main()
