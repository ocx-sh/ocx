#!/usr/bin/env python3
"""Offline lint for Grafana dashboard JSON (TEL-DASH-02, 03, 04, 15, 17, 18).

    python3 -I dashboard_lint.py PATH...     PATH is a file or a directory (walked for *.json)
    python3 -I dashboard_lint.py --self-test

Reads Classic JSON, the v1 resource wrapper and the v2 form; a Perses file and an OpenObserve file are skipped
with a note. Prints one line per finding and nothing on a clean run. Exit 0 clean, 1 findings (unreadable files count), 2 usage error (missing path, no files).

TEL-DASH-02  no datasource variable, or a panel or query names a datasource
TEL-DASH-03  panel without a unit or a question, or a ratio under any unit but percentunit (percent needs * 100; a suffix: unit is a deliberate per-unit division)
TEL-DASH-04  average of a quantile, or histogram_quantile not over sum by (le)
TEL-DASH-15  a title or legend names a statistic (avg, mean, pNN, median) its query does not compute
TEL-DASH-18  a title or legend names a success signal (ingest, sent, success) and the query metric is a failure counter, or the reverse
TEL-DASH-17  vector(0) or a numeric noValue on a ratio, a percent or percentunit panel, or a quantile (no data shows as 0)
rate-interval  a fixed rate window ($__range exempts stat panels only)
"""

from __future__ import annotations

import contextlib
import io
import json
import re
import sys
import tempfile
from pathlib import Path

DS_NAMES = ("ds", "datasource")  # always accepted; datasource-typed variables add their own names
NO_UNIT_TYPES = (
    "nodeGraph",
    "logs",
    "alertlist",
    "news",
    "dashlist",
    "traces",
)  # panels with no unit
RATIO = re.compile(
    r"\)\s*/\s*[a-z(]|[\w:](\s*\{[^}]*\})?\s*/\s*[a-z_(]|(?<![A-Za-z])ratio"
)  # a bare name / name counts
HUNDRED = re.compile(r"\*\s*100\b|\b100\s*\*")
RECORDED_BUCKET = re.compile(
    r"[A-Za-z_]\w*:[\w:]*_bucket[\w:]*(\{[^}]*\})?"
)  # a recording rule that is expected to keep le
NUMERIC_FILL = re.compile(r"[-+]?\d+(\.\d+)?\s*%?")
AGGREGATE = re.compile(r"\b(avg|sum|min|max|quantile)(_over_time)?\b(\s*(by|without)\s*\([^)]*\))?\s*\(\s*([0-9.]+\s*,\s*)?histogram_quantile\(")  # fmt: skip
AVG_SERIES = re.compile(r"\bavg(_over_time)?\s*\(\s*[a-z_:]*\{[^}]*quantile\s*=|\bavg(_over_time)?\(.*\bp\d\d\b")  # fmt: skip
FIXED_WINDOW = re.compile(r"(?<!_)\b(rate|irate|increase)\(\w[^\[]*\[\d+[smhd]\]")
QUANTILE_CALL = re.compile(r"histogram_quantile\(\s*([\d.]+)\s*,")
MEAN_WORD = re.compile(r"\b(avg|average|mean)\b", re.IGNORECASE)
MEAN_FORM = re.compile(r"\bavg(_over_time)?\s*\(|_sum\b.*/.*_count\b|__name__\s*=~\s*\"[^\"]*sum\".*/.*__name__\s*=~\s*\"[^\"]*count\"", re.DOTALL)  # fmt: skip
QUANTILE_WORD = re.compile(r"\b(?:p|quantile[_ ]?)(\d{2,3})\b|\b(median)\b", re.IGNORECASE)
ZERO_FILL = re.compile(r"\bvector\(\s*0\s*\)")
GOOD_NAME = re.compile(r"\b(ingest\w*|accept\w*|sent|succe\w+|export\w*|receiv\w*|deliver\w*|completed)\b", re.IGNORECASE)  # fmt: skip
BAD_NAME = re.compile(r"\b(refus\w*|fail\w*|errors?|dropped|drops?|reject\w*|denied)\b", re.IGNORECASE)  # fmt: skip
GOOD_METRIC = {"accepted", "sent", "success", "successful", "succeeded", "ok", "completed", "received", "delivered"}  # fmt: skip
BAD_METRIC = {"refused", "failed", "failure", "failures", "error", "errors", "dropped", "rejected", "denied"}  # fmt: skip
UNIT_FREE = (None, "", "none", "short")
OO_SKIP = "not a Grafana dashboard (OpenObserve format)"


