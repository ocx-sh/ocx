// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Emitter of the contract tables: `Contract`, `Roots` and `PublicEnv`.
//!
//! Every table is a method or an object-typed constant, never a `String` or primitive constant, because `javac`
//! inlines those into the caller's class file and an upgraded SDK would be read stale. The one exception is the
//! package-private `Contract.MINIMUM_OCX`, which no caller outside the package can read.

use std::fmt::Write as _;
use std::path::PathBuf;

use super::names::{self, Names};
use super::text::{javadoc, string_literal, with_header};
use crate::command_traits;
use crate::ir::{EnvVar, Ir, Shape};
use crate::shape::GeneratedFile;
use crate::shape::{self, ERROR_ROOT};

/// The report roots the client template names directly; the contract must publish them.
const CLIENT_ROOTS: [&str; 2] = ["VersionData", ERROR_ROOT];

/// The files this group emits, or the reason the contract cannot be emitted.
///
/// # Errors
///
/// A name collision, a root the client names that the contract does not publish, a root whose payload is not a
/// class that decodes itself, or an environment variable whose name cannot be a Java identifier.
pub(super) fn emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String> {
    let names = Names::build(ir)?;
    for root in CLIENT_ROOTS {
        if !ir.roots.iter().any(|candidate| candidate.name == root) {
            return Err(format!("the contract has no root `{root}`, which the client names"));
        }
    }
    Ok(vec![
        file("Contract", contract(ir)),
        file("Roots", roots(ir, &names)?),
        file("PublicEnv", public_env(ir)?),
    ])
}

fn file(name: &str, body: String) -> GeneratedFile {
    GeneratedFile {
        path: PathBuf::from(format!("{}/{name}.java", super::PACKAGE_ROOT)),
        contents: with_header(&body),
    }
}

/// A Javadoc comment for one member at four spaces of indent.
fn member_doc(text: &str) -> String {
    javadoc("    ", text)
}

/// `java.util.Map.ofEntries(...)` over `(key, value)` rows, one entry on each line.
fn map_of(rows: &[(String, u32)]) -> String {
    if rows.is_empty() {
        return "java.util.Map.ofEntries()".to_owned();
    }
    let entries: Vec<String> = rows
        .iter()
        .map(|(key, value)| format!("            java.util.Map.entry({}, {value})", string_literal(key)))
        .collect();
    format!("java.util.Map.ofEntries(\n{})", entries.join(",\n"))
}

/// `java.util.Set.of(...)` over `words`, one element on each line.
fn set_of(words: &[String]) -> String {
    if words.is_empty() {
        return "java.util.Set.of()".to_owned();
    }
    let elements: Vec<String> = words
        .iter()
        .map(|word| format!("            {}", string_literal(word)))
        .collect();
    format!("java.util.Set.of(\n{})", elements.join(",\n"))
}

