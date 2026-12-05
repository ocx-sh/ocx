export function emit(tracer: Tracer, digest: string, name: string, span: Span) {
  const t0 = performance.now();
  tracer.startSpan("pull");
  tracer.startSpan(`invoke_agent ${name}`);
  span.setAttribute("com.example.pack.digest", digest);
  return performance.now() - t0;
}
