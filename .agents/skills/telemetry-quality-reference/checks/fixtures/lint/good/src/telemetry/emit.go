package telemetry

import "time"

func elapsed(start time.Time) time.Duration {
	return time.Since(start)
}