class NotDashboard(Exception):
    pass


class Skipped(Exception):
    pass


def classic_unit(p):
    """Effective unit of a Classic panel; "n/a" when the type has none."""
    if p["type"] in NO_UNIT_TYPES:
        return "n/a"
    fc = p.get("fieldConfig", {})
    unit = fc.get("defaults", {}).get("unit")
    if p["type"] == "heatmap":
        o = p.get("options", {})
        unit = (o.get("yAxis") or {}).get("unit") or (o.get("cellValues") or {}).get("unit") or unit
    over = [x.get("value") for o in fc.get("overrides", []) for x in o.get("properties", []) if x.get("id") == "unit"]  # fmt: skip
    if p["type"] == "table" and over:
        # shortcut: a column override anywhere counts for the whole table, upgrade to a column match
        return "percentunit" if "percentunit" in over else unit or over[0]
    return unit


def panels(doc):
    """Yield (title, locator, viz, unit, description, [(expr, datasource, legend)], meta)."""
    body = doc.get("spec", doc)
    if "elements" in body:
        for key, el in body["elements"].items():
            sp = el["spec"]
            viz = sp["vizConfig"]
            qs = [(q["spec"]["query"]["spec"].get("expr", ""), (q["spec"]["query"].get("datasource") or {}).get("name"), q["spec"]["query"]["spec"].get("legendFormat"))
                  for q in sp["data"]["spec"]["queries"]]  # fmt: skip
            fc = viz["spec"]["fieldConfig"]
            meta = {"noValue": fc["defaults"].get("noValue"), "overrides_only": False}
            yield sp["title"], f"element {key}", viz["group"], fc["defaults"].get("unit"), sp.get("description"), qs, meta  # fmt: skip
        return
    flat = [
        q
        for p in (
            *body.get("panels", []),
            *(x for r in body.get("rows", []) for x in r.get("panels", [])),
        )
        for q in (p, *p.get("panels", []))
    ]  # fmt: skip  (legacy rows hold panels)  # rows nest panels
    for p in flat:
        if p.get("type") in ("text", "row"):
            continue
        qs = [(t.get("expr", ""), ds_ref(t.get("datasource") or p.get("datasource")), t.get("legendFormat")) for t in p.get("targets", [])]  # fmt: skip
        g = p.get("gridPos", {})
        loc = f"id {p.get('id', '?')} at {g.get('x', '?')},{g.get('y', '?')}"
        fc = p.get("fieldConfig", {})
        unit = classic_unit(p)
        only = unit in (None, "") and any(x.get("id") == "unit" for o in fc.get("overrides", []) for x in o.get("properties", []))  # fmt: skip
        meta = {"noValue": fc.get("defaults", {}).get("noValue"), "overrides_only": only}
        yield p.get("title") or "", loc, p["type"], unit, p.get("description"), qs, meta  # fmt: skip


def ds_ref(ds):
    return ds.get("uid") if isinstance(ds, dict) else ds


def ds_variables(doc):
    """Names of the dashboard's datasource-typed variables."""
    body = doc.get("spec", doc)
    if "elements" in body:
        return [(v.get("spec") or v).get("name") for v in body.get("variables") or [] if v.get("kind") == "DatasourceVariable"]  # fmt: skip
    return [v.get("name") for v in body.get("templating", {}).get("list", []) if v.get("type") == "datasource"]  # fmt: skip


def close_paren(text, start):
    """Index of the parenthesis that closes the one opened just before start."""
    depth = 1
    for i in range(start, len(text)):
        depth += {"(": 1, ")": -1}.get(text[i], 0)
        if depth == 0:
            return i
    return len(text)


def quantile_args(expr):
    for m in re.finditer(r"histogram_quantile\(\s*[\d.]+\s*,", expr):
        yield expr[m.end() : close_paren(expr, m.end())].strip()


def unwrap(arg):
    """Strip whitespace and balanced outer parentheses."""
    arg = arg.strip()
    while arg.startswith("(") and close_paren(arg, 1) == len(arg) - 1:
        arg = arg[1:-1].strip()
    return arg


def keeps_le(arg):
    """True when arg is a sum that groups by le, or without a list that leaves le in."""
    arg = unwrap(arg)
    if RECORDED_BUCKET.fullmatch(arg):
        return True  # shortcut: a recording rule is trusted to group by le, upgrade to read the rule file
    pre = re.match(r"sum\s*(by|without)\s*\(([^)]*)\)\s*\(", arg)
    post = re.match(r"sum\s*\(.*\)\s*(by|without)\s*\(([^)]*)\)\s*$", arg, re.DOTALL)
    m = pre or post
    if not m:
        return False
    listed = re.search(r"\ble\b", m.group(2)) is not None
    return listed == (m.group(1) == "by")


