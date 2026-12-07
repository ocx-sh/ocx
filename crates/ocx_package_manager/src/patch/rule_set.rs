// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Rule documents (`patch.v2`): the in-memory shape, the lenient reader of published bytes and the strict
//! authoring validation (ADR `adr_patch_config_v2.md` § 7.3, § 9.6).

use std::collections::BTreeSet;
use std::path::Path;

use ocx_oci::PackageRef;
pub use ocx_script::matching::{CompiledMatcher, Field, Kind, MatchSubject, Unevaluable};
use serde::{Deserialize, Serialize};

pub(crate) mod parsed;

/// How a rule that matched demands its companions (§ 7.4.5). Ordered `Optional < Required < Strict`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Mode {
    /// A companion that cannot be applied is skipped.
    Optional,
    /// A companion that cannot be applied fails the command.
    Required,
    /// A rule that cannot be evaluated fails the command.
    Strict,
}

/// A parsed rule document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleSet {
    /// The rule-document API level the document was written for.
    pub api: u32,
    /// The rules in document order.
    pub rules: Vec<Rule>,
}

/// One rule of a [`RuleSet`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// Unique within the document.
    pub name: String,
    /// See [`Mode`].
    pub mode: Mode,
    /// The companion packages the rule applies.
    pub packages: Vec<PackageRef>,
    /// Every matcher must hold.
    pub when: Vec<Matcher>,
    /// No matcher may hold.
    pub unless: Vec<Matcher>,
}

/// One condition of a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Matcher {
    /// A declared condition over a subject field.
    Declared {
        /// The subject field the condition reads.
        field: Field,
        /// How `values` are compared with the field.
        kind: Kind,
        /// The literals to compare with.
        values: Vec<String>,
        /// What `values` settle on their own, worked out at read time.
        compiled: CompiledMatcher,
    },
    /// An inline Starlark matcher.
    Script {
        /// The file name the script was authored under, for reports.
        display_name: String,
        /// The script text.
        source: String,
    },
    /// Holds for every package; reads no field and takes no values.
    Always,
    /// Something this ocx cannot read; evaluates to a cannot-evaluate mark, never to an error.
    Invalid {
        /// The mark reported.
        mark: Unevaluable,
        /// What was unreadable, escaped and truncated at rendering.
        detail: String,
    },
}

impl Matcher {
    /// A declared condition, with the work that depends only on `values` done now.
    pub fn declared(field: Field, kind: Kind, values: Vec<String>) -> Self {
        let compiled = CompiledMatcher::new(&field, kind, &values);
        Self::Declared {
            field,
            kind,
            values,
            compiled,
        }
    }
}

/// Cap of § 13.2: one rule document, scripts inlined.
pub const MAX_DOCUMENT_BYTES: usize = 1024 * 1024;
/// Cap of § 13.2: the rule sets one compose reads.
pub const MAX_TOTAL_RULE_SET_BYTES: usize = 4 * 1024 * 1024;

/// A published rule document that cannot be read, or an authored one that fails validation.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum RuleSetError {
    /// The bytes are not UTF-8, or not valid TOML.
    #[error("rule document {detail}; the source must be republished, ask its author")]
    #[exit(
        DataError,
        slug = "rule_set_invalid",
        summary = "A rule document is invalid; fix it and push it again"
    )]
    Malformed {
        /// What is wrong, phrased to follow "rule document".
        detail: String,
    },
    /// A size or count cap of § 13.2 is exceeded, or authoring validation failed.
    #[error("rule document is invalid: {detail}")]
    #[exit(
        DataError,
        slug = "rule_set_invalid",
        summary = "A rule document is invalid; fix it and push it again"
    )]
    Invalid {
        /// The first violation, naming the rule and key.
        detail: String,
    },
}

/// A non-fatal finding of [`publish`] (§ 7.3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lint {
    /// Stable lint code.
    pub code: &'static str,
    /// The rule the finding is about.
    pub rule: String,
    /// The sentence shown to the author.
    pub message: String,
}

/// The `api` generation this release reads and writes.
pub const SUPPORTED_API: u32 = 1;
const MAX_RULES: usize = 256;
const MAX_PACKAGES: usize = 64;
const MAX_MATCHERS: usize = 32;

const DOCUMENT_KEYS: [&str; 2] = ["api", "rule"];
const RULE_KEYS: [&str; 5] = ["name", "mode", "packages", "when", "unless"];
const MATCHER_KEYS: [&str; 5] = ["on", "match", "values", "script", "script_source"];

fn invalid(detail: impl Into<String>) -> RuleSetError {
    RuleSetError::Invalid { detail: detail.into() }
}

/// Refuses a compose whose rule sets together exceed [`MAX_TOTAL_RULE_SET_BYTES`] (§ 13.2).
pub fn check_total_bytes(sizes: impl IntoIterator<Item = usize>) -> Result<(), RuleSetError> {
    let total: usize = sizes.into_iter().sum();
    if total > MAX_TOTAL_RULE_SET_BYTES {
        return Err(invalid(format!(
            "rule sets total {total} bytes, over the {MAX_TOTAL_RULE_SET_BYTES} byte cap"
        )));
    }
    Ok(())
}

fn parse_table(bytes: &[u8]) -> Result<toml::Table, RuleSetError> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(invalid(format!("document is over the {MAX_DOCUMENT_BYTES} byte cap")));
    }
    let text = std::str::from_utf8(bytes).map_err(|e| RuleSetError::Malformed {
        detail: format!("is not UTF-8: {e}"),
    })?;
    text.parse::<toml::Table>().map_err(|e| RuleSetError::Malformed {
        detail: format!("is not valid TOML: {}", e.message()),
    })
}

fn parse_mode(text: &str) -> Option<Mode> {
    match text {
        "strict" => Some(Mode::Strict),
        "required" => Some(Mode::Required),
        "optional" => Some(Mode::Optional),
        _ => None,
    }
}

fn parse_kind(text: &str) -> Option<Kind> {
    match text {
        "literal" => Some(Kind::Literal),
        "glob" => Some(Kind::Glob),
        "version" => Some(Kind::Version),
        "present" => Some(Kind::Present),
        _ => None,
    }
}

