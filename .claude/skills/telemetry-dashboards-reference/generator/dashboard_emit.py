#!/usr/bin/env python3
"""Render dashboard_specs.py to dashboards as code (TEL-DASH-01).

    python3 -I dashboard_emit.py [--namespace NS] [--out DIR]
    python3 -I dashboard_emit.py --perses [--prom-url URL] [--out DIR]
    python3 -I dashboard_emit.py --check

Default output is Grafana Classic JSON in ../dashboards. --perses renders the
Perses form into ../dashboards-perses instead. The data source is the variable
${ds}. --check renders in memory, compares with the committed files and exits 1
on any difference, a missing file or an extra file. Exit 0 clean, 1 findings,
2 usage error.
"""

from __future__ import annotations

import argparse
import importlib
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))  # python3 -I drops the script directory from sys.path
specs = importlib.import_module("dashboard_specs")

DS = {"type": "prometheus", "uid": "${ds}"}
PERSES_UNIT = {"s": "seconds", "percentunit": "percent-decimal"}
PERSES_KIND = {"timeseries": "TimeSeriesChart", "stat": "StatChart", "bargauge": "BarChart"}


def place(panels):
    x = y = row_h = 0
    out = []
    for p in panels:
        if x + p["w"] > 24:
            x, y, row_h = 0, y + row_h, 0
        out.append((x, y))
        x += p["w"]
        row_h = max(row_h, p["h"])
    return out


def field_config(p):
    d = {"unit": p["unit"], "color": {"mode": "palette-classic"}}
    d |= {k: p[k] for k in ("min", "max") if p[k] is not None}
    if p["thresholds"]:
        d["thresholds"] = {"mode": "absolute", "steps": p["thresholds"]}
        if p["viz"] in ("stat", "bargauge"):
            d["color"] = {"mode": "thresholds"}
    if p["viz"] == "timeseries":
        c = {"lineWidth": 1, "fillOpacity": 10, "showPoints": "never", "spanNulls": False}
        if p["stack"]:
            c["stacking"] = {"mode": p["stack"], "group": "A"}
        d["custom"] = c
    return d


def options(p):
    calcs = {"calcs": ["lastNotNull"], "values": False}
    if p["viz"] == "heatmap":
        heat = {"calculate": False, "yAxis": {"unit": p["unit"]}, "cellGap": 1}
        return heat | {"color": {"scheme": "Spectral", "mode": "scheme"}}
    if p["viz"] == "stat":
        return {"reduceOptions": calcs, "colorMode": "value", "graphMode": "none"}
    if p["viz"] == "bargauge":
        return {"reduceOptions": calcs, "orientation": "horizontal", "displayMode": "gradient"}
    return {"legend": {"displayMode": "list", "placement": "bottom"}, "tooltip": {"mode": "multi", "sort": "desc"}}  # fmt: skip


def target(p, i, q):
    t = {"refId": chr(65 + i), "datasource": DS, "expr": q["expr"], "legendFormat": q["legend"]}
    t |= {"instant": q["instant"], "range": not q["instant"]}
    return t | ({"format": "heatmap"} if p["viz"] == "heatmap" else {})


def classic(d):
    panels = []
    for i, (p, (x, y)) in enumerate(zip(d["panels"], place(d["panels"]), strict=True), 1):
        panels.append({"id": i, "type": p["viz"], "title": p["title"], "description": p["question"],
            "datasource": DS, "gridPos": {"x": x, "y": y, "w": p["w"], "h": p["h"]},
            "targets": [target(p, j, q) for j, q in enumerate(p["queries"])],
            "fieldConfig": {"defaults": field_config(p), "overrides": []}, "options": options(p)})  # fmt: skip
    tv = [{"type": "datasource", "name": "ds", "label": "Data source", "query": "prometheus", "current": {}, "hide": 0}]  # fmt: skip
    for v in d["vars"]:
        query = {"query": f"label_values({v['metric']}, {v['lab']})", "refId": "v"}
        tv.append({"type": "query", "name": v["name"], "label": v["label"], "datasource": DS,
            "refresh": 2, "includeAll": True, "allValue": ".*", "multi": True, "query": query,
            "current": {"text": "All", "value": "$__all"}, "sort": 1})  # fmt: skip
    return {"uid": d["uid"], "title": d["title"], "description": d["description"], "tags": d["tags"],
        "schemaVersion": 41, "version": 1, "editable": False, "time": {"from": "now-24h", "to": "now"},
        "refresh": "1m", "timezone": "utc", "templating": {"list": tv}, "annotations": {"list": []},
        "panels": panels}  # fmt: skip


