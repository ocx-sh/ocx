// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The generated Python SDK (`tests/golden/python/`) under its own tests (`tests/python/`), one Rust test per
//! Python module so a red names the module. The interpreter is `SDKGEN_TEST_PYTHON` alone when it is set, else the
//! first of `python3`, `python` and `py -3` at 3.12 or newer; none fitting fails, never skips. `test_sdk_real` needs the Bazel-built
//! `ocx` (compile-time `SDK_TEST_OCX_BINARY`, as in `sdk_rust.rs`) and fails without it.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The binary `test_sdk_real` runs, or none when this build was not given one.
const REAL_BINARY: Option<&str> = option_env!("SDK_TEST_OCX_BINARY");

/// An interpreter candidate: the program and the arguments that select the Python 3 inside it.
type Candidate = (String, Vec<String>);

const VERSION_PROBE: &str = "import sys; print(sys.version_info >= (3, 12))";

fn describe((program, lead): &Candidate) -> String {
    std::iter::once(program.as_str())
        .chain(lead.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

fn fits((program, lead): &Candidate) -> bool {
    #[expect(
        clippy::disallowed_types,
        reason = "the test spawns the host's Python, never runs inside ocx and resolves no package"
    )]
    let mut command = std::process::Command::new(program);
    command
        .args(lead)
        .args(["-c", VERSION_PROBE])
        .output()
        .is_ok_and(|out| out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "True")
}

/// The first candidate at Python 3.12 or newer, or an error naming every one tried.
fn probe(candidates: &[Candidate]) -> Result<&Candidate, String> {
    candidates.iter().find(|candidate| fits(candidate)).ok_or_else(|| {
        let tried: Vec<String> = candidates.iter().map(describe).collect();
        format!(
            "no Python >= 3.12 found; tried: {}. Set SDKGEN_TEST_PYTHON to one.",
            tried.join(", ")
        )
    })
}

/// The candidates to try: only `pinned` (`SDKGEN_TEST_PYTHON`) when it is set, else the fallback chain.
fn candidates(pinned: Option<std::ffi::OsString>) -> Vec<Candidate> {
    if let Some(path) = pinned {
        return vec![(path.to_string_lossy().into_owned(), Vec::new())];
    }
    vec![
        ("python3".to_owned(), Vec::new()),
        ("python".to_owned(), Vec::new()),
        ("py".to_owned(), vec!["-3".to_owned()]),
        // Last resort: under Bazel `HOME` is the test tmpdir, where a `python3` that is an ocx trampoline
        // finds no project and exits 74, so only a real interpreter path still resolves.
        ("/usr/bin/python3".to_owned(), Vec::new()),
    ]
}

/// The interpreter for `pinned`, or an error that says a pinned one is unusable rather than trying another.
fn select(pinned: Option<std::ffi::OsString>) -> Result<Candidate, String> {
    let named = pinned.as_ref().map(|path| path.to_string_lossy().into_owned());
    probe(&candidates(pinned)).cloned().map_err(|message| match named {
        Some(path) => {
            format!("SDKGEN_TEST_PYTHON is set to `{path}`, which is missing or older than Python 3.12: {message}")
        }
        None => message,
    })
}

/// The interpreter every test here runs, probed once.
static INTERPRETER: LazyLock<Result<Candidate, String>> = LazyLock::new(|| {
    #[expect(
        clippy::disallowed_methods,
        reason = "SDKGEN_TEST_PYTHON is a test-only override of the interpreter, not an ocx setting"
    )]
    let pinned = std::env::var_os("SDKGEN_TEST_PYTHON");
    select(pinned)
});

fn python_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/python")
}

