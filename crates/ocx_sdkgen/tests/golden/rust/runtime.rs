// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The client: [`Ocx`] resolves the binary once, refuses a command whose contract version differs from the one this
//! SDK was generated for before it spawns anything, and decodes what the process printed.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::commands::GlobalOptions;
use super::contract;
use super::env;
use super::spawn;
use super::types::{ContractVersions, ErrorDocument, ExitCode, VersionData};
use super::wire::Argv;

/// Why a call failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// No `ocx` binary was found: the pin names none and none is on `PATH`.
    BinaryNotFound,
    /// The process could not be started, waited on or its binary resolved, or its output stayed open after it exited.
    Spawn(std::io::Error),
    /// `ocx` failed and printed an error document: typed exit code, category and detail.
    Ocx(Box<ErrorDocument>),
    /// `ocx` failed without an error document, or a signal ended it.
    #[non_exhaustive]
    Exited {
        status: Option<i32>,
        stderr: String,
        /// The words of the command that failed, as `ErrorDocument::command` spells them (`"package push"`).
        command: &'static str,
    },
    /// The contract version of `subject` differs from the one this SDK was generated for.
    #[non_exhaustive]
    ContractMismatch { subject: String, expected: u32, found: u32 },
    /// The binary predates the machine-interface contract.
    #[non_exhaustive]
    Unsupported { found: String, minimum: &'static str },
    /// An argument was refused before spawning.
    #[non_exhaustive]
    InvalidArgument { arg: &'static str, reason: &'static str },
    /// The output is not the document the contract describes.
    Decode(serde_json::Error),
    /// Stdout or stderr passed its limit; the process was killed.
    #[non_exhaustive]
    OutputTooLarge {
        /// `"stdout"` or `"stderr"`.
        stream: &'static str,
        /// The limit that was passed, in bytes: [`Limits::max_stdout`] or [`Limits::max_stderr`].
        limit: usize,
    },
    /// The call was cancelled; the process was interrupted, then killed when it did not exit within the grace period.
    Cancelled,
    /// The call ran past [`Limits::timeout`]; the process was interrupted, then killed when it did not exit within
    /// the grace period.
    #[non_exhaustive]
    TimedOut {
        timeout: Duration,
        /// The words of the command that ran past the deadline, as [`Error::Exited`] spells them.
        command: &'static str,
    },
}

/// How much of a failed command's stderr [`Error`]'s `Display` shows; the field keeps all of it.
const STDERR_SHOWN: usize = 2000;

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BinaryNotFound => write!(
                formatter,
                "no ocx binary found in OCX_BINARY_PIN or on PATH; set OCX_BINARY_PIN to the binary or put ocx on PATH"
            ),
            Self::Spawn(error) => write!(formatter, "cannot run ocx: {error}"),
            Self::Ocx(document) => write!(formatter, "ocx failed: {}", document.error.message),
            Self::Exited {
                status,
                stderr,
                command,
            } => {
                match status {
                    Some(status) => write!(formatter, "ocx {command} exited with status {status}")?,
                    None => write!(formatter, "ocx {command} was ended by a signal")?,
                }
                let cut = stderr_cut(stderr);
                let shown = stderr.get(..cut).unwrap_or(stderr).trim_end();
                if shown.is_empty() {
                    write!(
                        formatter,
                        " and printed no error document or stderr; run it by hand to see why"
                    )
                } else if cut < stderr.len() {
                    write!(
                        formatter,
                        " and printed no error document; stderr: {shown} (cut, {} bytes in all)",
                        stderr.len()
                    )
                } else {
                    write!(formatter, " and printed no error document; stderr: {shown}")
                }
            }
            Self::ContractMismatch {
                subject,
                expected,
                found,
            } => write!(
                formatter,
                "{subject} is at contract version {found}, this SDK expects {expected}; \
                 update ocx or the SDK so the two agree"
            ),
            Self::Unsupported { found, minimum } => {
                write!(
                    formatter,
                    "`ocx version` reports ocx {found}, which predates the contract that starts at {minimum}; \
                     update ocx to {minimum} or later"
                )
            }
            Self::InvalidArgument { arg, reason } => {
                write!(formatter, "argument `{arg}` refused before ocx ran: {reason}")
            }
            Self::Decode(error) => write!(
                formatter,
                "ocx printed output the contract does not describe: {error}; update ocx or the SDK"
            ),
            Self::OutputTooLarge { stream, limit } => write!(
                formatter,
                "ocx {stream} passed the limit of {limit} bytes and the process was killed; \
                 raise `Limits::max_{stream}` or narrow the command"
            ),
            Self::Cancelled => write!(formatter, "the call was cancelled and the ocx process was ended"),
            Self::TimedOut { timeout, command } => write!(
                formatter,
                "ocx {command} did not finish within {timeout:?} and was ended; \
                 raise `Limits::timeout` or find out why it is slow"
            ),
        }
    }
}

