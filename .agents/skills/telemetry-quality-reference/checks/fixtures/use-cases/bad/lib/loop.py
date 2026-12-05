for item in items:
    with tracer.start_as_current_span("x"):
        pass
