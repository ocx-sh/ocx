// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The Rust backend: emits the `ocx-sdk` crate's sources from the IR.
//!
//! Owned emission, not a schema-to-Rust tool: structs with `Option` fields omitted when unset, open scalar
//! enums and tagged unions with an `Unknown` arm, and a union decoder that reads `type` first, so a known
//! tag with a malformed payload is an error rather than an unknown variant. Beside them: one function per
//! command, the exit registry with fail-closed success predicates, the env manifest, the version table and
//! the runtime. The runtime is fixed text (`templates/rust/*.rs`) copied verbatim. Generated files name each other
//! as `super::module`, so the crate root can be a module of another crate; only `serde` and `serde_json`
//! are needed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use crate::command_traits;
use crate::ir::{
    Arg, Command, EnumEntry, EnvVar, Field, Ir, Scalar, Shape, TypeDef, TypeRef, ValueKind, Variant, variant_name,
};
use crate::shape::{
    ChoiceType, ERROR_ROOT, GeneratedFile, MINIMUM_OCX, Mode, OWNED_GLOBALS, SUCCESS_STATUSES, args_name,
    choice_type_of, choice_types, classify, is_passthrough, is_required, pair_doc, sentence,
};

/// The crate root inside the output directory; every other file is a module it declares.
pub const CRATE_ROOT: &str = "lib.rs";

/// Names a generated type must not take: they would shadow what the emitted code refers to unqualified.
const RESERVED_TYPES: &[&str] = &[
    "Argv",
    "BTreeMap",
    "Box",
    "Deserialize",
    "Deserializer",
    "Error",
    "Fields",
    "Option",
    "Result",
    "Self",
    "Serialize",
    "Serializer",
    "String",
    "Value",
    "Vec",
];

/// Rust keywords; a wire name that is one becomes a raw identifier, unless a raw one is not allowed.
const KEYWORDS: &[&str] = &[
    "Self", "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro",
    "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return", "self", "static", "struct", "super",
    "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Keywords that cannot be raw identifiers.
const NO_RAW: &[&str] = &["Self", "crate", "self", "super"];

/// Methods of `Ocx` a command function must not take the name of.
const OCX_METHODS: &[&str] = &[
    "argv",
    "binary",
    "call",
    "call_empty",
    "call_outcome",
    "call_passthrough",
    "call_raw",
    "discover",
    "handshake",
    "new",
    "with_cancel",
    "with_env",
    "with_globals",
    "with_limits",
];

const LICENSE_HEADER: &str = "// SPDX-License-Identifier: Apache-2.0\n// Copyright 2026 The OCX Authors\n\n";

/// `is_secret` and its matcher as emitted into `env.rs`.
const IS_SECRET: &str = r#"/// Whether `name` is a public variable whose value must stay out of logs and `Debug`. A `{...}` in a declared
/// name stands for one or more characters, and names compare ignoring ASCII case, as the environment does on Windows.
#[must_use]
pub fn is_secret(name: &str) -> bool {
    PUBLIC.iter().any(|var| var.secret && matches_name(var.name, name))
}

fn matches_name(pattern: &str, name: &str) -> bool {
    let Some((literal, rest)) = pattern.split_once('{') else {
        return pattern.eq_ignore_ascii_case(name);
    };
    let Some((_, tail)) = rest.split_once('}') else {
        return false;
    };
    let (Some(head), Some(after)) = (name.get(..literal.len()), name.get(literal.len()..)) else {
        return false;
    };
    if !head.eq_ignore_ascii_case(literal) || after.is_empty() {
        return false;
    }
    after
        .char_indices()
        .skip(1)
        .map(|(index, _)| index)
        .chain(std::iter::once(after.len()))
        .any(|start| after.get(start..).is_some_and(|rest| matches_name(tail, rest)))
}
"#;

/// `EnvName` and `EnvPattern` as emitted into `env.rs`: the typed names of the public variables.
const ENV_NAMES: &str = r#"/// The name of one public environment variable. A value comes only from the constants of this module and from
/// [`EnvPattern::fill`], so a name the contract does not publish is a compile error.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnvName(Cow<'static, str>);

impl EnvName {
    pub(crate) const fn from_static(name: &'static str) -> Self {
        Self(Cow::Borrowed(name))
    }

    /// The name as the environment spells it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EnvName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A public variable whose name carries one `{...}` placeholder, such as one variable per registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnvPattern(&'static str);

impl EnvPattern {
    pub(crate) const fn from_static(pattern: &'static str) -> Self {
        Self(pattern)
    }

    /// The declared name, placeholder included.
    #[must_use]
    pub fn pattern(&self) -> &'static str {
        self.0
    }

    /// The name with the placeholder replaced by `segment`, exactly as given: the SDK neither changes the case nor
    /// the characters. For a registry, `ocx` reads the registry name with every character outside `[A-Za-z0-9]`
    /// replaced by `_` and the case kept, so `docker.io` is `docker_io`; computing that is the caller's job.
    #[must_use]
    pub fn fill(&self, segment: &str) -> EnvName {
        let (head, rest) = self.0.split_once('{').unwrap_or((self.0, ""));
        let tail = rest.split_once('}').map_or("", |(_, tail)| tail);
        EnvName(Cow::Owned(format!("{head}{segment}{tail}")))
    }
}

"#;

const WIRE: &str = include_str!("../templates/rust/wire.rs");
const SPAWN: &str = include_str!("../templates/rust/spawn.rs");
const RUNTIME: &str = include_str!("../templates/rust/runtime.rs");

/// The widest a generated line may be before rustfmt would break it.
const LINE_WIDTH: usize = 120;

/// Emits every source file, sorted by path. Two runs over the same IR are byte-identical.
pub fn generate(ir: &Ir) -> Vec<GeneratedFile> {
    let generator = Generator::new(ir);
    let mut files = vec![
        file("commands.rs", generator.commands()),
        file("contract.rs", generator.contract()),
        file("env.rs", generator.env()),
        file("exit.rs", generator.exit()),
        file(CRATE_ROOT, generator.root()),
        file("runtime.rs", RUNTIME.to_owned()),
        file("spawn.rs", SPAWN.to_owned()),
        file("types.rs", generator.types()),
        file("wire.rs", WIRE.to_owned()),
    ];
    files.sort_by(|left, right| left.path.cmp(&right.path));
    files
}

fn file(path: &str, contents: String) -> GeneratedFile {
    GeneratedFile {
        path: PathBuf::from(path),
        contents,
    }
}

struct Generator<'a> {
    ir: &'a Ir,
    /// Fields whose type closes a cycle through the type that holds them, and so need a `Box`.
    boxed: BTreeSet<BoxedField>,
}

/// `(type, union variant tag or empty, wire field name)`.
type BoxedField = (String, String, String);

impl<'a> Generator<'a> {
    fn new(ir: &'a Ir) -> Self {
        Self {
            ir,
            boxed: boxed_fields(ir),
        }
    }

    fn type_def(&self, definition: &TypeDef) -> String {
        match &definition.shape {
            Shape::Struct(fields) => self.struct_type(definition, fields),
            Shape::ScalarEnum { base, entries } => scalar_enum(definition, *base, entries),
            Shape::Union(variants) => self.union_type(definition, variants),
            Shape::Alias(target) => format!(
                "{}pub type {} = {};\n",
                doc(&definition.description, 0),
                type_name(&definition.name),
                rust_type(target)
            ),
        }
    }

    fn types(&self) -> String {
        let body = self
            .ir
            .types
            .iter()
            .map(|definition| self.type_def(definition))
            .collect::<Vec<_>>()
            .join("\n");
        let mut standard = Vec::new();
        if body.contains("BTreeMap<") {
            standard.push("use std::collections::BTreeMap;".to_owned());
        }
        let mut external = Vec::new();
        if body.contains("serialize_map") {
            external.push("use serde::de::Error as _;".to_owned());
            external.push("use serde::ser::SerializeMap;".to_owned());
        }
        let serde: Vec<&str> = ["Deserialize", "Deserializer", "Serialize", "Serializer"]
            .into_iter()
            .filter(|name| match *name {
                "Deserialize" => body.contains("Deserialize"),
                "Deserializer" => body.contains("Deserializer<"),
                "Serialize" => body.contains("Serialize"),
                _ => body.contains("Serializer>"),
            })
            .collect();
        if !serde.is_empty() {
            external.push(use_statement("serde", &serde));
        }
        if self.ir.types.iter().any(|definition| mentions_value(&definition.shape)) {
            external.push("use serde_json::Value;".to_owned());
        }
        let wire: Vec<&str> = ["Unknowns", "field", "payload", "sealed::Sealed"]
            .into_iter()
            .filter(|name| match *name {
                "field" => body.contains("field(pointer, out"),
                "payload" => body.contains("payload::<"),
                _ => true,
            })
            .collect();
        let local = vec![use_statement("super::wire", &wire)];
        source(
            "The types of the machine documents, decoded as `ocx` prints them.",
            &[standard, external, local],
            &body,
        )
    }

    fn struct_type(&self, definition: &TypeDef, fields: &[Field]) -> String {
        let name = type_name(&definition.name);
        let mut out = doc(&definition.description, 0);
        out.push_str("#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]\n");
        let bools = fields
            .iter()
            .filter(|field| self.field_type(&definition.name, "", field) == "bool")
            .count();
        if bools > MAX_BOOLS {
            out.push_str("#[allow(clippy::struct_excessive_bools, reason = \"a document with one flag per field\")]\n");
        }
        out.push_str("#[non_exhaustive]\n");
        let _ = writeln!(out, "pub struct {name} {{");
        for field in fields {
            out.push_str(&doc(&field.description, 4));
            out.push_str(&serde_attribute(field, 4));
            let ty = self.field_type(&definition.name, "", field);
            let _ = writeln!(out, "    pub {}: {ty},", ident(&field.name));
        }
        out.push_str("}\n\n");
        out.push_str(&unknowns_impl(&name, &struct_walk(fields)));
        out
    }

    fn union_type(&self, definition: &TypeDef, variants: &[Variant]) -> String {
        let name = type_name(&definition.name);
        let mut out = doc(&definition.description, 0);
        out.push_str("#[derive(Clone, Debug, PartialEq)]\n#[non_exhaustive]\n");
        let _ = writeln!(out, "pub enum {name} {{");
        for variant in variants {
            out.push_str(&doc(&variant.description, 4));
            let arm = variant_name(&variant.tag);
            if variant.fields.is_empty() {
                let _ = writeln!(out, "    {arm},");
                continue;
            }
            let _ = writeln!(out, "    {arm} {{");
            for field in &variant.fields {
                out.push_str(&doc(&field.description, 8));
                let ty = self.field_type(&definition.name, &variant.tag, field);
                let _ = writeln!(out, "        {}: {ty},", ident(&field.name));
            }
            out.push_str("    },\n");
        }
        out.push_str("    /// A variant this SDK was not generated for: the whole object, as sent.\n");
        out.push_str("    Unknown(Value),\n}\n\n");
        out.push_str(&self.union_serialize(&name, definition, variants));
        out.push_str(&self.union_deserialize(&name, definition, variants));
        out.push_str(&union_unknowns(&name, variants));
        out
    }

    fn union_serialize(&self, name: &str, _definition: &TypeDef, variants: &[Variant]) -> String {
        let mut out =
            String::from("    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {\n");
        out.push_str("        match self {\n");
        for variant in variants {
            let arm = variant_name(&variant.tag);
            if variant.fields.is_empty() {
                let _ = writeln!(out, "            Self::{arm} => {{");
            } else {
                let _ = writeln!(
                    out,
                    "{}",
                    braced(12, &format!("Self::{arm}"), &bindings(&variant.fields), " => {")
                );
            }
            out.push_str("                let mut object = serializer.serialize_map(None)?;\n");
            let _ = writeln!(
                out,
                "                object.serialize_entry(\"type\", {:?})?;",
                variant.tag
            );
            for (position, field) in variant.fields.iter().enumerate() {
                let wire = format!("{:?}", field.name);
                if field.required {
                    let _ = writeln!(
                        out,
                        "                object.serialize_entry({wire}, field_{position})?;"
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "                if let Some(field_{position}) = field_{position} {{"
                    );
                    let _ = writeln!(
                        out,
                        "                    object.serialize_entry({wire}, field_{position})?;"
                    );
                    out.push_str("                }\n");
                }
            }
            out.push_str("                object.end()\n            }\n");
        }
        out.push_str("            Self::Unknown(value) => value.serialize(serializer),\n");
        out.push_str("        }\n    }\n}\n\n");
        // A function of this many lines may pass clippy's 100 once its blank lines are not counted.
        let allow = if out.lines().count() > MAX_FN_LINES {
            TABLE_ALLOW
        } else {
            ""
        };
        format!("impl Serialize for {name} {{\n{allow}{out}")
    }

    fn union_deserialize(&self, name: &str, definition: &TypeDef, variants: &[Variant]) -> String {
        let mut out = String::new();
        out.push_str("    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {\n");
        out.push_str("        let value = Value::deserialize(deserializer)?;\n");
        out.push_str("        let Some(tag) = value.get(\"type\").and_then(Value::as_str) else {\n");
        out.push_str("            return Err(D::Error::custom(\"a union object needs a string `type`\"));\n");
        out.push_str("        };\n        match tag {\n");
        for variant in variants {
            let arm = variant_name(&variant.tag);
            let tag = format!("{:?}", variant.tag);
            if variant.fields.is_empty() {
                let _ = writeln!(out, "            {tag} => Ok(Self::{arm}),");
                continue;
            }
            let _ = writeln!(out, "            {tag} => {{");
            out.push_str("                #[derive(Deserialize)]\n                struct Fields {\n");
            for field in &variant.fields {
                out.push_str(&serde_attribute(field, 20));
                let ty = self.field_type(&definition.name, &variant.tag, field);
                let _ = writeln!(out, "                    {}: {ty},", ident(&field.name));
            }
            out.push_str("                }\n");
            let _ = writeln!(
                out,
                "                let fields = payload::<Fields, D::Error>({tag}, value)?;"
            );
            let assignments: Vec<String> = variant
                .fields
                .iter()
                .map(|field| format!("{0}: fields.{0}", ident(&field.name)))
                .collect();
            let _ = writeln!(out, "{}", braced(16, &format!("Ok(Self::{arm}"), &assignments, ")"));
            out.push_str("            }\n");
        }
        out.push_str("            _ => Ok(Self::Unknown(value)),\n        }\n    }\n}\n\n");
        let allow = if out.lines().count() > MAX_FN_LINES {
            TABLE_ALLOW
        } else {
            ""
        };
        format!("impl<'de> Deserialize<'de> for {name} {{\n{allow}{out}")
    }

    fn field_type(&self, owner: &str, variant: &str, field: &Field) -> String {
        let key = (owner.to_owned(), variant.to_owned(), field.name.clone());
        let mut ty = rust_type(&field.ty);
        if self.boxed.contains(&key) {
            ty = format!("Box<{ty}>");
        }
        if field.required { ty } else { format!("Option<{ty}>") }
    }
}

// ── types ──

/// An emitted function with more match arms than this may pass `clippy::too_many_lines` (100); it is a table.
const TABLE_ARMS: usize = 25;

