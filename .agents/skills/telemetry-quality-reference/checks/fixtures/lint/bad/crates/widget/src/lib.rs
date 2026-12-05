// A library builds no Resource and sets no service.name.
pub fn init() {
    let _r = Resource::builder().with_service_name("widget").build();
}
