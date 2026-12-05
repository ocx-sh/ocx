-- Q08 cache hit versus miss duration, two sources (optional: needs package records or build spans).
-- (a) example package records joined to their command record by the invocation id (service.instance.id, TEL-ATTR-03).
-- (b) build target spans, grouped by the cache result the build tool reports.
WITH pk AS (SELECT attr(res, 'service.instance.id') AS inv, attr(attrs, 'com.example.package.store_hit')::BOOLEAN AS store_hit FROM logs WHERE event_name = 'com.example.package'),
cmd AS (SELECT attr(res, 'service.instance.id') AS inv, attr(attrs, 'com.example.command.duration')::DOUBLE AS dur_s FROM logs WHERE event_name = 'com.example.command')
SELECT 'example package command' AS source, store_hit AS cache_hit, count(*) AS n, round(quantile_cont(dur_s, 0.5), 2) AS p50_s, round(quantile_cont(dur_s, 0.95), 2) AS p95_s
FROM pk JOIN cmd USING (inv) GROUP BY store_hit HAVING count(*) >= 10
UNION ALL
SELECT 'build target', attr(attrs, 'bazel.cache.hit')::BOOLEAN, count(*), round(quantile_cont(dur_s, 0.5), 3), round(quantile_cont(dur_s, 0.95), 3)
FROM spans WHERE attr(attrs, 'bazel.target') IS NOT NULL GROUP BY 2 ORDER BY 1, 2;
