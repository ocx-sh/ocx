#!/usr/bin/env python3
# ruff: noqa: S310, S311, PLR0913, PLR0917
# Seeded synthetic data, not security-relevant randomness; plain urllib to a local endpoint.
"""Synthetic OTLP/HTTP JSON metrics for the nine shipped dashboards (TEL-DASH-06).

    python3 -I gen_otlp.py BACKFILL_MIN LIVE_MIN [ENDPOINT]

Sends one batch every 15 s: BACKFILL_MIN minutes of past ticks at once, then
LIVE_MIN minutes in real time. ENDPOINT defaults to http://127.0.0.1:4318/v1/metrics
(a Collector or Prometheus OTLP receiver). Cumulative temporality, explicit-bucket
histograms, fixed seed. Metric names follow the example prefix of
dashboards/*.json. Feed a throwaway Prometheus, then run verify_dashboards.py.
"""

from __future__ import annotations

import bisect
import json
import math
import random
import sys
import time
import urllib.request

TICK = 15
B_FAST = [0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30, 60, 120]
B_LONG = [1, 5, 10, 30, 60, 120, 300, 600, 1200, 1800, 3600, 7200, 14400, 28800]
B_HTTP = [0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 0.75, 1, 2.5, 5, 7.5, 10]
SERIES = {}  # (service, version, kind, name, attrs) -> [unit, bounds, accumulator]


def attrs(d):
    return [{"key": k, "value": {"stringValue": str(v)}} for k, v in d.items()]


def series(svc, kind, name, unit, a, version="1.0.0", bounds=None):
    key = (svc, version, kind, name, tuple(sorted(a.items())))
    acc = [0] * (len(bounds) + 1) if bounds else [0.0]
    return SERIES.setdefault(key, [unit, bounds, acc, {"sum": 0.0, "n": 0}])


def observe(svc, name, bounds, a, value, version="1.0.0"):
    s = series(svc, "histogram", name, "s", a, version, bounds)
    s[2][bisect.bisect_left(bounds, value)] += 1
    s[3]["sum"] += value
    s[3]["n"] += 1


def add(svc, name, unit, a, n, version="1.0.0"):
    series(svc, "counter", name, unit, a, version)[2][0] += n


def put(svc, name, unit, a, value, version="1.0.0"):
    series(svc, "gauge", name, unit, a, version)[2][0] = value


def poisson(lam):
    limit, k, p = math.exp(-lam), 0, 1.0
    while True:
        p *= random.random()
        if p <= limit:
            return k
        k += 1


def lognorm(mu, sigma):
    return random.lognormvariate(mu, sigma)


