// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Emits one closed `enum` per choice type: the values a choice flag accepts, as constants a caller cannot misspell.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;

use super::names;
use super::text::{javadoc, string_literal, with_header};
use crate::ir::Ir;
use crate::shape::{self, GeneratedFile};

/// The files this group emits, or the reason the contract cannot be emitted.
pub(super) fn emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String> {
    shape::choice_types(ir)
        .iter()
        .map(|choice| {
            let mut seen = BTreeSet::new();
            let mut out = String::from("\npackage sh.ocx.sdk;\n\n");
            let doc = match &choice.long {
                Some(long) => format!("The values `--{long}` accepts."),
                None => "The values a choice argument accepts.".to_owned(),
            };
            out.push_str(&javadoc("", &doc));
            let _ = writeln!(out, "@Generated\npublic enum {} {{", choice.name);
            let last = choice.values.len().saturating_sub(1);
            for (index, value) in choice.values.iter().enumerate() {
                let constant = names::constant(value);
                if constant.is_empty() || !seen.insert(constant.clone()) {
                    return Err(format!(
                        "the choice type {} cannot name the value `{value}`: its constant `{constant}` is empty or repeated",
                        choice.name
                    ));
                }
                out.push_str(&javadoc("    ", &format!("The `{value}` value.")));
                let end = if index == last { ';' } else { ',' };
                let _ = writeln!(out, "    {constant}({}){end}", string_literal(value));
            }
            out.push_str("\n    private final String value;\n\n");
            let _ = writeln!(out, "    {}(String value) {{\n        this.value = value;\n    }}\n", choice.name);
            out.push_str(&javadoc("    ", "The text `ocx` takes on its command line."));
            out.push_str("    public String value() {\n        return value;\n    }\n}\n");
            Ok(GeneratedFile {
                path: PathBuf::from(format!("{}/{}.java", super::PACKAGE_ROOT, choice.name)),
                contents: with_header(&out),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::ValueKind;

    fn files() -> Vec<GeneratedFile> {
        emit(&crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads")).expect("the choices emit")
    }

    #[test]
    fn one_enum_file_per_choice_type() {
        let files = files();
        assert_eq!(files.len(), 16);
        let level = files
            .iter()
            .find(|file| file.path.ends_with("CompressionLevelChoice.java"))
            .expect("CompressionLevelChoice");
        let source = &level.contents;
        assert!(source.contains("public enum CompressionLevelChoice {"), "{source}");
        assert!(source.contains("DEFAULT(\"default\")"), "{source}");
        assert!(source.contains("public String value() {"), "{source}");
        assert!(source.contains("@Generated"), "{source}");
        assert!(
            source.contains("The values <code>--compression-level</code> accepts."),
            "{source}"
        );
        assert!(source.contains("    FAST(\"fast\"),\n"), "{source}");
        assert!(source.contains("     * The <code>fast</code> value.\n"), "{source}");
        assert_eq!(
            level.path,
            PathBuf::from("sh/ocx/sdk/CompressionLevelChoice.java"),
            "the enum sits in the SDK package"
        );
        assert!(source.contains("    DEFAULT(\"default\");\n"), "{source}");
    }

    fn choice_ir(values: &[&str]) -> Ir {
        let mut ir = crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads");
        ir.commands.retain(|command| command.path == ["env"]);
        ir.globals.clear();
        let ci = ir.commands[0].args.iter_mut().find(|arg| arg.id == "ci").expect("ci");
        ci.value = ValueKind::Choice(values.iter().map(|value| (*value).to_owned()).collect());
        ir
    }

    fn only(ir: &Ir) -> GeneratedFile {
        emit(ir)
            .expect("the choices emit")
            .into_iter()
            .find(|file| file.path.ends_with("CiChoice.java"))
            .expect("CiChoice")
    }

    #[test]
    fn a_choice_type_without_a_long_name_has_a_generic_doc() {
        let mut ir = choice_ir(&["a"]);
        ir.commands[0]
            .args
            .iter_mut()
            .find(|arg| arg.id == "ci")
            .expect("ci")
            .long = None;
        let file = only(&ir);
        assert!(
            file.contents
                .contains("/**\n * The values a choice argument accepts.\n */\n@Generated\n"),
            "{}",
            file.contents
        );
    }

    #[test]
    fn a_hyphenated_value_has_an_upper_snake_constant() {
        let file = only(&choice_ir(&["lazy-mode", "x"]));
        assert!(
            file.contents.contains("    LAZY_MODE(\"lazy-mode\"),\n"),
            "{}",
            file.contents
        );
        assert!(file.contents.contains("    X(\"x\");\n"), "{}", file.contents);
    }

    #[test]
    fn a_value_that_starts_with_a_digit_still_names_a_java_identifier() {
        let file = only(&choice_ir(&["3d"]));
        assert!(file.contents.contains("    V_3_D(\"3d\");\n"), "{}", file.contents);
    }

    #[test]
    fn two_values_with_one_constant_are_refused() {
        let failed = emit(&choice_ir(&["a-b", "a_b"])).expect_err("one constant twice");
        assert!(failed.contains("CiChoice") && failed.contains("a_b"), "{failed}");
    }

    #[test]
    fn a_value_with_no_constant_is_refused() {
        let failed = emit(&choice_ir(&["--"])).expect_err("an empty constant");
        assert!(failed.contains("CiChoice"), "{failed}");
    }
}