fn unreadable(mark: Unevaluable, detail: impl Into<String>) -> Matcher {
    Matcher::Invalid {
        mark,
        detail: detail.into(),
    }
}

/// `values`: a string or an array of strings. `None` for any other shape.
fn string_or_list(value: Option<&toml::Value>) -> Option<Vec<String>> {
    match value {
        None => Some(Vec::new()),
        Some(toml::Value::String(text)) => Some(vec![text.clone()]),
        Some(toml::Value::Array(items)) => items.iter().map(|v| v.as_str().map(str::to_owned)).collect(),
        Some(_) => None,
    }
}

fn check_values_caps(values: &[String]) -> Result<(), RuleSetError> {
    if values.len() > ocx_script::matching::MAX_VALUES_PER_MATCHER {
        return Err(invalid("a matcher has more than 256 values"));
    }
    if values.iter().any(|v| v.len() > ocx_script::matching::MAX_VALUE_BYTES) {
        return Err(invalid("a matcher value is longer than 512 bytes"));
    }
    Ok(())
}

fn check_script_caps(count: &mut usize, source: &str) -> Result<(), RuleSetError> {
    *count += 1;
    ocx_script::matcher::check_script_matcher_count(*count).map_err(|_| invalid("more than 32 script matchers"))?;
    if source.len() > ocx_script::matcher::MAX_SCRIPT_SOURCE_BYTES {
        return Err(invalid("a script is longer than 16 KiB"));
    }
    Ok(())
}

fn read_matcher(table: &toml::Table, scripts: &mut usize) -> Result<Matcher, RuleSetError> {
    if let Some(key) = table.keys().find(|k| !MATCHER_KEYS.contains(&k.as_str())) {
        return Ok(unreadable(Unevaluable::UnknownParameter, format!("unknown key {key}")));
    }
    let Some(kind_text) = table.get("match").and_then(toml::Value::as_str) else {
        return Ok(unreadable(
            Unevaluable::InvalidValue,
            "match is missing or not a string",
        ));
    };
    if kind_text == "always" {
        return Ok(if table.len() == 1 {
            Matcher::Always
        } else {
            unreadable(Unevaluable::InvalidValue, "an always matcher takes no other key")
        });
    }
    if kind_text == "script" {
        let source = table.get("script_source");
        // Counted before any early return, so unreadable script matchers still hit the cap.
        let source_text = source.and_then(toml::Value::as_str).unwrap_or_default();
        check_script_caps(scripts, source_text)?;
        if table.contains_key("on") || table.contains_key("values") {
            return Ok(unreadable(
                Unevaluable::InvalidValue,
                "a script matcher takes no on or values",
            ));
        }
        return Ok(match source {
            Some(toml::Value::String(source)) => Matcher::Script {
                display_name: table
                    .get("script")
                    .and_then(toml::Value::as_str)
                    .unwrap_or("script")
                    .to_owned(),
                source: source.clone(),
            },
            _ => unreadable(Unevaluable::InvalidValue, "script matcher carries no script_source"),
        });
    }
    let Some(kind) = parse_kind(kind_text) else {
        return Ok(unreadable(
            Unevaluable::UnknownKind,
            format!("unknown kind {kind_text}"),
        ));
    };
    if table.contains_key("script") || table.contains_key("script_source") {
        return Ok(unreadable(
            Unevaluable::InvalidValue,
            "only a script matcher carries a script",
        ));
    }
    let Some(on) = table.get("on").and_then(toml::Value::as_str) else {
        return Ok(unreadable(Unevaluable::InvalidValue, "on is missing or not a string"));
    };
    let field = match ocx_script::matching::parse_field(on) {
        Ok(field) => field,
        Err(mark) => return Ok(unreadable(mark, format!("unusable field {on}"))),
    };
    let Some(values) = string_or_list(table.get("values")) else {
        return Ok(unreadable(
            Unevaluable::InvalidValue,
            "values must be a string or a list of strings",
        ));
    };
    check_values_caps(&values)?;
    Ok(Matcher::declared(field, kind, values))
}

fn read_matchers(rule: &toml::Table, key: &str, scripts: &mut usize) -> Result<Vec<Matcher>, RuleSetError> {
    let items = match rule.get(key) {
        None => return Ok(Vec::new()),
        Some(toml::Value::Array(items)) => items,
        Some(_) => {
            return Ok(vec![unreadable(
                Unevaluable::InvalidValue,
                format!("{key} is not a list"),
            )]);
        }
    };
    if items.len() > MAX_MATCHERS {
        return Err(invalid(format!("{key} has more than {MAX_MATCHERS} matchers")));
    }
    items
        .iter()
        .map(|item| match item {
            toml::Value::Table(table) => read_matcher(table, scripts),
            _ => Ok(unreadable(
                Unevaluable::InvalidValue,
                format!("{key} entry is not a table"),
            )),
        })
        .collect()
}

type Poison = (Unevaluable, String);

