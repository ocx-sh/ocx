// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The golden Rust SDK (`crates/ocx_sdkgen/tests/golden/rust/`) compiled the way a published SDK crate compiles
//! it: a private module and a glob re-export, so everything below sees only what a dependent crate sees.
//!
//! The doctests here are the negative half of that check. Each one names the error code it must fail with, so a
//! typo cannot make it pass for the wrong reason.
//!
//! An argument struct has private fields; a caller builds it with `new` and the `with_*` setters.
//!
//! ```compile_fail,E0451
//! // Proves: no struct literal of an argument struct, so a new optional argument is not a break.
//! use ocx_sdk_consumer::PackagePullArgs;
//! let _ = PackagePullArgs { platform: None, verify: false, no_verify: false, packages: vec![] };
//! ```
//!
//! A report is `#[non_exhaustive]`: a caller reads its fields and never builds one.
//!
//! ```compile_fail,E0639
//! // Proves: no struct literal of a report, so a new report field is not a break.
//! use ocx_sdk_consumer::types::VersionData;
//! let _ = VersionData { version: String::new() };
//! ```
//!
//! `Error` is `#[non_exhaustive]` as well, so a match on it needs a wildcard.
//!
//! ```compile_fail,E0004
//! // Proves: an exhaustive match on `Error` without a wildcard is refused, so a new variant is not a break.
//! use ocx_sdk_consumer::Error;
//! fn name(error: &Error) -> &'static str {
//!     match error {
//!         Error::BinaryNotFound => "binary not found",
//!         Error::Spawn(_) => "spawn",
//!         Error::Ocx(_) => "ocx",
//!         Error::Exited { .. } => "exited",
//!         Error::ContractMismatch { .. } => "contract mismatch",
//!         Error::Unsupported { .. } => "unsupported",
//!         Error::InvalidArgument { .. } => "invalid argument",
//!         Error::Decode(_) => "decode",
//!         Error::OutputTooLarge => "output too large",
//!         Error::Cancelled => "cancelled",
//!         Error::TimedOut { .. } => "timed out",
//!     }
//! }
//! ```
//!
//! The wire builder and the spawner are crate-private.
//!
//! ```compile_fail,E0603
//! // Proves: `wire::Argv` is not nameable from outside.
//! use ocx_sdk_consumer::wire::Argv;
//! ```
//!
//! ```compile_fail,E0603
//! // Proves: `Invocation`, the spawner's input, is not nameable from outside.
//! use ocx_sdk_consumer::wire::Invocation;
//! ```
//!
//! ```compile_fail,E0603
//! // Proves: the `spawn` module is not nameable from outside.
//! use ocx_sdk_consumer::spawn::child_environment;
//! ```
//!
//! ```compile_fail,E0624
//! // Proves: an argument struct's `push` is crate-private, so no caller writes argv by hand.
//! use ocx_sdk_consumer::VersionArgs;
//! VersionArgs::new().push(todo!());
//! ```
//!
//! ```compile_fail,E0624
//! // Proves: `Ocx::call` is crate-private, so every call goes through a typed command method.
//! use ocx_sdk_consumer::Ocx;
//! fn run(ocx: &Ocx) {
//!     let _ = ocx.call::<()>("version", "VersionData", Vec::new());
//! }
//! ```

// The root `clippy.toml` (the one Bazel's clippy reads) bans `Command` for ocx itself; the downstream
// `clippy.toml` beside this crate does not, and the SDK is not ocx. The blocking `sleep` of the spawner's
// grace wait is the downstream ban; the lint-clean emit (E1.7) moves it onto the item and drops the second name.
#[allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "../../ocx_sdkgen/tests/golden/rust/lib.rs"]
mod generated;

pub use generated::*;
