// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Emits `<Words>Args` for every command and `GlobalOptions`: immutable argument objects whose `push` hands the
//! values to `Argv`, which owns the grammar and every refusal.

use std::path::PathBuf;

use super::names::{self, Names};
use super::text::{javadoc, nullable_type, string_literal, with_header};
use crate::ir::{Arg, Ir, ValueKind};
use crate::shape::GeneratedFile;
use crate::shape::{OWNED_GLOBALS, is_required};

/// The widest a line of emitted Java may be before a call or declaration breaks one part per line.
const WIDTH: usize = 100;

/// The files this group emits, or the reason the contract cannot be emitted.
pub(super) fn emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String> {
    Names::build(ir)?;
    let mut files = Vec::with_capacity(ir.commands.len() + 1);
    let globals: Vec<&Arg> = ir
        .globals
        .iter()
        .filter(|arg| !OWNED_GLOBALS.contains(&arg.id.as_str()))
        .collect();
    files.push(file(
        "GlobalOptions",
        "The options `ocx` takes before its subcommand. The SDK sets `--format` itself and never passes `--quiet`.",
        &globals,
        &[],
    )?);
    for command in &ir.commands {
        let args: Vec<&Arg> = command.args.iter().collect();
        files.push(file(
            &names::args_class(command),
            &format!("The arguments of `ocx {}`.", command.path.join(" ")),
            &args,
            &command.path,
        )?);
    }
    Ok(files)
}

/// One argument as a Java field: its type, the value an unset field holds, and whether a caller supplies it.
struct Slot<'a> {
    arg: &'a Arg,
    field: String,
    /// The field and constructor type, `@Nullable` already placed.
    ty: String,
    /// The type of the setter parameter: the field type without the `@Nullable` an unset value needs.
    param: String,
    unset: &'static str,
    required: bool,
}

impl<'a> Slot<'a> {
    fn new(arg: &'a Arg) -> Self {
        let required = is_required(arg);
        let base = match &arg.value {
            ValueKind::Switch => "boolean",
            ValueKind::Path => "java.nio.file.Path",
            ValueKind::Integer => "long",
            ValueKind::String | ValueKind::Identifier | ValueKind::Platform | ValueKind::Choice(_) => "String",
        };
        let boxed = match base {
            "long" => "Long",
            other => other,
        };
        let (ty, param, unset) = if arg.stdin_secret && arg.value == ValueKind::Switch {
            (nullable_type("Secret", true), "Secret".to_owned(), "null")
        } else if arg.value == ValueKind::Switch {
            (base.to_owned(), base.to_owned(), "false")
        } else if arg.multiple {
            let list = format!("java.util.List<{boxed}>");
            (list.clone(), list, "java.util.List.of()")
        } else if required {
            (base.to_owned(), base.to_owned(), "null")
        } else {
            (nullable_type(boxed, true), base.to_owned(), "null")
        };
        Self {
            arg,
            field: names::field(&arg.id),
            ty,
            param,
            unset,
            required,
        }
    }

    /// The value a caller's `value` becomes in a field: a list is copied so a later change of the caller's list
    /// cannot reach the object.
    fn stored(&self, value: &str) -> String {
        if self.arg.multiple {
            format!("java.util.List.copyOf({value})")
        } else {
            value.to_owned()
        }
    }

    fn uses_nullable(&self) -> bool {
        self.ty.contains("@Nullable")
    }
}

