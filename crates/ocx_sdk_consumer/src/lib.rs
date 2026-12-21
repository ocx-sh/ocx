// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The golden Rust SDK (`crates/ocx_sdkgen/tests/golden/rust/`) compiled the way a published SDK crate compiles
//! it: a private module and a glob re-export, so everything below sees only what a dependent crate sees.
//!
//! The doctests are the negative half of that check. Each names the error code it must fail with. Rustdoc checks
//! the code only on nightly, so each snippet was also compiled with `rustc` and emits exactly that code.

// The lint set of the downstream SDK crate (`ocx-sh/ocx-sdk-rust`, `Cargo.toml` `[workspace.lints]`) plus
// the measured extras (`clippy::pedantic`, `clippy::unimplemented`, `unreachable_pub`), as crate attributes:
// Bazel reads no Cargo `[lints]` table, and attributes bind cargo and Bazel alike. The golden may not
// suppress any of it at module level. Keep this list in step with the downstream manifest.
#![deny(unsafe_code)]
#![warn(
    unreachable_pub,
    clippy::pedantic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    clippy::unwrap_in_result,
    clippy::get_unwrap,
    clippy::dbg_macro,
    clippy::todo,
    clippy::unimplemented,
    clippy::mem_forget,
    clippy::string_slice,
    clippy::integer_division,
    clippy::await_holding_lock,
    clippy::await_holding_refcell_ref
)]

/// No struct literal of an argument struct, so a new optional argument is not a break.
///
/// ```compile_fail,E0451
/// use ocx_sdk_consumer::PackagePullArgs;
/// let _ = PackagePullArgs { platform: None, verify: None, packages: vec![] };
/// ```
#[cfg(doctest)]
struct ArgumentStructLiteral;

/// A choice setter takes the generated enum, never a string, so a misspelt value does not compile.
///
/// ```compile_fail,E0308
/// use ocx_sdk_consumer::EnvArgs;
/// let _ = EnvArgs::new().with_lazy_mode("never");
/// ```
#[cfg(doctest)]
struct AStringIsNotAChoiceValue;

/// No struct literal of a report, so a new report field is not a break.
///
/// ```compile_fail,E0639
/// use ocx_sdk_consumer::types::VersionData;
/// let _ = VersionData { version: String::new() };
/// ```
#[cfg(doctest)]
struct ReportStructLiteral;

/// No exhaustive match on `Error` without a wildcard, so a new variant is not a break.
///
/// ```compile_fail,E0004
/// use ocx_sdk_consumer::Error;
/// fn name(error: &Error) -> &'static str {
///     match error {
///         Error::BinaryNotFound => "binary not found",
///         Error::Spawn(_) => "spawn",
///         Error::Ocx(_) => "ocx",
///         Error::Exited { .. } => "exited",
///         Error::ContractMismatch { .. } => "contract mismatch",
///         Error::Unsupported { .. } => "unsupported",
///         Error::InvalidArgument { .. } => "invalid argument",
///         Error::Decode(_) => "decode",
///         Error::OutputTooLarge { .. } => "output too large",
///         Error::Cancelled => "cancelled",
///         Error::TimedOut { .. } => "timed out",
///     }
/// }
/// ```
#[cfg(doctest)]
struct ExhaustiveErrorMatch;

/// No exhaustive match on `Outcome` without a wildcard, so a new variant is not a break.
///
/// ```compile_fail,E0004
/// use ocx_sdk_consumer::Outcome;
/// fn succeeded(outcome: &Outcome<()>) -> bool {
///     match outcome {
///         Outcome::Success(_) => true,
///         Outcome::Failed { .. } => false,
///     }
/// }
/// ```
#[cfg(doctest)]
struct ExhaustiveOutcomeMatch;

/// One public path per item: `runtime` is crate-private, so `Ocx` is named at the root only.
///
/// ```compile_fail,E0603
/// use ocx_sdk_consumer::runtime::Ocx;
/// ```
#[cfg(doctest)]
struct NamedRuntimeModule;

