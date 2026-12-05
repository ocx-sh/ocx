-- Q13 agent token spend (AGT-6, AGT-9): delta token counters times a dated price per million tokens, per model, plus one total row with cost per task.
-- Cost is a query-time derivation (TEL-MET-09): never a metric. prices.csv is dated; each point takes the latest price effective at its timestamp.
-- A model with no price row reads NULL cost: fix the price table, never fill it. Cache and reasoning tokens are priced separately and are not in this recipe.
WITH tok AS (SELECT s.ts::TIMESTAMP AS ts, attr(s.attrs, 'gen_ai.request.model') AS model,
                    sum(s.value) FILTER (s.name = 'gen_ai.client.inference.usage.input_tokens') AS tin,
                    sum(s.value) FILTER (s.name = 'gen_ai.client.inference.usage.output_tokens') AS tout
             FROM sums s WHERE s.name LIKE 'gen_ai.client.inference.usage.%_tokens' AND s.temporality = 1 GROUP BY 1, 2),
pr AS (SELECT model, input_usd_per_mtok AS pin, output_usd_per_mtok AS pout, effective_from::TIMESTAMP AS eff FROM read_csv(getvariable('data_dir') || '/prices.csv')),
priced AS (SELECT tok.model, tok.tin, tok.tout, tok.tin / 1e6 * pr.pin + tok.tout / 1e6 * pr.pout AS usd
           FROM tok ASOF LEFT JOIN pr ON tok.model = pr.model AND tok.ts >= pr.eff),
tasks AS (SELECT sum(value) AS n FROM sums WHERE name = 'sample.agent.task.outcome' AND temporality = 1),
per_model AS (SELECT model, sum(tin)::BIGINT AS input_tokens, sum(tout)::BIGINT AS output_tokens, round(sum(usd), 4) AS cost_usd, NULL::DOUBLE AS cost_per_task_usd
              FROM priced GROUP BY model)
SELECT * FROM (SELECT * FROM per_model
UNION ALL
SELECT 'all', sum(input_tokens), sum(output_tokens), round(sum(cost_usd), 4), round(sum(cost_usd) / any_value(tasks.n), 4) FROM per_model, tasks) ORDER BY model = 'all', model;
