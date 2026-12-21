// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Java names: how a contract name becomes an identifier, and the checks that refuse a contract whose names
//! collide. Every emitter takes its names from here, so a collision is found before any file is written and is
//! never hidden behind a suffix.

use std::collections::{BTreeMap, BTreeSet};

use super::{KEYWORDS, OCX_MEMBERS, PACKAGE_ROOT, RESERVED_TYPES, ocx_template_members};
use crate::ir::{self, Arg, Command, EnumEntry, Field, Ir, Shape, TypeDef};
use crate::shape;

/// Name prefixes of the template types of the client and json packages; a contract type with one gets the `Type`
/// suffix, so a later template class of the same family can never clash with a contract type.
const RESERVED_PREFIXES: [&str; 2] = ["Json", "Ocx"];

/// The first segments of the package names the emitted code writes in expressions.
const PACKAGE_ROOTS: [&str; 4] = ["java", "javax", "org", "sh"];

/// The most entries an open enum class may have: its `byValue` index is built by one call, and a larger class
/// would reach the JVM's limit on one method.
const MAX_ENUM_ENTRIES: usize = 2000;

/// Types the templates name directly; a contract without one cannot be emitted, and `ocx` CI cannot compile Java
/// to find that out.
const TEMPLATE_TYPES: [&str; 7] = [
    "VersionData",
    "ContractVersions",
    "ErrorDocument",
    "ErrorBody",
    "ExitCode",
    "ErrorCategory",
    "ErrorDetail",
];

/// Every top-level type of the client package that is not one `<Words>Args` class, public or not.
const ROOT_NAMES: &[&str] = &[
    "Argv",
    "CancelToken",
    "Capture",
    "ChildEnvironment",
    "Contract",
    "EnvName",
    "EnvPattern",
    "EnvVar",
    "Generated",
    "GlobalOptions",
    "Handshake",
    "Launcher",
    "Limits",
    "Ocx",
    "OcxBinaryNotFoundException",
    "OcxCancelledException",
    "OcxContractMismatchException",
    "OcxDecodeException",
    "OcxException",
    "OcxExitedException",
    "OcxFailedException",
    "OcxInvalidArgumentException",
    "OcxOutputTooLargeException",
    "OcxSpawnException",
    "OcxTimedOutException",
    "OcxUnsupportedException",
    "Outcome",
    "ProcessLauncher",
    "ProcessTree",
    "Pump",
    "PublicEnv",
    "Raw",
    "Root",
    "Roots",
    "Secret",
    "Spawn",
    "StderrHandler",
    "Stdio",
    "Streamed",
];

/// Every top-level type of the json package.
const JSON_NAMES: &[&str] = &[
    "Json",
    "JsonArray",
    "JsonBoolean",
    "JsonException",
    "JsonNull",
    "JsonNumber",
    "JsonObject",
    "JsonReader",
    "JsonString",
    "JsonValue",
    "JsonWriter",
];

/// The support types of the types package, beside the contract types.
const TYPES_NAMES: &[&str] = &["Generated", "Model", "Unknowns", "Wire"];

/// Getters a union class declares itself, so an arm field must not produce one.
const UNION_GETTERS: &[&str] = &["getType"];

/// Every emitted name, computed once and checked: the Java type of each contract type and the method of each
/// command.
#[derive(Debug)]
pub(crate) struct Names {
    types: BTreeMap<String, String>,
    methods: BTreeMap<Vec<String>, String>,
}

