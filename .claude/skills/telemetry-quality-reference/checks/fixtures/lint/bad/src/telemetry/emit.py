import time
from datetime import datetime

STABILITY = "OTEL_SEMCONV_STABILITY_OPT_IN"
OLD_METHOD = "http.method"
ENV = "deployment.environment"
KEY = "example.pack.count"


def run(tracer, meter, label, code, span):
    t0 = time.time()
    with tracer.start_as_current_span(f"pull {label}"):
        span.record_exception(code)
    d = time.time() - t0
    stamp = datetime.now()
    meter.create_histogram("latency", unit="ms")
    span.set_attribute("error.type", f"E_{code}")
    span.set_attribute("error.message", str(code))
    span.set_attribute("duration_ms", d)
    return {"name": label, "kind": 1}, stamp
