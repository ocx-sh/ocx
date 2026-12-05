-- Q03 duration p50 / p95 per command. Measure: percentiles from event records, reported as "exact" (TEL-QRY-07): quantile_cont over raw records is exact, and "interpolated" means bucket-derived (Q11), never quantile_cont.
-- The HAVING guard drops a p95 over fewer than 10 samples: it is noise.
WITH c AS (
  SELECT service_name AS tool,
         coalesce(attr(attrs, 'com.example.command.name'), attr(attrs, 'org.sample.command.name')) AS command,
         coalesce(attr(attrs, 'com.example.command.duration'), attr(attrs, 'org.sample.command.duration'))::DOUBLE AS dur_s
  FROM logs WHERE event_name IN ('com.example.command', 'org.sample.command'))
SELECT tool, command, count(*) AS n, round(quantile_cont(dur_s, 0.5), 3) AS p50_s, round(quantile_cont(dur_s, 0.95), 3) AS p95_s, round(max(dur_s), 3) AS max_s
FROM c GROUP BY tool, command HAVING count(*) >= 10 ORDER BY tool, p95_s DESC, command;
