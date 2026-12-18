// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Emitter of the command methods: the text spliced into the `Ocx` class at the commands marker.
//!
//! Each command gets one method that takes its arguments class, a no-argument overload when nothing is required,
//! and, for a command that hands stdio to a child, a stream overload that takes the arguments and a `Stdio`.

use super::names::{self, Names};
use super::text::{javadoc, string_literal};
use crate::ir::{Command, Ir};
use crate::shape::{self, Mode};

/// The one `@throws` line of every command method; all fail the same ways.
const THROWS: &str = "@throws OcxException when ocx fails or its output cannot be decoded";

/// The text spliced into the `Ocx` class at the commands marker, or the reason the contract cannot be emitted.
///
/// # Errors
///
/// A name collision, a command word that is not a plain word, or a report root the contract does not publish.
pub(super) fn emit(ir: &Ir) -> Result<String, String> {
    let names = Names::build(ir)?;
    let no_arguments = names::no_required_args(ir);
    let mut blocks = Vec::new();
    for command in &ir.commands {
        let emitter = Emitter {
            ir,
            names: &names,
            command,
        };
        emitter.check_words()?;
        let mode = shape::classify(&command.outputs);
        blocks.push(emitter.method(&mode)?);
        if no_arguments.contains(&command.path) {
            blocks.push(emitter.no_argument_overload(&mode)?);
        }
        if shape::is_passthrough(command) {
            blocks.push(emitter.stream_overload(&mode)?);
        }
    }
    Ok(blocks.join("\n"))
}

/// What one command's methods are written from.
struct Emitter<'a> {
    ir: &'a Ir,
    names: &'a Names,
    command: &'a Command,
}

impl Emitter<'_> {
    /// The words of a command are written into a Javadoc line and a string literal, so each must be a plain word.
    fn check_words(&self) -> Result<(), String> {
        let plain = |word: &String| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if self.command.path.iter().all(plain) {
            Ok(())
        } else {
            Err(format!(
                "the command `{}` has a word that is not letters, digits and hyphens",
                self.command.path.join(" ")
            ))
        }
    }

    fn words(&self) -> String {
        self.command.path.join(" ")
    }

    fn method_name(&self) -> Result<&str, String> {
        self.names
            .method_of(&self.command.path)
            .ok_or_else(|| format!("the command `{}` has no method name", self.words()))
    }

    fn args_class(&self) -> String {
        names::args_class(self.command)
    }

    /// The `Roots` constant of the report root `root`.
    fn root_constant(&self, root: &str) -> Result<String, String> {
        if self.ir.roots.iter().any(|candidate| candidate.name == root) {
            Ok(format!("Roots.{}", names::constant(root)))
        } else {
            Err(format!(
                "the command `{}` names the report root `{root}`, which the contract does not publish",
                self.words()
            ))
        }
    }

    /// The Java type of a report root's payload.
    fn payload(&self, root: &str) -> Result<String, String> {
        let payload = self
            .ir
            .roots
            .iter()
            .find(|candidate| candidate.name == root)
            .map(|found| found.payload.as_str())
            .ok_or_else(|| format!("the report root `{root}` is not published"))?;
        self.names
            .type_of(payload)
            .map(|java| format!("sh.ocx.sdk.types.{java}"))
            .ok_or_else(|| format!("the payload `{payload}` of the report root `{root}` has no class"))
    }

    /// The report roots whose version the call verifies before it runs.
    fn roots(&self, mode: &Mode) -> Vec<String> {
        match mode {
            Mode::Report(root) | Mode::Outcome(root) => vec![root.clone()],
            Mode::Empty => Vec::new(),
            Mode::Raw(roots) => roots.clone(),
        }
    }

    /// `java.util.List.of(Roots.A, Roots.B)`, with no element when no root is verified.
    fn root_list(&self, mode: &Mode) -> Result<String, String> {
        let constants = self
            .roots(mode)
            .iter()
            .map(|root| self.root_constant(root))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(format!("java.util.List.of({})", constants.join(", ")))
    }

    /// The return type and the closing statement of the buffered method, from the mode `shape::classify` decides.
    fn shape(&self, mode: &Mode) -> Result<(String, String), String> {
        let words = string_literal(&self.words());
        Ok(match mode {
            Mode::Report(root) => (
                self.payload(root)?,
                format!("return call({words}, {}, argv);", self.root_constant(root)?),
            ),
            Mode::Outcome(root) => (
                format!("Outcome<{}>", self.payload(root)?),
                format!("return callOutcome({words}, {}, argv);", self.root_constant(root)?),
            ),
            Mode::Empty => ("void".to_owned(), format!("callEmpty({words}, argv);")),
            Mode::Raw(roots) if shape::is_passthrough(self.command) => {
                let call = if roots.is_empty() {
                    format!("return callPassthrough({words}, argv);")
                } else {
                    format!("return callPassthrough({words}, {}, argv);", self.root_list(mode)?)
                };
                ("Raw".to_owned(), call)
            }
            Mode::Raw(_) => (
                "Raw".to_owned(),
                format!("return callRaw({words}, {}, argv);", self.root_list(mode)?),
            ),
        })
    }

    /// The `Argv` setup both the buffered and the stream method start with.
    fn argv_lines(&self) -> String {
        let words = self
            .command
            .path
            .iter()
            .map(|word| string_literal(word))
            .collect::<Vec<_>>()
            .join(", ");
        format!("        Argv argv = argv({words});\n        arguments.push(argv);\n")
    }

    /// The Javadoc of a buffered method and its no-argument overload: the contract summary, the command line and
    /// one `@throws` line.
    fn doc(&self) -> String {
        let summary = if self.command.summary.trim().is_empty() {
            format!("The `{}` command.", self.words())
        } else {
            self.command.summary.clone()
        };
        let mut lines = rows("    ", &summary);
        lines.push("     *".to_owned());
        let mut run = rows("    ", &format!("Runs `ocx {}`.", self.words()));
        if let Some(first) = run.first_mut() {
            *first = first.replacen(" * ", " * <p>", 1);
        }
        lines.extend(run);
        lines.push("     *".to_owned());
        lines.push(format!("     * {THROWS}"));
        frame(&lines)
    }

    fn method(&self, mode: &Mode) -> Result<String, String> {
        let (returns, call) = self.shape(mode)?;
        Ok(format!(
            "{}    @Generated\n    public {returns} {}({} arguments) {{\n{}        {call}\n    }}\n",
            self.doc(),
            self.method_name()?,
            self.args_class(),
            self.argv_lines(),
        ))
    }

    fn no_argument_overload(&self, mode: &Mode) -> Result<String, String> {
        let (returns, _) = self.shape(mode)?;
        let name = self.method_name()?;
        let delegate = format!("{name}(new {}())", self.args_class());
        let body = if returns == "void" {
            format!("{delegate};")
        } else {
            format!("return {delegate};")
        };
        Ok(format!(
            "{}    @Generated\n    public {returns} {name}() {{\n        {body}\n    }}\n",
            self.doc()
        ))
    }

    fn stream_overload(&self, mode: &Mode) -> Result<String, String> {
        let mut lines = rows(
            "    ",
            &format!(
                "Runs `ocx {}`, streaming the child's stdin, stdout and stderr through `stdio`.",
                self.words()
            ),
        );
        lines.push("     *".to_owned());
        lines.push(format!("     * {THROWS}"));
        Ok(format!(
            "{}    @Generated\n    public Streamed {}({} arguments, Stdio stdio) {{\n{}        return callStream({}, {}, argv, stdio);\n    }}\n",
            frame(&lines),
            self.method_name()?,
            self.args_class(),
            self.argv_lines(),
            string_literal(&self.words()),
            self.root_list(mode)?,
        ))
    }
}

