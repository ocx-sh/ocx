-- Q07 rerun and flake rate. A run id with a second attempt = rerun. Flake = attempt 1 failed, attempt 2 passed on the SAME revision.
-- Failing step = the error-status step span of attempt 1. Reruns are separate traces (linked): group by run id, never by trace id (TEL-QRY-06).
-- The rate names its denominator: runs. With no CI runs the rate is NULL, never nan (nullif on the denominator). It is a lower bound on flakiness (TEL-MET-08).
WITH r AS (
  SELECT attr(attrs, 'cicd.pipeline.run.id') AS run_id, attr(attrs, 'com.example.ci.run.attempt')::INT AS attempt,
         attr(attrs, 'cicd.pipeline.result') AS result, attr(res, 'vcs.ref.head.revision') AS rev, trace_id
  FROM spans WHERE parent_span_id IS NULL AND name = 'RUN ci'),
a AS (SELECT run_id, rev, max(attempt) AS attempts, bool_or(attempt = 1 AND result = 'failure') AS first_failed,
             bool_or(attempt > 1 AND result = 'success') AS passed_on_rerun FROM r GROUP BY run_id, rev),
f AS (SELECT r.run_id, s.name AS failing_step FROM r JOIN spans s ON s.trace_id = r.trace_id AND s.status_code = 2 AND attr(s.attrs, 'com.example.ci.step') = 'true' WHERE r.attempt = 1)
SELECT 'ALL' AS failing_step, count(*) AS runs, count(*) FILTER (attempts > 1) AS reruns, count(*) FILTER (first_failed) AS first_attempt_failed,
       count(*) FILTER (first_failed AND passed_on_rerun) AS flaked, round(100.0 * count(*) FILTER (first_failed AND passed_on_rerun) / nullif(count(*), 0), 1) AS flake_pct_of_runs
FROM a
UNION ALL
SELECT f.failing_step, count(*), count(*) FILTER (attempts > 1), count(*), count(*) FILTER (passed_on_rerun), round(100.0 * count(*) FILTER (passed_on_rerun) / nullif(count(*), 0), 1)
FROM f JOIN a USING (run_id) GROUP BY f.failing_step;
