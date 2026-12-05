use std::time::Instant;

pub fn emit(tracer: &Tracer, digest: &str, start: Instant) {
    let _id = ("service.instance.id", Uuid::new_v4().to_string());
    let mut span = tracer.start("pull");
    span.set_attribute("com.example.pack.digest", digest);
    let _d = start.elapsed();
}