/// An emitted function longer than this many lines is given `TABLE_ALLOW`; clippy's limit is 100.
const MAX_FN_LINES: usize = 80;

/// An item-level `allow`, not `expect`: whether the arms add up to the lint's 100 lines depends on their shape, and
/// the SDK crate builds in repositories where `unfulfilled_lint_expectations` is an error.
const TABLE_ALLOW: &str = "    #[allow(clippy::too_many_lines, reason = \"a table with one arm per entry\")]\n";

fn scalar_enum(definition: &TypeDef, base: Scalar, entries: &[EnumEntry]) -> String {
    let name = type_name(&definition.name);
    let (carrier, read, write) = match base {
        Scalar::String => (
            "String",
            "String::deserialize(deserializer)?",
            "serializer.serialize_str(self.as_str())",
        ),
        Scalar::Integer => (
            "i64",
            "i64::deserialize(deserializer)?",
            "serializer.serialize_i64(self.value())",
        ),
    };
    let mut out = doc(&definition.description, 0);
    out.push_str("#[derive(Clone, Debug, PartialEq, Eq, Hash)]\n#[non_exhaustive]\n");
    let _ = writeln!(out, "pub enum {name} {{");
    for entry in entries {
        out.push_str(&doc(&entry.description, 4));
        let _ = writeln!(out, "    {},", entry.name);
    }
    out.push_str("    /// A value this SDK was not generated for, kept as sent.\n");
    let _ = writeln!(out, "    Unknown({carrier}),\n}}\n");

    let _ = writeln!(out, "impl {name} {{");
    match base {
        Scalar::String => {
            out.push_str("    /// The wire value.\n    #[must_use]\n");
            if entries.len() > TABLE_ARMS {
                out.push_str(TABLE_ALLOW);
            }
            out.push_str("    pub fn as_str(&self) -> &str {\n        match self {\n");
            for entry in entries {
                let _ = writeln!(out, "            Self::{} => {},", entry.name, literal(&entry.value));
            }
            out.push_str("            Self::Unknown(value) => value,\n        }\n    }\n\n");
            out.push_str("    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.\n");
            out.push_str("    #[must_use]\n");
            if entries.len() > TABLE_ARMS {
                out.push_str(TABLE_ALLOW);
            }
            out.push_str("    pub fn from_value(value: String) -> Self {\n        match value.as_str() {\n");
            for entry in entries {
                let _ = writeln!(out, "            {} => Self::{},", literal(&entry.value), entry.name);
            }
            out.push_str("            _ => Self::Unknown(value),\n        }\n    }\n}\n\n");
            let _ = writeln!(out, "impl std::fmt::Display for {name} {{");
            out.push_str("    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {\n");
            out.push_str("        formatter.write_str(self.as_str())\n    }\n}\n\n");
        }
        Scalar::Integer => {
            out.push_str("    /// The wire value.\n    #[must_use]\n");
            if entries.len() > TABLE_ARMS {
                out.push_str(TABLE_ALLOW);
            }
            out.push_str("    pub fn value(&self) -> i64 {\n        match self {\n");
            for entry in entries {
                let _ = writeln!(out, "            Self::{} => {},", entry.name, literal(&entry.value));
            }
            out.push_str("            Self::Unknown(value) => *value,\n        }\n    }\n\n");
            out.push_str("    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.\n");
            out.push_str("    #[must_use]\n");
            if entries.len() > TABLE_ARMS {
                out.push_str(TABLE_ALLOW);
            }
            out.push_str("    pub fn from_value(value: i64) -> Self {\n        match value {\n");
            for entry in entries {
                let _ = writeln!(out, "            {} => Self::{},", literal(&entry.value), entry.name);
            }
            out.push_str("            _ => Self::Unknown(value),\n        }\n    }\n}\n\n");
        }
    }
    let _ = writeln!(out, "impl Serialize for {name} {{");
    out.push_str("    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {\n");
    let _ = writeln!(out, "        {write}\n    }}\n}}\n");
    let _ = writeln!(out, "impl<'de> Deserialize<'de> for {name} {{");
    out.push_str("    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {\n");
    let _ = writeln!(out, "        Ok(Self::from_value({read}))\n    }}\n}}\n");
    out.push_str(&unknowns_impl(
        &name,
        "        if matches!(self, Self::Unknown(_)) {\n            out.push(pointer.clone());\n        }\n",
    ));
    out
}

/// `pub fn <name>(&self) -> Option<<ty>>`: a match from each pattern to `Some(expression)`, patterns with the same
/// expression merged into one or-arm (`clippy::match_same_arms`), every other value `None`.
fn option_table(name: &str, ty: &str, rows: &[(String, String)]) -> String {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for (pattern, expression) in rows {
        match groups.iter_mut().find(|(known, _)| known == expression) {
            Some((_, patterns)) => patterns.push(pattern),
            None => groups.push((expression, vec![pattern])),
        }
    }
    let mut out = format!("    pub fn {name}(&self) -> Option<{ty}> {{\n        match self {{\n");
    for (expression, patterns) in groups {
        out.push_str(&or_arm(12, &patterns, &format!(" => Some({expression}),")));
    }
    out.push_str("            _ => None,\n        }\n    }\n");
    let allow = if out.lines().count() > MAX_FN_LINES {
        TABLE_ALLOW
    } else {
        ""
    };
    format!("    #[must_use]\n{allow}{out}")
}

/// A match arm over `patterns` at `indent`, on one line when it fits and one `| pattern` per line when it does not,
/// as rustfmt breaks it. `tail` closes the last line.
fn or_arm(indent: usize, patterns: &[&str], tail: &str) -> String {
    let pad = " ".repeat(indent);
    let joined = patterns.join(" | ");
    if indent + joined.len() + tail.len() <= LINE_WIDTH {
        return format!("{pad}{joined}{tail}\n");
    }
    let mut out = String::new();
    for (position, pattern) in patterns.iter().enumerate() {
        let lead = if position == 0 { "" } else { "| " };
        let close = if position + 1 == patterns.len() { tail } else { "" };
        let _ = writeln!(out, "{pad}{lead}{pattern}{close}");
    }
    out
}

/// The wire value of an enum entry as a Rust literal.
fn literal(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => format!("{text:?}"),
        other => other.to_string(),
    }
}

fn struct_walk(fields: &[Field]) -> String {
    fields
        .iter()
        .map(|field| {
            call_statement(
                8,
                "field",
                &[
                    "pointer",
                    "out",
                    &format!("{:?}", field.name),
                    &format!("&self.{}", ident(&field.name)),
                ],
            )
        })
        .collect()
}

fn unknowns_impl(name: &str, body: &str) -> String {
    let (pointer, out) = if body.is_empty() {
        ("_pointer", "_out")
    } else {
        ("pointer", "out")
    };
    let head = format!("fn collect_unknowns(&self, {pointer}: &mut String, {out}: &mut Vec<String>)");
    if body.is_empty() {
        return format!("impl Sealed for {name} {{}}\n\nimpl Unknowns for {name} {{\n    {head} {{}}\n}}\n");
    }
    format!("impl Sealed for {name} {{}}\n\nimpl Unknowns for {name} {{\n    {head} {{\n{body}    }}\n}}\n")
}

fn union_unknowns(name: &str, variants: &[Variant]) -> String {
    // Arms with the same body are one or-arm (`clippy::match_same_arms`); the body names the wire fields, so equal
    // bodies bind equal names.
    let mut arms: Vec<(String, Vec<String>)> = Vec::new();
    for variant in variants {
        let arm = variant_name(&variant.tag);
        let (pattern, body) = if variant.fields.is_empty() {
            (format!("Self::{arm}"), String::new())
        } else {
            let mut body = String::new();
            for (position, field) in variant.fields.iter().enumerate() {
                body.push_str(&call_statement(
                    16,
                    "field",
                    &[
                        "pointer",
                        "out",
                        &format!("{:?}", field.name),
                        &format!("field_{position}"),
                    ],
                ));
            }
            (
                braced(12, &format!("Self::{arm}"), &bindings(&variant.fields), ""),
                body,
            )
        };
        match arms.iter_mut().find(|(known, _)| *known == body) {
            Some((_, patterns)) => patterns.push(pattern),
            None => arms.push((body, vec![pattern])),
        }
    }
    let mut text = String::from("        match self {\n");
    for (body, patterns) in &arms {
        let open = if body.is_empty() { " => {}" } else { " => {" };
        let single = patterns.iter().all(|pattern| !pattern.contains('\n'));
        let joined: Vec<String> = patterns.iter().map(|pattern| pattern.trim_start().to_owned()).collect();
        if single && 12 + joined.join(" | ").len() + open.len() <= LINE_WIDTH {
            let _ = writeln!(text, "            {}{open}", joined.join(" | "));
        } else {
            for (position, pattern) in patterns.iter().enumerate() {
                let last = if position + 1 == patterns.len() { open } else { "" };
                let lead = if position == 0 {
                    String::new()
                } else {
                    format!("            | {}", pattern.trim_start())
                };
                if position == 0 {
                    let _ = writeln!(text, "{pattern}{last}");
                } else {
                    let _ = writeln!(text, "{}{last}", lead.trim_end_matches('\n'));
                }
            }
        }
        text.push_str(body);
        if !body.is_empty() {
            text.push_str("            }\n");
        }
    }
    text.push_str("            Self::Unknown(_) => out.push(pointer.clone()),\n        }\n");
    format!("{}\n", unknowns_impl(name, &text).trim_end())
}

/// `rule: field_0, companion: field_1`: every field of a variant bound to a name nothing else can take.
fn bindings(fields: &[Field]) -> Vec<String> {
    fields
        .iter()
        .enumerate()
        .map(|(position, field)| format!("{}: field_{position}", ident(&field.name)))
        .collect()
}

/// The widest struct body, joined on a line, rustfmt keeps on the line of its braces.
const STRUCT_WIDTH: usize = 22;

/// `head { a, b }tail` at `indent`, or one item per line when the items are wider than rustfmt keeps on a line.
fn braced(indent: usize, head: &str, items: &[String], tail: &str) -> String {
    let pad = " ".repeat(indent);
    let joined = items.join(", ");
    if joined.len() <= STRUCT_WIDTH {
        return format!("{pad}{head} {{ {joined} }}{tail}");
    }
    let mut out = format!("{pad}{head} {{\n");
    for item in items {
        let _ = writeln!(out, "{pad}    {item},");
    }
    let _ = write!(out, "{pad}}}{tail}");
    out
}

/// `name(arguments);` at `indent`, one argument per line when they are wider than rustfmt keeps on a line.
fn call_statement(indent: usize, name: &str, arguments: &[&str]) -> String {
    let pad = " ".repeat(indent);
    let joined = arguments.join(", ");
    if joined.len() <= FN_PARAMS_WIDTH {
        return format!("{pad}{name}({joined});\n");
    }
    let mut out = format!("{pad}{name}(\n");
    for argument in arguments {
        let _ = writeln!(out, "{pad}    {argument},");
    }
    let _ = writeln!(out, "{pad});");
    out
}