impl Names {
    /// The names of the whole contract.
    ///
    /// # Errors
    ///
    /// The reason the contract cannot be emitted: a template type is missing, two files would differ only by case
    /// or be one path, a contract type takes the name of a type in another package, two wire names become one
    /// getter, constant, arm, setter or method, an open enum exceeds its budget, or two enum classes initialise
    /// each other.
    pub(crate) fn build(ir: &Ir) -> Result<Self, String> {
        for name in TEMPLATE_TYPES {
            if !ir.types.iter().any(|def| def.name == name) {
                return Err(format!("the contract has no type `{name}`, which the templates name"));
            }
        }
        let mut claims = Claims::default();
        let mut taken: BTreeSet<String> = BTreeSet::new();
        for (directory, names, public) in [
            (PACKAGE_ROOT.to_owned(), ROOT_NAMES, true),
            (format!("{PACKAGE_ROOT}/json"), JSON_NAMES, true),
            (format!("{PACKAGE_ROOT}/types"), TYPES_NAMES, false),
        ] {
            for name in names {
                claims.claim(format!("{directory}/{name}.java"))?;
                if public {
                    taken.insert((*name).to_owned());
                }
            }
        }

        let mut methods = BTreeMap::new();
        let mut method_owner: BTreeMap<String, String> = BTreeMap::new();
        for command in &ir.commands {
            let args = args_class(command);
            claims.claim(format!("{PACKAGE_ROOT}/{args}.java"))?;
            check_setters(&args, command.args.iter())?;
            taken.insert(args);
            let method = method(&command.path);
            let words = command.path.join(" ");
            if let Some(other) = method_owner.insert(method.clone(), words.clone()) {
                return Err(format!(
                    "the commands `{other}` and `{words}` both become the method {method}"
                ));
            }
            methods.insert(command.path.clone(), method);
        }
        for choice in shape::choice_types(ir) {
            claims.claim(format!("{PACKAGE_ROOT}/{}.java", choice.name))?;
            taken.insert(choice.name);
        }
        check_setters(
            "GlobalOptions",
            ir.globals
                .iter()
                .filter(|arg| !shape::OWNED_GLOBALS.contains(&arg.id.as_str())),
        )?;

        let mut types = BTreeMap::new();
        for def in &ir.types {
            if matches!(def.shape, Shape::Alias(_)) {
                continue;
            }
            let java = type_name(&def.name);
            if taken.contains(&java) {
                return Err(format!(
                    "the type `{}` would be named {java}, which is also a name of the client or json package",
                    def.name
                ));
            }
            claims.claim(format!("{PACKAGE_ROOT}/types/{java}.java"))?;
            check_shape(def, &java)?;
            types.insert(def.name.clone(), java);
        }
        check_enum_cycles(ir)?;
        Ok(Self { types, methods })
    }

    /// The Java simple name of the contract type `name`, `None` for an alias, which has no class of its own, and
    /// for an unknown name.
    pub(crate) fn type_of(&self, name: &str) -> Option<&str> {
        self.types.get(name).map(String::as_str)
    }

    /// The method of the command at `path`.
    pub(crate) fn method_of(&self, path: &[String]) -> Option<&str> {
        self.methods.get(path).map(String::as_str)
    }
}

/// The emitted paths seen so far, keyed by their lowercase form, so a case-insensitive file system or `javac`'s
/// output clash lint never meets two of them.
#[derive(Default)]
struct Claims(BTreeMap<String, String>);

impl Claims {
    fn claim(&mut self, path: String) -> Result<(), String> {
        match self.0.insert(path.to_lowercase(), path.clone()) {
            Some(other) if other == path => Err(format!("{path} is emitted twice")),
            Some(other) => Err(format!("{other} and {path} differ only by case")),
            None => Ok(()),
        }
    }
}

/// The per-type checks that need the type's own members.
fn check_shape(def: &TypeDef, java: &str) -> Result<(), String> {
    match &def.shape {
        Shape::Struct(fields) => check_getters(java, fields, &[]),
        Shape::ScalarEnum { entries, .. } => check_enum(java, entries),
        Shape::Union(variants) => {
            let mut arms = BTreeMap::new();
            for variant in variants {
                let arm = arm_name(java, &variant.tag);
                if let Some(other) = arms.insert(arm.clone(), &variant.tag) {
                    return Err(format!(
                        "the tags `{other}` and `{}` of {java} both become the arm {arm}",
                        variant.tag
                    ));
                }
                check_getters(&format!("{java}.{arm}"), &variant.fields, UNION_GETTERS)?;
            }
            Ok(())
        }
        Shape::Alias(_) => Ok(()),
    }
}

