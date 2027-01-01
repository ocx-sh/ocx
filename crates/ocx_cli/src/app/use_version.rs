// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Which OCX version runs a command line.
//!
//! [`decide`] reads nothing: the caller hands it every fact, so the whole table is tested in one process.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use ocx_config::terminal::escape_for_terminal;
use ocx_oci::{Digest, OcxVersionSpec};
use ocx_package_manager::launch::handover::{Marker, MarkerRead, MarkerState};
use ocx_package_manager::tasks::use_version::ChoiceSource;
use ocx_project::error::{ProjectError, ProjectErrorKind};
use ocx_project::{DamagedFile, Found, LockedSelf};

use crate::app::pre_read::{CallChoice, PreRead, PreReadError};

/// The step ahead of the full parse: gather the facts, [`decide`], and hand over to the OCX that has to run.
pub mod choose;

/// The value that chooses the installed OCX.
const INSTALLED: &str = "none";
const VARIABLE: &str = ocx_env::OCX_USE_VERSION.name;

/// What this process does with its command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// It runs the command itself.
    Run(Running),
    /// Another OCX has to run it. A [`Target::Version`] can still turn out to be this file once it is found.
    Start(Target),
}

/// Why this process runs the command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Running {
    /// Nothing chose a version.
    #[default]
    Unchosen,
    /// `--use-version` or `OCX_USE_VERSION` chose it, `none` included.
    Call {
        /// The `OCX_USE_VERSION` of every program it starts.
        passed_on: OsString,
    },
    /// The project chose it; `Some` when the text of `use-version` was resolved for this command line,
    /// which `ocx lock` then records and `ocx update` does not resolve again.
    Project(Option<Resolved>),
    /// The installed OCX, chosen by `self` or `--global`; `OCX_USE_VERSION` stays as it is.
    Installed,
}

/// The declared text resolved just now, and the version that resolution runs as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// With the image index digest.
    pub choice: OcxVersionSpec,
    pub version: String,
}

/// The OCX to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The installed OCX.
    Installed {
        program: PathBuf,
        /// What chose it with `none`, so the handover sets `OCX_USE_VERSION=none`; `None` for `self` and
        /// `--global`, which leave the variable as it is.
        chosen_by: Option<ChoiceSource>,
    },
    /// A version still to be found and installed.
    Version { choice: OcxVersionSpec, why: Why },
}

/// What chose the version of a [`Target::Version`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// `--use-version` or `OCX_USE_VERSION`.
    Call {
        /// [`ChoiceSource::Flag`] or [`ChoiceSource::Variable`].
        chosen_by: ChoiceSource,
        /// The value as typed, which `OCX_USE_VERSION` keeps when it already holds a digest.
        typed: String,
    },
    /// A `[self]` that belongs to `use-version`.
    Locked {
        lock: PathBuf,
        declared: String,
        /// `[self] version`, which the lower limit and the mismatch check read.
        version: String,
    },
    /// `[self]` does not belong to `use-version`, so the declared text is looked up.
    Resolved { manifest: PathBuf },
}

impl Why {
    /// What every message about the chosen version names.
    fn source(&self) -> ChoiceSource {
        match self {
            Self::Call { chosen_by, .. } => chosen_by.clone(),
            Self::Locked { lock, .. } => ChoiceSource::File(lock.clone()),
            Self::Resolved { manifest } => ChoiceSource::File(manifest.clone()),
        }
    }
}

/// The project files as far as the choice reads them.
#[derive(Debug, Clone, PartialEq)]
pub enum ProjectFiles {
    /// No project, or none is wanted.
    Absent,
    /// A file is there but cannot be opened: no choice, and the command reports the error itself.
    Unreadable { path: PathBuf },
    Readable {
        /// Path of `ocx.toml`.
        manifest: PathBuf,
        /// `manifest` is `$OCX_HOME/ocx.toml`, where `use-version` is refused.
        is_global_manifest: bool,
        /// [`ocx_project::use_version::declared_text`] of `manifest`.
        declared: Found<String>,
        /// Path of `ocx.lock`, whether it exists or not.
        lock: PathBuf,
        /// [`ocx_project::use_version::locked_self`] of `lock`; [`Found::Absent`] without the file.
        locked: Found<LockedSelf>,
    },
}

/// Everything [`decide`] may know.
pub struct Inputs<'a> {
    pub arguments: &'a Result<PreRead, PreReadError>,
    /// `OCX_USE_VERSION` as it is set.
    pub variable: Option<&'a OsStr>,
    pub project: &'a ProjectFiles,
    pub marker: &'a MarkerRead,
    /// Version of the running OCX.
    pub version: &'a str,
    /// The running file; `None` when it is unknown or cannot be examined.
    pub own_file: Option<&'a Path>,
    /// The installed OCX as this process sees it; `None` when no file is known.
    pub installed_file: Option<&'a Path>,
    /// Whether a path, [`Marker::program`](ocx_package_manager::launch::handover::Marker::program) or
    /// [`Self::installed_file`], is the running file, compared by file identity.
    pub is_own_file: &'a dyn Fn(&Path) -> bool,
    /// Whether the running OCX already is this version, without any lookup: the file of its package,
    /// or, for a copy outside the store and a choice without a typed digest, the same version number.
    pub is_running: &'a dyn Fn(&OcxVersionSpec, &Why) -> bool,
}

/// Decides which OCX runs the command line.
///
/// # Errors
///
/// [`DecisionError`] for a bad or misplaced choice, or a project file too damaged to choose from.
pub fn decide(inputs: &Inputs<'_>) -> Result<Decision, DecisionError> {
    // The marker comes first: a started version never chooses again, or two versions could hand over to
    // each other without end.
    match inputs.marker {
        MarkerRead::Absent => {}
        MarkerRead::Unreadable => return Ok(Decision::Run(Running::Unchosen)),
        MarkerRead::Marker(marker) => {
            // A marker for another file leaked through an OCX that does not know it: a new command line.
            if inputs.own_file.is_none() || (inputs.is_own_file)(Path::new(&marker.program)) {
                return Ok(Decision::Run(inputs.started(marker)));
            }
        }
    }

    let arguments = inputs.arguments.as_ref().map_err(Clone::clone)?;
    let flag = arguments.use_version.as_ref();
    let is_self = arguments.command_word.as_deref() == Some(OsStr::new("self"));
    if is_self || arguments.global {
        if let Some(CallChoice::Version(_, typed)) = flag {
            let version = typed.clone();
            return Err(if is_self {
                DecisionError::VersionBesideSelf { version }
            } else {
                DecisionError::VersionBesideGlobal { version }
            });
        }
        // The variable is not even checked here, so a wrong value never blocks `ocx self update`.
        return Ok(inputs.installed(flag.map(|_| ChoiceSource::Flag)));
    }

    let call = match flag {
        Some(choice) => Some((ChoiceSource::Flag, choice.clone())),
        None => match inputs.variable.filter(|value| !value.is_empty()) {
            Some(value) => Some((ChoiceSource::Variable, variable_choice(value)?)),
            None => None,
        },
    };
    match call {
        Some((chosen_by, CallChoice::Installed)) => Ok(inputs.installed(Some(chosen_by))),
        Some((chosen_by, CallChoice::Version(choice, typed))) => {
            Ok(inputs.chosen(choice, Why::Call { chosen_by, typed }))
        }
        // A launcher names its package itself; the project says nothing about it.
        None if arguments.command_word.as_deref() == Some(OsStr::new("launcher")) => {
            Ok(Decision::Run(Running::Unchosen))
        }
        None => inputs.project_choice(),
    }
}

