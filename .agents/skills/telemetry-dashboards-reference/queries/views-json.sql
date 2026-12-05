-- Canonical views over plain read_json (TEL-QRY-02, TEL-QRY-03, TEL-QRY-05). Before loading: SET VARIABLE data_dir = '/path/with/the/jsonl/files';
-- The explicit `columns` schema pins only the three container levels; every record stays JSON, so a field missing from the sample cannot break binding.
CREATE OR REPLACE MACRO attr_list(a) AS from_json(a, '[{"key":"VARCHAR","value":"JSON"}]');
CREATE OR REPLACE MACRO attr_obj(a) AS
  coalesce(CAST(map_from_entries(list_transform(attr_list(a), lambda x: (x.key,
     coalesce(json_extract(x.value,'$.stringValue'),
              CASE WHEN json_extract(x.value,'$.intValue') IS NOT NULL THEN to_json(try_cast(json_extract_string(x.value,'$.intValue') AS BIGINT)) END,
              json_extract(x.value,'$.doubleValue'), json_extract(x.value,'$.boolValue'),
              to_json(json_extract(x.value,'$.arrayValue')), to_json(json_extract(x.value,'$.kvlistValue')))))) AS JSON), '{}'::JSON);
CREATE OR REPLACE MACRO attr_get(a, k) AS (list_filter(attr_list(a), lambda x: x.key = k)[1].value.json_extract_string('$.stringValue'));
-- A dotted path needs '$.' or DuckDB reads one literal key and returns NULL silently; attr(j, 'a.b') reads one literal dotted key.
CREATE OR REPLACE MACRO jstr(j, p) AS json_extract_string(j, '$.' || p);
CREATE OR REPLACE MACRO attr(j, k) AS json_extract_string(j, '$."' || k || '"');
CREATE OR REPLACE MACRO jns(j, p) AS make_timestamp_ns(jstr(j, p)::BIGINT);
-- spans_raw keeps retried deliveries (only the duplicate check reads it); spans drops them.
CREATE OR REPLACE VIEW spans_raw AS
WITH r AS (SELECT unnest(resourceSpans) rs FROM read_json(getvariable('data_dir') || '/traces.jsonl', format='newline_delimited', maximum_object_size=134217728,
             columns={resourceSpans: 'STRUCT(resource STRUCT(attributes JSON), scopeSpans STRUCT(spans JSON[])[])[]'})),
     s AS (SELECT rs.resource.attributes AS ra, unnest(rs.scopeSpans) ss FROM r),
     p AS (SELECT ra, unnest(ss.spans) sp FROM s)
SELECT jstr(sp,'traceId') AS trace_id, jstr(sp,'spanId') AS span_id, nullif(jstr(sp,'parentSpanId'),'') AS parent_span_id, jstr(sp,'name') AS name,
       jstr(sp,'kind')::INTEGER AS kind, coalesce(jstr(sp,'status.code'),'0')::INTEGER AS status_code,
       jns(sp,'startTimeUnixNano') AS start_ts, jns(sp,'endTimeUnixNano') AS end_ts,
       (jstr(sp,'endTimeUnixNano')::BIGINT - jstr(sp,'startTimeUnixNano')::BIGINT) / 1e9 AS dur_s,
       attr_get(ra, 'service.name') AS service_name, attr_obj(ra) AS res, attr_obj(json_extract(sp,'$.attributes')) AS attrs,
       coalesce(json_extract(sp,'$.links'), '[]'::JSON) AS links
FROM p;
CREATE OR REPLACE VIEW spans AS SELECT DISTINCT ON (trace_id, span_id) * FROM spans_raw;
CREATE OR REPLACE VIEW logs AS
WITH r AS (SELECT unnest(resourceLogs) rl FROM read_json(getvariable('data_dir') || '/logs.jsonl', format='newline_delimited', maximum_object_size=134217728,
             columns={resourceLogs: 'STRUCT(resource STRUCT(attributes JSON), scopeLogs STRUCT(logRecords JSON[])[])[]'})),
     s AS (SELECT rl.resource.attributes AS ra, unnest(rl.scopeLogs) sl FROM r),
     p AS (SELECT ra, unnest(sl.logRecords) lr FROM s)
SELECT jns(lr,'timeUnixNano') AS ts, jstr(lr,'eventName') AS event_name, jstr(lr,'body.stringValue') AS body, nullif(jstr(lr,'traceId'),'') AS trace_id,
       attr_get(ra, 'service.name') AS service_name, attr_obj(ra) AS res, attr_obj(json_extract(lr,'$.attributes')) AS attrs