/// The byte offset where `stderr` is cut for display: [`STDERR_SHOWN`], moved back to a character boundary.
fn stderr_cut(stderr: &str) -> usize {
    (0..=STDERR_SHOWN.min(stderr.len()))
        .rev()
        .find(|end| stderr.is_char_boundary(*end))
        .unwrap_or(0)
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn(error) => Some(error),
            Self::Decode(error) => Some(error),
            _ => None,
        }
    }
}

/// What a command that can print a report and still fail returns.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Outcome<R> {
    Success(R),
    /// A report on stdout and a non-zero exit.
    #[non_exhaustive]
    Failed {
        report: R,
        exit_code: ExitCode,
    },
}

/// What a command returns when its stdout is not one report: the child's own output, or one of several documents.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Raw {
    /// For a command that runs another program (`exec`, `launcher exec`), that program's exit unless ocx refused
    /// the run with an error document.
    pub exit_code: ExitCode,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The words of the command that ran, as `contract::COMMANDS` spells them.
    pub command: &'static str,
}

impl Raw {
    /// Decodes stdout as the report root `root`, checking its `schema_version` first.
    ///
    /// # Errors
    ///
    /// [`Error::ContractMismatch`] on another `schema_version`, [`Error::Decode`] when stdout is not that report.
    pub fn decode<R: DeserializeOwned>(&self, root: &'static str) -> Result<R, Error> {
        decode_report(root, &self.stdout)
    }

    /// Reads the run as a command that can print a report and still fail: a report and exit 0 is
    /// [`Outcome::Success`], a report and a non-zero exit [`Outcome::Failed`], and anything else is the error the
    /// failure stands for.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] for an error document, [`Error::Exited`] for a failure that printed nothing the contract
    /// describes, [`Error::ContractMismatch`] and [`Error::Decode`] as for [`Raw::decode`].
    pub fn into_outcome<R: DeserializeOwned>(self, root: &'static str) -> Result<Outcome<R>, Error> {
        if self.exit_code.is_success() {
            return decode_report(root, &self.stdout).map(Outcome::Success);
        }
        if parse_error_document(&self.stdout)?.is_none() && !self.stdout.is_empty() {
            let report = decode_report(root, &self.stdout)?;
            return Ok(Outcome::Failed {
                report,
                exit_code: self.exit_code,
            });
        }
        Err(failure(&self))
    }
}

/// How much output a call may collect before its process is killed, how long it may run, and how long a cancelled or
/// timed-out one may wind down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    pub max_stdout: usize,
    pub max_stderr: usize,
    /// How long a cancelled or timed-out process has to exit after the interrupt before it is killed, and how long its
    /// output may stay open once it has exited. Windows has no interrupt to send, so a process there is killed at
    /// once.
    pub cancel_grace: Duration,
    /// How long one call may run, from the process start, before it is ended and the call returns
    /// [`Error::TimedOut`]; each attempt of a retried call has its own. `None`, the default, sets no deadline.
    pub timeout: Option<Duration>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_stdout: 64 * 1024 * 1024,
            max_stderr: 4 * 1024 * 1024,
            cancel_grace: Duration::from_secs(5),
            timeout: None,
        }
    }
}