/// Refuses two fields of one class that share a getter, and a getter the class already declares itself.
fn check_getters(owner: &str, fields: &[Field], reserved: &[&str]) -> Result<(), String> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for field in fields {
        let getter = getter(&field.name);
        if reserved.contains(&getter.as_str()) {
            return Err(format!(
                "the property `{}` of {owner} would take the getter {getter}",
                field.name
            ));
        }
        if let Some(other) = seen.insert(getter.clone(), &field.name) {
            return Err(format!(
                "the properties `{other}` and `{}` of {owner} both become the getter {getter}",
                field.name
            ));
        }
    }
    Ok(())
}

/// Refuses two arguments of one class that share a setter, or a field: a bare flag's `<field>Bare` boolean is
/// one. A bare flag's own no-argument overload of its setter is the one overload the class holds.
fn check_setters<'a>(owner: &str, args: impl Iterator<Item = &'a Arg>) -> Result<(), String> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    let mut fields: BTreeMap<String, &str> = BTreeMap::new();
    for arg in args {
        let id = arg.id.as_str();
        let setter = setter(id);
        if let Some(other) = seen.insert(setter.clone(), id) {
            return Err(format!(
                "the arguments `{other}` and `{id}` of {owner} both become the setter {setter}"
            ));
        }
        let mut claimed = vec![field(id)];
        if arg.bare {
            claimed.push(bare_field(id));
        }
        for name in claimed {
            if let Some(other) = fields.insert(name.clone(), id) {
                return Err(format!(
                    "the arguments `{other}` and `{id}` of {owner} both become the field {name}"
                ));
            }
        }
    }
    Ok(())
}

/// Refuses an open enum over the budget and two entries that share a constant.
fn check_enum(java: &str, entries: &[EnumEntry]) -> Result<(), String> {
    if entries.len() > MAX_ENUM_ENTRIES {
        return Err(format!(
            "the enum {java} has {} entries, over the limit of {MAX_ENUM_ENTRIES}",
            entries.len()
        ));
    }
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for entry in entries {
        let constant = constant(&entry.name);
        if let Some(other) = seen.insert(constant.clone(), &entry.name) {
            return Err(format!(
                "the entries `{other}` and `{}` of {java} both become the constant {constant}",
                entry.name
            ));
        }
    }
    Ok(())
}

/// Refuses two enum classes that need each other to finish their static initialisation: an entry with a category
/// refers to `ErrorCategory`, and an entry with an exit code to `ExitCode`.
fn check_enum_cycles(ir: &Ir) -> Result<(), String> {
    let mut edges: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for def in &ir.types {
        let Shape::ScalarEnum { entries, .. } = &def.shape else {
            continue;
        };
        let targets = edges.entry(def.name.as_str()).or_default();
        if entries.iter().any(|entry| entry.category.is_some()) {
            targets.insert("ErrorCategory");
        }
        if entries.iter().any(|entry| entry.exit_code.is_some()) {
            targets.insert("ExitCode");
        }
    }
    for name in edges.keys() {
        if reaches(&edges, name, name, &mut BTreeSet::new()) {
            return Err(format!(
                "the enum {name} is part of a cycle of enums that initialise each other"
            ));
        }
    }
    Ok(())
}

/// Whether `target` can be reached from `from` along one or more edges.
fn reaches<'a>(
    edges: &BTreeMap<&'a str, BTreeSet<&'a str>>,
    from: &str,
    target: &str,
    seen: &mut BTreeSet<&'a str>,
) -> bool {
    edges
        .get(from)
        .into_iter()
        .flatten()
        .any(|next| *next == target || (seen.insert(next) && reaches(edges, next, target, seen)))
}

/// The paths of the commands that have no required argument, which are the ones that get a no-argument form.
/// A switch is never required.
pub(crate) fn no_required_args(ir: &Ir) -> BTreeSet<Vec<String>> {
    ir.commands
        .iter()
        .filter(|command| !command.args.iter().any(shape::is_required))
        .map(|command| command.path.clone())
        .collect()
}

/// The Java class of a contract type: its alphanumerics, with `Type` appended when the result would shadow a
/// `java.lang` or template type.
pub(crate) fn type_name(name: &str) -> String {
    let clean: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    if RESERVED_TYPES.contains(&clean.as_str()) || RESERVED_PREFIXES.iter().any(|prefix| clean.starts_with(prefix)) {
        format!("{clean}Type")
    } else {
        clean
    }
}

