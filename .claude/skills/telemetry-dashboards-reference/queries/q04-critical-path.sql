-- Q04 critical path of one pipeline trace (optional: needs a pipeline trace with job spans). No dependency edges are
-- exported, so the predecessor of a job is the job that finished last before it started (a heuristic; exact only when the
-- jobs carry needs-links). Trace = slowest successful attempt-1 run.
SET VARIABLE trace = (SELECT trace_id FROM spans WHERE parent_span_id IS NULL AND name = 'RUN ci'
                      AND attr(attrs, 'cicd.pipeline.result') = 'success' AND attr(attrs, 'com.example.ci.run.attempt') = '1' ORDER BY dur_s DESC, trace_id LIMIT 1);
WITH RECURSIVE jobs AS (
  SELECT span_id, name, start_ts, end_ts, dur_s FROM spans
  WHERE trace_id = getvariable('trace') AND attr(attrs, 'com.example.ci.job') = 'true'),
j2 AS (SELECT j.*, (SELECT p.span_id FROM jobs p WHERE p.end_ts <= j.start_ts ORDER BY p.end_ts DESC, p.span_id LIMIT 1) AS pred FROM jobs j),
cp AS (
  SELECT *, 1 AS hop FROM (SELECT * FROM j2 ORDER BY end_ts DESC, span_id LIMIT 1)
  UNION ALL SELECT j.*, cp.hop + 1 FROM j2 j JOIN cp ON j.span_id = cp.pred),
root AS (SELECT dur_s, start_ts FROM spans WHERE trace_id = getvariable('trace') AND parent_span_id IS NULL)
SELECT getvariable('trace') AS trace_id, cp.hop AS hop_from_end, cp.name AS job, round(cp.dur_s, 1) AS job_s,
       round(epoch(cp.start_ts) - epoch(coalesce((SELECT end_ts FROM jobs WHERE span_id = cp.pred), root.start_ts)), 1) AS wait_before_s,
       (SELECT s.name || ' (' || round(s.dur_s, 1) || ' s)' FROM spans s WHERE s.parent_span_id = cp.span_id ORDER BY s.dur_s DESC, s.span_id LIMIT 1) AS slowest_step,
       round(root.dur_s, 1) AS pipeline_s
FROM cp, root ORDER BY hop_from_end DESC;
