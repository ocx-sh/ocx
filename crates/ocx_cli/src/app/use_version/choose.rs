// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use clap::Parser as _;
use ocx_config::exec_state::Inherited;
use ocx_config::loader::ConfigLoader;
use ocx_config::terminal::escape_for_terminal;
use ocx_oci::OcxVersionSpec;
use ocx_package_manager::activation::{is_copy_of_version, is_running_version};
use ocx_package_manager::exec_env::ChildOcx;
use ocx_package_manager::launch::handover::{HandOver, MarkerRead, MarkerState, hand_over, installed_ocx};
use ocx_package_manager::tasks::use_version::{
    ChoiceSource, Lookup, Remedy, SelectedOcx, UseVersionError, UseVersionErrorKind, known_ocx, refuse_too_old,
};
use ocx_project::{Found, LockedSelf, ProjectConfig};
use ocx_store::file_structure::FileStructure;

use super::{Decision, DecisionError, Inputs, ProjectFiles, Resolved, Running, Target, Why, decide};
use crate::app::pre_read::{PreRead, PreReadError, pre_read, without_use_version};
use crate::app::{Cli, Context, ContextOptions, ManagedConfigGate};

/// One byte past the limit of the tolerant read, which then refuses the file as too large.
const PROJECT_FILE_READ: u64 = 4 * 1024 * 1024 + 1;

/// What the decision means for a process that runs the command itself.
#[derive(Debug, Clone, Default)]
pub struct Chosen {
    pub running: Running,
    /// The OCX the command line was typed to, when it handed over to this one.
    pub starter: Option<String>,
    /// The arguments after the program name as typed, for a command that hands over again.
    pub typed_arguments: Vec<OsString>,
}

/// Where this OCX and the installed one lie, as far as a child environment names them.
#[derive(Debug, Clone, Default)]
pub(crate) struct OcxFiles {
    installed: Option<PathBuf>,
    /// The directory of the running file, when it lies in the package store.
    store_bin: Option<PathBuf>,
}

impl OcxFiles {
    pub(crate) fn installed(&self) -> Option<&Path> {
        self.installed.as_deref()
    }

    pub(crate) async fn locate(files: &FileStructure, running: Option<&Path>) -> Self {
        let Some(running) = running else {
            return Self::default();
        };
        let installed = installed_ocx(files, running).await;
        let (files, running) = (files.clone(), running.to_owned());
        blocking(move || Self {
            installed: ocx_package_manager::launcher::binary_pin_value(&files, Some(&installed)),
            store_bin: in_store(&files, &running).and_then(|real| real.parent().map(Path::to_path_buf)),
        })
        .await
    }

    /// What a child of an OCX that runs for `running` learns about the choice.
    pub(crate) fn child_ocx<'a>(&'a self, running: &'a Running) -> ChildOcx<'a> {
        let use_version = match running {
            Running::Call { passed_on } => Some(passed_on.as_os_str()),
            Running::Unchosen | Running::Project(_) | Running::Installed => None,
        };
        let chosen = matches!(running, Running::Project(_)) || use_version.is_some_and(|value| value != "none");
        ChildOcx {
            use_version,
            installed: self.installed.as_deref(),
            bin_dir: self.store_bin.as_deref().filter(|_| chosen),
        }
    }
}

/// `file` by its real path, when that lies in the package store.
fn in_store(files: &FileStructure, file: &Path) -> Option<PathBuf> {
    let real = dunce::canonicalize(file).ok()?;
    let store = dunce::canonicalize(files.packages.root()).ok()?;
    real.starts_with(store).then_some(real)
}

/// The root options this OCX can use from a command line that may belong to a later one.
///
/// # Errors
///
/// Only when `ocx` alone does not parse.
pub(crate) fn root_options(read: &PreRead) -> Result<ContextOptions, clap::Error> {
    let mut words = vec![OsString::from("ocx")];
    let mut context = Cli::try_parse_from(&words)?.context;
    let mut rest = read.known_root_options.as_slice();
    // One option with its value at a time, so one that cannot be used drops out alone.
    while !rest.is_empty() {
        let is_option = |word: &OsString| word.len() > 1 && word.as_encoded_bytes().starts_with(b"-");
        let end = rest.iter().skip(1).position(is_option).map_or(rest.len(), |at| at + 1);
        let (option, tail) = rest.split_at(end);
        let tried: Vec<OsString> = words.iter().chain(option).cloned().collect();
        if let Ok(cli) = Cli::try_parse_from(&tried) {
            (words, context) = (tried, cli.context);
        }
        rest = tail;
    }
    context.offline |= read.offline;
    context.frozen |= read.frozen;
    context.project.clone_from(&read.project);
    Ok(context)
}

