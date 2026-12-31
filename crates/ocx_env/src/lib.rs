// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The environment registry: every variable OCX reads, declared once, and the one seam that reads them.
//!
//! A declaration is a `static` emitted by [`env_vars!`]; a read is a method on it. Names that come from
//! data rather than from code read through [`dynamic`].

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

mod boolean;
mod left_out;
#[cfg(any(test, feature = "__testing"))]
pub mod overrides;
mod reference;
mod retired;
#[cfg(test)]
mod tests;
mod vars;

pub use boolean::{BooleanString, BooleanStringError};
pub use left_out::LeftOut;
pub use reference::{MAX_REFERENCED_SECRET_BYTES, ReferenceError, SecretReference};
pub use retired::{Change, RETIRED, Release, Replacement, Retired, Status, retired_hits};
pub use vars::*;

/// One declared environment variable.
#[derive(Debug)]
pub struct EnvVar {
    /// The literal name, or a pattern with exactly one `{SLOT}` placeholder (`OCX_AUTH_{REGISTRY}_TOKEN`).
    pub name: &'static str,
    /// The declaration's doc comment, one line per `///` line; the first line is the summary.
    pub doc: &'static str,
    pub value: EnvValue,
    pub on_invalid: OnInvalid,
    pub visibility: Visibility,
    /// Never formatted and never named with its value; read only through [`SecretVar`].
    pub secret: bool,
    /// The value may be `file://<path>`, `env://<NAME>` or `plain://<text>`; read only through [`SecretVar`] or [`ReferenceVar`].
    pub accepts_reference: bool,
    /// How the variable reaches a child process.
    pub propagation: Propagation,
    pub reader: Reader,
}

/// The value grammar a variable accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvValue {
    Bool,
    /// Unset, true or false — three answers, so it is never read through [`EnvVar::bool_or`].
    TriBool,
    String,
    Integer,
    Path,
    PathList,
    /// A path, or inline PEM text when the value contains `-----BEGIN`.
    PathOrPem,
    /// A comma-separated list of `host[:port]` authorities.
    HostList,
    Choice(&'static [&'static str]),
    Json,
}

/// What a value outside the variable's grammar does. Every row says it: a row that is silent does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnInvalid {
    /// Falls back to the reader's default, or no text is outside the grammar (a path, free text). What such a
    /// text names can still be refused by its reader, with an error of the reader's own.
    ///
    /// The download ahead of a handover never leaves it out.
    Default,
    /// Refuses with [`InvalidEnv`] naming the key, never falls open on a typo: at startup for a simple
    /// value, otherwise when the variable is read.
    ///
    /// Also in the download ahead of a handover: the value decides whom to trust, whether the network is
    /// used, what is written, or where files lie.
    ErrorAlways,
    /// As [`OnInvalid::ErrorAlways`], except in the download ahead of a handover: there the value counts as
    /// not set, because the version that is fetched may know it ([`LeftOut`]).
    ErrorInCommand,
}

impl OnInvalid {
    /// Whether a command refuses the value.
    pub const fn refuses(self) -> bool {
        match self {
            Self::Default => false,
            Self::ErrorAlways | Self::ErrorInCommand => true,
        }
    }
}

/// Who the variable is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// User configuration: documented, in the SDK manifest and the compatibility gate. `OCX_*`.
    Public,
    /// Owned by another tool or platform (`HOME`, `GITHUB_ACTIONS`); documented, never renamed.
    Foreign,
    /// Written by OCX for a later OCX process; documented, not configuration. `__OCX_*`.
    Plumbing,
    /// A test seam, absent from release builds. `__OCX_TESTING_*`.
    Testing,
}

/// How a variable travels to a child process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Propagation {
    /// Read by ocx, inherited untouched, never written by ocx.
    UserInput,
    /// A [`Propagation::UserInput`] that is never recorded in state; priors are `Withheld`.
    SecretInput,
    /// A [`Propagation::UserInput`] that the files `ocx self setup` generates may export.
    SetupWritten,
    /// `__OCX_ENV_STATE`: written by the projection, read by ocx and plugins.
    State,
    /// `OCX_BINARY_PIN`: written by the projection, read by generated files.
    BinaryPin,
    /// Plumbing for one direct child (hook bookkeeping, a helper marker): removed at every projected spawn.
    HookLocal,
    /// A `secret` that no state record holds, in any form, and that is never printed.
    Credential,
}

