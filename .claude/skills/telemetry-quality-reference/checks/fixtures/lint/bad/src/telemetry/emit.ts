export function emit(tracer: Tracer, digest: string, span: Span) {
  const t0 = Date.now();
  tracer.startSpan(`pull ${digest}`);
  span.addEvent("retry");
  const d = Date.now() - t0;
  return { d, at: new Date().toLocaleString() };
}
