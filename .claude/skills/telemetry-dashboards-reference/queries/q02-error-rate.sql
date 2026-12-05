-- Q02 error rate by error.type. Measure: failures per command invocation, split by cause. Error = exit code <> 0.
WITH c AS (
  SELECT service_name AS tool, coalesce(attr(attrs, 'error.type'), '(none)') AS error_type, attr(attrs, 'process.exit.code')::INT AS exit_code
  FROM logs WHERE event_name IN ('com.example.command', 'org.sample.command')),
tot AS (SELECT tool, count(*) AS total, count(*) FILTER (exit_code <> 0) AS failed FROM c GROUP BY tool)
SELECT c.tool, c.error_type, count(*) AS n, round(100.0 * count(*) / any_value(tot.total), 2) AS pct_of_all_commands,
       any_value(tot.total) AS tool_total, round(100.0 * any_value(tot.failed) / any_value(tot.total), 2) AS tool_error_rate_pct
FROM c JOIN tot USING (tool)
WHERE c.error_type <> '(none)'
GROUP BY c.tool, c.error_type ORDER BY c.tool, n DESC, c.error_type;