fn contract(ir: &Ir) -> String {
    let commands: Vec<(String, u32)> = ir
        .commands
        .iter()
        .map(|command| (command.path.join(" "), command.version))
        .collect();
    let reports: Vec<(String, u32)> = ir
        .roots
        .iter()
        .filter(|root| root.name != ERROR_ROOT)
        .map(|root| (root.name.clone(), root.version))
        .collect();
    let mutating: Vec<String> = commands
        .iter()
        .map(|(words, _)| words.clone())
        .filter(|words| command_traits::is_mutating(words))
        .collect();
    let passthrough: Vec<String> = ir
        .commands
        .iter()
        .filter(|command| shape::is_passthrough(command))
        .map(|command| command.path.join(" "))
        .collect();
    let (commands, reports) = (map_of(&commands), map_of(&reports));
    let (mutating, passthrough) = (set_of(&mutating), set_of(&passthrough));
    let errors = ir.versions.errors;
    let minimum = string_literal(shape::MINIMUM_OCX);
    format!(
        "
package sh.ocx.sdk;

/**
 * The contract versions this SDK was generated for, the command sets and decoding by root name.
 */
@Generated
public final class Contract {{
    static final String MINIMUM_OCX = {minimum};

    private static final java.util.Map<String, Integer> commandVersions = {commands};

    private static final java.util.Map<String, Integer> reportVersions = {reports};

    private static final java.util.Set<String> mutating = {mutating};

    private static final java.util.Set<String> passthrough = {passthrough};

    private static final java.util.SortedSet<String> commandNames =
            java.util.Collections.unmodifiableSortedSet(new java.util.TreeSet<>(commandVersions.keySet()));

    private static final java.util.SortedSet<String> reportNames =
            java.util.Collections.unmodifiableSortedSet(new java.util.TreeSet<>(reportVersions.keySet()));

    private Contract() {{}}

    /**
     * The <code>schema_version</code> of the error document.
     *
     * @return the version
     */
    public static int errorsVersion() {{
        return {errors};
    }}

    /**
     * The contract version of a command, 0 for one this SDK does not know, which no binary reports.
     *
     * @param command the command words, separated by one space
     * @return the version
     */
    public static int commandVersion(String command) {{
        return commandVersions.getOrDefault(command, 0);
    }}

    /**
     * The <code>schema_version</code> of a report root, 0 for one this SDK does not know. The error document is
     * not a report: its version is <code>errorsVersion()</code>.
     *
     * @param root the root name
     * @return the version
     */
    public static int reportVersion(String root) {{
        return reportVersions.getOrDefault(root, 0);
    }}

    /**
     * Every command this SDK has a method for, sorted.
     *
     * @return an unmodifiable set of command words
     */
    public static java.util.SortedSet<String> commands() {{
        return commandNames;
    }}

    /**
     * Every report root a binary publishes a version for, sorted. The error document is not one.
     *
     * @return an unmodifiable set of root names
     */
    public static java.util.SortedSet<String> reports() {{
        return reportNames;
    }}

    /**
     * Whether this SDK has a method for the command.
     *
     * @param command the command words, separated by one space
     * @return true for a known command
     */
    public static boolean isKnownCommand(String command) {{
        return commandVersions.containsKey(command);
    }}

    /**
     * Whether a blind retry of the command is unsafe: a repeat can leave another state or a second external
     * effect.
     *
     * @param command the command words, separated by one space
     * @return true for a mutating command
     */
    public static boolean isMutating(String command) {{
        return mutating.contains(command);
    }}

    /**
     * Whether the command hands stdio to a child program, which then owns stdout and the exit.
     *
     * @param command the command words, separated by one space
     * @return true for a passthrough command
     */
    public static boolean isPassthrough(String command) {{
        return passthrough.contains(command);
    }}

    /** Decodes a document as the report root named <code>root</code>. */
    static sh.ocx.sdk.types.Model decodeRoot(String root, sh.ocx.sdk.json.JsonValue document) {{
        Root<?> handle = Roots.byName(root);
        if (handle == null) {{
            throw new OcxInvalidArgumentException(\"root\", \"the contract publishes no root named `\" + root + \"`\");
        }}
        return handle.decode(document);
    }}
}}
"
    )
}

/// The Java identifier a public variable becomes: its name with the braces of a placeholder dropped.
fn env_identifier(var: &EnvVar) -> Result<String, String> {
    let identifier = var.name.replace(['{', '}'], "");
    let valid = identifier.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !identifier.is_empty()
        && !identifier.starts_with(|c: char| c.is_ascii_digit());
    if valid {
        Ok(identifier)
    } else {
        Err(format!(
            "the environment variable `{}` cannot become a Java constant",
            var.name
        ))
    }
}

fn public_env(ir: &Ir) -> Result<String, String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut constants = String::new();
    let mut entries = Vec::new();
    for var in &ir.env {
        let identifier = env_identifier(var)?;
        if !seen.insert(identifier.clone()) {
            return Err(format!(
                "two public environment variables both become the constant {identifier}"
            ));
        }
        let summary = var.summary.split_whitespace().collect::<Vec<_>>().join(" ");
        let doc = if summary.is_empty() {
            format!("The variable `{}`.", var.name)
        } else {
            summary.clone()
        };
        let kind = if var.name.contains('{') {
            "EnvPattern"
        } else {
            "EnvName"
        };
        let _ = write!(
            constants,
            "{}    public static final {kind} {identifier} = new {kind}({}, {});\n\n",
            member_doc(&doc),
            string_literal(&var.name),
            var.secret
        );
        entries.push(format!(
            "            new EnvVar({}, {}, {}, {})",
            string_literal(&var.name),
            string_literal(&var.value),
            string_literal(&summary),
            var.secret
        ));
    }
    let list = if entries.is_empty() {
        "java.util.List.of()".to_owned()
    } else {
        format!("java.util.List.of(\n{})", entries.join(",\n"))
    };
    Ok(format!(
        "
package sh.ocx.sdk;

/**
 * The public environment manifest and the typed names of its variables. A child inherits the caller's own
 * environment, the public variables in it included; the SDK adds only what the caller sets.
 */
@Generated
public final class PublicEnv {{
{constants}    private static final java.util.List<EnvVar> entries = {list};

    private PublicEnv() {{}}

    /**
     * Every public variable, sorted by name.
     *
     * @return an unmodifiable list
     */
    public static java.util.List<EnvVar> all() {{
        return entries;
    }}

    /**
     * Whether <code>name</code> is a public variable whose value must stay out of logs. A
     * <code>{{...}}</code> in a declared name stands for one or more characters, and names compare ignoring ASCII
     * case, as the environment does on Windows.
     *
     * @param name a variable name
     * @return true for a secret variable
     */
    public static boolean isSecret(String name) {{
        for (EnvVar variable : entries) {{
            if (variable.isSecret() && EnvVar.matches(variable.getName(), name)) {{
                return true;
            }}
        }}
        return false;
    }}
}}
"
    ))
}