/// What a command that writes `ocx.lock` puts into `[self]`.
#[derive(Debug, Clone, PartialEq)]
pub enum SelfEntry {
    /// No `use-version`, so no `[self]`.
    Absent,
    /// The table of the lock, fields this version does not know included.
    Keep(LockedSelf),
    /// A new table with the version and digest of the running OCX.
    Running(LockedSelf),
    /// The key has to be looked up.
    Ask,
}

/// Decides what goes into `[self]`.
///
/// `key` is the text of `use-version` read under the lock on the project files, `running` the
/// [`Resolved`] of this process, and `leads_here` whether the record of a digest leads to the
/// running file. `moves_ocx` is set when the command is asked to move OCX.
pub fn self_entry(
    key: Option<&str>,
    locked: Option<&LockedSelf>,
    running: Option<&Resolved>,
    leads_here: &dyn Fn(&Digest) -> bool,
    moves_ocx: bool,
) -> SelfEntry {
    let Some(key) = key else {
        return SelfEntry::Absent;
    };
    // A text that is no version: looking it up reports why.
    let Ok(spec) = declared_spec(key) else {
        return SelfEntry::Ask;
    };
    if !moves_ocx && let Some(locked) = locked.filter(|locked| belongs(locked, key, &spec)) {
        return SelfEntry::Keep(locked.clone());
    }
    running
        .and_then(|running| {
            let digest = running.choice.digest()?;
            // The key may have been edited since the lookup: a new text never gets the digest of the old one.
            let for_this_key = match spec.digest() {
                Some(declared) => declared == digest,
                None => running.choice.tag() == spec.tag(),
            };
            (for_this_key && leads_here(digest)).then(|| {
                let entry = LockedSelf {
                    declared: key.to_owned(),
                    version: running.version.clone(),
                    digest: digest.clone(),
                    other: Default::default(),
                };
                // Fields of a later OCX describe this very version, so they stay when it does.
                let same = |locked: &&LockedSelf| {
                    (&locked.declared, &locked.version, &locked.digest) == (&entry.declared, &entry.version, digest)
                };
                SelfEntry::Running(locked.filter(same).cloned().unwrap_or(entry))
            })
        })
        .unwrap_or(SelfEntry::Ask)
}

impl Inputs<'_> {
    /// The facts of a process that the marker names.
    fn started(&self, marker: &Marker) -> Running {
        match marker.state {
            // The starter set the variable to the text of the call choice; the marker is the fallback.
            MarkerState::Call => self
                .variable
                .filter(|value| !value.is_empty())
                .map(OsStr::to_owned)
                .or_else(|| marker.choice.as_ref().map(|choice| choice.to_string().into()))
                .map_or(Running::Unchosen, |passed_on| Running::Call { passed_on }),
            MarkerState::Locked => Running::Project(None),
            MarkerState::Resolved => Running::Project(self.resolved(marker.choice.clone())),
            MarkerState::Installed => Running::Installed,
        }
    }

    fn resolved(&self, choice: Option<OcxVersionSpec>) -> Option<Resolved> {
        // Without a digest nothing was looked up, so there is nothing to record.
        choice.filter(OcxVersionSpec::is_pinned_digest).map(|choice| Resolved {
            choice,
            version: self.version.to_owned(),
        })
    }

    /// The installed OCX: a handover to it, unless it is this file or no file of it is known.
    fn installed(&self, chosen_by: Option<ChoiceSource>) -> Decision {
        match self.installed_file {
            Some(program) if !(self.is_own_file)(program) => Decision::Start(Target::Installed {
                program: program.to_owned(),
                chosen_by,
            }),
            _ => Decision::Run(match chosen_by {
                Some(_) => Running::Call {
                    passed_on: INSTALLED.into(),
                },
                None => Running::Installed,
            }),
        }
    }

    /// A chosen version: a handover to it, unless it is the running OCX.
    fn chosen(&self, choice: OcxVersionSpec, why: Why) -> Decision {
        if !(self.is_running)(&choice, &why) {
            return Decision::Start(Target::Version { choice, why });
        }
        Decision::Run(match why {
            Why::Call { typed, .. } => Running::Call {
                passed_on: typed.into(),
            },
            Why::Locked { .. } => Running::Project(None),
            Why::Resolved { .. } => Running::Project(self.resolved(Some(choice))),
        })
    }

    fn project_choice(&self) -> Result<Decision, DecisionError> {
        let unchosen = Ok(Decision::Run(Running::Unchosen));
        let ProjectFiles::Readable {
            manifest,
            is_global_manifest,
            declared,
            lock,
            locked,
        } = self.project
        else {
            return unchosen;
        };
        let text = match declared {
            Found::Absent => return unchosen,
            Found::Damaged(damage) => return Err(unreadable(manifest, damage)),
            _ if *is_global_manifest => {
                return Err(invalid(
                    manifest,
                    "the global ocx.toml cannot have it; remove it and run \"ocx self update\"",
                ));
            }
            Found::Malformed => return Err(invalid(manifest, "the value is not a string")),
            Found::Value(text) => text,
        };
        let locked = match locked {
            Found::Damaged(damage) => return Err(unreadable(lock, damage)),
            Found::Value(locked) => Some(locked),
            Found::Absent | Found::Malformed => None,
        };
        let spec = declared_spec(text);
        let fits = |locked: &&LockedSelf| match &spec {
            Ok(spec) => belongs(locked, text, spec),
            // Maybe a form of a later OCX, which wrote the lock for it and so says which version it means.
            Err(_) => !text.is_empty() && text != INSTALLED && locked.declared == *text,
        };
        if let Some(locked) = locked.filter(fits) {
            return Ok(self.chosen(
                OcxVersionSpec::Digest(locked.digest.clone()),
                Why::Locked {
                    lock: lock.clone(),
                    declared: text.clone(),
                    version: locked.version.clone(),
                },
            ));
        }
        // No usable entry for this text: the text itself is looked up.
        let spec = spec.map_err(|reason| invalid(manifest, reason))?;
        Ok(self.chosen(
            spec,
            Why::Resolved {
                manifest: manifest.clone(),
            },
        ))
    }
}

