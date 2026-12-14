// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The authored shape of the two version-2 documents, for their published JSON schemas, and the index wire wrapper.
//!
//! The readers keep lenient in-memory types (`ocx_config::document`, `ocx_package_manager::patch::rule_set`) that
//! turn unreadable input into marks instead of errors, so those types cannot describe the wire form. These types
//! describe it, and the schema tests pin their keys to the readers' vocabulary.

use ocx_config::Config;
use schemars::JsonSchema;
use serde::Deserialize;

/// A `config.v2` document: the header keys a raw pre-pass reads, then every key of `config.toml`.
///
/// Unknown keys are ignored by the reader; the schema is where a typo shows.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(title = "OCX config document")]
pub struct ConfigDocumentV2 {
    /// Requirements the running OCX must meet before it applies any key of this document.
    ///
    /// Every document of a chain must pass. A key other than `ocx` fails the gate.
    #[serde(default)]
    pub requires: Option<RequiresTable>,

    /// Base documents, in order, as OCI references.
    ///
    /// One entry per repository: naming a repository twice is invalid. Read only in a published `config.v2`
    /// document; a local `config.toml` and a legacy payload ignore it.
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub extends: Vec<String>,

    /// Successor candidates, in order; each names a `config.v2` document to move to with `ocx config upgrade`.
    ///
    /// Read from the host's own root only, and at most eight entries (`ocx config push` refuses more).
    #[serde(default)]
    #[schemars(length(max = 8))]
    pub successor: Vec<Successor>,

    /// The `config.toml` keys, folded as they are today.
    #[serde(flatten)]
    pub config: Config,
}

/// The `[requires]` table of a config document.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct RequiresTable {
    /// A version requirement the running OCX version must satisfy, in the rule document's version grammar.
    ///
    /// A bound denotes its whole line: `>=0.7.0` admits `0.7.0-rc1` and development builds of `0.7.0`.
    #[serde(default)]
    pub ocx: Option<String>,
}

/// One `[[successor]]` entry.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct Successor {
    /// The OCI reference of the successor `config.v2` document.
    pub source: String,
}

/// A `patch.v2` rule document: the form an author writes and `ocx patch push` stores.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(title = "OCX patch rule document")]
pub struct RuleDocumentV2 {
    /// The matcher-interface generation the document needs; this release supports `1`.
    ///
    /// `ocx patch push` sets the lowest generation that covers what the document uses.
    #[schemars(range(min = 1))]
    pub api: u32,

    /// The rules, in order. At least 1 and at most 256.
    #[schemars(length(min = 1, max = 256))]
    pub rule: Vec<RuleEntry>,
}

/// One `[[rule]]` of a rule document.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct RuleEntry {
    /// The rule's name, unique within the document and shown in reasons and by `ocx patch why`.
    #[schemars(regex(pattern = r"^[a-z0-9][a-z0-9_-]{0,63}$"))]
    pub name: String,

    /// What a matched rule demands of its companions. Defaults to `required`.
    #[serde(default)]
    pub mode: Option<RuleMode>,

    /// The companion packages the rule applies when it matches, as literal OCI references. 1 to 64 entries.
    #[schemars(length(min = 1, max = 64))]
    pub packages: Vec<String>,

    /// Conditions that must all hold. Required, 1 to 32 entries; `ocx patch push` refuses a rule without `when`.
    #[schemars(length(min = 1, max = 32))]
    pub when: Vec<Condition>,

    /// Conditions of which any one removes the package. At most 32, with the same fields as `when`.
    #[serde(default)]
    #[schemars(length(max = 32))]
    pub unless: Vec<Condition>,
}

/// How a rule that matched demands its companions.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RuleMode {
    /// A companion that cannot be applied is skipped.
    Optional,
    /// A companion that cannot be applied fails the command.
    Required,
    /// A rule that cannot be evaluated fails the command.
    Strict,
}

/// One condition of a rule: a field, a kind and values; a script; or `always`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct Condition {
    /// The field the condition reads: `package:identifier`, `package:digest`, `annotation:<key>` or `fact:<name>`.
    ///
    /// Required for every kind except `always` and `script`.
    #[serde(default)]
    #[schemars(regex(
        pattern = r"^(package:identifier|package:digest|annotation:.{1,256}|fact:[a-z][a-z0-9_]{0,63})$"
    ))]
    pub on: Option<String>,

    /// How the field is compared with `values`.
    #[serde(rename = "match")]
    pub kind: ConditionKind,

    /// The values to compare with; a list means any of. At most 256 entries of at most 512 bytes each.
    ///
    /// Required for `literal`, `glob` and `version`; forbidden for `present`, `always` and `script`.
    ///
    /// On `package:digest` only `literal` is allowed, with `sha256`, `sha384` or `sha512` and the full-length
    /// lowercase hex: `sha256:` plus 64 digits, `sha384:` plus 96, `sha512:` plus 128. In a `glob`, `?`
    /// matches one character and `[set]` matches one character of the set.
    #[serde(default)]
    pub values: Option<ConditionValues>,

    /// The file name of the script beside the authored document, which `ocx patch push` inlines.
    ///
    /// A plain file name: no separator, no `:`, no `..`, not a symlink. The published form keeps it as a display name.
    #[serde(default)]
    pub script: Option<String>,

    /// The script text, as the published form stores it.
    ///
    /// `ocx patch push` inlines the script file's bytes unchanged, so line endings are published as authored and are not normalised.
    #[serde(default)]
    #[schemars(length(max = 16384))]
    pub script_source: Option<String>,
}

/// The kind of a condition.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ConditionKind {
    /// The field equals one of the values byte for byte.
    Literal,
    /// The field matches one of the glob patterns.
    Glob,
    /// The field, read as an OCX version, is admitted by one of the version lines or ranges.
    Version,
    /// The field exists, whatever its value.
    Present,
    /// Holds for every package.
    Always,
    /// A Starlark `match(ctx)` function decides.
    Script,
}

/// A string, or a list of strings of which any one suffices.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ConditionValues {
    /// One value.
    One(String),
    /// Any of these values.
    Many(Vec<String>),
}

/// The index wire: `config.json`, the `c/index.json` catalog and a `p/<ns>/<pkg>.json` root.
///
/// One wrapper so `$defs` carries every wire type of `ocx_index`. It is a schema root only and never a document on
/// the wire. The dispatch object (`p/<pkg>/o/<algo>/<hex>.json`) is a raw OCI image index and is not modelled.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(title = "OCX index wire")]
pub struct IndexWire {
    /// The index format's `config.json`.
    pub config: ocx_index::IndexFormatConfig,
    /// The signed catalog document `c/index.json`.
    pub catalog: ocx_index::CatalogDocument,
    /// One package root document.
    pub root: ocx_index::IndexRoot,
}
