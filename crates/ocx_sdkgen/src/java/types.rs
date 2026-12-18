// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Emitter of the contract types: one file in `sh.ocx.sdk.types` for each struct, open enum and union. An alias
//! has no file; a use site takes the Java type of its target.
//!
//! Each file is built from the IR alone. The text of a property class (a struct, or one arm of a union) comes from
//! the same functions, so a field costs the same lines wherever it sits.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use super::PACKAGE_ROOT;
use super::names::{self, Names};
use super::text::{javadoc, nullable_type, string_literal, with_header};
use crate::ir::{EnumEntry, Field, Ir, Scalar, Shape, TypeDef, TypeRef, Variant};
use crate::shape;
use crate::shape::GeneratedFile;

/// The widest a signature line gets before its parameters go one to a line.
const WIDTH: usize = 100;

/// How deep a chain of aliases may go before it is taken for a cycle.
const ALIAS_DEPTH: usize = 16;

/// The files this group emits, or the reason the contract cannot be emitted.
pub(super) fn emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String> {
    let emitter = Emitter {
        names: Names::build(ir)?,
        defs: ir.types.iter().map(|def| (def.name.as_str(), def)).collect(),
    };
    let mut files = Vec::with_capacity(ir.types.len());
    for def in &ir.types {
        if matches!(def.shape, Shape::Alias(_)) {
            continue;
        }
        let java = emitter.class_name(&def.name)?;
        let body = match &def.shape {
            Shape::Struct(fields) => emitter.struct_class(def, &java, fields)?,
            Shape::ScalarEnum { base, entries } => emitter.enum_class(def, &java, *base, entries)?,
            Shape::Union(variants) => emitter.union_class(def, &java, variants)?,
            Shape::Alias(_) => continue,
        };
        files.push(GeneratedFile {
            path: PathBuf::from(format!("{PACKAGE_ROOT}/types/{java}.java")),
            contents: with_header(&body),
        });
    }
    Ok(files)
}

struct Emitter<'a> {
    names: Names,
    defs: BTreeMap<&'a str, &'a TypeDef>,
}

/// The simple names a union's arms take inside its file; a type of that name must be written in full.
struct Scope {
    arms: Vec<String>,
}

impl Scope {
    fn none() -> Self {
        Self { arms: Vec::new() }
    }

    fn lang(&self, simple: &str) -> String {
        names::lang_type(simple, &self.arms())
    }

    fn local(&self, simple: &str) -> String {
        names::types_type(simple, &self.arms())
    }

    fn arms(&self) -> Vec<&str> {
        self.arms.iter().map(String::as_str).collect()
    }

    /// `@Override`, written in full when an arm is named `Override`.
    fn override_(&self) -> String {
        format!("@{}", self.lang("Override"))
    }
}

/// One property of a struct or of a union arm, rendered for its class.
struct Prop {
    wire: String,
    field: String,
    getter: String,
    /// The type of the getter, `@Nullable` already in place.
    java: String,
    decode: String,
    optional: bool,
    walks: bool,
    doc: String,
}

/// A reference from an open enum entry to an entry of another open enum.
struct Link {
    field: &'static str,
    getter: &'static str,
    target: &'static str,
    doc: &'static str,
}

const CATEGORY_LINK: Link = Link {
    field: "category",
    getter: "getCategory",
    target: "ErrorCategory",
    doc: "The category of failure the code stands for, or `null` when the SDK does not know one.",
};

const EXIT_CODE_LINK: Link = Link {
    field: "exitCode",
    getter: "getExitCode",
    target: "ExitCode",
    doc: "The exit code a failure with this detail ships under, or `null` when the SDK does not know one.",
};