/// The value of a set `OCX_USE_VERSION`.
fn variable_choice(value: &OsStr) -> Result<CallChoice, ocx_env::InvalidEnv> {
    let invalid = || ocx_env::InvalidEnv {
        key: VARIABLE.to_owned(),
    };
    let text = value.to_str().ok_or_else(invalid)?;
    if text == INSTALLED {
        return Ok(CallChoice::Installed);
    }
    let choice = text.parse().map_err(|_| invalid())?;
    Ok(CallChoice::Version(choice, text.to_owned()))
}

/// The text of `use-version` as a version.
fn declared_spec(text: &str) -> Result<OcxVersionSpec, String> {
    // A legal tag for the parser, so it is refused by name.
    if text == INSTALLED {
        return Err("\"none\" is a value of --use-version and OCX_USE_VERSION, not a version".to_owned());
    }
    text.parse()
        .map_err(|error: ocx_oci::OcxVersionSpecError| error.to_string())
}

/// Whether `[self]` was written for this text of `use-version`.
fn belongs(locked: &LockedSelf, text: &str, spec: &OcxVersionSpec) -> bool {
    // A digest in the text wins: a lock never points to another one.
    locked.declared == text && spec.digest().is_none_or(|digest| *digest == locked.digest)
}

fn invalid(manifest: &Path, reason: impl Into<String>) -> DecisionError {
    project_error(manifest, ProjectErrorKind::UseVersionInvalid { reason: reason.into() })
}

fn unreadable(file: &Path, damage: &DamagedFile) -> DecisionError {
    let kind = ProjectErrorKind::UseVersionUnreadable {
        line: damage.line,
        reason: damage.reason.clone(),
    };
    project_error(file, kind)
}

fn project_error(file: &Path, kind: ProjectErrorKind) -> DecisionError {
    DecisionError::Project(ProjectError::new(file, kind).into())
}

/// No OCX version can be chosen for this command line.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum DecisionError {
    #[error(transparent)]
    #[exit(delegate)]
    Arguments(#[from] PreReadError),

    /// `OCX_USE_VERSION` is none of the version forms.
    #[error(transparent)]
    #[exit(delegate)]
    Variable(#[from] ocx_env::InvalidEnv),

    /// `use-version` or `[self]` cannot be chosen from; the error names the file.
    #[error(transparent)]
    #[exit(delegate)]
    Project(#[from] ocx_project::Error),

    /// `version` is the typed value of `--use-version`.
    #[error(
        "--use-version {} cannot choose a version for \"ocx self\"; it always runs the installed OCX",
        escape_for_terminal(version)
    )]
    #[exit(
        UsageError,
        slug = "use_version_not_applicable",
        summary = "A version was chosen for a command that always runs the installed OCX"
    )]
    VersionBesideSelf { version: String },

    /// `version` is the typed value of `--use-version`.
    #[error(
        "--use-version {} cannot choose a version beside --global; the global toolchain uses the installed OCX",
        escape_for_terminal(version)
    )]
    #[exit(
        UsageError,
        slug = "use_version_not_applicable",
        summary = "A version was chosen for a command that always runs the installed OCX"
    )]
    VersionBesideGlobal { version: String },

    #[error("--self does not apply to the global toolchain; use \"ocx self update\"")]
    #[exit(
        UsageError,
        slug = "use_version_not_applicable",
        summary = "A version was chosen for a command that always runs the installed OCX"
    )]
    UpdateSelfGlobal,

    /// `--self` of `ocx update` or `ocx upgrade` in a project without the key.
    #[error(
        "{}: --self needs use-version, which is not declared; add it above the first table",
        escape_for_terminal(&manifest.to_string_lossy())
    )]
    #[exit(
        UsageError,
        slug = "use_version_not_declared",
        summary = "--self was given in a project without use-version"
    )]
    NotDeclared { manifest: PathBuf },

    /// A version was named, and there is no place to keep it.
    #[error("no home directory for the OCX version that {chosen_by} names; set OCX_HOME; {}", chosen_by.way_out())]
    #[exit(
        ConfigError,
        slug = "use_version_no_home",
        summary = "An OCX version was named, but no home directory is known"
    )]
    NoHome { chosen_by: ChoiceSource },
}

#[cfg(test)]
mod tests {
    use ocx_package_manager::tasks::use_version::{Ceiling, UseVersionError, UseVersionErrorKind};

    use super::*;
    use crate::exit::classify_error;