fn serde_attribute(field: &Field, indent: usize) -> String {
    let mut parts = Vec::new();
    let name = ident(&field.name);
    if name.trim_start_matches("r#") != field.name {
        parts.push(format!("rename = {:?}", field.name));
    }
    if !field.required {
        parts.push("default".to_owned());
        parts.push("skip_serializing_if = \"Option::is_none\"".to_owned());
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("{}#[serde({})]\n", " ".repeat(indent), parts.join(", "))
}

fn rust_type(reference: &TypeRef) -> String {
    match reference {
        TypeRef::Named(name) => type_name(name),
        TypeRef::String => "String".to_owned(),
        TypeRef::Integer => "i64".to_owned(),
        TypeRef::Number => "f64".to_owned(),
        TypeRef::Boolean => "bool".to_owned(),
        TypeRef::Array(item) => format!("Vec<{}>", rust_type(item)),
        TypeRef::Map(item) => format!("BTreeMap<String, {}>", rust_type(item)),
        TypeRef::Opaque => "Value".to_owned(),
    }
}

fn type_name(name: &str) -> String {
    let clean: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    if RESERVED_TYPES.contains(&clean.as_str()) {
        format!("{clean}Type")
    } else {
        clean
    }
}

/// The Rust identifier of a wire name.
fn ident(wire: &str) -> String {
    let mut name: String = wire
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    if name.starts_with(|character: char| character.is_ascii_digit()) {
        name.insert(0, '_');
    }
    if NO_RAW.contains(&name.as_str()) {
        name.push('_');
    } else if KEYWORDS.contains(&name.as_str()) {
        name.insert_str(0, "r#");
    }
    name
}

/// Fields that must be boxed because their type reaches back to the type that holds them.
fn boxed_fields(ir: &Ir) -> BTreeSet<BoxedField> {
    let mut edges: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut inline: Vec<(BoxedField, &str)> = Vec::new();
    for definition in &ir.types {
        let owner = definition.name.as_str();
        let held: Vec<(&str, &Field)> = match &definition.shape {
            Shape::Struct(fields) => fields.iter().map(|field| ("", field)).collect(),
            Shape::Union(variants) => variants
                .iter()
                .flat_map(|variant| variant.fields.iter().map(|field| (variant.tag.as_str(), field)))
                .collect(),
            Shape::Alias(TypeRef::Named(target)) => {
                edges.entry(owner).or_default().push(target);
                Vec::new()
            }
            Shape::Alias(_) | Shape::ScalarEnum { .. } => Vec::new(),
        };
        for (variant, field) in held {
            if let TypeRef::Named(target) = &field.ty {
                edges.entry(owner).or_default().push(target);
                inline.push(((owner.to_owned(), variant.to_owned(), field.name.clone()), target));
            }
        }
    }
    inline
        .into_iter()
        .filter(|(key, target)| reaches(&edges, target, &key.0))
        .map(|(key, _)| key)
        .collect()
}

/// Whether `to` can be reached from `from` through inline containment.
fn reaches(edges: &BTreeMap<&str, Vec<&str>>, from: &str, to: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut stack = vec![from];
    while let Some(current) = stack.pop() {
        if current == to {
            return true;
        }
        if seen.insert(current) {
            stack.extend(edges.get(current).into_iter().flatten().copied());
        }
    }
    false
}

// ── docs ──

/// The most doc lines an item gets; longer descriptions keep their leading sentences.
const DOC_LINES: usize = 4;

/// The doc of an argument: its help, or for a switch pair the help plus what each of the three states passes. A pair
/// doc is written whole, as in the other SDKs: a capped help would end mid-thought in front of the three sentences,
/// and the same holds for the negative help. A setter takes a `bool`, so its unset sentence names no `None`.
fn arg_doc(arg: &Arg, indent: usize, setter: bool) -> String {
    if arg.negative.is_none() {
        return doc(&arg.help, indent);
    }
    let mut lines = pair_doc(arg, "true", "false", "None");
    if setter && let Some(unset) = lines.last_mut() {
        "Without this call, neither flag is passed and ocx decides.".clone_into(unset);
    }
    let text = lines.join(" ");
    doc_lines(&rustdoc_text(&text), indent, None)
}

/// The first paragraph of `text` as `///` lines at `indent`, wrapped, escaped for rustdoc and capped.
fn doc(text: &str, indent: usize) -> String {
    let paragraph = text
        .split("\n\n")
        .map(str::trim)
        .find(|paragraph| !paragraph.is_empty())
        .unwrap_or_default();
    doc_lines(&rustdoc_text(paragraph), indent, Some(DOC_LINES))
}

/// `flat` as wrapped `///` lines at `indent`; with a `cap`, a longer text keeps its leading sentences. Empty text gives
/// no lines.
fn doc_lines(flat: &str, indent: usize, cap: Option<usize>) -> String {
    if flat.is_empty() {
        return String::new();
    }
    let width = 100usize.saturating_sub(indent + 4).max(40);
    let mut lines = wrap(flat, width);
    if let Some(cap) = cap
        && lines.len() > cap
    {
        lines = wrap(&leading_sentences(flat, width * cap), width);
    }
    let pad = " ".repeat(indent);
    lines.into_iter().map(|line| format!("{pad}/// {line}\n")).collect()
}

/// `text` on one line, escaped for rustdoc, with code-like words in backticks.
fn rustdoc_text(text: &str) -> String {
    let flat = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("```", "`")
        .replace("~~~", "~")
        .replace('[', "\\[")
        .replace(']', "\\]");
    backtick_identifiers(&flat)
}

/// Whether `word` reads as code to `clippy::doc_markdown`: a path, a snake_case or SCREAMING_CASE name, a file name or
/// a CamelCase word. Such a word outside backticks is a lint hit in the generated docs.
fn reads_as_code(word: &str) -> bool {
    let inner = word.trim_matches('_');
    let mut chars = inner.chars();
    let camel = chars.next().is_some_and(char::is_alphabetic)
        && inner.chars().any(char::is_lowercase)
        && chars.any(char::is_uppercase);
    inner.contains('_') || inner.contains("::") || camel
}

/// `text` with every word that reads as code put between backticks, so the generated docs stay clean under
/// `clippy::doc_markdown`. A word already inside backticks is left alone; punctuation around a word stays outside.
fn backtick_identifiers(text: &str) -> String {
    const EDGE: &[char] = &['\\', '[', ']', '(', ')', ',', '.', ';', ':', '!', '?', '"', '\''];
    let mut inside = false;
    let mut words = Vec::new();
    for word in text.split(' ') {
        let ticks = word.matches('`').count();
        if inside || ticks > 0 {
            inside ^= ticks % 2 == 1;
            words.push(word.to_owned());
            continue;
        }
        let core = word.trim_matches(EDGE);
        if core.is_empty() || !reads_as_code(core) {
            words.push(word.to_owned());
            continue;
        }
        let start = word.find(core).unwrap_or(0);
        let (head, rest) = word.split_at(start);
        let (core, tail) = rest.split_at(core.len());
        words.push(format!("{head}`{core}`{tail}"));
    }
    words.join(" ")
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(line) if line.len() + 1 + word.len() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// The sentences of `text` that fit `budget` characters; the first one cut at a word when it alone does not fit.
fn leading_sentences(text: &str, budget: usize) -> String {
    let mut kept = String::new();
    for sentence in text.split_inclusive(". ") {
        if kept.len() + sentence.trim_end().len() > budget {
            break;
        }
        kept.push_str(sentence);
    }
    if kept.is_empty() {
        let cut = text[..budget.min(text.len())]
            .rfind(' ')
            .unwrap_or(budget.min(text.len()));
        return format!("{}...", &text[..cut]);
    }
    kept.trim_end().to_owned()
}

/// A whole source file: license header, module doc, imports in blank-line separated groups, then the body.
fn source(module_doc: &str, uses: &[Vec<String>], body: &str) -> String {
    let mut out = String::from(LICENSE_HEADER);
    let _ = writeln!(out, "//! {module_doc}\n");
    for group in uses.iter().filter(|group| !group.is_empty()) {
        out.push_str(&group.join("\n"));
        out.push_str("\n\n");
    }
    out.push_str(body.trim_end());
    out.push('\n');
    out
}

/// Whether a type uses `serde_json::Value`: an opaque payload, or the `Unknown` arm of a union.
fn mentions_value(shape: &Shape) -> bool {
    fn opaque(reference: &TypeRef) -> bool {
        match reference {
            TypeRef::Opaque => true,
            TypeRef::Array(item) | TypeRef::Map(item) => opaque(item),
            _ => false,
        }
    }
    match shape {
        Shape::Struct(fields) => fields.iter().any(|field| opaque(&field.ty)),
        Shape::Union(_) => true,
        Shape::Alias(target) => opaque(target),
        Shape::ScalarEnum { .. } => false,
    }
}

/// `use path::{a, b};`, filled to the line width the way rustfmt fills it.
fn use_statement(path: &str, names: &[&str]) -> String {
    let mut names = names.to_vec();
    names.sort_unstable();
    if let [only] = names.as_slice() {
        return format!("use {path}::{only};");
    }
    let single = format!("use {path}::{{{}}};", names.join(", "));
    if single.len() <= LINE_WIDTH {
        return single;
    }
    let mut out = format!("use {path}::{{\n");
    let mut line = String::from("   ");
    for name in names {
        if line.len() + 1 + name.len() + 1 > LINE_WIDTH {
            out.push_str(&line);
            out.push('\n');
            line = String::from("   ");
        }
        line.push(' ');
        line.push_str(name);
        line.push(',');
    }
    out.push_str(&line);
    out.push_str("\n};");
    out
}

impl Generator<'_> {
    fn root(&self) -> String {
        let body = "// One public path per item: a module whose items are all re-exported below is not public itself, and a module\n// that callers write (`contract::`, `env::`, `types::`) is not re-exported.\npub(crate) mod commands;\npub mod contract;\npub mod env;\nmod exit;\npub(crate) mod runtime;\npub(crate) mod spawn;\npub mod types;\npub(crate) mod wire;\n\npub use commands::*;\npub use runtime::{CancelToken, Error, Handshake, Limits, Ocx, Outcome, Raw};\npub use wire::{Secret, Unknowns};\n";
        source(
            "A client for the `ocx` machine interface: one function per command, its reports decoded into types, and the\n//! exit codes and error details as `ocx` registers them. Generated by `ocx-sdkgen`; do not edit.",
            &[],
            body,
        )
    }

    fn env(&self) -> String {
        let mut body = String::from(
            "/// One variable `ocx` documents as public.\n#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n#[non_exhaustive]\npub struct EnvVar {\n    pub name: &'static str,\n    /// The kind of value it takes, as `cli.json` spells it.\n    pub value: &'static str,\n    pub summary: &'static str,\n    /// Its value stays out of `Debug` and logs.\n    pub secret: bool,\n}\n\n",
        );
        body.push_str(ENV_NAMES);
        body.push_str("/// Every public variable, sorted by name. A child inherits the caller's own environment, the public variables in\n/// it included; the SDK adds only what the caller sets.\n");
        body.push_str("pub const PUBLIC: &[EnvVar] = &[\n");
        for var in &self.ir.env {
            body.push_str(&env_entry(var));
        }
        body.push_str("];\n\n");
        for var in &self.ir.env {
            body.push_str(&env_constant(var));
        }
        body.push('\n');
        body.push_str(IS_SECRET);
        source(
            "The public environment manifest and the typed names of its variables.",
            &[vec!["use std::borrow::Cow;".to_owned()]],
            &body,
        )
    }

    fn exit(&self) -> String {
        let ir = self.ir;
        let mut uses = vec!["ErrorCategory", "ErrorDetail", "ExitCode"];
        let mut body = String::new();
        let success = ir.exit_codes.iter().find(|entry| entry.value == 0);
        body.push_str("impl ExitCode {\n    /// Whether the process succeeded. Any other code, one the SDK does not know included, is a failure.\n");
        body.push_str("    #[must_use]\n    pub fn is_success(&self) -> bool {\n");
        match success {
            Some(entry) => {
                let _ = writeln!(body, "        matches!(self, Self::{})", entry.name);
            }
            None => body.push_str("        false\n"),
        }
        body.push_str("    }\n\n    /// The category of failure the code stands for.\n");
        let categories: Vec<(String, String)> = ir
            .exit_codes
            .iter()
            .filter_map(|entry| {
                let category = entry.category.as_ref()?;
                Some((format!("Self::{}", entry.name), self.category_expr(category)))
            })
            .collect();
        body.push_str(&option_table("category", "ErrorCategory", &categories));
        body.push_str("}\n\n");
        body.push_str("impl ErrorDetail {\n    /// The exit code a failure with this detail ships under.\n");
        let codes: Vec<(String, String)> = ir
            .details
            .iter()
            .filter_map(|entry| Some((format!("Self::{}", entry.name), self.exit_expr(entry.exit_code?))))
            .collect();
        body.push_str(&option_table("exit_code", "ExitCode", &codes));
        body.push_str("}\n");
        for (status, successes) in SUCCESS_STATUSES {
            let Some(definition) = ir.types.iter().find(|definition| definition.name == *status) else {
                continue;
            };
            let Shape::ScalarEnum { entries, .. } = &definition.shape else {
                continue;
            };
            let arms: Vec<String> = successes
                .iter()
                .filter_map(|value| entries.iter().find(|entry| entry.value == *value))
                .map(|entry| format!("Self::{}", entry.name))
                .collect();
            if arms.is_empty() {
                continue;
            }
            uses.push(status);
            let _ = write!(
                body,
                "\nimpl {status} {{\n    /// Whether the status is one the SDK vouches for as success. Any other, one it does not know included, is not.\n    #[must_use]\n    pub fn is_success(&self) -> bool {{\n        matches!(self, {})\n    }}\n}}\n",
                arms.join(" | ")
            );
        }
        source(
            "Exit codes, error categories and details, and the success checks that fail closed.",
            &[vec![use_statement("super::types", &uses)]],
            &body,
        )
    }

    fn category_expr(&self, category: &str) -> String {
        match self.ir.categories.iter().find(|entry| entry.value == category) {
            Some(entry) => format!("ErrorCategory::{}", entry.name),
            None => format!("ErrorCategory::from_value({category:?}.to_owned())"),
        }
    }

    fn exit_expr(&self, code: i64) -> String {
        match self.ir.exit_codes.iter().find(|entry| entry.value == code) {
            Some(entry) => format!("ExitCode::{}", entry.name),
            None => format!("ExitCode::from_value({code})"),
        }
    }

    fn contract(&self) -> String {
        let ir = self.ir;
        let mut body = String::new();
        let _ = write!(
            body,
            "/// The oldest `ocx` release known to publish the contract.\npub const MINIMUM_OCX: &str = {MINIMUM_OCX:?};\n\n/// The `schema_version` of the error document.\npub const ERRORS: u32 = {};\n\n",
            ir.versions.errors
        );
        body.push_str("/// Each command's contract version, keyed by its words below `ocx`, sorted.\n");
        body.push_str("pub const COMMANDS: &[(&str, u32)] = &[\n");
        for command in &ir.commands {
            let _ = writeln!(body, "    ({:?}, {}),", command.path.join(" "), command.version);
        }
        body.push_str("];\n\n");
        body.push_str("/// The commands that hand stdio to a child program, which then owns stdout and the exit; a retry never reruns one.\n");
        body.push_str(&string_list(
            "PASSTHROUGH",
            ir.commands.iter().filter(|command| is_passthrough(command)),
        ));
        body.push_str(
            "\n/// The commands for which a blind retry is unsafe: a repeat can leave another state or a second external effect.\n",
        );
        body.push_str(&string_list(
            "MUTATING",
            ir.commands
                .iter()
                .filter(|command| command_traits::is_mutating(&command.path.join(" "))),
        ));
        body.push_str(
            "\n/// Each report root's `schema_version`, keyed by the root name the command grammar uses, sorted.\n",
        );
        body.push_str("pub const REPORTS: &[(&str, u32)] = &[\n");
        for root in ir.roots.iter().filter(|root| root.name != ERROR_ROOT) {
            let _ = writeln!(body, "    ({:?}, {}),", root.name, root.version);
        }
        body.push_str("];\n\n");
        body.push_str(
            "/// The version of command `command`; 0 for one this SDK does not know, which no binary reports.\n",
        );
        body.push_str(
            "#[must_use]\npub fn command_version(command: &str) -> u32 {\n    lookup(COMMANDS, command)\n}\n\n",
        );
        body.push_str("/// The `schema_version` of report root `root`; 0 for one this SDK does not know.\n");
        body.push_str("#[must_use]\npub fn report_version(root: &str) -> u32 {\n    lookup(REPORTS, root)\n}\n\n");
        body.push_str("fn lookup(table: &[(&str, u32)], key: &str) -> u32 {\n    table\n        .iter()\n        .find(|(name, _)| *name == key)\n        .map_or(0, |(_, version)| *version)\n}\n\n");
        body.push_str("/// A decoded report root, for callers that pick the root by name at run time. Sealed through [`Unknowns`]: only the\n/// generated report types are one.\npub trait Decoded: Unknowns {\n    /// The report as JSON again: every unset optional field absent, every enum value as sent.\n    ///\n    /// # Errors\n    ///\n    /// [`serde_json::Error`] when a value cannot be written as JSON.\n    fn to_value(&self) -> Result<Value, serde_json::Error>;\n\n    /// The JSON pointers of every value that landed in an `Unknown` arm.\n    fn unknowns(&self) -> Vec<String>;\n}\n\n");
        body.push_str("impl<T: Serialize + Unknowns> Decoded for T {\n    fn to_value(&self) -> Result<Value, serde_json::Error> {\n        serde_json::to_value(self)\n    }\n\n    fn unknowns(&self) -> Vec<String> {\n        self.unknown_pointers()\n    }\n}\n\n");
        body.push_str("/// Decodes `document` as the report root `root`, after its `schema_version` matches; `None` for a root the\n/// contract does not publish.\n///\n/// # Errors\n///\n/// [`Error::ContractMismatch`] on another `schema_version`, [`Error::Decode`] when the document is not that root.\n");
        body.push_str("#[must_use]\npub fn decode_root(root: &str, document: &Value) -> Option<Result<Box<dyn Decoded>, Error>> {\n    Some(match root {\n");
        let mut names: Vec<&str> = Vec::new();
        for root in &ir.roots {
            let payload = type_name(&root.payload);
            let _ = writeln!(body, "        {:?} => decode::<{payload}>(root, document),", root.name);
            names.push(root.payload.as_str());
        }
        body.push_str("        _ => return None,\n    })\n}\n\n");
        body.push_str("fn decode<T>(root: &str, document: &Value) -> Result<Box<dyn Decoded>, Error>\nwhere\n    T: DeserializeOwned + Serialize + Unknowns + 'static,\n{\n");
        let _ = write!(
            body,
            "    let expected = if root == {ERROR_ROOT:?} {{\n        ERRORS\n    }} else {{\n        report_version(root)\n    }};\n    check_version(&format!(\"report `{{root}}`\"), expected, document)?;\n    let report = T::deserialize(document).map_err(Error::Decode)?;\n    Ok(Box::new(report))\n}}\n"
        );
        let payloads: Vec<String> = names.iter().map(|name| type_name(name)).collect();
        let payloads: Vec<&str> = payloads.iter().map(String::as_str).collect();
        let external = vec![
            "use serde::Serialize;".to_owned(),
            "use serde::de::DeserializeOwned;".to_owned(),
            "use serde_json::Value;".to_owned(),
        ];
        let local = vec![
            use_statement("super::runtime", &["Error", "check_version"]),
            use_statement("super::types", &payloads),
            use_statement("super::wire", &["Unknowns"]),
        ];
        source(
            "The contract versions this SDK was generated for, and decoding by root name.",
            &[external, local],
            &body,
        )
    }
}

fn env_entry(var: &EnvVar) -> String {
    let summary = var.summary.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "    EnvVar {{\n        name: {:?},\n        value: {:?},\n        summary: {summary:?},\n        secret: {},\n    }},\n",
        var.name, var.value, var.secret
    )
}

