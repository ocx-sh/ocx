-- Q10 expected-count check and duplicate check (TEL-RUN-09, TEL-QRY-05). manifest.csv = what the pipeline says it ran
-- (example calls per run id and attempt). received = example command records carrying that cicd.pipeline.run.id.
-- The second statement counts spans delivered twice (a retry after a timeout); it is the one reader of spans_raw.
WITH exp AS (SELECT run_id::VARCHAR AS run_id, sum(expected_calls) AS expected FROM read_csv(getvariable('data_dir') || '/manifest.csv') GROUP BY 1), -- CI run id
got AS (SELECT attr(res, 'cicd.pipeline.run.id') AS run_id, count(*) AS received FROM logs WHERE event_name = 'com.example.command' AND attr(res, 'cicd.pipeline.run.id') IS NOT NULL GROUP BY 1)
SELECT count(*) AS runs, sum(expected) AS expected, sum(coalesce(received, 0)) AS received,
       sum(expected) - sum(coalesce(received, 0)) AS missing, round(100.0 * (sum(expected) - sum(coalesce(received, 0))) / sum(expected), 2) AS missing_pct,
       count(*) FILTER (coalesce(received, 0) < expected) AS runs_short, count(*) FILTER (coalesce(received, 0) > expected) AS runs_over
FROM exp LEFT JOIN got USING (run_id); -- CI run id
SELECT count(*) AS span_rows, count(DISTINCT (trace_id, span_id)) AS distinct_spans, count(*) - count(DISTINCT (trace_id, span_id)) AS duplicate_rows FROM spans_raw;
