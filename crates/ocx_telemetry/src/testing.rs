// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Test-only builders the export and client tests share.

use std::collections::BTreeMap;
use std::io;
use std::net::SocketAddr;
use std::sync::mpsc;
use std::time::Duration;

use ocx_config::telemetry::{HeaderValue, TelemetryConfig};
use ocx_env::overrides::EnvLock;
use secrecy::SecretString;
use tokio::io::AsyncReadExt as _;
use tokio::net::TcpStream;
use url::Url;

use crate::destination::{Destination, DestinationFamily};

/// The value of the `authorization` header [`destination`] carries, for leak checks.
pub(crate) const SECRET_HEADER: &str = "hunter2-bearer-token";

/// A `[telemetry]` destination with two headers, one of them a credential.
pub(crate) fn destination(endpoint: &str, timeout: Duration) -> Destination {
    Destination {
        endpoint: Url::parse(endpoint).expect("literal URL"),
        headers: vec![
            ("authorization".to_owned(), SecretString::from(SECRET_HEADER)),
            ("x-team".to_owned(), SecretString::from("blue")),
        ],
        timeout,
        family: DestinationFamily::OcxConfig,
    }
}

/// A name lookup that never answers until the returned sender is dropped, the way a stuck
/// `getaddrinfo` does. Keep the sender alive for the length of the case.
pub(crate) fn stalled_lookup() -> (
    mpsc::Sender<()>,
    impl FnOnce(String, u16) -> io::Result<Vec<SocketAddr>> + Send + 'static,
) {
    let (release, hold) = mpsc::channel::<()>();
    (release, move |_, _| {
        let _ = hold.recv();
        Err(io::Error::other("released"))
    })
}

/// Reads one request off `stream`, head and body, and returns the head with its header names
/// lower-cased; `None` when the peer closes or fails before the whole request arrived.
pub(crate) async fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut received = Vec::new();
    let mut chunk = [0_u8; 4096];
    let mut needed = None;
    loop {
        let read = stream.read(&mut chunk).await.ok().filter(|read| *read > 0)?;
        received.extend_from_slice(&chunk[..read]);
        if needed.is_none()
            && let Some(end) = received.windows(4).position(|window| window == b"\r\n\r\n")
        {
            let head = String::from_utf8_lossy(&received[..end + 4]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length: ")?.trim().parse::<usize>().ok())
                .unwrap_or(0);
            needed = Some((end + 4 + length, head));
        }
        if let Some((total, head)) = &needed
            && received.len() >= *total
        {
            return Some(head.clone());
        }
    }
}

/// Every variable the gate and the destination read, so a case starts from a known-empty
/// environment instead of the developer's.
pub(crate) fn clear(env: &EnvLock) {
    env.hermetic("/");
    for var in [
        &ocx_env::OCX_TELEMETRY,
        &ocx_env::DO_NOT_TRACK,
        &ocx_env::OTEL_SDK_DISABLED,
        &ocx_env::OTEL_LOGS_EXPORTER,
        &ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT,
        &ocx_env::OTEL_EXPORTER_OTLP_LOGS_ENDPOINT,
        &ocx_env::OTEL_EXPORTER_OTLP_TIMEOUT,
        &ocx_env::OTEL_EXPORTER_OTLP_LOGS_TIMEOUT,
        &ocx_env::OTEL_EXPORTER_OTLP_PROTOCOL,
        &ocx_env::OTEL_EXPORTER_OTLP_LOGS_PROTOCOL,
    ] {
        env.remove(var);
    }
    for var in [
        &ocx_env::OCX_TELEMETRY_HEADERS,
        &ocx_env::OTEL_EXPORTER_OTLP_HEADERS,
        &ocx_env::OTEL_EXPORTER_OTLP_LOGS_HEADERS,
    ] {
        env.remove(var.declaration());
    }
}

/// A default section with `set` applied; `unusable` is private to `ocx_config`, so a struct
/// update cannot build one here.
pub(crate) fn section_with(set: impl FnOnce(&mut TelemetryConfig)) -> TelemetryConfig {
    let mut section = TelemetryConfig::default();
    set(&mut section);
    section
}

pub(crate) fn headers(pairs: &[(&str, &str)]) -> Option<BTreeMap<String, HeaderValue>> {
    Some(
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), HeaderValue::new(*value)))
            .collect(),
    )
}