fn roots(ir: &Ir, names: &Names) -> Result<String, String> {
    let mut seen = std::collections::BTreeMap::new();
    let mut constants = String::new();
    let mut cases = String::new();
    for root in &ir.roots {
        let constant = names::constant(&root.name);
        if let Some(other) = seen.insert(constant.clone(), root.name.clone()) {
            return Err(format!(
                "the roots `{other}` and `{}` both become the constant {constant}",
                root.name
            ));
        }
        let payload = ir
            .types
            .iter()
            .find(|def| def.name == root.payload)
            .filter(|def| matches!(def.shape, Shape::Struct(_) | Shape::Union(_)))
            .and_then(|def| names.type_of(&def.name))
            .ok_or_else(|| {
                format!(
                    "the payload `{}` of the root `{}` is not a class that decodes itself",
                    root.payload, root.name
                )
            })?;
        let ty = format!("sh.ocx.sdk.types.{payload}");
        let _ = write!(
            constants,
            "{}    public static final Root<{ty}> {constant} =\n            new Root<>({}, {ty}::fromJson);\n\n",
            member_doc(&format!("The report root `{}`.", root.name)),
            string_literal(&root.name)
        );
        let _ = writeln!(cases, "            case {} -> {constant};", string_literal(&root.name));
    }
    Ok(format!(
        "
package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * One handle for every report root of the contract, the error document included. A handle names the root, knows
 * its version and decodes a document into the root's payload type.
 */
@Generated
public final class Roots {{
{constants}    private Roots() {{}}

    /** The handle of the root with this name, or null when the contract publishes none. */
    static @Nullable Root<?> byName(String name) {{
        return switch (name) {{
{cases}            default -> null;
        }};
    }}
}}
"
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn ir() -> Ir {
        crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads")
    }

    fn emitted(ir: &Ir, name: &str) -> String {
        emit(ir)
            .expect("the contract emits")
            .into_iter()
            .find(|file| file.path.ends_with(format!("{name}.java")))
            .unwrap_or_else(|| panic!("no {name}.java"))
            .contents
    }

    /// The text of the member that starts at the line holding `header`, up to the next blank line.
    fn section<'a>(text: &'a str, header: &str) -> &'a str {
        let start = text.find(header).unwrap_or_else(|| panic!("no {header}"));
        let rest = &text[start..];
        &rest[..rest.find("\n\n").unwrap_or(rest.len())]
    }

    fn quoted(section: &str) -> Vec<String> {
        section.split('"').skip(1).step_by(2).map(str::to_owned).collect()
    }

    #[test]
    fn java_contract_tables_equal_the_ir() {
        let ir = ir();
        let contract = emitted(&ir, "Contract");
        let commands: Vec<String> = ir.commands.iter().map(|c| c.path.join(" ")).collect();
        let versions = quoted(section(&contract, "commandVersions = "));
        assert_eq!(versions, commands);
        for command in &ir.commands {
            let entry = format!(
                "java.util.Map.entry(\"{}\", {})",
                command.path.join(" "),
                command.version
            );
            assert!(contract.contains(&entry), "{entry}");
        }
        let mutating: BTreeSet<String> = commands
            .iter()
            .filter(|words| command_traits::is_mutating(words))
            .cloned()
            .collect();
        let passthrough: BTreeSet<String> = ir
            .commands
            .iter()
            .filter(|c| shape::is_passthrough(c))
            .map(|c| c.path.join(" "))
            .collect();
        assert_eq!(
            quoted(section(&contract, "Set<String> mutating = "))
                .into_iter()
                .collect::<BTreeSet<_>>(),
            mutating
        );
        assert_eq!(
            quoted(section(&contract, "Set<String> passthrough = "))
                .into_iter()
                .collect::<BTreeSet<_>>(),
            passthrough
        );
        assert_eq!((mutating.is_empty(), passthrough.len()), (false, 7));
        assert!(contract.contains(&format!(
            "\n    static final String MINIMUM_OCX = \"{}\";\n",
            shape::MINIMUM_OCX
        )));
        assert!(contract.contains(&format!("        return {};\n", ir.versions.errors)));

        let env = emitted(&ir, "PublicEnv");
        assert_eq!(env.matches("            new EnvVar(").count(), ir.env.len());
        let patterns = ir.env.iter().filter(|var| var.name.contains('{')).count();
        assert_eq!(env.matches("public static final EnvPattern ").count(), patterns);
        assert_eq!(
            env.matches("public static final EnvName ").count(),
            ir.env.len() - patterns
        );
        assert_eq!((ir.env.len(), patterns), (57, 3));
        let names: Vec<String> = section(&env, "List<EnvVar> entries = ")
            .split("new EnvVar(\"")
            .skip(1)
            .filter_map(|entry| entry.split('"').next().map(str::to_owned))
            .collect();
        assert_eq!(names.len(), 57);
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted, "all() is sorted by name");
        assert!(env.contains("public static final EnvPattern OCX_AUTH_REGISTRY_TOKEN = new EnvPattern(\"OCX_AUTH_{REGISTRY}_TOKEN\", true);"));
    }

    #[test]
    fn java_contract_reports_excludes_the_error_document() {
        let mut ir = ir();
        let expected = |ir: &Ir| -> Vec<String> {
            ir.roots
                .iter()
                .filter(|root| root.name != ERROR_ROOT)
                .map(|root| root.name.clone())
                .collect()
        };
        let reports = |contract: &str| quoted(section(contract, "reportVersions = "));
        let before = reports(&emitted(&ir, "Contract"));
        assert_eq!(before, expected(&ir));
        assert_eq!(before.len(), 62);
        assert!(!before.iter().any(|name| name == ERROR_ROOT));
        let mut sorted = before.clone();
        sorted.sort();
        assert_eq!(before, sorted, "the roots are written in natural String order");
        assert!(emitted(&ir, "Contract").contains("static java.util.SortedSet<String> reports()"));

        let extra = crate::ir::Root {
            name: "ZzExtraReport".to_owned(),
            payload: ir.roots[0].payload.clone(),
            version: 1,
        };
        ir.roots.push(extra);
        let after = reports(&emitted(&ir, "Contract"));
        assert_eq!(after.len(), 63);
        let gained: Vec<_> = after.iter().filter(|name| !before.contains(name)).collect();
        assert_eq!(gained, ["ZzExtraReport"]);
    }

    #[test]
    fn every_root_has_one_handle_and_the_error_document_is_one() {
        let ir = ir();
        let roots = emitted(&ir, "Roots");
        assert_eq!(roots.matches("    public static final Root<").count(), 63);
        assert!(roots.contains("public static final Root<sh.ocx.sdk.types.ErrorDocument> ERROR_DOCUMENT ="));
        assert!(roots.contains(" SWEEP_REPORT_SIGNATURE_REPORT =") || !ir.roots.iter().any(|r| r.name.contains('<')));
        assert_eq!(roots.matches("            case \"").count(), 63);
        assert!(roots.contains("static @Nullable Root<?> byName(String name)"));
    }

    #[test]
    fn a_contract_without_the_roots_the_client_names_is_refused() {
        for missing in CLIENT_ROOTS {
            let mut ir = ir();
            ir.roots.retain(|root| root.name != missing);
            let failed = emit(&ir).expect_err("a root is missing");
            assert!(failed.contains(missing), "{failed}");
        }
    }

    #[test]
    fn two_roots_with_one_constant_are_refused() {
        let mut ir = ir();
        let mut twin = ir.roots[0].clone();
        twin.name = format!("{}!", twin.name);
        ir.roots.push(twin);
        assert!(emit(&ir).expect_err("one constant twice").contains("both become"));
    }
}