/// The getter of a property: `get` and the words of its wire name; `getClass` is final in `Object`, so it
/// becomes `getClassValue`.
pub(crate) fn getter(wire: &str) -> String {
    let name = format!("get{}", ir::pascal(wire));
    if name == "getClass" {
        format!("{name}Value")
    } else {
        name
    }
}

/// The constant of an enum entry: its words in upper snake case. A word ends at a lower-to-upper step, at a letter
/// and digit meeting, and before the last capital of an acronym run.
pub(crate) fn constant(entry: &str) -> String {
    let chars: Vec<char> = entry.chars().collect();
    let mut out = String::new();
    for (index, &current) in chars.iter().enumerate() {
        if !current.is_ascii_alphanumeric() {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
            continue;
        }
        if let Some(previous) = index
            .checked_sub(1)
            .map(|before| chars[before])
            .filter(char::is_ascii_alphanumeric)
        {
            let next_is_lower = chars.get(index + 1).is_some_and(char::is_ascii_lowercase);
            let word_ends = (previous.is_ascii_lowercase() && current.is_ascii_uppercase())
                || (previous.is_ascii_alphabetic() && current.is_ascii_digit())
                || (previous.is_ascii_digit() && current.is_ascii_alphabetic())
                || (previous.is_ascii_uppercase() && current.is_ascii_uppercase() && next_is_lower);
            if word_ends && !out.ends_with('_') {
                out.push('_');
            }
        }
        out.push(current.to_ascii_uppercase());
    }
    let mut out = out.trim_end_matches('_').to_owned();
    if out.starts_with(|first: char| first.is_ascii_digit()) {
        out.insert_str(0, "V_");
    }
    out
}

/// The method of a command: its path words in lower camel case, with `Command` appended when the result is a
/// keyword or a member `Ocx` already has.
pub(crate) fn method(path: &[String]) -> String {
    let name = lower_camel(&path.iter().map(|word| ir::pascal(word)).collect::<String>());
    if KEYWORDS.contains(&name.as_str())
        || OCX_MEMBERS.contains(&name.as_str())
        || ocx_template_members().contains(name.as_str())
    {
        format!("{name}Command")
    } else {
        name
    }
}

/// The setter of an optional argument.
pub(crate) fn setter(id: &str) -> String {
    format!("with{}", ir::pascal(id))
}

/// The private boolean beside the field of a bare flag: true after its no-argument setter.
pub(crate) fn bare_field(id: &str) -> String {
    format!("{}Bare", field(id))
}

/// The private field or parameter of a property or argument: lower camel case of its wire name or id, with `_`
/// appended when the result is a keyword or a package root the emitted code writes in expressions, which a variable
/// of that name would obscure. It is not API, so the suffix is safe.
pub(crate) fn field(wire: &str) -> String {
    let mut name = lower_camel(&ir::pascal(wire));
    if name.is_empty() {
        name.push('_');
    }
    if KEYWORDS.contains(&name.as_str()) || PACKAGE_ROOTS.contains(&name.as_str()) {
        name.push('_');
    }
    name
}

/// The arguments class of a command, the words of its path and `Args`.
pub(crate) fn args_class(command: &Command) -> String {
    format!(
        "{}Args",
        command.path.iter().map(|word| ir::pascal(word)).collect::<String>()
    )
}

/// The nested class of a union tag: its variant name, with `Variant` appended when it equals the union's own
/// class, because a nested class may not share its enclosing class's name.
pub(crate) fn arm_name(union: &str, tag: &str) -> String {
    let arm = ir::variant_name(tag);
    if arm == union { format!("{arm}Variant") } else { arm }
}

/// `simple`, a `java.lang` type, as written in a union file whose arms are `arms`: an arm of that name would shadow
/// it, so it is qualified.
pub(crate) fn lang_type(simple: &str, arms: &[&str]) -> String {
    if arms.contains(&simple) {
        format!("java.lang.{simple}")
    } else {
        simple.to_owned()
    }
}

