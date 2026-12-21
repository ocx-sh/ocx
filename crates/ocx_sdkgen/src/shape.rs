// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! What every backend shares: the language-neutral reading of the IR (how a command's output is classified, which
//! globals the SDK owns, which status values count as success) and the file a backend emits.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::ir::{Arg, Command, Output, ValueKind};
pub use crate::ir::{ChoiceType, OWNED_GLOBALS, choice_name, choice_type_of, choice_types};

/// One emitted source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedFile {
    /// Relative to the output directory.
    pub path: PathBuf,
    pub contents: String,
}

/// The oldest `ocx` release that publishes the contract; a backend names it in its refusal error.
pub const MINIMUM_OCX: &str = "0.7.0";

/// Status enums whose known success values the SDK vouches for; every other value, known or not, is a failure.
pub const SUCCESS_STATUSES: &[(&str, &[&str])] = &[
    ("AttestationStatus", &["succeeded"]),
    ("CapabilityStatus", &["passed"]),
    ("ListingStatus", &["succeeded"]),
    ("ScriptStatus", &["passed"]),
    ("SlotStatus", &["unchanged"]),
    ("SweptStatus", &["succeeded"]),
];

/// The root the error document is published under; its version is the error document's, not a report's.
pub const ERROR_ROOT: &str = "ErrorDocument";

/// What a command's generated function returns, decided by the output modes its grammar declares.
pub enum Mode {
    /// One report, exit 0.
    Report(String),
    /// The same report on success and on a non-zero exit.
    Outcome(String),
    /// Nothing on stdout.
    Empty,
    /// Anything else: the child's own output, or one of several documents; the caller decodes.
    Raw(Vec<String>),
}

/// Whether the command hands stdio to a child program; a backend emits a passthrough call and lists its words.
pub fn is_passthrough(command: &Command) -> bool {
    command.outputs.contains(&Output::Passthrough)
}

/// Classifies a command's declared output modes into the shape its function returns.
pub fn classify(outputs: &[Output]) -> Mode {
    let roots: BTreeSet<&str> = outputs
        .iter()
        .filter_map(|output| match output {
            Output::Report(root) | Output::ReportThenFail(root) => Some(root.as_str()),
            _ => None,
        })
        .collect();
    let has_report = outputs.iter().any(|output| matches!(output, Output::Report(_)));
    let has_failing = outputs.iter().any(|output| matches!(output, Output::ReportThenFail(_)));
    let only_reports = outputs
        .iter()
        .all(|output| matches!(output, Output::Report(_) | Output::ReportThenFail(_)));
    match (roots.len(), only_reports, has_report, has_failing) {
        (1, true, true, false) => Mode::Report(roots.into_iter().next().unwrap_or_default().to_owned()),
        (1, true, true, true) if outputs.len() == 2 => {
            Mode::Outcome(roots.into_iter().next().unwrap_or_default().to_owned())
        }
        (0, false, _, _) if matches!(outputs, [Output::Empty]) => Mode::Empty,
        _ => Mode::Raw(roots.into_iter().map(str::to_owned).collect()),
    }
}

/// Whether a caller must supply the argument: a switch is a boolean that is simply off when left out, so it is never
/// required.
pub fn is_required(arg: &Arg) -> bool {
    arg.required && arg.value != ValueKind::Switch
}

/// The doc lines of a switch pair: the positive help, then what each of the three states passes. The caller names the
/// three states in its language (`true` / `false` / `None`). Every line ends with sentence punctuation, so a caller can
/// join them with a space.
pub fn pair_doc(arg: &Arg, on: &str, off: &str, unset: &str) -> Vec<String> {
    let (Some(long), Some(negative)) = (arg.long.as_deref(), arg.negative.as_ref()) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if !arg.help.is_empty() {
        lines.push(sentence(&arg.help));
    }
    lines.push(format!("`{on}` passes `--{long}`."));
    lines.push(if negative.help.is_empty() {
        format!("`{off}` passes `--{}`.", negative.long)
    } else {
        format!("`{off}` passes `--{}`. {}", negative.long, sentence(&negative.help))
    });
    lines.push(format!("`{unset}` passes neither flag and leaves the choice to ocx."));
    lines
}

