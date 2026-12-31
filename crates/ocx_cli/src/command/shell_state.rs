// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx shell state` — read-only diagnostics for the shell integration.
//!
//! Never calls `consent::record`, directly or via `load_project_with_lock_consenting`: that would
//! consent to the project being diagnosed.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use ocx_config::exec_state::{Inherited, PinnedTier, Selection};
use ocx_config::shell::ShellConsent;
use ocx_config::shell::consent_entry_defect;
use ocx_config::shell::consent_path_matches;
use ocx_config::shell::effective_consent;
use ocx_package_manager::activation::{self, ProjectIdentity, ToolProbe};
use ocx_project::consent::{Decision, Reason};
use ocx_shell::shell::coexistence;
use ocx_shell::shell::reconcile;
use ocx_util::fs::path::AbsolutePath;
use ocx_util::size::ByteSize;

use crate::api::data::shell_state::{
    BinaryPinReport, EnvStateReport, FingerprintStatus, HookEnabled, HookStatus, Note, PinnedStanding, RefusalCause,
    ShellStateReport, VerboseShellState, WatchMember,
};
use crate::app::project_context::{self, ProjectContextError};
use crate::options::hook::{Hook, Rung};

/// The project file name the CWD walk looks for.
const PROJECT_FILE: &str = "ocx.toml";

/// Report the shell integration's state, and why it is inert when it is.
#[derive(Parser)]
pub struct ShellState {
    /// Add the diagnostics behind the answer - the decoded state, the
    /// fingerprint watch set and the hook ladder.
    ///
    /// Affects the plain rendering only. The structured report
    /// (`ocx --format json shell state`) carries every field either way.
    #[arg(short, long)]
    verbose: bool,
}

impl ShellState {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let report = derive(&context).await?;
        // `--verbose` picks a plain rendering, never a different payload.
        context
            .api()
            .report_verbose_or(self.verbose, report, VerboseShellState)?;
        // Exit 0 in every reportable state: an inert, corrupt, over-cap or yielded shell is a finding, not a failure.
        Ok(ExitCode::SUCCESS)
    }
}

/// Build the report.
///
/// # Errors
///
/// [`ocx_util::error::FileError`] (exit 74) when `$OCX_HOME` exists but cannot be read; an absent home is a
/// fresh install, not an error.
async fn derive(context: &crate::app::Context) -> anyhow::Result<ShellStateReport> {
    let root = context.file_structure().root();
    let absolute = std::path::absolute(root).map_err(|error| ocx_util::error::FileError::new(root, error))?;
    let ocx_home = AbsolutePath::new(absolute)
        .ok_or_else(|| ocx_util::error::FileError::new(root, std::io::ErrorKind::InvalidInput.into()))?;
    let ocx_home_present = read_ocx_home(ocx_home.as_path()).await?;
    let shell_integration_installed = shell_integration_installed(ocx_home.as_path()).await;

    // The carrier is untrusted input: nothing below builds a path from it.
    let carrier = ocx_env::__OCX_ENV_STATE.get_raw().and_then(|v| v.into_string().ok());
    let carrier_present = carrier.is_some();
    let carrier_bytes = ByteSize::from(carrier.as_deref().map_or(0, str::len) as u64);
    // Decoded once: the status, the inert reason, the fingerprint and the tiers read one value.
    let inherited = Inherited::from_process_env();

    let hook = resolve_hook(context);
    let whitelist = effective_consent(context.config().shell.as_ref());

    // One consent read for the whole snapshot, or the report can disagree with itself.
    let resolution = resolve_project(context, &whitelist).await;
    let project = resolution.project();
    // A scope an outer `ocx exec` composed is reported as `env_state.inherited_scopes`, not as a yield.
    let yielded_to = project
        .map(|project| coexistence::detect(&project.identity.dir).observed)
        .unwrap_or_default();

    let mut notes = Vec::new();
    if let Resolution::Failed(detail) = &resolution {
        notes.push(Note::ProjectUnresolved {
            message: detail.clone(),
        });
    }
    if let Some(project) = project {
        // Only the CWD walk skips symlinked candidates; an explicit selector follows them.
        let env_project = ocx_env::OCX_PROJECT.get_raw().and_then(|v| v.into_string().ok());
        if walked_to_project(context.global(), context.project_path(), env_project.as_deref()) {
            notes.extend(symlinked_candidate_note(&project.identity.config_path, &project.identity.dir).await);
        }
        notes.extend(paths_grant_notes(&project.identity.dir, &project.decision, &whitelist));
    }

    let inert_reason = inert_reason(&hook, &yielded_to, project, &inherited);

    let session = match &inherited {
        Inherited::Readable(state) => Some(&state.session),
        Inherited::Absent | Inherited::Unreadable { .. } => None,
    };
    let paths = reconcile::watch_paths(
        context.file_structure(),
        project.map(|project| project.identity.config_path.as_path()),
        project.map(|project| project.identity.key.as_str()),
        // The carrier's recorded tiers when present, including a `--config` overlay this process lacks.
        session
            .map(|session| session.tiers.as_slice())
            .filter(|tiers| !tiers.is_empty()),
    );
    let watch_set = watch_set(&paths).await;
    // The reconciler's own fold, so this compares with the per-prompt path's arithmetic.
    let fingerprint_current = match session.filter(|session| !session.fp.is_empty()) {
        Some(session) => {
            // One `stat` per member, so off the runtime.
            let watch = paths.clone();
            let dir = project.map(|project| project.identity.dir.clone());
            let folded =
                tokio::task::spawn_blocking(move || reconcile::current_fingerprint(&watch, dir.as_deref())).await?;
            if session.fp == folded {
                FingerprintStatus::Current
            } else {
                FingerprintStatus::Stale
            }
        }
        None => FingerprintStatus::NotCompared,
    };
    // The entries `Context` skipped because their files are gone; a `--config` or `OCX_CONFIG` that won skipped nothing.
    notes.extend(received_config_missing_notes(context.skipped_received_config()));
    let hook_active = hook.enabled != HookEnabled::Off;
    let (env_state, env_state_notes) = EnvStateReport::from_inherited(&inherited, hook_active);
    notes.extend(env_state_notes);
    let priors = ShellStateReport::priors_for(&env_state);
    let pin = context.binary_pin().map(Path::to_path_buf);
    let running = context.recorded_config().self_exe.clone();
    let binary_pin =
        tokio::task::spawn_blocking(move || BinaryPinReport::probe(pin.as_deref(), Some(&running))).await?;
    notes.extend(binary_pin.note());
    let toolchain = toolchain_state(context, project).await?;
    notes.extend(toolchain.note);
    let (refusal, pinned_standing) = composition(
        context.manager(),
        context.local_index(),
        project,
        toolchain.activate,
        &inherited,
        &yielded_to,
        &mut notes,
    )
    .await;
    let (refusal_cause, lock_refusal) =
        refusal.map_or((RefusalCause::default(), None), |(cause, text)| (cause, Some(text)));

    Ok(ShellStateReport {
        ocx_home,
        ocx_home_present,
        shell_integration_installed,
        toolchain_tree: toolchain.home,
        toolchain_bin: toolchain.bin,
        activate: toolchain.activate,
        pinned: toolchain.pinned,
        lock_refusal,
        refusal_cause,
        pinned_standing,
        recorded_project: match &inherited {
            Inherited::Readable(state) => state.session.project.as_ref().map(|hint| hint.key.clone()),
            Inherited::Absent | Inherited::Unreadable { .. } => None,
        },
        carrier_present,
        carrier_bytes,
        env_state,
        binary_pin,
        fingerprint_current,
        watch_set,
        project_dir: project.map(|project| project.identity.dir.clone()),
        project_key: project.map(|project| project.identity.key.clone()),
        project_stamped: project.is_some_and(|project| project.stamped),
        grant: project.and_then(|project| match &project.decision {
            Decision::Activate(grant) => Some(*grant),
            Decision::Inert(_) => None,
        }),
        stamp_written_at: project.and_then(|project| project.stamp_written_at),
        priors,
        hook,
        yielded_to,
        inert_reason,
        notes,
    })
}