/// Ends the calls it is attached to: a running process is interrupted, killed when it outlasts
/// [`Limits::cancel_grace`] together with the processes it started, and the call returns [`Error::Cancelled`].
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What the running binary reports about itself.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Handshake {
    pub version: String,
    pub contract: ContractVersions,
}

/// What [`Ocx::with_stderr_handler`] installs.
///
/// Asserted unwind safe so that [`Ocx`] stays so: the SDK only calls the handler and keeps no state of its own in it.
type StderrHandler = Arc<AssertUnwindSafe<Box<dyn Fn(&'static str, &[u8]) + Send + Sync>>>;

/// One `ocx` binary and how to run it.
#[derive(Clone)]
pub struct Ocx {
    binary: PathBuf,
    globals: GlobalOptions,
    /// The caller's variables; one without a value is removed from what the child inherits.
    environment: Vec<(OsString, Option<OsString>)>,
    /// Names in `environment` whose value `Debug` hides, whatever the name is.
    redacted: BTreeSet<OsString>,
    limits: Limits,
    cancel: Option<CancelToken>,
    stderr_handler: Option<StderrHandler>,
    handshake: OnceLock<Handshake>,
}

impl std::fmt::Debug for Ocx {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let environment: Vec<_> = self
            .environment
            .iter()
            .map(|(key, value)| {
                let secret = self.redacted.contains(key) || key.to_str().is_some_and(env::is_secret);
                let shown = match value {
                    None => OsString::from("<removed>"),
                    Some(_) if secret => OsString::from("<redacted>"),
                    Some(value) => value.clone(),
                };
                (key, shown)
            })
            .collect();
        formatter
            .debug_struct("Ocx")
            .field("binary", &self.binary)
            .field("globals", &self.globals)
            .field("environment", &environment)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl Ocx {
    /// Uses the binary at `binary`, resolved to an absolute path now so a later `PATH` change cannot swap it.
    ///
    /// # Errors
    ///
    /// [`Error::Spawn`] when the path cannot be resolved or names no file.
    pub fn new(binary: impl Into<PathBuf>) -> Result<Self, Error> {
        let binary = std::path::absolute(binary.into()).map_err(Error::Spawn)?;
        if !binary.metadata().map_err(Error::Spawn)?.is_file() {
            return Err(Error::Spawn(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "the ocx binary is not a file",
            )));
        }
        Ok(Self {
            binary,
            globals: GlobalOptions::default(),
            environment: Vec::new(),
            redacted: BTreeSet::new(),
            limits: Limits::default(),
            cancel: None,
            stderr_handler: None,
            handshake: OnceLock::new(),
        })
    }

    /// Finds the binary: `OCX_BINARY_PIN` first, then the first `ocx` on `PATH` (`ocx.exe` on Windows).
    ///
    /// # Errors
    ///
    /// [`Error::BinaryNotFound`] when neither names a file.
    pub fn discover() -> Result<Self, Error> {
        let name = if cfg!(windows) { "ocx.exe" } else { "ocx" };
        locate(&spawn::parent_environment(), name).and_then(Self::new)
    }

    /// Sets a variable in every child's environment, replacing an inherited one of the same name. A later call for
    /// the same name replaces the value and clears [`Ocx::with_secret_env`]'s mark.
    ///
    /// `Debug` hides the value only when `key` is a secret variable `ocx` declares; use [`Ocx::with_secret_env`] for
    /// a secret under any other name.
    #[must_use]
    pub fn with_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.set_env(key.into(), Some(value.into()), false);
        self
    }

    /// Sets a variable like [`Ocx::with_env`] and marks it secret: `Debug` prints its name and `<redacted>`, whatever
    /// the name is, and the child still gets the real value. A later `with_env` for the same name clears the mark.
    #[must_use]
    pub fn with_secret_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.set_env(key.into(), Some(value.into()), true);
        self
    }

    /// Removes a variable from what every child inherits, such as a credential of this process that `ocx` must not
    /// use. The last call for a name wins, so a later [`Ocx::with_env`] sets it again. On Windows the name matches in
    /// any letter case.
    ///
    /// `OCX_BINARY_PIN` cannot be removed: every child gets the path of the binary this client runs.
    #[must_use]
    pub fn without_env(mut self, key: impl Into<OsString>) -> Self {
        self.set_env(key.into(), None, false);
        self
    }

    /// One entry per name: the last write wins, value and mark together.
    fn set_env(&mut self, key: OsString, value: Option<OsString>, secret: bool) {
        self.environment.retain(|(existing, _)| *existing != key);
        if secret {
            self.redacted.insert(key.clone());
        } else {
            self.redacted.remove(&key);
        }
        self.environment.push((key, value));
    }

    /// The options placed before every command.
    #[must_use]
    pub fn with_globals(mut self, globals: GlobalOptions) -> Self {
        self.globals = globals;
        self
    }

    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Ends every call of this client when `cancel` fires.
    #[must_use]
    pub fn with_cancel(mut self, cancel: CancelToken) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Calls `handler` with the command's words and everything it wrote to stderr, once for each process that exits
    /// after writing some, whatever its exit code. This is how to see the warnings of a command that succeeded: its
    /// report does not carry them.
    ///
    /// The handler runs on the calling thread, before the call returns. The version check before the first command is
    /// a process too, reported as `version`. A call that was cancelled, timed out or passed an output limit reports
    /// nothing. The bytes are the child's own, so treat them like any log: nothing in them is redacted.
    #[must_use]
    pub fn with_stderr_handler(mut self, handler: impl Fn(&'static str, &[u8]) + Send + Sync + 'static) -> Self {
        self.stderr_handler = Some(Arc::new(AssertUnwindSafe(Box::new(handler))));
        self
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }

    /// Asks the binary for its version and contract (`ocx --format json version`); the answer is kept, so every
    /// command after the first reuses it.
    ///
    /// # Errors
    ///
    /// [`Error::Unsupported`] when the binary predates the contract, and the errors of running it.
    pub fn handshake(&self) -> Result<Handshake, Error> {
        if let Some(handshake) = self.handshake.get() {
            return Ok(handshake.clone());
        }
        let fetched = self.fetch_handshake()?;
        Ok(self.handshake.get_or_init(|| fetched).clone())
    }

    fn fetch_handshake(&self) -> Result<Handshake, Error> {
        let mut argv = Argv::new();
        argv.word("--format=json");
        argv.word("version");
        let done = self.execute("version", argv, false)?;
        if !done.exit_code.is_success() {
            return Err(failure(&done));
        }
        let document: Value = serde_json::from_slice(&done.stdout).map_err(Error::Decode)?;
        let version = document
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        if document.get("contract").is_none() {
            return Err(Error::Unsupported {
                found: version,
                minimum: contract::MINIMUM_OCX,
            });
        }
        check_version(
            "report `VersionData` of command `version`",
            contract::report_version("VersionData"),
            &document,
        )?;
        let report: VersionData = serde_json::from_value(document).map_err(Error::Decode)?;
        Ok(Handshake {
            version: report.version,
            contract: report.contract,
        })
    }

    /// The argv head of every command: the JSON format, the global options and the command's words.
    pub(crate) fn argv(&self, words: &[&str]) -> Argv {
        let mut argv = Argv::new();
        argv.word("--format=json");
        self.globals.push(&mut argv);
        for word in words {
            argv.word(word);
        }
        argv
    }

    /// Refuses a command before it runs when the binary's contract version of the command, of an output root or of
    /// the error document is not the one this SDK was generated for.
    fn verify(&self, command: &'static str, roots: &[&'static str]) -> Result<(), Error> {
        let handshake = self.handshake()?;
        let versions = &handshake.contract;
        expect_version(
            &format!("the error document of command `{command}`"),
            contract::ERRORS,
            Some(versions.errors),
        )?;
        let found = versions.commands.get(command).copied();
        expect_version(
            &format!("command `{command}`"),
            contract::command_version(command),
            found,
        )?;
        for root in roots {
            let found = versions.reports.get(*root).copied();
            expect_version(
                &format!("report `{root}` of command `{command}`"),
                contract::report_version(root),
                found,
            )?;
        }
        Ok(())
    }

    fn execute(&self, command: &'static str, argv: Argv, passthrough: bool) -> Result<Raw, Error> {
        let invocation = argv.finish()?;
        let environment = spawn::child_environment(spawn::parent_environment(), &self.environment, &self.binary);
        let output = spawn::run(
            command,
            &self.binary,
            &invocation,
            environment,
            &self.limits,
            self.cancel.as_ref(),
            passthrough,
        )?;
        if let Some(handler) = &self.stderr_handler
            && !output.stderr.is_empty()
        {
            handler(command, &output.stderr);
        }
        let Some(status) = output.status else {
            return Err(Error::Exited {
                status: None,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                command,
            });
        };
        Ok(Raw {
            exit_code: ExitCode::from_value(i64::from(status)),
            stdout: output.stdout,
            stderr: output.stderr,
            command,
        })
    }

    /// A command that prints one report and exits 0.
    pub(crate) fn call<R: DeserializeOwned>(
        &self,
        command: &'static str,
        root: &'static str,
        argv: Argv,
    ) -> Result<R, Error> {
        self.verify(command, &[root])?;
        let done = self.execute(command, argv, false)?;
        if done.exit_code.is_success() {
            decode_report(root, &done.stdout)
        } else {
            Err(failure(&done))
        }
    }

    /// A command that can print a report and still exit non-zero.
    pub(crate) fn call_outcome<R: DeserializeOwned>(
        &self,
        command: &'static str,
        root: &'static str,
        argv: Argv,
    ) -> Result<Outcome<R>, Error> {
        self.verify(command, &[root])?;
        self.execute(command, argv, false)?.into_outcome(root)
    }

    /// A command that prints nothing on success.
    pub(crate) fn call_empty(&self, command: &'static str, argv: Argv) -> Result<(), Error> {
        self.verify(command, &[])?;
        let done = self.execute(command, argv, false)?;
        if done.exit_code.is_success() {
            Ok(())
        } else {
            Err(failure(&done))
        }
    }

    /// A command whose stdout the caller interprets. A non-zero exit is an error unless stdout is one of `roots`,
    /// which [`Raw::into_outcome`] then reads as a failed outcome. That check reads only the `schema_version`, not
    /// which root stdout is: the caller's decode settles that.
    pub(crate) fn call_raw(&self, command: &'static str, roots: &[&'static str], argv: Argv) -> Result<Raw, Error> {
        self.verify(command, roots)?;
        let done = self.execute(command, argv, false)?;
        if done.exit_code.is_success() {
            return Ok(done);
        }
        let reported = parse_error_document(&done.stdout)?.is_none()
            && roots
                .iter()
                .any(|root| decode_report::<Value>(root, &done.stdout).is_ok());
        if reported { Ok(done) } else { Err(failure(&done)) }
    }

    /// A command that can run another program, which then owns stdout and the exit: any exit is returned as
    /// [`Raw::exit_code`], except stdout that strictly decodes as ocx's error document for this `command`.
    pub(crate) fn call_passthrough(
        &self,
        command: &'static str,
        roots: &[&'static str],
        argv: Argv,
    ) -> Result<Raw, Error> {
        self.verify(command, roots)?;
        let done = self.execute(command, argv, true)?;
        if !done.exit_code.is_success()
            && let Some(document) = own_error_document(command, &done.stdout)
        {
            return Err(Error::Ocx(Box::new(document)));
        }
        Ok(done)
    }
}

