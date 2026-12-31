// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Reads every file of `tests/frozen/` with this build; the README there says why none is edited.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::time::Duration;

use ocx::app::pre_read::{CallChoice, PreReadError, pre_read, without_use_version};
use ocx::app::use_version::{Decision, Inputs, ProjectFiles, Target, Why, decide};
use ocx::exit::classify_error;
use ocx_exit::ExitCode;
use ocx_launch::depth::{DepthError, next_depth};
use ocx_oci::{Digest, OcxVersionSpec, PinnedPackageRef, Platform};
use ocx_package::metadata::env::modifier::ModifierKind;
use ocx_package_manager::activation::{environment_question, read_env_report};
use ocx_package_manager::handoff_argv;
use ocx_package_manager::launch::handover::MarkerRead;
#[cfg(unix)]
use ocx_package_manager::launch::query_ocx_version;
use ocx_package_manager::tasks::use_version::{ChoiceSource, known_ocx};
use ocx_project::{Found, LockedSelf};
use ocx_store::file_structure::FileStructure;
use ocx_util::fs::same_file;
use serde::Deserialize;

#[test]
fn frozen_fixtures_are_read() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/frozen");
    let mut read = 0;
    for entry in std::fs::read_dir(&directory).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        match path.file_name().and_then(|name| name.to_str()) {
            Some("README.md") => assert!(!text.is_empty()),
            Some("arguments.json") => read_argument_cases(&text),
            Some("env.json") => read_environment_report(&text),
            Some("marker.json") => read_marker(&text),
            Some("questions.json") => read_questions(&text),
            Some("version.json") => read_version(&text),
            _ => panic!("no reader for {}; a new fixture gets one here", path.display()),
        }
        read += 1;
    }
    assert!(read > 5, "read too little in {}", directory.display());
}

