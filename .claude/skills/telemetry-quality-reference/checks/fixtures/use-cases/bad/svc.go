tp.Shutdown(context.TODO())
sdktrace.TraceIDRatioBased(0.1)
http_server_duration_bucket
os.Getenv("OTEL_RESOURCE_ATTRIBUTES")
span.SetAttributes(attribute.String("db.statement", "SELECT * FROM u WHERE id=" + id))
span.set_attribute("db.query.text", f"SELECT {email}")
