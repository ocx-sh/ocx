#!/usr/bin/env python3
"""Load dashboards into a live Grafana and run every panel and variable query (TEL-DASH-06).

    python3 -I verify_dashboards.py --url URL [--auth USER:PASSWORD] [--datasource-uid UID]
                                    [--api classic|resource] PATH...
    python3 -I verify_dashboards.py --self-test

PATH is a dashboard JSON file or a directory of them. For each dashboard the
script imports it, reads it back, sends each panel's queries through
POST /api/ds/query (the endpoint the browser uses) and each query variable
through the data source's label-values API. An error, an empty result or a
failed import counts as not-ok. Prints the not-ok items, then `ok N not-ok M`.
Exit 0 only when M is 0, N is above 0 and N equals the panel plus variable
count of the files, so an empty load cannot pass. Use a throwaway Grafana fed by
fixtures/gen_otlp.py (default credentials admin:admin). Exit 1 findings, 2 usage.
--api resource imports through the v1 resource API and retries a 409 with PUT and
the stored resourceVersion.
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import io
import json
import re
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

SUBSTITUTIONS = (("$__rate_interval", "1m"), ("$__range", "25m"), ("$__interval", "1m"))
RESOURCE = "/apis/dashboard.grafana.app/v1/namespaces/default/dashboards"


class Grafana:
    def __init__(self, url, auth, ds_uid, api):
        self.url, self.ds_uid, self.api = url.rstrip("/"), ds_uid, api
        self.auth = "Basic " + base64.b64encode(auth.encode()).decode()

    def call(self, method, path, body=None):
        data = None if body is None else json.dumps(body).encode()
        headers = {"Content-Type": "application/json", "Authorization": self.auth}
        req = urllib.request.Request(self.url + path, data, headers, method=method)  # noqa: S310
        try:
            with urllib.request.urlopen(req, timeout=60) as r:  # noqa: S310
                return r.status, json.loads(r.read() or b"{}")
        except urllib.error.HTTPError as e:
            return e.code, e.read().decode(errors="replace")[:300]
        except (urllib.error.URLError, OSError) as e:
            return 0, str(e)

    def load(self, doc):
        """Import doc, read it back; return the stored dashboard or None."""
        uid = doc["uid"]
        if self.api == "classic":
            status, _ = self.call(
                "POST", "/api/dashboards/db", {"dashboard": doc, "overwrite": True}
            )
            got, back = (
                self.call("GET", f"/api/dashboards/uid/{uid}") if status == 200 else (status, None)
            )
            return back["dashboard"] if got == 200 else None
        body = {"apiVersion": "dashboard.grafana.app/v1", "kind": "Dashboard", "metadata": {"name": uid}, "spec": doc}  # fmt: skip
        status, _ = self.call("POST", RESOURCE, body)
        if status == 409:
            _, cur = self.call("GET", f"{RESOURCE}/{uid}")
            body["metadata"]["resourceVersion"] = cur["metadata"]["resourceVersion"]
            status, _ = self.call("PUT", f"{RESOURCE}/{uid}", body)
        got, back = (
            self.call("GET", f"{RESOURCE}/{uid}") if status in (200, 201) else (status, None)
        )
        return back["spec"] if got == 200 else None


def variables(doc):
    return [v for v in doc.get("templating", {}).get("list", []) if v.get("type") == "query"]


def query_text(var):
    q = var.get("query")
    return q.get("query", "") if isinstance(q, dict) else str(q)


def spec_count(doc):
    return sum(1 for p in doc.get("panels", []) if p.get("type") not in ("text", "row")) + len(variables(doc))  # fmt: skip


def substitute(expr, names):
    for old, new in SUBSTITUTIONS:
        expr = expr.replace(old, new)
    for n in sorted(names, key=len, reverse=True):
        expr = expr.replace("${" + n + "}", ".*").replace("$" + n, ".*")
    return expr


def check_panel(g, panel, names, now):
    qs = [{"refId": t["refId"], "datasource": {"type": "prometheus", "uid": g.ds_uid},
        "expr": substitute(t["expr"], names), "instant": bool(t.get("instant")),
        "range": bool(t.get("range", True)), "intervalMs": 15000, "maxDataPoints": 500,
        "format": t.get("format", "time_series")} for t in panel.get("targets", [])]  # fmt: skip
    status, res = g.call("POST", "/api/ds/query", {"queries": qs, "from": str(now - 25 * 60000), "to": str(now)})  # fmt: skip
    if status != 200:
        return f"HTTP {status} {str(res)[:120]}"
    points, errors = 0, []
    for ref, r in res["results"].items():
        if r.get("error"):
            errors.append(f"{ref}: {r['error'][:100]}")
        for frame in r.get("frames", []):
            values = frame["data"]["values"]
            points += len(values[1]) if len(values) > 1 else 0
    return "; ".join(errors) or ("" if points else "empty result")


def check_variable(g, var):
    m = re.match(r"label_values\(\s*(\w+)\s*,\s*(\w+)\s*\)", query_text(var))
    if not m:
        return f"unsupported variable query {query_text(var)!r}"
    qs = urllib.parse.urlencode({"match[]": m.group(1)})
    status, res = g.call("GET", f"/api/datasources/proxy/uid/{g.ds_uid}/api/v1/label/{m.group(2)}/values?{qs}")  # fmt: skip
    return "" if status == 200 and res.get("data") else f"no values (HTTP {status})"


def verify(g, files):
    ok = bad = expected = 0
    for f in files:
        doc = json.loads(f.read_text(encoding="utf-8"))
        expected += spec_count(doc)
        stored = g.load(doc)
        if stored is None:
            print(f"NOT-OK {doc['uid']}: import or read-back failed")
            bad += 1
            continue
        names = [v["name"] for v in stored.get("templating", {}).get("list", [])]
        now = int(time.time() * 1000)
        items = [(p["title"], check_panel(g, p, names, now)) for p in stored["panels"] if p["type"] not in ("text", "row")]  # fmt: skip
        items += [(f"variable ${v['name']}", check_variable(g, v)) for v in variables(stored)]
        for what, reason in items:
            if reason:
                print(f"NOT-OK {doc['uid']}: {what}: {reason}")
            ok, bad = ok + (not reason), bad + bool(reason)
    print(f"ok {ok} not-ok {bad}")
    return 0 if bad == 0 and ok > 0 and ok == expected else 1


def files_of(paths):
    for a in paths:
        p = Path(a)
        yield from sorted(p.rglob("*.json")) if p.is_dir() else [p]


def stub_grafana():
    """In-process Grafana stand-in: dashboards, a resource API that answers 409, ds/query, label values."""
    store, versions = {}, {}

    class Handler(BaseHTTPRequestHandler):
        def reply(self, status, obj):
            raw = json.dumps(obj).encode()
            self.send_response(status)
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        def body(self):
            return json.loads(
                self.rfile.read(int(self.headers.get("Content-Length") or 0)) or b"{}"
            )

        def do_POST(self):
            b = self.body()
            if self.path == "/api/dashboards/db":
                store[b["dashboard"]["uid"]] = b["dashboard"]
                return self.reply(200, {"status": "success"})
            if self.path == RESOURCE:
                uid = b["metadata"]["name"]
                if uid in store:
                    return self.reply(409, {"message": "exists"})
                store[uid], versions[uid] = b["spec"], "7"
                return self.reply(201, {})
            results = {}
            for q in b["queries"]:
                bad = "$" in q["expr"]  # an unsubstituted variable would reach Prometheus as is
                if bad or "FAILS" in q["expr"]:
                    results[q["refId"]] = {"error": "boom"}
                elif "EMPTY" in q["expr"]:
                    results[q["refId"]] = {"frames": []}
                else:
                    results[q["refId"]] = {"frames": [{"data": {"values": [[1, 2], [3.0, 4.0]]}}]}
            return self.reply(200, {"results": results})

        def do_PUT(self):
            b = self.body()
            uid = b["metadata"]["name"]
            if b["metadata"].get("resourceVersion") != versions.get(uid, "7"):
                return self.reply(409, {"message": "stale resourceVersion"})
            store[uid] = b["spec"]
            return self.reply(200, {})

        def do_GET(self):
            uid = self.path.rsplit("/", 1)[-1]
            if "/api/dashboards/uid/" in self.path:
                return self.reply(200, {"dashboard": store[uid]})
            if self.path.startswith(RESOURCE):
                return self.reply(
                    200,
                    {"metadata": {"resourceVersion": versions.get(uid, "7")}, "spec": store[uid]},
                )
            return self.reply(200, {"data": ["a", "b"]})

        def log_message(self, *args):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def expect(cond, msg):
    if not cond:
        raise SystemExit(f"self-test failed: {msg}")


def self_test():

    fixtures = Path(__file__).resolve().parent / "fixtures" / "dashboards"
    good = json.loads((fixtures / "good.json").read_text(encoding="utf-8"))
    server = stub_grafana()
    try:
        url = f"http://127.0.0.1:{server.server_address[1]}"
        with tempfile.TemporaryDirectory() as tmp:
            empty = Path(tmp, "empty")
            empty.mkdir()
            fresh, broken = json.loads(json.dumps(good)), json.loads(json.dumps(good))
            fresh["uid"], broken["uid"] = "fixture-fresh", "fixture-broken"
            broken["panels"][0]["targets"][0]["expr"] = "EMPTY_SERIES"
            broken["panels"][1]["targets"][0]["expr"] = "FAILS_ON_PURPOSE"
            for name, doc in (("fresh", fresh), ("broken", broken)):
                Path(tmp, name + ".json").write_text(json.dumps(doc), encoding="utf-8")
            both, fresh_file, broken_file = str(fixtures / "good.json"), str(Path(tmp, "fresh.json")), str(Path(tmp, "broken.json"))  # fmt: skip
            cases = [  # api, path, exit, last line; "resource" twice covers 201, then the 409 and PUT path
                ("classic", both, 0, "ok 9 not-ok 0"), ("resource", fresh_file, 0, "ok 9 not-ok 0"),
                ("resource", fresh_file, 0, "ok 9 not-ok 0"), ("resource", both, 0, "ok 9 not-ok 0"),
                ("classic", broken_file, 1, "ok 7 not-ok 2"), ("classic", str(empty), 1, "ok 0 not-ok 0")]  # fmt: skip
            for api, path, want, summary in cases:
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    status = verify(
                        Grafana(url, "admin:admin", "prometheus", api), list(files_of([path]))
                    )
                out = buf.getvalue()
                expect(status == want and out.strip().splitlines()[-1] == summary, f"{api} {path}: exit {status}, output {out!r}")  # fmt: skip
                expect(path != broken_file or ("empty result" in out and "boom" in out), f"reasons missing: {out!r}")  # fmt: skip
    finally:
        server.shutdown()
    print("verify_dashboards self-test ok")
    return 0


def main():
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--url", required=True, help="base URL of a throwaway Grafana")
    ap.add_argument("--auth", default="admin:admin", help="USER:PASSWORD")
    ap.add_argument(
        "--datasource-uid", default="prometheus", help="uid of the Prometheus data source"
    )
    ap.add_argument("--api", choices=("classic", "resource"), default="classic")
    ap.add_argument("paths", nargs="+")
    args = ap.parse_args()
    if not args.url.startswith(("http://", "https://")):
        ap.error("--url must start with http:// or https://")
    return verify(
        Grafana(args.url, args.auth, args.datasource_uid, args.api), list(files_of(args.paths))
    )


if __name__ == "__main__":
    sys.exit(main())