/// What a prompt would refuse or leave out here: the refusal and its cause, with the tools that are not installed
/// pushed as a note. Empty for a project no prompt composes.
async fn composition(
    manager: &ocx_package_manager::PackageManager,
    local_index: &ocx_index::LocalIndex,
    project: Option<&ResolvedProject>,
    activate: ocx_project::activate::ActivateMode,
    inherited: &Inherited,
    yielded_to: &[coexistence::Observation],
    notes: &mut Vec<Note>,
) -> (Option<(RefusalCause, String)>, PinnedStanding) {
    use ocx_project::activate::ActivateMode;

    let standing = pinned_standing(inherited, project).await;
    let composes = |project: &&ResolvedProject| {
        matches!(project.decision, Decision::Activate(_))
            && yielded_to.is_empty()
            && standing != PinnedStanding::Elsewhere
    };
    let Some(project) = project.filter(composes) else {
        return (None, standing);
    };
    // A pinned session composes the environment whatever `activate` says.
    let activate = if standing == PinnedStanding::Here {
        ActivateMode::Env
    } else {
        activate
    };
    // The prompt parses `ocx.toml` before it knows the mode, so that refusal ignores it.
    if let Some((RefusalCause::Manifest, _)) = &project.lock_refusal {
        return (project.lock_refusal.clone(), standing);
    }
    if activate == ActivateMode::None {
        return (None, standing);
    }
    if project.lock_refusal.is_some() || activate != ActivateMode::Env {
        return (project.lock_refusal.clone(), standing);
    }
    let Some(lock) = &project.lock else {
        return (None, standing);
    };
    let probe = activation::probe_project_tools(
        manager,
        local_index,
        &project.identity.config_path,
        lock,
        &crate::conventions::platform_or_default(None),
    )
    .await;
    let refusal = match probe {
        Some(ToolProbe::MissingHostBuild(refusal)) => Some((RefusalCause::MissingHostBuild, refusal)),
        Some(ToolProbe::AmbiguousHostBuild(refusal)) => Some((RefusalCause::AmbiguousHostBuild, refusal)),
        Some(ToolProbe::NotInstalled(message)) => {
            notes.push(Note::ToolsNotInstalled { message });
            None
        }
        None => None,
    };
    (refusal, standing)
}

/// Whether the shell is a pinned session, and if so whether `project` is the one it pins.
async fn pinned_standing(inherited: &Inherited, project: Option<&ResolvedProject>) -> PinnedStanding {
    let Inherited::Readable(state) = inherited else {
        return PinnedStanding::Unpinned;
    };
    let Selection::Pinned(pinned) = &state.selection else {
        return PinnedStanding::Unpinned;
    };
    let PinnedTier::Project { dir } = &pinned.tier else {
        return PinnedStanding::Elsewhere;
    };
    let own = activation::pinned_identity(&pinned.tier)
        .await
        .map_or_else(|| dir.clone(), |identity| identity.dir);
    if project.is_some_and(|project| project.identity.dir == own) {
        PinnedStanding::Here
    } else {
        PinnedStanding::Elsewhere
    }
}

/// The toolchain facts the report adds, plus the note an unparseable manifest owes.
struct ToolchainState {
    /// The resolved home — see [`ShellStateReport::toolchain_tree`].
    home: PathBuf,
    /// The PATH-facing trampoline directory — see [`ShellStateReport::toolchain_bin`].
    bin: PathBuf,
    /// The effective `activate` mode, past the whole ladder.
    activate: ocx_project::activate::ActivateMode,
    /// The effective `pinned` value, past the same ladder.
    pinned: bool,
    /// [`Note::ToolchainManifestUnparsed`] when the scope's `ocx.toml` exists but will not parse.
    note: Option<Note>,
}

/// Resolve the home and the two effective toolchain settings for the scope in effect.
///
/// # Errors
///
/// The home's canonicalisation failure (exit 74).
async fn toolchain_state(
    context: &crate::app::Context,
    project: Option<&ResolvedProject>,
) -> anyhow::Result<ToolchainState> {
    let (scope, config_path) = scope_and_config_path(
        context.file_structure().root(),
        project.map(|project| &project.identity),
        context.global(),
    );
    let home = context.manager().toolchain_home(&scope, context.toolchain_root())?;
    let (activate, pinned, note) = toolchain_settings(&config_path, context.file_structure().root()).await;

    // A relative `$OCX_HOME` leaves the global home relative; the report promises absolute paths.
    let absolute =
        |path: PathBuf| std::path::absolute(&path).map_err(|error| ocx_util::error::FileError::new(path, error));
    Ok(ToolchainState {
        home: absolute(home.root().to_path_buf())?,
        // The home's accessor, never `home.join("bin")`, or the report drifts from every PATH route.
        bin: absolute(home.bin())?,
        activate,
        pinned,
        note,
    })
}

/// The scope in effect and the `ocx.toml` answering for it, minted together so they name one tier.
///
/// A project-free shell reads `$OCX_HOME/ocx.toml`, as the per-prompt hook does, never no file at all.
fn scope_and_config_path(
    ocx_home: &Path,
    project: Option<&ProjectIdentity>,
    global: bool,
) -> (ocx_store::file_structure::RenderStampScope, PathBuf) {
    use ocx_store::file_structure::RenderStampScope;

    match project {
        Some(project) if !global => (
            RenderStampScope::Project(project.dir.clone()),
            project.config_path.clone(),
        ),
        Some(_) | None => (
            RenderStampScope::Global,
            ocx_project::ProjectConfig::global_manifest_path(ocx_home),
        ),
    }
}

/// The two effective toolchain settings for one `file` tier, through the calls the per-prompt hook makes.
///
/// An unparseable manifest leaves the tier absent with a note, not an error, keeping exit 0 in every state.
async fn toolchain_settings(
    config_path: &Path,
    ocx_home: &Path,
) -> (ocx_project::activate::ActivateMode, bool, Option<Note>) {
    let loaded = match ocx_project::ProjectConfig::from_path(config_path).await {
        Ok(config) => config
            .refuse_global_use_version(config_path, ocx_home)
            .await
            .map(|()| config),
        Err(error) => Err(error),
    };
    let (config, note) = match loaded {
        Ok(config) => (config, None),
        Err(error) if is_absent(&error) => (ocx_project::ProjectConfig::default(), None),
        Err(error) => {
            // The hook discards this stderr, so the note is where a typo'd `activate` gets reported.
            log::debug!("the toolchain manifest did not parse, so its settings are absent: {error}");
            (
                ocx_project::ProjectConfig::default(),
                Some(Note::ToolchainManifestUnparsed {
                    manifest: config_path.to_path_buf(),
                    message: error.to_string(),
                }),
            )
        }
    };

    (
        activation::activate_mode(&config),
        ocx_package_manager::pinned_for_project(None, &config),
        note,
    )
}

/// Whether a project-tier read failed because the file is not there, the commonest benign state.
fn is_absent(error: &ocx_project::Error) -> bool {
    use ocx_project::error::ProjectErrorKind;

    // Exhaustive, never `_ => false`: a new variant that could mean "absent" must be classified here.
    match error {
        ocx_project::Error::Project(error) => {
            matches!(&error.kind, ProjectErrorKind::Io(io) if io.kind() == std::io::ErrorKind::NotFound)
        }
        // Unreachable here: the read raises only `Project(Io(..))`.
        ocx_project::Error::OciClient(_)
        | ocx_project::Error::OciIndex(_)
        | ocx_project::Error::Config(_)
        | ocx_project::Error::InternalFile(_, _)
        | ocx_project::Error::UpdateSectionInProject(_)
        | ocx_project::Error::TelemetrySectionInProject(_) => false,
    }
}