/// Runs `python -I -B <args>` and panics with its output on a non-zero exit.
fn run_python(args: &[&std::ffi::OsStr], what: &str) {
    let (program, lead) = INTERPRETER.as_ref().unwrap_or_else(|message| panic!("{message}"));
    #[expect(
        clippy::disallowed_types,
        reason = "the test spawns the host's Python, never runs inside ocx and resolves no package"
    )]
    let mut command = std::process::Command::new(program);
    command.args(lead).args(["-I", "-B"]).args(args);
    let out = command.output().expect("the interpreter spawns");
    assert!(
        out.status.success(),
        "{what} failed ({})\n--- stdout ---\n{}\n--- stderr ---\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Runs `run.py --module <module>`.
fn run_module(module: &str, ocx: Option<&Path>) {
    let run = python_root().join("run.py");
    let mut args: Vec<&std::ffi::OsStr> = vec![run.as_os_str(), "--module".as_ref(), module.as_ref()];
    // Bazel passes a runfiles-relative path; the runner may run from another directory.
    let absolute = ocx.map(|ocx| std::path::absolute(ocx).expect("the binary path resolves"));
    if let Some(absolute) = &absolute {
        args.extend(["--ocx".as_ref(), absolute.as_os_str()]);
    }
    run_python(&args, &format!("run.py --module {module}"));
}

#[test]
fn test_conformance() {
    run_module("test_conformance", None);
}

#[test]
fn test_spawn_conformance() {
    run_module("test_spawn_conformance", None);
}

#[test]
fn test_sdk_argv() {
    run_module("test_sdk_argv", None);
}

#[test]
fn test_sdk_spawn() {
    run_module("test_sdk_spawn", None);
}

#[test]
fn test_sdk_outcomes() {
    run_module("test_sdk_outcomes", None);
}

#[test]
fn test_sdk_pickle() {
    run_module("test_sdk_pickle", None);
}

#[test]
fn test_sdk_real() {
    let binary =
        REAL_BINARY.expect("SDK_TEST_OCX_BINARY names the ocx binary under test; run through the Bazel target");
    run_module("test_sdk_real", Some(Path::new(binary)));
}

/// The runner's and the fake child's own tests; `discover` puts the directory on `sys.path` under `-I`.
#[test]
fn runner_self_tests() {
    let root = python_root();
    for pattern in ["test_run.py", "test_fake_ocx.py"] {
        let args: Vec<&std::ffi::OsStr> = vec![
            "-m".as_ref(),
            "unittest".as_ref(),
            "discover".as_ref(),
            "-s".as_ref(),
            root.as_os_str(),
            "-p".as_ref(),
            pattern.as_ref(),
        ];
        run_python(&args, &format!("self-test {pattern}"));
    }
}

#[test]
fn the_probe_names_every_candidate_when_none_fits() {
    let none: Vec<Candidate> = vec![
        ("sdkgen-no-such-python-a".to_owned(), Vec::new()),
        ("sdkgen-no-such-python-b".to_owned(), vec!["-3".to_owned()]),
    ];
    let message = probe(&none).expect_err("no candidate exists");
    for tried in ["sdkgen-no-such-python-a", "sdkgen-no-such-python-b -3"] {
        assert!(message.contains(tried), "{tried} missing from: {message}");
    }
}

#[test]
fn a_pinned_interpreter_is_the_only_candidate() {
    let pinned = candidates(Some("/pinned/python".into()));
    assert_eq!(pinned, [("/pinned/python".to_owned(), Vec::new())]);
    assert!(
        candidates(None).len() > 1,
        "the fallback chain applies only when the variable is unset"
    );
}

#[test]
fn a_missing_pinned_interpreter_fails_instead_of_falling_back() {
    // A host `python3` that would fit must not rescue a wrong pin.
    let message = select(Some("sdkgen-no-such-python".into())).expect_err("the pin names nothing");
    assert!(
        message.contains("SDKGEN_TEST_PYTHON") && message.contains("sdkgen-no-such-python"),
        "{message}"
    );
    assert!(!message.contains("python3"), "the chain was tried: {message}");
}

#[test]
fn a_fitting_pinned_interpreter_is_used_and_an_unset_pin_falls_back() {
    let found = select(None).expect("the host has a Python 3.12 or newer");
    let pinned = select(Some(found.0.clone().into())).expect("the same interpreter, pinned");
    assert_eq!(pinned.0, found.0);
}