/// `simple`, a type of the types package, as written in a union file whose arms are `arms`: an arm of that name
/// would shadow it, so it is qualified.
pub(crate) fn types_type(simple: &str, arms: &[&str]) -> String {
    if arms.contains(&simple) {
        format!("sh.ocx.sdk.types.{simple}")
    } else {
        simple.to_owned()
    }
}

/// `text` with its first character in lower case.
fn lower_camel(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_ascii_lowercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ir::{Arg, Scalar, TypeRef, ValueKind};

    fn real() -> Ir {
        ir::load(&ir::tests::documents()).expect("the IR loads")
    }

    fn arg(value: ValueKind, required: bool) -> Arg {
        Arg {
            id: "probe".to_owned(),
            long: Some("probe".to_owned()),
            position: None,
            value,
            required,
            multiple: false,
            after_terminator: false,
            terminated: false,
            allow_hyphen_values: false,
            stdin_secret: false,
            negative: None,
            bare: false,
            help: String::new(),
        }
    }

    fn string_field(name: &str) -> Field {
        Field {
            name: name.to_owned(),
            description: String::new(),
            ty: TypeRef::String,
            required: true,
        }
    }

    fn struct_type(name: &str, fields: Vec<Field>) -> TypeDef {
        TypeDef {
            name: name.to_owned(),
            description: String::new(),
            shape: Shape::Struct(fields),
        }
    }

    fn command(path: &[&str], args: Vec<Arg>) -> Command {
        Command {
            path: path.iter().map(|word| (*word).to_owned()).collect(),
            version: 1,
            summary: String::new(),
            args,
            outputs: vec![ir::Output::Empty],
        }
    }

    /// The mutable entries of the first open string enum that is not one of the registries.
    fn plain_enum(ir: &mut Ir) -> &mut Vec<EnumEntry> {
        ir.types
            .iter_mut()
            .find_map(|def| match &mut def.shape {
                Shape::ScalarEnum {
                    base: Scalar::String,
                    entries,
                } if !["ErrorCategory", "ErrorDetail", "ExitCode"].contains(&def.name.as_str()) => Some(entries),
                _ => None,
            })
            .expect("an open string enum")
    }

    fn entry(index: usize) -> EnumEntry {
        EnumEntry {
            value: json!(format!("e{index}")),
            name: format!("E{index}"),
            description: String::new(),
            category: None,
            exit_code: None,
        }
    }

    #[test]
    fn a_bare_flag_boolean_cannot_take_the_field_of_another_argument() {
        let mut ci = arg(ValueKind::String, false);
        ci.id = "ci".to_owned();
        ci.bare = true;
        let mut clash = arg(ValueKind::String, false);
        clash.id = "ci_bare".to_owned();
        assert!(
            check_setters("X", [&ci, &clash].into_iter())
                .unwrap_err()
                .contains("field ciBare")
        );
        assert!(
            check_setters("X", [&clash, &ci].into_iter())
                .unwrap_err()
                .contains("field ciBare")
        );
        assert!(check_setters("X", [&ci].into_iter()).is_ok());
    }

    #[test]
    fn the_real_contract_has_no_collision() {
        let ir = real();
        let names = Names::build(&ir).expect("the real contract passes");
        let files = ir
            .types
            .iter()
            .filter(|def| !matches!(def.shape, Shape::Alias(_)))
            .count();
        assert_eq!(names.types.len(), files);
        assert_eq!(names.methods.len(), 78);
        assert_eq!(names.type_of("ExitCode"), Some("ExitCode"));
        assert_eq!(names.type_of("Env"), None, "an alias has no class");
    }

    #[test]
    fn the_frozen_lists_are_sorted_and_without_repeats() {
        for (label, list) in [
            ("KEYWORDS", KEYWORDS),
            ("RESERVED_TYPES", RESERVED_TYPES),
            ("OCX_MEMBERS", OCX_MEMBERS),
        ] {
            assert!(list.windows(2).all(|pair| pair[0] < pair[1]), "{label}");
        }
    }

    #[test]
    fn java_names_avoid_keywords_and_reserved_types() {
        assert_eq!(type_name("Object"), "ObjectType");
        assert_eq!(type_name("JsonThing"), "JsonThingType");
        assert_eq!(type_name("Platform"), "Platform");
        assert_eq!(getter("class"), "getClassValue");
        assert_eq!(getter("os.version"), "getOsVersion");
        assert_eq!(getter("package"), "getPackage");
        assert_eq!(getter("interface"), "getInterface");
        assert_eq!(field("package"), "package_");
        for root in ["java", "javax", "org", "sh"] {
            assert_eq!(field(root), format!("{root}_"));
        }
        assert_eq!(field("yield"), "yield_");
        assert_eq!(field("os.version"), "osVersion");
        assert_eq!(setter("self-view"), "withSelfView");
        assert_eq!(constant("Code64"), "CODE_64");
        assert_eq!(constant("HTTPError"), "HTTP_ERROR");
        assert_eq!(constant("UsageError"), "USAGE_ERROR");
        assert_eq!(constant("UnknownValue"), "UNKNOWN_VALUE");
        assert_eq!(arm_name("Var", "var"), "VarVariant");
        assert_eq!(arm_name("Var", "path"), "Path");
        assert_eq!(arm_name("Note", "unknown"), "UnknownValue");
        for member in ["of", "handshake", "toString"] {
            assert_eq!(method(&[member.to_owned()]), format!("{member}Command"));
        }

        let mut ir = real();
        ir.types.push(struct_type("Object", vec![string_field("class")]));
        ir.commands.push(command(&["switch"], Vec::new()));
        let names = Names::build(&ir).expect("the mangled names do not collide");
        assert_eq!(names.type_of("Object"), Some("ObjectType"));
        assert_eq!(names.method_of(&["switch".to_owned()]), Some("switchCommand"));
        assert_eq!(
            names.method_of(&["import".to_owned()]),
            Some("importCommand"),
            "a real command word"
        );

        let ir = real();
        for def in &ir.types {
            assert!(!KEYWORDS.contains(&type_name(&def.name).as_str()), "{}", def.name);
            let fields: Vec<&Field> = match &def.shape {
                Shape::Struct(fields) => fields.iter().collect(),
                Shape::Union(variants) => variants.iter().flat_map(|variant| &variant.fields).collect(),
                _ => Vec::new(),
            };
            for field_def in fields {
                assert!(
                    !KEYWORDS.contains(&field(&field_def.name).as_str()),
                    "{}",
                    field_def.name
                );
            }
        }
        for command in &ir.commands {
            assert!(
                !KEYWORDS.contains(&method(&command.path).as_str()),
                "{:?}",
                command.path
            );
            assert!(
                !OCX_MEMBERS.contains(&method(&command.path).as_str()),
                "{:?}",
                command.path
            );
            for arg in &command.args {
                assert!(!KEYWORDS.contains(&field(&arg.id).as_str()), "{}", arg.id);
            }
        }
    }

    #[test]
    fn a_command_named_like_a_private_member_or_yield_is_renamed() {
        for (word, expected) in [
            ("fetch-handshake", "fetchHandshakeCommand"),
            ("child-environment", "childEnvironmentCommand"),
            ("call-stream", "callStreamCommand"),
            ("yield", "yieldCommand"),
        ] {
            assert_eq!(method(&[word.to_owned()]), expected);
        }
        assert!(ocx_template_members().contains("callRaw"));
        let mut ir = real();
        ir.commands.push(command(&["fetch-handshake"], Vec::new()));
        let names = Names::build(&ir).expect("the renamed method does not collide");
        assert_eq!(
            names.method_of(&["fetch-handshake".to_owned()]),
            Some("fetchHandshakeCommand")
        );
    }

    #[test]
    fn a_type_named_like_a_package_private_template_type_gets_the_suffix() {
        for name in [
            "Argv",
            "Capture",
            "ChildEnvironment",
            "Launcher",
            "ProcessLauncher",
            "ProcessTree",
            "Spawn",
        ] {
            assert_eq!(type_name(name), format!("{name}Type"));
        }
    }

    #[test]
    fn java_generation_refuses_a_case_folded_duplicate() {
        let mut ir = real();
        ir.types.push(struct_type("platform", Vec::new()));
        let failed = super::super::generate(&ir).expect_err("two files differ only by case");
        assert!(failed.contains("differ only by case"), "{failed}");
    }

    #[test]
    fn a_choice_type_name_that_collides_is_refused() {
        let mut ir = real();
        ir.types.push(struct_type("LazyModeChoice", Vec::new()));
        let failed = super::super::generate(&ir).expect_err("a type named like a choice enum");
        assert!(failed.contains("LazyModeChoice"), "{failed}");
    }

    #[test]
    fn java_generation_refuses_a_name_shared_across_packages() {
        let mut ir = real();
        ir.types.push(struct_type("PackageInstallArgs", Vec::new()));
        let failed = super::super::generate(&ir).expect_err("a type named like an Args class");
        assert!(failed.contains("PackageInstallArgs"), "{failed}");
    }

    #[test]
    fn a_missing_template_type_is_refused() {
        let mut ir = real();
        ir.types.retain(|def| def.name != "ExitCode");
        let failed = Names::build(&ir).expect_err("no ExitCode");
        assert!(failed.contains("ExitCode"), "{failed}");
    }

    #[test]
    fn two_wire_names_with_one_getter_are_refused() {
        let mut ir = real();
        ir.types.push(struct_type(
            "Probe",
            vec![string_field("os.version"), string_field("os_version")],
        ));
        let failed = Names::build(&ir).expect_err("one getter twice");
        assert!(failed.contains("getOsVersion"), "{failed}");
    }

    #[test]
    fn java_enum_budget_and_init_order_hold() {
        Names::build(&real()).expect("the real contract passes");

        let mut ir = real();
        *plain_enum(&mut ir) = (0..=MAX_ENUM_ENTRIES).map(entry).collect();
        let failed = Names::build(&ir).expect_err("2,001 entries");
        assert!(failed.contains("2000"), "{failed}");

        let mut ir = real();
        *plain_enum(&mut ir) = (0..MAX_ENUM_ENTRIES).map(entry).collect();
        Names::build(&ir).expect("2,000 entries are inside the budget");

        let mut ir = real();
        let categories = ir
            .types
            .iter_mut()
            .find(|def| def.name == "ErrorCategory")
            .expect("ErrorCategory");
        let Shape::ScalarEnum { entries, .. } = &mut categories.shape else {
            panic!("ErrorCategory is an enum");
        };
        entries[0].exit_code = Some(1);
        let failed = Names::build(&ir).expect_err("ErrorCategory and ExitCode need each other");
        assert!(failed.contains("cycle"), "{failed}");

        let mut ir = real();
        let entries = plain_enum(&mut ir);
        entries.push(EnumEntry {
            name: entries[0].name.clone(),
            ..entry(0)
        });
        let failed = Names::build(&ir).expect_err("one constant twice");
        assert!(failed.contains("constant"), "{failed}");
    }

    #[test]
    fn no_required_args_lists_the_commands_without_a_required_argument() {
        let ir = real();
        let none = no_required_args(&ir);
        assert_eq!(none.len(), 31);

        let path = none
            .iter()
            .next()
            .expect("a command without a required argument")
            .clone();
        let mut required = real();
        required
            .commands
            .iter_mut()
            .find(|command| command.path == path)
            .expect("the command")
            .args
            .push(arg(ValueKind::String, true));
        assert!(!no_required_args(&required).contains(&path));

        let mut switch = real();
        switch
            .commands
            .iter_mut()
            .find(|command| command.path == path)
            .expect("the command")
            .args = vec![arg(ValueKind::Switch, true)];
        assert!(no_required_args(&switch).contains(&path), "a switch is never required");
    }

    #[test]
    fn a_shadowed_type_is_qualified_in_a_union_file() {
        assert_eq!(lang_type("Package", &["Path", "Package"]), "java.lang.Package");
        assert_eq!(lang_type("String", &["Path"]), "String");
        assert_eq!(types_type("List", &["List"]), "sh.ocx.sdk.types.List");
        assert_eq!(types_type("List", &["Path"]), "List");
    }
}