/// Whether `ocx self setup` wired this machine's shell, probed via the env shim every profile fence sources.
///
/// An I/O error counts as installed: an unreadable home already surfaced as exit 74.
async fn shell_integration_installed(ocx_home: &Path) -> bool {
    tokio::fs::try_exists(ocx_home.join(ocx_setup::shims::WITNESS_SHIM))
        .await
        .unwrap_or(true)
}

/// Read `$OCX_HOME`, returning whether it exists; absent is a fresh install, not an error.
async fn read_ocx_home(ocx_home: &Path) -> anyhow::Result<bool> {
    match tokio::fs::read_dir(ocx_home).await {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(ocx_util::error::FileError::new(ocx_home, e).into()),
    }
}

/// The resolved project, its consent verdict, and whether a usable stamp backs it.
struct ResolvedProject {
    /// The `ocx.toml`, its canonical directory and the lookup key.
    identity: ProjectIdentity,
    /// Whether a usable stamp exists (an unusable stamp counts as absent).
    stamped: bool,
    /// The instant that stamp records, read off the stamp, never `stat`'d.
    stamp_written_at: Option<ocx_util::time::Timestamp>,
    /// The activation predicate's answer.
    decision: Decision,
    /// Why composition refuses this project's `ocx.toml` or `ocx.lock`, in the prompt's words.
    lock_refusal: Option<(RefusalCause, String)>,
    /// The lock consent decided on.
    lock: Option<ocx_project::ProjectLock>,
}

/// What the project-tier resolution produced; an unparseable `ocx.toml` is `Failed`, never "no project".
enum Resolution {
    /// No `ocx.toml` is reachable through the precedence chain.
    None,
    /// A project resolved, and consent was evaluated over it.
    Resolved(Box<ResolvedProject>),
    /// A project file was reachable but could not be resolved; the detail is rendered as a note.
    Failed(String),
}

impl Resolution {
    fn project(&self) -> Option<&ResolvedProject> {
        match self {
            Resolution::Resolved(project) => Some(project),
            Resolution::None | Resolution::Failed(_) => None,
        }
    }
}

/// Resolve the project over the full precedence chain and evaluate consent through the prompt's own
/// [`activation::evaluate_consent`]; writes nothing.
async fn resolve_project(context: &crate::app::Context, whitelist: &ShellConsent) -> Resolution {
    let (config_path, _) = match project_context::resolve_project_paths(context, None).await {
        Ok(paths) => paths,
        Err(ProjectContextError::NoProject { .. } | ProjectContextError::NoProjectIn { .. }) => {
            return Resolution::None;
        }
        Err(e) => return Resolution::Failed(format!("{e}")),
    };

    let identity = match ProjectIdentity::resolve(config_path).await {
        Ok(identity) => identity,
        Err(e) => return Resolution::Failed(format!("{e}")),
    };
    let evaluated = activation::evaluate_consent(whitelist, &identity).await;

    Resolution::Resolved(Box::new(ResolvedProject {
        stamped: evaluated.stamped(),
        stamp_written_at: evaluated.stamp().map(|stamp| stamp.stamped_at),
        decision: evaluated.decision().clone(),
        lock_refusal: lock_refusal(&identity, evaluated.lock()).await,
        lock: evaluated.lock().cloned(),
        identity,
    }))
}

/// The refusal `compose` would return, in its words, asked of the lock consent decided on: a second read can differ.
///
/// The manifest comes first, as in the prompt: one that does not parse leaves nothing to compare the lock with.
async fn lock_refusal(
    project: &ProjectIdentity,
    lock: Option<&ocx_project::ProjectLock>,
) -> Option<(RefusalCause, String)> {
    let config = match ocx_project::ProjectConfig::from_path(&project.config_path).await {
        Ok(config) => config,
        Err(error) => {
            let error = activation::SessionError::from(error);
            return Some((RefusalCause::Manifest, activation::error_line(&error)));
        }
    };
    let lock_path = ocx_project::lock::lock_path_for(&project.config_path);
    let currency = match lock {
        None => ocx_project::LockCurrency::Missing { path: lock_path },
        Some(lock) if !lock.is_current(&config) => ocx_project::LockCurrency::Stale { lock_path },
        Some(_) => return None,
    };
    Some((RefusalCause::Lock, currency.to_string()))
}

/// Whether the CWD walk, not an explicit selector, decided the project; `OCX_PROJECT=""` counts as unset.
fn walked_to_project(global: bool, explicit_project: Option<&Path>, env_project: Option<&str>) -> bool {
    !global && explicit_project.is_none() && env_project.is_none_or(|value| value.is_empty())
}

/// Read the shared hook ladder; `interactive` is `true` so the auto rung reports `auto` instead of guessing.
fn resolve_hook(context: &crate::app::Context) -> HookStatus {
    let shell_config = context.config().shell.as_ref();
    let configured = shell_config.and_then(|shell| shell.hook);
    let rung = Hook::default().rung(true, configured);
    let (rung, tier, enabled) = match rung {
        // Unreachable today, but real arms, so a future flag pair cannot turn them into a panic.
        Rung::FlagOff => ("--no-hook", None, HookEnabled::Off),
        Rung::FlagOn => ("--hook", None, HookEnabled::On),
        Rung::EnvOptOut => ("OCX_NO_HOOK", None, HookEnabled::Off),
        Rung::Configured => (
            "[shell] hook",
            shell_config
                .and_then(|shell| shell.hook_tier)
                .map(|tier| tier.to_string()),
            HookEnabled::from_flag(configured),
        ),
        Rung::Auto => ("auto", None, HookEnabled::Auto),
    };
    HookStatus {
        rung: rung.to_owned(),
        tier,
        enabled,
    }
}

/// The first symlinked `ocx.toml` the CWD walk skipped below the resolved project.
///
/// The hook discards the loader's warning, so this row is the user's only view of the skip.
async fn symlinked_candidate_note(config_path: &Path, project_dir: &Path) -> Option<Note> {
    let cwd = ocx_env::current_dir().ok()?;
    let resolved_dir = config_path.parent()?;

    let mut current = cwd.as_path();
    loop {
        if current == resolved_dir || current == project_dir {
            return None;
        }
        let candidate = current.join(PROJECT_FILE);
        if let Ok(meta) = tokio::fs::symlink_metadata(&candidate).await
            && meta.file_type().is_symlink()
        {
            return Some(Note::SymlinkedCandidateSkipped {
                candidate,
                ancestor: project_dir.to_path_buf(),
            });
        }
        current = current.parent()?;
    }
}

/// The `paths`-grant rows: an active grant, a malformed entry, or an ASCII-case near miss on an inert project.
///
/// A malformed entry is checked first and not gated on `decision`, so no accidental match hides the defect.
fn paths_grant_notes(project_dir: &Path, decision: &Decision, whitelist: &ShellConsent) -> Vec<Note> {
    let mut notes = Vec::new();
    for entry in &whitelist.paths {
        if let Some(defect) = consent_entry_defect(entry) {
            notes.push(Note::PathsDefect {
                entry: entry.clone(),
                message: defect.to_string(),
            });
        } else if consent_path_matches(entry, project_dir) {
            if matches!(decision, Decision::Activate(_)) {
                notes.push(Note::ActiveViaPathsGrant { entry: entry.clone() });
            }
        } else if ascii_case_near_miss(entry, project_dir) && matches!(decision, Decision::Inert(_)) {
            // Only when inert: next to `active: yes` the row reads as a contradiction.
            notes.push(Note::PathsNearMiss {
                entry: entry.clone(),
                canonical: project_dir.to_path_buf(),
            });
        }
    }
    notes
}

/// Whether `entry` would grant `project_dir` under ASCII case folding; advisory only.
///
/// The grant itself is a trust boundary and must keep comparing the path's own bytes.
fn ascii_case_near_miss(entry: &Path, project_dir: &Path) -> bool {
    let folded = |path: &Path| PathBuf::from(path.to_string_lossy().to_ascii_lowercase());
    consent_path_matches(&folded(entry), &folded(project_dir))
}

