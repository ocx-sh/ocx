// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `NAME.launch` record: the private file a launcher reads to learn what to start, tagged by its `type` key.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::template::{Key, ScanError, Segment, scan};
use crate::windows_path::check_segment;
use crate::{ApplyKind, KeyFold};

/// The one record schema version; also an input of `LauncherGeneration`.
pub const SCHEMA_VERSION: u32 = 1;

/// The record's file extension, without the dot.
pub const RECORD_EXTENSION: &str = "launch";

/// The largest record `decode` and `peek_kind` read.
pub const MAX_RECORD_BYTES: u64 = 1024 * 1024;

/// What a launcher starts: the record's `type` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchKind {
    Direct,
    Package,
    Deferred,
    Toolchain,
}

/// The decoded record; not a serde type itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchRecord {
    Direct(DirectRecord),
    Package(PackageRecord),
    Deferred(DeferredRecord),
    Toolchain(ToolchainRecord),
}

/// A vendored launcher's start-up record: the composed environment as data, so the launcher decides nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectRecord {
    /// Always [`LaunchKind::Direct`]; checked against the peek.
    #[serde(rename = "type")]
    pub kind: LaunchKind,
    /// Always [`SCHEMA_VERSION`].
    pub schema_version: u32,
    /// String `architecture` and `os` of the platform the record was composed for.
    pub platform: serde_json::Map<String, serde_json::Value>,
    /// The launcher's path relative to the vendor directory, without `.exe`.
    #[serde(rename = "self")]
    pub self_path: String,
    /// The command to start, looked up on the composed `PATH` when it holds no separator.
    pub command: String,
    /// Baked entry-point arguments.
    pub args: Vec<String>,
    /// Keys removed from the child's environment.
    #[serde(rename = "unset_keys")]
    pub unset: Vec<String>,
    /// Packages in composition order.
    pub packages: Vec<PackageRow>,
    /// Environment rows in composition order, grouped by package.
    pub env: Vec<EnvVarAttribution>,
    /// Entry-point names with their declaring package; always present, may be empty.
    pub entrypoints: Vec<NameAttribution>,
}

/// One package of a [`DirectRecord`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageRow {
    /// The pinned identifier.
    #[serde(rename = "pinned_identifier")]
    pub identifier: String,
    /// The package content directory, relative to the vendor directory.
    pub content_dir: String,
    /// The entry-point launcher directory, relative to the vendor directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrypoints_dir: Option<String>,
    /// The dependencies this package's `${deps.NAME.installPath}` tokens name.
    pub dependencies: Vec<DependencyRow>,
}

/// One dependency edge of a [`PackageRow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyRow {
    /// The dependency's pinned identifier.
    #[serde(rename = "pinned_identifier")]
    pub identifier: String,
    /// The edge visibility.
    pub visibility: String,
    /// The name `${deps.NAME.installPath}` uses.
    pub name: String,
}

/// One env key exposed on the interface surface, attributed to the package that
/// declares it, with the author's value text.
// One type for the report's closure-surface row and the launch record's `env` row, so the two cannot drift. The doc
// lines are the published `EnvVarAttribution` schema text verbatim. A record requires `package` and `value`; `validate`
// refuses either absent. `deny_unknown_fields` guards the record; the schema transform keeps the published shape open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema), schemars(transform = open_object))]
#[serde(deny_unknown_fields)]
pub struct EnvVarAttribution {
    /// The environment variable name.
    pub key: String,
    /// How the value combines with the variable's existing value.
    pub kind: ApplyKind,
    /// The declared separator for a `list`-kind entry; `None` for every other
    /// kind. Skipped in JSON when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// The declaring package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The author's value text, `${…}` keys unexpanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// A single admitted `binaries`/`entrypoints` claim, attributed to the
/// package that declared it.
///
/// An absent `package` means "attribution unknown", never "this package has
/// zero binaries".
// One type for the report's `binaries`/`entrypoints` row and the record's `entrypoints` row, so the two cannot drift;
// published as `BinaryAttribution`, whose schema text the doc lines above are verbatim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(rename = "BinaryAttribution", transform = open_object)
)]
#[serde(deny_unknown_fields)]
pub struct NameAttribution {
    /// The claimed executable or entry point name.
    pub name: String,
    /// The declaring package; absent when attribution is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

/// Drops the `additionalProperties: false` that `deny_unknown_fields` adds: the record decoder is strict, the
/// published report row stays open for additive change.
#[cfg(feature = "schema")]
fn open_object(schema: &mut schemars::Schema) {
    // Rebuilt rather than `remove`d: a `preserve_order` map's `remove` swaps the last key into the hole, and the
    // published key order would change.
    if let Some(object) = schema.as_object_mut() {
        *object = std::mem::take(object)
            .into_iter()
            .filter(|(key, _)| key != "additionalProperties")
            .collect();
    }
}

/// A home entry point: starts the package at `package_root`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageRecord {
    #[serde(rename = "type")]
    pub kind: LaunchKind,
    pub schema_version: u32,
    pub package_root: String,
}

/// A deferred entry point: starts the tool of one pinned package, installing it first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeferredRecord {
    #[serde(rename = "type")]
    pub kind: LaunchKind,
    pub schema_version: u32,
    #[serde(rename = "pinned_identifier")]
    pub identifier: String,
}

/// A toolchain trampoline: asks `ocx` for the project's or the global tool set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolchainRecord {
    #[serde(rename = "type")]
    pub kind: LaunchKind,
    pub schema_version: u32,
    pub tier: ToolchainTier,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "project_dir")]
    pub project_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "ocx_path")]
    pub ocx: Option<String>,
}

/// Which tool set a [`ToolchainRecord`] asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolchainTier {
    Project,
    Global,
}