/// Whose code interprets the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    Ocx,
    /// A dependency reads it; OCX documents it because it changes OCX's behaviour.
    Dependency(&'static str),
}

/// A declared variable holds a value outside its grammar and the declaration refuses to fall back.
///
/// Names the key only: the value may be a credential.
#[derive(Debug, Clone, PartialEq, Eq, ocx_exit::Classify)]
#[exit(
    ConfigError,
    slug = "invalid_env",
    summary = "An OCX environment variable holds a value its declaration refuses"
)]
pub struct InvalidEnv {
    pub key: String,
}

impl std::fmt::Display for InvalidEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "environment variable '{}' has an invalid value", self.key)?;
        match self.accepted() {
            Some(accepted) => write!(f, "; accepted: {accepted}"),
            None => Ok(()),
        }
    }
}

impl InvalidEnv {
    /// The declared grammar of the key, from its declaration; `None` for a key no declaration holds.
    fn accepted(&self) -> Option<String> {
        let var = all().find(|var| var.name == self.key)?;
        match var.value {
            EnvValue::Bool | EnvValue::TriBool => Some(boolean::POSSIBLE.to_owned()),
            EnvValue::Choice(choices) => Some(choices.join(", ")),
            EnvValue::Integer => Some("a non-negative integer".to_owned()),
            // The version grammar lives in `ocx_oci`, the duration grammar in `ocx_util`.
            EnvValue::String if var.name == "OCX_USE_VERSION" => {
                Some("a version tag, a sha256 digest, both joined with @, or none".to_owned())
            }
            EnvValue::String if var.name == "OCX_UPDATE_CHECK_INTERVAL" => Some(
                "a duration such as 30s, 5m, 1h, 1d, 1d 12h or 7 days (a number alone is seconds); \
                     see https://ocx.sh/docs/reference/value-formats/#duration"
                    .to_owned(),
            ),
            _ => None,
        }
    }
}

impl std::error::Error for InvalidEnv {}

/// Choice rows whose reader matches the exact lowercase spelling; every other choice folds ASCII case.
const EXACT_CASE_CHOICES: &[&str] = &["OCX_SELF_UPDATE", "OCX_TOOLCHAIN_UPDATE"];

/// Refuses a public variable whose value is outside its grammar, where the declaration [refuses](OnInvalid::refuses).
///
/// Checks `Bool`, `TriBool`, `Choice` and `Integer` rows; an unset or empty value passes, and a
/// `String` or `Json` row is left to its own reader.
///
/// # Errors
///
/// [`InvalidEnv`] naming the first offending variable, never its value.
pub fn check_declared() -> Result<(), InvalidEnv> {
    for var in all() {
        if var.visibility != Visibility::Public || var.is_pattern() || !var.on_invalid.refuses() {
            continue;
        }
        let Some(value) = var.get_os() else { continue };
        let text = value.to_str();
        let valid = match var.value {
            EnvValue::Bool | EnvValue::TriBool => text.is_some_and(|text| BooleanString::try_from(text).is_ok()),
            EnvValue::Choice(choices) => text.is_some_and(|text| {
                choices.iter().any(|choice| {
                    if EXACT_CASE_CHOICES.contains(&var.name) {
                        *choice == text
                    } else {
                        choice.eq_ignore_ascii_case(text)
                    }
                })
            }),
            EnvValue::Integer => text.is_some_and(|text| text.parse::<usize>().is_ok()),
            _ => true,
        };
        if !valid {
            return Err(InvalidEnv {
                key: var.name.to_owned(),
            });
        }
    }
    Ok(())
}

impl EnvVar {
    /// The value; unset, empty or not UTF-8 is `None`. A `secret` or reference-capable declaration answers `None`: read it through [`SecretVar`] or [`ReferenceVar`].
    pub fn get(&'static self) -> Option<String> {
        self.get_os().and_then(|value| value.into_string().ok())
    }

    /// The value as the OS holds it; unset or empty is `None`.
    pub fn get_os(&'static self) -> Option<OsString> {
        self.get_raw().filter(|value| !value.is_empty())
    }