/// Decides which OCX runs `argv` (program name first) and hands over when it is another one.
///
/// Returns when this process runs the command: its arguments without `--use-version`, and why it runs.
///
/// # Errors
///
/// A choice that cannot be read, found, fetched or started.
pub(crate) async fn choose(argv: &[OsString], marker: Option<&OsStr>) -> anyhow::Result<(Vec<OsString>, Running)> {
    let arguments_typed = argv.get(1..).unwrap_or_default();
    let remaining = without_use_version(arguments_typed);
    let go_on: Vec<OsString> = argv.iter().take(1).chain(&remaining).cloned().collect();
    // What a parent OCX passed down settles the home and which project is in force.
    crate::app::install_received_policy(&Inherited::from_process_env());

    let arguments = pre_read(arguments_typed);
    let marker = MarkerRead::parse(marker);
    let running_file = std::env::current_exe().ok();
    let own = running_file.clone();
    let own = blocking(move || own.and_then(|file| dunce::canonicalize(file).ok())).await;

    let marked_own = match &marker {
        MarkerRead::Marker(marker) => own
            .as_deref()
            .is_some_and(|own| same_file(own, Path::new(&marker.program))),
        MarkerRead::Absent | MarkerRead::Unreadable => false,
    };
    // The starter removed its own `--use-version`, so this one was typed twice.
    if marked_own && remaining.len() != arguments_typed.len() {
        return Err(DecisionError::from(PreReadError::Repeated).into());
    }
    let started = match &marker {
        MarkerRead::Absent => false,
        MarkerRead::Unreadable => true,
        MarkerRead::Marker(_) => own.is_none() || marked_own,
    };
    // A started version reads nothing else: a version query runs it in an empty environment.
    let files = match ocx_config::home::default_ocx_root() {
        Some(home) if !started => Some(FileStructure::with_root(home)),
        _ => None,
    };
    let installed = match (&files, &own) {
        (Some(files), Some(own)) => Some(installed_ocx(files, own).await),
        _ => None,
    };
    let variable = ocx_env::OCX_USE_VERSION.get_raw();
    let manifest = match &arguments {
        Ok(read) if !started && reads_project(read, variable.as_deref()) => {
            manifest_path(read.project.as_deref()).await
        }
        _ => None,
    };

    let facts = Facts {
        arguments,
        variable,
        marker,
        manifest,
        own,
        installed,
        files,
    };
    let (facts, decision) = blocking(move || {
        let decision = facts.decide();
        (facts, decision)
    })
    .await;

    match decision? {
        Decision::Run(running) => Ok((go_on, running)),
        Decision::Start(target) => {
            let mut notices = Vec::new();
            let started = facts
                .start(target, &remaining, running_file.as_deref(), go_on, &mut notices)
                .await;
            // The version that starts prints them itself. When none does, nobody else would.
            let level = if started.is_ok() {
                log::Level::Debug
            } else {
                log::Level::Warn
            };
            for notice in notices {
                log::log!(level, "{notice}");
            }
            started
        }
    }
}

/// The version the installed OCX reports, when it handed this command line to this process as the lock says.
pub(crate) fn starter_of(marker: Option<&OsStr>) -> Option<String> {
    match MarkerRead::parse(marker) {
        MarkerRead::Marker(marker) if marker.state == MarkerState::Locked => Some(marker.starter),
        _ => None,
    }
}

/// Hands the typed command line to `selected`, the version that `use-version` names now, which does not
/// resolve the key again.
///
/// Returns only on failure.
pub(crate) async fn hand_over_resolved(
    context: &Context,
    choice: &OcxVersionSpec,
    selected: &SelectedOcx,
    manifest: PathBuf,
) -> anyhow::Error {
    let arguments = context.typed_arguments();
    let read = match pre_read(arguments) {
        Ok(read) => read,
        Err(error) => return DecisionError::from(error).into(),
    };
    Start {
        files: context.file_structure(),
        read: &read,
        arguments,
        installed: context.installed_ocx(),
        // Passed on, so a refusal still names the installed OCX and not the locked version in between.
        starter: context.starter().unwrap_or_else(|| crate::app::version()),
        program: &selected.program,
        state: MarkerState::Resolved,
        choice: Some(choice),
        use_version: None,
        version: Some(&selected.version),
        chosen_by: Some(&ChoiceSource::File(manifest)),
    }
    .hand_over()
    .await
}