/// The constant for one public variable: an `EnvName`, or an `EnvPattern` for a name with a `{...}` placeholder.
/// Its identifier is the name with the braces dropped (`OCX_AUTH_{REGISTRY}_TOKEN` is `OCX_AUTH_REGISTRY_TOKEN`).
fn env_constant(var: &EnvVar) -> String {
    let identifier = var.name.replace(['{', '}'], "");
    let kind = if var.name.contains('{') {
        "EnvPattern"
    } else {
        "EnvName"
    };
    format!(
        "/// The variable `{}`.\npub const {identifier}: {kind} = {kind}::from_static({:?});\n",
        var.name, var.name
    )
}

// ── commands ──

impl Generator<'_> {
    fn commands(&self) -> String {
        let globals: Vec<&Arg> = self
            .ir
            .globals
            .iter()
            .filter(|arg| !OWNED_GLOBALS.contains(&arg.id.as_str()))
            .collect();
        let mut body = String::new();
        let types = choice_types(self.ir);
        for choice in &types {
            body.push_str(&choice_enum(choice));
            body.push('\n');
        }
        body.push_str(&options_struct(
            "GlobalOptions",
            "The options `ocx` takes before its subcommand. The SDK sets `--format` itself and never passes `--quiet`.",
            &globals,
            &types,
        ));
        for command in &self.ir.commands {
            if !command.args.is_empty() {
                body.push('\n');
                let args: Vec<&Arg> = command.args.iter().collect();
                body.push_str(&options_struct(
                    &args_name(command),
                    &format!("The arguments of `ocx {}`.", command.path.join(" ")),
                    &args,
                    &types,
                ));
            }
        }
        body.push_str("\nimpl Ocx {\n");
        let functions: Vec<String> = self
            .ir
            .commands
            .iter()
            .map(|command| self.command_function(command))
            .collect();
        body.push_str(&functions.join("\n"));
        body.push_str("}\n");

        let mut standard = Vec::new();
        if body.contains("PathBuf") {
            standard.push("use std::path::PathBuf;".to_owned());
        }
        let mut local = Vec::new();
        let runtime: Vec<&str> = ["Error", "Ocx", "Outcome", "Raw"]
            .into_iter()
            .filter(|name| match *name {
                "Outcome" => body.contains("Outcome<"),
                "Raw" => body.contains("Result<Raw"),
                _ => true,
            })
            .collect();
        local.push(use_statement("super::runtime", &runtime));
        let payloads: BTreeSet<String> = self
            .ir
            .commands
            .iter()
            .flat_map(|command| self.payloads_of(command))
            .collect();
        if !payloads.is_empty() {
            let payloads: Vec<&str> = payloads.iter().map(String::as_str).collect();
            local.push(use_statement("super::types", &payloads));
        }
        let wire: Vec<&str> = ["Argv", "Hyphen", "Presence", "Secret"]
            .into_iter()
            .filter(|name| match *name {
                "Hyphen" => body.contains("Hyphen::"),
                "Secret" => body.contains("Secret>"),
                _ => true,
            })
            .collect();
        local.push(use_statement("super::wire", &wire));
        source(
            "One function per command, and the arguments each takes.",
            &[standard, local],
            &body,
        )
    }

    fn payloads_of(&self, command: &Command) -> Vec<String> {
        match classify(&command.outputs) {
            Mode::Report(root) | Mode::Outcome(root) => vec![self.payload(&root)],
            Mode::Empty | Mode::Raw(_) => Vec::new(),
        }
    }

    fn payload(&self, root: &str) -> String {
        let payload = self
            .ir
            .roots
            .iter()
            .find(|candidate| candidate.name == root)
            .map_or(root, |found| found.payload.as_str());
        type_name(payload)
    }

    fn command_function(&self, command: &Command) -> String {
        let words = command
            .path
            .iter()
            .map(|word| format!("{word:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let name = function_name(command);
        let path = command.path.join(" ");
        let mut params = vec!["&self".to_owned()];
        if !command.args.is_empty() {
            params.push(format!("arguments: &{}", args_name(command)));
        }
        let mode = classify(&command.outputs);
        let (returns, call) = match &mode {
            Mode::Report(root) => (
                self.payload(root),
                call_expression("call", &[format!("{path:?}"), format!("{root:?}"), "argv".to_owned()]),
            ),
            Mode::Outcome(root) => (
                format!("Outcome<{}>", self.payload(root)),
                call_expression(
                    "call_outcome",
                    &[format!("{path:?}"), format!("{root:?}"), "argv".to_owned()],
                ),
            ),
            Mode::Empty => (
                "()".to_owned(),
                call_expression("call_empty", &[format!("{path:?}"), "argv".to_owned()]),
            ),
            Mode::Raw(roots) => {
                let list = roots
                    .iter()
                    .map(|root| format!("{root:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                // A child that owns stdout also owns the exit, so only an error document fails the call.
                let method = if is_passthrough(command) {
                    "call_passthrough"
                } else {
                    "call_raw"
                };
                (
                    "Raw".to_owned(),
                    call_expression(method, &[format!("{path:?}"), format!("&[{list}]"), "argv".to_owned()]),
                )
            }
        };
        let mut out = doc(&command.summary, 4);
        out.push_str(&format!("    ///\n    /// Runs `ocx {path}`.\n"));
        out.push_str(ERRORS_DOC);
        out.push_str(&signature(&name, &params, &format!("Result<{returns}, Error>")));
        let mutable = if command.args.is_empty() { "" } else { "mut " };
        out.push_str(&format!("        let {mutable}argv = self.argv(&[{words}]);\n"));
        if !command.args.is_empty() {
            out.push_str("        arguments.push(&mut argv);\n");
        }
        out.push_str(&format!("        {}\n    }}\n", call.trim_start()));
        out
    }
}

/// The `# Errors` section every command function carries: all fail the same ways.
const ERRORS_DOC: &str = "    ///\n    /// # Errors\n    ///\n    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the\n    /// errors of running it and decoding what it printed.\n";

/// `pub const NAME: &[&str]` listing the words of each command, one per line as rustfmt breaks a list that wide.
fn string_list<'a>(name: &str, commands: impl Iterator<Item = &'a Command>) -> String {
    let words: Vec<String> = commands.map(|command| command.path.join(" ")).collect();
    if words.is_empty() {
        return format!("pub const {name}: &[&str] = &[];\n");
    }
    let mut out = format!("pub const {name}: &[&str] = &[\n");
    for word in words {
        let _ = writeln!(out, "    {word:?},");
    }
    out.push_str("];\n");
    out
}

fn function_name(command: &Command) -> String {
    let name = ident(&command.path.join("_"));
    if OCX_METHODS.contains(&name.as_str()) {
        format!("{name}_command")
    } else {
        name
    }
}

/// A `pub fn` header, on one line when it fits and one parameter per line when it does not, as rustfmt breaks it.
fn signature(name: &str, params: &[String], returns: &str) -> String {
    let single = format!("    pub fn {name}({}) -> {returns} {{", params.join(", "));
    if single.len() <= LINE_WIDTH {
        return format!("{single}\n");
    }
    let mut out = format!("    pub fn {name}(\n");
    for param in params {
        out.push_str(&format!("        {param},\n"));
    }
    out.push_str(&format!("    ) -> {returns} {{\n"));
    out
}

/// The widest the arguments of one call may be, joined on a line, before rustfmt puts one on each line.
const FN_PARAMS_WIDTH: usize = 72;

/// `self.<method>(<arguments>)` as a statement-tail expression at the function body's indent.
fn call_expression(method: &str, arguments: &[String]) -> String {
    let joined = arguments.join(", ");
    if joined.len() <= FN_PARAMS_WIDTH && 8 + method.len() + joined.len() + 7 <= LINE_WIDTH {
        return format!("self.{method}({joined})");
    }
    let mut out = format!("self.{method}(\n");
    for argument in arguments {
        out.push_str(&format!("            {argument},\n"));
    }
    out.push_str("        )");
    out
}

/// An arguments struct: private fields, `new` taking the required ones, a `with_` setter per optional one, and the
/// `push` that appends them to an argv. `Default` is derived only when nothing is required.
fn options_struct(name: &str, summary: &str, args: &[&Arg], types: &[ChoiceType]) -> String {
    let derive = if args.iter().any(|arg| is_required(arg)) {
        "Clone, Debug, PartialEq"
    } else {
        "Clone, Debug, Default, PartialEq"
    };
    let mut out = doc(summary, 0);
    out.push_str(&format!("#[derive({derive})]\n"));
    if args.iter().filter(|arg| bind(arg, types).0 == "bool").count() > MAX_BOOLS {
        out.push_str("#[allow(clippy::struct_excessive_bools, reason = \"one field per command-line switch\")]\n");
    }
    out.push_str(&format!("pub struct {name} {{\n"));
    let mut pushes = String::new();
    let mut after_terminated = false;
    let mut params = Vec::new();
    let mut inits = Vec::new();
    let mut setters = String::new();
    for arg in args {
        let (ty, push) = bind(arg, types);
        // Clap reads a `--`-terminated positional up to the `--`; without it the next positional is swallowed too.
        if arg.long.is_none() && !arg.after_terminator {
            if after_terminated {
                pushes.push_str("        argv.terminator();\n");
            }
            after_terminated = arg.terminated;
        }
        let field = ident(&arg.id);
        let typed = choice_type_of(types, arg).is_some();
        out.push_str(&arg_doc(arg, 4, false));
        if ty.starts_with("Option<Option<") {
            out.push_str("    #[allow(clippy::option_option, reason = \"unset, flag alone and flag with a value\")]\n");
        }
        out.push_str(&format!("    {field}: {ty},\n"));
        pushes.push_str(&push);
        if is_required(arg) {
            let (param_ty, value) = convert(&ty, &field, 12, typed);
            params.push(format!("{field}: {param_ty}"));
            inits.push(if value == field {
                field
            } else {
                format!("{field}: {value}")
            });
        } else {
            inits.push(format!("{field}: {}", default_value(&ty)));
            let (param_ty, value) = convert(&ty, "value", 8, typed);
            let help = arg_doc(arg, 4, true);
            setters.push('\n');
            setters.push_str(&if help.is_empty() {
                format!("    /// Sets `{}`.\n", arg.id)
            } else {
                help
            });
            setters.push_str("    #[must_use]\n");
            setters.push_str(&signature(
                &ident(&format!("with_{}", arg.id)),
                &["mut self".to_owned(), format!("value: {param_ty}")],
                "Self",
            ));
            setters.push_str(&format!("        self.{field} = {value};\n        self\n    }}\n"));
            if arg.bare {
                let long = arg.long.as_deref().unwrap_or(&arg.id);
                let help = if arg.help.trim().is_empty() {
                    String::new()
                } else {
                    format!(" {}", sentence(&arg.help))
                };
                let bare_doc = doc(
                    &format!("Passes `--{long}` with no value, replacing any value set before.{help}"),
                    4,
                );
                setters.push_str(&format!(
                    "\n{bare_doc}    #[must_use]\n    pub fn {}(mut self) -> Self {{\n        self.{field} = Some(None);\n        self\n    }}\n",
                    ident(&format!("with_{}_bare", arg.id))
                ));
            }
        }
    }
    out.push_str("}\n\n");
    let (new_doc, new_body) = if params.is_empty() {
        ("Every argument unset.", "        Self::default()\n".to_owned())
    } else {
        (
            "The required arguments, every other one unset.",
            format!("{}\n", braced(8, "Self", &inits, "")),
        )
    };
    out.push_str(&format!("impl {name} {{\n    /// {new_doc}\n    #[must_use]\n"));
    out.push_str(&signature("new", &params, "Self"));
    out.push_str(&new_body);
    out.push_str("    }\n");
    out.push_str(&setters);
    out.push_str(&format!(
        "\n    /// Appends the arguments to `argv`.\n    pub(crate) fn push(&self, argv: &mut Argv) {{\n{pushes}    }}\n}}\n"
    ));
    out
}

/// The most `bool` fields a struct holds before `clippy::struct_excessive_bools` fires (clippy's default).
const MAX_BOOLS: usize = 3;

/// The value an unset field of type `ty` takes, spelled out so the generated code needs no `Default::default()`.
fn default_value(ty: &str) -> String {
    if ty == "bool" {
        "false".to_owned()
    } else if ty.starts_with("Option<") {
        "None".to_owned()
    } else if ty.starts_with("Vec<") {
        "Vec::new()".to_owned()
    } else {
        format!("{ty}::default()")
    }
}

/// The wider a method chain may be before rustfmt breaks it one call per line. rustfmt's `chain_width` defaults to 60 %
/// of `max_width`, and the repository's `rustfmt.toml` sets `max_width = 120`.
const CHAIN_WIDTH: usize = 72;

/// The parameter type that builds a field of type `ty`, and the expression that turns the parameter `name` into the
/// field, on a line indented `indent` spaces. `typed` is whether the argument takes a generated choice enum. Owned
/// strings and paths come in as `impl Into<_>`, lists as an `IntoIterator` of the same, and `bool`, `i64` and `Secret`
/// as themselves; an `Option` field takes its inner type.
fn convert(ty: &str, name: &str, indent: usize, typed: bool) -> (String, String) {
    if let Some(inner) = ty.strip_prefix("Option<").and_then(|rest| rest.strip_suffix('>')) {
        let (param, value) = convert(inner, name, indent, typed);
        return (param, format!("Some({value})"));
    }
    if let Some(item) = ty.strip_prefix("Vec<").and_then(|rest| rest.strip_suffix('>')) {
        let (param, map) = if item == "i64" || typed {
            (format!("impl IntoIterator<Item = {item}>"), "")
        } else {
            (
                format!("impl IntoIterator<Item = impl Into<{item}>>"),
                ".map(Into::into)",
            )
        };
        let calls = [".into_iter()", map, ".collect()"];
        let chain = format!("{name}{}", calls.concat());
        if chain.len() <= CHAIN_WIDTH {
            return (param, chain);
        }
        let pad = " ".repeat(indent + 4);
        let broken: String = calls
            .iter()
            .filter(|call| !call.is_empty())
            .map(|call| format!("\n{pad}{call}"))
            .collect();
        return (param, format!("{name}{broken}"));
    }
    match ty {
        "String" | "PathBuf" => (format!("impl Into<{ty}>"), format!("{name}.into()")),
        _ => (ty.to_owned(), name.to_owned()),
    }
}

/// `base` followed by `calls`, one call per line (indented `indent` spaces) when the chain is wider than rustfmt keeps
/// on a line.
fn method_chain(base: &str, calls: &[&str], indent: usize) -> String {
    let flat = format!("{base}{}", calls.concat());
    if flat.len() <= CHAIN_WIDTH {
        return flat;
    }
    let pad = " ".repeat(indent);
    let broken: String = calls.iter().map(|call| format!("\n{pad}{call}")).collect();
    format!("{base}{broken}")
}

/// The field type of an argument and the statement that pushes it.
fn bind(arg: &Arg, types: &[ChoiceType]) -> (String, String) {
    let field = format!("self.{}", ident(&arg.id));
    let presence = if arg.required {
        "Presence::Required"
    } else {
        "Presence::Optional"
    };
    let choice = choice_type_of(types, arg).map(|choice| choice.name.as_str());
    let base = match (&arg.value, choice) {
        (ValueKind::Switch, _) => "bool",
        (ValueKind::Path, _) => "PathBuf",
        (ValueKind::Integer, _) => "i64",
        (ValueKind::Choice(_), Some(name)) => name,
        (ValueKind::Choice(_) | ValueKind::String | ValueKind::Identifier | ValueKind::Platform, _) => "String",
    };
    let integer = arg.value == ValueKind::Integer;
    // Wire text of a typed value: the enum's `as_str`.
    let as_str = choice.map(|name| format!(".map({name}::as_str)"));
    let (ty, values) = if arg.multiple {
        let values = if integer {
            method_chain(&field, &[".iter()", ".map(ToString::to_string)"], 16)
        } else if let Some(map) = &as_str {
            method_chain(&field, &[".iter()", ".copied()", map], 16)
        } else {
            format!("&{field}")
        };
        (format!("Vec<{base}>"), values)
    } else if arg.required {
        let values = if integer {
            format!("[{field}.to_string()]")
        } else if choice.is_some() {
            format!("[{field}.as_str()]")
        } else {
            format!("[&{field}]")
        };
        (base.to_owned(), values)
    } else {
        let values = if integer {
            method_chain(&field, &[".map(|number| number.to_string())"], 16)
        } else if let Some(map) = &as_str {
            method_chain(&field, &[map], 16)
        } else {
            format!("&{field}")
        };
        (format!("Option<{base}>"), values)
    };
    if let (true, Some(long)) = (arg.bare, &arg.long) {
        // `Some(None)` is the flag alone, `Some(Some(v))` is `--long=v`; the last setter call decides.
        let values = if integer {
            method_chain(&field, &[".iter()", ".flatten()", ".map(ToString::to_string)"], 16)
        } else if let Some(map) = &as_str {
            method_chain(&field, &[".iter()", ".flatten()", ".copied()", map], 16)
        } else {
            method_chain(&field, &[".iter()", ".flatten()"], 16)
        };
        let choices = match &arg.value {
            ValueKind::Choice(choices) => choice_array(choices),
            _ => "&[]".to_owned(),
        };
        return (
            format!("Option<Option<{base}>>"),
            push_statement("switch", &[format!("{long:?}"), format!("{field} == Some(None)")])
                + &push_statement("flag", &[format!("{long:?}"), values, presence.to_owned(), choices]),
        );
    }
    let statement = match (&arg.value, &arg.long) {
        (ValueKind::Switch, Some(long)) if arg.stdin_secret => {
            return (
                "Option<Secret>".to_owned(),
                push_statement("secret", &[format!("{long:?}"), format!("{field}.as_ref()")]),
            );
        }
        (ValueKind::Switch, Some(long)) if arg.negative.is_some() => {
            let negative = arg.negative.as_ref().map_or("", |negative| negative.long.as_str());
            return (
                "Option<bool>".to_owned(),
                push_statement("switch", &[format!("{long:?}"), format!("{field} == Some(true)")])
                    + &push_statement("switch", &[format!("{negative:?}"), format!("{field} == Some(false)")]),
            );
        }
        (ValueKind::Switch, Some(long)) => {
            return (base.to_owned(), push_statement("switch", &[format!("{long:?}"), field]));
        }
        (_, Some(long)) => {
            let choices = match &arg.value {
                ValueKind::Choice(choices) => choice_array(choices),
                _ => "&[]".to_owned(),
            };
            push_statement("flag", &[format!("{long:?}"), values, presence.to_owned(), choices])
        }
        (_, None) if arg.after_terminator => {
            push_statement("operand", &[format!("{:?}", arg.id), values, presence.to_owned()])
        }
        (_, None) => {
            let hyphen = if arg.allow_hyphen_values {
                "Hyphen::Allow"
            } else {
                "Hyphen::Refuse"
            };
            push_statement(
                "positional",
                &[format!("{:?}", arg.id), values, presence.to_owned(), hyphen.to_owned()],
            )
        }
    };
    (ty, statement)
}

/// The enum of one choice flag id: a variant per accepted value, and the wire text each one sends.
fn choice_enum(choice: &ChoiceType) -> String {
    let summary = match &choice.long {
        Some(long) => format!("The values `--{long}` accepts."),
        None => "The values a choice argument accepts.".to_owned(),
    };
    let mut out = doc(&summary, 0);
    let _ = write!(
        out,
        "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]\n#[non_exhaustive]\npub enum {} {{\n",
        choice.name
    );
    for value in &choice.values {
        out.push_str(&doc(&format!("The `{value}` value."), 4));
        let _ = writeln!(out, "    {},", variant_name(value));
    }
    out.push_str("}\n\n");
    let _ = writeln!(
        out,
        "impl {} {{\n    /// The text `ocx` reads.\n    #[must_use]\n    pub fn as_str(self) -> &'static str {{\n        match self {{",
        choice.name
    );
    for value in &choice.values {
        let _ = writeln!(out, "            Self::{} => {value:?},", variant_name(value));
    }
    out.push_str("        }\n    }\n}\n");
    out
}

/// A choice list as an array expression, one choice per line when it is wider than rustfmt keeps on a line.
fn choice_array(choices: &[String]) -> String {
    let quoted: Vec<String> = choices.iter().map(|choice| format!("{choice:?}")).collect();
    let joined = quoted.join(", ");
    if joined.len() <= FN_PARAMS_WIDTH {
        return format!("&[{joined}]");
    }
    let mut out = String::from("&[\n");
    for choice in &quoted {
        let _ = writeln!(out, "                {choice},");
    }
    out.push_str("            ]");
    out
}

fn push_statement(method: &str, arguments: &[String]) -> String {
    let joined = arguments.join(", ");
    if !joined.contains('\n')
        && joined.len() <= FN_PARAMS_WIDTH
        && 8 + "argv.".len() + method.len() + joined.len() + 3 <= LINE_WIDTH
    {
        return format!("        argv.{method}({joined});\n");
    }
    let mut out = format!("        argv.{method}(\n");
    for argument in arguments {
        out.push_str(&format!("            {argument},\n"));
    }
    out.push_str("        );\n");
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;
    use crate::ir;
    use crate::versions::Versions;

    fn contract() -> Ir {
        ir::load(&ir::tests::documents()).expect("the goldens load")
    }

    fn golden_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/rust")
    }

    fn empty_ir(types: Vec<TypeDef>) -> Ir {
        Ir {
            types,
            roots: Vec::new(),
            globals: Vec::new(),
            commands: Vec::new(),
            exit_codes: Vec::new(),
            categories: Vec::new(),
            details: Vec::new(),
            env: Vec::new(),
            versions: Versions::default(),
        }
    }

    fn field(name: &str, ty: TypeRef) -> Field {
        Field {
            name: name.to_owned(),
            description: String::new(),
            ty,
            required: true,
        }
    }

    fn definition(name: &str, shape: Shape) -> TypeDef {
        TypeDef {
            name: name.to_owned(),
            description: String::new(),
            shape,
        }
    }

    #[test]
    fn two_runs_are_byte_identical() {
        let ir = contract();
        assert_eq!(generate(&ir), generate(&ir));
    }

    #[test]
    fn files_come_out_sorted_and_the_crate_root_is_among_them() {
        let paths: Vec<_> = generate(&contract()).into_iter().map(|file| file.path).collect();
        let mut sorted = paths.clone();
        sorted.sort();
        assert_eq!(paths, sorted);
        assert!(paths.contains(&PathBuf::from(CRATE_ROOT)));
    }

    #[test]
    fn the_committed_golden_is_what_the_generator_emits() {
        let generated = generate(&contract());
        let mut committed: BTreeSet<String> = std::fs::read_dir(golden_dir())
            .expect("the golden directory exists")
            .map(|entry| {
                entry
                    .expect("a readable entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert!(!committed.is_empty(), "no committed golden files were read");
        for file in &generated {
            let name = file.path.to_string_lossy().into_owned();
            let on_disk = std::fs::read_to_string(golden_dir().join(&file.path))
                .unwrap_or_else(|error| panic!("{name}: {error}; regenerate with `ocx-sdkgen --lang rust`"));
            assert!(
                on_disk == file.contents,
                "{name} differs from the generator's output; regenerate the golden"
            );
            committed.remove(&name);
        }
        assert!(
            committed.is_empty(),
            "committed files the generator no longer emits: {committed:?}"
        );
    }

    #[test]
    fn every_file_carries_the_license_header_and_stays_inside_the_line_width() {
        for file in generate(&contract()) {
            let name = file.path.display().to_string();
            assert!(
                file.contents.starts_with(LICENSE_HEADER.trim_end()),
                "{name}: no license header"
            );
            for (number, line) in file.contents.lines().enumerate() {
                let width = line.chars().count();
                // rustfmt cannot break a string literal, so a long summary is the one line it leaves wide.
                let unbreakable = line.trim_start().starts_with("summary: \"");
                assert!(
                    width <= LINE_WIDTH || unbreakable,
                    "{name}:{}: {width} columns",
                    number + 1
                );
            }
        }
    }

    fn positional(id: &str, position: u32, terminated: bool, after_terminator: bool) -> Arg {
        Arg {
            id: id.to_owned(),
            long: None,
            position: Some(position),
            multiple: true,
            value: ValueKind::String,
            required: true,
            after_terminator,
            terminated,
            allow_hyphen_values: false,
            stdin_secret: false,
            negative: None,
            bare: false,
            help: String::new(),
        }
    }

    #[test]
    fn every_positional_after_a_terminated_one_is_preceded_by_the_terminator() {
        let (first, second, third) = (
            positional("first", 1, true, false),
            positional("second", 2, true, false),
            positional("third", 3, false, false),
        );
        let emitted = options_struct("XArgs", "", &[&first, &second, &third], &[]);
        let calls: Vec<_> = emitted
            .lines()
            .filter_map(|line| line.trim().strip_prefix("argv."))
            .map(|call| call.split('(').next().unwrap_or_default())
            .collect();
        assert_eq!(
            calls,
            ["positional", "terminator", "positional", "terminator", "positional"]
        );
        let tail_operand = positional("rest", 2, false, true);
        let emitted = options_struct("YArgs", "", &[&first, &tail_operand], &[]);
        assert!(!emitted.contains("terminator"), "{emitted}");
    }

    fn pair(id: &str, help: &str, negative_help: &str) -> Arg {
        let mut arg = flag(id, ValueKind::Switch, false, false, help);
        arg.negative = Some(crate::ir::Negative {
            long: format!("no-{}", id.replace('_', "-")),
            help: negative_help.to_owned(),
        });
        arg
    }

    #[test]
    fn a_pair_is_one_optional_boolean_with_one_setter() {
        let pull = pair("pull", "Pulls the packages.", "Skips the pull.");
        let emitted = options_struct("XArgs", "", &[&pull], &[]);
        let flat = emitted.replace("\n    /// ", " ");
        assert!(emitted.contains("    pull: Option<bool>,\n"), "{emitted}");
        assert_eq!(emitted.matches("Option<bool>").count(), 1, "{emitted}");
        assert_eq!(emitted.matches("pub fn with_").count(), 1, "{emitted}");
        assert!(!emitted.contains("with_no_pull"), "{emitted}");
        assert_eq!(emitted.matches("argv.switch(\"").count(), 2, "{emitted}");
        assert!(
            emitted.contains("pub fn with_pull(mut self, value: bool) -> Self {\n        self.pull = Some(value);"),
            "{emitted}"
        );
        assert!(
            emitted.contains("argv.switch(\"pull\", self.pull == Some(true));"),
            "{emitted}"
        );
        assert!(
            emitted.contains("argv.switch(\"no-pull\", self.pull == Some(false));"),
            "{emitted}"
        );
        assert!(flat.contains("`true` passes `--pull`."), "{emitted}");
        assert!(
            emitted.contains("`false` passes `--no-pull`. Skips the pull."),
            "{emitted}"
        );
        assert!(flat.contains(UNSET_SENTENCE), "{emitted}");
        assert!(flat.contains(UNCALLED_SENTENCE), "{emitted}");
    }

    #[test]
    fn a_pair_doc_ends_a_help_without_a_final_period_before_the_next_sentence() {
        let pull = pair("pull", "Pulls the packages", "Skips the pull");
        let flat = options_struct("XArgs", "", &[&pull], &[]).replace("\n    /// ", " ");
        assert!(flat.contains("Pulls the packages. `true` passes `--pull`."), "{flat}");
        assert!(flat.contains("`false` passes `--no-pull`. Skips the pull."), "{flat}");
    }

    #[test]
    fn a_pair_doc_is_written_whole_however_long_its_helps_are() {
        let help = format!("Pulls {}packages.", "many ".repeat(80));
        let negative = format!("Skips {}pulls.", "all ".repeat(80));
        let pull = pair("pull", &help, &negative);
        let flat = options_struct("XArgs", "", &[&pull], &[]).replace("\n    /// ", " ");
        assert_eq!(flat.matches(&help).count(), 2, "{flat}");
        assert_eq!(flat.matches(&negative).count(), 2, "{flat}");
        assert_eq!(flat.matches("`true` passes `--pull`.").count(), 2, "{flat}");
        assert_eq!(flat.matches("`false` passes `--no-pull`.").count(), 2, "{flat}");
        assert_eq!(flat.matches(UNSET_SENTENCE).count(), 1, "{flat}");
        assert_eq!(flat.matches(UNCALLED_SENTENCE).count(), 1, "{flat}");
        assert!(!flat.contains("..."), "{flat}");
    }

    #[test]
    fn a_plain_doc_is_still_capped_to_its_leading_sentences() {
        let long = "Pulls the packages. ".repeat(30);
        let written = doc(&long, 4);
        assert_eq!(written.lines().count(), DOC_LINES, "{written}");
        assert!(written.ends_with("packages.\n"), "{written}");
    }

    const UNSET_SENTENCE: &str = "`None` passes neither flag and leaves the choice to ocx.";
    const UNCALLED_SENTENCE: &str = "Without this call, neither flag is passed and ocx decides.";

    #[test]
    fn every_pair_doc_of_the_contract_holds_all_three_state_sentences() {
        let commands = emitted("commands.rs").replace("\n    /// ", " ");
        for (sentence, expected) in [
            ("`true` passes `--", 90),
            ("`false` passes `--no-", 90),
            (UNSET_SENTENCE, 45),
            (UNCALLED_SENTENCE, 45),
        ] {
            assert_eq!(commands.matches(sentence).count(), expected, "{sentence}");
        }
        let ir = contract();
        let pairs: Vec<&Arg> = ir
            .globals
            .iter()
            .chain(ir.commands.iter().flat_map(|command| command.args.iter()))
            .filter(|arg| arg.negative.is_some() && !OWNED_GLOBALS.contains(&arg.id.as_str()))
            .collect();
        assert!(!pairs.is_empty(), "the contract has pairs");
        for arg in pairs {
            let negative = arg.negative.as_ref().expect("a pair");
            for help in [&arg.help, &negative.help].into_iter().filter(|help| !help.is_empty()) {
                let whole = rustdoc_text(&sentence(help));
                assert!(
                    commands.contains(&whole),
                    "the doc of `{}` lost part of {whole:?}",
                    arg.id
                );
            }
        }
    }

    fn choice_flag(id: &str, multiple: bool) -> Arg {
        let values = vec!["a".to_owned(), "b".to_owned()];
        flag(id, ValueKind::Choice(values), false, multiple, "Picks one.")
    }

    fn types_of(args: &[&Arg]) -> Vec<ChoiceType> {
        args.iter()
            .filter_map(|arg| match &arg.value {
                ValueKind::Choice(values) => Some(ChoiceType {
                    name: crate::shape::choice_name(&arg.id),
                    long: arg.long.clone(),
                    values: values.clone(),
                }),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_repeatable_choice_flag_is_a_list_of_its_enum() {
        let mode = choice_flag("mode", true);
        let emitted = options_struct("XArgs", "", &[&mode], &types_of(&[&mode]));
        assert!(emitted.contains("    mode: Vec<ModeChoice>,\n"), "{emitted}");
        assert!(
            emitted.contains("pub fn with_mode(mut self, value: impl IntoIterator<Item = ModeChoice>) -> Self {"),
            "{emitted}"
        );
        assert!(
            emitted.contains("self.mode.iter().copied().map(ModeChoice::as_str)"),
            "{emitted}"
        );
    }

    #[test]
    fn a_bare_flag_takes_an_integer_or_a_choice_as_its_value() {
        let mut jobs = flag("jobs", ValueKind::Integer, false, false, "Parallelism.");
        jobs.bare = true;
        let emitted = options_struct("XArgs", "", &[&jobs], &[]);
        assert!(emitted.contains("    jobs: Option<Option<i64>>,\n"), "{emitted}");
        assert!(emitted.contains("self.jobs = Some(Some(value));"), "{emitted}");
        assert!(
            emitted.contains("self.jobs.iter().flatten().map(ToString::to_string)"),
            "{emitted}"
        );
        let mut mode = choice_flag("mode", false);
        mode.bare = true;
        let emitted = options_struct("XArgs", "", &[&mode], &types_of(&[&mode]));
        assert!(emitted.contains("    mode: Option<Option<ModeChoice>>,\n"), "{emitted}");
        assert!(
            emitted.contains("self.mode.iter().flatten().copied().map(ModeChoice::as_str)"),
            "{emitted}"
        );
    }

    #[test]
    fn a_method_chain_breaks_one_call_per_line_only_when_it_is_wide() {
        let calls = [
            ".iter()",
            ".flatten()",
            ".copied()",
            ".map(BuildTimestampChoice::as_str)",
        ];
        assert_eq!(
            method_chain("self.ci", &calls, 16),
            "self.ci.iter().flatten().copied().map(BuildTimestampChoice::as_str)"
        );
        assert_eq!(
            method_chain("self.build_timestamp", &calls, 16),
            "self.build_timestamp\n                .iter()\n                .flatten()\n                .copied()\n                .map(BuildTimestampChoice::as_str)"
        );
    }

    #[test]
    fn a_chain_breaks_only_past_the_chain_width() {
        // 60 % of the repository's `max_width = 120`, as `CHAIN_WIDTH` documents. rustfmt itself confirms the width:
        // `cargo fmt --check` reads the generated golden, which `ocx_sdk_consumer` compiles through `#[path]`.
        const RUSTFMT_CHAIN_WIDTH: usize = 72;
        let calls = [".iter()", ".flatten()"];
        let tail = calls.concat().len();
        let at = "x".repeat(RUSTFMT_CHAIN_WIDTH - tail);
        assert_eq!(method_chain(&at, &calls, 16), format!("{at}.iter().flatten()"));
        let over = "x".repeat(RUSTFMT_CHAIN_WIDTH - tail + 1);
        assert_eq!(
            method_chain(&over, &calls, 16),
            format!("{over}\n                .iter()\n                .flatten()")
        );
        let tail = ".into_iter().collect()".len();
        let at = "x".repeat(RUSTFMT_CHAIN_WIDTH - tail);
        assert_eq!(
            convert("Vec<i64>", &at, 8, false).1,
            format!("{at}.into_iter().collect()")
        );
        let over = "x".repeat(RUSTFMT_CHAIN_WIDTH - tail + 1);
        assert_eq!(
            convert("Vec<i64>", &over, 8, false).1,
            format!("{over}\n            .into_iter()\n            .collect()")
        );
    }

    #[test]
    fn a_long_chain_in_a_push_is_one_call_per_line_and_the_call_is_vertical() {
        let mut long = choice_flag("build_timestamp", false);
        long.bare = true;
        let emitted = options_struct("XArgs", "", &[&long], &types_of(&[&long]));
        assert!(
            emitted.contains(
                "            self.build_timestamp\n                .iter()\n                .flatten()\n                .copied()\n                .map(BuildTimestampChoice::as_str),\n"
            ),
            "{emitted}"
        );
    }

    #[test]
    fn a_choice_enum_names_its_flag_and_documents_a_value_on_one_line() {
        let choice = ChoiceType {
            name: "CiChoice".to_owned(),
            long: Some("ci".to_owned()),
            values: vec!["github".to_owned(), "x\nfn injected() {}".to_owned()],
        };
        let emitted = choice_enum(&choice);
        assert!(
            emitted.starts_with("/// The values `--ci` accepts.\n#[derive("),
            "{emitted}"
        );
        assert!(
            emitted.contains("    /// The `github` value.\n    Github,"),
            "{emitted}"
        );
        assert!(
            emitted.contains("    /// The `x fn injected() {}` value.\n"),
            "{emitted}"
        );
        assert!(
            emitted.lines().all(|line| !line.starts_with("fn injected")),
            "{emitted}"
        );
        let generic = choice_enum(&ChoiceType { long: None, ..choice });
        assert!(
            generic.starts_with("/// The values a choice argument accepts.\n"),
            "{generic}"
        );
    }

    #[test]
    fn every_choice_enum_of_the_contract_has_its_own_doc() {
        let types = choice_types(&contract());
        let docs: BTreeSet<String> = types
            .iter()
            .map(|choice| choice_enum(choice).lines().next().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(docs.len(), types.len(), "{docs:?}");
    }

    #[test]
    fn a_bare_setter_doc_ends_a_help_without_a_period() {
        let mut ci = flag("ci", ValueKind::String, false, false, "Names the CI system");
        ci.bare = true;
        let emitted = options_struct("XArgs", "", &[&ci], &[]);
        assert!(
            emitted.contains("replacing any value set before. Names the CI system.\n"),
            "{emitted}"
        );
    }

    #[test]
    fn a_bare_setter_says_what_it_passes_and_repeats_the_help() {
        let mut ci = flag("ci", ValueKind::String, false, false, "Names the CI system.");
        ci.bare = true;
        let emitted = options_struct("XArgs", "", &[&ci], &[]);
        assert!(
            emitted.contains(
                "    /// Passes `--ci` with no value, replacing any value set before. Names the CI system.\n    #[must_use]\n    pub fn with_ci_bare("
            ),
            "{emitted}"
        );
    }

    #[test]
    fn the_bools_allowance_counts_only_the_plain_bool_fields() {
        let allow = "#[allow(clippy::struct_excessive_bools";
        let (a, b, c, d) = (
            flag("a", ValueKind::Switch, false, false, ""),
            flag("b", ValueKind::Switch, false, false, ""),
            flag("c", ValueKind::Switch, false, false, ""),
            flag("d", ValueKind::Switch, false, false, ""),
        );
        let (p, q) = (pair("p", "", ""), pair("q", "", ""));
        let few = options_struct("XArgs", "", &[&a, &b, &c, &p, &q], &[]);
        assert!(!few.contains(allow), "pairs are not plain bools: {few}");
        let many = options_struct("XArgs", "", &[&a, &b, &c, &d, &p], &[]);
        assert!(many.contains(allow), "{many}");
    }

    /// End to end over the real documents: it goes red when the lowering stops folding a `--x`/`--no-x` pair into one
    /// argument, or when the emitter writes a setter for `Arg.negative` or drops its push.
    #[test]
    fn no_struct_has_a_setter_for_a_negative_side() {
        let ir = contract();
        let pairs: Vec<&Arg> = ir
            .globals
            .iter()
            .chain(ir.commands.iter().flat_map(|command| command.args.iter()))
            .filter(|arg| arg.negative.is_some())
            .collect();
        assert_eq!(pairs.len(), 45);
        let commands = emitted("commands.rs");
        for arg in pairs {
            let long = &arg.negative.as_ref().expect("a pair").long;
            let setter = format!("pub fn with_{}(", long.replace('-', "_"));
            assert!(!commands.contains(&setter), "{setter}");
            let push = format!("argv.switch({long:?}, self.{} == Some(false));", ident(&arg.id));
            assert!(commands.contains(&push), "{push}");
        }
    }

    #[test]
    fn a_lone_negative_switch_is_unchanged() {
        let lone = flag("no_tty", ValueKind::Switch, false, false, "No terminal.");
        let emitted = options_struct("XArgs", "", &[&lone], &[]);
        assert!(emitted.contains("    no_tty: bool,\n"), "{emitted}");
        assert!(
            emitted.contains("pub fn with_no_tty(mut self, value: bool) -> Self {"),
            "{emitted}"
        );
        assert!(emitted.contains("argv.switch(\"no-tty\", self.no_tty);"), "{emitted}");
    }

    fn flag(id: &str, value: ValueKind, required: bool, multiple: bool, help: &str) -> Arg {
        Arg {
            id: id.to_owned(),
            long: Some(id.replace('_', "-")),
            position: None,
            value,
            required,
            multiple,
            after_terminator: false,
            terminated: false,
            allow_hyphen_values: false,
            stdin_secret: false,
            negative: None,
            bare: false,
            help: help.to_owned(),
        }
    }

    fn bare_flag(id: &str) -> Arg {
        let mut arg = flag(id, ValueKind::String, false, false, "");
        arg.bare = true;
        arg
    }

    #[test]
    fn a_bare_flag_has_a_second_setter() {
        let emitted: String = generate(&contract()).into_iter().map(|file| file.contents).collect();
        assert_eq!(emitted.matches("_bare(mut self) -> Self {").count(), 7, "{emitted}");
        let one = options_struct("XArgs", "", &[&bare_flag("ci")], &[]);
        assert!(
            one.contains(
                "    ci: Option<Option<String>>,
"
            ),
            "{one}"
        );
        assert!(
            one.contains("pub fn with_ci_bare(mut self) -> Self {\n        self.ci = Some(None);\n        self\n    }"),
            "{one}"
        );
        assert!(one.contains("self.ci = Some(Some(value.into()));"), "{one}");
        assert!(one.contains("argv.switch(\"ci\", self.ci == Some(None));"), "{one}");
        assert!(one.contains("self.ci.iter().flatten()"), "{one}");
        assert!(
            one.contains(
                "#[allow(clippy::option_option, reason = \"unset, flag alone and flag with a value\")]\n    ci: "
            ),
            "{one}"
        );
    }

    #[test]
    fn a_bare_flag_with_no_help_gets_only_the_passes_sentence() {
        let one = options_struct("XArgs", "", &[&bare_flag("ci")], &[]);
        assert!(
            one.contains("    /// Passes `--ci` with no value, replacing any value set before.\n    #[must_use]\n"),
            "{one}"
        );
    }

    #[test]
    fn a_code_fence_in_a_help_never_opens_a_rustdoc_code_block() {
        let text = rustdoc_text("Before.\n~~~\nfn x() {}\n```\nafter");
        assert!(!text.contains("~~~") && !text.contains("```"), "{text}");
    }

    #[test]
    fn a_word_that_reads_as_code_is_backticked_in_a_doc_and_a_plain_one_is_not() {
        assert_eq!(
            backtick_identifiers("Set by OCX_NO_VERIFY or sigstore.{name}.rekor_url, see CycloneDX and `kept_as_is`."),
            "Set by `OCX_NO_VERIFY` or `sigstore.{name}.rekor_url`, see `CycloneDX` and `kept_as_is`."
        );
        assert_eq!(
            backtick_identifiers("Skip the check (OCX_OFFLINE) for `a b_c` once"),
            "Skip the check (`OCX_OFFLINE`) for `a b_c` once"
        );
        assert_eq!(
            backtick_identifiers("Plain words, an OCX or SDK acronym."),
            "Plain words, an OCX or SDK acronym."
        );
    }

    #[test]
    fn an_exit_table_merges_the_patterns_that_share_a_result() {
        let rows: Vec<(String, String)> = [("A", "X"), ("B", "Y"), ("C", "X")]
            .into_iter()
            .map(|(pattern, result)| (format!("Self::{pattern}"), result.to_owned()))
            .collect();
        let table = option_table("code", "Code", &rows);
        assert!(table.contains("Self::A | Self::C => Some(X),"), "{table}");
        assert!(table.contains("Self::B => Some(Y),"), "{table}");
        assert!(
            table.starts_with("    #[must_use]\n    pub fn code(&self) -> Option<Code> {"),
            "{table}"
        );
    }

    #[test]
    fn an_argument_struct_spells_its_defaults_and_marks_every_constructor_and_setter_must_use() {
        let emitted = emitted("commands.rs");
        assert!(!emitted.contains("Default::default()"), "no `default_trait_access` hit");
        assert!(emitted.contains("platform: None,"), "an optional argument starts unset");
        assert!(
            emitted.contains("#[must_use]\n    pub fn new("),
            "a constructor is must_use"
        );
        // `GlobalOptions` holds more than three switches.
        assert!(
            emitted.contains(
                "#[allow(clippy::struct_excessive_bools, reason = \"one field per command-line switch\")]\npub struct GlobalOptions"
            ),
            "{emitted}"
        );
    }

    #[test]
    fn every_command_documents_its_errors() {
        let commands = emitted("commands.rs");
        let functions = commands.matches("    pub fn ").count()
            - commands.matches("    pub fn with_").count()
            - commands.matches("    pub fn new(").count()
            - commands.matches("    pub fn as_str(").count();
        assert_eq!(commands.matches("    /// # Errors\n").count(), functions);
    }

    #[test]
    fn a_struct_with_required_arguments_takes_them_in_new_and_offers_a_setter_per_optional() {
        let packages = positional("packages", 1, false, false);
        let platform = flag("platform", ValueKind::Platform, false, false, "Target platform.");
        let tag = flag("tag", ValueKind::String, true, false, "The tag.");
        let jobs = flag("jobs", ValueKind::Integer, false, false, "Parallelism.");
        let dir = flag("dir", ValueKind::Path, false, true, "Search directories.");
        let all = flag("all", ValueKind::Switch, false, false, "Everything.");
        let emitted = options_struct("XArgs", "", &[&packages, &platform, &tag, &jobs, &dir, &all], &[]);
        assert!(
            !emitted.contains("pub packages") && !emitted.contains("pub platform"),
            "{emitted}"
        );
        assert!(emitted.contains("    packages: Vec<String>,\n"), "{emitted}");
        assert!(emitted.contains("#[derive(Clone, Debug, PartialEq)]"), "{emitted}");
        assert!(!emitted.contains("non_exhaustive"), "{emitted}");
        assert!(
            emitted.contains(
                "pub fn new(packages: impl IntoIterator<Item = impl Into<String>>, tag: impl Into<String>) -> Self {"
            ),
            "{emitted}"
        );
        for setter in [
            "pub fn with_platform(mut self, value: impl Into<String>) -> Self {",
            "pub fn with_jobs(mut self, value: i64) -> Self {",
            "pub fn with_dir(mut self, value: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {",
            "pub fn with_all(mut self, value: bool) -> Self {",
        ] {
            assert!(emitted.contains(setter), "{setter}\n{emitted}");
        }
        assert!(
            emitted.contains("/// Target platform.\n    #[must_use]\n    pub fn with_platform"),
            "{emitted}"
        );
        assert!(
            !emitted.contains("with_packages") && !emitted.contains("with_tag"),
            "{emitted}"
        );
    }

    #[test]
    fn a_struct_without_required_arguments_derives_default_and_has_a_bare_new() {
        let all = flag("all", ValueKind::Switch, false, false, "Everything.");
        let emitted = options_struct("XArgs", "", &[&all], &[]);
        assert!(
            emitted.contains("#[derive(Clone, Debug, Default, PartialEq)]"),
            "{emitted}"
        );
        assert!(emitted.contains("pub fn new() -> Self {"), "{emitted}");
        assert!(
            emitted.contains("pub fn with_all(mut self, value: bool) -> Self {"),
            "{emitted}"
        );
        assert!(emitted.contains("    all: bool,\n"), "{emitted}");
    }

    #[test]
    fn global_options_are_private_fields_with_a_setter_each_and_no_required_parameter() {
        let commands = generate(&contract())
            .into_iter()
            .find(|file| file.path == Path::new("commands.rs"))
            .expect("commands.rs is generated")
            .contents;
        let globals = commands
            .split_once("pub struct GlobalOptions {\n")
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .expect("GlobalOptions is generated")
            .0;
        assert!(!globals.contains("pub "), "{globals}");
        assert!(commands.contains("pub fn new() -> Self {"));
        assert!(commands.contains("pub fn with_config(mut self, value: impl Into<PathBuf>) -> Self {"));
        assert!(commands.contains("pub fn with_offline(mut self, value: bool) -> Self {"));
        assert!(commands.contains("pub fn with_jobs(mut self, value: i64) -> Self {"));
    }

    #[test]
    fn a_choice_setter_takes_its_enum() {
        let ir = contract();
        let commands = emitted("commands.rs");
        let optional_choices: Vec<&str> = ir
            .globals
            .iter()
            .chain(ir.commands.iter().flat_map(|command| command.args.iter()))
            .filter(|arg| {
                matches!(arg.value, ValueKind::Choice(_))
                    && !OWNED_GLOBALS.contains(&arg.id.as_str())
                    && !is_required(arg)
            })
            .map(|arg| arg.id.as_str())
            .collect();
        assert!(!optional_choices.is_empty(), "the contract has optional choice flags");
        let mut seen = 0;
        for id in &optional_choices {
            let prefix = format!("pub fn {}(", ident(&format!("with_{id}")));
            let lines: Vec<&str> = commands
                .lines()
                .filter(|line| line.trim_start().starts_with(&prefix))
                .collect();
            assert!(!lines.is_empty(), "no setter for {id}");
            for line in lines {
                seen += 1;
                assert!(!line.contains("impl Into<String>"), "{line}");
                assert!(line.contains(&crate::shape::choice_name(id)), "{line}");
            }
        }
        assert!(
            seen >= optional_choices.len(),
            "{seen} setters read for {} flags",
            optional_choices.len()
        );
    }

    #[test]
    fn one_enum_per_choice_type() {
        let commands = emitted("commands.rs");
        let types = crate::shape::choice_types(&contract());
        assert_eq!(types.len(), 16);
        for choice in &types {
            let head = format!(
                "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]\n#[non_exhaustive]\npub enum {} {{\n",
                choice.name
            );
            let (_, rest) = commands
                .split_once(&head)
                .unwrap_or_else(|| panic!("{} is not emitted", choice.name));
            let body = rest.split_once("\n}\n").expect("the enum closes").0;
            for value in &choice.values {
                assert!(body.contains(&format!("    {},", variant_name(value))), "{body}");
            }
            assert!(
                commands.contains(&format!("impl {} {{", choice.name))
                    && commands.contains("pub fn as_str(self) -> &'static str"),
                "{} has no as_str",
                choice.name
            );
        }
        let timestamp = types
            .iter()
            .find(|choice| choice.name == "BuildTimestampChoice")
            .expect("BuildTimestampChoice exists");
        assert!(timestamp.values.iter().any(|value| value == "none"));
        assert!(commands.contains("pub enum BuildTimestampChoice {"));
    }

    fn emitted(name: &str) -> String {
        let files = generate(&contract());
        let file = files
            .iter()
            .find(|file| file.path.ends_with(name))
            .unwrap_or_else(|| panic!("{name} is generated"));
        file.contents.clone()
    }

    /// `cargo-semver-checks` counts a new public field on a struct a caller can build as a major break, so a type
    /// the caller only reads must not be buildable outside the crate.
    #[test]
    fn every_report_struct_is_non_exhaustive() {
        let types = emitted("types.rs");
        let lines: Vec<&str> = types.lines().collect();
        let mut structs = 0;
        for (index, line) in lines.iter().enumerate() {
            if line.starts_with("pub struct ") {
                structs += 1;
                assert_eq!(lines[index - 1], "#[non_exhaustive]", "{line}");
            }
        }
        assert!(structs > 100, "{structs} report structs");
    }

    #[test]
    fn the_runtime_outputs_and_the_environment_entry_are_non_exhaustive() {
        let runtime = emitted("runtime.rs");
        // `Outcome` and `Error` may gain a variant, `Raw`, `Limits` and `Handshake` a field. The other public items hold
        // private fields only (`Ocx`, `CancelToken`, `Secret`, `EnvName`, `EnvPattern`, the argument structs), so no
        // caller names their layout and a new field is not a break.
        for item in [
            "pub enum Outcome<R> {",
            "pub enum Error {",
            "pub struct Raw {",
            "pub struct Limits {",
            "pub struct Handshake {",
        ] {
            assert!(runtime.contains(&format!("#[non_exhaustive]\n{item}")), "{item}");
        }
        for variant in ["Exited", "ContractMismatch", "Unsupported", "InvalidArgument"] {
            assert!(
                runtime.contains(&format!("    #[non_exhaustive]\n    {variant} {{")),
                "Error::{variant}"
            );
        }
        assert!(
            runtime.contains("    #[non_exhaustive]\n    Failed {"),
            "Outcome::Failed"
        );
        let env = emitted("env.rs");
        assert!(env.contains("#[non_exhaustive]\npub struct EnvVar {"));
    }

    #[test]
    fn a_tuple_like_or_unit_variant_and_a_private_field_struct_stay_without_the_attribute() {
        let runtime = emitted("runtime.rs");
        for item in ["pub struct Ocx {", "pub struct CancelToken("] {
            assert!(!runtime.contains(&format!("#[non_exhaustive]\n{item}")), "{item}");
        }
        assert!(!runtime.contains("    #[non_exhaustive]\n    Spawn("), "Error::Spawn");
    }

    /// What a caller needs stays public; the argv builder, the spawner and the call plumbing leave the API, so a
    /// change to them is not a semver event.
    #[test]
    fn the_wire_and_spawn_internals_are_crate_private_and_the_caller_facing_items_stay_public() {
        let root = emitted("lib.rs");
        assert!(root.contains("pub(crate) mod spawn;\n"), "{root}");
        assert!(root.contains("pub(crate) mod wire;\n"), "{root}");
        assert!(
            root.contains("pub use wire::{Secret, Unknowns};"),
            "the two wire items a caller names are re-exported"
        );
        // One public path per item: the modules whose items are all re-exported at the root are crate-private, the
        // namespaces callers write (`contract::`, `env::`, `types::`) are public and not re-exported.
        for module in ["contract", "env", "types"] {
            assert!(root.contains(&format!("\npub mod {module};\n")), "{module}");
            assert!(
                !root.contains(&format!("pub use {module}::")),
                "{module} is a namespace, not re-exported"
            );
        }
        for module in ["commands", "runtime"] {
            assert!(root.contains(&format!("\npub(crate) mod {module};\n")), "{module}");
            assert!(
                root.contains(&format!("pub use {module}::")),
                "{module} is re-exported at the root"
            );
        }

        let wire = emitted("wire.rs");
        for item in [
            "pub(crate) struct Argv {",
            "pub(crate) struct Invocation {",
            "pub(crate) enum Presence {",
            "pub(crate) enum Hyphen {",
            "pub(crate) fn field<",
            "pub(crate) fn payload<",
        ] {
            assert!(wire.contains(item), "{item}");
        }
        for item in ["pub trait Unknowns: sealed::Sealed {", "pub struct Secret(Vec<u8>);"] {
            assert!(wire.contains(item), "{item}");
        }
        // Callers read the traits and never implement them: a method added later is not a break.
        assert!(
            wire.contains("pub(crate) mod sealed {\n    pub trait Sealed {}\n}"),
            "{wire}"
        );
        assert!(emitted("contract.rs").contains("pub trait Decoded: Unknowns {"));
        let types = emitted("types.rs");
        assert_eq!(
            types.matches("\nimpl Sealed for ").count(),
            types.matches("\nimpl Unknowns for ").count(),
            "every generated type that implements `Unknowns` is sealed in"
        );
        let public: Vec<&str> = wire
            .lines()
            .filter(|line| line.trim_start().starts_with("pub fn "))
            .map(str::trim)
            .collect();
        assert_eq!(
            public,
            [
                "pub fn new(bytes: impl Into<Vec<u8>>) -> Self {",
                "pub fn expose(&self) -> &[u8] {"
            ],
            "only `Secret` has public functions in wire"
        );

        let spawn = emitted("spawn.rs");
        for item in [
            "pub(crate) struct Output {",
            "pub(crate) fn parent_environment()",
            "pub(crate) fn child_environment(",
            "pub(crate) fn run(",
        ] {
            assert!(spawn.contains(item), "{item}");
        }
        assert!(
            !spawn.lines().any(|line| line.starts_with("pub ")),
            "every spawn item is crate-private"
        );

        let runtime = emitted("runtime.rs");
        for method in [
            "argv",
            "call",
            "call_outcome",
            "call_empty",
            "call_raw",
            "call_passthrough",
        ] {
            assert!(
                runtime.contains(&format!("    pub(crate) fn {method}")),
                "Ocx::{method}"
            );
        }
        for function in ["decode_report", "check_version", "locate"] {
            assert!(
                runtime.contains(&format!("\npub(crate) fn {function}")),
                "runtime::{function}"
            );
        }
        for file in generate(&contract()) {
            let name = file.path.display().to_string();
            for line in file.contents.lines() {
                let public_signature = line.trim_start().starts_with("pub fn ") || line.starts_with("pub use ");
                assert!(
                    !(public_signature && (line.contains("Argv") || line.contains("Invocation"))),
                    "{name}: a public item names a crate-private type: {line}"
                );
            }
        }
    }

    #[test]
    fn the_environment_read_keeps_its_item_level_allow_with_a_reason() {
        let spawn = emitted("spawn.rs");
        let (before, _) = spawn
            .split_once("pub(crate) fn parent_environment()")
            .expect("parent_environment is generated");
        let attribute = before.rsplit_once("#[allow(").expect("an item-level allow").1;
        assert!(
            attribute.starts_with("\n    clippy::disallowed_methods,\n    reason = "),
            "{attribute}"
        );
        assert!(!spawn.contains("#![allow("), "no crate-level allow");
    }

    /// A crate-private item the contract does not use warns as dead code, and a downstream crate builds with warnings
    /// denied; which `Hyphen` variants and `Argv` builders get used depends on the contract.
    #[test]
    fn the_contract_dependent_wire_items_allow_dead_code_with_a_reason() {
        let wire = emitted("wire.rs");
        let allow = "#[allow(\n    dead_code,\n    reason = ";
        assert_eq!(wire.matches(allow).count(), 2, "{wire}");
        for item in ["pub(crate) enum Hyphen {", "impl Argv {"] {
            let (before, _) = wire.split_once(item).expect(item);
            assert!(before.trim_end().ends_with(")]"), "{item}");
            assert!(
                before
                    .rsplit_once("#[allow(")
                    .is_some_and(|(_, a)| a.contains("dead_code")),
                "{item}"
            );
        }
        assert!(!wire.contains("#![allow("), "no crate-level allow");
    }

    #[test]
    fn limits_carry_an_optional_timeout_that_defaults_to_none() {
        let runtime = emitted("runtime.rs");
        assert!(
            runtime.contains("    pub timeout: Option<Duration>,\n}"),
            "the field is the last of Limits"
        );
        assert!(
            runtime.contains("            timeout: None,\n"),
            "the default sets no deadline"
        );
        assert!(
            runtime.contains("#[non_exhaustive]\npub struct Limits {"),
            "Limits stays non-exhaustive"
        );
    }

    #[test]
    fn a_timeout_is_its_own_non_exhaustive_error_that_names_the_deadline() {
        let runtime = emitted("runtime.rs");
        assert!(
            runtime.contains("    #[non_exhaustive]\n    TimedOut {\n        timeout: Duration,"),
            "Error::TimedOut"
        );
        assert!(
            runtime.contains("Self::TimedOut { timeout, command } => write!("),
            "the message names the command and the deadline"
        );
        let spawn = emitted("spawn.rs");
        assert!(
            spawn.contains("return Err(Error::TimedOut { timeout, command });"),
            "the poll loop reports it"
        );
        assert!(
            spawn.contains("command.process_group(0);"),
            "a Unix call leads its own group"
        );
        assert!(
            spawn.contains("kill-on-close Job Object"),
            "a Windows call is held in a job"
        );
    }

    /// The process-tree kill declares its own FFI (the SDK has no `libc` or `windows-sys`), so every `unsafe` needs
    /// its reason and its lint allowance on the item, never on the module or the crate.
    #[test]
    fn every_unsafe_item_has_a_safety_comment_and_an_item_level_allowance() {
        let spawn = emitted("spawn.rs");
        let lines: Vec<&str> = spawn.lines().collect();
        let (mut blocks, mut externs) = (0, 0);
        for (index, line) in lines.iter().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") {
                continue;
            }
            if code.contains("unsafe {") {
                blocks += 1;
                assert!(
                    lines[index.saturating_sub(4)..index]
                        .iter()
                        .any(|before| before.contains("// SAFETY:")),
                    "line {}: an unsafe block without a SAFETY comment",
                    index + 1
                );
            }
            if code.starts_with("unsafe extern ") {
                externs += 1;
                let attributes = lines[..index]
                    .iter()
                    .rev()
                    .take_while(|before| !before.is_empty() && !before.starts_with("//"))
                    .fold(String::new(), |all, before| all + before);
                assert!(
                    attributes.contains("allow(") && attributes.contains("unsafe_code"),
                    "{code}"
                );
            }
        }
        assert!(
            blocks >= 4 && externs == 2,
            "{blocks} unsafe blocks, {externs} extern blocks"
        );
        assert!(!spawn.contains("#![allow("), "no crate or module-level allowance");
        for dependency in ["libc", "windows_sys", "windows-sys"] {
            assert!(
                !spawn.contains(&format!("{dependency}::")),
                "{dependency} is not a dependency"
            );
        }
    }

    #[test]
    fn every_arguments_push_is_crate_private() {
        let commands = emitted("commands.rs");
        let pushes = commands.matches("fn push(").count();
        assert!(pushes > 70, "{pushes} push functions");
        assert_eq!(
            commands
                .matches("    pub(crate) fn push(&self, argv: &mut Argv) {")
                .count(),
            pushes
        );
        assert!(!commands.contains("pub fn push"), "no public push");
        assert!(
            commands.contains("pub struct GlobalOptions {"),
            "GlobalOptions stays public"
        );
    }

    #[test]
    fn generated_files_name_their_siblings_through_super_only() {
        for file in generate(&contract()) {
            let code: String = file
                .contents
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                !code.contains("crate::"),
                "{}: a path that only works as the crate root",
                file.path.display()
            );
        }
    }

    #[test]
    fn the_generated_code_depends_on_serde_serde_json_and_std() {
        for file in generate(&contract()) {
            for line in file.contents.lines().filter(|line| line.starts_with("use ")) {
                let root = line.trim_start_matches("use ").split("::").next().unwrap_or_default();
                assert!(
                    ["serde", "serde_json", "std", "super"].contains(&root),
                    "{}: unexpected dependency in `{line}`",
                    file.path.display()
                );
            }
        }
    }

    /// The generated crate builds in other repositories, where a lint `expect`ed here may never fire and
    /// `unfulfilled_lint_expectations` would warn on every build.
    #[test]
    fn the_generated_code_suppresses_lints_with_allow_never_expect() {
        let files = generate(&contract());
        let allows = files
            .iter()
            .filter(|file| {
                let unwrapped: String = file.contents.split_whitespace().collect();
                unwrapped.contains("#[allow(clippy::disallowed_methods")
            })
            .count();
        assert_eq!(allows, 1, "the environment read in spawn.rs is the one allowed lint");
        // Every attribute sits on one item and names exactly one lint, then its reason. The emitted files carry
        // tables past the line limit, structs that mirror command-line switches or a flag-per-field document, a bare
        // flag's three-state field, the environment read and the process-kill calls.
        const LINTS: [&str; 6] = [
            "clippy::too_many_lines",
            "clippy::struct_excessive_bools",
            "clippy::option_option",
            "clippy::disallowed_methods",
            "dead_code",
            "unsafe_code",
        ];
        let mut seen = BTreeSet::new();
        for file in &files {
            assert!(
                !file.contents.contains("#![allow("),
                "{}: a crate or module `allow`",
                file.path.display()
            );
            for part in file.contents.split("#[allow(").skip(1) {
                let attribute = part.split(")]").next().unwrap_or_default();
                let attribute = attribute.split_whitespace().collect::<Vec<_>>().join(" ");
                let (lint, reason) = attribute.split_once(", ").unwrap_or((attribute.as_str(), ""));
                assert!(
                    LINTS.contains(&lint),
                    "{}: an unlisted `allow`: {attribute}",
                    file.path.display()
                );
                assert!(
                    reason.starts_with("reason = \""),
                    "{}: an `allow` of `{lint}` with no reason, or with a second lint: {attribute}",
                    file.path.display()
                );
                seen.insert(lint.to_owned());
            }
        }
        assert_eq!(
            seen.len(),
            LINTS.len(),
            "a kind of `allow` the generator no longer writes: {seen:?}"
        );
        for file in &files {
            assert!(
                !file.contents.contains("#[expect(") && !file.contents.contains("#![expect("),
                "{}: an `expect` attribute",
                file.path.display()
            );
        }
    }

    #[test]
    fn every_success_status_is_a_type_with_those_values_known() {
        let ir = contract();
        for (status, successes) in SUCCESS_STATUSES {
            let definition = ir
                .types
                .iter()
                .find(|definition| definition.name == *status)
                .unwrap_or_else(|| panic!("{status} is not a type of the contract"));
            let Shape::ScalarEnum { entries, .. } = &definition.shape else {
                panic!("{status} is not an enum");
            };
            for value in *successes {
                assert!(
                    entries.iter().any(|entry| entry.value == *value),
                    "{status} has no known value `{value}`"
                );
            }
        }
    }

    #[test]
    fn exit_code_success_is_closed_over_zero_alone() {
        let exit = contract_file("exit.rs");
        assert!(exit.contains("pub fn is_success(&self) -> bool"));
        assert!(
            exit.contains("matches!(self, Self::Success)"),
            "a known non-zero code must not count as success"
        );
    }

    fn contract_file(name: &str) -> String {
        generate(&contract())
            .into_iter()
            .find(|file| file.path == Path::new(name))
            .unwrap_or_else(|| panic!("{name} is not generated"))
            .contents
    }

    #[test]
    fn type_function_and_argument_struct_names_are_unique() {
        let ir = contract();
        let types: Vec<String> = ir.types.iter().map(|definition| type_name(&definition.name)).collect();
        assert_eq!(
            types.len(),
            types.iter().collect::<BTreeSet<_>>().len(),
            "two types share a Rust name"
        );
        let functions: Vec<String> = ir.commands.iter().map(function_name).collect();
        assert_eq!(
            functions.len(),
            functions.iter().collect::<BTreeSet<_>>().len(),
            "two commands share a function"
        );
        let arguments: Vec<String> = ir.commands.iter().map(args_name).collect();
        assert_eq!(
            arguments.len(),
            arguments.iter().collect::<BTreeSet<_>>().len(),
            "two commands share an arguments type"
        );
        for name in types.iter().chain(&arguments) {
            assert!(
                !RESERVED_TYPES.contains(&name.as_str()),
                "{name} shadows a name the generated code uses"
            );
        }
    }

    #[test]
    fn a_command_function_never_takes_the_name_of_a_method_the_client_has() {
        for command in &contract().commands {
            let name = function_name(command);
            assert!(
                !OCX_METHODS.contains(&name.as_str()),
                "`{name}` collides with an `Ocx` method"
            );
        }
    }

    #[test]
    fn identifiers_of_wire_names_are_valid_and_keywords_are_raw_or_suffixed() {
        assert_eq!(ident("type"), "r#type");
        assert_eq!(ident("self"), "self_");
        assert_eq!(ident("2fa"), "_2fa");
        assert_eq!(ident("some-key.name"), "some_key_name");
        assert_eq!(ident("plain"), "plain");
    }

    #[test]
    fn a_field_that_closes_a_cycle_is_boxed_and_one_that_does_not_is_not() {
        let ir = empty_ir(vec![
            definition(
                "Node",
                Shape::Struct(vec![
                    field("child", TypeRef::Named("Node".to_owned())),
                    field("label", TypeRef::String),
                ]),
            ),
            definition(
                "Leaf",
                Shape::Struct(vec![field("node", TypeRef::Named("Node".to_owned()))]),
            ),
            definition(
                "List",
                Shape::Struct(vec![field(
                    "items",
                    TypeRef::Array(Box::new(TypeRef::Named("List".to_owned()))),
                )]),
            ),
        ]);
        let boxed = boxed_fields(&ir);
        assert!(boxed.contains(&("Node".to_owned(), String::new(), "child".to_owned())));
        assert!(!boxed.contains(&("Leaf".to_owned(), String::new(), "node".to_owned())));
        assert!(
            !boxed.contains(&("List".to_owned(), String::new(), "items".to_owned())),
            "a Vec is already indirect"
        );
        let types = Generator::new(&ir).types();
        assert!(types.contains("pub child: Box<Node>,"));
    }

    #[test]
    fn a_mutual_cycle_through_a_union_boxes_a_field_on_the_way_back() {
        let ir = empty_ir(vec![
            definition(
                "Outer",
                Shape::Union(vec![Variant {
                    tag: "inner".to_owned(),
                    description: String::new(),
                    fields: vec![field("body", TypeRef::Named("Body".to_owned()))],
                }]),
            ),
            definition(
                "Body",
                Shape::Struct(vec![field("outer", TypeRef::Named("Outer".to_owned()))]),
            ),
        ]);
        let boxed = boxed_fields(&ir);
        assert!(!boxed.is_empty(), "a cycle with no indirection cannot be sized");
    }

    #[test]
    fn a_union_variant_with_a_var_shaped_ref_keeps_its_tag() {
        let ir = empty_ir(vec![definition(
            "Entry",
            Shape::Union(vec![
                Variant {
                    tag: "var".to_owned(),
                    description: String::new(),
                    fields: vec![field("key", TypeRef::String)],
                },
                Variant {
                    tag: "path".to_owned(),
                    description: String::new(),
                    fields: Vec::new(),
                },
            ]),
        )]);
        let types = Generator::new(&ir).types();
        assert!(
            types.contains("\"var\" => {"),
            "the `var` arm must be selected by its tag"
        );
        assert!(types.contains("\"path\" => Ok(Self::Path),"));
        assert!(types.contains("Unknown(Value)"));
    }

    #[test]
    fn a_union_decoder_reads_the_tag_first_so_a_bad_payload_is_an_error_not_an_unknown_arm() {
        let types = contract_file("types.rs");
        assert!(types.contains("payload::<Fields, D::Error>("));
        assert!(types.contains("_ => Ok(Self::Unknown(value)),"));
    }

    #[test]
    fn a_struct_without_fields_collects_no_unknowns() {
        let ir = empty_ir(vec![definition("Nothing", Shape::Struct(Vec::new()))]);
        let types = Generator::new(&ir).types();
        assert!(types.contains("fn collect_unknowns(&self, _pointer: &mut String, _out: &mut Vec<String>) {}"));
    }

    #[test]
    fn braces_and_calls_break_where_rustfmt_breaks_them() {
        let short = braced(4, "Self::A", &["a: field_0".to_owned()], " => {");
        assert_eq!(short, "    Self::A { a: field_0 } => {");
        let long = braced(
            4,
            "Self::A",
            &["rule: field_0".to_owned(), "companion: field_1".to_owned()],
            " => {",
        );
        assert_eq!(
            long,
            "    Self::A {\n        rule: field_0,\n        companion: field_1,\n    } => {"
        );
        assert_eq!(call_statement(4, "f", &["a", "b"]), "    f(a, b);\n");
        let wide = "x".repeat(FN_PARAMS_WIDTH);
        assert_eq!(
            call_statement(4, "f", &["a", &wide]),
            format!("    f(\n        a,\n        {wide},\n    );\n")
        );
    }
    /// The string literals of `pub const {name}: &[&str] = &[ ... ];` in `contract.rs`.
    fn contract_list(name: &str) -> Vec<String> {
        let contract = emitted("contract.rs");
        let head = format!("pub const {name}: &[&str] = &[");
        let (_, rest) = contract.split_once(&head).unwrap_or_else(|| panic!("no {name}"));
        let (body, _) = rest.split_once("];").expect("the list ends");
        body.lines()
            .filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\","))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn the_exec_commands_are_passthrough_and_push_is_mutating() {
        let passthrough = contract_list("PASSTHROUGH");
        for command in ["exec", "launcher exec"] {
            assert!(
                passthrough.iter().any(|entry| entry == command),
                "{command}: {passthrough:?}"
            );
        }
        assert!(!passthrough.iter().any(|entry| entry == "package push"));
        let mutating = contract_list("MUTATING");
        assert!(mutating.iter().any(|entry| entry == "package push"), "{mutating:?}");
        assert!(!mutating.iter().any(|entry| entry == "exec"));
    }

    #[test]
    fn every_entry_of_both_lists_is_a_command() {
        let commands: BTreeSet<String> = contract()
            .commands
            .iter()
            .map(|command| command.path.join(" "))
            .collect();
        for list in ["PASSTHROUGH", "MUTATING"] {
            let entries = contract_list(list);
            assert!(!entries.is_empty(), "{list} is empty");
            for entry in entries {
                assert!(commands.contains(&entry), "{list}: `{entry}` is not in COMMANDS");
            }
        }
    }

    /// The list is what the emitted functions do: a command that hands its stdio to a child calls `call_passthrough`.
    #[test]
    fn passthrough_is_the_set_of_commands_that_call_through() {
        let ir = contract();
        let expected: Vec<String> = ir
            .commands
            .iter()
            .filter(|command| is_passthrough(command))
            .map(|command| command.path.join(" "))
            .collect();
        assert_eq!(contract_list("PASSTHROUGH"), expected);
        let commands = emitted("commands.rs");
        for command in &ir.commands {
            let path = command.path.join(" ");
            let calls = commands.contains(&format!("self.call_passthrough({path:?},"));
            assert_eq!(calls, expected.contains(&path), "{path}");
        }
    }
    /// `OCX_AUTH_{REGISTRY}_TOKEN` is `OCX_AUTH_REGISTRY_TOKEN`: the identifier follows the name, braces dropped.
    #[test]
    fn every_public_variable_has_a_typed_name_constant() {
        let env = emitted("env.rs");
        let ir = contract();
        assert!(!ir.env.is_empty());
        let mut identifiers = BTreeSet::new();
        for var in &ir.env {
            let identifier = var.name.replace(['{', '}'], "");
            let kind = if var.name.contains('{') {
                "EnvPattern"
            } else {
                "EnvName"
            };
            let line = format!("pub const {identifier}: {kind} = {kind}::from_static({:?});", var.name);
            assert!(env.contains(&line), "no constant for {}: {line}", var.name);
            assert!(identifiers.insert(identifier), "{} shares its identifier", var.name);
        }
        assert!(env.contains("pub const OCX_OFFLINE: EnvName = EnvName::from_static(\"OCX_OFFLINE\");"));
        assert!(env.contains(
            "pub const OCX_AUTH_REGISTRY_TOKEN: EnvPattern = EnvPattern::from_static(\"OCX_AUTH_{REGISTRY}_TOKEN\");"
        ));
    }

    /// A caller cannot name a variable the contract does not publish: the only constructors are the generated
    /// constants and `EnvPattern::fill`.
    #[test]
    fn a_name_is_built_only_by_the_generated_constants_and_a_pattern() {
        let env = emitted("env.rs");
        assert!(env.contains("pub struct EnvName(Cow<'static, str>);"), "{env}");
        assert!(env.contains("    pub(crate) const fn from_static(name: &'static str) -> Self {"));
        assert!(env.contains("    pub fn fill(&self, segment: &str) -> EnvName {"));
        assert!(!env.contains("pub fn from_static"), "from_static is crate-private");
    }

    #[test]
    fn the_public_manifest_doc_says_a_child_inherits_the_environment() {
        let env = emitted("env.rs");
        assert!(!env.contains("A child never inherits"), "the defect is back");
        assert!(env.contains("A child inherits the caller's own environment, the public variables in\n"));
    }
}