/// One public path per item: `commands` is crate-private, so an argument struct is named at the root only.
///
/// ```compile_fail,E0603
/// use ocx_sdk_consumer::commands::GlobalOptions;
/// ```
#[cfg(doctest)]
struct NamedCommandsModule;

/// `wire::Argv` is not nameable from outside.
///
/// ```compile_fail,E0603
/// use ocx_sdk_consumer::wire::Argv;
/// ```
#[cfg(doctest)]
struct NamedArgv;

/// `Invocation`, the spawner's input, is not nameable from outside.
///
/// ```compile_fail,E0603
/// use ocx_sdk_consumer::wire::Invocation;
/// ```
#[cfg(doctest)]
struct NamedInvocation;

/// The `spawn` module is not nameable from outside.
///
/// ```compile_fail,E0603
/// use ocx_sdk_consumer::spawn::child_environment;
/// ```
#[cfg(doctest)]
struct NamedSpawn;

/// An argument struct's `push` is crate-private, so no caller writes argv by hand.
///
/// ```compile_fail,E0624
/// use ocx_sdk_consumer::VersionArgs;
/// VersionArgs::new().push(todo!());
/// ```
#[cfg(doctest)]
struct CalledPush;

/// `Ocx::call` is crate-private, so every call goes through a typed command method.
///
/// ```compile_fail,E0624
/// use ocx_sdk_consumer::Ocx;
/// fn run(ocx: &Ocx) {
///     let _ = ocx.call::<()>("version", "VersionData", Vec::new());
/// }
/// ```
#[cfg(doctest)]
struct CalledCall;

/// `Unknowns` is sealed: no caller implements it, so a new method is not a break.
///
/// ```compile_fail,E0277
/// use ocx_sdk_consumer::Unknowns;
/// struct Mine;
/// impl Unknowns for Mine {
///     fn collect_unknowns(&self, _pointer: &mut String, _out: &mut Vec<String>) {}
/// }
/// ```
#[cfg(doctest)]
struct ImplementedUnknowns;

/// `Decoded` is sealed through `Unknowns`: only the generated report types are one.
///
/// ```compile_fail,E0277
/// use ocx_sdk_consumer::contract::Decoded;
/// struct Mine;
/// impl Decoded for Mine {
///     fn to_value(&self) -> Result<serde_json::Value, serde_json::Error> {
///         Ok(serde_json::Value::Null)
///     }
///     fn unknowns(&self) -> Vec<String> {
///         Vec::new()
///     }
/// }
/// ```
#[cfg(doctest)]
struct ImplementedDecoded;

/// The other call methods are crate-private too: `call_outcome`, `call_empty`, `call_raw` and `call_passthrough`
/// take an argv no caller can build, and the typed command methods are the only way in.
///
/// ```compile_fail,E0624
/// use ocx_sdk_consumer::Ocx;
/// fn run(ocx: &Ocx) {
///     let _ = ocx.call_outcome::<()>("version", "VersionData", todo!());
/// }
/// ```
///
/// ```compile_fail,E0624
/// use ocx_sdk_consumer::Ocx;
/// fn run(ocx: &Ocx) {
///     let _ = ocx.call_empty("version", todo!());
/// }
/// ```
///
/// ```compile_fail,E0624
/// use ocx_sdk_consumer::Ocx;
/// fn run(ocx: &Ocx) {
///     let _ = ocx.call_raw("version", &[], todo!());
/// }
/// ```
///
/// ```compile_fail,E0624
/// use ocx_sdk_consumer::Ocx;
/// fn run(ocx: &Ocx) {
///     let _ = ocx.call_passthrough("exec", &[], todo!());
/// }
/// ```
#[cfg(doctest)]
struct CalledOtherCalls;

// The root `clippy.toml` (the one Bazel's clippy reads) bans `Command` for ocx itself; the downstream
// `clippy.toml` beside this crate does not, and the SDK is not ocx. This is the one name the two files disagree on.
#[allow(clippy::disallowed_types)]
#[path = "../../ocx_sdkgen/tests/golden/rust/lib.rs"]
mod generated;

pub use generated::*;