def step(now):
    for cmd, w, mu in (
        ("install", 3, 1.2),
        ("find", 6, -3.0),
        ("exec", 8, -1.5),
        ("index", 1, 2.0),
    ):
        for ver, vw in (("0.9.0", 1), ("0.10.0", 3)):
            for _ in range(poisson(0.25 * w * vw / 2)):
                a = {"example.command.name": cmd}
                if random.random() < (0.03 if ver == "0.10.0" else 0.07):
                    a["error.type"] = "failure"
                observe("example-cli", "example.command.duration", B_FAST, a, lognorm(mu, 0.6), ver)
    for pipe, w, mu in (("build", 6, 5.8), ("release", 1, 6.6), ("nightly", 1, 7.2)):
        for _ in range(poisson(0.12 * w)):
            r = random.random()
            res = "success" if r > 0.12 else ("failure" if r > 0.03 else "timeout")
            a = {"cicd.pipeline.name": pipe, "cicd.pipeline.result": res}
            observe("ci-runner", "cicd.pipeline.run.duration", B_LONG, a, lognorm(mu, 0.4))
            if res != "success":
                add("ci-runner", "cicd.pipeline.run.errors", "{error}", {"cicd.pipeline.name": pipe, "error.type": res}, 1)  # fmt: skip
        put("ci-runner", "cicd.pipeline.run.active", "{run}", {"cicd.pipeline.name": pipe, "cicd.pipeline.run.state": "executing"}, random.choice([0, 0, 1, 2]))  # fmt: skip
    for job, lag, mu in (("nightly-export", 3 * 3600, 6.0), ("hourly-refresh", 600, 3.0)):
        put(job, "example.job.last_success.timestamp", "s", {}, now - lag - random.randint(0, 60))
        observe(
            job, "example.job.duration", B_LONG, {"example.job.result": "success"}, lognorm(mu, 0.3)
        )
        for res, n in (("processed", 200), ("skipped", 5), ("failed", 3)):
            add(job, "example.job.items", "{item}", {"example.item.result": res}, poisson(n / 10))
    for tool, mu, hit_p in (("cargo", 4.0, 0.72), ("bazel", 3.2, 0.72), ("gradle", 4.6, 0.45)):
        for warmth, m2 in (("cold", 1.0), ("warm", -1.2)):
            for _ in range(poisson(0.5)):
                a = {"example.build.tool": tool, "example.build.warmth": warmth}
                observe("build-farm", "example.build.duration", B_LONG, a, lognorm(mu + m2, 0.5))
        for res, p in (("hit", hit_p), ("miss", 1 - hit_p)):
            a = {"example.build.tool": tool, "example.build.cache.result": res}
            add("build-farm", "example.build.cache.requests", "{request}", a, poisson(40 * p))
    for route, mu in (("/v2/{name}/manifests/{reference}", -3.5), ("/v2/{name}/blobs/{digest}", -2.0), ("/healthz", -6)):  # fmt: skip
        for _ in range(poisson(8)):
            r = random.random()
            code = 200 if r > 0.02 else (404 if r > 0.005 else 503)
            a = {
                "http.request.method": "GET",
                "http.route": route,
                "http.response.status_code": code,
            }
            observe("example-api", "http.server.request.duration", B_HTTP, a, lognorm(mu, 0.7) * (5 if code == 503 else 1))  # fmt: skip
    put("example-api", "http.server.active_requests", "{request}", {"http.request.method": "GET"}, random.randint(0, 12))  # fmt: skip
    for agent, mu in (("coder", 3.5), ("reviewer", 2.8)):
        for _ in range(poisson(0.4)):
            a = {"gen_ai.agent.name": agent}
            if random.random() < 0.05:
                a["error.type"] = "timeout"
            observe("coding-agent", "gen_ai.invoke_agent.duration", B_LONG, a, lognorm(mu, 0.6))
            for kind, mu2 in (
                ("input_tokens", 8.5),
                ("output_tokens", 6.5),
                ("cache_read.input_tokens", 8.0),
            ):
                add("coding-agent", f"gen_ai.client.inference.usage.{kind}", "{token}", {"gen_ai.agent.name": agent}, int(lognorm(mu2, 0.5)))  # fmt: skip
        for tool, tmu in (("Bash", 0.0), ("Read", -3), ("Edit", -2)):
            for _ in range(poisson(2.0)):
                a = {"gen_ai.agent.name": agent, "gen_ai.tool.name": tool}
                if random.random() < 0.04:
                    a["error.type"] = "tool_error"
                observe(
                    "coding-agent", "gen_ai.execute_tool.duration", B_FAST, a, lognorm(tmu, 0.8)
                )


def step_apps():
    """Desktop app, test run and library series (DSK, TST, LIB rows of metric-sets.md)."""
    for ver, vw in (("2.0.0", 1), ("2.1.0", 3)):
        for kind, mu in (("cold", 0.4), ("warm", -0.8)):
            for _ in range(poisson(0.3 * vw)):
                observe("example-desktop", "example.app.startup.duration", B_FAST, {"example.app.start.type": kind}, lognorm(mu, 0.4), ver)  # fmt: skip
        for _ in range(poisson(0.6 * vw)):
            r = random.random()
            out = "clean" if r > 0.012 else ("crashed" if r > 0.004 else "force_quit")
            add("example-desktop", "example.app.sessions", "{session}", {"example.app.session.outcome": out}, 1, ver)  # fmt: skip
        for screen, jank_p in (("editor", 0.01), ("search", 0.04), ("settings", 0.005)):
            n = poisson(40 * vw)
            add("example-desktop", "example.app.frames", "{frame}", {"example.app.screen": screen, "example.app.frame.class": "jank"}, int(n * jank_p), ver)  # fmt: skip
            add("example-desktop", "example.app.frames", "{frame}", {"example.app.screen": screen, "example.app.frame.class": "smooth"}, n - int(n * jank_p), ver)  # fmt: skip
        for feat, w in (("open", 5), ("search", 3), ("export", 1)):
            add("example-desktop", "example.app.feature.uses", "{use}", {"example.app.feature": feat}, poisson(w * vw / 2), ver)  # fmt: skip
        for opn, mu in (("save", -2.0), ("open", -1.0), ("export", 0.8)):
            for _ in range(poisson(0.6 * vw)):
                a = {"example.app.operation": opn}
                if random.random() < 0.03:
                    a["error.type"] = "io_error"
                observe("example-desktop", "example.app.operation.duration", B_FAST, a, lognorm(mu, 0.5), ver)  # fmt: skip
    for suite, mu, flake in (("unit", 3.0, 0.004), ("integration", 4.6, 0.02), ("e2e", 5.6, 0.05)):
        for res in ("passed", "failed"):
            for _ in range(poisson(0.2 if res == "passed" else 0.03)):
                observe("ci-tests", "example.test.suite.duration", B_LONG, {"test.suite.name": suite, "test.suite.run.status": res}, lognorm(mu, 0.3))  # fmt: skip
        n = poisson(60)
        failed = sum(random.random() < 0.01 + flake for _ in range(n))
        cured = sum(random.random() < 0.7 for _ in range(failed))
        for retry, status, k in (("first", "pass", n - failed), ("first", "fail", failed), ("retry", "pass", cured), ("retry", "fail", failed - cured)):  # fmt: skip
            add("ci-tests", "example.test.case.count", "{test_case}", {"test.suite.name": suite, "test.case.result.status": status, "example.test.retry": retry}, k)  # fmt: skip
    for host in ("example-host-a", "example-host-b"):
        for opn, mu in (("fetch", -1.5), ("publish", -0.5), ("resolve", -3.0)):
            for _ in range(poisson(1.0)):
                a = {"example.operation": opn}
                if random.random() < 0.04:
                    a["error.type"] = "timeout"
                observe(host, "example.client.operation.duration", B_FAST, a, lognorm(mu, 0.6))
            add(host, "example.client.operation.retries", "{retry}", {"example.operation": opn}, poisson(0.1))  # fmt: skip
        for srv in ("registry.example.org", "cdn.example.org"):
            for _ in range(poisson(1.5)):
                a = {"http.request.method": "GET", "server.address": srv}
                if random.random() < 0.03:
                    a["error.type"] = "timeout"
                observe(host, "http.client.request.duration", B_FAST, a, lognorm(-2.0, 0.6))


