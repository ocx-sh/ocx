"""Dashboard specs as data: the one file an adopter edits.

dashboard_emit.py renders build(namespace) to Grafana Classic JSON (or Perses).
NS is the Prometheus form of the owned prefix: OTel `example.command.duration`
reads `example_command_duration_seconds`. Every panel carries a unit and the one
question it answers (TEL-DASH-03); every query reads the datasource variable.
"""

R = "$__rate_interval"
GREEN, YELLOW, RED = "green", "yellow", "red"
ENV = "deployment_environment_name"


def th(*steps):
    return [{"color": c, "value": v} for c, v in steps]


def panel(title, question, queries, unit, viz="timeseries", **kw):
    """queries: (expr, legend) pairs. stat and bargauge read one instant value."""
    qs = [{"expr": e, "legend": lg, "instant": viz in ("stat", "bargauge")} for e, lg in queries]
    d = {"title": title, "question": question, "queries": qs, "unit": unit, "viz": viz}
    return d | {"thresholds": None, "w": 12, "h": 8, "min": None, "max": None, "stack": None} | kw


def var(name, label, metric, lab):
    return {"name": name, "label": label, "metric": metric, "lab": lab}


def sel(metric, flt, extra=""):
    """metric with the dashboard filter, plus one more matcher."""
    return metric + (flt[:-1] + "," + extra + "}" if extra else flt)


def rate(metric, flt, extra="", win=R):
    return f"rate({sel(metric, flt, extra)}[{win}])"


def inc(metric, flt, extra=""):
    return f"increase({sel(metric, flt, extra)}[$__range])"


def quant(p, metric, flt, by="", extra=""):
    return f"histogram_quantile({p}, sum by (le{by}) ({rate(metric + '_bucket', flt, extra)}))"


def board(uid, title, description, variables, panels):
    tags = ["telemetry", uid.split("-")[1]]
    return {"uid": uid, "title": title, "tags": tags, "description": description, "vars": variables, "panels": panels}  # fmt: skip


# fmt: off