/// A broken record rule; the writer maps it to exit 65, the decoder to 78.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordError {
    /// The bytes are not a record: serde's message (unknown field, missing or unknown `type`, duplicate key, type mismatch).
    Malformed(String),
    /// More than [`MAX_RECORD_BYTES`].
    TooLarge,
    /// The struct's `type` differs from the peeked one.
    KindMismatch,
    /// `schema_version` is not [`SCHEMA_VERSION`].
    SchemaVersion(u32),
    /// A key is empty or holds `=` or NUL.
    InvalidKey(String),
    /// An `env` key is in `unset_keys`, is `OCX_BINARY_PIN` or starts with `__OCX_`.
    ReservedKey(String),
    /// A path of the record is not a representable path inside the vendor directory.
    PathNotInRoot(String),
    /// A string holds a NUL byte.
    NulByte(String),
    /// A path field that must be absolute is not.
    NotAbsolute(String),
    /// An identifier that is not pinned to a digest.
    NotPinned(String),
    /// `tier = project` without `project_dir`, or `global` with one.
    TierMismatch,
    /// `platform` lacks a string `architecture` or `os`.
    InvalidPlatform,
    /// `command` is empty.
    EmptyCommand,
    /// A row lacks a field the record requires (`package`, `value`).
    MissingField(&'static str),
    /// An `env` or `entrypoints` row names a package absent from `packages`.
    UnknownPackage(String),
    /// `packages` names this identifier twice, so a row's package and a dependency target are ambiguous.
    DuplicatePackage(String),
    /// Two packages name this `entrypoints_dir`, so the package declaring an entry point is ambiguous.
    DuplicateEntrypointsDir(String),
    /// A `content_dir` or `entrypoints_dir` holds the target's `PATH` list separator, where a `PATH` entry would split.
    ListSeparator(String),
    /// The `env` rows of this package are not grouped in `packages` order.
    NotGrouped(String),
    /// A value, argument or the command does not scan as a template.
    Template {
        /// The field holding the text.
        field: &'static str,
        /// Why it does not scan.
        source: ScanError,
    },
    /// A key with nothing to render from: `${self.env.*}`, an unlisted dependency, or any key with no package.
    UnresolvedKey {
        /// The field holding the text.
        field: &'static str,
        /// The text holding the key.
        text: String,
    },
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(message) => write!(f, "malformed record: {message}"),
            Self::TooLarge => write!(f, "record larger than {MAX_RECORD_BYTES} bytes"),
            Self::KindMismatch => write!(f, "record kind differs from its peeked kind"),
            Self::SchemaVersion(found) => write!(f, "unsupported record schema_version {found}"),
            Self::InvalidKey(key) => write!(f, "invalid environment key {key:?}"),
            Self::ReservedKey(key) => write!(f, "reserved environment key {key:?}"),
            Self::PathNotInRoot(path) => write!(f, "path {path:?} is not inside the vendor directory"),
            Self::NulByte(field) => write!(f, "NUL byte in {field}"),
            Self::NotAbsolute(path) => write!(f, "path {path:?} is not absolute"),
            Self::NotPinned(identifier) => write!(f, "identifier {identifier:?} is not pinned to a digest"),
            Self::TierMismatch => write!(f, "toolchain tier and project_dir disagree"),
            Self::InvalidPlatform => write!(f, "platform lacks a string architecture or os"),
            Self::EmptyCommand => write!(f, "command is empty"),
            Self::MissingField(field) => write!(f, "{field} is missing"),
            Self::UnknownPackage(identifier) => write!(f, "package {identifier:?} is not in packages"),
            Self::DuplicatePackage(identifier) => write!(f, "package {identifier:?} is in packages twice"),
            Self::DuplicateEntrypointsDir(dir) => write!(f, "entrypoints_dir {dir:?} is in packages twice"),
            Self::ListSeparator(path) => write!(f, "path {path:?} holds the PATH list separator"),
            Self::NotGrouped(identifier) => write!(f, "env rows of {identifier:?} are not grouped in packages order"),
            Self::Template { field, .. } => write!(f, "{field} does not scan"),
            Self::UnresolvedKey { field, text } => write!(f, "{field} {text:?} holds a key the record cannot render"),
        }
    }
}

impl std::error::Error for RecordError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Template { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl LaunchRecord {
    /// Reads at most [`MAX_RECORD_BYTES`]: peeks the kind, decodes that kind's struct, checks its `type`
    /// against the peek, validates it and scans every string for NUL.
    ///
    /// # Errors
    ///
    /// The [`RecordError`] of the first rule the bytes break.
    pub fn decode(bytes: &[u8], windows: bool) -> Result<Self, RecordError> {
        if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_RECORD_BYTES) {
            return Err(RecordError::TooLarge);
        }
        let head: Head = peek(bytes).map_err(RecordError::Malformed)?;
        // A later schema may add keys the strict shape below refuses, so its version is named before that read.
        if let Some(found) = head
            .schema_version
            .as_ref()
            .and_then(serde_json::Value::as_u64)
            .and_then(|version| u32::try_from(version).ok())
            && found != SCHEMA_VERSION
        {
            return Err(RecordError::SchemaVersion(found));
        }
        let malformed = |error: serde_json::Error| RecordError::Malformed(error.to_string());
        // The struct's own `type` equals the peek or `validate` returns `KindMismatch`.
        let record = match head.kind {
            LaunchKind::Direct => Self::Direct(serde_json::from_slice(bytes).map_err(malformed)?),
            LaunchKind::Package => Self::Package(serde_json::from_slice(bytes).map_err(malformed)?),
            LaunchKind::Deferred => Self::Deferred(serde_json::from_slice(bytes).map_err(malformed)?),
            LaunchKind::Toolchain => Self::Toolchain(serde_json::from_slice(bytes).map_err(malformed)?),
        };
        record.validate(windows)?;
        Ok(record)
    }

    /// Compact JSON of the kind's struct (`type` first, fields in declaration order), then `\n`.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let json = match self {
            Self::Direct(record) => serde_json::to_vec(record),
            Self::Package(record) => serde_json::to_vec(record),
            Self::Deferred(record) => serde_json::to_vec(record),
            Self::Toolchain(record) => serde_json::to_vec(record),
        };
        // These structs hold only strings, integers and enums with string keys: serialisation cannot fail.
        let mut bytes = json.unwrap_or_default();
        bytes.push(b'\n');
        bytes
    }

    /// Checks the rules of the record's kind.
    ///
    /// # Errors
    ///
    /// The [`RecordError`] of the first rule broken.
    pub fn validate(&self, windows: bool) -> Result<(), RecordError> {
        match self {
            Self::Direct(record) => record.validate(windows),
            Self::Package(record) => record.validate(windows),
            Self::Deferred(record) => record.validate(windows),
            Self::Toolchain(record) => record.validate(windows),
        }?;
        // A NUL ends a Windows environment entry or command line early, in any string of any kind.
        match self.strings().find(|(_, text)| text.contains('\0')) {
            Some((field, _)) => Err(RecordError::NulByte(field.to_owned())),
            None => Ok(()),
        }
    }

    /// Every string the record holds, with the name of its field.
    fn strings(&self) -> Box<dyn Iterator<Item = (&'static str, &str)> + '_> {
        match self {
            Self::Direct(record) => Box::new(record.strings()),
            Self::Package(record) => Box::new(std::iter::once(("package_root", record.package_root.as_str()))),
            Self::Deferred(record) => Box::new(std::iter::once(("pinned_identifier", record.identifier.as_str()))),
            Self::Toolchain(record) => Box::new(
                record
                    .project_root
                    .as_deref()
                    .map(|root| ("project_dir", root))
                    .into_iter()
                    .chain(record.ocx.as_deref().map(|ocx| ("ocx_path", ocx))),
            ),
        }
    }

    /// The record's kind.
    #[must_use]
    pub fn kind(&self) -> LaunchKind {
        match self {
            Self::Direct(_) => LaunchKind::Direct,
            Self::Package(_) => LaunchKind::Package,
            Self::Deferred(_) => LaunchKind::Deferred,
            Self::Toolchain(_) => LaunchKind::Toolchain,
        }
    }
}

/// The `type` of any JSON object holding a valid one, every other key ignored (a later schema included);
/// `None` otherwise. The one non-validating reader.
#[must_use]
pub fn peek_kind(bytes: &[u8]) -> Option<LaunchKind> {
    // A direct record of a large closure passes 64 KiB; a lower bound hides its kind and lets two vendored sets bounce.
    if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_RECORD_BYTES) {
        return None;
    }
    peek::<Peek>(bytes).ok().map(|peeked| peeked.kind)
}

/// The one key `peek_kind` reads; serde ignores every other key and refuses a duplicate `type`.
#[derive(Deserialize)]
struct Peek {
    #[serde(rename = "type")]
    kind: LaunchKind,
}

/// What `decode` reads before the strict shape: the kind, and the `schema_version` whatever its type (the strict read
/// reports one that is not an integer); every other key ignored.
#[derive(Deserialize)]
struct Head {
    #[serde(rename = "type")]
    kind: LaunchKind,
    #[serde(default)]
    schema_version: Option<serde_json::Value>,
}

/// `T` read from a JSON object, with no size bound, so `decode` can peek a record of up to [`MAX_RECORD_BYTES`].
fn peek<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    // A derived struct also reads a JSON array positionally, so a record must open as an object.
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err("a record is a JSON object".to_owned());
    }
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

/// The checks every kind shares: its own `type` and `schema_version`.
fn check_header(kind: LaunchKind, expected: LaunchKind, schema_version: u32) -> Result<(), RecordError> {
    if kind != expected {
        return Err(RecordError::KindMismatch);
    }
    if schema_version != SCHEMA_VERSION {
        return Err(RecordError::SchemaVersion(schema_version));
    }
    Ok(())
}