impl Emitter<'_> {
    fn class_name(&self, name: &str) -> Result<String, String> {
        self.names
            .type_of(name)
            .map(str::to_owned)
            .ok_or_else(|| format!("the contract has no type `{name}`"))
    }

    fn def(&self, name: &str) -> Result<&TypeDef, String> {
        self.defs
            .get(name)
            .copied()
            .ok_or_else(|| format!("the contract refers to the type `{name}`, which it does not define"))
    }

    /// The Java type of `ty`, boxed, written for a file whose arms are `scope`.
    fn java_type(&self, ty: &TypeRef, scope: &Scope, depth: usize) -> Result<String, String> {
        Ok(match ty {
            TypeRef::Named(name) => match &self.def(name)?.shape {
                Shape::Alias(target) => self.java_type(target, scope, self.deeper(name, depth)?)?,
                _ => scope.local(&self.class_name(name)?),
            },
            TypeRef::String => scope.lang("String"),
            TypeRef::Integer => scope.lang("Long"),
            TypeRef::Number => "java.math.BigDecimal".to_owned(),
            TypeRef::Boolean => scope.lang("Boolean"),
            TypeRef::Array(item) => format!("java.util.List<{}>", self.java_type(item, scope, depth)?),
            TypeRef::Map(item) => format!(
                "java.util.Map<{}, {}>",
                scope.lang("String"),
                self.java_type(item, scope, depth)?
            ),
            TypeRef::Opaque => "sh.ocx.sdk.json.JsonValue".to_owned(),
        })
    }

    /// The expression that decodes a `JsonValue` into `ty`: one recursive function, so a nested container is the
    /// container of its element's decoder.
    fn decoder(&self, ty: &TypeRef, scope: &Scope, depth: usize) -> Result<String, String> {
        let wire = scope.local("Wire");
        Ok(match ty {
            TypeRef::Named(name) => match &self.def(name)?.shape {
                Shape::Alias(target) => self.decoder(target, scope, self.deeper(name, depth)?)?,
                _ => format!("{}::fromJson", scope.local(&self.class_name(name)?)),
            },
            TypeRef::String => format!("{wire}::string"),
            TypeRef::Integer => format!("{wire}::integer"),
            TypeRef::Number => format!("{wire}::decimal"),
            TypeRef::Boolean => format!("{wire}::bool"),
            TypeRef::Opaque => format!("{wire}::opaque"),
            TypeRef::Array(item) => format!("{wire}.list({})", self.decoder(item, scope, depth)?),
            TypeRef::Map(item) => format!("{wire}.map({})", self.decoder(item, scope, depth)?),
        })
    }

    fn deeper(&self, alias: &str, depth: usize) -> Result<usize, String> {
        if depth >= ALIAS_DEPTH {
            return Err(format!(
                "the alias `{alias}` is part of a chain of aliases that never ends"
            ));
        }
        Ok(depth + 1)
    }

    /// The first alias `ty` goes through, so its getter can name it.
    fn alias_of(&self, ty: &TypeRef) -> Option<String> {
        match ty {
            TypeRef::Named(name) => {
                matches!(self.defs.get(name.as_str())?.shape, Shape::Alias(_)).then(|| name.clone())
            }
            TypeRef::Array(item) | TypeRef::Map(item) => self.alias_of(item),
            _ => None,
        }
    }

    /// Whether a value of `ty` can hold an enum or union that the SDK met unknown.
    fn holds_unknown(&self, ty: &TypeRef, seen: &mut BTreeSet<String>) -> bool {
        match ty {
            TypeRef::Named(name) => {
                if !seen.insert(name.clone()) {
                    return false;
                }
                match self.defs.get(name.as_str()).map(|def| &def.shape) {
                    Some(Shape::ScalarEnum { .. } | Shape::Union(_)) => true,
                    Some(Shape::Struct(fields)) => fields.iter().any(|field| self.holds_unknown(&field.ty, seen)),
                    Some(Shape::Alias(target)) => self.holds_unknown(target, seen),
                    None => false,
                }
            }
            TypeRef::Array(item) | TypeRef::Map(item) => self.holds_unknown(item, seen),
            _ => false,
        }
    }

    fn props(&self, fields: &[Field], scope: &Scope) -> Result<Vec<Prop>, String> {
        fields
            .iter()
            .map(|field| {
                let mut doc = paragraph(&field.description);
                if doc.is_empty() {
                    doc = format!("The `{}` property.", field.name);
                }
                if let Some(alias) = self.alias_of(&field.ty) {
                    if !doc.ends_with(['.', '!', '?']) {
                        doc.push('.');
                    }
                    let _ = write!(doc, " A `{alias}`.");
                }
                let java = self.java_type(&field.ty, scope, 0)?;
                Ok(Prop {
                    wire: field.name.clone(),
                    field: names::field(&field.name),
                    getter: names::getter(&field.name),
                    java: nullable_type(&java, !field.required),
                    decode: self.decoder(&field.ty, scope, 0)?,
                    optional: !field.required,
                    walks: self.holds_unknown(&field.ty, &mut BTreeSet::new()),
                    doc,
                })
            })
            .collect()
    }

    fn struct_class(&self, def: &TypeDef, java: &str, fields: &[Field]) -> Result<String, String> {
        let scope = Scope::none();
        let props = self.props(fields, &scope)?;
        let mut out = prelude(def);
        out.push_str("@Generated\n");
        let _ = writeln!(out, "public final class {java} extends Model {{");
        property_state(&mut out, "    ", java, &props);
        out.push('\n');
        out.push_str(&javadoc(
            "    ",
            "Decodes the value; `JsonException` names the first property that does not fit.",
        ));
        let _ = writeln!(
            out,
            "    public static {java} fromJson(sh.ocx.sdk.json.JsonValue json) {{\n        sh.ocx.sdk.json.JsonObject o = Wire.object(json);"
        );
        out.push_str(&construction("        ", java, &props, "Wire"));
        out.push_str("    }\n");
        property_codec(&mut out, "    ", &props, &scope, None);
        equality(&mut out, "    ", java, &scope);
        out.push_str("}\n");
        Ok(out)
    }

    fn union_class(&self, def: &TypeDef, java: &str, variants: &[Variant]) -> Result<String, String> {
        let arms: Vec<String> = variants
            .iter()
            .map(|variant| names::arm_name(java, &variant.tag))
            .collect();
        let scope = Scope { arms };
        let (wire, model, unknowns) = (scope.local("Wire"), scope.local("Model"), scope.local("Unknowns"));
        let generated = format!("@{}", scope.local("Generated"));
        let object = "sh.ocx.sdk.json.JsonObject";
        let over = scope.override_();
        let string = scope.lang("String");
        let mut out = prelude(def);
        let _ = writeln!(out, "{generated}\npublic abstract class {java} extends {model} {{");
        let _ = writeln!(out, "    {java}() {{\n    }}\n");
        out.push_str(&javadoc("    ", "The `type` tag as sent."));
        let _ = writeln!(out, "    public abstract {string} getType();\n");
        let _ = writeln!(out, "    {over}\n    public abstract {object} toJson();\n");
        out.push_str(&javadoc(
            "    ",
            "Decodes the value, a known arm or `Unknown` holding the whole object; `JsonException` names the first property that does not fit.",
        ));
        let _ = writeln!(
            out,
            "    public static {java} fromJson(sh.ocx.sdk.json.JsonValue json) {{\n        {object} o = {wire}.object(json);\n        {string} type = {wire}.required(o, \"type\", {wire}::string);"
        );
        if variants.is_empty() {
            out.push_str("        return new Unknown(o, type);\n    }\n");
        } else {
            out.push_str("        try {\n            return switch (type) {\n");
            for variant in variants {
                let arm = names::arm_name(java, &variant.tag);
                let props = self.props(&variant.fields, &scope)?;
                let expr = construction_expr("                ", &arm, &props, &wire);
                let _ = writeln!(out, "                case {} -> {expr};", string_literal(&variant.tag));
            }
            out.push_str(
                "                default -> new Unknown(o, type);\n            };\n        } catch (sh.ocx.sdk.json.JsonException e) {\n            throw new sh.ocx.sdk.json.JsonException(\"the \" + type + \" arm: \" + e.getMessage(), e);\n        }\n    }\n",
            );
        }
        for variant in variants {
            let arm = names::arm_name(java, &variant.tag);
            let props = self.props(&variant.fields, &scope)?;
            let mut doc = paragraph(&variant.description);
            if doc.is_empty() {
                doc = format!("The `{}` arm.", variant.tag);
            }
            out.push('\n');
            out.push_str(&javadoc("    ", &doc));
            let _ = writeln!(
                out,
                "    {generated}\n    public static final class {arm} extends {java} {{"
            );
            property_state(&mut out, "        ", &arm, &props);
            property_codec(&mut out, "        ", &props, &scope, Some(&variant.tag));
            out.push_str("    }\n");
        }
        out.push('\n');
        out.push_str(&javadoc(
            "    ",
            "A variant this SDK was not generated for: the whole object, as sent.",
        ));
        let _ = writeln!(
            out,
            "    {generated}\n    public static final class Unknown extends {java} {{"
        );
        let _ = writeln!(
            out,
            "        private final {object} json;\n        private final {string} type;\n\n        private Unknown({object} json, {string} type) {{\n            this.json = json;\n            this.type = type;\n        }}\n"
        );
        out.push_str(&javadoc("        ", "The whole object, as sent."));
        let _ = writeln!(
            out,
            "        public {object} getJson() {{\n            return json;\n        }}\n\n        @{ov}\n        public {string} getType() {{\n            return type;\n        }}\n\n        @{ov}\n        public {object} toJson() {{\n            return json;\n        }}\n\n        @{ov}\n        void walk({unknowns} u) {{\n            u.here();\n        }}\n    }}",
            ov = scope.lang("Override"),
        );
        equality(&mut out, "    ", java, &scope);
        out.push_str("}\n");
        Ok(out)
    }

    fn enum_class(&self, def: &TypeDef, java: &str, base: Scalar, entries: &[EnumEntry]) -> Result<String, String> {
        let kind = EnumKind::of(base);
        let mut links = Vec::new();
        if entries.iter().any(|entry| entry.category.is_some()) {
            links.push(CATEGORY_LINK);
        }
        if entries.iter().any(|entry| entry.exit_code.is_some()) {
            links.push(EXIT_CODE_LINK);
        }
        let mut seen = BTreeSet::new();
        let mut constants = Vec::new();
        for entry in entries {
            if !seen.insert(entry.value.to_string()) {
                return Err(format!("the enum {java} lists the value {} twice", entry.value));
            }
            constants.push(names::constant(&entry.name));
        }
        let mut out = prelude(def);
        out.push_str("@Generated\n");
        let _ = writeln!(out, "public final class {java} extends Model {{");
        for (entry, constant) in entries.iter().zip(&constants) {
            let mut doc = paragraph(&entry.description);
            if doc.is_empty() {
                doc = format!("The `{}` value.", entry.name);
            }
            out.push_str(&javadoc("    ", &doc));
            let mut args = vec![kind.literal(&entry.value, java)?];
            for link in &links {
                args.push(self.link_expression(link, entry)?);
            }
            args.push("true".to_owned());
            let _ = writeln!(
                out,
                "    public static final {java} {constant} = new {java}({});",
                args.join(", ")
            );
        }
        let _ = write!(
            out,
            "\n    private static final java.util.Map<{}, {java}> byValue =\n",
            kind.boxed
        );
        let _ = write!(out, "            Wire.{}(", kind.index);
        let mut line_len = "            Wire.indexByNumber(".len();
        for (index, constant) in constants.iter().enumerate() {
            let last = index + 1 == constants.len();
            let piece = if last { constant.clone() } else { format!("{constant},") };
            if line_len + piece.len() + 1 > WIDTH && index > 0 {
                out.push_str("\n                    ");
                line_len = 20;
            } else if index > 0 {
                out.push(' ');
                line_len += 1;
            }
            out.push_str(&piece);
            line_len += piece.len();
        }
        out.push_str(");\n\n");
        let _ = writeln!(out, "    private final {} value;", kind.primitive);
        for link in &links {
            let _ = writeln!(
                out,
                "    private final @Nullable {} {};",
                self.class_name(link.target)?,
                link.field
            );
        }
        out.push_str("    private final boolean known;\n\n");
        let mut params = vec![format!("{} value", kind.primitive)];
        for link in &links {
            params.push(format!("@Nullable {} {}", self.class_name(link.target)?, link.field));
        }
        params.push("boolean known".to_owned());
        out.push_str(&declaration("    ", &format!("private {java}"), &params, " {"));
        out.push_str("        this.value = value;\n");
        for link in &links {
            let _ = writeln!(out, "        this.{0} = {0};", link.field);
        }
        out.push_str("        this.known = known;\n    }\n\n");
        out.push_str(&javadoc(
            "    ",
            "The constant for a known value, otherwise an instance that keeps the value as sent.",
        ));
        let nulls = vec!["null"; links.len()].join(", ");
        let unknown_args = if nulls.is_empty() {
            "value, false".to_owned()
        } else {
            format!("value, {nulls}, false")
        };
        let _ = writeln!(
            out,
            "    public static {java} of({} value) {{\n        @Nullable {java} found = byValue.get(value);\n        return found != null ? found : new {java}({unknown_args});\n    }}\n",
            kind.primitive
        );
        out.push_str(&javadoc(
            "    ",
            "Decodes the value, a known constant or an instance that keeps the value as sent.",
        ));
        let _ = writeln!(
            out,
            "    public static {java} fromJson(sh.ocx.sdk.json.JsonValue json) {{\n        return of(Wire.{}(json));\n    }}\n",
            kind.decode
        );
        out.push_str(&javadoc("    ", "The wire value, verbatim."));
        let _ = writeln!(
            out,
            "    public {} getValue() {{\n        return value;\n    }}\n",
            kind.primitive
        );
        out.push_str(&javadoc("    ", "Whether this SDK was generated knowing the value."));
        out.push_str("    public boolean isKnown() {\n        return known;\n    }\n");
        for link in &links {
            out.push('\n');
            out.push_str(&javadoc("    ", link.doc));
            let _ = writeln!(
                out,
                "    public @Nullable {} {}() {{\n        return {};\n    }}",
                self.class_name(link.target)?,
                link.getter,
                link.field
            );
        }
        if let Some(success) = self.success_check(def, entries, &constants) {
            out.push('\n');
            out.push_str(&success);
        }
        let _ = writeln!(
            out,
            "\n    @Override\n    public sh.ocx.sdk.json.{} toJson() {{\n        return {};\n    }}\n\n    @Override\n    void walk(Unknowns u) {{\n        if (!known) {{\n            u.here();\n        }}\n    }}\n\n    @Override\n    public boolean equals(@Nullable Object other) {{\n        return other instanceof {java} that && {};\n    }}\n\n    @Override\n    public int hashCode() {{\n        return {};\n    }}\n}}",
            kind.json_type, kind.json_value, kind.equal, kind.hash
        );
        Ok(out)
    }

    /// `isSuccess` for the exit code and the status enums the generator vouches for.
    fn success_check(&self, def: &TypeDef, entries: &[EnumEntry], constants: &[String]) -> Option<String> {
        let (doc, wanted): (&str, Vec<String>) = if def.name == "ExitCode" {
            (
                "Whether the process succeeded. Any other code, one the SDK does not know included, is a failure.",
                vec!["0".to_owned()],
            )
        } else {
            let (_, values) = shape::SUCCESS_STATUSES.iter().find(|(name, _)| *name == def.name)?;
            (
                "Whether the status is one the SDK vouches for as success. Any other, one it does not know included, is not.",
                values.iter().map(|value| (*value).to_owned()).collect(),
            )
        };
        let known: Vec<String> = entries
            .iter()
            .zip(constants)
            .filter(|(entry, _)| {
                let value = entry
                    .value
                    .as_str()
                    .map_or_else(|| entry.value.to_string(), str::to_owned);
                wanted.contains(&value)
            })
            .map(|(_, constant)| format!("{constant}.equals(this)"))
            .collect();
        let expression = if known.is_empty() {
            "false".to_owned()
        } else {
            known.join(" || ")
        };
        let mut out = javadoc("    ", doc);
        let _ = writeln!(
            out,
            "    public boolean isSuccess() {{\n        return {expression};\n    }}"
        );
        Some(out)
    }

    /// The constructor argument that points an entry at its category or exit code.
    fn link_expression(&self, link: &Link, entry: &EnumEntry) -> Result<String, String> {
        let target = self.def(link.target)?;
        let class = self.class_name(link.target)?;
        let Shape::ScalarEnum { base, entries } = &target.shape else {
            return Err(format!(
                "`{}` is not an open enum, so an entry cannot point at it",
                link.target
            ));
        };
        if link.field == "category" {
            let Some(category) = &entry.category else {
                return Ok("null".to_owned());
            };
            if *base != Scalar::String {
                return Err(format!(
                    "`{}` does not hold string values, so a category cannot point at it",
                    link.target
                ));
            }
            Ok(
                match entries
                    .iter()
                    .find(|candidate| candidate.value.as_str() == Some(category))
                {
                    Some(found) => format!("{class}.{}", names::constant(&found.name)),
                    None => format!("{class}.of({})", string_literal(category)),
                },
            )
        } else {
            let Some(code) = entry.exit_code else {
                return Ok("null".to_owned());
            };
            if *base != Scalar::Integer {
                return Err(format!(
                    "`{}` does not hold integer values, so an exit code cannot point at it",
                    link.target
                ));
            }
            Ok(
                match entries.iter().find(|candidate| candidate.value.as_i64() == Some(code)) {
                    Some(found) => format!("{class}.{}", names::constant(&found.name)),
                    None => format!("{class}.of({code}L)"),
                },
            )
        }
    }
}