def labels(text):
    return {x.strip() for x in text.split(",") if x.strip()}


def aggregates_quantile(expr):
    """True for avg/sum/quantile of a quantile; max/min by (K) over a sum by (K, le) is a no-op, so exempt."""
    for m in AGGREGATE.finditer(expr):
        if m.group(1) in ("max", "min") and m.group(4) == "by":
            arg = unwrap(next(quantile_args(expr[m.end() - len("histogram_quantile(") :]), ""))
            inner = re.match(r"sum\s*by\s*\(([^)]*)\)", arg)
            if inner and labels(inner.group(1)) - {"le"} == labels(
                re.search(r"\(([^)]*)\)", m.group(3)).group(1)
            ):
                continue
        return True
    return False


def claimed_quantiles(text):
    """Quantiles a title or legend names: p95 -> 0.95, p999 -> 0.999, median -> 0.5."""
    return {
        0.5 if m.group(2) else float("0." + m.group(1)) for m in QUANTILE_WORD.finditer(text or "")
    }


def stat_findings(title, queries):
    """TEL-DASH-15: the statistic a title or legend names must be the one its expr computes."""
    out = []
    qs = [(set(map(float, QUANTILE_CALL.findall(e))), e, lg or "") for e, _, lg in queries]
    every = set().union(*(q for q, _, _ in qs)) if qs else set()
    for scope, text, subset in [
        ("title", title, qs),
        *[("legend", lg, [(q, e, lg)]) for q, e, lg in qs if lg],
    ]:
        named = claimed_quantiles(text)
        used = set().union(*(q for q, _, _ in subset))
        if named and used - named:
            out.append(f"TEL-DASH-15 {title!r}: {scope} names quantile {sorted(named)} but a query computes {sorted(used - named)}")  # fmt: skip
        if (
            MEAN_WORD.search(text or "")
            and subset
            and not any(MEAN_FORM.search(e) for _, e, _ in subset)
        ):
            out.append(f"TEL-DASH-15 {title!r}: {scope} names a mean but no query is avg() or _sum / _count")  # fmt: skip
    if len(every) > 1:
        out += [f"TEL-DASH-15 {title!r}: a query at quantile {sorted(q)} has a legend that does not name it" for q, _, lg in qs if q and not q <= claimed_quantiles(lg)]  # fmt: skip
    return out


def metric_tokens(expr):
    """Word tokens of the metric names in expr, without label matchers, grouping lists and strings."""
    bare = re.sub(r"\{[^}]*\}|\b(?:by|without)\s*\([^)]*\)|\"[^\"]*\"", " ", expr)
    return set(re.findall(r"[a-z]+", bare.lower()))


def signal_findings(title, queries):
    """TEL-DASH-18: a title or legend that names a success signal must not chart a failure counter, nor the reverse."""
    text = " ".join([title or "", *(lg or "" for _, _, lg in queries)])
    good, bad = GOOD_NAME.search(text), BAD_NAME.search(text)
    if bool(good) == bool(bad):
        return []
    out = []
    for expr, _, _ in queries:
        toks = metric_tokens(expr)
        if "/" in expr or not expr:  # a division is a ratio over a total, read by hand
            continue
        if good and toks & BAD_METRIC and not toks & GOOD_METRIC:
            out.append(f"TEL-DASH-18 {title!r}: names {good.group(0)!r} but the query reads a failure counter ({min(toks & BAD_METRIC)})")  # fmt: skip
        if bad and toks & GOOD_METRIC and not toks & BAD_METRIC:
            out.append(f"TEL-DASH-18 {title!r}: names {bad.group(0)!r} but the query reads a success counter ({min(toks & GOOD_METRIC)})")  # fmt: skip
    return out


def is_openobserve(doc):
    """OpenObserve: top-level tabs, or panels that carry queries and no Grafana targets, without a Grafana marker."""
    if any(k in doc for k in ("schemaVersion", "templating", "elements", "spec")):
        return False
    ps = doc.get("panels")
    return "tabs" in doc or (isinstance(ps, list) and any(isinstance(p, dict) and "queries" in p and "targets" not in p for p in ps))  # fmt: skip


