// Kind: LIB (package telemetry, standard library only). Hand-built single-span OTLP/HTTP JSON sender for a
// CLI with no SDK. UNVERIFIED (2026-12-04): not compiled or run when written (no Go toolchain on the author's machine).
// The caller gates on consent and the kill switch first (TEL-USE-06, TEL-CFG-04); this file does not.
// URL per TEL-CFG-01, one deadline per call, no retry, every failure swallowed, body built by encoding/json (TEL-RUN-20).
package telemetry

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/url"
	"os"
	"strconv"
	"strings"
	"time"
)

// tracesURL: a per-signal endpoint is used as given (empty path becomes "/"); the generic one is a directory that gets v1/traces.
func tracesURL() string {
	if e := os.Getenv("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"); e != "" {
		if u, err := url.Parse(e); err == nil && u.Path == "" {
			u.Path = "/"
			return u.String()
		}
		return e
	}
	e := os.Getenv("OTEL_EXPORTER_OTLP_ENDPOINT")
	if e == "" {
		e = "http://localhost:4318"
	}
	return strings.TrimRight(e, "/") + "/v1/traces"
}

func rnd(n int) string { b := make([]byte, n); _, _ = rand.Read(b); return hex.EncodeToString(b) }

func attr(k, v string) map[string]any { return map[string]any{"key": k, "value": map[string]string{"stringValue": v}} }

// SendSpan posts one finished span. parentTraceID and parentSpanID are lowercase hex, or "" for a new root.
// It never returns an error and never waits past the 500 ms deadline.
func SendSpan(service, name string, start, end time.Time, failed bool, attrs map[string]string, parentTraceID, parentSpanID string) {
	defer func() { _ = recover() }()
	if parentTraceID == "" {
		parentTraceID, parentSpanID = rnd(16), ""
	}
	kv := []map[string]any{}
	for k, v := range attrs {
		kv = append(kv, attr(k, v))
	}
	code := 1
	if failed {
		code = 2
	}
	span := map[string]any{
		"traceId": parentTraceID, "spanId": rnd(8), "name": name, "kind": 1,
		"startTimeUnixNano": strconv.FormatInt(start.UnixNano(), 10), "endTimeUnixNano": strconv.FormatInt(end.UnixNano(), 10),
		"attributes": kv, "status": map[string]int{"code": code},
	}
	if parentSpanID != "" {
		span["parentSpanId"] = parentSpanID
	}
	body, err := json.Marshal(map[string]any{"resourceSpans": []any{map[string]any{
		"resource":   map[string]any{"attributes": []any{attr("service.name", service)}},
		"scopeSpans": []any{map[string]any{"scope": map[string]string{"name": service}, "spans": []any{span}}},
	}}})
	if err != nil {
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), 500*time.Millisecond)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, tracesURL(), bytes.NewReader(body))
	if err != nil {
		return
	}
	req.Header.Set("Content-Type", "application/json")
	for _, h := range strings.Split(os.Getenv("OTEL_EXPORTER_OTLP_HEADERS")+","+os.Getenv("OTEL_EXPORTER_OTLP_TRACES_HEADERS"), ",") {
		if k, v, ok := strings.Cut(h, "="); ok && strings.TrimSpace(k) != "" {
			req.Header.Set(strings.TrimSpace(k), strings.TrimSpace(v))
		}
	}
	// A redirect is not followed: it would resend the headers (credentials) to another host.
	c := &http.Client{CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	if resp, err := c.Do(req); err == nil {
		_ = resp.Body.Close()
	}
}
