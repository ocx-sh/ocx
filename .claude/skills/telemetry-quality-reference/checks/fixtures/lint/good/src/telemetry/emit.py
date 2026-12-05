import time

ENV = "deployment.environment.name"
KEY = "com.example.pack.count"
ERROR_TYPES = {"timeout", "refused", "_OTHER"}


def run(tracer, meter, label, model, span, error_type):
    t0 = time.perf_counter()
    with tracer.start_as_current_span("pull"):
        span.set_attribute("com.example.pack.label", label)
    # A name a pinned semantic convention builds from low-cardinality attributes is allowed.
    with tracer.start_as_current_span(f"chat {model}"):
        pass
    d = time.perf_counter() - t0
    meter.create_histogram("latency", unit="s")
    span.set_attribute("error.type", error_type)
    return {"name": "pull", "kind": 1}, d
