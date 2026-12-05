fn main() {
    // A short-lived binary keeps no in-process metric pipeline.
    let _provider = SdkMeterProvider::builder().build();
}