FROM p;
CREATE OR REPLACE VIEW hist AS
WITH r AS (SELECT unnest(resourceMetrics) rm FROM read_json(getvariable('data_dir') || '/metrics.jsonl', format='newline_delimited', maximum_object_size=134217728,
             columns={resourceMetrics: 'STRUCT(resource STRUCT(attributes JSON), scopeMetrics STRUCT(metrics JSON[])[])[]'})),
     s AS (SELECT rm.resource.attributes AS ra, unnest(rm.scopeMetrics) sm FROM r),
     m AS (SELECT ra, unnest(sm.metrics) mt FROM s WHERE true),
     d AS (SELECT ra, jstr(mt,'name') AS name, jstr(mt,'unit') AS unit, coalesce(jstr(mt,'histogram.aggregationTemporality')::INTEGER, 0) AS temporality,
                  unnest(from_json(json_extract(mt,'$.histogram.dataPoints'), '["JSON"]')) AS dp
           FROM m WHERE json_extract(mt,'$.histogram') IS NOT NULL)
SELECT jns(dp,'timeUnixNano') AS ts, name, unit, jstr(dp,'count')::BIGINT AS count, jstr(dp,'sum')::DOUBLE AS sum,
       jstr(dp,'min')::DOUBLE AS min, jstr(dp,'max')::DOUBLE AS max,
       from_json(json_extract(dp,'$.bucketCounts'), '["BIGINT"]') AS bucket_counts, from_json(json_extract(dp,'$.explicitBounds'), '["DOUBLE"]') AS bounds,
       temporality, attr_get(ra, 'service.name') AS service_name, attr_obj(ra) AS res, attr_obj(json_extract(dp,'$.attributes')) AS attrs
FROM d;
CREATE OR REPLACE VIEW sums AS
WITH r AS (SELECT unnest(resourceMetrics) rm FROM read_json(getvariable('data_dir') || '/metrics.jsonl', format='newline_delimited', maximum_object_size=134217728,
             columns={resourceMetrics: 'STRUCT(resource STRUCT(attributes JSON), scopeMetrics STRUCT(metrics JSON[])[])[]'})),
     s AS (SELECT rm.resource.attributes AS ra, unnest(rm.scopeMetrics) sm FROM r),
     m AS (SELECT ra, unnest(sm.metrics) mt FROM s),
     d AS (SELECT ra, jstr(mt,'name') AS name, jstr(mt,'unit') AS unit, coalesce(jstr(mt,'sum.isMonotonic')::BOOLEAN, false) AS is_monotonic,
                  coalesce(jstr(mt,'sum.aggregationTemporality')::INTEGER, 0) AS temporality,
                  unnest(from_json(json_extract(mt,'$.sum.dataPoints'), '["JSON"]')) AS dp
           FROM m WHERE json_extract(mt,'$.sum') IS NOT NULL)
SELECT jns(dp,'timeUnixNano') AS ts, name, unit, coalesce(jstr(dp,'asDouble'), jstr(dp,'asInt'))::DOUBLE AS value, is_monotonic, temporality,
       attr_get(ra, 'service.name') AS service_name, attr_obj(ra) AS res, attr_obj(json_extract(dp,'$.attributes')) AS attrs
FROM d;
CREATE OR REPLACE VIEW gauges AS
WITH r AS (SELECT unnest(resourceMetrics) rm FROM read_json(getvariable('data_dir') || '/metrics.jsonl', format='newline_delimited', maximum_object_size=134217728,
             columns={resourceMetrics: 'STRUCT(resource STRUCT(attributes JSON), scopeMetrics STRUCT(metrics JSON[])[])[]'})),
     s AS (SELECT rm.resource.attributes AS ra, unnest(rm.scopeMetrics) sm FROM r),
     m AS (SELECT ra, unnest(sm.metrics) mt FROM s),
     d AS (SELECT ra, jstr(mt,'name') AS name, jstr(mt,'unit') AS unit,
                  unnest(from_json(json_extract(mt,'$.gauge.dataPoints'), '["JSON"]')) AS dp
           FROM m WHERE json_extract(mt,'$.gauge') IS NOT NULL)
SELECT jns(dp,'timeUnixNano') AS ts, name, unit, coalesce(jstr(dp,'asDouble'), jstr(dp,'asInt'))::DOUBLE AS value,
       attr_get(ra, 'service.name') AS service_name, attr_obj(ra) AS res, attr_obj(json_extract(dp,'$.attributes')) AS attrs
FROM d;
