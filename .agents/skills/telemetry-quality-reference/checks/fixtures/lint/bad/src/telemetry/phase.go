package telemetry

import (
	"fmt"
	"time"

	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

func record(span trace.Span, t time.Time, speed float64) {
	span.SetAttributes(attribute.Float64("manifest_seconds", time.Since(t).Seconds()))
	span.SetAttributes(attribute.String("transfer_speed", fmt.Sprintf("%.2fMB/s", speed)))
}