/// The error document `stdout` is for `command`; `None` for anything else, which a child may print.
fn own_error_document(command: &str, stdout: &[u8]) -> Option<ErrorDocument> {
    let document: Value = serde_json::from_slice(stdout).ok()?;
    check_version("the error document", contract::ERRORS, &document).ok()?;
    let document: ErrorDocument = serde_json::from_value(document).ok()?;
    (document.command == command).then_some(document)
}

/// The error a non-zero exit becomes: the error document when stdout is one, the bare exit otherwise.
fn failure(done: &Raw) -> Error {
    match parse_error_document(&done.stdout) {
        Ok(Some(document)) => Error::Ocx(Box::new(document)),
        Ok(None) => Error::Exited {
            status: i32::try_from(done.exit_code.value()).ok(),
            stderr: String::from_utf8_lossy(&done.stderr).into_owned(),
            command: done.command,
        },
        Err(error) => error,
    }
}

/// `Ok(None)` when `stdout` is not an error document at all.
fn parse_error_document(stdout: &[u8]) -> Result<Option<ErrorDocument>, Error> {
    let Ok(document) = serde_json::from_slice::<Value>(stdout) else {
        return Ok(None);
    };
    if !["command", "exit_code", "error"]
        .iter()
        .all(|key| document.get(key).is_some())
    {
        return Ok(None);
    }
    check_version("the error document", contract::ERRORS, &document)?;
    serde_json::from_value(document).map(Some).map_err(Error::Decode)
}