fn read_rule(
    index: usize,
    table: &toml::Table,
    document: Option<&Poison>,
    scripts: &mut usize,
) -> Result<Rule, RuleSetError> {
    let mut poison: Option<Poison> = document.cloned();
    let mut taint = |mark, detail: String| {
        poison.get_or_insert((mark, detail));
    };
    if let Some(key) = table.keys().find(|k| !RULE_KEYS.contains(&k.as_str())) {
        taint(Unevaluable::UnknownParameter, format!("unknown rule key {key}"));
    }
    let name = match table.get("name") {
        Some(toml::Value::String(name)) => name.clone(),
        _ => {
            taint(Unevaluable::InvalidValue, "name is missing or not a string".to_owned());
            format!("rule-{index}")
        }
    };
    // `mode` is read first and on its own so it applies even when the rest of the rule is unreadable.
    let mode = match table.get("mode") {
        None => Mode::Required,
        Some(toml::Value::String(text)) => parse_mode(text).unwrap_or_else(|| {
            taint(Unevaluable::UnknownParameter, format!("unknown mode {text}"));
            Mode::Required
        }),
        Some(_) => {
            taint(Unevaluable::InvalidValue, "mode is not a string".to_owned());
            Mode::Required
        }
    };
    let mut packages = Vec::new();
    match table.get("packages") {
        Some(toml::Value::Array(items)) if (1..=MAX_PACKAGES).contains(&items.len()) => {
            for item in items {
                match item.as_str().map(PackageRef::parse) {
                    Some(Ok(package)) => packages.push(package),
                    _ => taint(
                        Unevaluable::InvalidValue,
                        "a package is not a companion reference".to_owned(),
                    ),
                }
            }
        }
        Some(toml::Value::Array(items)) if items.len() > MAX_PACKAGES => {
            return Err(invalid(format!("rule {name} names more than {MAX_PACKAGES} packages")));
        }
        _ => taint(
            Unevaluable::InvalidValue,
            "packages is missing, empty or not a list".to_owned(),
        ),
    }
    let mut when = read_matchers(table, "when", scripts)?;
    let mut unless = read_matchers(table, "unless", scripts)?;
    if when.is_empty() {
        // A rule without a `when` would match every package; unreadable is the safe reading.
        taint(Unevaluable::InvalidValue, "when is missing or empty".to_owned());
    }
    if let Some((mark, detail)) = poison {
        when = vec![unreadable(mark, detail)];
        unless = Vec::new();
    }
    Ok(Rule {
        name,
        mode,
        packages,
        when,
        unless,
    })
}

/// Lenient read of a published document: unknown input becomes [`Matcher::Invalid`]; only bytes that are not
/// UTF-8 TOML or that exceed a cap of § 7.3.2 are an error.
pub fn read_published(bytes: &[u8], supported_api: u32) -> Result<RuleSet, RuleSetError> {
    let table = parse_table(bytes)?;
    let (api, mut document) = match table.get("api") {
        Some(toml::Value::Integer(n)) if *n >= 1 && *n <= i64::from(u32::MAX) => {
            let api = *n as u32;
            let mark =
                (api > supported_api).then(|| (Unevaluable::UnsupportedApi, format!("api {api} is not supported")));
            (api, mark)
        }
        _ => (
            0,
            Some((
                Unevaluable::InvalidValue,
                "api is missing, zero or not an integer".to_owned(),
            )),
        ),
    };
    if document.is_none()
        && let Some(key) = table.keys().find(|k| !DOCUMENT_KEYS.contains(&k.as_str()))
    {
        document = Some((Unevaluable::UnknownParameter, format!("unknown document key {key}")));
    }
    let empty = Vec::new();
    let items = match table.get("rule") {
        None => &empty,
        Some(toml::Value::Array(items)) => items,
        Some(_) => return Err(invalid("rule is not an array of tables")),
    };
    if items.len() > MAX_RULES {
        return Err(invalid(format!("more than {MAX_RULES} rules")));
    }
    let mut scripts = 0;
    let mut rules = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let toml::Value::Table(rule) = item else {
            return Err(invalid("rule is not an array of tables"));
        };
        let rule = read_rule(index, rule, document.as_ref(), &mut scripts)?;
        // Checked before the name is echoed anywhere: it is attacker-controlled bytes until it matches.
        if !name_ok(&rule.name) {
            return Err(invalid(format!(
                "rule {}: name must match [a-z0-9][a-z0-9_-]{{0,63}}",
                index + 1
            )));
        }
        if rules.iter().any(|seen: &Rule| seen.name == rule.name) {
            return Err(invalid(format!("rule {}: name is not unique", rule.name)));
        }
        rules.push(rule);
    }
    Ok(RuleSet { api, rules })
}

fn require_values(table: &toml::Table, label: &str) -> Result<Vec<String>, RuleSetError> {
    let values = string_or_list(table.get("values"))
        .ok_or_else(|| invalid(format!("{label}: values must be a string or a list of strings")))?;
    if values.is_empty() {
        return Err(invalid(format!("{label}: values are missing or empty")));
    }
    check_values_caps(&values)?;
    Ok(values)
}

/// `<algorithm>:<lowercase hex>` with the algorithm's full digest length.
fn digest_spelling_ok(value: &str) -> bool {
    let Some((algorithm, hex)) = value.split_once(':') else {
        return false;
    };
    let length = match algorithm {
        "sha256" => 64,
        "sha384" => 96,
        "sha512" => 128,
        _ => return false,
    };
    hex.len() == length && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

fn script_file_name_ok(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':', '\0']) && !name.contains("..")
}

fn inline_script(name: &str, base_dir: &Path) -> Result<String, RuleSetError> {
    if !script_file_name_ok(name) {
        return Err(invalid(format!("script name {name:?} must be a plain file name")));
    }
    let path = base_dir.join(name);
    let meta = std::fs::symlink_metadata(&path).map_err(|e| invalid(format!("script {name}: {e}")))?;
    if !meta.is_file() {
        return Err(invalid(format!("script {name} is not a regular file")));
    }
    if meta.len() > ocx_script::matcher::MAX_SCRIPT_SOURCE_BYTES as u64 {
        return Err(invalid(format!("script {name} is longer than 16 KiB")));
    }
    std::fs::read_to_string(&path).map_err(|e| invalid(format!("script {name}: {e}")))
}

