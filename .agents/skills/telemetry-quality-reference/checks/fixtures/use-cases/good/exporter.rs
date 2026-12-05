impl SpanExporter for MetaExporter {
    async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
        self.client.send(batch).with_subscriber(tracing::subscriber::NoSubscriber::default()).await
    }
}
