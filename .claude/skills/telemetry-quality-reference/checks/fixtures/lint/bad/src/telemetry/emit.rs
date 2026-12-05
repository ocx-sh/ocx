use std::time::SystemTime;

pub fn emit(tracer: &Tracer, digest: &str, machine_id: &str, start: SystemTime) {
    let _id = ("service.instance.id", machine_id);
    let _span = tracer.start(format!("pull {}", digest));
    let _d = SystemTime::now().duration_since(start);
}