def cli(ns):
    m, cmd = f"{ns}_command_duration_seconds", f"{ns}_command_name"
    f = f'{{{ENV}=~"$env",{cmd}=~"$command",service_version=~"$version"}}'
    err, le1 = 'error_type!=""', 'le="1"'
    share = f"sum by (service_version) ({inc(m + '_count', f)}) / scalar(sum({inc(m + '_count', f)}))"
    fail = f"sum by ({cmd}) ({rate(m + '_count', f, err)}) / sum by ({cmd}) ({rate(m + '_count', f)})"
    return board(
        "tel-cli-usage", "CLI usage",
        f"Which commands run, how often, how fast and how often they fail, per version. Source: {ns}.command.duration (s). OS and caller splits come from records, not metric dimensions.",
        [var("env", "Environment", m + "_count", ENV), var("command", "Command", m + "_count", cmd),
         var("version", "CLI version", m + "_count", "service_version")],
        [
            panel("Invocations in range", "How many CLI runs happened in the selected range?", [(f"round(sum({inc(m + '_count', f)}))", "")], "short", "stat", w=4, h=5),
            panel("Error ratio in range", "What share of runs ended with an error.type?", [(f"sum({inc(m + '_count', f, err)}) / sum({inc(m + '_count', f)})", "")], "percentunit", "stat", thresholds=th((GREEN, None), (YELLOW, 0.05), (RED, 0.1)), w=4, h=5, min=0),
            panel("Slow-run share (over 1 s)", "What share of runs took longer than 1 s?", [(f'1 - sum({inc(m + "_bucket", f, le1)}) / sum({inc(m + "_count", f)})', "")], "percentunit", "stat", thresholds=th((GREEN, None), (YELLOW, 0.1), (RED, 0.25)), w=4, h=5, min=0),
            panel("Version share", "Which share of runs is on each CLI version (is the fleet upgrading)?", [(share, "{{service_version}}")], "percentunit", "bargauge", w=12, h=5, min=0, max=1),
            panel("Invocations per minute by command", "Which commands are used and is use growing?", [(f"sum by ({cmd}) ({rate(m + '_count', f)}) * 60", "{{" + cmd + "}}")], "opm", stack="normal"),
            panel("Error ratio by command", "Which command fails most often?", [(fail, "{{" + cmd + "}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.05), (RED, 0.1)), min=0),
            panel("Latency p95 by command", "How slow is the slowest 5% of runs of each command?", [(quant(0.95, m, f, ", " + cmd), "p95 {{" + cmd + "}}")], "s", min=0),
            panel("Latency distribution", "Is latency one hump or two (cold start against warm)?", [(f"sum by (le) (increase({sel(m + '_bucket', f)}[{R}]))", "{{le}}")], "s", "heatmap"),
        ],
    )


def ci(ns):
    m = "cicd_pipeline_run_duration_seconds"
    f = f'{{{ENV}=~"$env",cicd_pipeline_name=~"$pipeline"}}'
    ok, bad = 'cicd_pipeline_result="success"', 'cicd_pipeline_result!="success"'
    ts, envf = f"{ns}_job_last_success_timestamp_seconds", "{" + ENV + '=~"$env"}'
    stale = f"time() - max by (job) (last_over_time({sel(ts, envf)}[7d]))"
    act = f'cicd_pipeline_run_active{{{ENV}=~"$env",cicd_pipeline_name=~"$pipeline",cicd_pipeline_run_state="executing"}}'
    pn = "cicd_pipeline_name"
    return board(
        "tel-ci-pipeline", "CI pipeline health",
        f"Pipeline run outcome, duration, concurrency and staleness. Source: cicd.pipeline.run.duration, .active and .errors (OTel semconv, Release Candidate) and {ns}.job.last_success.timestamp. Attempt and run id are never dimensions.",
        [var("env", "Environment", m + "_count", ENV), var("pipeline", "Pipeline", m + "_count", pn)],
        [
            panel("Success ratio in range", "What share of finished runs succeeded?", [(f"sum({inc(m + '_count', f, ok)}) / sum({inc(m + '_count', f)})", "")], "percentunit", "stat", thresholds=th((RED, None), (YELLOW, 0.9), (GREEN, 0.95)), w=6, h=5, min=0, max=1),
            panel("Runs in range", "How many runs finished?", [(f"round(sum({inc(m + '_count', f)}))", "")], "short", "stat", w=6, h=5),
            panel("Active runs", "How many runs are executing right now?", [(f"sum by ({pn}) ({act})", "{{" + pn + "}}")], "short", "stat", w=6, h=5),
            panel("Seconds since last success", "Which scheduled job has not succeeded for too long?", [(stale, "{{job}}")], "s", "bargauge", thresholds=th((GREEN, None), (YELLOW, 7200), (RED, 93600)), w=6, h=5, min=0),
            panel("Runs per hour by result", "Is the failure rate moving, or is the volume?", [(f"sum by (cicd_pipeline_result) ({rate(m + '_count', f)}) * 3600", "{{cicd_pipeline_result}}")], "short", stack="normal"),
            panel("Failed-run ratio by pipeline", "Which pipeline fails most?", [(f"sum by ({pn}) ({rate(m + '_count', f, bad)}) / sum by ({pn}) ({rate(m + '_count', f)})", "{{" + pn + "}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.1), (RED, 0.25)), min=0),
            panel("Successful-run duration p50 and p90", "Are healthy runs getting slower?", [(quant(p, m, f, ", " + pn, ok), f"p{int(p * 100)} " + "{{" + pn + "}}") for p in (0.5, 0.9)], "s", min=0),
            panel("Errors by type", "What kind of errors dominate?", [(f"sum by (error_type) ({inc('cicd_pipeline_run_errors_total', f)})", "{{error_type}}")], "short", "bargauge", min=0),
        ],
    )


def build(ns):
    m, tool = f"{ns}_build_duration_seconds", f"{ns}_build_tool"
    c, res, warm = f"{ns}_build_cache_requests_total", f"{ns}_build_cache_result", f"{ns}_build_warmth"
    f = f'{{{ENV}=~"$env",{tool}=~"$tool"}}'
    hit = res + '="hit"'
    return board(
        "tel-build", "Build performance",
        f"Build time, cache effectiveness and where build time goes. Source: {ns}.build.duration (s, warm or cold) and {ns}.build.cache.requests per cache kind.",
        [var("env", "Environment", m + "_count", ENV), var("tool", "Build tool", m + "_count", tool)],
        [
            panel("Cache hit ratio by tool", "Is the build cache earning its keep?", [(f'sum by ({tool}) ({inc(c, f, hit)}) / sum by ({tool}) ({inc(c, f)})', "{{" + tool + "}}")], "percentunit", "bargauge", thresholds=th((RED, None), (YELLOW, 0.5), (GREEN, 0.7)), w=8, h=6, min=0, max=1),
            panel("Build time spent by tool", "Where does cumulative build time go?", [(f"sum by ({tool}) (increase({sel(m + '_sum', f)}[$__range]))", "{{" + tool + "}}")], "s", "bargauge", w=8, h=6, min=0),
            panel("Builds in range", "How many builds ran?", [(f"round(sum({inc(m + '_count', f)}))", "")], "short", "stat", w=8, h=6),
            panel("Warm build p90 by tool", "How long does the edit-build loop take?", [(quant(0.9, m, f, ", " + tool, warm + '="warm"'), "p90 {{" + tool + "}}")], "s", min=0),
            panel("Cold build p90 by tool", "How long does a from-scratch build take?", [(quant(0.9, m, f, ", " + tool, warm + '="cold"'), "p90 {{" + tool + "}}")], "s", min=0),
            panel("Cache requests by result", "Are misses rising?", [(f"sum by ({res}) ({rate(c, f)})", "{{" + res + "}}")], "reqps", stack="normal"),
            panel("Build duration distribution", "Do builds cluster (cached against uncached)?", [(f"sum by (le) (increase({sel(m + '_bucket', f)}[{R}]))", "{{le}}")], "s", "heatmap"),
        ],
    )


def service(ns):
    m = "http_server_request_duration_seconds"
    f = f'{{{ENV}=~"$env",http_route=~"$route"}}'
    slo, s5 = '{sloth_service="example-api"}', 'http_response_status_code=~"5.."'
    return board(
        "tel-service-red", "Service RED",
        "Rate, errors and duration for an HTTP service, plus the SLO series Sloth generates. Source: http.server.request.duration (OTel semconv, Stable, s) and slo:* recording rules.",
        [var("env", "Environment", m + "_count", ENV), var("route", "Route", m + "_count", "http_route")],
        [
            panel("Request rate", "How much traffic does each route get?", [(f"sum by (http_route) ({rate(m + '_count', f)})", "{{http_route}}")], "reqps", stack="normal"),
            panel("5xx ratio", "What share of requests fail server-side?", [(f'sum({rate(m + "_count", f, s5)}) / sum({rate(m + "_count", f)})', "5xx")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.01), (RED, 0.05)), min=0),
            panel("Latency p50 p95 p99 (aggregated buckets)", "What do typical and slow requests experience?", [(quant(p, m, f), f"p{int(p * 100)}") for p in (0.5, 0.95, 0.99)], "s", min=0),
            panel("p95 latency by route", "Which route is slow?", [(quant(0.95, m, f, ", http_route"), "{{http_route}}")], "s", min=0),
            panel("Requests in flight", "Is concurrency building up?", [(f'sum(http_server_active_requests{{{ENV}=~"$env"}})', "in flight")], "short", min=0),
            panel("Latency distribution", "Is there a slow second hump?", [(f"sum by (le) (increase({sel(m + '_bucket', f)}[{R}]))", "{{le}}")], "s", "heatmap"),
            panel("Error ratio by SLO", "Which SLO sees errors over the last 5 minutes?", [(f"slo:sli_error:ratio_rate5m{slo}", "{{sloth_slo}}")], "percentunit", min=0),
            panel("Current burn rate by SLO", "Is any SLO burning its budget faster than it earns it?", [(f"slo:current_burn_rate:ratio{slo}", "{{sloth_slo}}")], "suffix: x", min=0),
        ],
    )


def agent(ns):
    a, t = "gen_ai_invoke_agent_duration_seconds", "gen_ai_execute_tool_duration_seconds"
    f = f'{{{ENV}=~"$env",gen_ai_agent_name=~"$agent"}}'
    tok = "gen_ai_client_inference_usage_{}_tokens_total"
    ag, tn = "gen_ai_agent_name", "gen_ai_tool_name"
    err = 'error_type!=""'
    fail = f"sum by ({ag}) ({rate(a + '_count', f, err)}) / sum by ({ag}) ({rate(a + '_count', f)})"
    tfail = f"sum by ({tn}) ({rate(t + '_count', f, err)}) / sum by ({tn}) ({rate(t + '_count', f)})"
    kinds = (("input", "input"), ("output", "output"), ("cache_read_input", "cache read"))
    per_run = f"(sum({inc(tok.format('input'), f)}) + sum({inc(tok.format('output'), f)})) / sum({inc(a + '_count', f)})"
    return board(
        "tel-agent", "AI agent",
        "Agent runs, errors, latency, token use and tool calls. Source: semantic-conventions-genai v0.1.0 (Development): gen_ai.invoke_agent.duration, gen_ai.client.inference.usage.*_tokens, gen_ai.execute_tool.duration.",
        [var("env", "Environment", a + "_count", ENV), var("agent", "Agent", a + "_count", ag)],
        [
            panel("Agent runs per minute", "How busy is each agent?", [(f"sum by ({ag}) ({rate(a + '_count', f)}) * 60", "{{" + ag + "}}")], "opm", stack="normal"),
            panel("Agent error ratio", "What share of agent runs end in error?", [(fail, "{{" + ag + "}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.05), (RED, 0.15)), min=0),
            panel("Agent run duration p50 p95", "How long does a run take?", [(quant(p, a, f, ", " + ag), f"p{int(p * 100)} " + "{{" + ag + "}}") for p in (0.5, 0.95)], "s", min=0),
            panel("Tokens per second by type", "How many tokens do runs consume, by kind?", [(f"sum({rate(tok.format(k), f)})", lg) for k, lg in kinds], "suffix: tok/s", min=0),
            panel("Tokens per agent run", "How heavy is one run (input plus output)?", [(per_run, "")], "suffix: tok/run", "stat", w=6, h=5, min=0),
            panel("Tool-call error ratio", "Which tool fails most?", [(tfail, "{{" + tn + "}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.05), (RED, 0.15)), min=0),
            panel("Tool-call p95 by tool", "Which tool is slow?", [(quant(0.95, t, f, ", " + tn), "{{" + tn + "}}")], "s", min=0),
        ],
    )


def batch(ns):
    ts, dur = f"{ns}_job_last_success_timestamp_seconds", f"{ns}_job_duration_seconds"
    items, item = f"{ns}_job_items_total", f"{ns}_item_result"
    f = f'{{{ENV}=~"$env",job=~"$job"}}'
    age = f"time() - max by (job) (last_over_time({sel(ts, f)}[7d]))"
    bad = item + '="failed"'
    fail = f"sum by (job) ({inc(items, f, bad)}) / sum by (job) ({inc(items, f)})"
    return board(
        "tel-batch", "Batch jobs",
        f"Last success, run duration and items processed for scheduled jobs. Source: {ns}.job.last_success.timestamp, {ns}.job.duration and {ns}.job.items. The age is computed at query time from a pushed timestamp.",
        [var("env", "Environment", ts, ENV), var("job", "Job", ts, "job")],
        [
            panel("Seconds since last success", "Which job has not succeeded for too long?", [(age, "{{job}}")], "s", "bargauge", thresholds=th((GREEN, None), (YELLOW, 93600), (RED, 187200)), w=12, h=6, min=0),
            panel("Last-success age over time", "Is a job drifting towards its deadline?", [(age, "{{job}}")], "s", min=0),
            panel("Run duration p90 by job", "Are runs getting slower?", [(quant(0.9, dur, f, ", job"), "p90 {{job}}")], "s", min=0),
            panel("Items by result", "How many items did each job process, skip or fail?", [(f"sum by ({item}) ({inc(items, f)})", "{{" + item + "}}")], "short", "bargauge", min=0),
            panel("Item failure ratio by job", "Which job fails the largest share of its items?", [(fail, "{{job}}")], "percentunit", "bargauge", thresholds=th((GREEN, None), (YELLOW, 0.02), (RED, 0.1)), min=0),
        ],
    )


def desktop(ns):
    st, ss, fr = f"{ns}_app_startup_duration_seconds", f"{ns}_app_sessions_total", f"{ns}_app_frames_total"
    ft, op = f"{ns}_app_feature_uses_total", f"{ns}_app_operation_duration_seconds"
    kind, out, scr, feat, opn = f"{ns}_app_start_type", f"{ns}_app_session_outcome", f"{ns}_app_screen", f"{ns}_app_feature", f"{ns}_app_operation"
    f = f'{{{ENV}=~"$env",service_version=~"$version"}}'
    crash, jank, err = out + '="crashed"', f"{ns}_app_frame_class" + '="jank"', 'error_type!=""'
    jank_share = f"sum by ({scr}) ({rate(fr, f, jank)}) / sum by ({scr}) ({rate(fr, f)})"
    feature_share = f"sum by ({feat}) ({inc(ft, f)}) / scalar(sum({inc(ft, f)}))"
    fail = f"sum by ({opn}) ({rate(op + '_count', f, err)}) / sum by ({opn}) ({rate(op + '_count', f)})"
    return board(
        "tel-desktop", "Desktop app and editor extension",
        f"Startup, crash-free sessions, UI smoothness, feature use and operation latency of an interactive app. Source: {ns}.app.startup.duration, {ns}.app.sessions, {ns}.app.frames, {ns}.app.feature.uses and {ns}.app.operation.duration, sent only by installations that opted in. Every ratio describes that opted-in cohort, not all installations.",
        [var("env", "Environment", st + "_count", ENV), var("version", "App version", st + "_count", "service_version")],
        [
            panel("Crash-free sessions in range (opted-in cohort)", "What share of opted-in sessions ended without a crash?", [(f"1 - sum({inc(ss, f, crash)}) / sum({inc(ss, f)})", "")], "percentunit", "stat", thresholds=th((RED, None), (YELLOW, 0.99), (GREEN, 0.995)), w=6, h=5, min=0, max=1),
            panel("Sessions in range (opted-in cohort)", "How many opted-in sessions did the cohort run?", [(f"round(sum({inc(ss, f)}))", "")], "short", "stat", w=6, h=5),
            panel("Startup p95 by start type", "How long does the slowest 5% of launches take, cold against warm?", [(quant(0.95, st, f, ", " + kind), "p95 {{" + kind + "}}")], "s", min=0, w=12, h=5),
            panel("Sessions per hour by outcome", "Is the share of crashed sessions moving, or is the volume?", [(f"sum by ({out}) ({rate(ss, f)}) * 3600", "{{" + out + "}}")], "short", stack="normal"),
            panel("Jank-frame share by screen", "Which screen drops the most frames?", [(jank_share, "{{" + scr + "}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.02), (RED, 0.05)), min=0),
            panel("Feature share of uses (opted-in cohort)", "Which share of the opted-in cohort's feature uses goes to each feature?", [(feature_share, "{{" + feat + "}}")], "percentunit", "bargauge", min=0, max=1),
            panel("Operation p95 by operation", "Which user operation is slow?", [(quant(0.95, op, f, ", " + opn), "p95 {{" + opn + "}}")], "s", min=0),
            panel("Operation error ratio by operation", "Which user operation fails most often?", [(fail, "{{" + opn + "}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.02), (RED, 0.1)), min=0),
        ],
    )


def tests(ns):
    sd, cc = f"{ns}_test_suite_duration_seconds", f"{ns}_test_case_count_total"
    su, status, retry = "test_suite_name", "test_case_result_status", f"{ns}_test_retry"
    f = f'{{{ENV}=~"$env",{su}=~"$suite"}}'
    first, again, passed = retry + '="first"', retry + '="retry"', status + '="pass"'
    pass_by = f"sum by ({su}) ({inc(cc, f, first + ',' + passed)}) / sum by ({su}) ({inc(cc, f, first)})"
    flaky = f"sum by ({su}) ({inc(cc, f, again + ',' + passed)}) / sum by ({su}) ({inc(cc, f, first)})"
    return board(
        "tel-tests", "Test runs",
        f"Suite duration, first-attempt pass ratio and the share of cases a retry cured, per suite. Source: {ns}.test.suite.duration and {ns}.test.case.count, derived in the Collector from attempt spans. The flaky share counts retried cases that passed over first-attempt cases: a lower bound, because a case that fails and is never retried is not counted. Case names stay on spans.",
        [var("env", "Environment", sd + "_count", ENV), var("suite", "Suite", sd + "_count", su)],
        [
            panel("First-attempt pass ratio in range", "What share of first attempts passed?", [(f"sum({inc(cc, f, first + ',' + passed)}) / sum({inc(cc, f, first)})", "")], "percentunit", "stat", thresholds=th((RED, None), (YELLOW, 0.95), (GREEN, 0.99)), w=6, h=5, min=0, max=1),
            panel("First-attempt cases in range", "How many cases ran on their first attempt?", [(f"round(sum({inc(cc, f, first)}))", "")], "short", "stat", w=6, h=5),
            panel("Flaky share in range (retry-cured cases)", "What share of cases failed first and then passed on a retry (a lower bound)?", [(f"sum({inc(cc, f, again + ',' + passed)}) / sum({inc(cc, f, first)})", "")], "percentunit", "stat", thresholds=th((GREEN, None), (YELLOW, 0.01), (RED, 0.03)), w=6, h=5, min=0),
            panel("Suite runs by status", "How did the suite runs end?", [(f"sum by ({su}, test_suite_run_status) ({inc(sd + '_count', f)})", "{{" + su + "}} {{test_suite_run_status}}")], "short", "bargauge", w=6, h=5, min=0),
            panel("First-attempt pass ratio by suite", "Which suite passes least often on its first attempt?", [(pass_by, "{{" + su + "}}")], "percentunit", thresholds=th((RED, None), (YELLOW, 0.95), (GREEN, 0.99)), min=0, max=1),
            panel("Flaky share by suite (retry-cured cases)", "Which suite has the most cases that a retry cured (a lower bound)?", [(flaky, "{{" + su + "}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.01), (RED, 0.03)), min=0),
            panel("Suite duration p90 by suite", "Which suite is getting slower?", [(quant(0.9, sd, f, ", " + su), "p90 {{" + su + "}}")], "s", min=0),
            panel("Cases per hour by result and attempt", "Is the failure volume moving, and are retries growing?", [(f"sum by ({status}, {retry}) ({rate(cc, f)}) * 3600", "{{" + status + "}} {{" + retry + "}}")], "short", stack="normal"),
        ],
    )


def library(ns):
    m, r = f"{ns}_client_operation_duration_seconds", f"{ns}_client_operation_retries_total"
    h, op = "http_client_request_duration_seconds", f"{ns}_operation"
    f = f'{{{ENV}=~"$env",job=~"$host",{op}=~"$operation"}}'
    hf = f'{{{ENV}=~"$env",job=~"$host"}}'
    err = 'error_type!=""'
    fail = f"sum by ({op}) ({rate(m + '_count', f, err)}) / sum by ({op}) ({rate(m + '_count', f)})"
    retries = f"sum by ({op}) ({rate(r, f)}) / sum by ({op}) ({rate(m + '_count', f)})"
    dep = "sum by (server_address) ({}) / sum by (server_address) ({})"
    return board(
        "tel-library", "Library as seen by its host",
        f"The view of one library inside a host application, to copy into the host's own dashboard. Source: {ns}.client.operation.duration and {ns}.client.operation.retries (the library's own prefix, set with --namespace) and the host's http.client.request.duration, never duplicated by the library.",
        [var("env", "Environment", m + "_count", ENV), var("host", "Host application", m + "_count", "job"), var("operation", "Operation", m + "_count", op)],
        [
            panel("Operations per minute by operation", "Which public operations does the host call, and is use growing?", [(f"sum by ({op}) ({rate(m + '_count', f)}) * 60", "{{" + op + "}}")], "opm", stack="normal"),
            panel("Operation error ratio by operation", "Which public operation fails most often?", [(fail, "{{" + op + "}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.02), (RED, 0.1)), min=0),
            panel("Operation p95 by operation", "How slow is the slowest 5% of calls of each operation?", [(quant(0.95, m, f, ", " + op), "p95 {{" + op + "}}")], "s", min=0),
            panel("Retries per operation call", "Do retries hide trouble that the error ratio does not show?", [(retries, "{{" + op + "}}")], "percentunit", min=0),
            panel("HTTP client p95 by server", "Is a remote server the cause of slow operations (the host's own HTTP metric)?", [(quant(0.95, h, hf, ", server_address"), "p95 {{server_address}}")], "s", min=0),
            panel("HTTP client error ratio by server", "Which server does the library fail to reach (the host's own HTTP metric)?", [(dep.format(rate(h + "_count", hf, err), rate(h + "_count", hf)), "{{server_address}}")], "percentunit", thresholds=th((GREEN, None), (YELLOW, 0.02), (RED, 0.1)), min=0),
        ],
    )
# fmt: on


def build_all(namespace="example"):
    return [
        fn(namespace) for fn in (cli, ci, build, service, agent, batch, desktop, tests, library)
    ]