/// Validates one authored matcher in place; returns `(on, kind)` for the lint.
fn validate_matcher(
    label: &str,
    table: &mut toml::Table,
    base_dir: &Path,
    scripts: &mut usize,
) -> Result<(Option<String>, String), RuleSetError> {
    if let Some(key) = table.keys().find(|k| !MATCHER_KEYS.contains(&k.as_str())) {
        return Err(invalid(format!("{label}: unknown key {key}")));
    }
    let kind_text = table
        .get("match")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| invalid(format!("{label}: match is missing or not a string")))?
        .to_owned();
    if kind_text == "always" {
        if table.len() != 1 {
            return Err(invalid(format!("{label}: an always matcher takes no other key")));
        }
        return Ok((None, kind_text));
    }
    if kind_text == "script" {
        if table.contains_key("on") || table.contains_key("values") || table.contains_key("script_source") {
            return Err(invalid(format!("{label}: a script matcher takes only script")));
        }
        let name = table
            .get("script")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| invalid(format!("{label}: script is missing")))?
            .to_owned();
        let source = inline_script(&name, base_dir)?;
        check_script_caps(scripts, &source)?;
        table.insert("script_source".to_owned(), toml::Value::String(source));
        return Ok((None, kind_text));
    }
    let kind = parse_kind(&kind_text).ok_or_else(|| invalid(format!("{label}: unknown kind {kind_text}")))?;
    if table.contains_key("script") || table.contains_key("script_source") {
        return Err(invalid(format!("{label}: only a script matcher carries a script")));
    }
    let on = table
        .get("on")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| invalid(format!("{label}: on is missing or not a string")))?
        .to_owned();
    let field = ocx_script::matching::parse_field(&on)
        .map_err(|mark| invalid(format!("{label}: field {on} is unusable ({})", mark.as_str())))?;
    let on_package = matches!(field, Field::PackageIdentifier | Field::PackageDigest);
    match kind {
        Kind::Present => {
            if table.contains_key("values") {
                return Err(invalid(format!("{label}: present takes no values")));
            }
        }
        Kind::Version | Kind::Literal | Kind::Glob => {
            let values = require_values(table, label)?;
            if kind == Kind::Version {
                ocx_package::version_spec::VersionSpec::parse(values.iter().map(String::as_str))
                    .map_err(|e| invalid(format!("{label}: {e}")))?;
            }
            if field == Field::PackageDigest && (kind != Kind::Literal || !values.iter().all(|v| digest_spelling_ok(v)))
            {
                return Err(invalid(format!(
                    "{label}: package:digest takes literal values like sha256:<64 hex>, sha384:<96 hex> or sha512:<128 hex>"
                )));
            }
        }
    }
    if on_package && matches!(kind, Kind::Present | Kind::Version) {
        return Err(invalid(format!(
            "{label}: {kind_text} reads only annotation and fact fields"
        )));
    }
    Ok((Some(on), kind_text))
}

fn name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// The way to say "every package" in a required `when`; empty for any other list.
fn always_remedy(key: &str) -> &'static str {
    if key == "when" {
        "; a rule for every package says when = [{ match = \"always\" }]"
    } else {
        ""
    }
}

fn matcher_list<'a>(
    rule: &'a mut toml::Table,
    key: &str,
    label: &str,
    required: bool,
) -> Result<Vec<&'a mut toml::Table>, RuleSetError> {
    let Some(value) = rule.get_mut(key) else {
        return if required {
            Err(invalid(format!("{label}: {key} is missing{}", always_remedy(key))))
        } else {
            Ok(Vec::new())
        };
    };
    let toml::Value::Array(items) = value else {
        return Err(invalid(format!("{label}: {key} is not a list")));
    };
    if items.len() > MAX_MATCHERS {
        return Err(invalid(format!("{label}: more than {MAX_MATCHERS} {key} matchers")));
    }
    if required && items.is_empty() {
        return Err(invalid(format!("{label}: {key} is empty{}", always_remedy(key))));
    }
    items
        .iter_mut()
        .map(|item| match item {
            toml::Value::Table(table) => Ok(table),
            _ => Err(invalid(format!("{label}: a {key} entry is not a table"))),
        })
        .collect()
}

fn validate_rule(
    index: usize,
    rule: &mut toml::Table,
    base_dir: &Path,
    seen: &mut BTreeSet<String>,
    scripts: &mut usize,
    lints: &mut Vec<Lint>,
) -> Result<(), RuleSetError> {
    // The rule's name when it has a usable one, so a rule-level error reads like a matcher-level one.
    let label = match rule.get("name").and_then(toml::Value::as_str).filter(|n| name_ok(n)) {
        Some(name) => format!("rule {name}"),
        None => format!("rule {index}"),
    };
    if let Some(key) = rule.keys().find(|k| !RULE_KEYS.contains(&k.as_str())) {
        return Err(invalid(format!("{label}: unknown key {key}")));
    }
    let name = rule
        .get("name")
        .and_then(toml::Value::as_str)
        .filter(|n| name_ok(n))
        .ok_or_else(|| invalid(format!("{label}: name must match [a-z0-9][a-z0-9_-]{{0,63}}")))?
        .to_owned();
    let label = format!("rule {name}");
    if !seen.insert(name.clone()) {
        return Err(invalid(format!("{label}: name is not unique")));
    }
    if let Some(mode) = rule.get("mode")
        && mode.as_str().is_none_or(|m| parse_mode(m).is_none())
    {
        return Err(invalid(format!("{label}: mode must be strict, required or optional")));
    }
    match rule.get("packages") {
        Some(toml::Value::Array(items)) if (1..=MAX_PACKAGES).contains(&items.len()) => {
            if !items
                .iter()
                .all(|p| p.as_str().is_some_and(|p| PackageRef::parse(p).is_ok()))
            {
                return Err(invalid(format!("{label}: a package is not a companion reference")));
            }
        }
        _ => {
            return Err(invalid(format!(
                "{label}: packages must list 1 to {MAX_PACKAGES} companion references"
            )));
        }
    }
    let mut guarded = BTreeSet::new();
    for matcher in matcher_list(rule, "when", &label, true)? {
        if let (Some(on), kind) = validate_matcher(&label, matcher, base_dir, scripts)?
            && kind == "present"
        {
            guarded.insert(on);
        }
    }
    let mut unguarded = BTreeSet::new();
    let mut always_in_unless = false;
    for matcher in matcher_list(rule, "unless", &label, false)? {
        match validate_matcher(&label, matcher, base_dir, scripts)? {
            (None, kind) => always_in_unless |= kind == "always",
            (Some(on), _) if (on.starts_with("annotation:") || on.starts_with("fact:")) && !guarded.contains(&on) => {
                unguarded.insert(on);
            }
            _ => {}
        }
    }
    if always_in_unless {
        lints.push(Lint {
            code: "always_in_unless",
            rule: name.clone(),
            message: format!("{label}: unless holds an always matcher, so the rule can never apply"),
        });
    }
    for on in unguarded {
        lints.push(Lint {
            code: "unless_without_present_guard",
            rule: name.clone(),
            message: format!(
                "{label}: unless on {on} has no present guard in when, so packages without this value receive the companion"
            ),
        });
    }
    Ok(())
}