    /// The value verbatim, empty included, for a reader that validates it itself (PEM, odd path bytes).
    pub fn get_raw(&'static self) -> Option<OsString> {
        if self.secret || self.accepts_reference {
            return None;
        }
        self.value()
    }

    /// The value of the pattern's name with its `{SLOT}` replaced by `slot`; unset or empty is `None`.
    pub fn get_slot(&'static self, slot: &str) -> Option<String> {
        if self.secret || self.accepts_reference {
            return None;
        }
        self.slot_value(slot)
    }

    /// The boolean value, `default` when unset or empty.
    ///
    /// # Errors
    ///
    /// [`InvalidEnv`] when the value is not a boolean spelling and the declaration [refuses](OnInvalid::refuses) it.
    pub fn bool_or(&'static self, default: bool) -> Result<bool, InvalidEnv> {
        let Some(value) = self.get_os() else {
            return Ok(default);
        };
        match value.to_str().and_then(|text| BooleanString::try_from(text).ok()) {
            Some(parsed) => Ok(parsed.into()),
            None => match self.on_invalid {
                OnInvalid::Default => Ok(default),
                OnInvalid::ErrorAlways | OnInvalid::ErrorInCommand => Err(InvalidEnv {
                    key: self.name.to_owned(),
                }),
            },
        }
    }

    /// Whether [`EnvVar::name`] is a pattern rather than a literal name.
    pub fn is_pattern(&self) -> bool {
        self.name.contains('{')
    }

    /// Itself; the counterpart of [`SecretVar::declaration`], so a list can hold both.
    pub const fn declaration(&'static self) -> &'static EnvVar {
        self
    }

    /// The value regardless of `secret`; a pattern has none.
    fn value(&'static self) -> Option<OsString> {
        if self.is_pattern() || left_out::contains(self.name) {
            return None;
        }
        lookup(self, retired::table())
    }

    /// The pattern's name with its `{SLOT}` replaced by `slot`.
    fn slot_name(&self, slot: &str) -> Option<String> {
        let (open, close) = (self.name.find('{')?, self.name.find('}')?);
        Some(format!(
            "{}{slot}{}",
            self.name.get(..open)?,
            self.name.get(close + 1..)?
        ))
    }

    /// The non-empty UTF-8 value of the pattern's name for `slot`, regardless of `secret`.
    fn slot_value(&self, slot: &str) -> Option<String> {
        read_named(&self.slot_name(slot)?).filter(|value| !value.is_empty())
    }

    /// The value, resolved when the declaration accepts a reference; unset, empty or not UTF-8 is `None`.
    fn resolved_value(&'static self) -> Result<Option<String>, ReferenceError> {
        self.resolve(self.name, self.value())
    }

    /// [`EnvVar::resolved_value`] for the pattern's name filled with `slot`.
    fn resolved_slot(&self, slot: &str) -> Result<Option<String>, ReferenceError> {
        let Some(name) = self.slot_name(slot) else {
            return Ok(None);
        };
        let raw = named_raw(&name);
        self.resolve(&name, raw)
    }

    /// `raw` as the value of the variable called `carrier`.
    fn resolve(&self, carrier: &str, raw: Option<OsString>) -> Result<Option<String>, ReferenceError> {
        match RawValue::read(raw) {
            RawValue::Unset => Ok(None),
            RawValue::Text(text) if !self.accepts_reference => Ok(Some(text)),
            RawValue::Text(text) => Ok(reference::resolve(carrier, text)?.filter(|value| !value.is_empty())),
            RawValue::NotUnicode(raw) if self.refuses(&raw) => Err(ReferenceError::ValueNotUnicode {
                variable: carrier.to_owned(),
            }),
            RawValue::NotUnicode(_) => Ok(None),
        }
    }

    /// Whether the reader would answer `Some` or an error for `raw`; resolves nothing, so it opens no file.
    fn is_set_raw(&self, raw: Option<OsString>) -> bool {
        match RawValue::read(raw) {
            RawValue::Unset => false,
            RawValue::Text(_) => true,
            RawValue::NotUnicode(raw) => self.refuses(&raw),
        }
    }

    /// Whether a value that is not Unicode is a reference the reader must refuse rather than read as unset.
    fn refuses(&self, raw: &OsStr) -> bool {
        self.accepts_reference && reference::begins_with_prefix(&raw.to_string_lossy())
    }
}

/// A raw value as the readers see it, before any reference resolves.
enum RawValue {
    /// Unset or empty.
    Unset,
    Text(String),
    NotUnicode(OsString),
}

impl RawValue {
    fn read(raw: Option<OsString>) -> Self {
        match raw {
            Some(value) if value.is_empty() => Self::Unset,
            Some(value) => value.into_string().map_or_else(Self::NotUnicode, Self::Text),
            None => Self::Unset,
        }
    }
}

/// A `secret` declaration: its value reads only as [`Sensitive`].
#[derive(Debug)]
pub struct SecretVar(EnvVar);

impl SecretVar {
    pub const fn new(var: EnvVar) -> Self {
        Self(var)
    }