/// Decodes `stdout` as the report root `root`, after its `schema_version` matches the generated one.
pub(crate) fn decode_report<R: DeserializeOwned>(root: &'static str, stdout: &[u8]) -> Result<R, Error> {
    let document: Value = serde_json::from_slice(stdout).map_err(Error::Decode)?;
    check_version(&format!("report `{root}`"), contract::report_version(root), &document)?;
    serde_json::from_value(document).map_err(Error::Decode)
}

/// Refuses `document` when its `schema_version` is not `expected`.
pub(crate) fn check_version(subject: &str, expected: u32, document: &Value) -> Result<(), Error> {
    expect_version(
        subject,
        expected,
        document.get("schema_version").and_then(Value::as_i64),
    )
}

fn expect_version(subject: &str, expected: u32, found: Option<i64>) -> Result<(), Error> {
    if found == Some(i64::from(expected)) {
        return Ok(());
    }
    Err(Error::ContractMismatch {
        subject: subject.to_owned(),
        expected,
        found: found.and_then(|found| u32::try_from(found).ok()).unwrap_or(0),
    })
}

/// The binary `environment` names: the file `OCX_BINARY_PIN` holds, else the first `executable` on an absolute `PATH`
/// entry. Only the exact file name is looked for, so `ocx.exe` on Windows never matches a bare `ocx`.
///
/// # Errors
///
/// [`Error::BinaryNotFound`] when neither names a file.
pub(crate) fn locate(environment: &[(OsString, OsString)], executable: &str) -> Result<PathBuf, Error> {
    let lookup = |name: &str| {
        environment
            .iter()
            .find(|(key, _)| key.to_str().is_some_and(|key| key.eq_ignore_ascii_case(name)))
            .map(|(_, value)| value.clone())
    };
    if let Some(pin) = lookup("OCX_BINARY_PIN").filter(|pin| !pin.is_empty()) {
        return Ok(PathBuf::from(pin));
    }
    let path = lookup("PATH").ok_or(Error::BinaryNotFound)?;
    // An empty or relative entry means the current directory, where a planted `ocx` would be run in place of the
    // real one.
    std::env::split_paths(&path)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(executable))
        .find(|candidate| candidate.is_file())
        .ok_or(Error::BinaryNotFound)
}