/// Whether the choice can come down to the project files.
fn reads_project(read: &PreRead, variable: Option<&OsStr>) -> bool {
    read.use_version.is_none()
        && variable.is_none_or(OsStr::is_empty)
        && !read.global
        && !matches!(
            read.command_word.as_deref().and_then(OsStr::to_str),
            Some("self" | "launcher")
        )
}

/// The project file in force; a path that does not exist gives none, and the command reports it.
pub(crate) async fn manifest_path(flag: Option<&Path>) -> Option<PathBuf> {
    // Without a working directory there is no walk, and a named file still counts.
    let cwd = ocx_env::current_dir().ok();
    ConfigLoader::project_path(cwd.as_deref(), flag).await.ok().flatten()
}

/// What [`decide`] is told, gathered once.
struct Facts {
    arguments: Result<PreRead, PreReadError>,
    variable: Option<OsString>,
    marker: MarkerRead,
    manifest: Option<PathBuf>,
    /// The running file by its real path.
    own: Option<PathBuf>,
    installed: Option<PathBuf>,
    /// `None` for a process that was started by another OCX, or has no home.
    files: Option<FileStructure>,
}

impl Facts {
    /// Blocking.
    fn decide(&self) -> Result<Decision, DecisionError> {
        let project = self.project_files();
        let is_own_file = |path: &Path| self.is_own_file(path);
        let is_running = |choice: &OcxVersionSpec, why: &Why| self.is_running(choice, why);
        decide(&Inputs {
            arguments: &self.arguments,
            variable: self.variable.as_deref(),
            project: &project,
            marker: &self.marker,
            version: crate::app::version(),
            own_file: self.own.as_deref(),
            installed_file: self.installed.as_deref(),
            is_own_file: &is_own_file,
            is_running: &is_running,
        })
    }

    fn is_own_file(&self, path: &Path) -> bool {
        self.own.as_deref().is_some_and(|own| same_file(own, path))
    }

    /// Whether the running file is already the chosen version, without a lookup.
    fn is_running(&self, choice: &OcxVersionSpec, why: &Why) -> bool {
        let Some(own) = &self.own else { return false };
        let (spec, locked) = match why {
            // The text of the key says whether a digest was typed; the digest of `choice` is the lock's.
            Why::Locked { declared, version, .. } => {
                let Some(digest) = choice.digest() else { return false };
                // A form of a later OCX is judged by the locked digest alone.
                let spec = declared.parse().unwrap_or_else(|_| choice.clone());
                let locked = LockedSelf {
                    declared: declared.clone(),
                    version: version.clone(),
                    digest: digest.clone(),
                    other: Default::default(),
                };
                (spec, Some(locked))
            }
            Why::Call { .. } | Why::Resolved { .. } => (choice.clone(), None),
        };
        let Some(files) = &self.files else {
            // Without a home there is no store, so the running file is a copy that stands for its number.
            let named = locked.map(|locked| locked.version).or_else(|| spec.exact_version());
            return spec.digest().is_none() && named.as_deref() == Some(crate::app::version());
        };
        is_running_version(files, own, crate::app::version(), &spec, locked.as_ref())
    }

    /// Whether the running OCX is a copy outside the store that stands for `number`, chosen without a typed digest.
    fn is_copy_of(&self, choice: &OcxVersionSpec, why: &Why, number: &str) -> bool {
        let typed_digest = match why {
            Why::Locked { declared, .. } => declared
                .parse::<OcxVersionSpec>()
                .ok()
                .is_none_or(|spec| spec.digest().is_some()),
            Why::Call { .. } | Why::Resolved { .. } => choice.digest().is_some(),
        };
        let (Some(files), Some(own)) = (&self.files, &self.own) else {
            return false;
        };
        is_copy_of_version(files, own, crate::app::version(), number, typed_digest)
    }

