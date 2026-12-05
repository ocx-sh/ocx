-- Q01 command count by tool version. Measure: rollout of versions. Input: the logs view, one command record per invocation.
-- Counts an opted-in cohort, never the user base (TEL-MET-10).
SELECT service_name AS tool, attr(res, 'service.version') AS version, count(*) AS commands,
       round(100.0 * count(*) / sum(count(*)) OVER (PARTITION BY service_name), 1) AS pct_of_tool
FROM logs
WHERE event_name IN ('com.example.command', 'org.sample.command')
GROUP BY service_name, attr(res, 'service.version') ORDER BY tool, version DESC;
