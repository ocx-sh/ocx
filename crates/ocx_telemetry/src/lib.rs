// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Usage export: the arming gate, destination selection, record builders and the one
//! OTLP/HTTP logs request a run sends.
//!
//! Nothing here builds an OpenTelemetry type, a client or a file until [`precheck`] armed the run
//! *and* [`select_destination`] chose a destination (`OCX_TELEMETRY=log` prints and chooses none).

mod ci;
mod client;
mod destination;
mod detached;
mod export;
mod failure;
mod gate;
mod identity;
pub mod keys;
#[cfg(test)]
mod log_capture;
mod payload;
mod resource;
#[cfg(test)]
mod testing;

pub use export::Slot;
pub use gate::{Decision, OffReason, Precheck, precheck, select_destination};
pub use payload::{CommandOutcome, CommandResult, PackageAction, PackageOutcome, PackageRecordInput, PackageRole};
pub use resource::ResourceInputs;