    /// The declaration's metadata. Its own readers answer `None`.
    pub const fn declaration(&'static self) -> &'static EnvVar {
        &self.0
    }

    /// The value, with a `file://`, `env://` or `plain://` reference resolved when the declaration accepts one;
    /// unset, empty or not UTF-8 is `Ok(None)`.
    ///
    /// # Errors
    ///
    /// [`ReferenceError`] when the value is a reference that cannot be resolved.
    pub fn get(&'static self) -> Result<Option<Sensitive>, ReferenceError> {
        Ok(self.0.resolved_value()?.map(Sensitive))
    }

    /// [`SecretVar::get`] for the pattern's name with its `{SLOT}` replaced by `slot`.
    ///
    /// # Errors
    ///
    /// [`ReferenceError`] when the value is a reference that cannot be resolved.
    pub fn get_slot(&'static self, slot: &str) -> Result<Option<Sensitive>, ReferenceError> {
        Ok(self.0.resolved_slot(slot)?.map(Sensitive))
    }

    /// Whether the raw value is non-empty; resolves nothing, so it opens no file.
    pub fn is_set(&'static self) -> bool {
        self.0.is_set_raw(self.0.value())
    }

    /// [`SecretVar::is_set`] for the pattern's name with its `{SLOT}` replaced by `slot`.
    pub fn is_set_slot(&'static self, slot: &str) -> bool {
        self.0
            .slot_name(slot)
            .is_some_and(|name| self.0.is_set_raw(named_raw(&name)))
    }
}

/// A non-secret declaration that accepts a reference: its value reads as a plain `String`, resolved.
#[derive(Debug)]
pub struct ReferenceVar(EnvVar);

impl ReferenceVar {
    pub const fn new(var: EnvVar) -> Self {
        Self(var)
    }

