-- Q05 slowest steps. Measure: where wall-clock goes, per job and step, successful steps only, across all runs.
-- A test run reads through this recipe too: its suite and case spans sit under the job spans.
SELECT j.name AS job, s.name AS step, count(*) AS n, round(quantile_cont(s.dur_s, 0.5), 1) AS p50_s, round(quantile_cont(s.dur_s, 0.95), 1) AS p95_s,
       round(sum(s.dur_s) / 60, 1) AS total_min
FROM spans s JOIN spans j ON s.parent_span_id = j.span_id AND s.trace_id = j.trace_id
WHERE attr(s.attrs, 'com.example.ci.step') = 'true' AND s.status_code = 1
GROUP BY ALL HAVING count(*) >= 10 ORDER BY p95_s DESC, job, step LIMIT 8;