/// Strict authoring validation; returns the published TOML bytes with scripts inlined and `api` set, plus lints.
pub fn publish(authored: &[u8], base_dir: &Path) -> Result<(Vec<u8>, Vec<Lint>), RuleSetError> {
    let mut table = parse_table(authored)?;
    if let Some(key) = table.keys().find(|k| !DOCUMENT_KEYS.contains(&k.as_str())) {
        return Err(invalid(format!("unknown document key {key}")));
    }
    // Generation 1 is the only one that exists, so the lowest covering generation is 1; a lower declared
    // value is refused and a higher one names a generation this binary cannot validate.
    match table.get("api") {
        None => {}
        Some(toml::Value::Integer(n)) if *n == i64::from(SUPPORTED_API) => {}
        Some(_) => return Err(invalid(format!("api must be {SUPPORTED_API} or omitted"))),
    }
    table.insert("api".to_owned(), toml::Value::Integer(i64::from(SUPPORTED_API)));
    let Some(toml::Value::Array(rules)) = table.get_mut("rule") else {
        return Err(invalid("a rule document needs at least one rule"));
    };
    if rules.is_empty() || rules.len() > MAX_RULES {
        return Err(invalid(format!("a rule document needs 1 to {MAX_RULES} rules")));
    }
    let (mut seen, mut scripts, mut lints) = (BTreeSet::new(), 0, Vec::new());
    for (index, rule) in rules.iter_mut().enumerate() {
        let toml::Value::Table(rule) = rule else {
            return Err(invalid("rule is not an array of tables"));
        };
        validate_rule(index, rule, base_dir, &mut seen, &mut scripts, &mut lints)?;
    }
    let published = toml::to_string(&table).map_err(|e| invalid(e.to_string()))?;
    if published.len() > MAX_DOCUMENT_BYTES {
        return Err(invalid(format!("document is over the {MAX_DOCUMENT_BYTES} byte cap")));
    }
    Ok((published.into_bytes(), lints))
}

/// Document-level marks, known without a subject (reported by `patch sync` and `patch why`).
pub fn unsupported_rules(set: &RuleSet) -> Vec<(String, Unevaluable)> {
    set.rules
        .iter()
        .filter_map(|rule| {
            rule.when.iter().chain(&rule.unless).find_map(|matcher| match matcher {
                Matcher::Invalid { mark, .. } => Some((rule.name.clone(), *mark)),
                _ => None,
            })
        })
        .collect()
}