/// The text of one class; `words` are the command words, none for `GlobalOptions`.
fn file(class: &str, summary: &str, args: &[&Arg], words: &[String]) -> Result<GeneratedFile, String> {
    let slots: Vec<Slot> = args.iter().map(|arg| Slot::new(arg)).collect();
    let required: Vec<&Slot> = slots.iter().filter(|slot| slot.required).collect();
    let optional: Vec<&Slot> = slots.iter().filter(|slot| !slot.required).collect();

    let mut out = String::from("\npackage sh.ocx.sdk;\n\n");
    if slots.iter().any(Slot::uses_nullable) {
        out.push_str("import org.jspecify.annotations.Nullable;\n\n");
    }
    out.push_str(&javadoc("", summary));
    out.push_str(&format!("@Generated\npublic final class {class} {{\n"));
    for slot in &slots {
        out.push_str(&format!("    private final {} {};\n", slot.ty, slot.field));
    }
    if !slots.is_empty() {
        out.push('\n');
    }

    // A class with optional arguments builds every copy through one private constructor over all fields.
    let public_doc = if required.is_empty() {
        "Every argument unset."
    } else {
        "The required arguments, every other one unset."
    };
    out.push_str(&javadoc("    ", public_doc));
    let public_params: Vec<String> = required
        .iter()
        .map(|slot| format!("{} {}", slot.ty, slot.field))
        .collect();
    out.push_str(&call(4, &format!("public {class}"), &public_params, " {"));
    if optional.is_empty() {
        for slot in &required {
            out.push_str(&format!(
                "        this.{0} = {1};\n",
                slot.field,
                slot.stored(&slot.field)
            ));
        }
    } else {
        let values: Vec<String> = slots
            .iter()
            .map(|slot| {
                if slot.required {
                    slot.stored(&slot.field)
                } else {
                    slot.unset.to_owned()
                }
            })
            .collect();
        out.push_str(&call(8, "this", &values, ";"));
    }
    out.push_str("    }\n");

    if !optional.is_empty() {
        let params: Vec<String> = slots.iter().map(|slot| format!("{} {}", slot.ty, slot.field)).collect();
        out.push('\n');
        out.push_str(&call(4, &format!("private {class}"), &params, " {"));
        for slot in &slots {
            out.push_str(&format!("        this.{0} = {0};\n", slot.field));
        }
        out.push_str("    }\n");
    }

    for slot in &optional {
        let setter = names::setter(&slot.arg.id);
        let help = if slot.arg.help.trim().is_empty() {
            format!("Sets `{}`.", slot.arg.id)
        } else {
            slot.arg.help.clone()
        };
        out.push('\n');
        out.push_str(&javadoc("    ", &help));
        out.push_str(&format!("    public {class} {setter}({} value) {{\n", slot.param));
        let values: Vec<String> = slots
            .iter()
            .map(|other| {
                if other.arg.id == slot.arg.id {
                    other.stored("value")
                } else {
                    format!("this.{}", other.field)
                }
            })
            .collect();
        out.push_str(&call(8, &format!("return new {class}"), &values, ";"));
        out.push_str("    }\n");
    }

    out.push_str(&push(&slots)?);
    let rendered: Vec<String> = words.iter().map(|word| string_literal(word)).collect();
    let mut render = vec!["this::push".to_owned()];
    render.extend(rendered);
    out.push_str("\n    @Override\n    public String toString() {\n");
    out.push_str(&call(8, "return Argv.render", &render, ";"));
    out.push_str("    }\n}\n");
    Ok(GeneratedFile {
        path: PathBuf::from(format!("{}/{class}.java", super::PACKAGE_ROOT)),
        contents: with_header(&out),
    })
}