    /// Blocking.
    fn project_files(&self) -> ProjectFiles {
        let Some(manifest) = &self.manifest else {
            return ProjectFiles::Absent;
        };
        let lock = ocx_project::lock::lock_path_for(manifest);
        let declared = match read_project_file(manifest) {
            Ok(bytes) => bytes.map_or(Found::Absent, |bytes| ocx_project::use_version::declared_text(&bytes)),
            Err(_) => return ProjectFiles::Unreadable { path: manifest.clone() },
        };
        let locked = match read_project_file(&lock) {
            Ok(bytes) => bytes.map_or(Found::Absent, |bytes| ocx_project::use_version::locked_self(&bytes)),
            Err(_) => return ProjectFiles::Unreadable { path: lock },
        };
        let is_global = |global: PathBuf| *manifest == global || same_file(manifest, &global);
        let home = self.files.as_ref().map(FileStructure::root);
        ProjectFiles::Readable {
            is_global_manifest: home.map(ProjectConfig::global_manifest_path).is_some_and(is_global),
            manifest: manifest.clone(),
            declared,
            lock,
            locked,
        }
    }

    /// Turns `target` into a program and hands over to it; returns only when that program is this process.
    /// `notices` receives the warnings of a download, which the started version prints itself.
    async fn start(
        self,
        target: Target,
        arguments: &[OsString],
        running_file: Option<&Path>,
        go_on: Vec<OsString>,
        notices: &mut Vec<String>,
    ) -> anyhow::Result<(Vec<OsString>, Running)> {
        let Ok(read) = self.arguments.clone() else {
            // Without a readable line nothing was chosen, so nothing is to be started.
            return Ok((go_on, Running::Unchosen));
        };
        let Some(files) = self.files.clone() else {
            return match target {
                // Known from the home alone, so there is none to start.
                Target::Installed { .. } => Ok((go_on, Running::Unchosen)),
                Target::Version { why, .. } => Err(DecisionError::NoHome {
                    chosen_by: why.source(),
                }
                .into()),
            };
        };
        let installed = self.installed.clone().or_else(|| running_file.map(Path::to_path_buf));

        match target {
            Target::Installed { program, chosen_by } => {
                let none = chosen_by.is_some().then(|| OsStr::new("none"));
                Err(Start {
                    files: &files,
                    read: &read,
                    arguments,
                    installed: installed.as_deref(),
                    starter: crate::app::version(),
                    program: &program,
                    state: if none.is_some() {
                        MarkerState::Call
                    } else {
                        MarkerState::Installed
                    },
                    choice: None,
                    use_version: none,
                    version: None,
                    chosen_by: chosen_by.as_ref(),
                }
                .hand_over()
                .await)
            }
            Target::Version { choice, why } => {
                let source = why.source();
                let selected = find(&files, &read, &choice, &why, notices).await.map_err(|error| {
                    match error.downcast::<UseVersionError>() {
                        Ok(error) => with_remedy(error.stops_the_command(source.clone()), &why).into(),
                        // A config file or a variable that this OCX cannot use; its own text names it.
                        Err(error) => error.context(format!(
                            "cannot look up the OCX version that {source} names; {}",
                            source.way_out()
                        )),
                    }
                })?;
                if matches!(why, Why::Resolved { .. }) {
                    refuse_too_old(&selected.version).map_err(|error| error.stops_the_command(source.clone()))?;
                }

                // The digest that was looked up goes with the tag, so a child takes the same build.
                let pinned = match &choice {
                    OcxVersionSpec::Tag(tag) => OcxVersionSpec::TagAndDigest {
                        tag: tag.clone(),
                        digest: selected.digest.clone(),
                    },
                    OcxVersionSpec::Digest(_) | OcxVersionSpec::TagAndDigest { .. } => choice.clone(),
                };
                let passed_on = match &why {
                    Why::Call { typed, .. } if choice.digest().is_some() => Some(typed.clone()),
                    Why::Call { .. } => Some(pinned.to_string()),
                    Why::Locked { .. } | Why::Resolved { .. } => None,
                };
                if self.is_own_file(&selected.program) || self.is_copy_of(&choice, &why, &selected.version) {
                    let running = match (passed_on, why) {
                        (Some(passed_on), _) => Running::Call {
                            passed_on: passed_on.into(),
                        },
                        (None, Why::Resolved { .. }) => Running::Project(Some(Resolved {
                            choice: pinned,
                            version: selected.version,
                        })),
                        (None, _) => Running::Project(None),
                    };
                    return Ok((go_on, running));
                }
                let state = match &why {
                    Why::Call { .. } => MarkerState::Call,
                    Why::Locked { .. } => MarkerState::Locked,
                    Why::Resolved { .. } => MarkerState::Resolved,
                };
                Err(Start {
                    files: &files,
                    read: &read,
                    arguments,
                    installed: installed.as_deref(),
                    starter: crate::app::version(),
                    program: &selected.program,
                    state,
                    choice: Some(&pinned),
                    use_version: passed_on.as_deref().map(OsStr::new),
                    version: Some(&selected.version),
                    chosen_by: Some(&source),
                }
                .hand_over()
                .await)
            }
        }
    }
}

