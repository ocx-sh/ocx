-- CI measures from the provider's own run, attempt and job rows (TEL-MET-07, TEL-MET-08). Needs input data, so it is NOT part of
-- the golden run. Input directory: SET VARIABLE gh_dir = '/path'; it holds
--   runs.tsv         list-runs rows (run_id, name, event, run_attempt, created_at, run_started_at, updated_at, conclusion, branch), no header
--   run_attempts.tsv GET runs/{id}/attempts/{n} for every rerun run (run_id, attempt, status, conclusion, created_at, run_started_at, updated_at)
--   jobs/*.jsonl     fetch_jobs.py output: the jobs of one run attempt per file
-- list-runs reports the LATEST attempt, so a failure rate taken from it hides first-attempt failures (see section 5d).
CREATE OR REPLACE TABLE runs AS SELECT * FROM read_csv(getvariable('gh_dir') || '/runs.tsv', delim='\t', header=false,
  columns={'run_id':'BIGINT','name':'VARCHAR','event':'VARCHAR','run_attempt':'INT','created_at':'TIMESTAMP','run_started_at':'TIMESTAMP','updated_at':'TIMESTAMP','conclusion':'VARCHAR','branch':'VARCHAR'});
CREATE OR REPLACE TABLE att AS SELECT * FROM read_csv(getvariable('gh_dir') || '/run_attempts.tsv', delim='\t', header=false,
  columns={'run_id':'BIGINT','attempt':'INT','status':'VARCHAR','conclusion':'VARCHAR','created_at':'TIMESTAMP','run_started_at':'TIMESTAMP','updated_at':'TIMESTAMP'});
CREATE OR REPLACE TABLE jobs AS SELECT run_id, id AS job_id, name, run_attempt, conclusion, created_at::TIMESTAMP AS created_at, started_at::TIMESTAMP AS started_at, completed_at::TIMESTAMP AS completed_at
  FROM read_json(getvariable('gh_dir') || '/jobs/*.jsonl', format='newline_delimited', maximum_object_size=134217728,
    columns={'run_id':'BIGINT','id':'BIGINT','name':'VARCHAR','run_attempt':'INT','conclusion':'VARCHAR','created_at':'VARCHAR','started_at':'VARCHAR','completed_at':'VARCHAR'});
-- Executed jobs only: skipped and cancelled rows carry zero or negative durations (TEL-MET-07).
CREATE OR REPLACE VIEW executed AS SELECT *, date_diff('millisecond', created_at, started_at) / 1000.0 AS queue_s, date_diff('millisecond', started_at, completed_at) / 1000.0 AS dur_s
  FROM jobs WHERE conclusion IN ('success', 'failure');
-- 0 population: runs in the window and how many were rerun
SELECT count(*) AS ci_runs, count(*) FILTER (run_attempt > 1) AS rerun_runs, round(100.0 * count(*) FILTER (run_attempt > 1) / count(*), 2) AS rerun_rate_runs_pct FROM runs;
-- 3 queue time = started_at - created_at over executed jobs; 3b the same per job family (matrix suffix stripped), n >= 10
SELECT count(*) AS n, round(quantile_cont(queue_s, 0.5), 1) AS queue_p50_s, round(quantile_cont(queue_s, 0.95), 1) AS queue_p95_s FROM executed;
SELECT regexp_replace(name, ' \(.*$', '') AS family, count(*) AS n, round(quantile_cont(queue_s, 0.95), 0) AS queue_p95_s FROM executed GROUP BY 1 HAVING count(*) >= 10 ORDER BY queue_p95_s DESC LIMIT 6;
-- 4 job duration = completed_at - started_at: success only versus success plus failure (fast failures pull p50 down)
SELECT 'success' AS scope, count(*) AS n, round(quantile_cont(dur_s, 0.5), 1) AS p50_s, round(quantile_cont(dur_s, 0.95), 1) AS p95_s FROM executed WHERE conclusion = 'success'
UNION ALL SELECT 'success+failure', count(*), round(quantile_cont(dur_s, 0.5), 1), round(quantile_cont(dur_s, 0.95), 1) FROM executed;
-- 5b counting attempt rows against runs: a failure rate over attempt rows double counts every rerun run
SELECT (SELECT count(*) FROM att) AS attempt_rows, (SELECT count(DISTINCT run_id) FROM att) AS distinct_runs, (SELECT count(*) FROM att WHERE conclusion = 'failure') AS failed_attempt_rows;
-- 5c what list-runs hides: reruns whose attempt 1 failed and whose final conclusion is success (flake-cured runs, a lower bound)
WITH a1 AS (SELECT run_id, conclusion AS c1 FROM att WHERE attempt = 1), fin AS (SELECT run_id, conclusion AS cf FROM runs WHERE run_attempt > 1)
SELECT c1, cf, count(*) AS runs FROM a1 JOIN fin USING (run_id) GROUP BY ALL ORDER BY runs DESC;
-- 5d final-attempt failure rate (what list-runs shows) against first-attempt failure rate; both name their denominator: runs
WITH first_att AS (SELECT r.run_id, coalesce(a.conclusion, r.conclusion) AS c1 FROM runs r LEFT JOIN att a ON a.run_id = r.run_id AND a.attempt = 1)
SELECT round(100.0 * (SELECT count(*) FILTER (conclusion = 'failure') FROM runs) / (SELECT count(*) FROM runs), 2) AS final_failure_pct_of_runs,
       round(100.0 * (SELECT count(*) FILTER (c1 = 'failure') FROM first_att) / (SELECT count(*) FROM runs), 2) AS first_attempt_failure_pct_of_runs;
-- 5e rerun lag in minutes: the end of attempt k to the creation of attempt k+1
SELECT round(quantile_cont(date_diff('second', a.updated_at, b.created_at) / 60.0, 0.5), 1) AS lag_p50_min, count(*) AS n FROM att a JOIN att b ON a.run_id = b.run_id AND b.attempt = a.attempt + 1;