def lint(path):
    doc = json.loads(Path(path).read_text(encoding="utf-8"))
    if not isinstance(doc, dict) or not isinstance(doc.get("spec", doc), dict):
        raise NotDashboard
    if isinstance(doc.get("spec", {}).get("panels"), dict) and "elements" not in doc["spec"]:
        raise Skipped("Perses format")
    if isinstance(doc.get("dashboard"), dict):
        doc = doc["dashboard"]
    if is_openobserve(doc):
        raise Skipped(OO_SKIP)
    if not any(k in doc.get("spec", doc) for k in ("panels", "rows", "elements", "tabs")):
        raise NotDashboard
    inputs = [i.get("name") for i in doc.get("__inputs", []) if i.get("type") == "datasource"]
    names = ds_variables(doc) + inputs
    ds_ok = re.compile(
        r"\$\{?(" + "|".join(map(re.escape, (*DS_NAMES, *filter(None, names)))) + r")\}?"
    )
    out = (
        []
        if names
        else ["TEL-DASH-02 no datasource variable (add a ds variable of type datasource)"]
    ) + (["TEL-DASH-02 exported for sharing: __inputs datasource placeholders are filled in on import, replace them with a datasource variable"] if inputs else [])  # fmt: skip
    for title, loc, viz, unit, desc, queries, meta in panels(doc):
        add = lambda msg, out=out, loc=loc: out.append(f"{msg} ({loc})")  # noqa: E731
        if unit in (None, "", "none"):
            add(f"TEL-DASH-03 {title!r}: " + ("default unit missing, overrides only (set a default unit)" if meta["overrides_only"] else "unit missing"))  # fmt: skip
        if not desc:
            add(f"TEL-DASH-03 {title!r}: description (the one question) missing")
        out += stat_findings(title, queries)
        out += [f"{x} ({loc})" for x in signal_findings(title, queries)]
        for expr, ds, _ in queries:
            if ds and not ds_ok.fullmatch(ds):
                add(f"TEL-DASH-02 {title!r}: hardcoded datasource {ds!r}")
            if aggregates_quantile(expr) or AVG_SERIES.search(expr):
                add(f"TEL-DASH-04 {title!r}: average or other aggregate of a quantile")
            for a in quantile_args(expr):
                if not keeps_le(a):
                    add(
                        f"TEL-DASH-04 {title!r}: histogram_quantile argument is not sum by (le) (...)"
                    )
            bare = re.sub(r'"[^"]*"', '""', expr)
            if RATIO.search(bare) and not MEAN_FORM.search(expr) and not (unit == "percentunit" or str(unit).startswith("suffix:") or (unit == "percent" and HUNDRED.search(bare))):  # fmt: skip
                add(
                    f"TEL-DASH-03 {title!r}: ratio expression needs unit percentunit (unit is {unit!r})"
                )
            if (
                unit == "s"
                and re.search(r"_milliseconds_", expr)
                and not re.search(r"/\s*1000\b", expr)
            ):
                add(f"TEL-DASH-03 {title!r}: milliseconds metric needs / 1000 for unit s")
            if ZERO_FILL.search(expr) and (unit in ("percent", "percentunit") or RATIO.search(expr) or "histogram_quantile" in expr):  # fmt: skip
                add(f"TEL-DASH-17 {title!r}: vector(0) turns no data into 0 on a ratio, percentage or quantile")  # fmt: skip
            if FIXED_WINDOW.search(expr) and not (viz == "stat" and "$__range" in expr):
                add(f"rate-interval {title!r}: fixed rate window, use $__rate_interval")
        nv = meta["noValue"]
        if nv is not None and NUMERIC_FILL.fullmatch(str(nv).strip()) and any(unit in ("percent", "percentunit") or RATIO.search(e) or "histogram_quantile" in e for e, _, _ in queries):  # fmt: skip
            add(f"TEL-DASH-17 {title!r}: noValue {nv!r} turns no data into a value on a ratio, percentage or quantile")  # fmt: skip
    return list(dict.fromkeys(out))  # one line per panel and problem, not per target


def files_of(args):
    for a in args:
        p = Path(a)
        if p.is_dir():
            yield from sorted(p.rglob("*.json"))
        else:
            yield p