def perses_panel(p):
    unit = {"unit": PERSES_UNIT.get(p["unit"], "decimal")}
    spec = (
        {"legend": {"position": "bottom"}, "yAxis": {"format": unit}}
        if p["viz"] == "timeseries"
        else {}
    )
    if p["viz"] in ("stat", "bargauge"):
        spec = {"calculation": "last", "format": unit}
    if p["thresholds"] and p["viz"] in ("stat", "timeseries"):
        steps = [{"color": s["color"], "value": s["value"]} for s in p["thresholds"][1:]]
        spec["thresholds"] = {"steps": steps}
    prom = {"kind": "PrometheusDatasource", "name": "prom"}
    queries = [{"kind": "TimeSeriesQuery", "spec": {"plugin": {"kind": "PrometheusTimeSeriesQuery",
        "spec": {"datasource": prom, "query": q["expr"], "seriesNameFormat": q["legend"]}}}} for q in p["queries"]]  # fmt: skip
    plugin = {"kind": PERSES_KIND.get(p["viz"], "HeatMapChart"), "spec": spec}
    return {"kind": "Panel", "spec": {"display": {"name": p["title"], "description": p["question"]}, "plugin": plugin, "queries": queries}}  # fmt: skip


def perses(d, prom_url):
    panels, items = {}, []
    for i, (p, (x, y)) in enumerate(zip(d["panels"], place(d["panels"]), strict=True), 1):
        panels[f"p{i}"] = perses_panel(p)
        items.append({"x": x, "y": y, "width": p["w"], "height": p["h"], "content": {"$ref": f"#/spec/panels/p{i}"}})  # fmt: skip
    prom = {"kind": "PrometheusDatasource", "name": "prom"}
    variables = [{"kind": "ListVariable", "spec": {"name": v["name"], "display": {"name": v["label"]},
        "allowMultiple": True, "allowAllValue": True, "customAllValue": ".*", "defaultValue": "$__all",
        "plugin": {"kind": "PrometheusLabelValuesVariable", "spec": {"datasource": prom, "labelName": v["lab"], "matchers": [v["metric"]]}}}} for v in d["vars"]]  # fmt: skip
    proxy = {"kind": "HTTPProxy", "spec": {"url": prom_url}}
    source = {"default": True, "plugin": {"kind": "PrometheusDatasource", "spec": {"proxy": proxy}}}
    return {"kind": "Dashboard", "metadata": {"name": d["uid"], "project": "telemetry"},
        "spec": {"display": {"name": d["title"], "description": d["description"]},
        "datasources": {"prom": source}, "variables": variables, "panels": panels,
        "layouts": [{"kind": "Grid", "spec": {"items": items}}], "duration": "24h", "refreshInterval": "1m"}}  # fmt: skip


def render(args):
    """{file name: text} for the requested form."""
    out = {}
    for d in specs.build_all(args.namespace):
        doc = perses(d, args.prom_url) if args.perses else classic(d)
        out[d["uid"].removeprefix("tel-") + ".json"] = json.dumps(doc, indent=1) + "\n"
    return out


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument(
        "--namespace",
        default="example",
        help="Prometheus form of the owned prefix, [a-zA-Z_][a-zA-Z0-9_]* (my_tool, not my-tool)",
    )
    ap.add_argument("--perses", action="store_true", help="render the Perses form")
    ap.add_argument("--prom-url", default="http://localhost:9090", help="Perses datasource URL")
    ap.add_argument("--out", type=Path, help="output directory")
    ap.add_argument("--check", action="store_true", help="exit 1 when the committed render differs")
    args = ap.parse_args(argv)
    if not re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_]*", args.namespace):
        ap.error(
            f"--namespace {args.namespace!r} is not a Prometheus metric prefix: use [a-zA-Z_][a-zA-Z0-9_]*, e.g. my_tool"
        )
    out = args.out or HERE.parent / ("dashboards-perses" if args.perses else "dashboards")
    files = render(args)
    if not args.check:
        out.mkdir(parents=True, exist_ok=True)
        for name, text in files.items():
            (out / name).write_text(text, encoding="utf-8")
        print(f"wrote {len(files)} files to {out}")
        return 0
    found = {p.name for p in out.glob("*.json")} if out.is_dir() else set()
    bad = [f"{n}: differs from the spec, run without --check" for n, t in files.items()
        if n in found and (out / n).read_text(encoding="utf-8") != t]  # fmt: skip
    bad += [f"{n}: not committed" for n in files if n not in found]
    bad += [f"{n}: not in the spec" for n in sorted(found - set(files))]
    for line in bad:
        print(f"{out}/{line}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