    /// The two builds of the tests; `A` is 0.8.3, `B` is 0.9.1.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Build {
        A,
        B,
    }

    impl Build {
        fn version(self) -> &'static str {
            match self {
                Self::A => "0.8.3",
                Self::B => "0.9.1",
            }
        }

        fn path(self) -> &'static Path {
            Path::new(match self {
                Self::A => "/home/.ocx/packages/a/content/bin/ocx",
                Self::B => "/home/.ocx/packages/b/content/bin/ocx",
            })
        }

        fn digest(self) -> Digest {
            Digest::Sha256(
                match self {
                    Self::A => "a",
                    Self::B => "b",
                }
                .repeat(64),
            )
        }

        fn of(choice: &OcxVersionSpec) -> Option<Self> {
            [Self::A, Self::B].into_iter().find(|build| match choice.digest() {
                Some(digest) => *digest == build.digest(),
                None => choice.tag() == Some(build.version()),
            })
        }
    }

    const MANIFEST: &str = "/work/app/ocx.toml";
    const LOCK: &str = "/work/app/ocx.lock";

    /// A project whose `use-version` is `declared` and whose lock is `locked`.
    fn project_with(declared: Found<String>, locked: Found<LockedSelf>) -> ProjectFiles {
        ProjectFiles::Readable {
            manifest: MANIFEST.into(),
            is_global_manifest: false,
            declared,
            lock: LOCK.into(),
            locked,
        }
    }

    fn lock_entry(declared: &str, build: Build) -> LockedSelf {
        LockedSelf {
            declared: declared.to_owned(),
            version: build.version().to_owned(),
            digest: build.digest(),
            other: Default::default(),
        }
    }

    fn locked_to(build: Build) -> ProjectFiles {
        project_with(
            Found::Value(build.version().to_owned()),
            Found::Value(lock_entry(build.version(), build)),
        )
    }

    fn typed(value: &str) -> CallChoice {
        if value == "none" {
            CallChoice::Installed
        } else {
            CallChoice::Version(value.parse().expect("a version value"), value.to_owned())
        }
    }

    fn line(word: Option<&str>) -> PreRead {
        PreRead {
            command_word: word.map(OsString::from),
            ..PreRead::default()
        }
    }

    fn marker(state: MarkerState, choice: Option<OcxVersionSpec>, program: &Path) -> MarkerRead {
        MarkerRead::Marker(Marker {
            starter: "0.9.1".to_owned(),
            state,
            choice,
            program: program.as_os_str().to_owned(),
        })
    }

    fn pinned(build: Build) -> OcxVersionSpec {
        OcxVersionSpec::Digest(build.digest())
    }

    /// One OCX process: the facts [`decide`] gets.
    struct Process {
        arguments: Result<PreRead, PreReadError>,
        variable: Option<OsString>,
        project: ProjectFiles,
        marker: MarkerRead,
        own: Build,
        own_file_known: bool,
        installed: Option<Build>,
    }

    impl Process {
        fn new(own: Build) -> Self {
            Self {
                arguments: Ok(line(Some("pull"))),
                variable: None,
                project: ProjectFiles::Absent,
                marker: MarkerRead::Absent,
                own,
                own_file_known: true,
                installed: Some(own),
            }
        }

        fn decide(&self) -> Result<Decision, DecisionError> {
            let is_own_file = |path: &Path| path == self.own.path();
            let is_running = |choice: &OcxVersionSpec, _: &Why| Build::of(choice) == Some(self.own);
            decide(&Inputs {
                arguments: &self.arguments,
                variable: self.variable.as_deref(),
                project: &self.project,
                marker: &self.marker,
                version: self.own.version(),
                own_file: self.own_file_known.then(|| self.own.path()),
                installed_file: self.installed.map(Build::path),
                is_own_file: &is_own_file,
                is_running: &is_running,
            })
        }

        fn run(&self) -> Decision {
            self.decide().expect("a decision")
        }
    }

    fn call(passed_on: &str) -> Decision {
        Decision::Run(Running::Call {
            passed_on: passed_on.into(),
        })
    }

    fn start_call(build: Build, chosen_by: ChoiceSource) -> Decision {
        Decision::Start(Target::Version {
            choice: OcxVersionSpec::Tag(build.version().to_owned()),
            why: Why::Call {
                chosen_by,
                typed: build.version().to_owned(),
            },
        })
    }

    fn start_locked(build: Build) -> Decision {
        Decision::Start(Target::Version {
            choice: pinned(build),
            why: Why::Locked {
                lock: LOCK.into(),
                declared: build.version().to_owned(),
                version: build.version().to_owned(),
            },
        })
    }

    fn start_installed(build: Build, chosen_by: Option<ChoiceSource>) -> Decision {
        Decision::Start(Target::Installed {
            program: build.path().to_owned(),
            chosen_by,
        })
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Flag {
        Absent,
        A,
        B,
        NoVersion,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Variable {
        Absent,
        Empty,
        A,
        B,
        NoVersion,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Project {
        None,
        A,
        B,
    }

    /// Which version a row of the table names.
    #[derive(Debug, Clone, Copy)]
    enum Named {
        Flag,
        Variable,
        InstalledByNone,
        Installed,
        Project,
    }

    struct Row {
        flags: &'static [Flag],
        variables: &'static [Variable],
        projects: &'static [Project],
        named: Named,
        cases: usize,
    }

    const ANY_VARIABLE: &[Variable] = &[
        Variable::Absent,
        Variable::Empty,
        Variable::A,
        Variable::B,
        Variable::NoVersion,
    ];
    const UNSET: &[Variable] = &[Variable::Absent, Variable::Empty];
    const ANY_PROJECT: &[Project] = &[Project::None, Project::A, Project::B];

    /// The rows do not overlap, so their order says nothing about which source wins.
    const ROWS: [Row; 6] = [
        Row {
            flags: &[Flag::A, Flag::B],
            variables: ANY_VARIABLE,
            projects: ANY_PROJECT,
            named: Named::Flag,
            cases: 60,
        },
        Row {
            flags: &[Flag::NoVersion],
            variables: ANY_VARIABLE,
            projects: ANY_PROJECT,
            named: Named::InstalledByNone,
            cases: 30,
        },
        Row {
            flags: &[Flag::Absent],
            variables: &[Variable::A, Variable::B],
            projects: ANY_PROJECT,
            named: Named::Variable,
            cases: 12,
        },
        Row {
            flags: &[Flag::Absent],
            variables: &[Variable::NoVersion],
            projects: ANY_PROJECT,
            named: Named::InstalledByNone,
            cases: 6,
        },
        Row {
            flags: &[Flag::Absent],
            variables: UNSET,
            projects: &[Project::None],
            named: Named::Installed,
            cases: 4,
        },
        Row {
            flags: &[Flag::Absent],
            variables: UNSET,
            projects: &[Project::A, Project::B],
            named: Named::Project,
            cases: 8,
        },
    ];

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Word {
        Ordinary,
        Bare,
        Launcher,
        OwnSelf,
        Global,
    }

    #[test]
    fn decide_matches_the_table() {
        let flags = [Flag::Absent, Flag::A, Flag::B, Flag::NoVersion];
        let words = [Word::Ordinary, Word::Bare, Word::Launcher, Word::OwnSelf, Word::Global];
        let mut per_row = [0; 6];
        let mut handovers = [0; 2];
        let mut cases = 0;

        for flag in flags {
            for &variable in ANY_VARIABLE {
                for &project in ANY_PROJECT {
                    for installed in [Build::A, Build::B] {
                        let matching: Vec<_> = (0..ROWS.len())
                            .filter(|&index| {
                                let row = &ROWS[index];
                                row.flags.contains(&flag)
                                    && row.variables.contains(&variable)
                                    && row.projects.contains(&project)
                            })
                            .collect();
                        assert_eq!(matching.len(), 1, "{flag:?} {variable:?} {project:?}");
                        let row = matching[0];
                        per_row[row] += 1;

                        for word in words {
                            let mut process = Process::new(installed);
                            let mut read = line(match word {
                                Word::Ordinary | Word::Global => Some("pull"),
                                Word::Bare => None,
                                Word::Launcher => Some("launcher"),
                                Word::OwnSelf => Some("self"),
                            });
                            read.global = word == Word::Global;
                            read.use_version = match flag {
                                Flag::Absent => None,
                                Flag::A => Some(typed("0.8.3")),
                                Flag::B => Some(typed("0.9.1")),
                                Flag::NoVersion => Some(typed("none")),
                            };
                            process.arguments = Ok(read);
                            process.variable = match variable {
                                Variable::Absent => None,
                                Variable::Empty => Some("".into()),
                                Variable::A => Some("0.8.3".into()),
                                Variable::B => Some("0.9.1".into()),
                                Variable::NoVersion => Some("none".into()),
                            };
                            process.project = match project {
                                Project::None => ProjectFiles::Absent,
                                Project::A => locked_to(Build::A),
                                Project::B => locked_to(Build::B),
                            };

                            let named_by_flag = match flag {
                                Flag::A => Some(Build::A),
                                Flag::B => Some(Build::B),
                                Flag::Absent | Flag::NoVersion => None,
                            };
                            let expected = match word {
                                Word::OwnSelf | Word::Global => match named_by_flag {
                                    Some(_) => None,
                                    None if flag == Flag::NoVersion => Some(call("none")),
                                    None => Some(Decision::Run(Running::Installed)),
                                },
                                _ => Some(match ROWS[row].named {
                                    Named::Flag | Named::Variable => {
                                        let (build, chosen_by) = match ROWS[row].named {
                                            Named::Flag => (named_by_flag.expect("a flag row"), ChoiceSource::Flag),
                                            _ if variable == Variable::A => (Build::A, ChoiceSource::Variable),
                                            _ => (Build::B, ChoiceSource::Variable),
                                        };
                                        if build == installed {
                                            call(build.version())
                                        } else {
                                            start_call(build, chosen_by)
                                        }
                                    }
                                    Named::InstalledByNone => call("none"),
                                    Named::Installed => Decision::Run(Running::Unchosen),
                                    Named::Project if word == Word::Launcher => Decision::Run(Running::Unchosen),
                                    Named::Project => {
                                        let build = if project == Project::A { Build::A } else { Build::B };
                                        if build == installed {
                                            Decision::Run(Running::Project(None))
                                        } else {
                                            start_locked(build)
                                        }
                                    }
                                }),
                            };

                            let case = format!("{flag:?} {variable:?} {project:?} {installed:?} {word:?}");
                            let actual = process.decide();
                            match &expected {
                                Some(expected) => assert_eq!(actual.as_ref().expect(&case), expected, "{case}"),
                                None => {
                                    let error = actual.as_ref().expect_err(&case);
                                    assert!(
                                        match word {
                                            Word::OwnSelf => matches!(error, DecisionError::VersionBesideSelf { .. }),
                                            _ => matches!(error, DecisionError::VersionBesideGlobal { .. }),
                                        },
                                        "{case}: {error:?}"
                                    );
                                }
                            }
                            if word == Word::Ordinary {
                                handovers[usize::from(matches!(actual, Ok(Decision::Start(_))))] += 1;
                            }

                            // A marker for another file changes nothing; an unreadable one ends the choosing.
                            process.marker =
                                marker(MarkerState::Call, Some(pinned(Build::A)), Path::new("/leaked/ocx"));
                            assert_eq!(process.decide().ok(), expected, "{case}, leaked marker");
                            process.marker = MarkerRead::Unreadable;
                            assert_eq!(
                                process.decide().ok(),
                                Some(Decision::Run(Running::Unchosen)),
                                "{case}, unreadable marker"
                            );
                            cases += 1;
                        }
                    }
                }
            }
        }

        assert_eq!(per_row, ROWS.map(|row| row.cases));
        assert_eq!(handovers, [80, 40], "cases without and with a handover");
        assert_eq!(cases, 120 * 5);
    }

    #[test]
    fn a_started_version_runs_what_its_marker_names() {
        let resolved = OcxVersionSpec::TagAndDigest {
            tag: "0.8.3".to_owned(),
            digest: Build::A.digest(),
        };
        let cases = [
            (MarkerState::Call, Some(resolved.clone()), Some("0.8.3"), call("0.8.3")),
            (MarkerState::Call, Some(resolved.clone()), Some("none"), call("none")),
            (
                MarkerState::Call,
                Some(resolved.clone()),
                None,
                call(&resolved.to_string()),
            ),
            (MarkerState::Call, None, None, Decision::Run(Running::Unchosen)),
            (
                MarkerState::Locked,
                Some(pinned(Build::A)),
                None,
                Decision::Run(Running::Project(None)),
            ),
            (
                MarkerState::Resolved,
                Some(resolved.clone()),
                None,
                Decision::Run(Running::Project(Some(Resolved {
                    choice: resolved.clone(),
                    version: "0.8.3".to_owned(),
                }))),
            ),
            (MarkerState::Resolved, None, None, Decision::Run(Running::Project(None))),
            (
                MarkerState::Installed,
                None,
                Some("0.9.1"),
                Decision::Run(Running::Installed),
            ),
        ];
        for (state, choice, variable, expected) in cases {
            let mut process = Process::new(Build::A);
            process.marker = marker(state, choice, Build::A.path());
            process.variable = variable.map(OsString::from);
            // Nothing else is looked at: these would move to another version or stop the process.
            process.project = locked_to(Build::B);
            process.arguments = Err(PreReadError::Repeated);
            assert_eq!(process.run(), expected, "{state:?} {variable:?}");
        }
    }

    #[test]
    fn a_marker_that_cannot_be_read_stops_every_handover() {
        let mut process = Process::new(Build::A);
        process.marker = MarkerRead::Unreadable;
        process.variable = Some("0.9.1".into());
        process.project = locked_to(Build::B);
        assert_eq!(process.run(), Decision::Run(Running::Unchosen));
    }

    #[test]
    fn a_marker_for_another_file_counts_as_no_marker() {
        // An OCX that does not know the marker passed it on to a tool, which calls the installed OCX.
        let mut process = Process::new(Build::B);
        process.marker = marker(MarkerState::Call, Some(pinned(Build::A)), Build::A.path());
        process.variable = Some("0.8.3".into());
        assert_eq!(process.run(), start_call(Build::A, ChoiceSource::Variable));

        // The same when that old version dropped the variable: the project answers.
        process.variable = None;
        process.project = locked_to(Build::A);
        assert_eq!(process.run(), start_locked(Build::A));
    }

    #[test]
    fn a_process_that_cannot_examine_its_own_file_never_hands_over() {
        for (read, expected) in [
            (MarkerRead::Unreadable, Running::Unchosen),
            (
                marker(MarkerState::Locked, Some(pinned(Build::B)), Build::B.path()),
                Running::Project(None),
            ),
        ] {
            let mut process = Process::new(Build::A);
            process.own_file_known = false;
            process.marker = read;
            process.project = locked_to(Build::B);
            assert_eq!(process.run(), Decision::Run(expected));
        }

        // Without a marker it is a new command line like any other.
        let mut process = Process::new(Build::A);
        process.own_file_known = false;
        process.project = locked_to(Build::B);
        assert_eq!(process.run(), start_locked(Build::B));
    }

    #[test]
    fn the_flag_beats_the_variable_and_the_started_version_stays() {
        let mut first = Process::new(Build::B);
        let mut read = line(Some("pull"));
        read.use_version = Some(typed("0.8.3"));
        first.arguments = Ok(read);
        first.variable = Some("0.9.1".into());
        assert_eq!(first.run(), start_call(Build::A, ChoiceSource::Flag));

        let mut second = Process::new(Build::A);
        second.installed = Some(Build::B);
        second.variable = Some("0.8.3".into());
        second.marker = marker(MarkerState::Call, Some(pinned(Build::A)), Build::A.path());
        assert_eq!(second.run(), call("0.8.3"));
    }

    #[test]
    fn each_new_command_line_takes_the_version_of_its_project() {
        for (running, called_in) in [(Build::B, Build::A), (Build::A, Build::B), (Build::B, Build::A)] {
            let mut process = Process::new(running);
            process.project = locked_to(called_in);
            assert_eq!(process.run(), start_locked(called_in), "{running:?} in {called_in:?}");
        }
    }

    #[test]
    fn a_lock_that_changes_after_the_handover_moves_nothing() {
        let mut process = Process::new(Build::A);
        process.marker = marker(MarkerState::Locked, Some(pinned(Build::A)), Build::A.path());
        process.project = locked_to(Build::B);
        assert_eq!(process.run(), Decision::Run(Running::Project(None)));
    }

    #[test]
    fn a_project_without_the_key_keeps_the_running_version() {
        let mut process = Process::new(Build::A);
        process.installed = Some(Build::B);
        process.project = project_with(Found::Absent, Found::Value(lock_entry("0.9.1", Build::B)));
        assert_eq!(process.run(), Decision::Run(Running::Unchosen));

        process.project = ProjectFiles::Unreadable { path: MANIFEST.into() };
        assert_eq!(process.run(), Decision::Run(Running::Unchosen));
    }

    #[test]
    fn only_the_caller_says_whether_the_running_ocx_is_the_version() {
        // Equal numbers are not enough: two builds can report the same one.
        let spec: OcxVersionSpec = "0.6.8_20261115222333".parse().expect("a tag");
        let why = Why::Call {
            chosen_by: ChoiceSource::Flag,
            typed: "0.6.8_20261115222333".to_owned(),
        };
        let mut read = line(Some("pull"));
        read.use_version = Some(typed("0.6.8_20261115222333"));
        let arguments = Ok(read);
        for (answer, expected) in [
            (
                false,
                Decision::Start(Target::Version {
                    choice: spec.clone(),
                    why: why.clone(),
                }),
            ),
            (true, call("0.6.8_20261115222333")),
        ] {
            let decision = decide(&Inputs {
                arguments: &arguments,
                variable: None,
                project: &ProjectFiles::Absent,
                marker: &MarkerRead::Absent,
                version: "0.6.8",
                own_file: Some(Build::A.path()),
                installed_file: Some(Build::A.path()),
                is_own_file: &|_| true,
                is_running: &|_, _| answer,
            })
            .expect("a decision");
            assert_eq!(decision, expected, "{answer}");
        }
    }

    #[test]
    fn a_lock_that_does_not_belong_to_the_key_resolves_the_text() {
        let with_digest = format!("0.9.1@{}", Build::B.digest());
        let cases = [
            ("0.9.1", Found::Absent),
            ("0.9.1", Found::Malformed),
            ("0.9.1", Found::Value(lock_entry("0.8.3", Build::A))),
            // The text pins another digest than the lock holds.
            (with_digest.as_str(), Found::Value(lock_entry(&with_digest, Build::A))),
        ];
        for (declared, locked) in cases {
            let mut process = Process::new(Build::A);
            process.project = project_with(Found::Value(declared.to_owned()), locked);
            let expected = Decision::Start(Target::Version {
                choice: declared.parse().expect("a version value"),
                why: Why::Resolved {
                    manifest: MANIFEST.into(),
                },
            });
            assert_eq!(process.run(), expected, "{declared}");
        }
    }

    /// A release after this one can add a form of the value; the lock that it wrote says what the text means.
    #[test]
    fn a_text_of_a_later_ocx_starts_the_version_of_a_lock_written_for_it() {
        let decide = |declared: &str, locked| {
            let mut process = Process::new(Build::A);
            process.project = project_with(Found::Value(declared.to_owned()), locked);
            process.decide()
        };
        let started = decide(">=0.9, <2", Found::Value(lock_entry(">=0.9, <2", Build::B))).expect("a decision");
        assert_eq!(
            started,
            Decision::Start(Target::Version {
                choice: pinned(Build::B),
                why: Why::Locked {
                    lock: LOCK.into(),
                    declared: ">=0.9, <2".to_owned(),
                    version: "0.9.1".to_owned(),
                },
            })
        );

        let refused = [
            (">=0.9", Found::Absent),
            (">=0.9", Found::Malformed),
            (">=0.9", Found::Value(lock_entry(">=0.9, <2", Build::B))),
            // Neither is a form that a later OCX can give a meaning.
            ("", Found::Value(lock_entry("", Build::B))),
            ("none", Found::Value(lock_entry("none", Build::B))),
        ];
        for (declared, locked) in refused {
            let error = decide(declared, locked.clone()).expect_err(declared);
            assert_eq!(classify_error(&error) as u8, 78, "{declared:?} {locked:?}");
            assert!(error.to_string().contains("ocx.toml"), "{declared:?}: {error}");
        }
    }

    #[test]
    fn a_resolved_text_is_recorded_only_with_a_digest() {
        let with_digest = format!("0.9.1@{}", Build::B.digest());
        let choice: OcxVersionSpec = with_digest.parse().expect("a version value");
        for (declared, expected) in [
            (
                with_digest.as_str(),
                Some(Resolved {
                    choice,
                    version: "0.9.1".to_owned(),
                }),
            ),
            // Recognized by its number, so no lookup ran and there is no digest to record.
            ("0.9.1", None),
        ] {
            let mut process = Process::new(Build::B);
            process.project = project_with(Found::Value(declared.to_owned()), Found::Absent);
            assert_eq!(process.run(), Decision::Run(Running::Project(expected)), "{declared}");
        }
    }

    #[test]
    fn the_installed_ocx_is_started_only_when_it_is_another_file() {
        for (word, variable, chosen_by) in [
            ("self", None, None),
            ("self", Some("0.8.3"), None),
            ("self", Some("not a version!"), None),
            ("pull", Some("none"), Some(ChoiceSource::Variable)),
        ] {
            let mut process = Process::new(Build::A);
            process.installed = Some(Build::B);
            process.arguments = Ok(line(Some(word)));
            process.variable = variable.map(OsString::from);
            assert_eq!(
                process.run(),
                start_installed(Build::B, chosen_by),
                "{word} {variable:?}"
            );
        }

        // A build that is itself the installed OCX, or one that knows of no other file, does the work.
        for installed in [Some(Build::A), None] {
            let mut process = Process::new(Build::A);
            process.installed = installed;
            process.arguments = Ok(line(Some("self")));
            assert_eq!(process.run(), Decision::Run(Running::Installed), "{installed:?}");
        }
    }

    #[test]
    fn choice_errors_name_their_source() {
        let fails = |process: &Process, parts: &[&str]| {
            let error = process.decide().expect_err("no decision");
            let message = error.to_string();
            for part in parts {
                assert!(message.contains(part), "{part:?} is not in {message:?}");
            }
            error
        };

        let mut process = Process::new(Build::A);
        process.arguments = Err(PreReadError::Repeated);
        fails(&process, &["--use-version"]);

        for word in ["self", "pull"] {
            let mut process = Process::new(Build::A);
            let mut read = line(Some(word));
            read.global = word == "pull";
            read.use_version = Some(typed("0.9.1"));
            process.arguments = Ok(read);
            fails(&process, &["--use-version 0.9.1"]);
        }

        for bad in ["0.8.x@", "None x"] {
            let mut process = Process::new(Build::A);
            process.variable = Some(bad.into());
            let error = fails(&process, &["OCX_USE_VERSION"]);
            assert!(matches!(error, DecisionError::Variable(_)), "{error:?}");
        }

        let damaged = DamagedFile {
            file: PathBuf::new(),
            line: 3,
            reason: "a key twice".to_owned(),
        };
        let good = || Found::Value("0.9.1".to_owned());
        let mut global = project_with(good(), Found::Absent);
        if let ProjectFiles::Readable { is_global_manifest, .. } = &mut global {
            *is_global_manifest = true;
        }
        let cases = [
            (
                project_with(Found::Damaged(damaged.clone()), Found::Absent),
                vec![MANIFEST, "line 3", "a key twice"],
                78,
            ),
            (
                project_with(good(), Found::Damaged(damaged)),
                vec![LOCK, "line 3", "a key twice"],
                78,
            ),
            (
                project_with(Found::Malformed, Found::Absent),
                vec![MANIFEST, "string"],
                78,
            ),
            (
                project_with(Found::Value(String::new()), Found::Absent),
                vec![MANIFEST, "empty"],
                78,
            ),
            (
                project_with(Found::Value("none".to_owned()), Found::Absent),
                vec![MANIFEST, "none"],
                78,
            ),
            (
                project_with(Found::Value("0.8 3".to_owned()), Found::Absent),
                vec![MANIFEST, "0.8 3"],
                78,
            ),
            (global, vec![MANIFEST, "ocx self update"], 78),
        ];
        for (project, parts, code) in cases {
            let mut process = Process::new(Build::A);
            process.project = project;
            let error = fails(&process, &parts);
            assert_eq!(classify_error(&error) as u8, code, "{error:?}");
        }
    }

    /// Literal numbers: the codes are frozen, so a changed attribute has to fail here.
    #[test]
    fn version_choice_errors_keep_their_exit_codes() {
        let text = String::new;
        let use_version = [
            (
                UseVersionErrorKind::SinglePlatform {
                    digest: ocx_oci::Digest::Sha256("a".repeat(64)),
                },
                65,
            ),
            (
                UseVersionErrorKind::Mismatch {
                    locked: text(),
                    found: text(),
                },
                65,
            ),
            (
                UseVersionErrorKind::StartFailed {
                    version: None,
                    program: PathBuf::new(),
                    reason: text(),
                },
                74,
            ),
            (UseVersionErrorKind::TooOld { version: text() }, 78),
            (
                UseVersionErrorKind::Loop {
                    previous: text(),
                    version: None,
                },
                78,
            ),
            (
                UseVersionErrorKind::NotFound {
                    version: text(),
                    remedy: None,
                },
                79,
            ),
            (
                UseVersionErrorKind::NotProvable {
                    version: text(),
                    reason: text(),
                },
                79,
            ),
            (
                UseVersionErrorKind::NotInstalled {
                    version: text(),
                    blocked_by: Ceiling::Offline,
                },
                81,
            ),
        ];
        for (kind, expected) in use_version {
            let error = UseVersionError::from(kind);
            assert_eq!(classify_error(&error) as u8, expected, "{error:?}");
        }

        let project = ProjectError::new("ocx.toml", ProjectErrorKind::UseVersionInvalid { reason: text() });
        let decision = [
            (DecisionError::Arguments(PreReadError::Repeated), 64),
            (DecisionError::Variable(ocx_env::InvalidEnv { key: text() }), 78),
            (DecisionError::Project(project.into()), 78),
            (DecisionError::VersionBesideSelf { version: text() }, 64),
            (DecisionError::VersionBesideGlobal { version: text() }, 64),
            (DecisionError::UpdateSelfGlobal, 64),
            (
                DecisionError::NotDeclared {
                    manifest: PathBuf::new(),
                },
                64,
            ),
            (
                DecisionError::NoHome {
                    chosen_by: ChoiceSource::Flag,
                },
                78,
            ),
        ];
        for (error, expected) in decision {
            assert_eq!(classify_error(&error) as u8, expected, "{error:?}");
        }
    }

    fn resolved(choice: &str) -> Resolved {
        Resolved {
            choice: choice.parse().expect("a version value"),
            version: "0.9.1".to_owned(),
        }
    }

    /// The entry that records the running build B for `declared`.
    fn of_running(declared: &str) -> SelfEntry {
        SelfEntry::Running(lock_entry(declared, Build::B))
    }

    fn entry(key: Option<&str>, locked: Option<&LockedSelf>, running: Option<&Resolved>, moves_ocx: bool) -> SelfEntry {
        self_entry(key, locked, running, &|digest| *digest == Build::B.digest(), moves_ocx)
    }

    #[test]
    fn without_the_key_the_lock_has_no_self_table() {
        let locked = lock_entry("0.8.3", Build::A);
        let running = resolved(&format!("0.9.1@{}", Build::B.digest()));
        for moves_ocx in [false, true] {
            assert_eq!(entry(None, Some(&locked), Some(&running), moves_ocx), SelfEntry::Absent);
        }
    }

    #[test]
    fn a_table_for_the_key_is_kept_unless_ocx_moves() {
        let mut locked = lock_entry("0.8.3", Build::A);
        locked.other.insert("future".to_owned(), 1.into());
        // Also when the running OCX was resolved for the same text.
        let running = resolved(&format!("0.8.3@{}", Build::B.digest()));

        assert_eq!(
            entry(Some("0.8.3"), Some(&locked), Some(&running), false),
            SelfEntry::Keep(locked.clone())
        );
        assert_eq!(
            entry(Some("0.8.3"), Some(&locked), Some(&running), true),
            of_running("0.8.3")
        );
        assert_eq!(entry(Some("0.8.3"), Some(&locked), None, true), SelfEntry::Ask);
    }

    /// `ocx update` that finds the locked version again writes the table back as a later OCX left it.
    #[test]
    fn fields_of_a_later_ocx_stay_while_the_version_stays() {
        let running = resolved(&format!("0.9@{}", Build::B.digest()));
        let mut same = lock_entry("0.9", Build::B);
        same.other.insert("future".to_owned(), 1.into());
        let mut older = lock_entry("0.9", Build::A);
        older.other.insert("future".to_owned(), 1.into());

        assert_eq!(
            entry(Some("0.9"), Some(&same), Some(&running), true),
            SelfEntry::Running(same.clone())
        );
        assert_eq!(
            entry(Some("0.9"), Some(&older), Some(&running), true),
            of_running("0.9")
        );
    }

    #[test]
    fn a_running_ocx_that_was_resolved_for_the_key_is_recorded() {
        let digest = Build::B.digest();
        let with_tag = format!("0.9@{digest}");
        let bare = digest.to_string();
        let old = lock_entry("0.8.3", Build::A);
        // The key, and the choice the running OCX was resolved from.
        for (key, choice) in [
            ("0.9", with_tag.as_str()),
            (bare.as_str(), with_tag.as_str()),
            (bare.as_str(), bare.as_str()),
            (with_tag.as_str(), bare.as_str()),
        ] {
            let running = resolved(choice);
            for locked in [None, Some(&old)] {
                assert_eq!(
                    entry(Some(key), locked, Some(&running), false),
                    of_running(key),
                    "{key} from {choice}"
                );
            }
        }
    }

    #[test]
    fn any_other_case_asks_for_a_version() {
        let digest = Build::B.digest();
        let tagged = format!("0.9@{digest}");
        let old = lock_entry("0.8.3", Build::A);
        assert_eq!(entry(Some("0.9"), None, None, false), SelfEntry::Ask);
        assert_eq!(entry(Some("0.9"), Some(&old), None, false), SelfEntry::Ask);
        for (key, choice) in [
            // Resolved for another tag, or for no tag.
            ("0.8", tagged.clone()),
            ("0.9", digest.to_string()),
            // Recognized without a lookup, so there is no digest.
            ("0.9", "0.9".to_owned()),
        ] {
            let running = resolved(&choice);
            assert_eq!(
                entry(Some(key), Some(&old), Some(&running), false),
                SelfEntry::Ask,
                "{key} from {choice}"
            );
        }

        // Resolved for the key, but the running file is not the one of that digest.
        let elsewhere = resolved(&format!("0.9@{}", Build::A.digest()));
        assert_eq!(entry(Some("0.9"), None, Some(&elsewhere), false), SelfEntry::Ask);
    }

    #[test]
    fn a_key_that_changed_never_takes_the_digest_of_before() {
        let before = resolved(&format!("0.8@{}", Build::B.digest()));
        let locked = lock_entry("0.8", Build::B);
        for key in ["0.9".to_owned(), format!("0.8@{}", Build::A.digest())] {
            assert_eq!(
                entry(Some(&key), Some(&locked), Some(&before), false),
                SelfEntry::Ask,
                "{key}"
            );
        }
    }
}

/// The prompt hook decides from the same three sources in a crate that cannot reach this one.
#[cfg(test)]
mod hook_parity_tests {
    use std::ffi::OsStr;

    use ocx_package_manager::activation::{HookVersion, Withheld, hook_version};
    use ocx_project::use_version::{declared_text, locked_self};

    use super::*;

    /// What one side makes of the inputs, in the terms both have.
    #[derive(Debug, PartialEq)]
    enum Chosen {
        /// The running OCX runs, with no other version looked at.
        Running,
        /// The version of `OCX_USE_VERSION`.
        Call(OcxVersionSpec),
        /// The version of `[self]`.
        Locked(Digest, String),
        /// `[self]` does not belong to the key: the command line looks the text up, the hook never does.
        Drift,
        /// A source that cannot be chosen from.
        Refused,
    }

    fn command_line(variable: Option<&OsStr>, manifest: &str, lock: &str) -> Chosen {
        let project = ProjectFiles::Readable {
            manifest: "/work/app/ocx.toml".into(),
            is_global_manifest: false,
            declared: declared_text(manifest.as_bytes()),
            lock: "/work/app/ocx.lock".into(),
            locked: locked_self(lock.as_bytes()),
        };
        let decided = decide(&Inputs {
            arguments: &Ok(PreRead::default()),
            variable,
            project: &project,
            marker: &MarkerRead::Absent,
            version: "0.0.1",
            own_file: Some(Path::new("/installed/ocx")),
            installed_file: Some(Path::new("/installed/ocx")),
            is_own_file: &|_| true,
            is_running: &|_, _| false,
        });
        match decided {
            Ok(Decision::Run(_) | Decision::Start(Target::Installed { .. })) => Chosen::Running,
            Ok(Decision::Start(Target::Version { choice, why })) => match why {
                Why::Call { .. } => Chosen::Call(choice),
                Why::Locked { version, .. } => {
                    Chosen::Locked(choice.digest().expect("a locked digest").clone(), version)
                }
                Why::Resolved { .. } => Chosen::Drift,
            },
            Err(_) => Chosen::Refused,
        }
    }

    fn hook(variable: Option<&OsStr>, manifest: &str, lock: &str) -> Chosen {
        match hook_version(variable, manifest.as_bytes(), lock.as_bytes(), true, &|_, _| false) {
            HookVersion::Running => Chosen::Running,
            HookVersion::Other(other) => match other.locked {
                Some(locked) => Chosen::Locked(locked.digest, locked.version),
                None => Chosen::Call(other.choice),
            },
            HookVersion::Withheld(Withheld::Drift) => Chosen::Drift,
            HookVersion::Withheld(_) => Chosen::Refused,
        }
    }

    #[test]
    fn hook_and_command_line_choose_the_same_version() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let other = format!("sha256:{}", "b".repeat(64));
        let table =
            |declared: &str| format!("[self]\ndeclared = \"{declared}\"\nversion = \"0.8.3\"\ndigest = \"{digest}\"\n");
        let variables = [
            None,
            Some(""),
            Some("none"),
            Some("0.9.1"),
            Some(other.as_str()),
            Some("no version!"),
        ];
        // The manifests whose key is no version.
        let invalid = [
            "use-version = \"none\"\n",
            "use-version = \"no version!\"\n",
            "use-version = 3\n",
        ];
        let manifests = [
            String::new(),
            "use-version = \"0.8.3\"\n".to_owned(),
            format!("use-version = \"{digest}\"\n"),
            format!("use-version = \"{other}\"\n"),
            invalid[0].to_owned(),
            invalid[1].to_owned(),
            invalid[2].to_owned(),
            "use-version = \"0.8.3\n".to_owned(),
        ];
        let locks = [
            String::new(),
            table("0.8.3"),
            table("0.8.4"),
            table(&digest),
            table(&other),
            // Written by a later OCX that can read this text.
            table("no version!"),
            "[self]\ndeclared = \"0.8.3\n".to_owned(),
        ];
        let (mut agreed, mut differed) = (0, 0);
        for variable in variables {
            let variable = variable.map(OsStr::new);
            for manifest in &manifests {
                for lock in &locks {
                    let (line, prompt) = (command_line(variable, manifest, lock), hook(variable, manifest, lock));
                    if line == prompt {
                        agreed += 1;
                        continue;
                    }
                    // A key that is no version: the command stops, the prompt leaves it to the read of the whole
                    // file, which stops it the same way.
                    assert!(
                        invalid.contains(&manifest.as_str()) && line == Chosen::Refused && prompt == Chosen::Running,
                        "{variable:?} {manifest:?} {lock:?}: command line {line:?}, prompt {prompt:?}"
                    );
                    differed += 1;
                }
            }
        }
        // Three such manifests, seven locks, two variables that name nothing. `no version!` agrees twice: with
        // the lock written for it, and with the damaged one, which both report first.
        assert_eq!((agreed, differed), (298, 38));
    }
}
