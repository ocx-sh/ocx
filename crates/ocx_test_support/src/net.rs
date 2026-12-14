// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Loopback servers that fail a request in one specific way.

use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Binds a loopback listener that accepts every connection and drops it unanswered.
///
/// A request to it fails after a successful connect: the connection was established, then closed on the client.
pub async fn serve_hangup() -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a hang-up listener");
    let addr = listener.local_addr().expect("local address");
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            drop(stream);
        }
    });
    addr
}

/// Binds a loopback listener that answers every connection with `response`, verbatim.
///
/// Each connection is read once (the request is discarded), then the response is written and the
/// stream closed.
pub async fn serve_canned(response: &'static [u8]) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a canned-response listener");
    let addr = listener.local_addr().expect("local address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf).await;
            let _ = stream.write_all(response).await;
        }
    });
    addr
}

/// Binds a loopback listener that reads the start of each request, then resets the connection (`RST`, not `FIN`).
///
/// Returns the address and the request line of every connection it reset, in order, so a test can count attempts.
pub async fn serve_reset() -> (SocketAddr, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a reset listener");
    let addr = listener.local_addr().expect("local address");
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = std::sync::Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let read = stream.read(&mut buf).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..read]);
            log.lock()
                .expect("request log")
                .push(head.lines().next().unwrap_or_default().to_owned());
            // Zero linger turns the close into a reset; the deprecation warns about a blocking drop, which zero avoids.
            #[allow(deprecated)]
            let _ = stream.set_linger(Some(std::time::Duration::ZERO));
            drop(stream);
        }
    });
    (addr, seen)
}
