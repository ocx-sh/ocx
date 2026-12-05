-- Q11 p95 from delta histograms (what a metrics backend can know): merge bucket counts, interpolate like Prometheus histogram_quantile.
-- Compare with Q03 (exact): label the result "interpolated" (TEL-QRY-07). The error is bounded by the bucket width.
WITH raw AS (SELECT service_name AS tool, coalesce(attr(attrs, 'com.example.command.name'), attr(attrs, 'org.sample.command.name')) AS cmd, bounds, bucket_counts
             FROM hist WHERE name IN ('example.command.duration', 'sample.command.duration')),
b AS (SELECT tool, cmd, bounds, unnest(bucket_counts) AS c, unnest(range(len(bucket_counts))) AS i FROM raw),
m AS (SELECT tool, cmd, i, any_value(bounds) AS bounds, sum(c) AS c FROM b GROUP BY tool, cmd, i),
cum AS (SELECT *, sum(c) OVER (PARTITION BY tool, cmd ORDER BY i) AS cc, sum(c) OVER (PARTITION BY tool, cmd) AS total FROM m),
hit AS (SELECT *, row_number() OVER (PARTITION BY tool, cmd ORDER BY i) AS rn FROM cum WHERE cc >= 0.95 * total)
SELECT tool, cmd AS command, total AS n,
  round(CASE WHEN i >= len(bounds) THEN bounds[len(bounds)]
       ELSE coalesce(bounds[i], 0) + (bounds[i + 1] - coalesce(bounds[i], 0)) * (0.95 * total - (cc - c)) / c END, 3) AS p95_s_from_buckets
FROM hit WHERE rn = 1 AND total >= 10 ORDER BY tool, p95_s_from_buckets DESC, command;