/// What differs between the string and the integer open enum.
struct EnumKind {
    primitive: &'static str,
    boxed: &'static str,
    index: &'static str,
    decode: &'static str,
    json_type: &'static str,
    json_value: &'static str,
    equal: &'static str,
    hash: &'static str,
    integer: bool,
}

impl EnumKind {
    fn of(base: Scalar) -> Self {
        match base {
            Scalar::String => Self {
                primitive: "String",
                boxed: "String",
                index: "index",
                decode: "string",
                json_type: "JsonString",
                json_value: "new sh.ocx.sdk.json.JsonString(value)",
                equal: "value.equals(that.value)",
                hash: "value.hashCode()",
                integer: false,
            },
            Scalar::Integer => Self {
                primitive: "long",
                boxed: "Long",
                index: "indexByNumber",
                decode: "integer",
                json_type: "JsonNumber",
                json_value: "sh.ocx.sdk.json.JsonNumber.of(value)",
                equal: "value == that.value",
                hash: "Long.hashCode(value)",
                integer: true,
            },
        }
    }

    /// The Java literal of one entry's wire value.
    fn literal(&self, value: &serde_json::Value, java: &str) -> Result<String, String> {
        if self.integer {
            value.as_i64().map(|number| format!("{number}L")).ok_or_else(|| {
                format!("the integer enum {java} holds the value {value}, which is not a 64-bit integer")
            })
        } else {
            value
                .as_str()
                .map(string_literal)
                .ok_or_else(|| format!("the string enum {java} holds the value {value}, which is not a string"))
        }
    }
}