/// The inertness reason by one ordered ladder, most-blocking first: hook, yield, consent, state.
fn inert_reason(
    hook: &HookStatus,
    yielded_to: &[coexistence::Observation],
    project: Option<&ResolvedProject>,
    inherited: &Inherited,
) -> Option<Reason> {
    if hook.enabled == HookEnabled::Off {
        return Some(Reason::HookDisabled {
            rung: hook.rung.clone(),
            tier: hook.tier.clone(),
        });
    }

    if let Some(first) = yielded_to.first() {
        return Some(Reason::YieldedTo(first.clone()));
    }

    if let Some(project) = project
        && let Decision::Inert(reason) = &project.decision
    {
        return Some(reason.clone());
    }

    // A truncated state is still readable: `Note::EnvStateTruncated` reports it, not an inert reason.
    match inherited {
        // An unset carrier is a first prompt; a present one that will not read is corrupt.
        Inherited::Absent => Some(Reason::StateUnreadable { first_prompt: true }),
        Inherited::Unreadable { .. } => Some(Reason::StateUnreadable { first_prompt: false }),
        // Active, readable, no project scope yet: not a `Reason`; the renderer says "not yet".
        Inherited::Readable(_) => None,
    }
}

/// Render the fingerprint watch set as it stands now, absent candidates included: one appearing is a change.
async fn watch_set(paths: &[PathBuf]) -> Vec<WatchMember> {
    let mut members = Vec::with_capacity(paths.len());
    for path in paths.iter().cloned() {
        let member = match tokio::fs::metadata(&path).await {
            Ok(meta) => WatchMember {
                present: true,
                size: Some(meta.len().into()),
                modified_at: meta
                    .modified()
                    .ok()
                    .map(|time| chrono::DateTime::<chrono::Utc>::from(time).into()),
                path,
            },
            Err(_) => WatchMember {
                path,
                present: false,
                size: None,
                modified_at: None,
            },
        };
        members.push(member);
    }
    members
}

/// One note per vanished received config entry, so a list of two gone files reports both.
fn received_config_missing_notes(vanished: &[PathBuf]) -> impl Iterator<Item = Note> + '_ {
    vanished
        .iter()
        .map(|path| Note::ReceivedConfigMissing { path: path.clone() })
}

#[cfg(test)]
mod tests {
    use ocx_config::exec_state::{ExecState, HeaderView, Truncation, UnreadableReason};
    use ocx_project::consent::Grant;
    use ocx_shell::shell::coexistence::{Observation, Tool};

    use super::*;

    #[test]
    fn two_vanished_received_entries_yield_two_missing_notes() {
        let vanished = [PathBuf::from("/gone/a.toml"), PathBuf::from("/gone/b.toml")];
        let notes: Vec<Note> = received_config_missing_notes(&vanished).collect();
        assert_eq!(notes.len(), 2);
        assert!(matches!(&notes[1], Note::ReceivedConfigMissing { path } if path == &vanished[1]));
    }