/// The rows of the Javadoc body that `javadoc` writes for the first paragraph of `text`, without the comment frame.
fn rows(indent: &str, text: &str) -> Vec<String> {
    let doc = javadoc(indent, text);
    let lines: Vec<&str> = doc.lines().collect();
    lines
        .get(1..lines.len().saturating_sub(1))
        .unwrap_or_default()
        .iter()
        .map(|line| (*line).to_owned())
        .collect()
}

/// A Javadoc comment around `rows`.
fn frame(rows: &[String]) -> String {
    let mut out = String::from("    /**\n");
    for row in rows {
        out.push_str(row);
        out.push('\n');
    }
    out.push_str("     */\n");
    out
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::java::{COMMANDS_MARKER, assemble, ocx_template_members, tpl_client};

    fn ir() -> Ir {
        crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads")
    }

    fn spliced() -> String {
        emit(&ir()).expect("the embedded contract emits")
    }

    /// The text after the first occurrence of `anchor`, up to the open brace of the method it documents.
    fn signature_after<'a>(text: &'a str, anchor: &str) -> Option<&'a str> {
        let start = text.find(anchor)?;
        let rest = &text[start..];
        let end = rest.find(" {\n")?;
        Some(&rest[..end])
    }

    #[test]
    fn java_and_rust_classify_every_command_alike() {
        let ir = ir();
        let java = spliced();
        let rust = crate::rust::generate(&ir)
            .into_iter()
            .find(|file| file.path.ends_with("commands.rs"))
            .expect("the Rust backend emits commands.rs")
            .contents;
        let mut counts = [0_usize; 4];
        for command in &ir.commands {
            let words = command.path.join(" ");
            let java_head = signature_after(&java, &format!("Runs <code>ocx {words}</code>.\n"))
                .unwrap_or_else(|| panic!("no Java method for {words}"));
            let java_returns = java_head
                .split("    public ")
                .nth(1)
                .and_then(|rest| rest.split_once(' '))
                .map(|(returns, _)| returns.replace("sh.ocx.sdk.types.", ""))
                .expect("a Java return type");
            let rust_head = signature_after(&rust, &format!("/// Runs `ocx {words}`.\n"))
                .unwrap_or_else(|| panic!("no Rust function for {words}"));
            let rust_returns = rust_head
                .split("-> Result<")
                .nth(1)
                .and_then(|rest| rest.rsplit_once(", Error>"))
                .map(|(returns, _)| returns.to_owned())
                .expect("a Rust return type");
            let rust_shape = if rust_returns == "()" {
                "void".to_owned()
            } else {
                rust_returns
            };
            assert_eq!(java_returns, rust_shape, "{words}");
            let slot = match rust_shape.as_str() {
                "void" => 2,
                "Raw" => 3,
                shape if shape.starts_with("Outcome<") => 1,
                _ => 0,
            };
            counts[slot] += 1;
        }
        assert_eq!(counts, [37, 10, 7, 24]);
    }

    #[test]
    fn the_spliced_text_holds_116_methods() {
        let java = spliced();
        assert_eq!(java.matches("    @Generated\n    public ").count(), 116);
        let ir = ir();
        let streams = ir.commands.iter().filter(|c| shape::is_passthrough(c)).count();
        let overloads = names::no_required_args(&ir).len();
        assert_eq!((ir.commands.len(), overloads, streams), (78, 31, 7));
    }

    #[test]
    fn a_no_argument_overload_exists_exactly_when_nothing_is_required() {
        let ir = ir();
        let java = spliced();
        let names = Names::build(&ir).expect("names");
        let expected = names::no_required_args(&ir);
        for command in &ir.commands {
            let name = names.method_of(&command.path).expect("a method name");
            let has = java.lines().any(|line| {
                line.starts_with("    public ") && line.contains(&format!(" {name}() {{")) && !line.contains("Stdio")
            });
            assert_eq!(has, expected.contains(&command.path), "{name}");
        }
    }

    #[test]
    fn java_stream_overloads_exist_exactly_for_passthrough() {
        let ir = ir();
        let java = spliced();
        let names = Names::build(&ir).expect("names");
        let streams: Vec<&str> = java.lines().filter(|line| line.contains(", Stdio stdio) {")).collect();
        let passthrough: Vec<&Command> = ir.commands.iter().filter(|c| shape::is_passthrough(c)).collect();
        assert_eq!(streams.len(), 7);
        assert_eq!(passthrough.len(), 7);
        for command in passthrough {
            let name = names.method_of(&command.path).expect("a method name");
            let args = names::args_class(command);
            let line = format!("    public Streamed {name}({args} arguments, Stdio stdio) {{");
            let at = java
                .find(&line)
                .unwrap_or_else(|| panic!("no stream overload of {name}"));
            assert!(java[..at].ends_with("    @Generated\n"), "{name} carries @Generated");
            let body = &java[at..at + java[at..].find("\n    }\n").expect("a closing brace")];
            assert!(body.contains("return callStream("), "{name}");
            let buffered = java
                .find(&format!("    public Raw {name}({args} arguments) {{"))
                .unwrap_or_else(|| panic!("no buffered method of {name}"));
            assert!(buffered < at, "{name}: the stream overload follows the buffered method");
            let between = &java[buffered..at];
            assert_eq!(
                between.matches("    public ").count(),
                if between.contains(&format!(" {name}() {{")) {
                    2
                } else {
                    1
                },
                "{name}: only its no-argument overload may sit between them"
            );
        }
    }

    #[test]
    fn the_ocx_marker_is_spliced_exactly_once() {
        let template = tpl_client::TEMPLATES
            .iter()
            .find(|(path, _)| *path == "sh/ocx/sdk/Ocx.java")
            .expect("the Ocx row")
            .1;
        assert_eq!(template.matches(COMMANDS_MARKER).count(), 1);
        let files = assemble(tpl_client::TEMPLATES, &spliced()).expect("one marker");
        let ocx = files
            .iter()
            .find(|file| file.path.ends_with("Ocx.java"))
            .expect("the spliced Ocx");
        assert!(!ocx.contents.contains("sdkgen:commands"));
        assert!(
            ocx.contents
                .contains("public sh.ocx.sdk.types.About about(AboutArgs arguments) {")
        );
    }

    #[test]
    fn no_command_method_equals_a_frozen_ocx_member() {
        let ir = ir();
        let names = Names::build(&ir).expect("names");
        let declared = ocx_template_members();
        assert!(
            declared.contains("callStream") && declared.contains("handshake"),
            "{declared:?}"
        );
        for command in &ir.commands {
            let name = names.method_of(&command.path).expect("a method name");
            assert!(
                !declared.contains(name),
                "the command method {name} equals a template member"
            );
        }
    }

    #[test]
    fn a_command_word_that_is_not_plain_is_refused() {
        let mut ir = ir();
        ir.commands[0].path = vec!["bad word".to_owned()];
        assert!(emit(&ir).is_err());
    }
}