/// `env.json`: what a later OCX answers the prompt hook that asks it for a project's environment.
fn read_environment_report(text: &str) {
    let rows = read_env_report(text.as_bytes()).expect("env.json reads");
    let found: Vec<_> = rows
        .iter()
        .map(|row| {
            let entry = &row.entry;
            (
                entry.key.as_str(),
                entry.kind,
                entry.separator.as_deref(),
                row.of_project,
                entry.package.is_some(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("PATH", ModifierKind::Path, None, false, true),
            ("CMAKE_HOME", ModifierKind::Constant, None, false, true),
            ("JAVA_TOOL_OPTIONS", ModifierKind::List, Some(" "), false, true),
            ("PROJECT_MODE", ModifierKind::Constant, None, true, false),
            ("PROJECT_CACHE", ModifierKind::Default, None, true, false),
        ]
    );
    assert_eq!(rows[2].entry.value, "-Xmx1g");
}

/// `arguments.json`; its `about` object says what each field means.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    #[expect(dead_code, reason = "prose for the readers of the file")]
    about: serde_json::Value,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    set: String,
    name: String,
    arguments: Vec<OsText>,
    variable: Option<String>,
    lock: Option<String>,
    flag: Option<String>,
    flag_error: Option<String>,
    project: Option<PathBuf>,
    global: bool,
    command_word: Option<OsText>,
    forwarded: Vec<OsText>,
    runs: String,
    exit_code: Option<u8>,
}

/// A JSON string as an argument.
#[derive(Deserialize)]
#[serde(from = "String")]
struct OsText(OsString);

impl From<String> for OsText {
    fn from(text: String) -> Self {
        Self(text.into())
    }
}

fn read_argument_cases(text: &str) {
    let file: Arguments = serde_json::from_str(text).expect("arguments.json has the recorded shape");
    let os = |texts: &[OsText]| texts.iter().map(|text| text.0.clone()).collect::<Vec<_>>();
    let mut checked = Checked::default();
    for case in &file.cases {
        let name = &case.name;
        let arguments = os(&case.arguments);
        assert_eq!(without_use_version(&arguments), os(&case.forwarded), "{name}");
        assert!(
            ["flag", "variable", "lock", "installed"].contains(&case.runs.as_str()),
            "{name}"
        );

        read_decision(case, &arguments, &mut checked);

        let read = pre_read(&arguments);
        if let Some(refusal) = &case.flag_error {
            let found = match read.expect_err(name) {
                PreReadError::MissingValue => "missing",
                PreReadError::EmptyValue => "empty",
                PreReadError::Repeated => "repeated",
                PreReadError::Grammar(_) => "grammar",
            };
            assert_eq!(found, refusal, "{name}");
            continue;
        }
        let read = read.expect(name);
        let flag = read.use_version.map(|choice| match choice {
            CallChoice::Installed => "none".to_owned(),
            CallChoice::Version(_, text) => text,
        });
        assert_eq!(flag, case.flag, "{name}");
        assert_eq!(read.project, case.project, "{name}");
        assert_eq!(read.global, case.global, "{name}");
        assert_eq!(
            read.command_word,
            case.command_word.as_ref().map(|word| word.0.clone()),
            "{name}"
        );
    }
    let unknown_options = file.cases.iter().filter(|case| case.set == "unknown_option").count();
    assert_eq!(
        unknown_options, 36,
        "4 spellings, 2 places, 4 companions, one of them in both orders"
    );
    // Five cases record no exit code: it depends on the machine.
    assert_eq!(
        checked,
        Checked {
            who_runs: 75,
            refused_before_a_start: 7,
            refused_by_the_parser: 8,
            started: 47,
            run_here: 8,
        }
    );
}

/// How many cases each comparison of [`read_decision`] read.
#[derive(Debug, Default, PartialEq)]
struct Checked {
    who_runs: usize,
    refused_before_a_start: usize,
    refused_by_the_parser: usize,
    started: usize,
    run_here: usize,
}

/// Who runs and with which exit code, as the installed OCX of a version no case names decides it.
fn read_decision(case: &Case, arguments: &[OsString], checked: &mut Checked) {
    let name = &case.name;
    let installed = Path::new("/installed/ocx");
    let locked = Digest::Sha256("b".repeat(64));
    // `-` names no file, so such a call has no project to read.
    let lock = case
        .lock
        .as_ref()
        .filter(|_| case.project.as_deref() != Some(Path::new("-")));
    let project = lock.map_or(ProjectFiles::Absent, |version| ProjectFiles::Readable {
        manifest: "/work/ocx.toml".into(),
        is_global_manifest: false,
        declared: Found::Value(version.clone()),
        lock: "/work/ocx.lock".into(),
        locked: Found::Value(LockedSelf {
            declared: version.clone(),
            version: version.clone(),
            digest: locked.clone(),
            other: Default::default(),
        }),
    });
    let decided = decide(&Inputs {
        arguments: &pre_read(arguments),
        variable: case.variable.as_deref().map(OsStr::new),
        project: &project,
        marker: &MarkerRead::Absent,
        version: "0.7.0",
        own_file: Some(installed),
        installed_file: Some(installed),
        is_own_file: &|path| path == installed,
        is_running: &|_, _| false,
    });

    let runs = match &decided {
        Ok(Decision::Start(Target::Version { choice, why })) => match why {
            Why::Call {
                chosen_by: ChoiceSource::Flag,
                typed,
            } => {
                assert_eq!(Some(typed), case.flag.as_ref(), "{name}");
                "flag"
            }
            Why::Call {
                chosen_by: ChoiceSource::Variable,
                typed,
            } => {
                assert_eq!(Some(typed), case.variable.as_ref(), "{name}");
                "variable"
            }
            Why::Locked { version, .. } => {
                assert_eq!(*choice, OcxVersionSpec::Digest(locked.clone()), "{name}");
                assert_eq!(Some(version), case.lock.as_ref(), "{name}");
                "lock"
            }
            other => panic!("{name}: {other:?}"),
        },
        _ => "installed",
    };
    assert_eq!(runs, case.runs, "{name}");
    checked.who_runs += 1;

    let Some(code) = case.exit_code else { return };
    match decided {
        Err(error) => {
            assert_eq!(classify_error(&error) as u8, code, "{name}: {error}");
            checked.refused_before_a_start += 1;
        }
        // The status is the started program's own, and the file records a stand-in that exits 0.
        Ok(Decision::Start(_)) => {
            assert_eq!(code, 0, "{name}");
            checked.started += 1;
        }
        Ok(Decision::Run(_)) => {
            let line = std::iter::once(OsString::from("ocx")).chain(case.forwarded.iter().map(|text| text.0.clone()));
            // `--help` is an `Err` of the parser too, with status 0.
            let parsed = ocx::app::command().try_get_matches_from(line);
            if parsed.is_err_and(|error| error.exit_code() != 0) {
                assert_eq!(code, ExitCode::UsageError as u8, "{name}");
                checked.refused_by_the_parser += 1;
            } else {
                assert_eq!(code, 0, "{name}");
                checked.run_here += 1;
            }
        }
    }
}

/// `questions.json`; its `about` object says what each field means.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Questions {
    #[expect(dead_code, reason = "prose for the readers of the file")]
    about: serde_json::Value,
    update: Update,
    environment: Environment,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    tag: String,
    digest: String,
    line: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Environment {
    project_file: PathBuf,
    questions: Vec<Question>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    groups: Vec<String>,
    line: Vec<String>,
}

/// The lines one OCX gives another: this build makes exactly these, and accepts them.
fn read_questions(text: &str) {
    let file: Questions = serde_json::from_str(text).expect("questions.json has the recorded shape");
    let accepted = |line: &[String]| {
        let argv = std::iter::once("ocx").chain(line.iter().map(String::as_str));
        if let Err(error) = ocx::app::command().try_get_matches_from(argv) {
            panic!("{line:?}: {error}");
        }
    };

    let digest = Digest::try_from(file.update.digest.as_str()).expect("a digest");
    assert_eq!(handoff_argv(&file.update.tag, &digest).as_slice(), file.update.line);
    accepted(&file.update.line);

    let environment = &file.environment;
    let group_counts: Vec<_> = environment
        .questions
        .iter()
        .map(|question| question.groups.len())
        .collect();
    assert_eq!(group_counts, [0, 1, 2]);
    for question in &environment.questions {
        let expected: Vec<OsString> = question.line.iter().map(OsString::from).collect();
        assert_eq!(
            environment_question(&environment.project_file, &question.groups),
            expected
        );
        accepted(&question.line);
    }
}

/// `marker.json`; its `about` object says what each field means.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkerFixture {
    #[expect(dead_code, reason = "prose for the readers of the file")]
    about: serde_json::Value,
    variable: String,
    markers: Vec<MarkerCase>,
    unreadable: Vec<String>,
    installed_variable: String,
    depth: Depth,
    launcher_lines: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkerCase {
    value: String,
    starter: String,
    state: String,
    choice: Option<String>,
    program: OsText,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Depth {
    variable: String,
    limit: u32,
}

fn read_marker(text: &str) {
    let file: MarkerFixture = serde_json::from_str(text).expect("marker.json has the recorded shape");
    assert_eq!(file.variable, ocx_env::__OCX_HANDOVER.name);
    assert_eq!(file.installed_variable, ocx_env::__OCX_INSTALLED.name);
    assert_eq!(file.depth.variable, ocx_env::__OCX_LAUNCHER_DEPTH.name);

    assert_eq!(file.markers.len(), 4, "one marker for each state");
    for case in &file.markers {
        let value = &case.value;
        let MarkerRead::Marker(marker) = MarkerRead::parse(Some(OsStr::new(value))) else {
            panic!("not read: {value:?}");
        };
        assert_eq!(marker.starter, case.starter, "{value:?}");
        assert_eq!(marker.state.as_str(), case.state, "{value:?}");
        assert_eq!(marker.choice.map(|choice| choice.to_string()), case.choice, "{value:?}");
        assert_eq!(marker.program, case.program.0, "{value:?}");
    }
    assert!(!file.unreadable.is_empty());
    for value in &file.unreadable {
        assert_eq!(
            MarkerRead::parse(Some(OsStr::new(value))),
            MarkerRead::Unreadable,
            "{value:?}"
        );
    }

    let below = (file.depth.limit - 1).to_string();
    let at = file.depth.limit.to_string();
    assert_eq!(next_depth(Some(OsStr::new(&below))), Ok(file.depth.limit));
    assert_eq!(
        next_depth(Some(OsStr::new(&at))),
        Err(DepthError::AtLimit(file.depth.limit))
    );

    assert_eq!(file.launcher_lines.len(), 4);
    for line in &file.launcher_lines {
        let argv = std::iter::once("ocx").chain(line.iter().map(String::as_str));
        if let Err(error) = ocx::app::command().try_get_matches_from(argv) {
            panic!("{line:?}: {error}");
        }
    }
}

/// `version.json`; its `about` object says what each field means.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionFixture {
    #[expect(dead_code, reason = "prose for the readers of the file")]
    about: serde_json::Value,
    query: Vec<String>,
    #[cfg_attr(not(unix), expect(dead_code, reason = "the stand-in that answers is a shell script"))]
    answers: Vec<Answer>,
    record: Record,
    program: ProgramPaths,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(not(unix), expect(dead_code, reason = "the stand-in that answers is a shell script"))]
struct Answer {
    output: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    text: String,
    leaf: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgramPaths {
    unix: String,
    windows: String,
}

/// The record and the program's place in its package, read through the lookup that a later call uses.
fn read_version(text: &str) {
    let file: VersionFixture = serde_json::from_str(text).expect("version.json has the recorded shape");
    let argv = std::iter::once("ocx").chain(file.query.iter().map(String::as_str));
    ocx::app::command()
        .try_get_matches_from(argv)
        .expect("this build answers the query");

    let home = tempfile::tempdir().expect("a directory");
    let files = FileStructure::with_root(home.path().to_owned());
    let digest = Digest::Sha256("c".repeat(64));
    let platform = Platform::host_or_any().segments().join("-");
    let record = files.state.ocx_version_record(&digest, &platform);
    std::fs::create_dir_all(record.parent().expect("a directory")).expect("the record directory");
    std::fs::write(&record, &file.record.text).expect("the record");
    let leaf = Digest::try_from(file.record.leaf.as_str()).expect("a digest");
    let pinned = PinnedPackageRef::try_from(ocx_oci::ocx_cli_identifier().clone_with_digest(leaf.clone()))
        .expect("pinned by digest");
    let relative = if cfg!(windows) {
        &file.program.windows
    } else {
        &file.program.unix
    };
    let program = files.packages.content(&pinned).join(relative);
    std::fs::create_dir_all(program.parent().expect("a directory")).expect("the package");
    std::fs::write(&program, "").expect("the program");

    let known = known_ocx(&files, &digest, None)
        .expect("the record is read")
        .expect("the version is known");
    assert_eq!((known.leaf, known.version), (leaf, file.record.version.clone()));
    assert!(
        same_file(&known.program, &program).expect("both exist"),
        "{}",
        known.program.display()
    );

    #[cfg(unix)]
    read_answers(&file.query, &file.answers);
}

/// Each recorded output, printed by a stand-in that accepts exactly the recorded query.
#[cfg(unix)]
fn read_answers(query: &[String], answers: &[Answer]) {
    use std::os::unix::fs::PermissionsExt as _;

    assert!(!answers.is_empty());
    let directory = tempfile::tempdir().expect("a directory");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    for (index, answer) in answers.iter().enumerate() {
        let program = directory.path().join(format!("ocx{index}"));
        let output = directory.path().join(format!("answer{index}"));
        std::fs::write(&output, &answer.output).expect("the answer");
        let script = format!(
            "#!/bin/sh\n[ \"$*\" = \"{}\" ] || exit 9\nexec /bin/cat '{}'\n",
            query.join(" "),
            output.display()
        );
        std::fs::write(&program, script).expect("the stand-in");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("executable");
        let version = runtime
            .block_on(query_ocx_version(
                &program,
                directory.path(),
                Vec::new(),
                Duration::from_secs(30),
            ))
            .unwrap_or_else(|error| panic!("{}: {error}", answer.output));
        assert_eq!(version, answer.version, "{}", answer.output);
    }
}