/// `text` with a final `.` unless it already ends a sentence.
pub fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// The name of a command's arguments type: its path in Pascal case plus `Args`.
pub fn args_name(command: &Command) -> String {
    format!(
        "{}Args",
        command
            .path
            .iter()
            .map(|word| crate::ir::pascal(word))
            .collect::<String>()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir;

    fn report(root: &str) -> Output {
        Output::Report(root.to_owned())
    }

    fn failing(root: &str) -> Output {
        Output::ReportThenFail(root.to_owned())
    }

    #[test]
    fn classify_gives_report_outcome_empty_or_raw() {
        assert!(matches!(classify(&[report("A")]), Mode::Report(root) if root == "A"));
        assert!(matches!(classify(&[report("A"), failing("A")]), Mode::Outcome(root) if root == "A"));
        assert!(matches!(classify(&[Output::Empty]), Mode::Empty));
        assert!(matches!(classify(&[report("A"), Output::Empty]), Mode::Raw(roots) if roots == ["A"]));
        assert!(matches!(classify(&[report("A"), report("B")]), Mode::Raw(roots) if roots == ["A", "B"]));
        assert!(matches!(classify(&[]), Mode::Raw(roots) if roots.is_empty()));
    }

    #[test]
    fn outcome_needs_report_and_report_then_fail_on_one_root() {
        assert!(matches!(classify(&[failing("A")]), Mode::Raw(_)));
        assert!(matches!(classify(&[report("A"), failing("B")]), Mode::Raw(_)));
        assert!(matches!(
            classify(&[report("A"), failing("A"), Output::Empty]),
            Mode::Raw(_)
        ));
    }

    #[test]
    fn passthrough_commands_classify_as_raw() {
        let ir = ir::load(&ir::tests::documents()).expect("the goldens load");
        let passthrough: Vec<_> = ir.commands.iter().filter(|command| is_passthrough(command)).collect();
        assert!(!passthrough.is_empty(), "the contract has passthrough commands");
        for command in passthrough {
            assert!(matches!(classify(&command.outputs), Mode::Raw(_)), "{:?}", command.path);
        }
    }

    #[test]
    fn args_name_is_the_pascal_path_plus_args() {
        let ir = ir::load(&ir::tests::documents()).expect("the goldens load");
        for command in &ir.commands {
            let expected: String = command.path.iter().map(|word| ir::pascal(word)).collect();
            assert_eq!(args_name(command), format!("{expected}Args"));
        }
    }

    #[test]
    fn a_switch_is_never_required() {
        let ir = ir::load(&ir::tests::documents()).expect("the goldens load");
        let args: Vec<_> = ir.commands.iter().flat_map(|command| &command.args).collect();
        assert!(args.iter().any(|arg| arg.required && arg.value != ValueKind::Switch));
        for arg in args {
            assert_eq!(is_required(arg), arg.required && arg.value != ValueKind::Switch);
            assert!(!(arg.value == ValueKind::Switch && is_required(arg)));
        }
    }

    #[test]
    fn success_statuses_name_six_status_types() {
        let names: Vec<_> = SUCCESS_STATUSES.iter().map(|(name, _)| *name).collect();
        assert_eq!(names.len(), 6);
        assert!(names.iter().all(|name| name.ends_with("Status")));
        assert!(SUCCESS_STATUSES.iter().all(|(_, successes)| !successes.is_empty()));
    }

    fn raw_choice_ids(node: &serde_json::Value, found: &mut BTreeSet<String>) {
        for arg in node["args"].as_array().into_iter().flatten() {
            if arg["value"]["type"] == "choice" && arg["hidden"] != serde_json::json!(true) {
                found.insert(arg["id"].as_str().expect("an id").to_owned());
            }
        }
        for child in node["commands"].as_array().into_iter().flatten() {
            raw_choice_ids(child, found);
        }
    }

    #[test]
    fn choice_types_are_one_per_flag_id() {
        let documents = ir::tests::documents();
        let ir = ir::load(&documents).expect("the goldens load");
        let types = choice_types(&ir);
        let mut ids = BTreeSet::new();
        raw_choice_ids(&documents.cli["root"], &mut ids);
        ids.retain(|id| !OWNED_GLOBALS.contains(&id.as_str()));
        let mut expected: Vec<String> = ids.iter().map(|id| format!("{}Choice", ir::pascal(id))).collect();
        expected.sort();
        let names: Vec<_> = types.iter().map(|choice| choice.name.clone()).collect();
        assert_eq!(names, expected);
        assert_eq!(names.len(), 16);
        assert!(!names.contains(&"FormatChoice".to_owned()));
        let shell = types.iter().find(|choice| choice.name == "ShellChoice").expect("shell");
        assert_eq!(shell.values.first().map(String::as_str), Some("ash"));
        assert_eq!(shell.values.len(), 10);

        let ci = types.iter().find(|choice| choice.name == "CiChoice").expect("ci");
        assert_eq!(ci.long.as_deref(), Some("ci"));
        let env = ir.commands.iter().find(|c| c.path == ["env"]).expect("env");
        let arg = |id: &str| env.args.iter().find(|arg| arg.id == id).expect("the flag");
        assert_eq!(
            choice_type_of(&types, arg("ci")).map(|choice| choice.name.as_str()),
            Some("CiChoice")
        );
        let format = ir.globals.iter().find(|arg| arg.id == "format").expect("format");
        assert!(matches!(format.value, ValueKind::Choice(_)));
        assert!(choice_type_of(&types, format).is_none(), "an owned global has no type");
        assert!(choice_type_of(&types, &ir::tests::bare_arg("plain")).is_none());
        assert_eq!(choice_name("build_timestamp"), "BuildTimestampChoice");

        let mut clash = documents;
        let root = clash.cli.get_mut("root").expect("a root");
        let choice = |values: &[&str]| {
            serde_json::json!({
                "id": "zmode", "long": "zmode", "num_args": {"min": 1, "max": 1},
                "value": {"type": "choice", "choices": values.iter().map(|v| serde_json::json!({"value": v})).collect::<Vec<_>>()},
            })
        };
        root["args"].as_array_mut().expect("args").push(choice(&["a", "b"]));
        let exec = root["commands"]
            .as_array_mut()
            .expect("commands")
            .iter_mut()
            .find(|c| c["path"] == serde_json::json!(["exec"]))
            .expect("exec");
        exec["args"].as_array_mut().expect("args").push(choice(&["a", "c"]));
        let error = ir::load(&clash).expect_err("two sets for one id").to_string();
        assert!(error.contains("zmode"), "{error}");
        assert!(error.contains("exec"), "the second site is named: {error}");
    }

    #[test]
    fn the_pair_doc_names_both_flags_and_the_unset_case() {
        let mut arg = ir::tests::bare_arg("pull");
        arg.long = Some("pull".to_owned());
        arg.help = "Pull first".to_owned();
        arg.negative = Some(ir::Negative {
            long: "no-pull".to_owned(),
            help: "Skip it".to_owned(),
        });
        assert_eq!(
            pair_doc(&arg, "true", "false", "None"),
            [
                "Pull first.",
                "`true` passes `--pull`.",
                "`false` passes `--no-pull`. Skip it.",
                "`None` passes neither flag and leaves the choice to ocx.",
            ]
        );
        arg.negative = Some(ir::Negative {
            long: "no-pull".to_owned(),
            help: String::new(),
        });
        assert_eq!(
            pair_doc(&arg, "True", "False", "None")[2],
            "`False` passes `--no-pull`."
        );
        arg.negative = None;
        assert!(pair_doc(&arg, "true", "false", "None").is_empty());
    }

    /// A hidden value is not a member of the type.
    #[test]
    fn a_hidden_choice_value_is_not_in_the_type() {
        let mut documents = ir::tests::documents();
        let root = documents.cli.get_mut("root").expect("a root");
        root["args"].as_array_mut().expect("args").push(serde_json::json!({
            "id": "zmode", "long": "zmode", "num_args": {"min": 1, "max": 1},
            "value": {"type": "choice", "choices": [
                {"value": "a"}, {"value": "secret", "hidden": true}, {"value": "b"},
            ]},
        }));
        let types = choice_types(&ir::load(&documents).expect("lowers"));
        let zmode = types.iter().find(|choice| choice.name == "ZmodeChoice").expect("zmode");
        assert_eq!(zmode.values, ["a", "b"]);
    }

    #[test]
    fn every_pair_doc_line_ends_with_sentence_punctuation() {
        let mut arg = ir::tests::bare_arg("pull");
        arg.help = "Pull first (default)".to_owned();
        arg.negative = Some(ir::Negative {
            long: "no-pull".to_owned(),
            help: "Skip it [env: OCX_NO_PULL]".to_owned(),
        });
        for help in ["Pull first (default)", "Done!", "Done?", "Done.", ""] {
            arg.help = help.to_owned();
            let lines = pair_doc(&arg, "true", "false", "None");
            assert_eq!(lines.len(), if help.is_empty() { 3 } else { 4 }, "{lines:?}");
            for line in &lines {
                assert!(line.ends_with(['.', '!', '?']), "{line:?}");
            }
        }
        assert_eq!(
            pair_doc(&arg, "true", "false", "None")[1],
            "`false` passes `--no-pull`. Skip it [env: OCX_NO_PULL]."
        );
    }
}
