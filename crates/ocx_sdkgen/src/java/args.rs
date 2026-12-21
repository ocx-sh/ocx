// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Emits `<Words>Args` for every command and `GlobalOptions`: immutable argument objects whose `push` hands the
//! values to `Argv`, which owns the grammar and every refusal.

use std::path::PathBuf;

use super::names::{self, Names};
use super::text::{javadoc, nullable_type, string_literal, with_header};
use crate::ir::{Arg, Ir, ValueKind};
use crate::shape::{self, ChoiceType, GeneratedFile};
use crate::shape::{OWNED_GLOBALS, is_required};

/// The widest a line of emitted Java may be before a call or declaration breaks one part per line.
const WIDTH: usize = 100;

/// The files this group emits, or the reason the contract cannot be emitted.
pub(super) fn emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String> {
    Names::build(ir)?;
    let types = shape::choice_types(ir);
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
        &types,
    )?);
    for command in &ir.commands {
        let args: Vec<&Arg> = command.args.iter().collect();
        files.push(file(
            &names::args_class(command),
            &format!("The arguments of `ocx {}`.", command.path.join(" ")),
            &args,
            &command.path,
            &types,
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
    /// The enum a choice flag takes; `None` for anything else, an owned global included.
    choice: Option<String>,
}

impl<'a> Slot<'a> {
    fn new(arg: &'a Arg, types: &[ChoiceType]) -> Self {
        let required = is_required(arg);
        let choice = shape::choice_type_of(types, arg).map(|choice| choice.name.clone());
        let base = match (&arg.value, &choice) {
            (_, Some(name)) => name.clone(),
            (ValueKind::Switch, _) => "boolean".to_owned(),
            (ValueKind::Path, _) => "java.nio.file.Path".to_owned(),
            (ValueKind::Integer, _) => "long".to_owned(),
            (ValueKind::String | ValueKind::Identifier | ValueKind::Platform | ValueKind::Choice(_), _) => {
                "String".to_owned()
            }
        };
        let boxed = if base == "long" { "Long" } else { base.as_str() };
        let (ty, param, unset) = if arg.stdin_secret && arg.value == ValueKind::Switch {
            (nullable_type("Secret", true), "Secret".to_owned(), "null")
        } else if arg.value == ValueKind::Switch && arg.negative.is_some() {
            (nullable_type("Boolean", true), base.clone(), "null")
        } else if arg.value == ValueKind::Switch {
            (base.clone(), base.clone(), "false")
        } else if arg.multiple {
            let list = format!("java.util.List<{boxed}>");
            (list.clone(), list, "java.util.List.of()")
        } else if required {
            (base.clone(), base.clone(), "null")
        } else {
            (nullable_type(boxed, true), base, "null")
        };
        Self {
            arg,
            field: names::field(&arg.id),
            ty,
            param,
            unset,
            required,
            choice,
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

    /// An optional-value flag also takes no value: its setters are `withX()` and `withX(T value)`.
    fn is_bare(&self) -> bool {
        self.arg.bare
    }

    /// The private boolean that is true after the no-argument setter and false after the valued one.
    fn bare_field(&self) -> String {
        names::bare_field(&self.arg.id)
    }

    fn uses_nullable(&self) -> bool {
        self.ty.contains("@Nullable")
    }
}

/// The text of one class; `words` are the command words, none for `GlobalOptions`.
fn file(
    class: &str,
    summary: &str,
    args: &[&Arg],
    words: &[String],
    types: &[ChoiceType],
) -> Result<GeneratedFile, String> {
    let slots: Vec<Slot> = args.iter().map(|arg| Slot::new(arg, types)).collect();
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
        if slot.is_bare() {
            out.push_str(&format!("    private final boolean {};\n", slot.bare_field()));
        }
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
            .flat_map(|slot| {
                let value = if slot.required {
                    slot.stored(&slot.field)
                } else {
                    slot.unset.to_owned()
                };
                std::iter::once(value).chain(slot.is_bare().then(|| "false".to_owned()))
            })
            .collect();
        out.push_str(&call(8, "this", &values, ";"));
    }
    out.push_str("    }\n");

    if !optional.is_empty() {
        let params: Vec<String> = slots
            .iter()
            .flat_map(|slot| {
                let param = format!("{} {}", slot.ty, slot.field);
                std::iter::once(param).chain(slot.is_bare().then(|| format!("boolean {}", slot.bare_field())))
            })
            .collect();
        out.push('\n');
        out.push_str(&call(4, &format!("private {class}"), &params, " {"));
        for slot in &slots {
            out.push_str(&format!("        this.{0} = {0};\n", slot.field));
            if slot.is_bare() {
                out.push_str(&format!("        this.{0} = {0};\n", slot.bare_field()));
            }
        }
        out.push_str("    }\n");
    }

    for slot in &optional {
        let setter = names::setter(&slot.arg.id);
        let help = if slot.arg.negative.is_some() {
            shape::pair_doc(slot.arg, "true", "false", "unset")
                .iter()
                .flat_map(|line| line.split_whitespace())
                .collect::<Vec<_>>()
                .join(" ")
        } else if slot.arg.help.trim().is_empty() {
            format!("Sets `{}`.", slot.arg.id)
        } else {
            slot.arg.help.clone()
        };
        out.push('\n');
        out.push_str(&javadoc("    ", &help));
        out.push_str(&format!("    public {class} {setter}({} value) {{\n", slot.param));
        out.push_str(&copy_with(class, &slots, slot, &slot.stored("value"), "false"));
        out.push_str("    }\n");
        if slot.is_bare() {
            out.push('\n');
            let long = slot.arg.long.as_deref().unwrap_or(&slot.arg.id);
            let passes = format!("Passes `--{long}` with no value, replacing any value set before.");
            let doc = if slot.arg.help.trim().is_empty() {
                passes
            } else {
                format!("{passes} {}", shape::sentence(&slot.arg.help))
            };
            out.push_str(&javadoc("    ", &doc));
            out.push_str(&format!("    public {class} {setter}() {{\n"));
            out.push_str(&copy_with(class, &slots, slot, "null", "true"));
            out.push_str("    }\n");
        }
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

/// `return new Class(...)` with every field copied from `this` but `target`, which takes `value` and, when it
/// is bare, `bare` as its no-value state.
fn copy_with(class: &str, slots: &[Slot], target: &Slot, value: &str, bare: &str) -> String {
    let values: Vec<String> = slots
        .iter()
        .flat_map(|other| {
            let is_target = other.arg.id == target.arg.id;
            let field = if is_target {
                value.to_owned()
            } else {
                format!("this.{}", other.field)
            };
            let flag = other.is_bare().then(|| {
                if is_target {
                    bare.to_owned()
                } else {
                    format!("this.{}", other.bare_field())
                }
            });
            std::iter::once(field).chain(flag)
        })
        .collect();
    call(8, &format!("return new {class}"), &values, ";")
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
            (ValueKind::Switch, Some(long)) if arg.negative.is_some() => {
                // `pair_doc` and the setter promise: unset sends neither flag, `false` the negative one.
                let positive = format!("{field} != null && {field}");
                let negative = format!("{field} != null && !{field}");
                out.push_str(&call(8, "argv.switchFlag", &[string_literal(long), positive], ";"));
                let negated = arg
                    .negative
                    .as_ref()
                    .map(|negative| negative.long.as_str())
                    .unwrap_or_default();
                ("switchFlag", vec![string_literal(negated), negative])
            }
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
                if slot.is_bare() {
                    out.push_str(&call(
                        8,
                        "argv.switchFlag",
                        &[string_literal(long), format!("this.{}", slot.bare_field())],
                        ";",
                    ));
                }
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
            _ => match &slot.choice {
                Some(choice) => format!("{field}.stream().map({choice}::value).toList()"),
                None => field.to_owned(),
            },
        };
    }
    let one = if slot.choice.is_some() {
        format!("{field}.value()")
    } else if path {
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

    /// Every class with the arguments it emits: `GlobalOptions` with the non-owned globals, then each command.
    fn classes(ir: &Ir) -> Vec<(String, Vec<&Arg>)> {
        let globals = ir
            .globals
            .iter()
            .filter(|arg| !OWNED_GLOBALS.contains(&arg.id.as_str()))
            .collect();
        std::iter::once(("GlobalOptions".to_owned(), globals))
            .chain(
                ir.commands
                    .iter()
                    .map(|command| (names::args_class(command), command.args.iter().collect())),
            )
            .collect()
    }

    /// The body of the setter whose signature starts at `signature`, up to its closing brace.
    fn body<'a>(source: &'a str, signature: &str) -> &'a str {
        let rest = source.split(signature).nth(1).expect("the setter");
        &rest[..rest.find("\n    }\n").expect("its end")]
    }

    /// Every pair argument with the class that emits it: each command's arguments and the non-owned globals.
    fn pair_fields(ir: &Ir) -> Vec<(String, &Arg)> {
        let globals = ir
            .globals
            .iter()
            .filter(|arg| !OWNED_GLOBALS.contains(&arg.id.as_str()))
            .map(|arg| ("GlobalOptions".to_owned(), arg));
        let commands = ir
            .commands
            .iter()
            .flat_map(|command| command.args.iter().map(|arg| (names::args_class(command), arg)));
        globals
            .chain(commands)
            .filter(|(_, arg)| arg.negative.is_some())
            .collect()
    }

    #[test]
    fn a_pair_is_one_nullable_boolean_with_one_setter() {
        let files = files();
        let lock = text(&files, "LockArgs");
        assert!(lock.contains("private final @Nullable Boolean pull;"), "{lock}");
        assert!(lock.contains("LockArgs withPull(boolean value) {"), "{lock}");
        assert!(!lock.contains("withNoPull") && !lock.contains("noPull"), "{lock}");
        let push = lock.split("void push(Argv argv)").nth(1).expect("a push");
        assert!(
            push.contains("argv.switchFlag(\"pull\", this.pull != null && this.pull);"),
            "{push}"
        );
        assert!(
            push.contains("argv.switchFlag(\"no-pull\", this.pull != null && !this.pull);"),
            "{push}"
        );
    }

    /// End to end over the real documents: it goes red when the lowering stops folding a `--x`/`--no-x` pair into one
    /// argument, or when the emitter writes a setter for `Arg.negative`.
    #[test]
    fn no_generated_class_has_a_setter_for_a_negative_side() {
        let ir = crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads");
        let files = files();
        let pairs = pair_fields(&ir);
        assert_eq!(pairs.len(), 45);
        for (class, arg) in pairs {
            let negative = names::setter(&format!("no_{}", arg.id));
            assert!(
                !text(&files, &class).contains(&format!(" {negative}(")),
                "{class}.{negative}"
            );
        }
    }

    #[test]
    fn the_pair_setter_javadoc_states_the_three_cases() {
        let files = files();
        let lock = text(&files, "LockArgs");
        let before = lock.split("LockArgs withPull(boolean value)").next().expect("a setter");
        let doc = &before[before.rfind("/**").expect("a doc")..];
        let flat = doc.replace("\n     * ", " ");
        for expected in [
            "<code>true</code> passes <code>--pull</code>",
            "<code>false</code> passes <code>--no-pull</code>",
            "<code>unset</code> passes neither flag and leaves the choice to ocx.",
        ] {
            assert!(flat.contains(expected), "{expected} in {doc}");
        }
    }

    #[test]
    fn a_lone_negative_switch_keeps_its_boolean() {
        let files = files();
        let sign = text(&files, "IndexSignArgs");
        assert!(sign.contains("IndexSignArgs withNoTty(boolean value)"), "{sign}");
        assert!(sign.contains("    private final boolean noTty;\n"), "{sign}");
        assert!(
            sign.contains("        argv.switchFlag(\"no-tty\", this.noTty);\n"),
            "{sign}"
        );
        assert!(!sign.contains("this.noTty != null"), "{sign}");
        let setup = text(&files, "SelfSetupArgs");
        assert!(setup.contains("withNoProfile(boolean value)"), "{setup}");
        assert!(
            setup.contains("withProfile(java.util.List<java.nio.file.Path> value)"),
            "{setup}"
        );
    }

    #[test]
    fn a_choice_flag_takes_its_enum() {
        let ir = crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads");
        let files = files();
        let exec = text(&files, "ExecArgs");
        assert!(exec.contains("ExecArgs withLazyMode(LazyModeChoice value) {"), "{exec}");
        let push = "        argv.flag(\n                \"lazy-mode\",\n                this.lazyMode == null ? java.util.List.of() : java.util.List.of(this.lazyMode.value()),\n                Argv.Presence.OPTIONAL,\n                java.util.List.of(\"never\", \"always\")\n        );\n";
        assert!(exec.contains(push), "{exec}");
        let env = text(&files, "EnvArgs");
        assert!(env.contains("EnvArgs withCi(CiChoice value) {"), "{env}");
        assert!(
            env.contains("this.ci == null ? java.util.List.of() : java.util.List.of(this.ci.value()),"),
            "{env}"
        );
        let types = shape::choice_types(&ir);
        let mut checked = 0;
        for (class, args) in classes(&ir) {
            let source = text(&files, &class);
            for arg in args.iter().filter(|arg| shape::choice_type_of(&types, arg).is_some()) {
                let setter = names::setter(&arg.id);
                let ty = shape::choice_name(&arg.id);
                assert!(
                    source.contains(&format!(" {setter}({ty} value) {{")),
                    "{class}.{setter}"
                );
                assert!(
                    !source.contains(&format!(" {setter}(String value)")),
                    "{class}.{setter}"
                );
                checked += 1;
            }
        }
        assert!(text(&files, "GlobalOptions").contains("GlobalOptions withColor(ColorChoice value) {"));
        let expected: usize = classes(&ir)
            .iter()
            .map(|(_, args)| {
                args.iter()
                    .filter(|arg| matches!(arg.value, ValueKind::Choice(_)))
                    .count()
            })
            .sum();
        assert_eq!(checked, expected, "every choice flag takes its enum");
    }

    #[test]
    fn a_repeatable_choice_flag_takes_a_list_of_its_enum() {
        let mut arg = crate::ir::tests::bare_arg("mode");
        arg.value = ValueKind::Choice(vec!["a".to_owned(), "b".to_owned()]);
        arg.multiple = true;
        let types = [ChoiceType {
            name: "ModeChoice".to_owned(),
            long: Some("mode".to_owned()),
            values: vec!["a".to_owned(), "b".to_owned()],
        }];
        let file = file("ModeArgs", "Probe.", &[&arg], &[], &types).expect("the class emits");
        let source = &file.contents;
        assert!(
            source.contains("ModeArgs withMode(java.util.List<ModeChoice> value) {"),
            "{source}"
        );
        assert!(
            source.contains("this.mode.stream().map(ModeChoice::value).toList(),"),
            "{source}"
        );
    }

    #[test]
    fn a_pair_doc_breaks_the_sentence_before_the_true_case() {
        let mut arg = crate::ir::tests::bare_arg("pull");
        arg.help = "Install on a miss".to_owned();
        arg.negative = Some(crate::ir::Negative {
            long: "no-pull".to_owned(),
            help: "Do not install".to_owned(),
        });
        let file = file("PullArgs", "Probe.", &[&arg], &[], &[]).expect("the class emits");
        let flat = file.contents.replace("\n     * ", " ");
        assert!(flat.contains("Install on a miss. <code>true</code> passes"), "{flat}");
        assert!(
            flat.contains("<code>--no-pull</code>. Do not install. <code>unset</code>"),
            "{flat}"
        );
        assert!(!flat.contains(".."), "{flat}");
    }

    #[test]
    fn an_optional_value_flag_has_a_no_argument_setter() {
        let ir = crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads");
        let files = files();
        let env = text(&files, "EnvArgs");
        assert!(env.contains("EnvArgs withCi() {"), "{env}");
        assert!(env.contains("EnvArgs withCi(CiChoice value) {"), "{env}");
        let push = env.split("void push(Argv argv)").nth(1).expect("a push");
        assert!(push.contains("argv.switchFlag(\"ci\", this.ciBare);"), "{push}");
        assert!(push.contains("\"ci\","), "{push}");
        let mut bare = 0;
        for (class, args) in classes(&ir) {
            let source = text(&files, &class);
            for arg in args {
                let setter = names::setter(&arg.id);
                let present = source.contains(&format!(" {setter}() {{"));
                assert_eq!(present, arg.bare, "{class}.{setter}");
                bare += usize::from(present);
            }
        }
        assert_eq!(bare, 7);
    }

    #[test]
    fn a_bare_setter_javadoc_ends_a_help_without_a_period() {
        let files = files();
        let env = text(&files, "EnvArgs");
        let before = env.split("EnvArgs withCi() {").next().expect("a setter");
        let doc = &before[before.rfind("/**").expect("a doc")..];
        let doc = doc.split("*/").next().expect("its end");
        let flat = doc.replace("\n     * ", " ");
        assert!(flat.contains("replacing any value set before. "), "{doc}");
        assert!(flat.trim_end().ends_with('.'), "{doc}");
    }

    #[test]
    fn a_bare_setter_javadoc_with_an_empty_help_is_one_sentence() {
        let mut arg = crate::ir::tests::bare_arg("level");
        arg.long = Some("level".to_owned());
        arg.bare = true;
        arg.value = crate::ir::ValueKind::String;
        arg.help = String::new();
        let file = file("LevelArgs", "Probe.", &[&arg], &[], &[]).expect("the class emits");
        let before = file.contents.split("withLevel() {").next().expect("the setter");
        let doc = &before[before.rfind("/**").expect("a doc")..];
        assert_eq!(
            doc,
            "/**\n     * Passes <code>--level</code> with no value, replacing any value set before.\n     */\n    public LevelArgs "
        );
    }

    #[test]
    fn the_last_setter_call_decides_bare_or_valued() {
        let files = files();
        let env = text(&files, "EnvArgs");
        // `ci` and `ciBare` are adjacent constructor arguments: the value, then the bare state.
        let bare = body(env, "EnvArgs withCi() {");
        assert!(
            bare.contains("                this.shellBare,\n                null,\n                true,\n                this.exportFile,"),
            "{bare}"
        );
        let valued = body(env, "EnvArgs withCi(CiChoice value) {");
        assert!(
            valued.contains("                this.shellBare,\n                value,\n                false,\n                this.exportFile,"),
            "{valued}"
        );
        assert!(env.contains("private final boolean ciBare;"), "{env}");
    }
}