/// The chosen version: from its record, else fetched with a context of its own.
async fn find(
    files: &FileStructure,
    read: &PreRead,
    choice: &OcxVersionSpec,
    why: &Why,
    notices: &mut Vec<String>,
) -> anyhow::Result<SelectedOcx> {
    let locked = match why {
        Why::Locked { version, .. } => Some(version.clone()),
        Why::Call { .. } | Why::Resolved { .. } => None,
    };
    // A digest needs no lookup: one read and one stat answer, without any configuration.
    if let Some(digest) = choice.digest() {
        let (files, digest, locked) = (files.clone(), digest.clone(), locked.clone());
        if let Some(known) = blocking(move || known_ocx(&files, &digest, locked.as_deref())).await? {
            return Ok(known);
        }
    }
    fetch(read, choice, locked.as_deref(), notices).await
}

/// Asks the package index for the version and installs it; `notices` receives what the configuration and the
/// environment gave reason to warn about.
async fn fetch(
    read: &PreRead,
    choice: &OcxVersionSpec,
    locked: Option<&str>,
    notices: &mut Vec<String>,
) -> anyhow::Result<SelectedOcx> {
    use ocx_config::chain_state::ChainUnusable;

    let (context, _left_out) = download_context(read, notices).await?;
    let found = context.manager().ensure_ocx(choice, Lookup::Ordinary, locked).await;
    Ok(found.map_err(|mut error| {
        error.config_left_out = match &context.loaded_config().chain_unusable {
            // Another seed is no damage: nothing was stored for this one yet.
            None | Some(ChainUnusable::SeedMismatch) => None,
            Some(unusable) => Some(unusable.to_string().into()),
        };
        error
    })?)
}

/// A context that can fetch a version: no update check, no refresh, no drift hint, and no managed
/// requirement, which the started version enforces for its command.
///
/// The second value holds the variables that this OCX cannot read and the download does not need; they
/// count as not set while it lives. `notices` receives the warnings of the context, which are not printed here.
async fn download_context(read: &PreRead, notices: &mut Vec<String>) -> anyhow::Result<(Context, ocx_env::LeftOut)> {
    let mut options = root_options(read)?;
    let mut left_out = ocx_env::LeftOut::default();
    while let Err(invalid) = options.apply_env() {
        left_out.add(invalid)?;
    }
    // Read by the context itself, so `apply_env` says nothing about it. No patch applies to OCX.
    if ocx_config::patch::patches_from_env().is_err() {
        left_out.add(ocx_env::InvalidEnv {
            key: ocx_env::OCX_PATCHES.name.to_owned(),
        })?;
    }
    options.download_only = true;
    let color = ocx_console::ColorMode::from_args().config();
    color.apply();
    let gate = ManagedConfigGate {
        enforce_required: false,
        onboarding: false,
        tolerate_vanished_received_config: false,
        tolerate_retired_snapshot: true,
        ignore_patch_snapshot: true,
    };
    // The started version warns about the configuration and the environment; here it would stand twice.
    let held = ocx_util::diagnostics::Held::begin();
    let context = Context::try_init(&options, color, gate, None).await;
    notices.extend(held.finish());
    Ok((context?, left_out))
}

