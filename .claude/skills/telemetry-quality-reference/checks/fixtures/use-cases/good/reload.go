type Tracing struct{ mu sync.Mutex; provider *sdktrace.TracerProvider }

func (t *Tracing) reinitialize(tp *sdktrace.TracerProvider) {
	t.mu.Lock()
	t.provider = tp
	t.mu.Unlock()
}
