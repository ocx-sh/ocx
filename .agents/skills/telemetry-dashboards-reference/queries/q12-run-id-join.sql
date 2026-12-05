-- Q12 join CI spans to example usage records WITHOUT a trace id: the shared cicd.pipeline.run.id, attempt and job name
-- (resource attributes on both sides, TEL-CI-06). Measure: how much of each job's wall time is spent inside example commands
-- (sum of command durations / job time). The key is (run id, attempt, job): grouping on the run id alone merges attempts (TEL-MET-07).
WITH jobs AS (SELECT split_part(attr(attrs, 'cicd.pipeline.task.run.id'), '-', 1) AS run_id, split_part(attr(attrs, 'cicd.pipeline.task.run.id'), '-', 2) AS attempt, name AS job, dur_s
              FROM spans WHERE attr(attrs, 'com.example.ci.job') = 'true'),
ex AS (SELECT attr(res, 'cicd.pipeline.run.id') AS run_id, attr(res, 'com.example.ci.run.attempt') AS attempt, attr(res, 'cicd.pipeline.task.name') AS job,
              count(*) AS calls, sum(attr(attrs, 'com.example.command.duration')::DOUBLE) AS cmd_s
       FROM logs WHERE event_name = 'com.example.command' AND attr(res, 'cicd.pipeline.run.id') IS NOT NULL GROUP BY 1, 2, 3)
SELECT job, count(*) AS job_runs, round(quantile_cont(dur_s, 0.5), 1) AS job_p50_s, round(avg(cmd_s), 1) AS avg_cmd_s_per_run, round(avg(calls), 1) AS avg_calls,
       round(100 * avg(cmd_s / dur_s), 1) AS cmd_pct_of_job
FROM jobs LEFT JOIN ex USING (run_id, attempt, job) GROUP BY job ORDER BY cmd_pct_of_job DESC NULLS LAST, job;