/// Adds the way out of a locked version that the registry no longer has.
fn with_remedy(mut error: UseVersionError, why: &Why) -> UseVersionError {
    if let UseVersionErrorKind::NotFound { remedy, .. } = &mut error.kind
        && let Why::Locked { declared, version, .. } = why
    {
        // A digest or the exact number names the lost version itself; another text can still move on, when
        // this OCX can look it up.
        let names_itself = declared
            .parse::<OcxVersionSpec>()
            .map_or(true, |spec| spec.digest().is_some())
            || declared.replace('_', "+") == *version;
        *remedy = Some(if names_itself {
            Remedy::ChangeKey
        } else {
            Remedy::UpdateSelf {
                declared: escape_for_terminal(declared).into_owned(),
            }
        });
    }
    error
}

/// One handover, ready to happen.
struct Start<'a> {
    files: &'a FileStructure,
    read: &'a PreRead,
    arguments: &'a [OsString],
    installed: Option<&'a Path>,
    /// The version the marker names as the starter.
    starter: &'a str,
    program: &'a Path,
    state: MarkerState,
    choice: Option<&'a OcxVersionSpec>,
    use_version: Option<&'a OsStr>,
    version: Option<&'a str>,
    chosen_by: Option<&'a ChoiceSource>,
}

impl Start<'_> {
    /// Replaces this process; what it returns is why that failed.
    async fn hand_over(self) -> anyhow::Error {
        let (files, program) = (self.files.clone(), self.program.to_owned());
        let installed = self.installed.map(Path::to_path_buf);
        let (program, installed) = blocking(move || {
            let program = dunce::canonicalize(&program).unwrap_or(program);
            let installed = ocx_package_manager::launcher::binary_pin_value(&files, installed.as_deref());
            (program, installed)
        })
        .await;
        let installed = installed.unwrap_or_else(|| program.clone());

        // Installs nothing when a download context did; the debug line needs a subscriber.
        let options = root_options(self.read).ok();
        crate::tracing_init::LogSettings::default()
            .with_console_level(options.and_then(|options| options.log_level))
            .with_stderr_color(ocx_console::ColorMode::from_args().config().stderr)
            .init()
            .ok();
        log::debug!(
            "Starting OCX {} at {} (chosen by {}).",
            self.version.unwrap_or("installed"),
            escape_for_terminal(&program.to_string_lossy()),
            self.chosen_by
                .map_or_else(|| "self or --global".to_owned(), ToString::to_string),
        );
        hand_over(HandOver {
            program: &program,
            arguments: self.arguments,
            starter: self.starter,
            state: self.state,
            choice: self.choice,
            use_version: self.use_version,
            installed: &installed,
            version: self.version,
            chosen_by: self.chosen_by,
        })
        .into()
    }
}

pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    ocx_util::fs::same_file(a, b).unwrap_or(false)
}