def run(args):
    missing = [a for a in args if not Path(a).exists()]
    files = list(files_of(args)) if not missing else []
    if missing or not files:
        print(f"dashboard_lint: no such path {missing}" if missing else f"dashboard_lint: no *.json under {args}")  # fmt: skip
        return 2
    bad = 0
    for f in files:
        try:
            found = lint(f)
        except Skipped as e:
            print(f"{f}: skipped: {e}")
            continue
        except (NotDashboard, AttributeError):
            found = ["not a dashboard JSON"]
        except (ValueError, KeyError, TypeError, OSError) as e:
            found = [f"unreadable ({e!r})"]
        for line in found:
            print(f"{f}: {line}")
        bad += len(found)
    return 1 if bad else 0


def expect(cond, msg):
    if not cond:
        raise SystemExit(f"self-test failed: {msg}")


def self_test():
    for arg, ok in [
        ("sum by (le, job) (rate(x_bucket[$__rate_interval]))", True),
        ("sum(rate(x_bucket[1m])) by (le)", True),
        ("sum without (instance) (rate(x_bucket[1m]))", True),
        ("sum(rate(x_bucket[1m]))", False),
        ("sum by (job) (rate(x_bucket[1m]))", False),
        ("sum without (le) (rate(x_bucket[1m]))", False),
        ("rate(x_bucket[1m])", False),
        ("(sum by (route, le) (rate(x_bucket[1m])))", True),
    ]:
        expect(keeps_le(arg) == ok, f"keeps_le({arg!r}) should be {ok}")
    for e, agg in [
        ("max by (r) (histogram_quantile(0.95, (sum by (r, le) (rate(x_bucket[1m])))))", False),
        ("max by (r) (histogram_quantile(0.95, sum by (job, le) (rate(x_bucket[1m]))))", True),
        ("max(histogram_quantile(0.95, sum by (r, le) (rate(x_bucket[1m]))))", True),
        ("avg by (r) (histogram_quantile(0.95, sum by (r, le) (rate(x_bucket[1m]))))", True),
    ]:
        expect(aggregates_quantile(e) == agg, f"aggregates_quantile({e!r}) should be {agg}")
    fixtures = Path(__file__).resolve().parent / "fixtures" / "dashboards"
    expect(lint(fixtures / "good.json") == [], "good.json must lint clean")
    found = lint(fixtures / "neg-classic.json")
    for needle in ("no datasource variable", "'No unit': unit missing", "'No question': description", "hardcoded datasource 'abc123'", "'Ratio as short': ratio expression", "'Average of quantiles': average", "'No le': histogram_quantile argument", "'Bare rate': histogram_quantile argument", "'Fixed window': fixed rate window", "'Hidden in row': unit missing", "'Hidden in row': description", "'Hidden in row': hardcoded datasource 'abc'", "'Hidden in row': average"):  # fmt: skip
        expect(any(needle in line for line in found), f"neg-classic.json must report {needle!r}")
    expect(
        not any("'Stat exempt'" in line for line in found), "a stat panel with $__range is exempt"
    )
    found = lint(fixtures / "neg-shapes.json")
    expect(not any("'Table override'" in x or "'Graph no unit'" in x or "'Heatmap unit'" in x for x in found), "table override, nodeGraph and heatmap unit are not flagged")  # fmt: skip
    expect(
        not any("no datasource variable" in x for x in found),
        "a renamed datasource variable counts",
    )
    for needle in ("'Percent ratio': ratio expression", "'Millis as s': milliseconds", "'Dup targets': hardcoded datasource 'abc'"):  # fmt: skip
        expect(any(needle in x for x in found), f"neg-shapes.json must report {needle!r}")
    expect(sum("'Dup targets': hardcoded" in x for x in found) == 1, "findings dedupe per panel")
    expect(all("(id " in x for x in found if "'" in x), "findings carry a locator")
    with tempfile.TemporaryDirectory() as tmp:
        perses, arr = Path(tmp, "p.json"), Path(tmp, "a.json")
        perses.write_text('{"kind": "Dashboard", "spec": {"panels": {"a": {"kind": "Panel"}}}}')
        arr.write_text("[1]")
        with contextlib.redirect_stdout(io.StringIO()) as buf:
            expect(
                run([str(perses)]) == 0 and "skipped: Perses format" in buf.getvalue(),
                "Perses is skipped",
            )
        with contextlib.redirect_stdout(io.StringIO()) as buf:
            expect(
                run([str(arr)]) == 1 and "not a dashboard JSON" in buf.getvalue(),
                "an array is not a dashboard",
            )
    with tempfile.TemporaryDirectory() as tmp:
        api, exp = Path(tmp, "api.json"), Path(tmp, "exp.json")
        api.write_text('{"openapi": "3.0", "paths": {}}')
        exp.write_text('{"__inputs": [{"name": "DS_X", "type": "datasource"}], "panels": [{"id": 1, "type": "stat", "title": "t", "description": "q", "datasource": {"uid": "${DS_X}"}, "fieldConfig": {"defaults": {"unit": "s"}}, "targets": [{"expr": "up"}]}]}')  # fmt: skip
        with contextlib.redirect_stdout(io.StringIO()) as buf:
            expect(run([str(api)]) == 1 and "not a dashboard JSON" in buf.getvalue() and "TEL-DASH-02" not in buf.getvalue(), "a non-dashboard object is not a dashboard")  # fmt: skip
        found = lint(exp)
        expect(len(found) == 1 and "exported for sharing" in found[0], "__inputs placeholders get one distinct line")  # fmt: skip
    stats = lint(fixtures / "neg-stats.json")
    for needle in ("'Average Duration by Span Name': title names a mean", "'Latency quantile95': title names quantile [0.95]", "'Latency quantile95': a query at quantile [0.5] has a legend", "'Latency': legend names quantile [0.99]"):  # fmt: skip
        expect(any(needle in line for line in stats), f"neg-stats.json must report {needle!r}")
    expect(not any("'Honest" in line for line in stats), "named, matching statistics must pass")
    nodata = lint(fixtures / "neg-nodata.json")
    for needle in ("'Success rate masked': vector(0)", "'Quantile masked': vector(0)", "'Percent unit masked': vector(0)"):  # fmt: skip
        expect(any(needle in line for line in nodata), f"neg-nodata.json must report {needle!r}")
    expect(not any("'Count unmasked ok'" in x or "'Ratio no mask ok'" in x for x in nodata), "a count with vector(0) and an unmasked ratio must pass")  # fmt: skip
    sig = lint(fixtures / "neg-signal.json")
    for needle in ("'Span Ingest Rate': names 'Ingest' but the query reads a failure counter (refused)", "'Span Export Rate': names 'Export' but", "'Failed spans': names 'Failed' but the query reads a success counter (accepted)"):  # fmt: skip
        expect(any(needle in line for line in sig), f"neg-signal.json must report {needle!r}")
    expect(
        len(sig) == 3, "neg-signal.json: only the three seeded mismatches, not the honest panels"
    )
    nodata_nv = [x for x in nodata if "noValue" in x]
    expect(
        len(nodata_nv) == 1 and "'NoValue masked'" in nodata_nv[0],
        "neg-nodata.json must report one noValue finding",
    )
    ratios = lint(fixtures / "neg-ratio.json")
    for t in ("Ratio bytes", "Ratio bare", "Ratio reqps", "Unit by override"):
        expect(any(f"'{t}'" in x for x in ratios), f"neg-ratio.json must report {t!r}")
    expect(len(ratios) == 4, f"neg-ratio.json: only the seeded findings, got {ratios}")
    expect(
        any("default unit missing, overrides only" in x for x in ratios),
        "override-only unit gets its own message",
    )
    with tempfile.TemporaryDirectory() as tmp:
        oo = Path(tmp, "oo.json")
        oo.write_text('{"version": 5, "title": "t", "tabs": [{"panels": [{"id": "a", "config": {"unit": "seconds"}, "queries": [{"query": "select 1"}]}]}]}')  # fmt: skip
        oo2 = Path(tmp, "oo2.json")
        oo2.write_text('{"title": "t", "panels": [{"id": "a", "config": {"unit": "seconds"}, "queries": [{"query": "select 1"}]}]}')  # fmt: skip
        with contextlib.redirect_stdout(io.StringIO()) as buf:
            expect(run([str(oo), str(oo2)]) == 0 and buf.getvalue().count("skipped: " + OO_SKIP) == 2, "OpenObserve is skipped, tabs form too")  # fmt: skip
    with contextlib.redirect_stdout(io.StringIO()):
        status = run([str(fixtures / "neg-classic.json")])
    expect(status == 1, "findings must exit 1")
    with contextlib.redirect_stdout(io.StringIO()):
        expect(run([str(fixtures / "missing.json")]) == 2, "a missing path must exit 2")
        expect(run([str(fixtures.parent / "alerts")]) == 2, "a directory with no json must exit 2")
    print("dashboard_lint self-test ok")
    return 0


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        sys.exit(self_test())
    if len(sys.argv) < 2 or sys.argv[1] in ("-h", "--help"):
        print(__doc__)
        sys.exit(0 if len(sys.argv) > 1 else 2)
    sys.exit(run(sys.argv[1:]))