/// `push(Argv)`: the `Argv` calls of the Rust `bind`, in contract order.
fn push(slots: &[Slot]) -> Result<String, String> {
    let mut out = String::from("\n    void push(Argv argv) {\n");
    let mut after_terminated = false;
    for slot in slots {
        let arg = slot.arg;
        // Clap reads a `--`-terminated positional up to the `--`; without it the next positional is swallowed too.
        if arg.long.is_none() && !arg.after_terminator {
            if after_terminated {
                out.push_str("        argv.terminator();\n");
            }
            after_terminated = arg.terminated;
        }
        let field = format!("this.{}", slot.field);
        let presence = if arg.required {
            "Argv.Presence.REQUIRED"
        } else {
            "Argv.Presence.OPTIONAL"
        };
        let (method, parts) = match (&arg.value, &arg.long) {
            (ValueKind::Switch, Some(long)) if arg.stdin_secret => ("secret", vec![string_literal(long), field]),
            (ValueKind::Switch, Some(long)) => ("switchFlag", vec![string_literal(long), field]),
            (ValueKind::Switch, None) => {
                return Err(format!("the switch `{}` has no long name", arg.id));
            }
            (kind, Some(long)) => {
                let choices = match kind {
                    ValueKind::Choice(choices) if !choices.is_empty() => format!(
                        "java.util.List.of({})",
                        choices
                            .iter()
                            .map(|choice| string_literal(choice))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    _ => "java.util.List.of()".to_owned(),
                };
                (
                    "flag",
                    vec![string_literal(long), values(slot, &field), presence.to_owned(), choices],
                )
            }
            (_, None) if arg.after_terminator => (
                "operand",
                vec![string_literal(&arg.id), values(slot, &field), presence.to_owned()],
            ),
            (_, None) => {
                let hyphen = if arg.allow_hyphen_values {
                    "Argv.Hyphen.ALLOW"
                } else {
                    "Argv.Hyphen.REFUSE"
                };
                (
                    "positional",
                    vec![
                        string_literal(&arg.id),
                        values(slot, &field),
                        presence.to_owned(),
                        hyphen.to_owned(),
                    ],
                )
            }
        };
        out.push_str(&call(8, &format!("argv.{method}"), &parts, ";"));
    }
    out.push_str("    }\n");
    Ok(out)
}

/// The `java.util.List<String>` of the tokens an argument holds, as an expression over `field`.
fn values(slot: &Slot, field: &str) -> String {
    let arg = slot.arg;
    let integer = arg.value == ValueKind::Integer;
    let path = arg.value == ValueKind::Path;
    if arg.multiple {
        return match (integer, path) {
            (true, _) => format!("{field}.stream().map(String::valueOf).toList()"),
            (_, true) => format!("{field}.stream().map(java.nio.file.Path::toString).toList()"),
            _ => field.to_owned(),
        };
    }
    let one = if path {
        format!("{field}.toString()")
    } else if integer {
        format!("String.valueOf({field})")
    } else {
        field.to_owned()
    };
    if slot.required {
        format!("java.util.List.of({one})")
    } else {
        format!("{field} == null ? java.util.List.of() : java.util.List.of({one})")
    }
}

/// `lead(parts)tail` at `indent` spaces, on one line when it fits and one part per line when it does not.
fn call(indent: usize, lead: &str, parts: &[String], tail: &str) -> String {
    let pad = " ".repeat(indent);
    let one_line = format!("{pad}{lead}({}){tail}", parts.join(", "));
    if one_line.len() <= WIDTH || parts.is_empty() {
        return format!("{one_line}\n");
    }
    let mut out = format!("{pad}{lead}(\n");
    for (index, part) in parts.iter().enumerate() {
        let comma = if index + 1 == parts.len() { "" } else { "," };
        out.push_str(&format!("{pad}        {part}{comma}\n"));
    }
    out.push_str(&format!("{pad}){tail}\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::java::names;

    fn files() -> Vec<GeneratedFile> {
        emit(&crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads")).expect("the contract emits")
    }

    fn text<'a>(files: &'a [GeneratedFile], class: &str) -> &'a str {
        files
            .iter()
            .find(|file| file.path.ends_with(format!("{class}.java")))
            .unwrap_or_else(|| panic!("{class} is not emitted"))
            .contents
            .as_str()
    }

    #[test]
    fn every_command_has_one_args_class() {
        let ir = crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads");
        let files = files();
        assert_eq!(files.len(), 79);
        for command in &ir.commands {
            let class = names::args_class(command);
            assert!(
                text(&files, &class).contains(&format!("public final class {class} {{")),
                "{class}"
            );
        }
        assert_eq!(ir.commands.len(), 78);
        for class in ["AboutArgs", "PatchFreezeArgs", "GlobalOptions"] {
            text(&files, class);
        }
    }

    #[test]
    fn an_args_class_has_a_no_argument_constructor_exactly_when_nothing_is_required() {
        let ir = crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads");
        let files = files();
        let free = names::no_required_args(&ir);
        assert!(!free.is_empty() && free.len() < ir.commands.len());
        for command in &ir.commands {
            let class = names::args_class(command);
            assert_eq!(
                text(&files, &class).contains(&format!("    public {class}() {{")),
                free.contains(&command.path),
                "{class}"
            );
        }
        assert!(text(&files, "GlobalOptions").contains("    public GlobalOptions() {"));
    }

    #[test]
    fn a_java_args_setter_returns_a_copy() {
        let files = files();
        for class in ["LockArgs", "PackageAttestArgs"] {
            let source = text(&files, class);
            let prefix = format!("{class} with");
            let setters: Vec<&str> = source
                .split("    public ")
                .filter(|part| part.starts_with(&prefix))
                .collect();
            assert!(setters.len() > 1, "{class}");
            for setter in setters {
                assert!(setter.contains(&format!("return new {class}(")), "{setter}");
            }
        }
        let attest = text(&files, "PackageAttestArgs");
        assert!(attest.contains("withIdentityTokenStdin(Secret value)"), "{attest}");
        assert!(attest.contains("argv.secret(\"identity-token-stdin\", "), "{attest}");
    }

    #[test]
    fn a_java_args_to_string_renders_through_argv_tokens() {
        let files = files();
        for (class, call) in [
            ("LockArgs", "return Argv.render(this::push, \"lock\");"),
            (
                "PackageAttestArgs",
                "return Argv.render(this::push, \"package\", \"attest\");",
            ),
            ("GlobalOptions", "return Argv.render(this::push);"),
        ] {
            let source = text(&files, class);
            assert!(
                source.contains(&format!(
                    "    @Override\n    public String toString() {{\n        {call}\n    }}"
                )),
                "{class}"
            );
            assert!(!source.contains("redact") && !source.contains("<redacted>"), "{class}");
            assert_eq!(source.matches("public String toString()").count(), 1, "{class}");
        }
    }

    #[test]
    fn global_options_omit_the_owned_globals() {
        let files = files();
        let globals = text(&files, "GlobalOptions");
        for owned in [
            "withFormat",
            "withJson",
            "withQuiet",
            "\"format\"",
            "\"json\"",
            "\"quiet\"",
        ] {
            assert!(!globals.contains(owned), "{owned}");
        }
        assert!(globals.contains("void push(Argv argv)"), "{globals}");
        assert!(globals.contains(" with"), "{globals}");
    }
}
