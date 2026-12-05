package telemetry

import "time"

func elapsed(start int64) int64 {
	return time.Now().Unix() - start
}
