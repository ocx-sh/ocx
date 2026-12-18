// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! What every backend shares: the language-neutral reading of the IR (how a command's output is classified, which
//! globals the SDK owns, which status values count as success) and the file a backend emits.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::ir::{Arg, Command, Output, ValueKind};

/// One emitted source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedFile {
    /// Relative to the output directory.
    pub path: PathBuf,
    pub contents: String,
}

/// The oldest `ocx` release that publishes the contract; a backend names it in its refusal error.
pub const MINIMUM_OCX: &str = "0.7.0";

/// Global options the SDK owns: it always asks for JSON and needs the report on stdout.
pub const OWNED_GLOBALS: &[&str] = &["format", "json", "quiet"];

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
}
