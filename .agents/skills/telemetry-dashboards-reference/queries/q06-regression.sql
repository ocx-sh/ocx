-- Q06 duration regression between two commits. Flag only when both sides have >=5 samples and the interquartile ranges do not
-- overlap (head p25 > base p75): robust to the long tail, no distribution assumption. Parameters: the two revisions.
SET VARIABLE base = 'a1b2c3d'; SET VARIABLE head = 'e4f5a6b';
WITH st AS (
  SELECT attr(s.res, 'vcs.ref.head.revision') AS rev, j.name AS job, s.name AS step, s.dur_s
  FROM spans s JOIN spans j ON s.parent_span_id = j.span_id AND s.trace_id = j.trace_id
  WHERE attr(s.attrs, 'com.example.ci.step') = 'true' AND s.status_code = 1
    AND s.trace_id IN (SELECT trace_id FROM spans WHERE attr(res, 'vcs.ref.head.revision') IN (getvariable('base'), getvariable('head')))),
agg AS (
  SELECT job, step,
    count(*) FILTER (rev = getvariable('base')) AS n_base, count(*) FILTER (rev = getvariable('head')) AS n_head,
    quantile_cont(dur_s, 0.5) FILTER (rev = getvariable('base')) AS p50_base, quantile_cont(dur_s, 0.5) FILTER (rev = getvariable('head')) AS p50_head,
    quantile_cont(dur_s, 0.75) FILTER (rev = getvariable('base')) AS p75_base, quantile_cont(dur_s, 0.25) FILTER (rev = getvariable('head')) AS p25_head
  FROM st GROUP BY job, step)
SELECT job, step, n_base, n_head, round(p50_base, 1) AS p50_base_s, round(p50_head, 1) AS p50_head_s,
       round(p50_head - p50_base, 1) AS delta_s, round(p50_head / p50_base, 2) AS ratio,
       (n_base >= 5 AND n_head >= 5 AND p25_head > p75_base) AS regression
FROM agg ORDER BY ratio DESC, job, step;