/// Every companion any rule names (GC roots, § 7.12.4).
pub fn named_companions(set: &RuleSet) -> BTreeSet<PackageRef> {
    set.rules
        .iter()
        .flat_map(|rule| rule.packages.iter().cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: &str = "registry.corp/ocx/companions/c:1";

    fn fixture(rel: &str) -> Vec<u8> {
        let path = ocx_test_support::data::data_dir()
            .join("patch_config_v2/rules")
            .join(rel);
        std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn rule(name: &str, extra: &str) -> String {
        format!(
            "[[rule]]\nname = \"{name}\"\npackages = [\"{C}\"]\n{extra}\n[[rule.when]]\non = \"package:identifier\"\nmatch = \"glob\"\nvalues = \"*\"\n"
        )
    }

    fn read(text: &str) -> RuleSet {
        read_published(text.as_bytes(), 1).expect("reads")
    }

    fn invalid_marks(rule: &Rule) -> Vec<Unevaluable> {
        rule.when
            .iter()
            .chain(&rule.unless)
            .filter_map(|m| match m {
                Matcher::Invalid { mark, .. } => Some(*mark),
                _ => None,
            })
            .collect()
    }

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    fn refused_names() -> Vec<String> {
        let refused = ocx_test_support::data::data_dir().join("patch_config_v2/rules/refused");
        std::fs::read_dir(refused)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn mode_order_optional_required_strict() {
        assert!(Mode::Optional < Mode::Required);
        assert!(Mode::Required < Mode::Strict);
        let mut modes = vec![Mode::Strict, Mode::Optional, Mode::Required];
        modes.sort();
        assert_eq!(modes, [Mode::Optional, Mode::Required, Mode::Strict]);
        assert_eq!(modes.iter().max(), Some(&Mode::Strict), "strictest wins (§ 7.4.6)");
    }

    #[test]
    fn reads_the_valid_published_fixture() {
        let set = read_published(&fixture("valid_published.toml"), 1).unwrap();
        assert_eq!(set.api, 1);
        assert_eq!(set.rules.len(), 2);
        assert_eq!(set.rules[0].mode, Mode::Strict);
        assert_eq!(set.rules[1].mode, Mode::Optional);
        assert_eq!(set.rules[0].when.len(), 2);
        assert_eq!(set.rules[0].unless.len(), 1);
        assert!(
            matches!(set.rules[1].when[0], Matcher::Script { ref display_name, .. } if display_name == "jdk_proxy.star")
        );
        assert!(set.rules.iter().all(|r| invalid_marks(r).is_empty()));
        assert!(unsupported_rules(&set).is_empty());
    }

    #[test]
    fn unknown_keys_scope_to_smallest_unit() {
        let matcher = format!(
            "{}[[rule.when]]\non = \"fact:a\"\nmatch = \"present\"\nflavour = 1\n",
            rule("one", "")
        );
        let set = read(&format!("api = 1\n{matcher}{}", rule("two", "")));
        assert_eq!(invalid_marks(&set.rules[0]), [Unevaluable::UnknownParameter]);
        assert!(
            matches!(set.rules[0].when[0], Matcher::Declared { .. }),
            "sibling matcher untouched"
        );
        assert!(invalid_marks(&set.rules[1]).is_empty(), "other rule untouched");

        let set = read(&format!("api = 1\n{}{}", rule("one", "colour = 1"), rule("two", "")));
        assert_eq!(set.rules[0].when.len(), 1);
        assert_eq!(invalid_marks(&set.rules[0]), [Unevaluable::UnknownParameter]);
        assert!(invalid_marks(&set.rules[1]).is_empty());

        let set = read(&format!(
            "api = 1\nextra = true\n{}{}",
            rule("one", ""),
            rule("two", "")
        ));
        assert!(
            set.rules
                .iter()
                .all(|r| invalid_marks(r) == [Unevaluable::UnknownParameter])
        );
    }

    #[test]
    fn unknown_mode_string_is_required_with_unknown_parameter() {
        let set = read_published(&fixture("refused/mode_unknown.toml"), 1).unwrap();
        assert_eq!(set.rules[0].mode, Mode::Required);
        assert_eq!(invalid_marks(&set.rules[0]), [Unevaluable::UnknownParameter]);
    }

    #[test]
    fn api_missing_zero_or_non_integer_invalid() {
        for name in ["api_missing", "api_zero", "api_not_integer"] {
            let set = read_published(&fixture(&format!("refused/{name}.toml")), 1).unwrap();
            assert_eq!(invalid_marks(&set.rules[0]), [Unevaluable::InvalidValue], "{name}");
        }
    }

    #[test]
    fn api_above_supported_all_rules_cannot_evaluate_with_raw_modes() {
        let text = format!(
            "api = 2\n{}{}",
            rule("one", "mode = \"strict\""),
            rule("two", "mode = \"optional\"")
        );
        let set = read(&text);
        assert_eq!(set.api, 2);
        assert_eq!(set.rules[0].mode, Mode::Strict);
        assert_eq!(set.rules[1].mode, Mode::Optional);
        assert!(
            set.rules
                .iter()
                .all(|r| invalid_marks(r) == [Unevaluable::UnsupportedApi])
        );
        assert_eq!(
            unsupported_rules(&set),
            [
                ("one".to_owned(), Unevaluable::UnsupportedApi),
                ("two".to_owned(), Unevaluable::UnsupportedApi)
            ]
        );
    }

    #[test]
    fn duplicate_rule_names_are_refused_at_read() {
        let err = read_published(&fixture("refused/name_duplicate.toml"), 1).unwrap_err();
        assert!(matches!(err, RuleSetError::Invalid { .. }), "{err}");
        assert!(err.to_string().contains("not unique"), "{err}");
    }

    #[test]
    fn a_rule_name_outside_the_grammar_is_refused_at_read() {
        let err = read_published(&fixture("refused/name_bad_pattern.toml"), 1).unwrap_err();
        assert!(matches!(err, RuleSetError::Invalid { .. }), "{err}");
        assert!(err.to_string().contains("[a-z0-9][a-z0-9_-]"), "{err}");

        // A name carrying terminal control bytes is refused without being echoed.
        let hostile = "api = 1\n[[rule]]\nname = \"x\\u001b]0;pwned\\u0007\"\npackages = [\"localhost:5000/c:1\"]\n";
        let err = read_published(hostile.as_bytes(), 1).unwrap_err().to_string();
        assert!(!err.contains('\u{1b}') && !err.contains('\u{7}'), "{err:?}");
        assert!(err.contains("rule 1"), "{err}");
    }

    #[test]
    fn malformed_messages_name_the_real_cause_and_remedy() {
        let toml = read_published(&fixture("refused/not_toml.toml"), 1)
            .unwrap_err()
            .to_string();
        assert!(toml.contains("is not valid TOML") && !toml.contains("UTF-8"), "{toml}");
        assert!(toml.contains("republished") && !toml.contains("patch sync"), "{toml}");
        let utf8 = read_published(&fixture("refused/not_utf8.toml"), 1)
            .unwrap_err()
            .to_string();
        assert!(utf8.contains("is not UTF-8"), "{utf8}");
    }

    #[test]
    fn publish_refuses_digest_literals_of_the_wrong_length_or_algorithm() {
        let doc = |value: &str| {
            format!(
                "{}[[rule.when]]\non = \"package:digest\"\nmatch = \"literal\"\nvalues = \"{value}\"\n",
                rule("r", "")
            )
        };
        for good in [
            format!("sha256:{}", "a".repeat(64)),
            format!("sha384:{}", "0".repeat(96)),
            format!("sha512:{}", "f".repeat(128)),
        ] {
            assert!(publish(doc(&good).as_bytes(), dir().path()).is_ok(), "{good}");
        }
        for bad in [
            format!("sha256:{}", "a".repeat(63)),
            format!("sha512:{}", "a".repeat(64)),
            format!("md5:{}", "a".repeat(32)),
            format!("sha256:{}", "A".repeat(64)),
        ] {
            assert!(publish(doc(&bad).as_bytes(), dir().path()).is_err(), "{bad}");
        }
    }

    #[test]
    fn rule_level_errors_name_the_rule_like_matcher_errors() {
        let err = publish(rule("x", "colour = 1").as_bytes(), dir().path())
            .unwrap_err()
            .to_string();
        assert!(err.contains("rule x:"), "{err}");
    }

    #[test]
    fn unreadable_bytes_are_the_only_lenient_read_errors() {
        for name in ["not_toml", "not_utf8"] {
            let err = read_published(&fixture(&format!("refused/{name}.toml")), 1).unwrap_err();
            assert!(matches!(err, RuleSetError::Malformed { .. }), "{name}");
        }
        for name in refused_names() {
            if [
                "not_toml.toml",
                "not_utf8.toml",
                "name_duplicate.toml",
                "name_bad_pattern.toml",
            ]
            .contains(&name.as_str())
            {
                continue;
            }
            read_published(&fixture(&format!("refused/{name}")), 1).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn script_without_source_is_invalid_for_that_matcher() {
        let set = read(&format!(
            "api = 1\n[[rule]]\nname = \"r\"\npackages = [\"{C}\"]\n[[rule.when]]\nmatch = \"script\"\nscript = \"x.star\"\n"
        ));
        assert_eq!(invalid_marks(&set.rules[0]), [Unevaluable::InvalidValue]);
    }

    #[test]
    fn named_companions_include_unreadable_rules() {
        let set = read(&format!("api = 1\n{}{}", rule("one", ""), rule("two", "colour = 1")));
        assert_eq!(named_companions(&set), BTreeSet::from([PackageRef::parse(C).unwrap()]));
    }

    #[test]
    fn publish_inlines_scripts_sets_api_and_lints() {
        let base = dir();
        std::fs::write(base.path().join("jdk_proxy.star"), fixture("jdk_proxy.star")).unwrap();
        let (bytes, lints) = publish(&fixture("valid.toml"), base.path()).unwrap();
        let set = read_published(&bytes, 1).unwrap();
        assert_eq!(set.api, 1);
        let Matcher::Script { display_name, source } = &set.rules[1].when[0] else {
            panic!("script matcher expected");
        };
        assert_eq!(display_name, "jdk_proxy.star");
        assert_eq!(source.as_bytes(), fixture("jdk_proxy.star"));
        assert_eq!(
            set.rules[0],
            read_published(&fixture("valid_published.toml"), 1).unwrap().rules[0]
        );
        assert_eq!(lints.len(), 1, "{lints:?}");
        assert_eq!(lints[0].code, "unless_without_present_guard");
        assert!(!lints[0].rule.is_empty() && lints[0].message.starts_with(&format!("rule {}:", lints[0].rule)));
    }

    #[test]
    fn publish_lint_unless_without_present_guard() {
        let doc = |guard: &str| {
            format!(
                "api = 1\n[[rule]]\nname = \"r\"\npackages = [\"{C}\"]\n{guard}[[rule.unless]]\non = \"annotation:com.corp.flavor\"\nmatch = \"literal\"\nvalues = \"x\"\n"
            )
        };
        let when_present = |on: &str| format!("[[rule.when]]\non = \"{on}\"\nmatch = \"present\"\n");
        let (_, lints) = publish(doc(&when_present("annotation:com.corp.other")).as_bytes(), dir().path()).unwrap();
        assert_eq!(lints.len(), 1, "a guard on another field does not count");
        let (_, lints) = publish(
            doc(&when_present("annotation:com.corp.flavor")).as_bytes(),
            dir().path(),
        )
        .unwrap();
        assert!(lints.is_empty(), "{lints:?}");
    }

    fn always_doc(extra_when: &str, unless: &str) -> String {
        format!(
            "api = 1\n[[rule]]\nname = \"r\"\npackages = [\"{C}\"]\n[[rule.when]]\nmatch = \"always\"\n{extra_when}{unless}"
        )
    }

    #[test]
    fn always_reads_as_its_own_matcher() {
        let set = read(&always_doc("", ""));
        assert_eq!(set.rules[0].when, [Matcher::Always]);
        assert!(invalid_marks(&set.rules[0]).is_empty());
        assert!(unsupported_rules(&set).is_empty());
    }

    #[test]
    fn always_with_another_key_is_invalid_for_that_matcher() {
        for extra in ["on = \"fact:a\"\n", "values = \"x\"\n", "script = \"x.star\"\n"] {
            let set = read(&always_doc(extra, ""));
            assert_eq!(invalid_marks(&set.rules[0]), [Unevaluable::InvalidValue], "{extra}");
        }
    }

    #[test]
    fn publish_accepts_always_and_it_reads_back() {
        let (bytes, lints) = publish(always_doc("", "").as_bytes(), dir().path()).unwrap();
        assert!(lints.is_empty(), "{lints:?}");
        assert_eq!(read_published(&bytes, 1).unwrap().rules[0].when, [Matcher::Always]);
    }

    #[test]
    fn publish_lints_always_in_unless_only() {
        let unless = "[[rule.unless]]\nmatch = \"always\"\n";
        let (_, lints) = publish(always_doc("", unless).as_bytes(), dir().path()).unwrap();
        assert_eq!(lints.len(), 1, "{lints:?}");
        assert_eq!(lints[0].code, "always_in_unless");
        assert_eq!(lints[0].rule, "r");
        let (_, lints) = publish(always_doc("", "").as_bytes(), dir().path()).unwrap();
        assert!(lints.iter().all(|l| l.code != "always_in_unless"));
    }

    #[test]
    fn publish_refuses_always_with_another_key() {
        for extra in ["on = \"fact:a\"\n", "values = \"x\"\n"] {
            let err = publish(always_doc(extra, "").as_bytes(), dir().path()).unwrap_err();
            assert!(
                err.to_string().contains("an always matcher takes no other key"),
                "{err}"
            );
        }
    }

    #[test]
    fn a_missing_or_empty_when_names_the_always_remedy() {
        let head = format!("api = 1\n[[rule]]\nname = \"r\"\npackages = [\"{C}\"]\n");
        for (extra, cause) in [("", "when is missing"), ("when = []\n", "when is empty")] {
            let err = publish(format!("{head}{extra}").as_bytes(), dir().path())
                .unwrap_err()
                .to_string();
            assert!(err.contains(cause), "{err}");
            assert!(err.contains("when = [{ match = \"always\" }]"), "{err}");
        }
    }

    #[test]
    fn publish_sets_api_and_refuses_lower_declared_api() {
        let (bytes, _) = publish(rule("r", "").as_bytes(), dir().path()).unwrap();
        assert_eq!(read_published(&bytes, 1).unwrap().api, 1);
        for name in ["api_zero", "api_not_integer"] {
            let err = publish(&fixture(&format!("refused/{name}.toml")), dir().path()).unwrap_err();
            assert!(matches!(err, RuleSetError::Invalid { .. }), "{name}");
        }
    }

    #[test]
    fn publish_refuses_every_refused_fixture() {
        let base = dir();
        for name in refused_names() {
            if name == "api_missing.toml" {
                continue; // publish writes `api`; only the reader treats its absence as cannot-evaluate
            }
            let result = publish(&fixture(&format!("refused/{name}")), base.path());
            assert!(result.is_err(), "{name} must be refused");
        }
    }

    #[test]
    fn publish_refuses_unknown_keys_and_malformed_conditions() {
        for bad in [
            format!("extra = 1\n{}", rule("r", "")),
            rule("r", "colour = 1"),
            rule("r", "mode = 5"),
            format!(
                "{}[[rule.when]]\non = \"fact:a\"\nmatch = \"present\"\nflavour = 1\n",
                rule("r", "")
            ),
            format!(
                "{}[[rule.when]]\non = \"package:identifier\"\nmatch = \"present\"\n",
                rule("r", "")
            ),
            format!(
                "{}[[rule.when]]\non = \"fact:a\"\nmatch = \"version\"\nvalues = \">>1\"\n",
                rule("r", "")
            ),
        ] {
            assert!(publish(bad.as_bytes(), dir().path()).is_err(), "{bad}");
        }
    }

    #[test]
    fn script_inlining_refuses_symlink_traversal_and_separators() {
        let script = |name: &str| {
            format!(
                "[[rule]]\nname = \"r\"\npackages = [\"{C}\"]\n[[rule.when]]\nmatch = \"script\"\nscript = '{name}'\n"
            )
        };
        let base = dir();
        std::fs::write(base.path().join("ok.star"), "def match(ctx):\n    return yes()\n").unwrap();
        assert!(publish(script("ok.star").as_bytes(), base.path()).is_ok());
        for name in [
            "a/b.star",
            "a\\b.star",
            "..star",
            "../ok.star",
            "a:b.star",
            "",
            "missing.star",
        ] {
            assert!(publish(script(name).as_bytes(), base.path()).is_err(), "{name:?}");
        }
        #[cfg(unix)]
        {
            let outside = dir();
            std::fs::write(outside.path().join("secret.star"), "x").unwrap();
            std::os::unix::fs::symlink(outside.path().join("secret.star"), base.path().join("link.star")).unwrap();
            assert!(publish(script("link.star").as_bytes(), base.path()).is_err(), "symlink");
        }
    }

    fn cap_doc(rules: usize, packages: usize, when: usize, unless: usize, values: usize, value_len: usize) -> String {
        let mut out = String::from("api = 1\n");
        for r in 0..rules {
            let pkgs: Vec<_> = (0..packages).map(|p| format!("\"registry.corp/c{p}:1\"")).collect();
            out += &format!("[[rule]]\nname = \"r{r}\"\npackages = [{}]\n", pkgs.join(","));
            let vals: Vec<_> = (0..values)
                .map(|v| format!("\"{v:0>width$}\"", width = value_len))
                .collect();
            for _ in 0..when {
                out += &format!(
                    "[[rule.when]]\non = \"fact:a\"\nmatch = \"literal\"\nvalues = [{}]\n",
                    vals.join(",")
                );
            }
            for _ in 0..unless {
                out += "[[rule.unless]]\non = \"fact:a\"\nmatch = \"present\"\n";
            }
        }
        out
    }

    #[test]
    fn rule_document_caps_are_enforced_on_read_and_publish() {
        // (cap, over-cap document, at-cap document)
        let cases = [
            (
                "rules per document",
                cap_doc(257, 1, 1, 0, 1, 8),
                cap_doc(256, 1, 1, 0, 1, 8),
            ),
            (
                "packages per rule",
                cap_doc(1, 65, 1, 0, 1, 8),
                cap_doc(1, 64, 1, 0, 1, 8),
            ),
            (
                "matchers per when list",
                cap_doc(1, 1, 33, 0, 1, 8),
                cap_doc(1, 1, 32, 0, 1, 8),
            ),
            (
                "matchers per unless list",
                cap_doc(1, 1, 1, 33, 1, 8),
                cap_doc(1, 1, 1, 32, 1, 8),
            ),
            (
                "values per matcher",
                cap_doc(1, 1, 1, 0, 257, 8),
                cap_doc(1, 1, 1, 0, 256, 8),
            ),
            ("value length", cap_doc(1, 1, 1, 0, 1, 513), cap_doc(1, 1, 1, 0, 1, 512)),
        ];
        for (label, over, at) in cases {
            assert!(read_published(over.as_bytes(), 1).is_err(), "read: {label}");
            assert!(publish(over.as_bytes(), dir().path()).is_err(), "publish: {label}");
            assert!(read_published(at.as_bytes(), 1).is_ok(), "read at cap: {label}");
            assert!(publish(at.as_bytes(), dir().path()).is_ok(), "publish at cap: {label}");
        }
    }

    fn script_doc(count: usize, source: Option<&str>) -> String {
        let mut out = String::from("api = 1\n");
        for i in 0..count {
            out += &format!(
                "[[rule]]\nname = \"r{i}\"\npackages = [\"{C}\"]\n[[rule.when]]\nmatch = \"script\"\nscript = \"s.star\"\n"
            );
            if let Some(source) = source {
                out += &format!("script_source = '''{source}'''\n");
            }
        }
        out
    }

    #[test]
    fn script_caps_are_enforced_on_read_and_publish() {
        let big = "x".repeat(16 * 1024 + 1);
        assert!(read_published(script_doc(32, Some("x")).as_bytes(), 1).is_ok());
        assert!(
            read_published(script_doc(33, Some("x")).as_bytes(), 1).is_err(),
            "script matchers per document"
        );
        assert!(read_published(script_doc(1, Some(&"x".repeat(16 * 1024))).as_bytes(), 1).is_ok());
        assert!(
            read_published(script_doc(1, Some(&big)).as_bytes(), 1).is_err(),
            "script source"
        );

        let base = dir();
        std::fs::write(base.path().join("s.star"), "x").unwrap();
        assert!(publish(script_doc(32, None).as_bytes(), base.path()).is_ok());
        assert!(
            publish(script_doc(33, None).as_bytes(), base.path()).is_err(),
            "publish: script matchers"
        );
        std::fs::write(base.path().join("s.star"), &big).unwrap();
        assert!(
            publish(script_doc(1, None).as_bytes(), base.path()).is_err(),
            "publish: script source"
        );
    }

    #[test]
    fn document_over_one_mib_refused() {
        let text = format!("api = 1\n# {}\n{}", "x".repeat(MAX_DOCUMENT_BYTES), rule("r", ""));
        assert!(read_published(text.as_bytes(), 1).is_err());
        assert!(publish(text.as_bytes(), dir().path()).is_err());
    }

    #[test]
    fn total_rule_set_bytes_over_cap_refused() {
        assert!(check_total_bytes([MAX_TOTAL_RULE_SET_BYTES - 1, 1]).is_ok());
        let err = check_total_bytes([MAX_TOTAL_RULE_SET_BYTES, 1]).unwrap_err();
        assert!(matches!(err, RuleSetError::Invalid { .. }));
    }
}