    /// A POSIX-spelled fixture, as this platform actually spells an absolute
    /// path.
    ///
    /// Every `paths` fixture below stands in for a **canonical** project
    /// directory or for an entry meant to match one, and a canonical directory
    /// comes out of `dunce::canonicalize` — so on Windows it always carries a
    /// drive prefix. A driveless `/w/acme` is therefore `RelativePath`-defective
    /// there, not a well-formed entry, and a fixture that skips the prefix
    /// exercises the defect path instead of the row under test. Case is
    /// preserved: the case-fold tests below turn on it.
    fn abs(posix: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:{}", posix.replace('/', "\\")))
        } else {
            PathBuf::from(posix)
        }
    }

    fn auto_hook() -> HookStatus {
        HookStatus {
            rung: "auto".to_owned(),
            tier: None,
            enabled: HookEnabled::Auto,
        }
    }

    fn readable() -> Inherited {
        Inherited::Readable(ExecState::default())
    }

    fn unreadable() -> Inherited {
        Inherited::Unreadable {
            header: HeaderView::default(),
            reason: UnreadableReason::Json,
        }
    }

    fn direnv() -> Observation {
        Observation {
            tool: Tool::Direnv,
            signal: "DIRENV_DIR=/work/proj".to_owned(),
        }
    }

    /// The reason this
    /// command reports and the verdict `ocx self activate --reconcile` gates on
    /// are two **readings of one call**, not two derivations.
    ///
    /// The whole point of the issue: `ocx shell state` used to re-derive the
    /// activation predicate to explain it, and the two copies had already
    /// drifted once — this command read the two `OCX_CONSENT_*` variables as
    /// string literals where `activate.rs` read them through the constants, in
    /// a function whose doc comment claimed they "can never disagree". Below,
    /// [`activation::evaluate_consent`] is called **once** and both consumers read
    /// its result: [`ConsentProof::of`] is the activation gate, `inert_reason`
    /// is this command's product. The assertion is that the sentence printed to
    /// the user names the very refusal the prompt acted on.
    ///
    /// The structural half is not assertable at runtime and does not need to
    /// be: `ProjectConsent`'s fields are private and it has no public
    /// constructor, so neither consumer can be handed a `Decision` that
    /// `evaluate_consent` did not produce.
    ///
    /// Red state: give `resolve_project` its own `evaluate_with_stamp` call
    /// with any operand that differs from the shared one — an empty whitelist,
    /// a stamp read under a different key — and `reported` stops being the
    /// gate's own reason.
    #[tokio::test]
    async fn c050_343_the_reported_reason_is_the_one_the_activation_gate_refused_on() {
        use ocx_package_manager::activation::ConsentProof;

        // No stamp, no lock, no grant — the ordinary first-encounter refusal,
        // and the one state both commands have to agree about.
        let home = tempfile::tempdir().expect("tempdir");
        let project = home.path().join("proj");
        std::fs::create_dir_all(&project).expect("project dir");
        let config_path = project.join(PROJECT_FILE);
        std::fs::write(&config_path, "").expect("ocx.toml");
        let identity = ProjectIdentity::resolve(config_path)
            .await
            .expect("resolve the fixture");
        let whitelist = ShellConsent::default();

        // ONE call. Everything below reads it; nothing below re-derives it.
        let evaluated = activation::evaluate_consent(&whitelist, &identity).await;

        let gate = ConsentProof::of(evaluated.decision());
        let Decision::Inert(refusal) = evaluated.decision().clone() else {
            panic!("the fixture must be refused, or the agreement below is vacuous");
        };
        assert!(
            gate.is_none(),
            "a refusal must not mint the proof `session` composes behind"
        );

        let resolved = ResolvedProject {
            identity,
            stamped: evaluated.stamped(),
            stamp_written_at: evaluated.stamp().map(|stamp| stamp.stamped_at),
            decision: evaluated.decision().clone(),
            lock_refusal: None,
            lock: None,
        };
        assert_eq!(
            inert_reason(&auto_hook(), &[], Some(&resolved), &readable()),
            Some(refusal),
            "the reason this command prints must be the refusal the prompt actually acted on"
        );
    }

    /// A disabled hook is the most-blocking reason and wins the ladder,
    /// naming the rung and the tier the ladder reported.
    #[test]
    fn c050_a032_hook_disabled_wins_the_reason_ladder() {
        let hook = HookStatus {
            rung: "[shell] hook".to_owned(),
            tier: Some("managed config".to_owned()),
            enabled: HookEnabled::Off,
        };
        let reason = inert_reason(&hook, &[direnv()], None, &Inherited::Absent);
        assert_eq!(
            reason,
            Some(Reason::HookDisabled {
                rung: "[shell] hook".to_owned(),
                tier: Some("managed config".to_owned()),
            })
        );
    }

    /// A live yield outranks the state's own state.
    #[test]
    fn c050_yield_outranks_the_state() {
        let reason = inert_reason(&auto_hook(), &[direnv()], None, &Inherited::Absent);
        assert_eq!(reason, Some(Reason::YieldedTo(direnv())));
    }

    /// A truncated state still reads: the truncation is a note, never a reason of its own, and an
    /// unreadable state is a different reason from an absent one.
    #[test]
    fn c050_a001_a_truncated_state_is_not_an_inert_reason() {
        let state = ExecState {
            truncated: Truncation::AllAppliedDropped,
            ..ExecState::default()
        };
        let reason = inert_reason(&auto_hook(), &[], None, &Inherited::Readable(state));
        assert_eq!(reason, None);
    }

    /// An unset carrier is the first prompt; a
    /// present-but-undecodable one is corrupt. Different reasons, not one.
    #[test]
    fn c050_c006_absent_and_corrupt_carriers_are_different_reasons() {
        assert_eq!(
            inert_reason(&auto_hook(), &[], None, &Inherited::Absent),
            Some(Reason::StateUnreadable { first_prompt: true })
        );
        assert_eq!(
            inert_reason(&auto_hook(), &[], None, &unreadable()),
            Some(Reason::StateUnreadable { first_prompt: false })
        );
    }

    /// With a decodable state, no yield, an enabled hook and no
    /// project, there is nothing left to report: the shell is active.
    #[test]
    fn c050_a_healthy_shell_has_no_inert_reason() {
        assert_eq!(inert_reason(&auto_hook(), &[], None, &readable()), None);
    }

    fn resolved(dir: &str, decision: Decision) -> ResolvedProject {
        ResolvedProject {
            identity: ProjectIdentity {
                config_path: PathBuf::from(dir).join(PROJECT_FILE),
                dir: PathBuf::from(dir),
                key: "0123456789abcdef".to_owned(),
            },
            stamped: false,
            stamp_written_at: None,
            decision,
            lock_refusal: None,
            lock: None,
        }
    }

    /// What `composition` reports for a consented-or-not project whose one tool is not installed.
    #[tokio::test]
    async fn the_not_installed_note_needs_consent_an_env_toolchain_and_no_foreign_pin() {
        use ocx_config::exec_state::Pinned;
        use ocx_project::activate::ActivateMode;

        let temp = tempfile::tempdir().expect("tempdir");
        // A resolved identity is canonical, and a temp directory can sit behind a link.
        let root = dunce::canonicalize(temp.path()).expect("canonical");
        let home = ocx_store::file_structure::FileStructure::with_root(root.join("home"));
        let local_index = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&home),
        });
        let index = ocx_index::Index::from_chained(local_index.clone(), Vec::new(), ocx_index::ChainMode::Offline);
        let manager = ocx_package_manager::PackageManager::new(home, index, None, "ocx.sh");

        let config_path = root.join(PROJECT_FILE);
        std::fs::write(&config_path, "[tools]\ncmake = \"ocx.sh/acme/cmake:3.28\"\n").expect("write ocx.toml");
        let config = ocx_project::ProjectConfig::from_path(&config_path)
            .await
            .expect("parses");
        std::fs::write(
            root.join("ocx.lock"),
            format!(
                "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\ndeclaration_hash = \"{hash}\"\n\
                 generated_by = \"ocx test\"\ngenerated_at = \"2026-01-01T00:00:00Z\"\n\n\
                 [[tool]]\nname = \"cmake\"\ngroup = \"default\"\nrepository = \"ocx.sh/acme/cmake\"\n\n\
                 [tool.platforms]\n\"any\" = \"sha256:{digest}\"\n",
                hash = config.declaration_hash_cached(),
                digest = "3".repeat(64),
            ),
        )
        .expect("write ocx.lock");
        let lock = ocx_project::ProjectLock::load(&root.join("ocx.lock"))
            .await
            .expect("lock parses");
        let elsewhere = Inherited::Readable(ExecState {
            selection: Selection::Pinned(Pinned {
                tier: PinnedTier::Global,
                groups: Vec::new(),
                with_names: Vec::new(),
                env_keys: Vec::new(),
                invocation_digest: "0".repeat(64),
                pinned_paths: None,
            }),
            ..ExecState::default()
        });
        let consented = Decision::Activate(Grant::Stamp);
        // A pinned session composes the environment whatever `activate` says.
        let here = Inherited::Readable(ExecState {
            selection: Selection::Pinned(Pinned {
                tier: PinnedTier::Project { dir: root.clone() },
                groups: Vec::new(),
                with_names: Vec::new(),
                env_keys: Vec::new(),
                invocation_digest: "0".repeat(64),
                pinned_paths: None,
            }),
            ..ExecState::default()
        });
        let inert = Decision::Inert(Reason::SourceSetDrift {
            new_sources: std::collections::BTreeSet::new(),
        });

        for (decision, activate, inherited, noted) in [
            (&consented, ActivateMode::Env, readable(), true),
            (&inert, ActivateMode::Env, readable(), false),
            (&consented, ActivateMode::Bin, readable(), false),
            (&consented, ActivateMode::None, readable(), false),
            (&consented, ActivateMode::Env, elsewhere, false),
            (&consented, ActivateMode::None, here, true),
        ] {
            let mut project = resolved(&root.display().to_string(), decision.clone());
            project.lock = Some(lock.clone());
            let mut notes = Vec::new();
            let (refusal, _) = composition(
                &manager,
                &local_index,
                Some(&project),
                activate,
                &inherited,
                &[],
                &mut notes,
            )
            .await;
            assert_eq!(refusal, None);
            assert_eq!(
                !notes.is_empty(),
                noted,
                "{decision:?} {activate:?} {inherited:?}: {notes:?}"
            );
        }
    }

    /// A consented project whose scope the **decoded** state
    /// does not record is not an inertness reason at all.
    ///
    /// It used to return `StateUnreadable { first_prompt: true }`, which made
    /// the report print "the carrier is unset" under `present: yes` /
    /// `decoded: yes`. The reason ladder enumerates exactly two carrier
    /// situations; this is a third, and the renderer says `active: not yet`.
    #[test]
    fn c050_c006_a_decoded_state_without_the_project_scope_is_not_a_reason() {
        let project = resolved("/work/proj", Decision::Activate(Grant::Stamp));
        assert_eq!(
            inert_reason(&auto_hook(), &[], Some(&project), &readable()),
            None,
            "a decoded carrier must never be laundered through the absent-carrier reason"
        );
    }

    /// The only non-zero exit path, both branches.
    ///
    /// `NotFound` is an ordinary fresh install and must report normally; every
    /// other read failure is `IoError` (74). Reading a *file* as a directory is
    /// the portable way to produce the second branch without a chmod.
    #[tokio::test]
    async fn c051_ocx_home_absent_is_zero_and_unreadable_is_74() {
        let temp = tempfile::tempdir().expect("tempdir");

        let absent = temp.path().join("no-such-home");
        assert!(
            !read_ocx_home(&absent).await.expect("an absent home is not an error"),
            "an absent $OCX_HOME must report as absent, never fail"
        );

        let not_a_dir = temp.path().join("home-is-a-file");
        std::fs::write(&not_a_dir, b"").expect("write");
        let err = read_ocx_home(&not_a_dir)
            .await
            .expect_err("reading a file as $OCX_HOME must fail");
        assert_eq!(
            crate::exit::classify_library_error(err.as_ref()),
            ocx_exit::ExitCode::IoError,
            "an unreadable $OCX_HOME is the command's only non-zero path, and it is 74"
        );
    }

    /// Finding 97 — all three answers of the lock probe, on a project the test
    /// owns.
    ///
    /// The two refusing states are the ones the prompt hits and swallows: an
    /// absent lock (reachable because a `paths` grant is the one consent clause
    /// that holds without one) and a stale lock (`ocx.toml` edited, `ocx lock`
    /// forgotten). The third — a lock that composes — is what keeps the other
    /// two from being a constant.
    ///
    /// Red state: return `None` unconditionally, or drop the `is_current` call so
    /// only absence refuses; either reds one of the three below.
    ///
    /// EC-REC-008 — the probe half of the lock-refusal split.
    #[tokio::test]
    async fn f097_the_lock_probe_answers_absent_stale_and_current() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dir = temp.path().to_path_buf();
        let config_path = dir.join(PROJECT_FILE);
        std::fs::write(&config_path, "[tools]\n").expect("write ocx.toml");
        let identity = ProjectIdentity {
            config_path: config_path.clone(),
            dir,
            key: "0123456789abcdef".to_owned(),
        };

        let absent = lock_refusal(&identity, None).await.map(|(_, text)| text);
        assert!(
            absent.as_deref().is_some_and(|text| text.contains("not found")),
            "an absent lock refuses composition, and a paths grant makes that reachable: {absent:?}"
        );

        let mut lock = ocx_project::ProjectLock::from_toml_str(
            "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\n\
             declaration_hash = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\
             generated_by = \"ocx 0.5.8\"\ngenerated_at = \"2026-08-27T00:00:00Z\"\n",
        )
        .expect("parse lock");

        let stale = lock_refusal(&identity, Some(&lock)).await.map(|(_, text)| text);
        assert!(
            stale.as_deref().is_some_and(|text| text.contains("stale")),
            "a lock recording a hash the config no longer has is stale: {stale:?}"
        );

        let config = ocx_project::ProjectConfig::from_path(&config_path)
            .await
            .expect("parse ocx.toml");
        lock.metadata.declaration_hash = config.declaration_hash_cached().to_owned();
        assert_eq!(
            lock_refusal(&identity, Some(&lock)).await,
            None,
            "a lock that still describes its ocx.toml composes, and must not be reported as a refusal"
        );
    }

    /// The prompt refuses a consented project whose `ocx.toml` does not parse, so the probe must say so.
    #[tokio::test]
    async fn the_lock_probe_refuses_a_manifest_that_does_not_parse() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dir = temp.path().to_path_buf();
        let config_path = dir.join(PROJECT_FILE);
        std::fs::write(&config_path, "[tools\n").expect("write ocx.toml");
        let identity = ProjectIdentity {
            config_path,
            dir,
            key: "0123456789abcdef".to_owned(),
        };

        let refusal = lock_refusal(&identity, None).await;
        assert!(
            refusal
                .as_ref()
                .is_some_and(|(cause, text)| *cause == RefusalCause::Manifest && text.contains("TOML")),
            "{refusal:?}"
        );
    }

    /// A fresh hash does not make an entry naming another repository current:
    /// `compose` refuses it, so the probe must too.
    #[tokio::test]
    async fn the_lock_probe_refuses_an_entry_naming_another_repository() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dir = temp.path().to_path_buf();
        let config_path = dir.join(PROJECT_FILE);
        std::fs::write(&config_path, "[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("write ocx.toml");
        let identity = ProjectIdentity {
            config_path: config_path.clone(),
            dir,
            key: "0123456789abcdef".to_owned(),
        };
        let config = ocx_project::ProjectConfig::from_path(&config_path)
            .await
            .expect("parse ocx.toml");
        let lock = ocx_project::ProjectLock::from_toml_str(&format!(
            "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\n\
             declaration_hash = \"{hash}\"\n\
             generated_by = \"ocx 0.5.8\"\ngenerated_at = \"2026-08-27T00:00:00Z\"\n\n\
             [[tool]]\nname = \"cmake\"\ngroup = \"default\"\nrepository = \"ghcr.io/cmake\"\n\n\
             [tool.platforms]\n\"linux/amd64\" = \"sha256:{leaf}\"\n",
            hash = config.declaration_hash_cached(),
            leaf = "1".repeat(64),
        ))
        .expect("parse lock");

        let refusal = lock_refusal(&identity, Some(&lock)).await.map(|(_, text)| text);
        assert!(
            refusal.as_deref().is_some_and(|text| text.contains("run `ocx lock`")),
            "a lock entry naming another repository refuses composition: {refusal:?}"
        );
    }

    /// Finding 90 — the probe that makes the "setup has not run" arm reachable.
    ///
    /// Both states on a directory the test owns, because a probe that only ever
    /// returns one answer is indistinguishable from one that never ran: absent
    /// shim is the bare-binary install the finding is about, present shim is
    /// the ordinary one.
    ///
    /// Red state: return a constant from `shell_integration_installed`, or drop
    /// the `join(WITNESS_SHIM)` so it probes the home itself — the home exists
    /// in both halves below, so that mutation reds the first assertion.
    ///
    /// EC-REC-007 — the probe half of the setup-never-run split.
    #[tokio::test]
    async fn f090_the_setup_probe_answers_both_ways_on_a_home_the_test_owns() {
        let temp = tempfile::tempdir().expect("tempdir");
        let home = temp.path().join("ocx-home");
        std::fs::create_dir_all(&home).expect("mkdir home");

        assert!(
            !shell_integration_installed(&home).await,
            "a home with no env shim is a bare-binary install: setup has not run"
        );

        std::fs::write(home.join(ocx_setup::shims::WITNESS_SHIM), b"# shim\n").expect("write shim");
        assert!(
            shell_integration_installed(&home).await,
            "the shim `ocx self setup` writes is the witness that it ran"
        );
    }

    /// The symlinked-candidate row is about the **CWD walk**.
    ///
    /// Every explicit limb (`--global`, `--project`, `OCX_PROJECT`) follows
    /// symlinks by design and therefore skips no candidate; emitting the row
    /// then names an ancestor the walk never chose, which is worse than
    /// printing nothing. Only an unset-or-empty `OCX_PROJECT` with neither flag
    /// leaves the walk as the deciding limb.
    #[test]
    fn a012_the_symlink_row_is_gated_on_the_cwd_walk_limb() {
        let explicit = Path::new("/elsewhere/ocx.toml");
        for (global, project, env_project, expected) in [
            (false, None, None, true),
            (false, None, Some(""), true),
            (true, None, None, false),
            (false, Some(explicit), None, false),
            (false, None, Some("/elsewhere/ocx.toml"), false),
            (true, Some(explicit), Some("/elsewhere/ocx.toml"), false),
        ] {
            assert_eq!(
                walked_to_project(global, project, env_project),
                expected,
                "global={global} project={project:?} OCX_PROJECT={env_project:?}"
            );
        }
    }

    /// The near-miss row is an inertness diagnostic: it must not
    /// appear next to `active: yes`.
    #[test]
    fn a028_qual4_the_near_miss_row_is_suppressed_on_an_active_project() {
        let entry = abs("/Users/u/Repo");
        let whitelist = ShellConsent {
            paths: vec![entry.clone()],
            namespaces: None,
        };
        let notes = paths_grant_notes(&abs("/Users/u/repo"), &Decision::Activate(Grant::Path), &whitelist);
        assert!(
            !notes.iter().any(|note| matches!(note, Note::PathsNearMiss { .. })),
            "an active project must not carry a `does not grant` row: {notes:?}"
        );
        // On Windows the case fold is part of the match, so this entry grants
        // outright and earns the ordinary exact-match row. The invariant here is
        // about the near-miss specifically, which is why the assert above names
        // it rather than demanding an empty list.
        let expected = if cfg!(windows) {
            vec![Note::ActiveViaPathsGrant { entry }]
        } else {
            vec![]
        };
        assert_eq!(notes, expected);
    }

    /// A case-only difference does not grant, and earns a near-miss row.
    /// An exact match grants, and the row says drift is not tracked.
    #[test]
    fn a026_a028_paths_grant_and_near_miss_rows() {
        let project_dir = abs("/Users/u/repo");
        let project_dir = project_dir.as_path();

        let near = ShellConsent {
            paths: vec![abs("/Users/u/Repo")],
            namespaces: None,
        };
        // On Windows the case fold is part of the match, so this entry grants
        // outright — and the grant row is gated on an `Activate` decision, so
        // an inert project earns no row at all. The near-miss describes a
        // refusal only a case-sensitive filesystem can produce.
        let expected = if cfg!(windows) {
            vec![]
        } else {
            vec![Note::PathsNearMiss {
                entry: abs("/Users/u/Repo"),
                canonical: abs("/Users/u/repo"),
            }]
        };
        assert_eq!(
            paths_grant_notes(project_dir, &Decision::Inert(Reason::LockUnavailable), &near),
            expected
        );

        let exact = ShellConsent {
            paths: vec![abs("/Users/u/repo/")],
            namespaces: None,
        };
        assert_eq!(
            paths_grant_notes(project_dir, &Decision::Activate(Grant::Path), &exact),
            vec![Note::ActiveViaPathsGrant {
                entry: abs("/Users/u/repo/"),
            }]
        );
    }

    /// A subtree entry (`/*`) grants a project beneath it, exactly
    /// once.
    ///
    /// Red state: in `paths_grant_notes`, change the grant check from
    /// `consent_path_matches(entry, project_dir)` to `entry == project_dir` —
    /// the subtree entry no longer covers `/Users/u/repo/tools`, and this
    /// test reds on an empty note list.
    #[test]
    fn a026_subtree_entry_grants_a_project_beneath_it() {
        let whitelist = ShellConsent {
            paths: vec![abs("/Users/u/repo/*")],
            namespaces: None,
        };
        assert_eq!(
            paths_grant_notes(
                &abs("/Users/u/repo/tools"),
                &Decision::Activate(Grant::Path),
                &whitelist
            ),
            vec![Note::ActiveViaPathsGrant {
                entry: abs("/Users/u/repo/*"),
            }]
        );
    }

    /// A subtree entry that would grant only if ASCII case were
    /// folded earns exactly one near-miss row on an inert project, the same
    /// as the exact-entry case.
    ///
    /// Red state: in `ascii_case_near_miss`, replace the `consent_path_matches`
    /// call with a bytewise `folded(entry) == folded(project_dir)` check —
    /// that drops the subtree arm, the case-differing subtree entry no
    /// longer near-misses, and this test reds on an empty note list.
    #[test]
    fn a028_subtree_entry_ascii_case_near_miss() {
        let whitelist = ShellConsent {
            paths: vec![abs("/Users/ACME/*")],
            namespaces: None,
        };
        // Windows: same as the exact case above — the subtree entry folds and
        // grants, so there is no near miss left to report.
        let expected = if cfg!(windows) {
            vec![]
        } else {
            vec![Note::PathsNearMiss {
                entry: abs("/Users/ACME/*"),
                canonical: abs("/Users/acme/tools"),
            }]
        };
        assert_eq!(
            paths_grant_notes(
                &abs("/Users/acme/tools"),
                &Decision::Inert(Reason::LockUnavailable),
                &whitelist
            ),
            expected
        );
    }

    /// An entry naming an unrelated directory earns no note at all on an
    /// inert project — neither a grant nor a near-miss.
    ///
    /// Red state: stub `ascii_case_near_miss` to `-> true` unconditionally —
    /// an unrelated entry then earns a near-miss row it must never get, and
    /// this test reds on a non-empty note list.
    #[test]
    fn unrelated_entry_earns_no_note() {
        let whitelist = ShellConsent {
            paths: vec![abs("/elsewhere/other")],
            namespaces: None,
        };
        assert!(
            paths_grant_notes(
                &abs("/Users/acme/tools"),
                &Decision::Inert(Reason::LockUnavailable),
                &whitelist
            )
            .is_empty(),
            "an entry naming an unrelated directory must not earn a row of either kind"
        );
    }

    // ── the paths-entry-defect diagnostic ─────────────────────────────────

    /// One deterministic example per defect class the entry's own bytes
    /// decide. `UnresolvableHome` is excluded: whether a leading `~` resolves
    /// depends on the host's home directory, and neither `consent_entry_defect`
    /// nor this crate exposes a test seam to override it.
    ///
    /// Red state: delete the `if let Some(defect) = consent_entry_defect(entry)`
    /// arm from `paths_grant_notes` — every case below reds on an empty note
    /// list.
    #[test]
    fn each_deterministic_defect_class_earns_its_own_row() {
        for entry in [
            "/w/*/tools",
            "/w/acme*",
            "*",
            "/w/acme/../etc",
            "~alice/project",
            "relative/path",
        ] {
            let path = PathBuf::from(entry);
            let defect =
                consent_entry_defect(&path).unwrap_or_else(|| panic!("{entry:?} must be classified as defective"));
            let whitelist = ShellConsent {
                paths: vec![path.clone()],
                namespaces: None,
            };
            let notes = paths_grant_notes(
                &abs("/unrelated/project"),
                &Decision::Inert(Reason::LockUnavailable),
                &whitelist,
            );
            assert_eq!(
                notes,
                vec![Note::PathsDefect {
                    entry: path,
                    message: defect.to_string(),
                }],
                "entry {entry:?} must earn exactly one defect row"
            );
        }
    }

    /// A well-formed entry — exact, or an exact `/*` subtree — is never
    /// flagged as defective, whether or not it happens to match the project
    /// in view.
    ///
    /// Red state: change the `consent_entry_defect` guard in
    /// `paths_grant_notes` to `if true` (always taking the defect branch) —
    /// this reds on a non-empty note list.
    #[test]
    fn a_well_formed_entry_earns_no_defect_row() {
        for entry in [abs("/Users/u/repo"), abs("/Users/u/repo/*")] {
            assert!(
                consent_entry_defect(&entry).is_none(),
                "a well-formed entry must not be classified as defective: {}",
                entry.display()
            );
        }
        let whitelist = ShellConsent {
            paths: vec![abs("/Users/u/repo/*")],
            namespaces: None,
        };
        let notes = paths_grant_notes(
            &abs("/elsewhere/other"),
            &Decision::Inert(Reason::LockUnavailable),
            &whitelist,
        );
        assert!(
            notes.iter().all(|note| !matches!(note, Note::PathsDefect { .. })),
            "a well-formed, non-matching entry must earn no defect row: {notes:?}"
        );
    }

    /// A defect takes priority over a near-miss for the same entry —
    /// structural by the `else if` chain, pinned here with an entry that
    /// would ALSO ASCII-case-near-miss the project if the defect check were
    /// skipped, so the two branches genuinely compete for it.
    ///
    /// Red state: change the near-miss `else if` in `paths_grant_notes` to a
    /// second, independent `if` (so both branches can fire for one entry) —
    /// this reds on two notes instead of one.
    #[test]
    fn a_defective_entry_never_also_earns_a_near_miss_row() {
        let entry = abs("/W/*/tools");
        let entry = entry.as_path();
        let project_dir = abs("/w/*/tools");
        let project_dir = project_dir.as_path();
        assert!(
            ascii_case_near_miss(entry, project_dir),
            "the fixture must actually reach the near-miss predicate, or this proves nothing about priority"
        );
        let defect = consent_entry_defect(entry).expect("the fixture entry must be defective");

        let whitelist = ShellConsent {
            paths: vec![entry.to_path_buf()],
            namespaces: None,
        };
        let notes = paths_grant_notes(project_dir, &Decision::Inert(Reason::LockUnavailable), &whitelist);
        assert_eq!(
            notes,
            vec![Note::PathsDefect {
                entry: entry.to_path_buf(),
                message: defect.to_string(),
            }],
            "a defective entry must not also earn a near-miss row for the same problem: {notes:?}"
        );
    }

    /// A defect is reported even when the entry **matches** the project — the
    /// case the old `if matches / else if defect` ordering could not reach,
    /// because a malformed entry that happens to name the project literally
    /// took the grant arm and, on an inert project, produced no row at all.
    ///
    /// The fixture is a project directory whose own name contains a `*`, which
    /// is what makes the two conditions overlap on a case-sensitive filesystem
    /// as well — this is not a Windows-only shape.
    ///
    /// Red state: restore the old order in `paths_grant_notes` (grant arm
    /// first, defect in the `else if`) — this reds on an empty note list.
    #[test]
    fn a_defective_entry_that_matches_the_project_still_earns_its_defect_row() {
        let entry = abs("/w/*/tools");
        let whitelist = ShellConsent {
            paths: vec![entry.clone()],
            namespaces: None,
        };
        assert!(
            consent_path_matches(&entry, &entry),
            "the fixture must actually match, or it proves nothing about the ordering"
        );
        let defect = consent_entry_defect(&entry).expect("the fixture entry must be defective");
        assert_eq!(
            paths_grant_notes(&entry, &Decision::Inert(Reason::LockUnavailable), &whitelist),
            vec![Note::PathsDefect {
                entry,
                message: defect.to_string(),
            }]
        );
    }

    /// Unlike the near-miss, a defect row fires even when the project
    /// activated through another clause — a malformed entry is a config error
    /// on its own bytes, not a fact about whether this project got in.
    ///
    /// Red state: add `&& matches!(decision, Decision::Inert(_))` to the
    /// defect branch in `paths_grant_notes` (mirroring the near-miss's gate)
    /// — this reds on an empty note list.
    #[test]
    fn a_defective_entry_is_reported_even_on_an_active_project() {
        let whitelist = ShellConsent {
            paths: vec![abs("/w/*/tools")],
            namespaces: None,
        };
        let notes = paths_grant_notes(
            &abs("/unrelated/project"),
            &Decision::Activate(Grant::Stamp),
            &whitelist,
        );
        assert!(
            matches!(notes.as_slice(), [Note::PathsDefect { .. }]),
            "a malformed entry is a config error regardless of what granted the project: {notes:?}"
        );
    }

    // ── the file tier is the reported scope's own manifest ──────────────────

    /// **The defect this pairing exists to prevent.** With no project and no
    /// `--global`, the report says `scope: global` and
    /// `toolchain_home: $OCX_HOME/toolchain` — so its `activate` must come from
    /// `$OCX_HOME/ocx.toml`, the very file the per-prompt hook reads
    /// (`ocx_cli::command::self_group::activate`'s `global_activate_mode`,
    /// `adr_toolchain_activation.md`).
    ///
    /// Before this, the `file` tier was built from the resolved project alone
    /// and `ProjectConfig::resolve` makes a CWD-walk miss a hard `None` with no
    /// home-tier fallback — so after `ocx self setup --toolchain-activate bin`
    /// a project-free shell composed nothing while this command answered
    /// `activate: env`, from `OCX_TOOLCHAIN_ACTIVATE` ▸ floor. The one command
    /// whose product is *"why does my shell do nothing"* contradicted the
    /// reconciler in exactly the clean-shell case this fix shipped for.
    ///
    /// `pinned` rides along: it is the same file tier, resolved from the same
    /// read.
    ///
    /// Red state: return `PathBuf::new()` from `scope_and_config_path`'s global
    /// arm (the pre-fix "no file tier at all") — the read then misses, the
    /// ladder falls to its floors and both assertions flip.
    #[tokio::test]
    async fn d3_a_project_free_report_answers_from_the_ocx_home_manifest() {
        let home = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            home.path().join(PROJECT_FILE),
            "activate = \"bin\"\npinned = true\n[tools]\n",
        )
        .expect("write the global manifest");

        let (scope, config_path) = scope_and_config_path(home.path(), None, false);
        assert_eq!(
            scope,
            ocx_store::file_structure::RenderStampScope::Global,
            "no project and no --global is the global tier"
        );
        assert_eq!(
            config_path,
            home.path().join(PROJECT_FILE),
            "and the global tier's own manifest is what answers for it"
        );

        let (activate, pinned, note) = toolchain_settings(&config_path, home.path()).await;
        assert_eq!(
            activate,
            ocx_project::activate::ActivateMode::Bin,
            "the global file states `bin`, and the hook obeys it, so the report must say it"
        );
        assert!(pinned, "the same read answers `pinned` for the same tier");
        assert!(note.is_none(), "a manifest that parses owes no note; got {note:#?}");
    }

    /// The other two arms of the same pairing, so the global one above is not
    /// the function's only demonstrated behaviour.
    ///
    /// Under `--global` the resolved project *is* `$OCX_HOME/ocx.toml`
    /// (`ProjectConfig::resolve` retargets on the selector), so the global arm
    /// names the same file whichever route reached it.
    ///
    /// Red state: drop the `if !global` guard and the third assertion reports
    /// the project's manifest for a `--global` invocation.
    #[tokio::test]
    async fn the_file_tier_follows_the_reported_scope_on_every_arm() {
        let home = tempfile::tempdir().expect("tempdir");
        let project = home.path().join("proj");
        std::fs::create_dir_all(&project).expect("project dir");
        let manifest = project.join(PROJECT_FILE);
        std::fs::write(&manifest, "activate = \"none\"\n").expect("write the project manifest");
        let identity = ProjectIdentity::resolve(manifest).await.expect("resolve the fixture");

        let (scope, config_path) = scope_and_config_path(home.path(), Some(&identity), false);
        assert_eq!(
            scope,
            ocx_store::file_structure::RenderStampScope::Project(identity.dir.clone())
        );
        assert_eq!(config_path, identity.config_path);
        assert_eq!(
            toolchain_settings(&config_path, home.path()).await.0,
            ocx_project::activate::ActivateMode::None,
            "a project in effect answers from its own manifest"
        );

        let (scope, config_path) = scope_and_config_path(home.path(), Some(&identity), true);
        assert_eq!(
            scope,
            ocx_store::file_structure::RenderStampScope::Global,
            "--global reports the global tier even standing in a project"
        );
        assert_eq!(
            config_path,
            home.path().join(PROJECT_FILE),
            "--global's file tier is the home's manifest, never the project's"
        );
    }

    #[tokio::test]
    async fn a_global_manifest_with_use_version_is_reported() {
        let home = tempfile::tempdir().expect("tempdir");
        let manifest = home.path().join(PROJECT_FILE);
        std::fs::write(&manifest, "use-version = \"0.8\"\n").expect("write");

        let (_, _, note) = toolchain_settings(&manifest, home.path()).await;
        assert!(
            matches!(&note, Some(Note::ToolchainManifestUnparsed { message, .. }) if message.contains("ocx self update")),
            "{note:#?}"
        );

        let (_, _, note) = toolchain_settings(&manifest, &home.path().join("elsewhere")).await;
        assert!(note.is_none(), "a project file may have the key; got {note:#?}");
    }

    /// A typo'd `activate` fails **open** on the prompt path — the hook must
    /// stay lenient over `$OCX_HOME/ocx.toml`, so the ladder falls to `env`,
    /// the most-composing mode — and the hook discards the binary's stderr.
    /// This note is therefore the user's only route to the answer.
    ///
    /// An **absent** manifest is not a broken one: it is the ordinary state of
    /// every machine that never set the key, and a note there would be a
    /// warning on the commonest benign state.
    ///
    /// Red state: return `None` instead of the `Some(Note::..)` in
    /// `toolchain_settings`' error arm, and the second assertion flips.
    #[tokio::test]
    async fn an_unparseable_manifest_falls_to_the_floor_and_says_so() {
        // The floor is the environment tier: without the lock, a test that sets the variable answers `bin` here.
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_TOOLCHAIN_ACTIVATE);
        let home = tempfile::tempdir().expect("tempdir");

        let (absent, pinned, note) = toolchain_settings(&home.path().join(PROJECT_FILE), home.path()).await;
        assert_eq!(absent, ocx_project::activate::ActivateMode::Env, "the floor answers");
        assert!(!pinned, "the `pinned` floor answers too");
        assert!(note.is_none(), "an absent manifest is benign; got {note:#?}");

        std::fs::write(home.path().join(PROJECT_FILE), "activate = \"nnone\"\n").expect("write");
        let (activate, _, note) = toolchain_settings(&home.path().join(PROJECT_FILE), home.path()).await;
        assert_eq!(
            activate,
            ocx_project::activate::ActivateMode::Env,
            "the prompt fails open here, so the report must report the mode that actually applies"
        );
        assert!(
            matches!(note, Some(Note::ToolchainManifestUnparsed { .. })),
            "a restriction silently ignored is the state the note exists for; got {note:#?}"
        );
    }
}