/// An absolute path field of a `package` or `toolchain` record: no CR or LF; absolute on any host, and for a
/// Windows launcher fully qualified, because a path without a drive or share follows the caller's current drive.
fn check_absolute_path(field: &str, path: &str, windows: bool) -> Result<(), RecordError> {
    let absolute = if windows {
        is_fully_qualified(path, true)
    } else {
        is_absolute_any_host(path)
    };
    if !absolute {
        return Err(RecordError::NotAbsolute(path.to_owned()));
    }
    if path.contains(['\r', '\n']) {
        return Err(RecordError::Malformed(format!("{field} holds CR or LF")));
    }
    Ok(())
}

/// `C:\`, `C:/`, `\\server\share`, `\\?\` or a leading `/`, judged the same on every host.
#[must_use]
pub fn is_absolute_any_host(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with("\\\\")
        || path.starts_with('/')
        || (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/'))
}

/// Whether `path` names one file whatever the working directory: on Windows a drive letter and a separator, or two
/// separators; a lone `\x` or `/x` reads on the current drive (CWE-427). On Unix a leading `/`.
#[must_use]
pub fn is_fully_qualified(path: &str, windows: bool) -> bool {
    if !windows {
        return path.starts_with('/');
    }
    let separator = |byte: u8| matches!(byte, b'/' | b'\\');
    match path.as_bytes() {
        [first, second, ..] if separator(*first) && separator(*second) => true,
        [drive, b':', third, ..] => drive.is_ascii_alphabetic() && separator(*third),
        _ => false,
    }
}

/// Structural admissibility of a pinned identifier, deliberately not an OCI reference parser: printable ASCII, no
/// leading `-`, and `<algorithm>:<hex>` after the last `@`. `ocx` re-parses the value on the receiving end.
fn is_pinned_identifier(value: &str) -> bool {
    if !value.bytes().all(|byte| matches!(byte, 0x21..=0x7E)) || value.starts_with('-') {
        return false;
    }
    // The last `@`, not the first; a digest requirement stops a tag a registry controls.
    let Some(at) = value.rfind('@').filter(|at| *at > 0) else {
        return false;
    };
    let Some((algorithm, hex)) = value[at + 1..].split_once(':') else {
        return false;
    };
    !algorithm.is_empty()
        && algorithm.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9'))
        && !hex.is_empty()
        && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `program` is a batch file, which `CreateProcessW` would hand to `cmd.exe`.
///
/// Windows ignores trailing dots and spaces in a file name, so `tool.cmd. ` still runs as `tool.cmd`.
#[must_use]
pub fn is_batch_target(program: &str) -> bool {
    let name = program.trim_end_matches(['.', ' ']);
    [".bat", ".cmd"].iter().any(|extension| {
        name.len()
            .checked_sub(extension.len())
            .and_then(|cut| name.get(cut..))
            .is_some_and(|tail| tail.eq_ignore_ascii_case(extension))
    })
}

/// The record path for a launcher path: its directory, its file name minus one trailing `.exe`
/// (ASCII case-insensitive) when `windows`, then `.launch`.
#[must_use]
pub fn record_path_for(launcher: &str, windows: bool) -> String {
    let split = if windows {
        launcher.rfind(['/', '\\'])
    } else {
        launcher.rfind('/')
    };
    let (directory, name) = launcher.split_at(split.map_or(0, |at| at + 1));
    let stem = match name.len().checked_sub(4) {
        Some(at) if windows && name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".exe") => &name[..at],
        _ => name,
    };
    format!("{directory}{stem}.{RECORD_EXTENSION}")
}

impl PackageRecord {
    /// Checks `schema_version`, `type`, an absolute `package_root` and the absence of CR and LF.
    ///
    /// # Errors
    ///
    /// The [`RecordError`] of the first rule broken.
    pub fn validate(&self, windows: bool) -> Result<(), RecordError> {
        check_header(self.kind, LaunchKind::Package, self.schema_version)?;
        check_absolute_path("package_root", &self.package_root, windows)
    }
}

impl DeferredRecord {
    /// Checks `schema_version`, `type` and a pinned `pinned_identifier`.
    ///
    /// # Errors
    ///
    /// The [`RecordError`] of the first rule broken.
    pub fn validate(&self, _windows: bool) -> Result<(), RecordError> {
        check_header(self.kind, LaunchKind::Deferred, self.schema_version)?;
        if !is_pinned_identifier(&self.identifier) {
            return Err(RecordError::NotPinned(self.identifier.clone()));
        }
        Ok(())
    }
}

impl ToolchainRecord {
    /// Checks `schema_version`, `type`, the tier/`project_dir` pairing, an absolute non-batch `ocx_path` and the
    /// absence of CR and LF.
    ///
    /// # Errors
    ///
    /// The [`RecordError`] of the first rule broken.
    pub fn validate(&self, windows: bool) -> Result<(), RecordError> {
        check_header(self.kind, LaunchKind::Toolchain, self.schema_version)?;
        match (self.tier, self.project_root.as_deref()) {
            (ToolchainTier::Project, Some(root)) => check_absolute_path("project_dir", root, windows)?,
            (ToolchainTier::Project, None) | (ToolchainTier::Global, Some(_)) => return Err(RecordError::TierMismatch),
            (ToolchainTier::Global, None) => {}
        }
        if let Some(ocx) = self.ocx.as_deref() {
            check_absolute_path("ocx", ocx, windows)?;
            if is_batch_target(ocx) {
                return Err(RecordError::Malformed("ocx is a batch file".to_owned()));
            }
        }
        Ok(())
    }
}

impl DirectRecord {
    /// Checks every rule of the direct record; `platform_is_windows` selects key folding and device-name rules.
    ///
    /// # Errors
    ///
    /// The [`RecordError`] of the first rule broken.
    pub fn validate(&self, platform_is_windows: bool) -> Result<(), RecordError> {
        check_header(self.kind, LaunchKind::Direct, self.schema_version)?;
        let fold = if platform_is_windows {
            KeyFold::AsciiCaseInsensitive
        } else {
            KeyFold::Exact
        };
        for key in self.unset.iter().chain(self.env.iter().map(|row| &row.key)) {
            if key.is_empty() || key.contains(['=', '\0']) {
                return Err(RecordError::InvalidKey(key.clone()));
            }
        }
        // A NUL ends a Windows environment entry or command line early.
        if let Some((field, _)) = self.strings().find(|(_, text)| text.contains('\0')) {
            return Err(RecordError::NulByte(field.to_owned()));
        }
        for row in &self.env {
            let key = &row.key;
            // Windows treats `__ocx_env_state` as `__OCX_ENV_STATE`.
            let reserved = key_eq("OCX_BINARY_PIN", key, fold)
                || (platform_is_windows && key.get(..6).is_some_and(|head| head.eq_ignore_ascii_case("__OCX_")))
                || key.starts_with("__OCX_")
                || self.unset.iter().any(|unset| key_eq(unset, key, fold));
            if reserved {
                return Err(RecordError::ReservedKey(key.clone()));
            }
        }
        if !["architecture", "os"]
            .iter()
            .all(|name| self.platform.get(*name).is_some_and(serde_json::Value::is_string))
        {
            return Err(RecordError::InvalidPlatform);
        }
        let paths = std::iter::once(&self.self_path).chain(
            self.packages
                .iter()
                .flat_map(|package| std::iter::once(&package.content_dir).chain(package.entrypoints_dir.as_ref())),
        );
        for path in paths {
            if !relative_path_ok(path, platform_is_windows) {
                return Err(RecordError::PathNotInRoot(path.clone()));
            }
        }
        // The launcher puts these directories on `PATH`, where the separator would split one entry in two.
        let list_separator = if platform_is_windows { ';' } else { ':' };
        let mut directories = self
            .packages
            .iter()
            .flat_map(|package| std::iter::once(&package.content_dir).chain(package.entrypoints_dir.as_ref()));
        if let Some(directory) = directories.find(|directory| directory.contains(list_separator)) {
            return Err(RecordError::ListSeparator(directory.clone()));
        }
        if self.command.is_empty() {
            return Err(RecordError::EmptyCommand);
        }
        for (index, package) in self.packages.iter().enumerate() {
            let earlier = &self.packages[..index];
            if earlier.iter().any(|earlier| earlier.identifier == package.identifier) {
                return Err(RecordError::DuplicatePackage(package.identifier.clone()));
            }
            if let Some(dir) = &package.entrypoints_dir
                && earlier
                    .iter()
                    .filter_map(|earlier| earlier.entrypoints_dir.as_deref())
                    .any(|other| other == dir.as_str() || (platform_is_windows && other.eq_ignore_ascii_case(dir)))
            {
                return Err(RecordError::DuplicateEntrypointsDir(dir.clone()));
            }
        }
        self.check_rows()?;
        let declaring = self.declaring_package(platform_is_windows);
        let invocation = std::iter::once(("command", &self.command)).chain(self.args.iter().map(|arg| ("args", arg)));
        for (field, text) in invocation {
            self.check_template(field, text, declaring)?;
        }
        Ok(())
    }

    /// The package `command` and `args` render against: the row whose `entrypoints_dir` is the directory of `self`.
    /// `None` for an `l/NAME` record, so a key in its `command` or `args` has nothing to render against.
    ///
    /// Paths compare segment by segment: `/` separates, `\` too when `windows`, and empty segments are ignored.
    // Position cannot answer: the composer lists a package's dependencies before the package itself.
    #[must_use]
    pub fn declaring_package(&self, windows: bool) -> Option<&PackageRow> {
        fn segments<'a>(path: &'a str, separators: &'static [char]) -> impl Iterator<Item = &'a str> + use<'a> {
            path.split(separators).filter(|segment| !segment.is_empty())
        }
        let separators: &'static [char] = if windows { &['/', '\\'] } else { &['/'] };
        let parent = segments(&self.self_path, separators).count().checked_sub(1)?;
        self.packages.iter().find(|package| {
            package
                .entrypoints_dir
                .as_deref()
                .is_some_and(|dir| segments(dir, separators).eq(segments(&self.self_path, separators).take(parent)))
        })
    }

    /// `env` and `entrypoints` rows: each names a listed package, `env` rows grouped in `packages` order (a package's
    /// position never decreases), every `env` value renders against its own package.
    fn check_rows(&self) -> Result<(), RecordError> {
        let mut last = 0;
        for row in &self.env {
            let package = row.package.as_deref().ok_or(RecordError::MissingField("env package"))?;
            let value = row.value.as_deref().ok_or(RecordError::MissingField("env value"))?;
            let position = self.position(package)?;
            if position < last {
                return Err(RecordError::NotGrouped(package.to_owned()));
            }
            last = position;
            self.check_template("env value", value, self.packages.get(position))?;
        }
        for entry in &self.entrypoints {
            let package = entry
                .package
                .as_deref()
                .ok_or(RecordError::MissingField("entrypoints package"))?;
            self.position(package)?;
        }
        Ok(())
    }

    /// The index of `pinned_identifier` in `packages`.
    fn position(&self, identifier: &str) -> Result<usize, RecordError> {
        self.packages
            .iter()
            .position(|package| package.identifier == identifier)
            .ok_or_else(|| RecordError::UnknownPackage(identifier.to_owned()))
    }

    /// `text` scans, and each key has a value when rendered against `package`.
    fn check_template(&self, field: &'static str, text: &str, package: Option<&PackageRow>) -> Result<(), RecordError> {
        let segments = scan(text).map_err(|source| RecordError::Template { field, source })?;
        for segment in segments {
            let Segment::Key(key, _) = segment else {
                continue;
            };
            let resolved = match (key, package) {
                // The writer expands `${self.env.*}`; one left over names a variable the record may not hold.
                (Key::SelfEnv(_), _) | (_, None) => false,
                (Key::InstallPath | Key::SelfInstallPath, Some(_)) => true,
                // The first dependency of that name is the one the launcher renders.
                (Key::Dep(name), Some(row)) => row
                    .dependencies
                    .iter()
                    .find(|dependency| dependency.name == name)
                    .is_some_and(|dependency| self.position(&dependency.identifier).is_ok()),
            };
            if !resolved {
                return Err(RecordError::UnresolvedKey {
                    field,
                    text: text.to_owned(),
                });
            }
        }
        Ok(())
    }

    /// Every string the record holds, with the name of its field; `platform` strings one array level deep.
    fn strings(&self) -> impl Iterator<Item = (&'static str, &str)> + '_ {
        let platform = self
            .platform
            .values()
            .flat_map(|value| value.as_array().map_or(std::slice::from_ref(value), Vec::as_slice))
            .filter_map(|value| value.as_str().map(|text| ("platform", text)));
        let packages = self.packages.iter().flat_map(|package| {
            [
                ("packages identifier", package.identifier.as_str()),
                ("packages content_dir", package.content_dir.as_str()),
            ]
            .into_iter()
            .chain(
                package
                    .entrypoints_dir
                    .as_deref()
                    .map(|dir| ("packages entrypoints_dir", dir)),
            )
            .chain(package.dependencies.iter().flat_map(|dependency| {
                [
                    ("dependencies identifier", dependency.identifier.as_str()),
                    ("dependencies visibility", dependency.visibility.as_str()),
                    ("dependencies name", dependency.name.as_str()),
                ]
            }))
        });
        let env = self.env.iter().flat_map(|row| {
            std::iter::once(("env key", row.key.as_str()))
                .chain(row.separator.as_deref().map(|separator| ("env separator", separator)))
                .chain(row.package.as_deref().map(|package| ("env package", package)))
                .chain(row.value.as_deref().map(|value| ("env value", value)))
        });
        let entrypoints = self.entrypoints.iter().flat_map(|entry| {
            std::iter::once(("entrypoints name", entry.name.as_str()))
                .chain(entry.package.as_deref().map(|package| ("entrypoints package", package)))
        });
        [("self", self.self_path.as_str()), ("command", self.command.as_str())]
            .into_iter()
            .chain(self.args.iter().map(|arg| ("args", arg.as_str())))
            .chain(self.unset.iter().map(|key| ("unset_keys", key.as_str())))
            .chain(platform)
            .chain(packages)
            .chain(env)
            .chain(entrypoints)
    }
}

/// Whether two environment keys name the same variable under `fold`.
pub(crate) fn key_eq(left: &str, right: &str, fold: KeyFold) -> bool {
    match fold {
        KeyFold::Exact => left == right,
        KeyFold::AsciiCaseInsensitive => left.eq_ignore_ascii_case(right),
    }
}

/// The manifest path rules: relative, `/`-separated, no empty/`.`/`..` segment; on Windows also
/// no `:` or `\`, no device name and no segment ending in `.` or a space.
fn relative_path_ok(path: &str, windows: bool) -> bool {
    if path.contains('\0') {
        return false;
    }
    path.split('/').all(|segment| {
        if matches!(segment, "" | "." | "..") {
            return false;
        }
        !windows || check_segment(segment).is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::{
        DeferredRecord, DirectRecord, EnvVarAttribution, LaunchKind, LaunchRecord, PackageRecord, PackageRow,
        RecordError, ToolchainRecord, ToolchainTier, key_eq, peek_kind, record_path_for,
    };
    use crate::{ApplyKind, KeyFold};

    const PACKAGE: &str =
        "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988";

    fn sidecar(content_dir: &str, env_key: &str, unset: &[&str]) -> DirectRecord {
        let record = serde_json::json!({
            "type": "direct",
            "schema_version": 1,
            "platform": {"architecture": "amd64", "os": "linux"},
            "self": "l/cmake",
            "command": "cmake",
            "args": [],
            "unset_keys": unset,
            "packages": [{"pinned_identifier": PACKAGE, "content_dir": content_dir, "dependencies": []}],
            "env": [{"key": env_key, "kind": "path", "package": PACKAGE, "value": "${installPath}/bin"}],
            "entrypoints": [],
        });
        serde_json::from_value(record).expect("fixture decodes")
    }

    const WELL_FORMED: &str = "p/1f2e3d4c5b6a7988/c";

    #[test]
    fn unknown_field_is_a_decode_error() {
        let text = r#"{"type":"direct","schema_version":1,"platform":{"architecture":"amd64","os":"linux"},"self":"a","command":"a","args":[],"unset_keys":[],"packages":[],"env":[],"entrypoints":[],"extra":1}"#;
        assert!(serde_json::from_str::<DirectRecord>(text).is_err());
    }

    /// In control: a well-formed `content_dir` is accepted.
    #[test]
    fn v62_well_formed_content_dir_is_accepted() {
        assert_eq!(sidecar(WELL_FORMED, "PATH", &[]).validate(false), Ok(()));
        assert_eq!(sidecar(WELL_FORMED, "PATH", &[]).validate(true), Ok(()));
    }

    /// A `content_dir` outside the vendor directory is refused.
    #[test]
    fn v62_content_dir_outside_the_root_is_refused() {
        for program in ["/bin/sh", "../x", "a/../../b"] {
            assert!(
                matches!(
                    sidecar(program, "PATH", &[]).validate(false),
                    Err(RecordError::PathNotInRoot(_))
                ),
                "{program}"
            );
        }
    }

    /// A Windows device name is not representable on Windows.
    #[test]
    fn v62_windows_device_name_is_refused_on_windows() {
        let con = sidecar("p/CON", "PATH", &[]);
        assert!(matches!(con.validate(true), Err(RecordError::PathNotInRoot(_))));
    }

    /// In control: an ordinary key is accepted.
    #[test]
    fn v72_ordinary_key_is_accepted() {
        assert_eq!(
            sidecar(WELL_FORMED, "CMAKE_ROOT", &["OCX_SIGNING_KEY"]).validate(false),
            Ok(())
        );
    }

    /// Reserved keys and keys named in `unset_keys` are refused.
    #[test]
    fn v72_reserved_keys_are_refused() {
        for key in ["OCX_BINARY_PIN", "__OCX_ENV_STATE", "__OCX_ANYTHING"] {
            assert!(
                matches!(
                    sidecar(WELL_FORMED, key, &[]).validate(false),
                    Err(RecordError::ReservedKey(_))
                ),
                "{key}"
            );
        }
        assert!(matches!(
            sidecar(WELL_FORMED, "FOO", &["FOO"]).validate(false),
            Err(RecordError::ReservedKey(_))
        ));
    }

    /// On Windows the `unset_keys` collision folds ASCII case.
    #[test]
    fn v72_unset_collision_folds_case_on_windows() {
        assert!(matches!(
            sidecar(WELL_FORMED, "Path", &["PATH"]).validate(true),
            Err(RecordError::ReservedKey(_))
        ));
        assert_eq!(sidecar(WELL_FORMED, "Path", &["PATH"]).validate(false), Ok(()));
    }

    /// One identifier twice in `packages` is refused; the single-package control passes.
    #[test]
    fn a_package_named_twice_is_refused() {
        let mut twice = sidecar(WELL_FORMED, "PATH", &[]);
        assert_eq!(twice.validate(false), Ok(()));
        twice.packages.push(twice.packages[0].clone());
        assert_eq!(
            twice.validate(false),
            Err(RecordError::DuplicatePackage(PACKAGE.to_owned()))
        );
    }

    /// Two packages with one `entrypoints_dir` would make the declaring package ambiguous; on Windows the names fold
    /// ASCII case.
    #[test]
    fn an_entrypoints_dir_named_twice_is_refused() {
        let mut record = sidecar(WELL_FORMED, "PATH", &[]);
        record.packages[0].entrypoints_dir = Some("p/a/e".to_owned());
        let mut second = record.packages[0].clone();
        second.identifier = PACKAGE.replace("cmake", "ninja");
        second.content_dir = "p/b/c".to_owned();
        second.entrypoints_dir = Some("p/b/e".to_owned());
        record.packages.push(second);
        assert_eq!(record.validate(false), Ok(()));

        record.packages[1].entrypoints_dir = Some("P/A/E".to_owned());
        assert_eq!(record.validate(false), Ok(()), "Unix names keep their case");
        assert_eq!(
            record.validate(true),
            Err(RecordError::DuplicateEntrypointsDir("P/A/E".to_owned()))
        );
        record.packages[1].entrypoints_dir = Some("p/a/e".to_owned());
        assert_eq!(
            record.validate(false),
            Err(RecordError::DuplicateEntrypointsDir("p/a/e".to_owned()))
        );
    }

    /// A directory the launcher puts on `PATH` may not hold the target's list separator, or it would split there.
    #[test]
    fn a_path_list_separator_in_a_package_directory_is_refused() {
        for (directory, windows) in [("p/a:b/c", false), ("p/a;b/c", true)] {
            let content = sidecar(directory, "PATH", &[]);
            assert_eq!(
                content.validate(windows),
                Err(RecordError::ListSeparator(directory.to_owned())),
                "content_dir {directory}"
            );
            let mut entrypoints = sidecar(WELL_FORMED, "PATH", &[]);
            entrypoints.packages[0].entrypoints_dir = Some(directory.to_owned());
            assert_eq!(
                entrypoints.validate(windows),
                Err(RecordError::ListSeparator(directory.to_owned())),
                "entrypoints_dir {directory}"
            );
        }
        assert_eq!(
            sidecar("p/a;b/c", "PATH", &[]).validate(false),
            Ok(()),
            "`;` is no Unix separator"
        );
    }

    /// An absolute path of a home record holding CR or LF is refused.
    #[test]
    fn a_line_break_in_an_absolute_record_path_is_refused() {
        for path in ["/o/packages/p\nx", "/o/packages/p\rx"] {
            let package = PackageRecord {
                kind: LaunchKind::Package,
                schema_version: 1,
                package_root: path.to_owned(),
            };
            assert!(
                matches!(package.validate(false), Err(RecordError::Malformed(message)) if message.contains("CR or LF")),
                "{path:?}"
            );
            let toolchain = ToolchainRecord {
                kind: LaunchKind::Toolchain,
                schema_version: 1,
                tier: ToolchainTier::Global,
                project_root: None,
                ocx: Some(path.to_owned()),
            };
            assert!(
                matches!(toolchain.validate(false), Err(RecordError::Malformed(message)) if message.contains("CR or LF")),
                "{path:?}"
            );
        }
    }

    #[test]
    fn wrong_schema_version_is_refused() {
        let mut bad = sidecar(WELL_FORMED, "PATH", &[]);
        bad.schema_version = 2;
        assert_eq!(bad.validate(false), Err(RecordError::SchemaVersion(2)));
    }

    #[test]
    fn malformed_keys_are_refused() {
        for key in ["", "A=B", "A\0B"] {
            assert!(
                matches!(
                    sidecar(WELL_FORMED, key, &[]).validate(false),
                    Err(RecordError::InvalidKey(_))
                ),
                "{key:?}"
            );
        }
    }

    /// The Windows fold sees `PATH` and `Path` as one key; the exact control sees two.
    #[test]
    fn v73_windows_fold_unifies_path_keys() {
        assert!(!key_eq("PATH", "Path", KeyFold::Exact));
        assert!(key_eq("PATH", "Path", KeyFold::AsciiCaseInsensitive));
    }

    /// Multi-byte neighbours of device names never panic and are not device names.
    #[test]
    fn multibyte_device_lookalikes_do_not_panic() {
        for segment in [
            "CO\u{e9}",
            "CON\u{e9}",
            "LPT1\u{e9}",
            "\u{c4}UX",
            "COM\u{e9}\u{e9}",
            "\u{e9}",
        ] {
            assert!(sidecar(&format!("p/{segment}"), "PATH", &[]).validate(true).is_ok());
        }
        assert!(sidecar("p/con.\u{e9}", "PATH", &[]).validate(true).is_err());
    }

    /// The `__OCX_` prefix folds ASCII case on Windows and stays exact on Unix.
    #[test]
    fn reserved_prefix_folds_case_on_windows_only() {
        for key in ["__ocx_env_state", "Ocx_Binary_Pin"] {
            assert!(matches!(
                sidecar(WELL_FORMED, key, &[]).validate(true),
                Err(RecordError::ReservedKey(_))
            ));
        }
        assert_eq!(sidecar(WELL_FORMED, "__ocx_env_state", &[]).validate(false), Ok(()));
    }

    /// A NUL in any value, argument, `content_dir` or `self` is refused on every platform.
    #[test]
    fn nul_bytes_are_refused() {
        let mut value = sidecar(WELL_FORMED, "PATH", &[]);
        value.env[0].value = Some("a\0b".into());
        let mut arg = sidecar(WELL_FORMED, "PATH", &[]);
        arg.args = vec!["a\0b".into()];
        let program = sidecar("p/a\0b", "PATH", &[]);
        let mut own = sidecar(WELL_FORMED, "PATH", &[]);
        own.self_path = "a\0b".into();
        for bad in [value, arg, program, own] {
            for windows in [false, true] {
                assert!(matches!(bad.validate(windows), Err(RecordError::NulByte(_))), "{bad:?}");
            }
        }
    }

    #[test]
    fn windows_path_rules() {
        for p in ["p/a\\b", "p/C:/x", "p/a./b", "p/lpt9.txt", "p/COM0", "p/lpt0.txt"] {
            assert!(sidecar(p, "PATH", &[]).validate(true).is_err(), "{p}");
        }
        assert!(sidecar("p/console", "PATH", &[]).validate(true).is_ok());
    }

    /// A record of `root`, which depends on `dep`; the composer lists the dependency first.
    fn dependency_first(self_path: &str, args: &[&str]) -> DirectRecord {
        let record = serde_json::json!({
            "type": "direct",
            "schema_version": 1,
            "platform": {"architecture": "amd64", "os": "linux"},
            "self": self_path,
            "command": "tool",
            "args": args,
            "unset_keys": [],
            "packages": [
                {"pinned_identifier": "dep", "content_dir": "p/d/c", "dependencies": []},
                {
                    "pinned_identifier": "root",
                    "content_dir": "p/r/c",
                    "entrypoints_dir": "p/r/e",
                    "dependencies": [{"pinned_identifier": "dep", "visibility": "public", "name": "dep"}]
                }
            ],
            "env": [],
            "entrypoints": [{"name": "tool", "package": "root"}],
        });
        serde_json::from_value(record).expect("fixture decodes")
    }

    /// An entry point's arguments render against the package whose `entrypoints_dir` holds `self`, not `packages[0]`.
    #[test]
    fn an_entry_points_arguments_render_against_the_package_that_declares_it() {
        let record = dependency_first("p/r/e/tool", &["${installPath}/x", "${deps.dep.installPath}/y"]);
        assert_eq!(record.validate(false), Ok(()));
        assert_eq!(
            record.declaring_package(false).map(|row| row.identifier.as_str()),
            Some("root")
        );
    }

    /// An `l/NAME` record has no declaring package, so a key in its arguments is refused.
    #[test]
    fn a_key_in_the_arguments_of_an_l_record_is_refused() {
        let record = dependency_first("l/tool", &["${installPath}/x"]);
        assert_eq!(record.declaring_package(false), None);
        assert!(matches!(
            record.validate(false),
            Err(RecordError::UnresolvedKey { field: "args", .. })
        ));
        assert_eq!(dependency_first("l/tool", &["x"]).validate(false), Ok(()));
    }

    /// `\` separates segments only on Windows; empty segments never count.
    #[test]
    fn the_declaring_package_compares_path_segments() {
        let identifier = |self_path: &str, windows: bool| {
            dependency_first(self_path, &[])
                .declaring_package(windows)
                .map(|row| row.identifier.clone())
        };
        assert_eq!(identifier("p\\r\\e\\tool", true).as_deref(), Some("root"));
        assert_eq!(identifier("p\\r\\e\\tool", false), None);
        assert_eq!(identifier("p//r/e/tool", false).as_deref(), Some("root"));
        assert_eq!(identifier("p/r/e/sub/tool", false), None);
        assert_eq!(identifier("p/r/tool", false), None);
    }

    // ── Contract tests (adr_unified_launcher § 3): written from the contract, not from the code ──

    const GOLDEN_DIRECT: &str = r#"{"type":"direct","schema_version":1,"platform":{"architecture":"amd64","os":"linux"},"self":"l/cmake","command":"cmake","args":[],"unset_keys":["OCX_ANNOUNCE_GIT_TOKEN","OCX_BINARY_PIN","OCX_IDENTITY_TOKEN","OCX_KEY_PASSWORD","OCX_SIGNING_KEY","OCX_TELEMETRY_HEADERS","__OCX_ENV_STATE"],"packages":[{"pinned_identifier":"ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988","content_dir":"p/1f2e3d4c5b6a7988/c","dependencies":[]}],"env":[{"key":"PATH","kind":"path","package":"ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988","value":"${installPath}/bin"},{"key":"CMAKE_ROOT","kind":"constant","package":"ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988","value":"${installPath}/share/cmake-3.31"}],"entrypoints":[]}"#;
    const GOLDEN_PACKAGE: &str = r#"{"type":"package","schema_version":1,"package_root":"/home/u/.ocx/packages/ocx.sh/sha256/5a/0c1e9d2b7f3a4c5a0c1e9d2b7f3a4c"}"#;
    const GOLDEN_DEFERRED: &str = r#"{"type":"deferred","schema_version":1,"pinned_identifier":"ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988"}"#;
    const GOLDEN_PROJECT: &str = r#"{"type":"toolchain","schema_version":1,"tier":"project","project_dir":"/work/app","ocx_path":"/home/u/.ocx/symlinks/ocx.sh/ocx/cli/current/content/bin/ocx"}"#;
    const GOLDEN_GLOBAL: &str = r#"{"type":"toolchain","schema_version":1,"tier":"global","ocx_path":"/home/u/.ocx/symlinks/ocx.sh/ocx/cli/current/content/bin/ocx"}"#;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn golden_direct() -> LaunchRecord {
        let env_row = |key: &str, kind: ApplyKind, value: &str| EnvVarAttribution {
            key: key.into(),
            kind,
            separator: None,
            package: Some(PACKAGE.into()),
            value: Some(value.into()),
        };
        LaunchRecord::Direct(DirectRecord {
            kind: LaunchKind::Direct,
            schema_version: 1,
            platform: serde_json::json!({"architecture": "amd64", "os": "linux"})
                .as_object()
                .cloned()
                .expect("an object literal"),
            self_path: "l/cmake".into(),
            command: "cmake".into(),
            args: Vec::new(),
            unset: strings(&[
                "OCX_ANNOUNCE_GIT_TOKEN",
                "OCX_BINARY_PIN",
                "OCX_IDENTITY_TOKEN",
                "OCX_KEY_PASSWORD",
                "OCX_SIGNING_KEY",
                "OCX_TELEMETRY_HEADERS",
                "__OCX_ENV_STATE",
            ]),
            packages: vec![PackageRow {
                identifier: PACKAGE.into(),
                content_dir: "p/1f2e3d4c5b6a7988/c".into(),
                entrypoints_dir: None,
                dependencies: Vec::new(),
            }],
            env: vec![
                env_row("PATH", ApplyKind::Path, "${installPath}/bin"),
                env_row("CMAKE_ROOT", ApplyKind::Constant, "${installPath}/share/cmake-3.31"),
            ],
            entrypoints: Vec::new(),
        })
    }

    fn golden_package() -> LaunchRecord {
        LaunchRecord::Package(PackageRecord {
            kind: LaunchKind::Package,
            schema_version: 1,
            package_root: "/home/u/.ocx/packages/ocx.sh/sha256/5a/0c1e9d2b7f3a4c5a0c1e9d2b7f3a4c".into(),
        })
    }

    fn golden_deferred() -> LaunchRecord {
        LaunchRecord::Deferred(DeferredRecord {
            kind: LaunchKind::Deferred,
            schema_version: 1,
            identifier:
                "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988"
                    .into(),
        })
    }

    const OCX_PATH: &str = "/home/u/.ocx/symlinks/ocx.sh/ocx/cli/current/content/bin/ocx";

    fn toolchain(tier: ToolchainTier, project_root: Option<&str>, ocx: Option<&str>) -> ToolchainRecord {
        ToolchainRecord {
            kind: LaunchKind::Toolchain,
            schema_version: 1,
            tier,
            project_root: project_root.map(str::to_owned),
            ocx: ocx.map(str::to_owned),
        }
    }

    fn golden_project() -> LaunchRecord {
        LaunchRecord::Toolchain(toolchain(ToolchainTier::Project, Some("/work/app"), Some(OCX_PATH)))
    }

    fn golden_global() -> LaunchRecord {
        LaunchRecord::Toolchain(toolchain(ToolchainTier::Global, None, Some(OCX_PATH)))
    }

    /// Every kind, its golden text and its record.
    fn goldens() -> Vec<(&'static str, LaunchRecord)> {
        vec![
            (GOLDEN_DIRECT, golden_direct()),
            (GOLDEN_PACKAGE, golden_package()),
            (GOLDEN_DEFERRED, golden_deferred()),
            (GOLDEN_PROJECT, golden_project()),
            (GOLDEN_GLOBAL, golden_global()),
        ]
    }

    /// `encode` is compact JSON, `kind` first, then a newline, byte-equal to the specified examples.
    #[test]
    fn contract_encode_is_byte_equal_to_the_four_examples() {
        for (text, record) in goldens() {
            assert_eq!(String::from_utf8(record.encode()).expect("utf-8"), format!("{text}\n"));
        }
    }

    /// One valid record per kind decodes to the record that encodes to it.
    #[test]
    fn contract_decode_accepts_one_valid_record_per_kind() {
        for (text, record) in goldens() {
            assert_eq!(
                LaunchRecord::decode(text.as_bytes(), false),
                Ok(record.clone()),
                "{text}"
            );
            assert_eq!(LaunchRecord::decode(&record.encode(), false), Ok(record), "{text}");
        }
    }

    /// A key the kind's struct lacks is refused, whether unknown or a sibling kind's.
    #[test]
    fn contract_decode_refuses_extra_key() {
        let extra = GOLDEN_PACKAGE.replace('}', r#","extra":1}"#);
        assert!(matches!(
            LaunchRecord::decode(extra.as_bytes(), false),
            Err(RecordError::Malformed(_))
        ));
    }

    #[test]
    fn contract_decode_refuses_a_key_of_a_sibling_kind() {
        let sibling = GOLDEN_PACKAGE.replace('}', r#","pinned_identifier":"x"}"#);
        assert!(matches!(
            LaunchRecord::decode(sibling.as_bytes(), false),
            Err(RecordError::Malformed(_))
        ));
    }

    #[test]
    fn contract_decode_refuses_an_unknown_key_in_an_env_entry() {
        let bad = GOLDEN_DIRECT.replace(
            r#""value":"${installPath}/bin"}"#,
            r#""value":"${installPath}/bin","extra":1}"#,
        );
        assert_ne!(bad, GOLDEN_DIRECT, "the mutation landed");
        assert!(matches!(
            LaunchRecord::decode(bad.as_bytes(), false),
            Err(RecordError::Malformed(_))
        ));
    }

    #[test]
    fn contract_decode_and_peek_refuse_a_record_tagged_with_the_old_key() {
        let old = GOLDEN_PACKAGE.replace(r#""type""#, r#""kind""#);
        assert_ne!(old, GOLDEN_PACKAGE, "the mutation landed");
        assert_eq!(peek_kind(old.as_bytes()), None);
        assert!(matches!(
            LaunchRecord::decode(old.as_bytes(), false),
            Err(RecordError::Malformed(_))
        ));
    }

    #[test]
    fn contract_decode_refuses_a_missing_unknown_or_duplicate_kind() {
        let missing = GOLDEN_PACKAGE.replace(r#""type":"package","#, "");
        let unknown = GOLDEN_PACKAGE.replace(r#""type":"package""#, r#""type":"launcher""#);
        let duplicate = GOLDEN_PACKAGE.replace('}', r#","type":"package"}"#);
        for (name, text) in [("missing", missing), ("unknown", unknown), ("duplicate", duplicate)] {
            assert_ne!(text, GOLDEN_PACKAGE, "{name}: the mutation landed");
            assert!(
                matches!(
                    LaunchRecord::decode(text.as_bytes(), false),
                    Err(RecordError::Malformed(_))
                ),
                "{name}"
            );
        }
    }

    /// The struct's `kind` must equal the peek; a direct record whose own `kind` says otherwise is refused.
    #[test]
    fn contract_validate_refuses_a_struct_kind_other_than_the_peek() {
        let LaunchRecord::Direct(mut record) = golden_direct() else {
            unreachable!("the direct golden is direct")
        };
        record.kind = LaunchKind::Package;
        assert_eq!(record.validate(false), Err(RecordError::KindMismatch));
    }

    #[test]
    fn contract_decode_refuses_schema_version_other_than_one() {
        let two = GOLDEN_PACKAGE.replace(r#""schema_version":1"#, r#""schema_version":2"#);
        assert_ne!(two, GOLDEN_PACKAGE, "the mutation landed");
        assert_eq!(
            LaunchRecord::decode(two.as_bytes(), false),
            Err(RecordError::SchemaVersion(2))
        );
    }

    /// A newer schema may add keys; the refusal names the version, not the first key the strict shape rejects.
    #[test]
    fn decode_reports_a_newer_schema_version_before_it_reads_the_strict_shape() {
        let newer = GOLDEN_PACKAGE.replace(r#""schema_version":1"#, r#""schema_version":2,"added_in_v2":true"#);
        assert!(newer.contains("added_in_v2"), "the mutation landed");
        assert_eq!(
            LaunchRecord::decode(newer.as_bytes(), false),
            Err(RecordError::SchemaVersion(2))
        );
        let unknown_key = GOLDEN_PACKAGE.replace(r#""schema_version":1"#, r#""schema_version":1,"added":true"#);
        assert!(
            matches!(
                LaunchRecord::decode(unknown_key.as_bytes(), false),
                Err(RecordError::Malformed(_))
            ),
            "an unknown key under the current version stays malformed"
        );
    }

    #[test]
    fn contract_decode_refuses_more_than_one_mebibyte() {
        let padding = " ".repeat(1024 * 1024);
        let big = format!("{GOLDEN_PACKAGE}{padding}");
        assert_eq!(LaunchRecord::decode(big.as_bytes(), false), Err(RecordError::TooLarge));
    }

    #[test]
    fn contract_decode_refuses_a_nul_in_any_string() {
        let direct_args = GOLDEN_DIRECT.replace(r#""args":[]"#, r#""args":["a\u0000b"]"#);
        let direct_separator = GOLDEN_DIRECT.replace(r#""kind":"constant","#, r#""kind":"list","separator":"\u0000","#);
        let package = GOLDEN_PACKAGE.replace("/home/u", "/home/\\u0000u");
        for (name, text) in [
            ("args", direct_args),
            ("separator", direct_separator),
            ("root", package),
        ] {
            assert!(
                matches!(
                    LaunchRecord::decode(text.as_bytes(), false),
                    Err(RecordError::NulByte(_))
                ),
                "{name}: {text}"
            );
        }
    }

    /// `tier = project` holds exactly when `project_dir` is present and absolute.
    #[test]
    fn contract_toolchain_tier_mismatch_is_refused() {
        let project_without_root = toolchain(ToolchainTier::Project, None, None);
        let global_with_root = toolchain(ToolchainTier::Global, Some("/work/app"), None);
        assert_eq!(project_without_root.validate(false), Err(RecordError::TierMismatch));
        assert_eq!(global_with_root.validate(false), Err(RecordError::TierMismatch));
        assert!(matches!(
            toolchain(ToolchainTier::Project, Some("work/app"), None).validate(false),
            Err(RecordError::NotAbsolute(_))
        ));
        assert_eq!(
            toolchain(ToolchainTier::Project, Some("/work/app"), Some(OCX_PATH)).validate(false),
            Ok(())
        );
        assert_eq!(toolchain(ToolchainTier::Global, None, None).validate(false), Ok(()));
    }

    /// `ocx_path`, when present, is absolute and not a batch file.
    #[test]
    fn contract_toolchain_ocx_is_absolute_and_not_a_batch_file() {
        let relative = toolchain(ToolchainTier::Global, None, Some("bin/ocx"));
        let batch = toolchain(ToolchainTier::Global, None, Some("C:\\tools\\ocx.cmd"));
        assert!(matches!(relative.validate(true), Err(RecordError::NotAbsolute(_))));
        assert!(batch.validate(true).is_err());
    }

    /// `package_root` is absolute on any host; `deferred.identifier` is pinned.
    #[test]
    fn contract_package_root_is_absolute_and_identifier_is_pinned() {
        let relative = PackageRecord {
            kind: LaunchKind::Package,
            schema_version: 1,
            package_root: "packages/p".into(),
        };
        assert!(matches!(relative.validate(false), Err(RecordError::NotAbsolute(_))));
        assert!(matches!(relative.validate(true), Err(RecordError::NotAbsolute(_))));
        let unpinned = DeferredRecord {
            kind: LaunchKind::Deferred,
            schema_version: 1,
            identifier: "ocx.sh/kitware/cmake:3.31.6".into(),
        };
        assert!(matches!(unpinned.validate(false), Err(RecordError::NotPinned(_))));
        assert_eq!(golden_package().validate(false), Ok(()));
        assert_eq!(golden_deferred().validate(false), Ok(()));
    }

    /// The record path drops one `.exe` (any case) on Windows only.
    #[test]
    fn contract_record_path_for_windows_drops_the_exe() {
        assert_eq!(record_path_for("C:\\a\\cmake.exe", true), "C:\\a\\cmake.launch");
        assert_eq!(record_path_for("C:\\a\\CMAKE.EXE", true), "C:\\a\\CMAKE.launch");
        assert_eq!(record_path_for("C:/a/cmake.exe.exe", true), "C:/a/cmake.exe.launch");
        assert_eq!(record_path_for("cmake", true), "cmake.launch");
    }

    #[test]
    fn contract_record_path_for_unix_keeps_the_name() {
        assert_eq!(record_path_for("/a/foo.exe", false), "/a/foo.exe.launch");
        assert_eq!(record_path_for("/a/foo", false), "/a/foo.launch");
        assert_eq!(record_path_for("/a.exe/foo", false), "/a.exe/foo.launch");
    }

    /// `peek_kind` reads the `kind` of any object holding a valid one and validates nothing else.
    #[test]
    fn contract_peek_kind_ignores_every_other_key() {
        for (text, record) in goldens() {
            assert_eq!(peek_kind(text.as_bytes()), Some(record.kind()), "{text}");
        }
        let later = GOLDEN_PACKAGE.replace(r#""schema_version":1"#, r#""schema_version":2,"future":[1,2]"#);
        assert_eq!(peek_kind(later.as_bytes()), Some(LaunchKind::Package));
    }

    #[test]
    fn contract_peek_kind_is_none_without_a_valid_kind() {
        for text in [
            "",
            "not json",
            "[]",
            r#"{"schema_version":1}"#,
            r#"{"type":"launcher"}"#,
            r#"{"type":7}"#,
        ] {
            assert_eq!(peek_kind(text.as_bytes()), None, "{text:?}");
        }
    }

    /// A derived struct reads a JSON array positionally; a record must still be an object.
    #[test]
    fn contract_decode_and_peek_refuse_a_json_array() {
        let array = r#"["package",1,"/home/u"]"#;
        assert_eq!(peek_kind(array.as_bytes()), None);
        assert!(matches!(
            LaunchRecord::decode(array.as_bytes(), false),
            Err(RecordError::Malformed(_))
        ));
    }

    /// Absolute means `/`, a drive letter or a UNC prefix on every host; a lone backslash is neither.
    #[test]
    fn contract_package_root_absolute_forms_are_host_independent() {
        for (root, absolute) in [
            ("/p", true),
            ("C:\\p", true),
            ("C:/p", true),
            ("\\\\server\\share", true),
            ("\\p", false),
            ("C:p", false),
            ("p", false),
        ] {
            let record = PackageRecord {
                kind: LaunchKind::Package,
                schema_version: 1,
                package_root: root.into(),
            };
            assert_eq!(record.validate(false).is_ok(), absolute, "{root}");
        }
    }

    /// On Windows a path with no drive or share (`\p`, `/p`) names a file on the current drive, so every absolute path
    /// field of every home kind refuses it; the forms that name one drive or share stay.
    #[test]
    fn a_windows_record_refuses_a_path_on_the_current_drive() {
        for (path, qualified) in [
            ("C:\\p", true),
            ("C:/p", true),
            ("\\\\server\\share", true),
            ("//server/share", true),
            ("\\p", false),
            ("/p", false),
            ("C:p", false),
            ("p", false),
        ] {
            let package = format!(r#"{{"type":"package","schema_version":1,"package_root":{path:?}}}"#);
            let project =
                format!(r#"{{"type":"toolchain","schema_version":1,"tier":"project","project_dir":{path:?}}}"#);
            let ocx = format!(r#"{{"type":"toolchain","schema_version":1,"tier":"global","ocx_path":{path:?}}}"#);
            for (field, text) in [("package_root", package), ("project_dir", project), ("ocx_path", ocx)] {
                let decoded = LaunchRecord::decode(text.as_bytes(), true);
                assert_eq!(decoded.is_ok(), qualified, "{field} {path}: {decoded:?}");
            }
        }
        // The same text on a Unix host is judged by the shared rule: a leading `/` is absolute.
        let rooted = r#"{"type":"package","schema_version":1,"package_root":"/p"}"#;
        assert!(LaunchRecord::decode(rooted.as_bytes(), false).is_ok());
    }
}