def point(a, t_ns, start_ns):
    return {"attributes": attrs(a), "startTimeUnixNano": str(start_ns), "timeUnixNano": str(t_ns)}


def payload(t_ns, start_ns):
    by_res = {}
    for (svc, version, kind, name, a), (unit, bounds, acc, extra) in SERIES.items():
        p = point(dict(a), t_ns, start_ns)
        if kind == "histogram":
            p |= {"count": str(extra["n"]), "sum": extra["sum"], "bucketCounts": [str(x) for x in acc], "explicitBounds": bounds}  # fmt: skip
            body = {"histogram": {"aggregationTemporality": 2, "dataPoints": [p]}}
        elif kind == "counter":
            body = {"sum": {"aggregationTemporality": 2, "isMonotonic": True, "dataPoints": [p | {"asDouble": float(acc[0])}]}}  # fmt: skip
        else:
            body = {"gauge": {"dataPoints": [p | {"asDouble": float(acc[0])}]}}
        by_res.setdefault((svc, version), {}).setdefault((name, unit), []).append(body)
    out = []
    for (svc, version), metrics in by_res.items():
        res = attrs({"service.name": svc, "service.version": version, "deployment.environment.name": "synthetic"})  # fmt: skip
        ms = []
        for (name, unit), bodies in metrics.items():
            merged = {k: {**v, "dataPoints": list(v["dataPoints"])} for k, v in bodies[0].items()}
            for b in bodies[1:]:
                for k, v in b.items():
                    merged[k]["dataPoints"] += v["dataPoints"]
            ms.append({"name": name, "unit": unit} | merged)
        out.append({"resource": {"attributes": res}, "scopeMetrics": [{"scope": {"name": "synthetic"}, "metrics": ms}]})  # fmt: skip
    return {"resourceMetrics": out}


def post(endpoint, doc):
    req = urllib.request.Request(
        endpoint, json.dumps(doc).encode(), {"Content-Type": "application/json"}
    )
    with urllib.request.urlopen(req, timeout=10) as r:
        return r.status


def main(argv):
    if argv[1:2] in (["-h"], ["--help"]):
        print(__doc__)
        return 0
    if len(argv) < 3:
        print(__doc__)
        return 2
    back, live = int(argv[1]), int(argv[2])
    endpoint = argv[3] if len(argv) > 3 else "http://127.0.0.1:4318/v1/metrics"
    random.seed(7)
    start = time.time() - back * 60
    t, ticks = start, 0
    while t <= start + (back + live) * 60:
        if t > time.time():
            time.sleep(t - time.time())
        step(t)
        step_apps()
        post(endpoint, payload(int(t * 1e9), int(start * 1e9)))
        ticks, t = ticks + 1, t + TICK
    print("ticks", ticks, "series", len(SERIES))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