    /// The declaration's metadata. Its own readers answer `None`.
    pub const fn declaration(&'static self) -> &'static EnvVar {
        &self.0
    }

    /// The value, with a reference resolved; unset, empty or not UTF-8 is `Ok(None)`.
    ///
    /// # Errors
    ///
    /// [`ReferenceError`] when the value is a reference that cannot be resolved.
    pub fn get(&'static self) -> Result<Option<String>, ReferenceError> {
        self.0.resolved_value()
    }

    /// [`ReferenceVar::get`] for the pattern's name with its `{SLOT}` replaced by `slot`.
    ///
    /// # Errors
    ///
    /// [`ReferenceError`] when the value is a reference that cannot be resolved.
    pub fn get_slot(&'static self, slot: &str) -> Result<Option<String>, ReferenceError> {
        self.0.resolved_slot(slot)
    }

    /// Whether the raw value is non-empty; resolves nothing, so it opens no file.
    pub fn is_set(&'static self) -> bool {
        self.0.is_set_raw(self.0.value())
    }

    /// [`ReferenceVar::is_set`] for the pattern's name with its `{SLOT}` replaced by `slot`.
    pub fn is_set_slot(&'static self, slot: &str) -> bool {
        self.0
            .slot_name(slot)
            .is_some_and(|name| self.0.is_set_raw(named_raw(&name)))
    }
}

/// A secret value: no `Display`, and `Debug` prints `<redacted>`.
///
/// ```compile_fail
/// let secret = ocx_env::Sensitive::new("hunter2".into());
/// println!("{secret}");
/// ```
#[derive(Clone)]
pub struct Sensitive(String);

impl Sensitive {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    /// The plaintext, for the one call that needs it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The plaintext, moved out: for a caller that wraps it in its own zeroizing type.
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl std::fmt::Debug for Sensitive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Reads a variable whose name comes from data, not code. Verbatim, empty included; not UTF-8 is `None`.
///
/// A declared secret's or reference-capable name answers `None`, so a credential never reads as a plain
/// `String` and a reference never skips resolution: use [`dynamic_secret`]. There is no `&str`-taking read for a declared name:
///
/// ```compile_fail
/// let _ = ocx_env::var("OCX_HOME");
/// ```
///
/// ```compile_fail
/// let _ = ocx_env::flag("OCX_OFFLINE", false);
/// ```
///
/// ```compile_fail
/// let _ = ocx_env::string("OCX_LOG_LEVEL", String::new());
/// ```
pub fn dynamic(name: &str) -> Option<String> {
    if is_declared_sensitive(name) {
        return None;
    }
    read_named(name)
}

/// Whether `name` is a `secret` or reference-capable declaration's, or fills such a pattern's slot.
///
/// ASCII-case-insensitive, as Windows resolves names: there `ocx_signing_key` reads `OCX_SIGNING_KEY`.
fn is_declared_sensitive(name: &str) -> bool {
    let fits = |declared: &str| match (declared.find('{'), declared.find('}')) {
        (Some(open), Some(close)) => {
            let (prefix, suffix) = (&declared[..open], &declared[close + 1..]);
            name.len() > prefix.len() + suffix.len()
                && name
                    .get(..prefix.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
                && name
                    .get(name.len() - suffix.len()..)
                    .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
        }
        _ => declared.eq_ignore_ascii_case(name),
    };
    all().any(|var| (var.secret || var.accepts_reference) && fits(var.name))
}

/// The value of `name`, unrefused; a name no environment block can hold is `None`.
fn read_named(name: &str) -> Option<String> {
    named_raw(name)?.into_string().ok()
}

/// [`raw`] for a name an environment can hold; verbatim.
fn named_raw(name: &str) -> Option<OsString> {
    if name.is_empty() || name.contains(['=', '\0']) {
        return None;
    }
    raw(name)
}

/// [`dynamic`] for a name whose value may be a credential, declared secrets included.
pub fn dynamic_secret(name: &str) -> Option<Sensitive> {
    read_named(name).map(Sensitive)
}

/// Reads [`__OCX_HANDOVER`] and removes it from the process environment, so no child inherits it.
///
/// Call it once, first thing in `main`: a second call answers `None`.
///
/// # Safety
///
/// The process must have only one thread. Removing a variable while another thread reads or writes
/// the environment is undefined behaviour, so call it before any thread or async runtime starts.
#[expect(clippy::disallowed_methods, reason = "the seam")]
pub unsafe fn take_handover_marker() -> Option<OsString> {
    take_handover_marker_with(|name| {
        // SAFETY: the caller guarantees that this process has one thread.
        unsafe { std::env::remove_var(name) }
    })
}

/// [`take_handover_marker`] with the removal as an argument, which a threaded test runner can replace.
fn take_handover_marker_with(remove: impl FnOnce(&'static str)) -> Option<OsString> {
    let value = raw(__OCX_HANDOVER.name);
    if value.is_some() {
        remove(__OCX_HANDOVER.name);
    }
    value
}

/// Every variable of the process environment, with the test overrides applied.
#[expect(clippy::disallowed_methods, reason = "the seam")]
pub fn snapshot() -> Vec<(OsString, OsString)> {
    #[cfg(any(test, feature = "__testing"))]
    let mut variables: std::collections::BTreeMap<OsString, OsString> = if overrides::is_hermetic() {
        std::collections::BTreeMap::new()
    } else {
        std::env::vars_os().collect()
    };
    #[cfg(not(any(test, feature = "__testing")))]
    let variables: std::collections::BTreeMap<OsString, OsString> = std::env::vars_os().collect();
    #[cfg(any(test, feature = "__testing"))]
    for (key, value) in overrides::entries() {
        match value {
            Some(value) => variables.insert(key.into(), value.into()),
            None => variables.remove(std::ffi::OsStr::new(&key)),
        };
    }
    variables.into_iter().collect()
}

/// The value of `var`, honouring the in-window [`Retired`] entries of `table` that replace it.
fn lookup(var: &'static EnvVar, table: &'static [Retired]) -> Option<OsString> {
    // A withdrawn spelling is never an alias, whatever it points at.
    let in_window = |entry: &&Retired| {
        entry.change != Change::Withdrawn
            && entry.replacement.is_env(var)
            && matches!(entry.status, Status::Window { .. })
    };
    let current = raw(var.name);
    let value = match current {
        Some(value) if !value.is_empty() => value,
        _ => table
            .iter()
            .filter(in_window)
            .filter(|entry| entry.change == Change::Rename)
            .find_map(|entry| raw(entry.name).filter(|value| !value.is_empty()))
            .or(current)?,
    };
    let renamed = table.iter().filter(in_window).find_map(|entry| match entry.change {
        Change::ValueRename { old, new } if value == old => Some(OsString::from(new)),
        _ => None,
    });
    Some(renamed.unwrap_or(value))
}

/// The one read of the process environment, through the test overrides; verbatim.
#[expect(clippy::disallowed_methods, reason = "the seam")]
fn raw(name: &str) -> Option<OsString> {
    #[cfg(any(test, feature = "__testing"))]
    if let Some(value) = overrides::get(name) {
        return value.map(OsString::from);
    }
    std::env::var_os(name)
}

/// Every declaration of this build; `Testing` ones only under `test` or `__testing`.
pub fn all() -> impl Iterator<Item = &'static EnvVar> {
    DECLARED.iter().copied()
}

/// The names no state record may hold: every [`Propagation::Credential`] declaration.
///
/// A name belongs here when holding its value is enough to act as the operator (a token, a
/// passphrase, a private key); configuration and policy do not. The script host and the
/// launcher-record writer also reserve these names. A child inherits them from the ambient
/// environment; only `--clean` withholds them.
///
/// Adding one, in the same change: declare it `secret, propagation = Credential` in `vars.rs`; if a sibling
/// is recorded as a prior instead, say why on both declarations; and add its row to the table in the
/// "Credential variables" section of `.claude/rules/subsystem-cli.md`.
pub fn credential_keys() -> impl Iterator<Item = &'static str> {
    all()
        .filter(|var| var.propagation == Propagation::Credential)
        .map(|var| var.name)
}

/// Every name declared with `propagation`, patterns included verbatim.
pub fn keys_with(propagation: Propagation) -> impl Iterator<Item = &'static str> {
    all()
        .filter(move |var| var.propagation == propagation)
        .map(|var| var.name)
}

/// Process working directory, through the seam tests override.
pub fn current_dir() -> std::io::Result<PathBuf> {
    #[cfg(any(test, feature = "__testing"))]
    if let Some(cwd) = overrides::cwd() {
        return Ok(cwd);
    }
    std::env::current_dir()
}

/// The current user's home directory.
///
/// `std::env::home_dir`, never `dirs::home_dir`, which ignores `%USERPROFILE%` and hands one invocation two homes.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "__testing"))]
    if overrides::is_hermetic() {
        let key = if cfg!(windows) { USERPROFILE.name } else { HOME.name };
        return raw(key).filter(|home| !home.is_empty()).map(PathBuf::from);
    }
    #[cfg(any(test, feature = "__testing"))]
    if overrides::is_homeless() {
        return None;
    }
    std::env::home_dir()
}

/// Validates that `key` matches the POSIX environment-variable name grammar (`[A-Za-z_][A-Za-z0-9_]*`).
///
/// Every shell and CI emitter gates keys here, since value escaping leaves the key slot open to injection (CWE-77).
/// It also gates `${self.env.KEY}` tokens: narrowing it refuses tokens published packages carry.
pub fn is_valid_env_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    let Some(first) = bytes.next() else { return false };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Returns `true` when `key` falls in the reserved `OCX_*` / `__OCX_*` namespace.
///
/// The one gate stopping every env surface from setting `OCX_*`, or a checked-in file could reconfigure resolution.
pub fn is_reserved_ocx_key(key: &str) -> bool {
    // Case-insensitive: on Windows `ocx_offline` lands in the same slot as `OCX_OFFLINE`.
    let upper = key.to_ascii_uppercase();
    upper.starts_with("OCX_") || upper.starts_with("__OCX_")
}

/// Declares environment variables: one `static` per entry plus one `DECLARED` list per invocation.
///
/// ```ignore
/// env_vars! {
///     /// Disables network access when truthy.
///     pub OCX_OFFLINE: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
///     /// Registry token for one registry; `{REGISTRY}` is the registry slug.
///     pub OCX_AUTH_TOKEN = "OCX_AUTH_{REGISTRY}_TOKEN": String, Public, secret, on_invalid = Default, propagation = SecretInput;
///     /// Lazy materialisation mode.
///     pub OCX_LAZY_MODE: Choice["never", "always"], Public, on_invalid = ErrorInCommand, propagation = UserInput;
///     /// Docker credential-store directory.
///     pub DOCKER_CONFIG: Path, Foreign, reader = Dependency("docker_credential"), on_invalid = Default, propagation = UserInput;
/// }
/// ```
///
/// Attributes follow the visibility in any order: `secret`, `reference` (a non-secret that accepts a
/// reference; read through `ReferenceVar`), `on_invalid = Default|ErrorAlways|ErrorInCommand`,
/// `propagation = <Class>`, `reader = Ocx|Dependency("crate")`. `on_invalid` and `propagation` have no default:
/// an entry without one does not compile. A `Testing` entry is compiled only under
/// `cfg(any(test, feature = "__testing"))`, resolved in the invoking crate, which must declare that feature.
///
/// ```
/// ocx_env::env_vars! {
///     /// Says what an unreadable value does.
///     pub OCX_EXAMPLE: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
/// }
/// ```
///
/// ```compile_fail,E0599
/// ocx_env::env_vars! {
///     /// Silent about an unreadable value.
///     pub OCX_EXAMPLE: Bool, Public, propagation = UserInput;
/// }
/// ```
#[macro_export]
macro_rules! env_vars {
    // One entry, its attributes not yet folded into the slots.
    (@entry $cfg:tt [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [$secret:ident] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*] | secret $($rest:tt)*) => {
        $crate::env_vars!(@entry $cfg [$($doc)*] $name [$($pattern)?] [$($value)*] $vis
            [true] [$on_invalid] [$propagation] [$($reader)*] | $($rest)*);
    };
    (@entry $cfg:tt [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [false] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*] | reference $($rest:tt)*) => {
        $crate::env_vars!(@entry $cfg [$($doc)*] $name [$($pattern)?] [$($value)*] $vis
            [reference] [$on_invalid] [$propagation] [$($reader)*] | $($rest)*);
    };
    (@entry $cfg:tt [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [$secret:ident] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*] | on_invalid = $set:ident $($rest:tt)*) => {
        $crate::env_vars!(@entry $cfg [$($doc)*] $name [$($pattern)?] [$($value)*] $vis
            [$secret] [$set] [$propagation] [$($reader)*] | $($rest)*);
    };
    (@entry $cfg:tt [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [$secret:ident] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*]
        | propagation = $set:ident $($rest:tt)*) => {
        $crate::env_vars!(@entry $cfg [$($doc)*] $name [$($pattern)?] [$($value)*] $vis
            [$secret] [$on_invalid] [$set] [$($reader)*] | $($rest)*);
    };
    (@entry $cfg:tt [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [$secret:ident] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*]
        | reader = $set:ident ($dependency:literal) $($rest:tt)*) => {
        $crate::env_vars!(@entry $cfg [$($doc)*] $name [$($pattern)?] [$($value)*] $vis
            [$secret] [$on_invalid] [$propagation] [$set ($dependency)] | $($rest)*);
    };
    (@entry $cfg:tt [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [$secret:ident] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*] | reader = $set:ident $($rest:tt)*) => {
        $crate::env_vars!(@entry $cfg [$($doc)*] $name [$($pattern)?] [$($value)*] $vis
            [$secret] [$on_invalid] [$propagation] [$set] | $($rest)*);
    };
    // Every attribute folded: emit the static.
    (@entry [$($cfg:tt)*] [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [false] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*] |) => {
        $(#[doc = $doc])*
        #[cfg($($cfg)*)]
        pub static $name: $crate::EnvVar =
            $crate::env_vars!(@var [$($doc)*] $name [$($pattern)?] [$($value)*] $vis [false] [$on_invalid] [$propagation] [$($reader)*]);
    };
    (@entry [$($cfg:tt)*] [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [true] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*] |) => {
        $(#[doc = $doc])*
        #[cfg($($cfg)*)]
        pub static $name: $crate::SecretVar = $crate::SecretVar::new(
            $crate::env_vars!(@var [$($doc)*] $name [$($pattern)?] [$($value)*] $vis [true] [$on_invalid] [$propagation] [$($reader)*]),
        );
    };
    (@entry [$($cfg:tt)*] [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [reference] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*] |) => {
        $(#[doc = $doc])*
        #[cfg($($cfg)*)]
        pub static $name: $crate::ReferenceVar = $crate::ReferenceVar::new(
            $crate::env_vars!(@var [$($doc)*] $name [$($pattern)?] [$($value)*] $vis [reference] [$on_invalid] [$propagation] [$($reader)*]),
        );
    };
    (@var [$($doc:literal)*] $name:ident [$($pattern:literal)?] [$($value:tt)*] $vis:ident
        [$secret:ident] [$on_invalid:ident] [$propagation:ident] [$($reader:tt)*]) => {
        $crate::EnvVar {
            name: $crate::env_vars!(@name $name $($pattern)?),
            doc: $crate::env_vars!(@doc $($doc)*),
            value: $crate::EnvValue::$($value)*,
            on_invalid: $crate::OnInvalid::$on_invalid,
            visibility: $crate::Visibility::$vis,
            secret: $crate::env_vars!(@secret $secret),
            accepts_reference: $crate::env_vars!(@accepts $secret $vis),
            propagation: $crate::Propagation::$propagation,
            reader: $crate::Reader::$($reader)*,
        }
    };
    (@secret true) => { true };
    (@secret $other:ident) => { false };
    // Per visibility, no wildcard: a new `Visibility` must decide here. `Foreign` is never interpreted.
    (@accepts true Public) => { true };
    (@accepts true Plumbing) => { true };
    (@accepts true Testing) => { true };
    (@accepts true Foreign) => { false };
    (@accepts reference $vis:ident) => { true };
    (@accepts false $vis:ident) => { false };
    (@name $name:ident) => { stringify!($name) };
    (@name $name:ident $pattern:literal) => { $pattern };
    (@doc) => { "" };
    (@doc $first:literal $($rest:literal)*) => { concat!($first $(, "\n", $rest)*) };
    (@slot Testing $name:ident) => {{
        #[cfg(any(test, feature = "__testing"))]
        let slot = ::std::option::Option::Some($name.declaration());
        #[cfg(not(any(test, feature = "__testing")))]
        let slot = ::std::option::Option::None;
        slot
    }};
    (@slot $vis:ident $name:ident) => {
        ::std::option::Option::Some($name.declaration())
    };
    (@gate Testing $($entry:tt)*) => { $crate::env_vars!(@entry [any(test, feature = "__testing")] $($entry)*); };
    (@gate $vis:ident $($entry:tt)*) => { $crate::env_vars!(@entry [all()] $($entry)*); };
    (
        $(
            $(#[doc = $doc:literal])*
            pub $name:ident $(= $pattern:literal)? : $value:ident $([$($choice:literal),* $(,)?])?, $vis:ident
            $(, $key:ident $(= $set:ident $(($dependency:literal))?)?)*;
        )*
    ) => {
        $(
            $crate::env_vars!(@gate $vis [$($doc)*] $name [$($pattern)?] [$value $((&[$($choice),*]))?] $vis
                [false] [Undecided] [Unclassified] [Ocx] | $($key $(= $set $(($dependency))?)?)*);
        )*

        /// Every declaration of this invocation; `Testing` ones only under `test` or `__testing`.
        pub static DECLARED: ::std::sync::LazyLock<::std::vec::Vec<&'static $crate::EnvVar>> =
            ::std::sync::LazyLock::new(|| {
                let slots: ::std::vec::Vec<::std::option::Option<&'static $crate::EnvVar>> =
                    ::std::vec![$( $crate::env_vars!(@slot $vis $name) ),*];
                slots.into_iter().flatten().collect()
            });
    };
}