/// The package line, the one import and the type's Javadoc; the class declaration follows.
fn prelude(def: &TypeDef) -> String {
    let mut doc = paragraph(&def.description);
    if doc.is_empty() {
        doc = format!("The `{}` type.", def.name);
    }
    format!(
        "\npackage sh.ocx.sdk.types;\n\nimport org.jspecify.annotations.Nullable;\n\n{}",
        javadoc("", &doc)
    )
}

/// The lines of `text` up to the first blank one, joined by a space; empty when there is none.
fn paragraph(text: &str) -> String {
    text.lines()
        .skip_while(|line| line.trim().is_empty())
        .take_while(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned()
}

/// `head(params)tail` on one line when it fits, otherwise one parameter to a line, indented eight more.
fn declaration(indent: &str, head: &str, params: &[String], tail: &str) -> String {
    let single = format!("{indent}{head}({}){tail}\n", params.join(", "));
    if single.trim_end().len() <= WIDTH {
        return single;
    }
    let mut out = format!("{indent}{head}(\n");
    for (index, param) in params.iter().enumerate() {
        let end = if index + 1 == params.len() {
            format!("){tail}")
        } else {
            ",".to_owned()
        };
        let _ = writeln!(out, "{indent}        {param}{end}");
    }
    out
}

/// `return new <class>(<decoded properties>);`, one decode to a line.
fn construction(indent: &str, class: &str, props: &[Prop], wire: &str) -> String {
    format!("{indent}return {};\n", construction_expr(indent, class, props, wire))
}

/// The `new Class(...)` expression of a decoded object, without `return` or a final `;`.
fn construction_expr(indent: &str, class: &str, props: &[Prop], wire: &str) -> String {
    if props.is_empty() {
        return format!("new {class}()");
    }
    let mut out = format!("new {class}(\n");
    for (index, prop) in props.iter().enumerate() {
        let name = string_literal(&prop.wire);
        let end = if index + 1 == props.len() { ")" } else { "," };
        if !prop.optional && prop.decode.ends_with("::opaque") {
            // The Rust SDK's required `Value` accepts null, so the key is required but its value is not checked.
            let _ = write!(out, "{indent}        {wire}.requiredOpaque(o, {name}){end}");
            out.push_str(if end == "," { "\n" } else { "" });
            continue;
        }
        let call = if prop.optional { "optional" } else { "required" };
        let _ = write!(out, "{indent}        {wire}.{call}(o, {name}, {}){end}", prop.decode);
        out.push_str(if end == "," { "\n" } else { "" });
    }
    out
}

/// The private fields, the constructor and the getters of one property class.
fn property_state(out: &mut String, indent: &str, class: &str, props: &[Prop]) {
    for prop in props {
        let _ = writeln!(out, "{indent}private final {} {};", prop.java, prop.field);
    }
    if !props.is_empty() {
        out.push('\n');
    }
    let params: Vec<String> = props
        .iter()
        .map(|prop| format!("{} {}", prop.java, prop.field))
        .collect();
    out.push_str(&declaration(indent, &format!("private {class}"), &params, " {"));
    for prop in props {
        let _ = writeln!(out, "{indent}    this.{0} = {0};", prop.field);
    }
    let _ = writeln!(out, "{indent}}}");
    for prop in props {
        out.push('\n');
        out.push_str(&javadoc(indent, &prop.doc));
        let _ = writeln!(
            out,
            "{indent}public {} {}() {{\n{indent}    return {};\n{indent}}}",
            prop.java, prop.getter, prop.field
        );
    }
}

/// `toJson` and `walk` of one property class. `arm` is the tag of a union arm, which also gets `getType` and
/// writes its tag first.
fn property_codec(out: &mut String, indent: &str, props: &[Prop], scope: &Scope, arm: Option<&str>) {
    let over = scope.override_();
    let (wire, unknowns) = (scope.local("Wire"), scope.local("Unknowns"));
    let object = "sh.ocx.sdk.json.JsonObject";
    let start = match arm {
        Some(tag) => {
            let string = scope.lang("String");
            let _ = write!(
                out,
                "\n{indent}{over}\n{indent}public {string} getType() {{\n{indent}    return {};\n{indent}}}\n",
                string_literal(tag)
            );
            format!("{wire}.arm({})", string_literal(tag))
        }
        None => format!("{wire}.build()"),
    };
    let _ = write!(
        out,
        "\n{indent}{over}\n{indent}public {object} toJson() {{\n{indent}    return {start}"
    );
    for prop in props {
        let call = if prop.optional { "putOptional" } else { "put" };
        let _ = write!(
            out,
            "\n{indent}            .{call}({}, {})",
            string_literal(&prop.wire),
            prop.field
        );
    }
    let _ = writeln!(out, "\n{indent}            .done();\n{indent}}}");
    let _ = writeln!(out, "\n{indent}{over}\n{indent}void walk({unknowns} u) {{");
    for prop in props.iter().filter(|prop| prop.walks) {
        let _ = writeln!(
            out,
            "{indent}    u.field({}, this.{});",
            string_literal(&prop.wire),
            prop.field
        );
    }
    let _ = writeln!(out, "{indent}}}");
}

/// `equals` and `hashCode` through `toJson()`, side by side.
fn equality(out: &mut String, indent: &str, class: &str, scope: &Scope) {
    let over = scope.override_();
    let object = scope.lang("Object");
    let _ = writeln!(
        out,
        "\n{indent}{over}\n{indent}public boolean equals(@Nullable {object} other) {{\n{indent}    return other instanceof {class} that && toJson().equals(that.toJson());\n{indent}}}\n\n{indent}{over}\n{indent}public int hashCode() {{\n{indent}    return toJson().hashCode();\n{indent}}}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{self, Field, Shape, TypeDef, TypeRef};

    fn real() -> Ir {
        ir::load(&ir::tests::documents()).expect("the IR loads")
    }

    fn emitted(ir: &Ir) -> Vec<GeneratedFile> {
        emit(ir).expect("the contract types emit")
    }

    fn text<'a>(files: &'a [GeneratedFile], class: &str) -> &'a str {
        let path = PathBuf::from(format!("{PACKAGE_ROOT}/types/{class}.java"));
        &files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("no file for {class}"))
            .contents
    }

    fn shape_count(ir: &Ir, keep: impl Fn(&Shape) -> bool) -> usize {
        ir.types.iter().filter(|def| keep(&def.shape)).count()
    }

    #[test]
    fn the_emitter_writes_one_file_per_type_but_the_aliases() {
        let ir = real();
        let files = emitted(&ir);
        assert_eq!(shape_count(&ir, |s| matches!(s, Shape::Struct(_))), 190);
        assert_eq!(
            shape_count(&ir, |s| matches!(
                s,
                Shape::ScalarEnum {
                    base: ir::Scalar::String,
                    ..
                }
            )),
            74
        );
        assert_eq!(
            shape_count(&ir, |s| matches!(
                s,
                Shape::ScalarEnum {
                    base: ir::Scalar::Integer,
                    ..
                }
            )),
            2
        );
        assert_eq!(shape_count(&ir, |s| matches!(s, Shape::Union(_))), 14);
        assert_eq!(files.len(), 280, "285 files of the package minus the 5 templates");
        for def in &ir.types {
            let path = PathBuf::from(format!("{PACKAGE_ROOT}/types/{}.java", names::type_name(&def.name)));
            let present = files.iter().any(|file| file.path == path);
            assert_eq!(present, !matches!(def.shape, Shape::Alias(_)), "{}", def.name);
        }
    }

    #[test]
    fn a_java_union_decoder_reads_the_tag_first() {
        let files = emitted(&real());
        let union = text(&files, "HandoffFailure");
        let tag = union
            .find("Wire.required(o, \"type\"")
            .expect("the decoder reads the tag");
        let first_arm = union.find("new SpawnFailed(").expect("the decoder builds an arm");
        assert!(tag < first_arm, "{union}");
        for arm in ["SpawnFailed", "Exited", "Signalled", "Unknown"] {
            assert!(
                union.contains(&format!("public static final class {arm} extends HandoffFailure")),
                "{arm}"
            );
        }
        assert!(union.contains("public abstract class HandoffFailure extends Model"));
        assert!(
            union.contains("    HandoffFailure() {\n    }"),
            "package-private constructor"
        );
    }

    #[test]
    fn a_java_union_decoder_is_an_arrow_switch_expression() {
        let files = emitted(&real());
        let union = text(&files, "HandoffFailure");
        assert!(union.contains("return switch (type) {"), "{union}");
        assert!(union.contains("default -> new Unknown(o, type);"), "{union}");
        assert!(!union.contains("case \"spawn_failed\":"), "{union}");
    }

    #[test]
    fn a_java_open_enum_emits_of_value_and_known() {
        let files = emitted(&real());
        let status = text(&files, "ConfigUpdateStatus");
        for constant in ["NOT_CONFIGURED", "UNCHANGED", "UPDATED", "WOULD_UPDATE"] {
            assert!(
                status.contains(&format!(
                    "public static final ConfigUpdateStatus {constant} = new ConfigUpdateStatus("
                )),
                "{constant}"
            );
        }
        for member in [
            "public static ConfigUpdateStatus of(String value)",
            "public String getValue()",
            "public boolean isKnown()",
            "public static ConfigUpdateStatus fromJson(sh.ocx.sdk.json.JsonValue json)",
            "Wire.index(",
        ] {
            assert!(status.contains(member), "{member}");
        }
        assert!(!status.contains("Map.of("), "the index keeps a stable order");
        let exit = text(&files, "ExitCode");
        for member in [
            "public static ExitCode of(long value)",
            "public long getValue()",
            "public boolean isSuccess()",
            "public @Nullable ErrorCategory getCategory()",
            "Wire.indexByNumber(",
            "public static final ExitCode TEMP_FAIL = new ExitCode(75L, ErrorCategory.TEMP_FAIL, true);",
        ] {
            assert!(exit.contains(member), "{member}");
        }
        let detail = text(&files, "ErrorDetail");
        assert!(detail.contains("public @Nullable ExitCode getExitCode()"));
        assert!(detail.contains("ExitCode.") && detail.contains(", true);"));
        for status in shape::SUCCESS_STATUSES {
            assert!(
                text(&files, status.0).contains("public boolean isSuccess()"),
                "{}",
                status.0
            );
        }
        assert!(!text(&files, "ConfigUpdateStatus").contains("isSuccess"));
    }

    #[test]
    fn a_java_struct_is_a_final_class_with_no_public_constructor() {
        let ir = real();
        let files = emitted(&ir);
        for def in &ir.types {
            let Shape::Struct(_) = &def.shape else { continue };
            let java = names::type_name(&def.name);
            let class = text(&files, &java);
            assert!(
                class.contains(&format!("public final class {java} extends Model {{")),
                "{java}"
            );
            assert!(class.contains(&format!("    private {java}(")), "{java}");
            assert!(class.contains("@Generated\npublic final class"), "{java}");
        }
        for file in &files {
            let class = &file.contents;
            assert!(
                !class.contains("    public ") || !class.contains(" public Model("),
                "{:?}",
                file.path
            );
            for line in class.lines() {
                let trimmed = line.trim_start();
                let name = file
                    .path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .expect("a file name");
                assert!(
                    !trimmed.starts_with(&format!("public {name}("))
                        && !trimmed.starts_with(&format!("protected {name}(")),
                    "{name}: {line}"
                );
            }
        }
    }

    #[test]
    fn a_java_struct_writes_fields_in_contract_order_and_unions_write_type_first() {
        let ir = real();
        let files = emitted(&ir);
        let data = text(&files, "ConfigUpdateData");
        let positions: Vec<usize> = ["status", "digest", "drift", "config_layers"]
            .iter()
            .map(|wire| data.find(&format!("\"{wire}\", ")).expect("the field is written"))
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{positions:?}");
        for def in &ir.types {
            match &def.shape {
                Shape::Struct(fields) => {
                    let class = text(&files, &names::type_name(&def.name));
                    let to_json = &class[class
                        .find("public sh.ocx.sdk.json.JsonObject toJson()")
                        .expect("toJson")..];
                    let mut at = 0;
                    for field in fields {
                        let call = if field.required { ".put(" } else { ".putOptional(" };
                        let needle = format!("{call}{}, ", crate::java::text::string_literal(&field.name));
                        let found = to_json[at..]
                            .find(&needle)
                            .unwrap_or_else(|| panic!("{} writes {}", def.name, field.name));
                        at += found + needle.len();
                    }
                }
                Shape::Union(variants) => {
                    let class = text(&files, &names::type_name(&def.name));
                    for variant in variants {
                        let call = format!("return Wire.arm({})", crate::java::text::string_literal(&variant.tag));
                        assert!(
                            class.contains(&call),
                            "{} writes the tag {} first",
                            def.name,
                            variant.tag
                        );
                    }
                }
                _ => {}
            }
        }
    }

    #[test]
    fn a_java_nullable_type_names_the_simple_type_and_an_alias_stays_visible() {
        let files = emitted(&real());
        let data = text(&files, "ConfigUpdateData");
        assert!(data.contains("java.util.@Nullable List<UpdateLayerOut> getConfigLayers()"));
        assert!(data.contains("public @Nullable String getDigest()"));
        assert!(
            data.contains("A <code>Digest</code>."),
            "the alias name stays in the Javadoc"
        );
        for file in &files {
            assert!(!file.contents.contains("@Nullable java."), "{:?}", file.path);
            assert!(!file.contents.contains("@Nullable sh."), "{:?}", file.path);
        }
    }

    #[test]
    fn a_shadowed_java_type_is_qualified_in_a_union_arm() {
        let mut ir = real();
        let field = |name: &str, ty: TypeRef| Field {
            name: name.to_owned(),
            description: String::new(),
            ty,
            required: true,
        };
        let arm = |tag: &str, ty: TypeRef| ir::Variant {
            tag: tag.to_owned(),
            description: String::new(),
            fields: vec![field("value", ty)],
        };
        ir.types.push(TypeDef {
            name: "Shadow".to_owned(),
            description: String::new(),
            shape: Shape::Union(vec![
                arm("string", TypeRef::String),
                arm("long", TypeRef::Integer),
                arm("boolean", TypeRef::Boolean),
                arm("override", TypeRef::Boolean),
                arm("platform", TypeRef::Named("Platform".to_owned())),
                arm("wire", TypeRef::Boolean),
            ]),
        });
        let files = emitted(&ir);
        let source = text(&files, "Shadow");
        for expected in [
            "private final java.lang.String value;",
            "private final java.lang.Long value;",
            "private final java.lang.Boolean value;",
            "private final sh.ocx.sdk.types.Platform value;",
            "@java.lang.Override",
            "sh.ocx.sdk.types.Wire.required(o, \"value\", sh.ocx.sdk.types.Wire::string)",
        ] {
            assert!(source.contains(expected), "{expected}\n{source}");
        }
        assert!(!source.contains("    @Override"), "{source}");
        assert!(!source.contains("(Wire."), "{source}");
    }

    #[test]
    fn a_required_opaque_field_accepts_null_and_an_optional_one_is_unchanged() {
        let mut ir = real();
        let field = |name: &str, required: bool| Field {
            name: name.to_owned(),
            description: String::new(),
            ty: TypeRef::Opaque,
            required,
        };
        ir.types.push(TypeDef {
            name: "Holder".to_owned(),
            description: String::new(),
            shape: Shape::Struct(vec![field("must", true), field("may", false)]),
        });
        let files = emitted(&ir);
        let source = text(&files, "Holder");
        assert!(source.contains("Wire.requiredOpaque(o, \"must\"),"), "{source}");
        assert!(source.contains("Wire.optional(o, \"may\", Wire::opaque)"), "{source}");
        assert!(!source.contains("Wire.required(o, \"must\""), "{source}");
        let attribution = text(&files, "IntegrationAttribution");
        assert!(
            attribution.contains("Wire.requiredOpaque(o, \"payload\")"),
            "{attribution}"
        );
    }

    #[test]
    fn java_javadoc_in_emitted_types_is_inert() {
        let mut ir = real();
        let hazard = "Ends */ early, reads \\u000a, forges @param and <b>tags</b> & caf\u{e9}.";
        for def in &mut ir.types {
            def.description = hazard.to_owned();
            match &mut def.shape {
                Shape::Struct(fields) => fields
                    .iter_mut()
                    .for_each(|field| field.description = hazard.to_owned()),
                Shape::ScalarEnum { entries, .. } => entries
                    .iter_mut()
                    .for_each(|entry| entry.description = hazard.to_owned()),
                Shape::Union(variants) => variants.iter_mut().for_each(|variant| {
                    variant.description = hazard.to_owned();
                    variant
                        .fields
                        .iter_mut()
                        .for_each(|field| field.description = hazard.to_owned());
                }),
                Shape::Alias(_) => {}
            }
        }
        let files = emitted(&ir);
        assert!(!files.is_empty());
        for file in files {
            let path = file.path.display().to_string();
            let source = &file.contents;
            assert!(source.is_ascii(), "{path}");
            assert!(!source.contains("@param") && !source.contains("<b>"), "{path}");
            assert_eq!(source.matches("/**").count(), source.matches(" */").count(), "{path}");
            assert!(!source.contains("*/ early"), "{path}");
            assert!(!source.contains("\\u000a") || source.contains("&#92;u000a"), "{path}");
            for line in source.lines() {
                assert_eq!(line, line.trim_end(), "{path}: {line:?}");
                assert!(!line.contains('\t'), "{path}");
            }
        }
    }

    #[test]
    fn a_java_type_with_no_description_or_a_missing_target_is_handled() {
        let mut ir = real();
        let broken = TypeDef {
            name: "Lonely".to_owned(),
            description: String::new(),
            shape: Shape::Struct(vec![Field {
                name: "other".to_owned(),
                description: String::new(),
                ty: TypeRef::Named("Missing".to_owned()),
                required: true,
            }]),
        };
        ir.types.push(broken);
        let failed = emit(&ir).expect_err("a reference to a type the contract lacks");
        assert!(failed.contains("Missing"), "{failed}");
        ir.types.pop();
        let plain = ir
            .types
            .iter_mut()
            .find(|def| matches!(def.shape, Shape::Struct(_)))
            .expect("a struct");
        plain.description.clear();
        if let Shape::Struct(fields) = &mut plain.shape {
            fields[0].description.clear();
        }
        let files = emitted(&ir);
        assert!(
            files.iter().any(|file| file.contents.contains("The <code>")),
            "a fallback summary exists"
        );
    }

    #[test]
    fn the_emitted_types_are_ascii_lf_and_deterministic() {
        let ir = real();
        let first = emitted(&ir);
        let second = emitted(&ir);
        assert!(!first.is_empty());
        assert_eq!(first, second);
        for file in &first {
            let source = &file.contents;
            assert!(source.starts_with(crate::java::HEADER), "{:?}", file.path);
            assert!(
                source.is_ascii() && !source.contains('\r') && !source.contains('\t'),
                "{:?}",
                file.path
            );
            assert!(source.ends_with("}\n") && !source.ends_with("\n\n"), "{:?}", file.path);
            assert!(!source.contains("@SuppressWarnings"), "{:?}", file.path);
        }
    }
}