/// A project file, at most one byte past the limit of its reader; `None` when there is none. Blocking.
fn read_project_file(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::metadata(path) {
        // Opening a FIFO would wait for its writer.
        Ok(found) if !found.is_file() => Err(std::io::Error::other("not a regular file")),
        Ok(_) => {
            let mut bytes = Vec::new();
            std::fs::File::open(path)?
                .take(PROJECT_FILE_READ)
                .read_to_end(&mut bytes)?;
            Ok(Some(bytes))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// File system work off the runtime.
pub(crate) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(value) => value,
        // Nothing cancels this task, so the only failure is its own panic.
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    use ocx_package_manager::launch::handover::{MarkerState, exact_start};
    use ocx_package_manager::tasks::use_version::{ChoiceSource, Remedy, UseVersionError, UseVersionErrorKind};

    use super::super::{DecisionError, Running, Why};
    use super::{OcxFiles, choose, download_context, reads_project, root_options, with_remedy};
    use crate::app::pre_read::{PreReadError, pre_read};

    fn words(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    /// The starter removed its own option, so one that is left was typed twice.
    #[tokio::test]
    async fn a_started_version_refuses_the_option_it_still_finds() {
        let own = dunce::canonicalize(std::env::current_exe().expect("own file")).expect("real path");
        let marker = exact_start(&own, MarkerState::Call, None).remove(0).1;

        let typed = words(&["ocx", "--use-version", "0.9.0", "version"]);
        let refused = choose(&typed, Some(&marker)).await.expect_err("refused");
        assert!(
            matches!(
                refused.downcast_ref::<DecisionError>(),
                Some(DecisionError::Arguments(PreReadError::Repeated))
            ),
            "got {refused:?}"
        );

        let typed = words(&["ocx", "version"]);
        let (arguments, _) = choose(&typed, Some(&marker)).await.expect("runs itself");
        assert_eq!(arguments, typed);
    }

    #[test]
    fn a_root_option_this_ocx_cannot_use_drops_out_alone() {
        let typed = words(&[
            "--log-level",
            "debug",
            "--color",
            "sometimes",
            "--from-a-later-ocx",
            "--index",
            "/idx",
            "--offline",
            "--project",
            "/work/ocx.toml",
            "version",
        ]);
        let mut read = pre_read(&typed).expect("readable");
        read.known_root_options = words(&[
            "--log-level",
            "debug",
            "--color",
            "sometimes",
            "--from-a-later-ocx",
            "--index",
            "/idx",
        ]);

        let options = root_options(&read).expect("ocx alone parses");

        assert!(options.log_level.is_some());
        assert_eq!(options.index.as_deref(), Some(Path::new("/idx")));
        assert!(options.offline);
        assert_eq!(options.project.as_deref(), Some(Path::new("/work/ocx.toml")));
    }

    #[test]
    fn a_project_is_read_only_when_it_can_choose() {
        let read = |typed: &[&str]| pre_read(&words(typed)).expect("readable");
        let empty = OsStr::new("");

        assert!(reads_project(&read(&["env"]), None));
        assert!(reads_project(&read(&["env"]), Some(empty)));
        assert!(!reads_project(&read(&["env"]), Some(OsStr::new("0.9.0"))));
        assert!(!reads_project(&read(&["--use-version", "none", "env"]), None));
        assert!(!reads_project(&read(&["--global", "env"]), None));
        assert!(!reads_project(&read(&["self", "update"]), None));
        assert!(!reads_project(&read(&["launcher", "exec"]), None));
    }

    /// The value a later release gives a variable must not keep this one from fetching that release. A value
    /// that decides trust, network access or what is written still stops it, and so does one whose reader
    /// refuses what it names.
    #[tokio::test]
    async fn a_download_leaves_out_exactly_the_values_that_do_not_matter_to_it() {
        /// The rows without a declared refusal whose value stops the download all the same, and the exit code.
        const REFUSED_BY_THE_READER: &[(&str, u8)] = &[
            ("OCX_CONFIG", 79),
            ("OCX_PROJECT", 79),
            ("OCX_MANAGED_CONFIG", 78),
            ("OCX_TOOLCHAIN_DIR", 78),
            ("OCX_EXTRA_CA_CERTS", 74),
        ];
        /// Read somewhere else than in the context: at the first look at the line, and at a registry.
        const NOT_READ_HERE: &[&str] = &["OCX_USE_VERSION", "OCX_AUTH_{REGISTRY}_TYPE"];

        let root = tempfile::tempdir().expect("tempdir");
        let home = root.path().join("home");
        std::fs::create_dir(&home).expect("the home");
        let read = pre_read(&words(&["version"])).expect("readable");
        let mut wrong = Vec::new();
        let mut seen = 0;

        for var in ocx_env::all().filter(|var| var.visibility == ocx_env::Visibility::Public) {
            let env = ocx_env::overrides::lock();
            env.hermetic(root.path());
            env.set(&ocx_env::OCX_HOME, home.to_str().expect("UTF-8"));
            // No filter, number, duration, choice, version, JSON object, reference or existing file.
            let later = "[[a-later-value";
            if var.is_pattern() {
                env.set_raw(var.name.replace("{REGISTRY}", "ocx_sh"), later);
            } else {
                env.set(var, later);
            }
            seen += 1;
            let refused = download_context(&read, &mut Vec::new()).await.err();
            let code = refused.map(|error| crate::exit::classify_error(error.as_ref()) as u8);
            let expected = match var.on_invalid {
                _ if NOT_READ_HERE.contains(&var.name) => None,
                ocx_env::OnInvalid::ErrorAlways => Some(78),
                ocx_env::OnInvalid::ErrorInCommand => None,
                ocx_env::OnInvalid::Default => REFUSED_BY_THE_READER
                    .iter()
                    .find(|(name, _)| *name == var.name)
                    .map(|(_, code)| *code),
            };
            if code != expected {
                wrong.push((var.name, code, expected));
            }
            // The next command of this process refuses it again.
            if var.on_invalid == ocx_env::OnInvalid::ErrorInCommand {
                assert!(var.get_raw().is_some(), "{} stays left out", var.name);
            }
        }
        assert_eq!(wrong, [], "variable, exit code, expected exit code");
        assert!(seen > 50, "read too few variables: {seen}");
    }

    #[tokio::test]
    async fn a_named_version_without_a_home_is_an_error() {
        let work = tempfile::tempdir().expect("tempdir");
        let env = ocx_env::overrides::lock();
        env.hermetic(work.path());
        let refused = |result: anyhow::Result<_>| {
            let error = result.expect_err("refused");
            let text = error.to_string();
            assert!(
                matches!(
                    error.downcast_ref::<DecisionError>(),
                    Some(DecisionError::NoHome { .. })
                ),
                "got {text}"
            );
            text
        };

        // Nothing is named: the command runs as in every version before.
        let plain = words(&["ocx", "version"]);
        let (arguments, running) = choose(&plain, None).await.expect("runs itself");
        assert_eq!((arguments, running), (plain.clone(), Running::Unchosen));
        // It is that version already, so no place is needed.
        env.set(&ocx_env::OCX_USE_VERSION, crate::app::version());
        let (_, running) = choose(&plain, None).await.expect("runs itself");
        assert!(matches!(running, Running::Call { .. }), "got {running:?}");
        env.remove(&ocx_env::OCX_USE_VERSION);

        let typed = words(&["ocx", "--use-version", "0.8.3", "version"]);
        assert!(refused(choose(&typed, None).await).contains("--use-version"));
        env.set(&ocx_env::OCX_USE_VERSION, "0.8.3");
        assert!(refused(choose(&plain, None).await).contains("OCX_USE_VERSION"));
        env.remove(&ocx_env::OCX_USE_VERSION);
        std::fs::write(work.path().join("ocx.toml"), "use-version = \"0.8.3\"\n").expect("the project");
        assert!(refused(choose(&plain, None).await).contains("ocx.toml"));
    }

    #[test]
    fn a_child_learns_what_chose_the_version() {
        let installed = PathBuf::from("/home/ocx");
        let bin = PathBuf::from("/store/content/bin");
        let files = OcxFiles {
            installed: Some(installed.clone()),
            store_bin: Some(bin.clone()),
        };
        let call = |value: &str| Running::Call {
            passed_on: value.into(),
        };
        let cases = [
            (Running::Unchosen, None, None),
            (Running::Installed, None, None),
            (Running::Project(None), None, Some(bin.as_path())),
            (call("none"), Some("none"), None),
            (call("0.9.0"), Some("0.9.0"), Some(bin.as_path())),
        ];

        for (running, use_version, bin_dir) in cases {
            let child = files.child_ocx(&running);
            assert_eq!(child.use_version, use_version.map(OsStr::new), "{running:?}");
            assert_eq!(child.installed, Some(installed.as_path()), "{running:?}");
            assert_eq!(child.bin_dir, bin_dir, "{running:?}");
        }
    }

    /// A locked version that the registry no longer has: a text that can still move on is updated, one that
    /// names the lost version itself has to be changed.
    #[test]
    fn the_way_out_of_a_lost_version_follows_the_declared_text() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let longer = format!("0.9@sha512:{}", "a".repeat(128));
        let cases = [
            ("0.9", "0.9.1", false),
            ("0.9.1", "0.9.1", true),
            ("0.9.1_20260101", "0.9.1+20260101", true),
            (digest.as_str(), "0.9.1", true),
            (longer.as_str(), "0.9.1", true),
            // A form of a later OCX.
            (">=0.9", "0.9.1", true),
        ];
        for (declared, version, change_key) in cases {
            let why = Why::Locked {
                lock: PathBuf::from("/work/ocx.lock"),
                declared: declared.to_owned(),
                version: version.to_owned(),
            };
            let lost = UseVersionError::from(UseVersionErrorKind::NotFound {
                version: version.to_owned(),
                remedy: None,
            })
            .stops_the_command(ChoiceSource::File("/work/ocx.lock".into()));

            let UseVersionErrorKind::NotFound { remedy, .. } = with_remedy(lost, &why).kind else {
                panic!("the kind stays");
            };
            assert_eq!(
                matches!(remedy, Some(Remedy::ChangeKey)),
                change_key,
                "{declared}: {remedy:?}"
            );
        }
    }
}
