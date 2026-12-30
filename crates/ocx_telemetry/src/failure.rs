// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The classes an export fails with, shared by the client, the detached threads and the exporter.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use ocx_util::detached::DetachedError;

/// Why an export failed, as the one word the debug line carries.
///
/// A failure never carries `reqwest::Error` or a URL: both `Display` the endpoint, which may hold a
/// credential in its query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    /// Name lookup, connection or TLS failed, or the client could not be built.
    Connect,
    /// The deadline passed, in the endpoint lookup or in the request.
    Timeout,
    /// The collector answered with a status outside 2xx and 3xx.
    Status(u16),
    /// The collector answered with a redirect, which is never followed.
    Redirect,
    /// Every address the endpoint name resolved to is one an endpoint may never reach.
    Blocked,
    /// The request could not be assembled from the records or the destination's headers.
    Encode,
    /// The export task or a thread it runs work on panicked.
    Panic,
    /// A detached thread of the export could not be started.
    Thread,
    /// The payload line could not be written to stderr.
    Write,
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect => formatter.write_str("connect"),
            Self::Blocked => formatter.write_str("blocked"),
            Self::Timeout => formatter.write_str("timeout"),
            Self::Status(code) => write!(formatter, "status {code}"),
            Self::Redirect => formatter.write_str("redirect"),
            Self::Encode => formatter.write_str("encode"),
            Self::Panic => formatter.write_str("panic"),
            Self::Thread => formatter.write_str("thread"),
            Self::Write => formatter.write_str("write"),
        }
    }
}

impl From<DetachedError> for Failure {
    fn from(error: DetachedError) -> Self {
        match error {
            DetachedError::Thread { name, kind } => {
                tracing::debug!(target: "ocx_telemetry", ?kind, thread = name, "thread not started");
                Self::Thread
            }
            DetachedError::Panic => Self::Panic,
            DetachedError::Timeout => Self::Timeout,
        }
    }
}

/// Where the client leaves the failure class, because the exporter flattens every error it is
/// handed into a string.
#[derive(Debug, Clone, Default)]
pub(crate) struct FailureSlot(Arc<Mutex<Option<Failure>>>);

impl FailureSlot {
    pub(crate) fn record(&self, failure: Failure) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(failure);
    }

    /// The class the client recorded, if it recorded one.
    pub(crate) fn take(&self) -> Option<Failure> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}
