-- Canonical views over the DuckDB `otlp` community extension (TEL-QRY-04). Same view names and columns as views-json.sql.
-- Use it only on files of at most 100 MB (set the file exporter's rotation.max_megabytes to 64) and pin the DuckDB version
-- the extension is built for. Not part of the golden run: INSTALL needs the network, so the pinned run uses views-json.sql.
-- Set the directory first: SET VARIABLE data_dir = '/path/to/collector-output';
INSTALL otlp FROM community; LOAD otlp;
-- One literal key that contains dots, through a quoted path (the recipes read attributes with it, TEL-QRY-03).
CREATE OR REPLACE MACRO attr(j, k) AS json_extract_string(j, '$."' || k || '"');
-- spans_raw keeps retried deliveries; spans drops them (a retried batch repeats the same trace_id + span_id).
CREATE OR REPLACE VIEW spans_raw AS
SELECT trace_id, span_id, nullif(parent_span_id,'') AS parent_span_id, name, kind, status_code,
       start_time_unix_nano AS start_ts,
       start_time_unix_nano + to_microseconds(duration_time_unix_nano // 1000) AS end_ts,
       duration_time_unix_nano / 1e9 AS dur_s,
       service_name, resource_attributes::JSON AS res, span_attributes::JSON AS attrs, links_json::JSON AS links
FROM read_otlp_traces(getvariable('data_dir') || '/traces.jsonl');
CREATE OR REPLACE VIEW spans AS SELECT DISTINCT ON (trace_id, span_id) * FROM spans_raw;
CREATE OR REPLACE VIEW logs AS
SELECT time_unix_nano AS ts, event_name, body, nullif(trace_id,'') AS trace_id, service_name,
       resource_attributes::JSON AS res, log_attributes::JSON AS attrs
FROM read_otlp_logs(getvariable('data_dir') || '/logs.jsonl');
CREATE OR REPLACE VIEW hist AS
SELECT time_unix_nano AS ts, name, unit, count, sum, min, max, bucket_counts, explicit_bounds AS bounds,
       aggregation_temporality AS temporality, service_name, resource_attributes::JSON AS res, metric_attributes::JSON AS attrs
FROM read_otlp_metrics_histogram(getvariable('data_dir') || '/metrics.jsonl');
CREATE OR REPLACE VIEW sums AS
SELECT time_unix_nano AS ts, name, unit, coalesce(double_value, int_value::DOUBLE) AS value, is_monotonic,
       aggregation_temporality AS temporality, service_name, resource_attributes::JSON AS res, metric_attributes::JSON AS attrs
FROM read_otlp_metrics_sum(getvariable('data_dir') || '/metrics.jsonl');
