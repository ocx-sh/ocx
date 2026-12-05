package telemetry

import (
	"context"

	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

func record(ctx context.Context, tr trace.Tracer, speed float64) {
	_, phase := tr.Start(ctx, "fetch manifest")
	phase.End()
	trace.SpanFromContext(ctx).SetAttributes(attribute.Float64("transfer.speed", speed))
}
