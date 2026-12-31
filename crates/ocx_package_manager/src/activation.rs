// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The per-prompt session: the sequencing that binds the pure reconciler pieces into one answer,
//! and the consent gate that fronts it.
//!
//! The order is normative: resolve the global tier, evaluate consent, compose only what consent
//! authorized, diff against the live environment, record the state. Not under `ocx_shell`: that
//! closes a `use` cycle.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::exec_env::{effective_separator, is_never_recorded, list_holds, path_holds, prior_of, same_key};
use crate::tasks::render_toolchain::HealOutcome;
use crate::tasks::use_version::{ChoiceSource, Lookup, UseVersionErrorKind};
use ocx_config::Config;
use ocx_config::env::Env;
use ocx_config::exec_state::{self, ExecState, Owner, PinnedTier, Selection, SessionCache, SessionToken};
use ocx_config::shell::{ShellConsent, effective_consent};
use ocx_oci::OcxVersionSpec;
use ocx_package::launch::LaunchIdentities;
use ocx_package::metadata::env::apply::{EnvEntriesExt, ListSeparatorError, reconcile_list_separators, settle_entries};
use ocx_package::metadata::env::entry::Entry;
use ocx_package::metadata::env::modifier::ModifierKind;
use ocx_project::activate::ActivateMode;
use ocx_project::consent::{self, ConsentStamp, Decision, LockConsent};
use ocx_project::use_version::{self, ActivateKey};
use ocx_project::{Found, LockCurrency, LockedSelf, PlatformLock, ProjectLock, lock::lock_path_for};
use ocx_shell::shell::coexistence;
use ocx_shell::shell::reconcile::{self, Plan};
use ocx_store::file_structure;

/// What one per-prompt session can fail with.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum SessionError {
    /// `ocx.lock` is absent, or no longer describes the `ocx.toml` beside it.
    #[error("{0}")]
    #[exit(delegate = 0)]
    Lock(#[from] LockCurrency),

    /// Any library error the composition raised.
    #[error("{0}")]
    #[exit(
        chain,
        fallback(
            Failure,
            slug = "activation_failed",
            summary = "Shell activation failed with an unclassified cause"
        )
    )]
    Library(#[from] crate::Error),

    /// Two contributors to one list key declared different separators.
    #[error("{0}")]
    #[exit(
        chain,
        fallback(
            Failure,
            slug = "activation_failed",
            summary = "Shell activation failed with an unclassified cause"
        )
    )]
    ListSeparator(#[from] ListSeparatorError),
}

impl From<ocx_project::Error> for SessionError {
    fn from(error: ocx_project::Error) -> Self {
        Self::Library(error.into())
    }
}

/// The project the CWD walk resolved, and the two labels the state records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectIdentity {
    /// The resolved `ocx.toml`.
    pub config_path: PathBuf,
    /// Its canonical directory — the project's identity.
    pub dir: PathBuf,
    /// `ReferenceManager::name_for_path` of `dir`: a lookup index, never the identity.
    pub key: String,
}

/// Why a resolved `ocx.toml` could not be turned into a [`ProjectIdentity`]; indeterminate, never "no project".
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum IdentityError {
    /// The filesystem would not canonicalize the resolved `ocx.toml`.
    #[error("could not canonicalize '{path}': {source}")]
    Canonicalize {
        /// The `ocx.toml` that would not resolve.
        path: PathBuf,
        /// The underlying failure.
        #[source]
        source: std::io::Error,
    },

    /// The blocking hop itself failed.
    #[error("canonicalization task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

impl ProjectIdentity {
    /// Derive the identity of the project at `config_path`; the only derivation of its stamp `key`.
    ///
    /// # Errors
    ///
    /// [`IdentityError`] when the path will not canonicalize or the blocking hop fails.
    pub async fn resolve(config_path: PathBuf) -> Result<Self, IdentityError> {
        let canonical = config_path.clone();
        let dir = tokio::task::spawn_blocking(move || consent::canonical_project_dir(&canonical))
            .await?
            .map_err(|source| IdentityError::Canonicalize {
                path: config_path.clone(),
                source,
            })?;
        let key = ocx_store::reference_manager::ReferenceManager::name_for_path(&dir);
        Ok(Self { config_path, dir, key })
    }
}

/// Everything one session reads, as plain values — never the CLI `Context`, whose network client a reconcile must not reach.
pub struct SessionInput<'a> {
    /// The global toolchain tier's entries, resolved by the caller.
    pub global: Vec<Entry>,
    /// The names the global tier composed its packages under, for their launchers; `None` without a patch tier.
    pub global_identities: Option<LaunchIdentities>,
    /// The offline-capable manager the project composition runs against.
    pub manager: &'a crate::PackageManager,
    /// The local index the manager's offline view is taken over.
    pub local_index: &'a ocx_index::LocalIndex,
    /// The materialisation concurrency.
    pub concurrency: crate::Concurrency,
    /// `$OCX_HOME`'s layout — the package store consent corroborates against.
    pub file_structure: &'a file_structure::FileStructure,
    /// The merged config, for its `[shell]` table.
    pub config: &'a Config,
    /// The host platform the lock's per-platform digests resolve under.
    pub target: &'a ocx_oci::Platform,
    /// The project the CWD walk resolved, or `None` for a project-free prompt.
    ///
    /// Under a pinned selection: the project the pinned tier names, from [`pinned_identity`].
    pub project: Option<&'a ProjectIdentity>,
    /// The scopes this prompt composes; read before any consent or `ocx.toml` work, so a scope the
    /// composition omits costs nothing and can fail nothing.
    pub composition: reconcile::Composition,
    /// The `ocx.toml` groups the project composes; empty means the default group.
    pub groups: Vec<String>,
    /// Whether the shell is pinned: the project composes as `env` whatever its `activate` mode says,
    /// and no coexisting tool makes the hook yield.
    pub pinned: bool,
    /// The version of the running application, which a chosen version is compared with.
    pub version: &'a str,
    /// The state the shell holds: what the hook wrote before is taken out of another version's environment.
    pub previous: &'a ExecState,
    /// The hint of a query that got no report while the watched files were as they are now.
    pub unanswered: Option<&'a str>,
    /// The key of the project whose layer the state records.
    pub recorded: Option<&'a str>,
}

/// The two directories `ocx self setup` puts on the host's `PATH`, for programs no shell starts.
///
/// A shell adds only what `activate` selects: the trampolines as a global entry in `bin` mode, and
/// `ocx` itself when `PATH` lacks it (`adr_toolchain_activation.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionPath {
    /// The installed `ocx`'s directory.
    pub install_bin: PathBuf,

    /// The global toolchain's trampolines (`$OCX_HOME/toolchain/active/bin`).
    pub global_bin: PathBuf,
}

impl SessionPath {
    /// The two directories under the home `file_structure` names.
    #[must_use]
    pub fn new(file_structure: &file_structure::FileStructure) -> Self {
        Self {
            install_bin: file_structure.ocx_install_bin_path(),
            global_bin: file_structure.toolchain.bin(),
        }
    }
}

/// Whether `live`'s `PATH` holds `directory`.
#[must_use]
pub fn on_path(live: &Env, directory: &Path) -> bool {
    live.get("PATH")
        .zip(directory.to_str())
        .is_some_and(|(path, directory)| path_holds(path, directory))
}

/// `directory` as a `PATH` entry, or `None` when it is not valid UTF-8.
// A non-UTF-8 directory is skipped: a lossy rendering names another directory, added while the real one is removed each prompt.
#[must_use]
pub fn path_entry(directory: &Path) -> Option<Entry> {
    match directory.to_str() {
        Some(value) => Some(Entry {
            key: "PATH".to_owned(),
            value: value.to_owned(),
            kind: ModifierKind::Path,
            separator: None,
            package: None,
        }),
        None => {
            log::debug!(
                "Session PATH directory '{}' is not valid UTF-8 and was not emitted",
                directory.display()
            );
            None
        }
    }
}

/// What one recomposition resolved: the entries each scope wants, the project
/// slot's identity, and every message the prompt owes the user.
pub struct Outcome {
    /// The host's own two directories, which the hook never deletes without a record of its own.
    pub session: SessionPath,
    /// Whether this prompt puts `ocx` itself on a `PATH` that lacks it.
    ///
    /// `false` when the prompt composes nothing (the project and the global tier are both inherited).
    pub adds_ocx: bool,

    /// The global toolchain tier's entries, applied first.
    pub global: Vec<Entry>,
    /// The project tier's entries — empty when inert or yielded.
    pub project: Vec<Entry>,
    /// The names the global tier's packages were composed under; recorded, never exported.
    pub global_identities: Option<LaunchIdentities>,
    /// The names the project tier's packages were composed under; recorded, never exported.
    pub project_identities: Option<LaunchIdentities>,

    /// The second owned prefix: the consented, in-scope project's toolchain home; `None` otherwise.
    // Owned prefixes delete live `PATH` segments: never the bare `toolchain_dir` (other projects' homes) or an unconsented project.
    pub owned_home: Option<PathBuf>,

    /// The project slot to record, or `None` to retire it.
    pub slot: Option<ProjectIdentity>,
    /// Whether the CWD walk resolved a project at all; only `false` is cacheable as [`exec_state::Verdict::NoProject`].
    pub resolved: bool,
    /// Whether the resolved project was refused by consent.
    pub inert: bool,
    /// Whether only the global tier was composed, so a recorded project layer is left alone.
    pub global_only: bool,
    /// The shell [`retain_spellable`](Self::retain_spellable) filtered for; the `ocx` directory obeys it too.
    pub spelled_for: Option<ocx_shell::shell::Shell>,
    /// Deferred diagnostics, in emission order.
    pub messages: Vec<String>,
    /// A watched file changed while this prompt composed: the prompt does not finish, so the next one composes again.
    pub unsettled: bool,
    /// Another OCX was asked, which takes long enough for the watched files to change.
    pub asked: bool,
    /// The hint of a query that got no report, kept with the fingerprint so it is not repeated.
    pub unanswered: Option<String>,
    /// The project could not be composed and is not the recorded one: the plan retires that one's layer,
    /// no summary prints and the prompt does not finish.
    pub refused: bool,
}

impl Outcome {
    /// Whether this prompt may tell the shell that it need not run again until something changes.
    #[must_use]
    pub fn finished(&self) -> bool {
        !self.refused && !self.unsettled
    }

    /// What a shell start composes: the global tier alone, so a recorded project layer waits for the next prompt.
    #[must_use]
    pub fn shell_start(
        file_structure: &file_structure::FileStructure,
        global: Vec<Entry>,
        global_identities: Option<LaunchIdentities>,
    ) -> Self {
        Self {
            session: SessionPath::new(file_structure),
            adds_ocx: true,
            global,
            project: Vec::new(),
            global_identities,
            project_identities: None,
            owned_home: None,
            slot: None,
            resolved: false,
            inert: false,
            global_only: true,
            spelled_for: None,
            messages: Vec::new(),
            unsettled: false,
            asked: false,
            unanswered: None,
            refused: false,
        }
    }

    /// What this prompt declares of [`Self::session`], back to front: `ocx` itself when `live`'s `PATH` lacks it.
    ///
    /// With no record left (`repairs`) it also declares what `live` holds of the two. The repair guesses by
    /// prefix, so it would delete the host's own entry, and it reads `PATH` only when something declares it.
    fn session_entries(&self, repairs: bool, live: &Env) -> Vec<Entry> {
        let SessionPath {
            install_bin,
            global_bin,
        } = &self.session;
        let adds_ocx = if on_path(live, install_bin) {
            repairs
        } else {
            self.adds_ocx
        };
        let keeps_trampolines = repairs && on_path(live, global_bin);
        [(adds_ocx, install_bin), (keeps_trampolines, global_bin)]
            .into_iter()
            .filter(|(declared, _)| *declared)
            .filter_map(|(_, directory)| path_entry(directory))
            // A user can set `$OCX_HOME`, which both derive from, to a form MSYS has no spelling for.
            .filter(|entry| self.spelled_for.is_none_or(|shell| shell.spells_path_entry(entry)))
            .collect()
    }

    /// Settles every `default` entry against what the caller holds, so nothing downstream sees one.
    ///
    /// The caller is `live` minus what an earlier prompt's hook wrote: each record `previous` holds for a
    /// scope this outcome recomposes is reverted first, and a revert acts only while the live value still
    /// equals the recorded one, so a value the user exported since stays and blocks the default.
    /// Global entries settle before project entries; each scope is applied to the working env before the next.
    pub fn settle_defaults(&mut self, previous: &ExecState, live: &Env) {
        // The hook runs every prompt: copy and revert only when there is a default to settle.
        let has_default = |entries: &[Entry]| entries.iter().any(|entry| entry.kind == ModifierKind::Default);
        if !has_default(&self.global) && !has_default(&self.project) {
            return;
        }
        let mut caller = without_hook_writes(previous, live, keeps_project_layer(&previous.selection, self));
        for entries in [&mut self.global, &mut self.project] {
            let settled = settle_entries(std::mem::take(entries), |key| caller.get(key).is_some());
            caller.apply_entries(&settled);
            *entries = settled;
        }
    }

    /// Drops the path entries `shell` cannot spell on this host, so the plan and the ledger hold only what
    /// the shell receives: under MSYS a value with no POSIX form (`C:foo`, a relative path) is refused.
    pub fn retain_spellable(&mut self, shell: ocx_shell::shell::Shell) {
        self.spelled_for = Some(shell);
        for entries in [&mut self.global, &mut self.project] {
            entries.retain(|entry| {
                let spelled = shell.spells_path_entry(entry);
                if !spelled {
                    log::debug!("skipping {}: {:?} has no spelling for {shell}", entry.key, entry.value);
                }
                spelled
            });
        }
    }
}

/// The consent-before-read gate, in its own module so no other code in this file can mint a proof.
mod consent_gate {
    use ocx_project::consent::{Decision, Grant};

    /// Evidence that consent said `Activate`, and which clause said so.
    ///
    /// `project_entries` requires one, so reading `ocx.toml` before consent does not compile.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ConsentProof(Grant);

    impl ConsentProof {
        /// Mint the proof, or `None` when consent refused.
        pub fn of(decision: &Decision) -> Option<Self> {
            match decision {
                Decision::Activate(grant) => Some(Self(*grant)),
                Decision::Inert(_) => None,
            }
        }

        /// Whether the granting clause authorizes the project-file `[env]` channel.
        pub fn authorizes_project_env(self) -> bool {
            self.0.authorizes_project_env()
        }
    }
}

pub use consent_gate::ConsentProof;

/// The consent answer for one project, and the evidence that produced it.
// No public constructor: `ocx shell state` and `ocx self activate` must share `evaluate_consent`, or their answers drift.
#[derive(Debug)]
pub struct ProjectConsent {
    decision: Decision,
    stamp: Option<ConsentStamp>,
    lock: Option<ProjectLock>,
    /// The bytes consent was decided on; `[self]` is read from these and from no second read.
    lock_bytes: Option<Vec<u8>>,
    /// Whether consent also covers starting the OCX version that `[self]` names.
    covers_version: bool,
}

impl ProjectConsent {
    /// The activation predicate's answer.
    pub fn decision(&self) -> &Decision {
        &self.decision
    }

    /// Whether a usable stamp backs it (an unusable stamp counts as absent).
    pub fn stamped(&self) -> bool {
        self.stamp.is_some()
    }

    /// The usable stamp itself, when there is one.
    pub fn stamp(&self) -> Option<&ConsentStamp> {
        self.stamp.as_ref()
    }

    /// The parsed `ocx.lock` consent decided on, or `None` when absent, unreadable or unparseable.
    // Handed back, never re-read: a `git checkout` between two reads lets consent and composition see different locks.
    pub fn lock(&self) -> Option<&ProjectLock> {
        self.lock.as_ref()
    }

    fn into_lock(self) -> Option<ProjectLock> {
        self.lock
    }
}

/// Evaluate consent over one project; read-only, the one derivation `self activate` and `shell state` share.
pub async fn evaluate_consent(whitelist: &ShellConsent, project: &ProjectIdentity) -> ProjectConsent {
    let lock_path = lock_path_for(&project.config_path);
    let lock_bytes = ocx_util::fs::read_bounded_async(&lock_path, TOLERANT_READ_LIMIT)
        .await
        .ok();
    let lock = lock_bytes.as_deref().and_then(consent::parse_lock);
    let stamp = read_stamp(&project.key).await;
    let (decision, covers_version) = match &lock_bytes {
        // Over the bytes: a lock written for a later OCX keeps the consent it was given.
        Some(bytes) => match consent::evaluate_lock_bytes(&project.dir, stamp.as_ref(), bytes, whitelist) {
            LockConsent::Inert(reason) => (Decision::Inert(reason), false),
            LockConsent::Project(grant) => (Decision::Activate(grant), false),
            LockConsent::ProjectAndVersion(grant) => (Decision::Activate(grant), true),
        },
        None => (
            consent::evaluate_with_stamp(&project.dir, stamp.as_ref(), None, whitelist),
            false,
        ),
    };
    ProjectConsent {
        decision,
        stamp,
        lock,
        lock_bytes,
        covers_version,
    }
}

/// How much of `ocx.toml` and `ocx.lock` the tolerant read of the version takes.
const TOLERANT_READ_LIMIT: u64 = 4 * 1024 * 1024;

/// Whether `running` already is the chosen version, without any lookup: it is the program of that version, or
/// it is a copy outside the store with the same version number and the choice names no digest.
///
/// `choice` is the version as declared or typed, `locked` the `[self]` of a project choice.
#[must_use]
pub fn is_running_version(
    files: &file_structure::FileStructure,
    running: &Path,
    running_version: &str,
    choice: &OcxVersionSpec,
    locked: Option<&LockedSelf>,
) -> bool {
    if let Some(digest) = locked.map(|locked| &locked.digest).or_else(|| choice.digest()) {
        let number = locked.map(|locked| locked.version.as_str());
        match crate::tasks::use_version::known_ocx(files, digest, number) {
            Ok(Some(found)) if ocx_util::fs::same_file(&found.program, running).unwrap_or(false) => return true,
            // A record that contradicts the lock is left to the lookup, which reports it.
            Err(_) => return false,
            Ok(_) => {}
        }
    }
    let named = match locked {
        Some(locked) => Some(locked.version.clone()),
        None => choice.exact_version(),
    };
    named.is_some_and(|named| is_copy_of_version(files, running, running_version, &named, choice.digest().is_some()))
}

/// Whether `running` is a copy outside the store that stands for version `named`; a typed digest names one file.
#[must_use]
pub fn is_copy_of_version(
    files: &file_structure::FileStructure,
    running: &Path,
    running_version: &str,
    named: &str,
    typed_digest: bool,
) -> bool {
    // Every side resolved, so a link does not hide that the running file is one of the store.
    let resolved = |path: &Path| dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    !typed_digest && named == running_version && !resolved(running).starts_with(resolved(files.packages.root()))
}

/// Who composes the project part of one prompt.
#[derive(Debug, PartialEq)]
pub enum HookVersion {
    /// The running OCX, as for a project that chooses no version.
    Running,
    /// Another OCX, which has to be asked.
    Other(OtherVersion),
    /// Nobody: no project part, and one hint.
    Withheld(Withheld),
}

/// A version that is not the running one.
#[derive(Debug, PartialEq)]
pub struct OtherVersion {
    /// As declared or typed.
    pub choice: OcxVersionSpec,
    /// `[self]`, when the project chose.
    pub locked: Option<LockedSelf>,
    /// `activate` of `ocx.toml`, read alone: the rest of the file may be written for this version.
    pub activate: ActivateKey,
}

/// Why a consented project gets no project part.
#[derive(Debug, PartialEq)]
pub enum Withheld {
    BadVariable,
    Damaged {
        file: &'static str,
        line: usize,
    },
    Drift,
    NoVersionConsent {
        version: String,
    },
    /// `activate` of a project of another version holds a value this OCX does not know.
    UnknownActivate {
        value: String,
    },
}

impl Withheld {
    fn hint(&self, dir: &Path) -> String {
        let dir = dir.display();
        match self {
            Self::BadVariable => format!("ocx: {dir}: OCX_USE_VERSION is not a version; no project tools"),
            Self::Damaged { file, line } => {
                format!("ocx: {dir}: {file} is damaged at line {line}; no project tools")
            }
            Self::Drift => format!("ocx: {dir}: ocx.lock does not match use-version; run `ocx lock` here"),
            Self::NoVersionConsent { version } => {
                format!("ocx: {dir}: its lock names ocx {version}, which has no consent; run `ocx pull` here")
            }
            Self::UnknownActivate { value } => {
                format!("ocx: {dir}: ocx.toml has an unknown `activate` value {value}; no project tools")
            }
        }
    }
}

/// `OCX_USE_VERSION`, then `[self]`, by the rules of the command line. Called after consent only.
///
/// A file this OCX would refuse anyway is left to [`HookVersion::Running`], whose strict read reports it.
/// Public so that a test of the command line can hold both to the same choice.
pub fn hook_version(
    variable: Option<&OsStr>,
    ocx_toml: &[u8],
    ocx_lock: &[u8],
    covers_version: bool,
    is_running: &dyn Fn(&OcxVersionSpec, Option<&LockedSelf>) -> bool,
) -> HookVersion {
    let other = |choice, locked| {
        HookVersion::Other(OtherVersion {
            choice,
            locked,
            activate: use_version::activate_key(ocx_toml),
        })
    };

    // The user's own choice: it needs no consent for the version, and it says nothing about `[self]`.
    if let Some(value) = variable.filter(|value| !value.is_empty()) {
        if value == "none" {
            return HookVersion::Running;
        }
        let Some(choice) = value.to_str().and_then(|text| text.parse::<OcxVersionSpec>().ok()) else {
            return HookVersion::Withheld(Withheld::BadVariable);
        };
        return if is_running(&choice, None) {
            HookVersion::Running
        } else {
            other(choice, None)
        };
    }

    let text = match use_version::declared_text(ocx_toml) {
        Found::Value(text) => text,
        Found::Damaged(damage) => {
            return HookVersion::Withheld(Withheld::Damaged {
                file: "ocx.toml",
                line: damage.line,
            });
        }
        Found::Absent | Found::Malformed => return HookVersion::Running,
    };
    // `none` parses as a tag and is no version of a project.
    if text == "none" {
        return HookVersion::Running;
    }
    let choice = text.parse::<OcxVersionSpec>().ok();
    let locked = match use_version::locked_self(ocx_lock) {
        // The read refuses a `[self]` with another digest than its text names, so the text is all to compare.
        Found::Value(locked) if locked.declared == text => locked,
        Found::Damaged(damage) => {
            return HookVersion::Withheld(Withheld::Damaged {
                file: "ocx.lock",
                line: damage.line,
            });
        }
        // A text this OCX cannot read, with no table written for it: the strict read reports it.
        Found::Value(_) | Found::Absent | Found::Malformed if choice.is_none() => return HookVersion::Running,
        Found::Value(_) | Found::Absent | Found::Malformed => return HookVersion::Withheld(Withheld::Drift),
    };
    // A form of a later release: the locked digest is the choice.
    let choice = choice.unwrap_or_else(|| OcxVersionSpec::Digest(locked.digest.clone()));
    if is_running(&choice, Some(&locked)) {
        return HookVersion::Running;
    }
    if !covers_version {
        return HookVersion::Withheld(Withheld::NoVersionConsent {
            version: locked.version,
        });
    }
    other(choice, Some(locked))
}

/// [`hook_version`] over the files of `project`.
async fn choose_version(
    file_structure: &file_structure::FileStructure,
    version: &str,
    project: &ProjectIdentity,
    evaluated: &ProjectConsent,
) -> Result<HookVersion, SessionError> {
    // An unreadable `ocx.toml` chooses nothing; the strict read reports it.
    let Ok(ocx_toml) = ocx_util::fs::read_bounded_async(&project.config_path, TOLERANT_READ_LIMIT).await else {
        return Ok(HookVersion::Running);
    };
    let ocx_lock = evaluated.lock_bytes.clone().unwrap_or_default();
    let covers_version = evaluated.covers_version;
    let file_structure = file_structure.clone();
    let version = version.to_owned();
    tokio::task::spawn_blocking(move || {
        let running = std::env::current_exe().ok();
        hook_version(
            ocx_env::OCX_USE_VERSION.get_os().as_deref(),
            &ocx_toml,
            &ocx_lock,
            covers_version,
            &|choice, locked| {
                running
                    .as_deref()
                    .is_some_and(|running| is_running_version(&file_structure, running, &version, choice, locked))
            },
        )
    })
    .await
    .map_err(|error| crate::error::file_error(&project.dir, std::io::Error::other(error)).into())
}

/// The project's consent stamp, read on a blocking hop. A join error fails closed to `None`: strictly less consent.
async fn read_stamp(key: &str) -> Option<ConsentStamp> {
    let key = key.to_owned();
    match tokio::task::spawn_blocking(move || consent::load(&key)).await {
        Ok(stamp) => stamp,
        Err(error) => {
            tracing::debug!("the consent-stamp read task failed: {error}");
            None
        }
    }
}

/// One info line per observed tool, never just the first: with direnv and mise both live, both lines appear.
pub fn yield_messages(yielded: &coexistence::Yield) -> Vec<String> {
    yielded
        .observed
        .iter()
        .map(|observation| {
            let signal = &observation.signal;
            match observation.tool {
                coexistence::Tool::Direnv => {
                    format!("ocx: direnv manages this directory ({signal}); applying the global toolchain only")
                }
                coexistence::Tool::Mise => {
                    format!("ocx: mise manages this directory ({signal}); applying the global toolchain only")
                }
            }
        })
        .collect()
}

/// Whether this prompt can answer from `stat`s alone, over the execution state.
// Only negative verdicts: caching `Activate` would make the state a consent input.
#[must_use]
pub fn state_is_stat_only(state: &ExecState, fingerprint: &str) -> bool {
    state.session.fp == fingerprint
        && matches!(
            state.session.verdict,
            Some(exec_state::Verdict::Inert | exec_state::Verdict::NoProject)
        )
}

/// The project-file `[env]` channel, gated on the clause that granted: the entries to apply, and
/// whether a declared `[env]` was withheld.
pub fn authorized_project_env(
    consent: ConsentProof,
    config: &ocx_project::ProjectConfig,
    config_path: &Path,
    groups: &[String],
) -> (Vec<Entry>, bool) {
    let declared = ocx_project::project_env_entries(config, config_path, groups);
    if consent.authorizes_project_env() {
        return (declared, false);
    }
    let withheld = !declared.is_empty();
    (Vec::new(), withheld)
}

/// The groups a project composes: the requested ones, or the default group when none are.
fn composed_groups(requested: &[String]) -> Vec<String> {
    if requested.is_empty() {
        vec![ocx_project::DEFAULT_GROUP.to_owned()]
    } else {
        requested.to_vec()
    }
}

/// What an `env`-mode project composes to.
struct ProjectEntries {
    entries: Vec<Entry>,
    env_withheld: bool,
    identities: Option<LaunchIdentities>,
    /// Bindings whose package is not on this machine.
    missing: Vec<String>,
}

/// Compose the consenting project's toolchain env, and report whether its own `[env]` was withheld.
// Never `load_project_with_lock`: it re-reads `ocx.lock` and resolves the global tier itself, so composition could diverge from what consent decided.
async fn project_entries(
    input: &SessionInput<'_>,
    consent: ConsentProof,
    project: &ProjectIdentity,
    config: &ocx_project::ProjectConfig,
    lock: ProjectLock,
    // The vetted home from `owned_project_home`, never a second `project_home` call: its `Err` would no-op the hook in every project.
    home: Option<file_structure::ToolchainHome>,
) -> Result<ProjectEntries, SessionError> {
    let groups = composed_groups(&input.groups);
    let (tools, roots) = local_roots(input, config, &lock, &groups).await?;
    let manager = input.manager.offline_view(input.local_index.clone());
    let (env, env_withheld) = authorized_project_env(consent, config, &project.config_path, &groups);
    // Heals exactly the groups it emits: the scope `compose_tool_set` was given.
    let toolchain = home.map(|home| {
        Box::new(crate::ToolchainLinks {
            pinned: crate::pinned_for_project(None, config),
            home,
            scope: file_structure::RenderStampScope::Project(project.dir.clone()),
            lock: lock.for_platform(Some(config), input.target),
            groups: groups.clone(),
        })
    });
    let no_patches = config.no_patches_repositories();
    let scope = crate::EnvScope::Project {
        no_patches: no_patches.clone(),
        env,
        toolchain,
    };
    let (mut entries, ..) = manager
        .resolve_env_with_attribution(&roots.roots, false, scope, input.target)
        .await?;
    reconcile_list_separators(entries.iter_mut())?;
    // The global tier's names are folded in by `next_state`, the one place both scopes are known.
    let identities = manager.launch_identities(&roots.roots, &no_patches);
    let missing = tools
        .iter()
        .filter(|tool| {
            roots
                .omitted
                .iter()
                .any(|omission| omission.identifier == tool.identifier)
        })
        .map(|tool| tool.binding.clone())
        .collect();
    Ok(ProjectEntries {
        entries,
        env_withheld,
        identities,
        missing,
    })
}

/// Compose both scopes and decide the project slot.
///
/// An `Err` must emit nothing at all: a partial plan lacking the project scope would revert it.
///
/// # Errors
///
/// [`SessionError::Lock`] when the consenting project's lock is absent or stale; otherwise
/// whatever the composition raised.
pub async fn session(input: SessionInput<'_>) -> Result<Outcome, SessionError> {
    let mut outcome = Outcome {
        session: SessionPath::new(input.file_structure),
        adds_ocx: input.composition != reconcile::Composition::default(),
        // Always consented (the user's own file): no consent gate may withhold or clear it.
        global: if input.composition.global {
            input.global.clone()
        } else {
            Vec::new()
        },
        project: Vec::new(),
        global_identities: input
            .composition
            .global
            .then(|| input.global_identities.clone())
            .flatten(),
        project_identities: None,
        owned_home: None,
        slot: None,
        resolved: input.project.is_some(),
        inert: false,
        global_only: false,
        spelled_for: None,
        messages: Vec::new(),
        unsettled: false,
        asked: false,
        unanswered: None,
        refused: false,
    };

    let shell_config = input.config.shell.as_ref();
    // Not `log::warn!`: the shims discard stderr.
    if let Some(reason) = shell_config.and_then(|shell| shell.consent_strip_reason.as_ref()) {
        outcome.messages.push(format!("ocx: {reason}"));
    }

    // Before consent and before any file is opened: a scope the composition omits is never evaluated.
    let Some(project) = input.project.filter(|_| input.composition.project.is_some()) else {
        return Ok(outcome);
    };

    // A pinned shell ignores the working directory, so what manages that directory has no say.
    // A yield leaves `slot` at `None`, so the retirement rule retires the project's recorded entries.
    if !input.pinned {
        let yielded = coexistence::detect(&project.dir);
        if !yielded.observed.is_empty() {
            outcome.messages.extend(yield_messages(&yielded));
            return Ok(outcome);
        }
    }

    let whitelist = effective_consent(shell_config);
    let evaluated = evaluate_consent(&whitelist, project).await;

    let Some(consent_proof) = ConsentProof::of(evaluated.decision()) else {
        outcome.inert = true;
        outcome.messages.push(format!(
            "ocx: {dir} is not activated; run `ocx shell allow` to consent, or `ocx shell state` to see why",
            dir = project.dir.display(),
        ));
        return Ok(outcome);
    };
    let lock_path = lock_path_for(&project.config_path);
    let contributed = project_contribution(&input, consent_proof, project, &lock_path, evaluated, &mut outcome).await;
    if let Err(error) = contributed {
        // Leaving means leaving: only the project the state records, and a pinned one, keep their layer.
        if input.pinned || input.recorded == Some(project.key.as_str()) {
            return Err(error);
        }
        outcome.messages.push(refusal_line(&error));
        outcome.refused = true;
        return Ok(outcome);
    }
    outcome.slot = Some(project.clone());
    Ok(outcome)
}

/// What one consenting project contributes to this prompt, from the OCX version it or the user chose.
// Every read of `ocx.toml` stays here, behind `consent`; hoisted into `session`, only statement order would gate it.
async fn project_contribution(
    input: &SessionInput<'_>,
    consent: ConsentProof,
    project: &ProjectIdentity,
    lock_path: &Path,
    evaluated: ProjectConsent,
    outcome: &mut Outcome,
) -> Result<(), SessionError> {
    match choose_version(input.file_structure, input.version, project, &evaluated).await? {
        HookVersion::Running => {
            let lock = evaluated.into_lock();
            running_version_contribution(input, consent, project, lock_path, lock, outcome).await
        }
        HookVersion::Other(other) => {
            other_version_contribution(input, consent, project, &other, lock_path, &evaluated, outcome).await
        }
        HookVersion::Withheld(why) => {
            // Still owned, so what an earlier prompt put on `PATH` from this home is removed.
            let home = owned_project_home(input, project, outcome).await;
            outcome.owned_home = home.map(|home| home.root().to_path_buf());
            outcome.messages.push(why.hint(&project.dir));
            Ok(())
        }
    }
}

/// The project part of a version that is not the running one, per its `activate` mode.
///
/// The files may be written for that version, so nothing here needs them to parse in this one.
async fn other_version_contribution(
    input: &SessionInput<'_>,
    consent: ConsentProof,
    project: &ProjectIdentity,
    other: &OtherVersion,
    lock_path: &Path,
    evaluated: &ProjectConsent,
    outcome: &mut Outcome,
) -> Result<(), SessionError> {
    let home = owned_project_home(input, project, outcome).await;
    outcome.owned_home = home.as_ref().map(|home| home.root().to_path_buf());

    let mode = match &other.activate {
        _ if input.pinned => ActivateMode::Env,
        ActivateKey::Absent => resolve_activate(None),
        ActivateKey::Known(mode) => resolve_activate(Some(*mode)),
        // Never the floor, which is the widest mode, nor the variable, which the file outranks.
        ActivateKey::Unknown(value) => {
            let why = Withheld::UnknownActivate { value: value.clone() };
            outcome.messages.push(why.hint(&project.dir));
            return Ok(());
        }
    };
    match mode {
        ActivateMode::None => {}
        ActivateMode::Bin => {
            let Some(home) = home else { return Ok(()) };
            // Best effort, as in `other_identities`: a file this OCX cannot read skips no tool.
            let config = ocx_project::ProjectConfig::from_path(&project.config_path).await.ok();
            let lock = evaluated
                .lock()
                .map(|lock| lock.for_platform(config.as_ref(), input.target));
            match bin_mode_entry(input, project, &home, lock.as_ref()).await? {
                Some(bin) => outcome.project.extend(path_entry(&bin)),
                None => outcome.messages.push(unrendered_hint(&project.dir)),
            }
        }
        ActivateMode::Env => reported_contribution(input, consent, project, other, lock_path, evaluated, outcome).await,
    }
    Ok(())
}

/// `live` minus what earlier prompts wrote for the scopes composed again; `kept` keeps the project's.
fn without_hook_writes(previous: &ExecState, live: &Env, kept: bool) -> Env {
    let mut caller = live.clone();
    for record in previous.applied.iter().rev() {
        let recomposed =
            composed_scope(&record.owner).is_some_and(|scope| scope == exec_state::ScopeId::Global || !kept);
        if recomposed {
            exec_state::revert(&mut caller, record);
        }
    }
    caller
}

/// Why another version gave no report; each carries the hint.
enum NoReport {
    NotAsked(String),
    /// Asked without result; asking again costs as much.
    Unanswered(String),
    /// A signal ended the wait.
    Interrupted(String),
}

/// How long the prompt waits for another OCX to report a project's environment.
const REPORT_LIMIT: Duration = Duration::from_secs(5);

/// One row of the environment report of an OCX.
#[derive(Debug, Clone)]
pub struct ReportedEntry {
    pub entry: Entry,
    /// Declared by the project file itself, so it names no package.
    pub of_project: bool,
}

/// The command line that asks another OCX for the environment of `project_file`; every later OCX answers it.
#[must_use]
pub fn environment_question(project_file: &Path, groups: &[String]) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = vec!["--offline".into(), "--project".into(), project_file.into()];
    arguments.extend(["--format", "json", "env", "--no-pull"].map(OsString::from));
    for group in groups {
        arguments.extend([OsString::from("-g"), group.into()]);
    }
    arguments
}

/// Reads what `ocx --format json env` prints, in any version from 0.7.0 on: unknown fields are ignored.
///
/// `None` when it cannot be read, which an unknown `kind` is enough for.
#[must_use]
pub fn read_env_report(report: &[u8]) -> Option<Vec<ReportedEntry>> {
    #[derive(serde::Deserialize)]
    struct Report {
        items: Vec<Row>,
    }
    #[derive(serde::Deserialize)]
    struct Row {
        key: String,
        value: String,
        kind: ModifierKind,
        separator: Option<String>,
        package: Option<String>,
    }

    let report: Report = serde_json::from_slice(report).ok()?;
    let entries = report.items.into_iter().map(|row| ReportedEntry {
        of_project: row.package.is_none(),
        entry: Entry {
            key: row.key,
            value: row.value,
            kind: row.kind,
            separator: row.separator,
            package: row
                .package
                .and_then(|text| ocx_oci::PackageRef::parse(&text).ok()?.try_into().ok()),
        },
    });
    Some(entries.collect())
}

/// What the prompt applies of another OCX's report, and whether a project variable was withheld.
///
/// The program is proven to be OCX, but a stranger's lock file may have chosen it: a project variable needs the
/// same consent as one this OCX reads itself, and no row may configure OCX or name something else than a variable.
fn admitted_entries(rows: Vec<ReportedEntry>, consent: ConsentProof) -> (Vec<Entry>, bool) {
    let mut withheld = false;
    let entries = rows
        .into_iter()
        .filter(|row| {
            let key = &row.entry.key;
            if ocx_env::is_reserved_ocx_key(key) || !ocx_env::is_valid_env_key(key) {
                return false;
            }
            let refused = row.of_project && !consent.authorizes_project_env();
            withheld |= refused;
            !refused
        })
        .map(|row| row.entry)
        .collect();
    (entries, withheld)
}

/// The command the hint names when the asked version gave no report.
///
/// Its data errors need no pull: a new lock mends a stale one, and `ocx env` shows the cause of any other.
fn advice(error: &std::io::Error) -> &'static str {
    #[derive(serde::Deserialize)]
    struct Document {
        error: Body,
    }
    #[derive(serde::Deserialize)]
    struct Body {
        detail: Option<String>,
    }

    let ended = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<crate::launch::EndedWith>());
    match ended {
        Some(ended) if ended.0.code() == Some(ocx_exit::ExitCode::DataError as i32) => {
            // Unknown fields are ignored and an unreadable document is no error: a later OCX prints it.
            let document = serde_json::from_slice::<Document>(&ended.1).ok();
            match document.and_then(|document| document.error.detail).as_deref() {
                Some("lock_stale") => "ocx lock",
                _ => "ocx env",
            }
        }
        _ => "ocx pull",
    }
}

/// Asks the OCX of `other`'s version for the project's environment, as `caller` holds it.
async fn report_of_version(
    input: &SessionInput<'_>,
    project: &ProjectIdentity,
    other: &OtherVersion,
    caller: Env,
) -> Result<Vec<ReportedEntry>, NoReport> {
    let dir = project.dir.display();
    let (choice, locked) = match &other.locked {
        Some(locked) => (
            OcxVersionSpec::Digest(locked.digest.clone()),
            Some(locked.version.as_str()),
        ),
        None => (other.choice.clone(), None),
    };
    let version = locked.map_or_else(|| other.choice.to_string(), str::to_owned);
    // The offline view: a prompt neither downloads nor asks a registry.
    let selected = input
        .manager
        .offline_view(input.local_index.clone())
        .ensure_ocx(&choice, Lookup::Ordinary, locked)
        .await
        .map_err(|error| {
            NoReport::NotAsked(match error.kind {
                UseVersionErrorKind::NotInstalled { .. } => {
                    format!("ocx: {dir}: ocx {version} is not installed; run `ocx pull` here")
                }
                // No pull mends a damaged package, and its text says no more than what is wrong.
                UseVersionErrorKind::StartFailed { .. } => {
                    let way_out = ChoiceSource::Variable.way_out();
                    format!("ocx: {dir}: {error}; no project tools; {way_out}")
                }
                _ => format!("ocx: {dir}: {error}; no project tools"),
            })
        })?;

    let arguments = environment_question(&project.config_path, &input.groups);
    let directory = ocx_env::current_dir().unwrap_or_else(|_| project.dir.clone());
    let marked = OcxVersionSpec::Digest(selected.digest);
    let environment = caller.into_iter().collect();
    let report = crate::launch::query_ocx_report(
        &selected.program,
        &arguments,
        &directory,
        environment,
        &marked,
        REPORT_LIMIT,
    )
    .await
    .map_err(|error| {
        if error.kind() == std::io::ErrorKind::Interrupted {
            NoReport::Interrupted(format!("ocx: {dir}: ocx {version} was interrupted; no project tools"))
        } else {
            let command = advice(&error);
            NoReport::Unanswered(format!(
                "ocx: {dir}: ocx {version} reported no tools ({error}); run `{command}` here"
            ))
        }
    })?;
    read_env_report(&report).ok_or_else(|| {
        NoReport::Unanswered(format!(
            "ocx: {dir}: ocx {version} printed an environment that cannot be read; no project tools"
        ))
    })
}

/// The project part as the OCX of another version reports it.
async fn reported_contribution(
    input: &SessionInput<'_>,
    consent: ConsentProof,
    project: &ProjectIdentity,
    other: &OtherVersion,
    lock_path: &Path,
    evaluated: &ProjectConsent,
    outcome: &mut Outcome,
) {
    if let Some(hint) = input.unanswered {
        outcome.unanswered = Some(hint.to_owned());
        outcome.messages.push(hint.to_owned());
        return;
    }
    // A `default` an earlier prompt wrote would else count as the user's, and the report would leave it out.
    let mut caller = without_hook_writes(input.previous, &Env::new(), false);
    let global = settle_entries(outcome.global.clone(), |key| caller.get(key).is_some());
    caller.apply_entries(&global);
    let answer = report_of_version(input, project, other, caller).await;
    outcome.asked = !matches!(answer, Err(NoReport::NotAsked(_)));
    // A lock replaced while the other OCX read it: the answer may describe one that has no consent.
    let now = ocx_util::fs::read_bounded_async(lock_path, TOLERANT_READ_LIMIT)
        .await
        .ok();
    if now != evaluated.lock_bytes {
        outcome.unsettled = true;
        return;
    }
    let answer = answer.map_err(|none| match none {
        NoReport::NotAsked(hint) => hint,
        NoReport::Unanswered(hint) => {
            outcome.unanswered = Some(hint.clone());
            hint
        }
        NoReport::Interrupted(hint) => {
            outcome.unsettled = true;
            hint
        }
    });
    let admitted = answer.and_then(|rows| {
        let (mut entries, withheld) = admitted_entries(rows, consent);
        reconcile_list_separators(entries.iter_mut())
            .map_err(|error| format!("ocx: {dir}: {error}; no project tools", dir = project.dir.display()))?;
        Ok((entries, withheld))
    });
    match admitted {
        Err(hint) => outcome.messages.push(hint),
        Ok((entries, withheld)) => {
            outcome.project = entries;
            outcome.project_identities = other_identities(input, project, evaluated.lock()).await;
            if withheld {
                outcome.messages.push(withheld_env_hint(&project.dir));
            }
        }
    }
}

/// The launch names of the tools of a project whose version is not the running one, when this OCX reads its files.
async fn other_identities(
    input: &SessionInput<'_>,
    project: &ProjectIdentity,
    lock: Option<&ProjectLock>,
) -> Option<LaunchIdentities> {
    if !input.manager.patch_tier_active() {
        return None;
    }
    let identities = async {
        let config = ocx_project::ProjectConfig::from_path(&project.config_path).await.ok()?;
        let groups = composed_groups(&input.groups);
        let (_, roots) = local_roots(input, &config, lock?, &groups).await.ok()?;
        input
            .manager
            .launch_identities(&roots.roots, &config.no_patches_repositories())
    }
    .await;
    if identities.is_none() {
        log::debug!(
            "no names for the patch rules: the lock of '{}' was not read by this OCX",
            project.dir.display()
        );
    }
    identities
}

/// The lock's tools in `groups` that this platform needs, and the installed packages among them.
async fn local_roots(
    input: &SessionInput<'_>,
    config: &ocx_project::ProjectConfig,
    lock: &ProjectLock,
    groups: &[String],
) -> Result<(Vec<ocx_project::ResolvedTool>, crate::composer::ComposeRoots), SessionError> {
    use crate::composer::{ComposeRequest, Materialization};

    let tools = ocx_project::compose_tool_set(config, Some(lock), groups, &[], input.target)?;
    let requests: Vec<ComposeRequest> = tools
        .iter()
        .map(|tool| ComposeRequest {
            identifier: tool.identifier.clone(),
            mode: ocx_project::lazy_mode_for_tool(config, &tool.identifier, None, None),
        })
        .collect();
    // `LocalOnly`: a prompt must never block on the network.
    let manager = input.manager.offline_view(input.local_index.clone());
    let roots = manager
        .compose_roots(&requests, input.target, Materialization::LocalOnly, input.concurrency)
        .await?;
    Ok((tools, roots))
}

/// The hint for a `namespaces` grant, which covers packages only.
fn withheld_env_hint(dir: &Path) -> String {
    format!(
        "ocx: {dir}: its [env] is not applied - a namespaces grant covers packages only; run `ocx pull` here once, \
         or add the directory to `[shell.consent] paths`",
        dir = dir.display(),
    )
}

/// The `bin`-mode hint. It goes to the messages, not to `log::debug!`: every emitted hook discards stderr.
fn unrendered_hint(dir: &Path) -> String {
    format!(
        "ocx: {dir}: its toolchain has not been rendered for this lock; run `ocx pull` here",
        dir = dir.display(),
    )
}

/// The project part as the running OCX composes it.
async fn running_version_contribution(
    input: &SessionInput<'_>,
    consent: ConsentProof,
    project: &ProjectIdentity,
    lock_path: &Path,
    lock: Option<ProjectLock>,
    outcome: &mut Outcome,
) -> Result<(), SessionError> {
    let config = ocx_project::ProjectConfig::from_path(&project.config_path).await?;

    // Owned in every mode, not only `bin`, or a `bin → none` switch strands `<home>/bin` on `PATH`.
    let home = owned_project_home(input, project, outcome).await;
    outcome.owned_home = home.as_ref().map(|home| home.root().to_path_buf());

    // `ocx shell` composes the environment; a `bin` or `none` mode only shapes the per-prompt hook.
    let mode = if input.pinned {
        ActivateMode::Env
    } else {
        activate_mode(&config)
    };
    match mode {
        ActivateMode::None => {}

        ActivateMode::Bin => {
            let Some(home) = home else { return Ok(()) };
            let lock = current_lock(lock, &config, lock_path)?;
            match bin_mode_entry(input, project, &home, &lock.for_platform(Some(&config), input.target)).await? {
                Some(bin) => outcome.project.extend(path_entry(&bin)),
                None => outcome.messages.push(unrendered_hint(&project.dir)),
            }
        }

        ActivateMode::Env => {
            let lock = current_lock(lock, &config, lock_path)?;
            let composed = project_entries(input, consent, project, &config, lock, home).await?;
            outcome.project = composed.entries;
            outcome.project_identities = composed.identities;
            outcome
                .messages
                .extend(not_installed_line(&project.config_path, composed.missing).await);
            if composed.env_withheld {
                outcome.messages.push(withheld_env_hint(&project.dir));
            }
        }
    }
    Ok(())
}

/// The project's home when ocx may own it; `None`, never an error, which widens no deletion authority.
///
/// A symlinked home must be refused before it becomes an owned prefix, or a repository
/// linking `.ocx/toolchain` to `/` deletes the user's whole `PATH` each prompt. An `Err` would
/// make `session` emit nothing, so one bad `toolchain_dir` would no-op every project.
async fn owned_project_home(
    input: &SessionInput<'_>,
    project: &ProjectIdentity,
    outcome: &mut Outcome,
) -> Option<file_structure::ToolchainHome> {
    let home = match project_home(input.config, &project.dir).await {
        Ok(home) => home,
        Err(error) => {
            outcome.messages.push(format!(
                "ocx: {dir}: its toolchain home is unusable ({error}); no toolchain is activated here",
                dir = project.dir.display(),
            ));
            return None;
        }
    };

    let scope = file_structure::RenderStampScope::Project(project.dir.clone());
    let probe = home.clone();
    let refusal = match tokio::task::spawn_blocking(move || {
        crate::tasks::render_toolchain::refuse_symlinked_home(&scope, &probe)
    })
    .await
    {
        Ok(verdict) => verdict.err(),
        // A dead hop is no evidence the tree is safe: own nothing.
        Err(error) => Some(crate::error::file_error(home.root(), std::io::Error::other(error))),
    };
    match refusal {
        None => Some(home),
        Some(error) => {
            outcome.messages.push(format!(
                "ocx: {dir}: its toolchain home is not a tree ocx can own ({error}); no toolchain is activated here",
                dir = project.dir.display(),
            ));
            None
        }
    }
}

/// The project's resolved toolchain home.
///
/// # Errors
///
/// The `toolchain_dir` funnel's refusal (exit 78), or the canonicalisation's I/O failure.
// Re-runs the `toolchain_dir` funnel from `Config`: a bare root-path parameter would bypass
// `ToolchainRoot`'s validation.
async fn project_home(config: &Config, project_dir: &Path) -> Result<file_structure::ToolchainHome, SessionError> {
    let config = config.clone();
    let owned_dir = project_dir.to_path_buf();
    match tokio::task::spawn_blocking(move || {
        let root = ocx_config::ToolchainRoot::resolve(&config).map_err(ocx_config::error::Error::from)?;
        ocx_project::resolve_toolchain_home(&owned_dir, root.as_ref())
    })
    .await
    {
        Ok(home) => Ok(home?),
        Err(error) => Err(crate::error::file_error(project_dir, std::io::Error::other(error)).into()),
    }
}

/// The lock the two lock-reading modes need, current with `config`.
///
/// # Errors
///
/// [`LockCurrency::Missing`] (reachable under a `paths` grant), or [`LockCurrency::Stale`] when
/// the lock no longer binds to `ocx.toml`.
fn current_lock(
    lock: Option<ProjectLock>,
    config: &ocx_project::ProjectConfig,
    lock_path: &Path,
) -> Result<ProjectLock, SessionError> {
    let Some(lock) = lock else {
        return Err(LockCurrency::Missing {
            path: lock_path.to_path_buf(),
        }
        .into());
    };
    if !lock.is_current(config) {
        return Err(LockCurrency::Stale {
            lock_path: lock_path.to_path_buf(),
        }
        .into());
    }
    Ok(lock)
}

/// Resolve the `activate` ladder (`file ▸ environment ▸ floor`) for one toolchain tier; the only
/// resolver, so no tier carries a second floor (`adr_toolchain_activation.md` § Rationale from code: activation).
pub fn activate_mode(config: &ocx_project::ProjectConfig) -> ocx_project::activate::ActivateMode {
    resolve_activate(config.activate)
}

/// [`activate_mode`] over the file's value alone.
fn resolve_activate(file: Option<ActivateMode>) -> ActivateMode {
    ocx_project::ladder::Ladder {
        cli: None,
        file,
        // Weakest tier; `from_env` makes an unrecognised value absent rather than the floor.
        environment: ocx_project::activate::ActivateMode::from_env(),
    }
    .resolve(ocx_project::activate::ACTIVATE_FLOOR)
}

/// The render-stamp gate: does `bin_dir` hold exactly what `stamp` recorded, in both directions?
/// Any unreadable or odd condition is a mismatch (`adr_toolchain_activation.md` § Rationale from code: activation).
pub(crate) async fn bin_stamp_matches(bin_dir: &Path, stamp: &file_structure::RenderStamp) -> bool {
    let bin_dir = bin_dir.to_path_buf();
    let recorded = stamp.bin_fingerprint.clone();
    match tokio::task::spawn_blocking(move || bin_matches_recorded(&bin_dir, &recorded)).await {
        Ok(matched) => matched,
        Err(error) => {
            tracing::debug!("the render-stamp comparison task failed: {error}");
            false
        }
    }
}

/// [`bin_stamp_matches`]' blocking half.
fn bin_matches_recorded(bin_dir: &Path, recorded: &BTreeMap<String, file_structure::BinEntryStamp>) -> bool {
    // `read_dir` follows a symlinked `bin/`, which would put a directory outside the home on `PATH`.
    if std::fs::symlink_metadata(bin_dir).is_ok_and(|metadata| metadata.is_symlink()) {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(bin_dir) else {
        return false;
    };

    let mut seen = 0usize;
    for entry in entries {
        let Ok(entry) = entry else {
            return false;
        };
        // An on-disk entry the stamp does not name is a mismatch (a force-committed extra file).
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return false;
        };
        let Some(recorded) = recorded.get(&name) else {
            return false;
        };

        // Never `metadata`: following a link reads through a repository-controlled target.
        let path = entry.path();
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            return false;
        };
        if !metadata.is_file() {
            return false;
        }

        // `(size, file id)` picks what to hash, never what to trust; never mtime, which an in-place overwrite forges.
        let stat_pair = file_structure::BinEntryStamp::from_metadata(&path, &metadata, recorded.content_hash.clone());
        if stat_pair.file_id.is_some() && stat_pair == *recorded {
            seen += 1;
            continue;
        }

        let Some(hashed) = file_structure::BinEntryStamp::of_file(&path, &metadata) else {
            return false;
        };
        if hashed.content_hash != recorded.content_hash {
            return false;
        }
        seen += 1;
    }

    // Every recorded name met: each entry matched a distinct key, as `read_dir` yields no name twice.
    seen == recorded.len()
}

/// This project's stamp, never `Global`; `read` runs on the blocking pool and any failure reads as absent.
async fn read_project_stamp<T: Send + 'static>(
    input: &SessionInput<'_>,
    project: &ProjectIdentity,
    read: fn(&file_structure::StateStore, file_structure::RenderStampTarget<'_>) -> Option<T>,
) -> Option<T> {
    let state = input.file_structure.state.clone();
    let key = project.key.clone();
    match tokio::task::spawn_blocking(move || read(&state, file_structure::RenderStampTarget::Project(&key))).await {
        Ok(stamp) => stamp,
        Err(error) => {
            tracing::debug!("the render-stamp read task failed: {error}");
            None
        }
    }
}

/// The v2 gate: the stamp is this home's and project's, `active` names exactly `shells/<shell_dir>`, and that
/// directory holds what the stamp recorded. Never a name pattern, so a complete sibling directory is refused.
async fn v2_gate_passes(
    input: &SessionInput<'_>,
    project: &ProjectIdentity,
    home: &file_structure::ToolchainHome,
    scope: &file_structure::RenderStampScope,
) -> bool {
    let Some(stamp) = read_project_stamp(input, project, file_structure::StateStore::render_stamp_v2).await else {
        return false;
    };
    if stamp.home != home.root() || stamp.scope != *scope {
        return false;
    }
    // `active_target_name` rejects an illegal component in the stamp's own text before it is joined onto a path.
    if home.active_target_name().as_deref() != Some(stamp.shell_dir.as_str()) || !home.active_is_valid(&stamp.shell_dir)
    {
        return false;
    }
    let directory = home.render_dir(&stamp.shell_dir);
    let recorded = stamp.bin_fingerprint;
    match tokio::task::spawn_blocking(move || crate::tasks::render_toolchain::directory_matches(&directory, &recorded))
        .await
    {
        Ok(matched) => matched,
        Err(error) => {
            tracing::debug!("the v2 render-stamp comparison task failed: {error}");
            false
        }
    }
}

/// The v1 gate, as an older ocx wrote it: `active` names `shells/default` and its `bin/` matches the v1 stamp.
async fn v1_gate_passes(
    input: &SessionInput<'_>,
    project: &ProjectIdentity,
    home: &file_structure::ToolchainHome,
    scope: &file_structure::RenderStampScope,
) -> bool {
    let Some(stamp) = read_project_stamp(input, project, file_structure::StateStore::render_stamp).await else {
        return false;
    };
    if stamp.home != home.root() || stamp.scope != *scope {
        return false;
    }
    // The returned `bin()` resolves through `active`, so a repointed link puts any directory on `PATH`.
    if !home.active_is_valid(file_structure::DEFAULT_SHELL) {
        return false;
    }
    // The physical directory: through `active`, the gate judges whatever `active` names.
    bin_stamp_matches(&home.shell_bin(file_structure::DEFAULT_SHELL), &stamp).await
}

/// The `bin`-mode arm: the project `PATH` entry, or `None` for the caller's hint.
///
/// Step order is the contract, and this path never prunes: a prompt-time delete would run in an
/// attacker-writable tree before every command (`adr_toolchain_activation.md` § Rationale from code: activation).
///
/// `lock` is `None` when this OCX cannot parse it, and then nothing is healed: the digests to link are unknown.
///
/// # Errors
///
/// Only what the heal raises (a lock group key that cannot become a path component, exit 78).
pub(crate) async fn bin_mode_entry<'a>(
    input: &SessionInput<'_>,
    project: &ProjectIdentity,
    home: &file_structure::ToolchainHome,
    lock: impl Into<Option<&'a PlatformLock>>,
) -> Result<Option<PathBuf>, SessionError> {
    use file_structure::RenderStampScope;

    // 1. Identity before content, both halves: two projects colliding in `name_for_path` share a home and stamp.
    let scope = RenderStampScope::Project(project.dir.clone());

    // 2. v2 first, then v1 exactly as before: an older ocx that rendered last leaves `active` on `shells/default`.
    if !v2_gate_passes(input, project, home, &scope).await && !v1_gate_passes(input, project, home, &scope).await {
        return Ok(None);
    }

    // 4. Heal after the gate, default group only: the stamp covers no other group's links.
    let Some(lock) = lock.into() else {
        return Ok(Some(home.bin()));
    };
    let groups = [ocx_project::DEFAULT_GROUP.to_owned()];
    let healed =
        crate::tasks::render_toolchain::heal_links(input.file_structure, home, &scope, lock, &groups, input.target)
            .await
            .map_err(crate::Error::from)?;

    // 5. A refused heal means a symlinked home or `bin/`; `Some` would put the relocated `bin/` on `PATH`.
    if let HealOutcome::Refused { reason } = healed {
        tracing::debug!(
            "the toolchain home '{}' was not healed and is not exposed: {reason}",
            home.root().display()
        );
        return Ok(None);
    }

    Ok(Some(home.bin()))
}

// -- The session token: which shell process owns the session records -------------

/// The shell process the hook runs for: its pid, and its start time where ocx can read one cheaply.
///
/// `None` in place of a [`ShellProcess`] is token-less mode, the hook of an older emission or an
/// older `env.nu` shim that passes no `--shell-pid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellProcess {
    pid: u32,
    started: Option<u64>,
}

impl ShellProcess {
    /// A shell whose start time is already known, or known to be unreadable.
    #[must_use]
    pub fn new(pid: u32, started: Option<u64>) -> Self {
        Self { pid, started }
    }

    /// The shell `pid` names, with its start time read where the platform allows.
    pub async fn resolve(pid: u32) -> Self {
        Self::new(pid, process_start_time(pid).await)
    }

    /// The identity this shell writes into `session.token` when it claims the session.
    #[must_use]
    pub fn token(&self) -> SessionToken {
        SessionToken {
            pid: self.pid,
            started: self.started,
        }
    }
}

/// How the recorded token stands against the shell running the hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenStanding {
    /// No shell claimed the session yet.
    Unclaimed,
    /// This shell's token, or any token while the hook runs token-less.
    Own,
    /// Another shell instance's token: a tmux or IDE snapshot, a nested shell, a reused pid.
    Foreign,
}

/// What [`claim_session`] did to the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// The session is this shell's already, or the hook is token-less and found nothing to claim.
    Held,
    /// An unclaimed state; this shell wrote its token.
    Claimed,
    /// Session records found under `FollowCwd` with no claim: retagged inherited, then claimed.
    RetaggedUnclaimed,
    /// Another shell's token: its records retagged inherited, the cache reset, this shell's token written.
    RetaggedForeign,
}

/// Classify `recorded` against `shell`.
///
/// A token without `started` is foreign whenever this shell's start time is readable, since a
/// start-less token cannot tell a reused pid from the original. Where no start time is readable
/// the pid alone decides, and a reused pid then passes for this shell (a named residual).
#[must_use]
pub fn token_standing(recorded: Option<&SessionToken>, shell: Option<&ShellProcess>) -> TokenStanding {
    let Some(recorded) = recorded else {
        return TokenStanding::Unclaimed;
    };
    let Some(shell) = shell else {
        return TokenStanding::Own;
    };
    if recorded.pid != shell.pid {
        return TokenStanding::Foreign;
    }
    match (recorded.started, shell.started) {
        (Some(recorded), Some(own)) if recorded == own => TokenStanding::Own,
        (Some(_), Some(_)) | (None, Some(_)) => TokenStanding::Foreign,
        (_, None) => TokenStanding::Own,
    }
}

/// Whether any record or identity record is session-owned.
fn holds_session_records(state: &ExecState) -> bool {
    let is_session = |owner: &Owner| matches!(owner, Owner::Session { .. });
    state.applied.iter().any(|record| is_session(&record.owner))
        || state
            .replay
            .launch_identities
            .iter()
            .any(|record| is_session(&record.owner))
}

/// Settle who owns the session before the hook composes anything.
///
/// A foreign token retags every session record and identity inherited, resets the session cache,
/// sets the selection to `FollowCwd` and claims. An unclaimed `FollowCwd` state holding session
/// records retags them before the claim: only `ocx shell` writes them, always `Pinned`, so under
/// `FollowCwd` with no claim they are foreign or forged. An unclaimed `Pinned` state is claimed as it
/// stands. A token-less hook (`shell` is `None`) never claims, never retags and never finds a token foreign.
pub fn claim_session(state: &mut ExecState, shell: Option<&ShellProcess>) -> Claim {
    match token_standing(state.session.token.as_ref(), shell) {
        TokenStanding::Own => Claim::Held,
        TokenStanding::Foreign => {
            // Retag reads the selection and the project hint, so it runs before either is reset.
            state.retag_sessions();
            state.selection = Selection::FollowCwd;
            state.session = SessionCache {
                token: shell.map(ShellProcess::token),
                ..SessionCache::default()
            };
            Claim::RetaggedForeign
        }
        TokenStanding::Unclaimed => {
            // A token-less hook never claims, so an unclaimed state would be retagged on every prompt.
            let retag =
                shell.is_some() && matches!(state.selection, Selection::FollowCwd) && holds_session_records(state);
            if retag {
                state.retag_sessions();
            }
            state.session.token = shell.map(ShellProcess::token);
            match (retag, shell) {
                (true, _) => Claim::RetaggedUnclaimed,
                (false, Some(_)) => Claim::Claimed,
                (false, None) => Claim::Held,
            }
        }
    }
}

/// The hook's desired composition under `FollowCwd` for the project the working directory resolved.
///
/// Subtracts what `inherited_scopes` already holds; `Pinned` sessions recompose their tier's
/// consented groups instead and never ask this.
#[must_use]
pub fn follow_cwd_composition(state: &ExecState, project: Option<&ProjectIdentity>) -> reconcile::Composition {
    reconcile::desired_composition(&state.inherited_scopes, project.map(|identity| identity.dir.as_path()))
}

/// The start time of process `pid` in clock ticks since boot: field 22 of `/proc/<pid>/stat`.
///
/// `None` when the file is unreadable or malformed.
#[cfg(target_os = "linux")]
pub async fn process_start_time(pid: u32) -> Option<u64> {
    let stat = tokio::fs::read(format!("/proc/{pid}/stat")).await.ok()?;
    parse_proc_start_time(&String::from_utf8_lossy(&stat))
}

/// No cheap reader on this platform: the pid alone identifies the shell.
#[cfg(not(target_os = "linux"))]
pub async fn process_start_time(_pid: u32) -> Option<u64> {
    None
}

/// Field 22 of a `/proc/<pid>/stat` line.
///
/// The command name (field 2) is parenthesised and may hold spaces and parentheses, so the fields
/// are counted from the last `)`: a hostile name cannot shift them.
#[cfg(any(target_os = "linux", test))]
fn parse_proc_start_time(stat: &str) -> Option<u64> {
    let after_name = &stat[stat.rfind(')')? + 1..];
    // Field 3 (the state) is the first one after the name, so field 22 is the 20th.
    after_name.split_ascii_whitespace().nth(19)?.parse().ok()
}

/// The digest [`exec_state::Session::messages_fp`] records for one prompt's diagnostics; empty for none.
// Length-prefixed, or `["ab", "c"]` and `["a", "bc"]` digest alike.
fn messages_fingerprint(messages: &[String]) -> String {
    use sha2::Digest as _;

    if messages.is_empty() {
        return String::new();
    }
    let mut hasher = sha2::Sha256::new();
    for message in messages {
        hasher.update((message.len() as u64).to_le_bytes());
        hasher.update(message.as_bytes());
    }
    hex::encode(hasher.finalize())[..16].to_owned()
}

// -- The pinned selection, and the execution state the hook records --------------------------

/// The `session.fp` of a prompt that did not finish: no fold produces it, so the next prompt runs in full,
/// and it is not empty, so that prompt is not a shell's first.
const UNFINISHED_FINGERPRINT: &str = "refused";

/// The project a pinned project tier names, probed without opening any file.
///
/// The directory comes from the received state, so it is untrusted: consent has to run before
/// `ocx.toml` is parsed, and consent itself reads `ocx.lock`. One `lstat` pair therefore refuses
/// anything that is not a regular file, a FIFO or a symlink included, before either is opened.
/// `None` means the layer cannot be refreshed and stays as it is.
pub async fn pinned_identity(tier: &PinnedTier) -> Option<ProjectIdentity> {
    let PinnedTier::Project { dir } = tier else {
        return None;
    };
    // Joined onto a relative `dir`, `ocx.toml` would name a file under the hook's working directory.
    if !dir.is_absolute() {
        return None;
    }
    let config = dir.join("ocx.toml");
    let regular = |metadata: &std::fs::Metadata| metadata.file_type().is_file();
    if !tokio::fs::symlink_metadata(&config).await.is_ok_and(|m| regular(&m)) {
        return None;
    }
    // An absent lock is consent's own business (a `paths` grant reaches it); only a non-file is refused.
    match tokio::fs::symlink_metadata(lock_path_for(&config)).await {
        Ok(metadata) if !regular(&metadata) => return None,
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return None,
        Ok(_) | Err(_) => {}
    }
    ProjectIdentity::resolve(config).await.ok()
}

/// The notice owed when a pinned project tier's `ocx.toml` is gone; `None` while it is there.
///
/// The layer stays either way. `NotFound` only: a config that exists but cannot be read is another
/// condition and keeps its silence.
pub async fn vanished_pin_notice(tier: &PinnedTier) -> Option<String> {
    let PinnedTier::Project { dir } = tier else {
        return None;
    };
    if !dir.is_absolute() {
        return None;
    }
    match tokio::fs::symlink_metadata(dir.join("ocx.toml")).await {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(format!(
            "ocx: pinned project {} no longer has an ocx.toml; keeping its layer",
            printable(&dir.to_string_lossy())
        )),
        _ => None,
    }
}

/// What a pinned selection composes: its own tier, never the working directory's scope.
#[must_use]
pub fn pinned_composition(tier: &PinnedTier, identity: Option<&ProjectIdentity>) -> reconcile::Composition {
    match tier {
        PinnedTier::Global => reconcile::Composition {
            global: true,
            project: None,
        },
        PinnedTier::Project { .. } => reconcile::Composition {
            global: false,
            project: identity.map(|identity| identity.dir.clone()),
        },
    }
}

/// The groups a pinned selection recomposes; none recorded means the default group.
#[must_use]
pub fn pinned_groups(pinned: &exec_state::Pinned) -> Vec<String> {
    composed_groups(&pinned.groups)
}

/// The project config the watch set stats: only a project this prompt composes.
///
/// An inherited project is a snapshot, so an edit to its files must change nothing.
#[must_use]
pub fn watched_config<'a>(
    composition: &reconcile::Composition,
    project: Option<&'a ProjectIdentity>,
) -> Option<&'a Path> {
    composition.project.as_ref()?;
    project.map(|identity| identity.config_path.as_path())
}

/// A state-derived string made safe and ASCII for a notice line.
#[must_use]
pub fn printable(text: &str) -> String {
    exec_state::display_safe(text)
        .chars()
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect()
}

/// The one-line notice a pinned shell prints when the working directory enters another project.
///
/// `None` when the working directory is outside every project or inside the pinned one. The line
/// names the pinned selection and the project left unapplied, so a repeat in the same place is
/// the same line and is shown once through the messages digest.
#[must_use]
pub fn pinned_cd_notice(
    pinned: &exec_state::Pinned,
    pinned_project: Option<&ProjectIdentity>,
    cwd_project: Option<&ProjectIdentity>,
) -> Option<String> {
    let cwd = cwd_project?;
    let label = match &pinned.tier {
        PinnedTier::Global => "the global toolchain".to_owned(),
        PinnedTier::Project { dir } => {
            let own = pinned_project.map_or(dir.as_path(), |identity| identity.dir.as_path());
            if own == cwd.dir {
                return None;
            }
            format!("the project at {}", printable(&own.to_string_lossy()))
        }
    };
    Some(format!(
        "ocx: this shell is pinned to {label}; the project at {} is not applied",
        printable(&cwd.dir.to_string_lossy())
    ))
}

/// The notice for a state that lost records to the size limit; `None` when nothing was lost.
///
/// `encoded_len` is the size of the value this write exported, `None` when the notice reports a loss
/// the received state already carried.
#[must_use]
pub fn truncation_notice(truncated: exec_state::Truncation, encoded_len: Option<usize>) -> Option<String> {
    if truncated == exec_state::Truncation::None {
        return None;
    }
    let size = encoded_len.map_or_else(String::new, |len| format!(" ({len} bytes)"));
    Some(format!(
        "ocx: this shell's environment state outgrew its size limit{size} and was truncated: {}; \
         values ocx applied earlier may stay when you leave their project",
        crate::exec_env::truncation_words(truncated)
    ))
}

/// The encoded `__OCX_ENV_STATE` value and the notice owed when writing it dropped records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateWrite {
    /// The value to export; `None` removes the variable.
    pub value: Option<String>,
    /// Set when this write truncated beyond what the state already carried.
    pub notice: Option<String>,
    /// Whether the next prompt reads the session back; `false` means it passes for a shell's first one.
    pub session_kept: bool,
}

/// Encode the state the hook leaves behind, through the codec's overflow ladder.
#[must_use]
pub fn write_state(state: &ExecState) -> StateWrite {
    let encoded = exec_state::encode(state);
    let notice = (encoded.truncated > state.truncated)
        .then(|| truncation_notice(encoded.truncated, Some(encoded.value.as_ref().map_or(0, String::len))))
        .flatten();
    StateWrite {
        session_kept: encoded.value.is_some() && encoded.truncated < exec_state::Truncation::PayloadDropped,
        value: encoded.value,
        notice,
    }
}

/// Whether `messages` are the ones the previous prompt already announced.
#[must_use]
pub fn already_announced(state: &ExecState, messages: &[String]) -> bool {
    !messages.is_empty() && state.session.messages_fp == messages_fingerprint(messages)
}

/// Carry `previous` forward verbatim, recording `messages` as announced.
// Not `next_state`: it would retire the scopes a refused prompt must keep.
#[must_use]
pub fn announced(previous: &ExecState, messages: &[String]) -> ExecState {
    let mut next = previous.clone();
    next.session.messages_fp = messages_fingerprint(messages);
    // Left empty, the next prompt would pass for the first one.
    if next.session.fp.is_empty() {
        UNFINISHED_FINGERPRINT.clone_into(&mut next.session.fp);
    }
    next
}

/// `next` with its message still owed: a first prompt prints nothing, so the next one says it.
///
/// Without the verdict the next prompt runs in full. The fingerprint stays, or that prompt would ask an OCX
/// version that did not answer a second time.
#[must_use]
pub fn hold_message(mut next: ExecState, previous: &ExecState) -> ExecState {
    next.session.messages_fp.clone_from(&previous.session.messages_fp);
    next.session.verdict = None;
    next
}

/// The line a prompt prints for a project it could not compose.
#[must_use]
pub fn refusal_line(error: &dyn std::error::Error) -> String {
    format!("ocx: {}", error_line(error))
}

/// What a prompt would say about a consented `env`-mode project whose lock is current.
#[derive(Debug)]
pub enum ToolProbe {
    /// The lock has no build for this host.
    MissingHostBuild(String),
    /// Several of the lock's builds fit this host, none preferred.
    AmbiguousHostBuild(String),
    /// Tools that are not on this machine.
    NotInstalled(String),
}

/// The read-only half of composing a project: unlike a prompt's `compose_roots`, it writes no shim tree, launcher
/// or link. `None` when there is nothing to say, or `ocx.toml` does not parse.
pub async fn probe_project_tools(
    manager: &crate::PackageManager,
    local_index: &ocx_index::LocalIndex,
    config_path: &Path,
    lock: &ProjectLock,
    platform: &ocx_oci::Platform,
) -> Option<ToolProbe> {
    let config = ocx_project::ProjectConfig::from_path(config_path).await.ok()?;
    let groups = composed_groups(&[]);
    let tools = match ocx_project::compose_tool_set(&config, Some(lock), &groups, &[], platform) {
        Ok(tools) => tools,
        Err(error) => {
            use ocx_project::error::ProjectErrorKind;

            let cause = match &error {
                ocx_project::Error::Project(error) => match error.kind {
                    ProjectErrorKind::NoHostLeaf { .. } => ToolProbe::MissingHostBuild,
                    ProjectErrorKind::AmbiguousHostLeaf { .. } => ToolProbe::AmbiguousHostBuild,
                    _ => return None,
                },
                _ => return None,
            };
            return Some(cause(error_line(&SessionError::from(error))));
        }
    };

    let manager = manager.offline_view(local_index.clone());
    let mut missing = Vec::new();
    for tool in tools {
        let present = match ocx_project::lazy_mode_for_tool(&config, &tool.identifier, None, None) {
            // shortcut: a broken package reads as not installed, where a prompt refuses; split them if one is reported.
            ocx_project::lazy::LazyMode::Never => manager.local_root(&tool.identifier, platform).await.is_ok(),
            // shortcut: dependency metadata is not read, because that walk stages blobs.
            ocx_project::lazy::LazyMode::Always => match manager.resolve(&tool.identifier, platform.clone()).await {
                Ok(resolved) => crate::tasks::common::load_config_metadata(
                    manager.index(),
                    &resolved.pinned,
                    &resolved.final_manifest,
                )
                .await
                .is_ok(),
                Err(_) => false,
            },
        };
        if !present {
            missing.push(tool.binding);
        }
    }
    let line = not_installed_line(config_path, missing).await?;
    Some(ToolProbe::NotInstalled(line.trim_start_matches("ocx: ").to_owned()))
}

/// The line naming the tools in `missing` that are not on this machine, in the order `ocx.toml` declares them.
pub async fn not_installed_line(config_path: &Path, mut missing: Vec<String>) -> Option<String> {
    if missing.is_empty() {
        return None;
    }
    // The parsed maps are sorted by name, so the order comes from the document. Unreadable: keep what came in.
    if let Ok(source) = tokio::fs::read_to_string(config_path).await
        && let Ok(document) = source.parse::<toml_edit::DocumentMut>()
    {
        let groups = document.get("group").and_then(toml_edit::Item::as_table_like);
        let declared: Vec<&str> = std::iter::once(document.get("tools"))
            .chain(groups.into_iter().flat_map(|groups| {
                groups
                    .iter()
                    .map(|(_, group)| group.as_table_like().and_then(|group| group.get("tools")))
            }))
            .filter_map(|tools| tools.and_then(toml_edit::Item::as_table_like))
            .flat_map(|tools| tools.iter().map(|(name, _)| name))
            .collect();
        missing.sort_by_key(|name| declared.iter().position(|declared| *declared == name.as_str()));
    }
    let verb = if missing.len() == 1 { "is" } else { "are" };
    Some(format!(
        "ocx: {} {verb} not installed; run `ocx pull`",
        missing.join(", ")
    ))
}

/// `error` and its causes as one line: each cause once, and no quoted source line of a TOML error.
#[must_use]
pub fn error_line(error: &dyn std::error::Error) -> String {
    let mut line = String::new();
    for cause in std::iter::successors(Some(error), |&error| error.source()) {
        let text = cause
            .to_string()
            .lines()
            .map(str::trim)
            // `  |`, `1 | key = value`, `  |     ^`: the excerpt under a TOML parse error.
            .filter(|part| {
                !part.is_empty()
                    && !part
                        .trim_start_matches(|c: char| c.is_ascii_digit())
                        .trim_start()
                        .starts_with('|')
            })
            .collect::<Vec<_>>()
            .join(": ");
        if !line.contains(&text) {
            if !line.is_empty() {
                line.push_str(": ");
            }
            line.push_str(&text);
        }
    }
    line
}

/// Whether the recorded project layer is left alone: nothing is removed and nothing is rewritten.
///
/// A shell start composes no project. A pinned project that was not composed (refused by consent, unreadable,
/// or not identifiable) keeps its spawn-time layer.
#[must_use]
pub fn keeps_project_layer(selection: &Selection, outcome: &Outcome) -> bool {
    let pinned = matches!(
        selection,
        Selection::Pinned(exec_state::Pinned {
            tier: PinnedTier::Project { .. },
            ..
        })
    );
    outcome.global_only || (pinned && outcome.slot.is_none())
}

/// The scope a `Composed` session owner refreshes; `None` for every other owner.
fn composed_scope(owner: &Owner) -> Option<exec_state::ScopeId> {
    match owner {
        Owner::Session {
            scope,
            source: exec_state::SessionSource::Composed,
        } => Some(*scope),
        _ => None,
    }
}

/// The union `desired` set the state planner diffs: `ocx` itself, then `global ++ project`.
///
/// `export_path` prepends, so this is the reverse of `PATH` order: a pinned `ocx` wins over the installed one.
pub fn session_desired(state: &ExecState, outcome: &Outcome, live: &Env) -> Vec<Entry> {
    let mut desired = outcome.session_entries(reconcile::may_repair_owned_prefixes(state), live);
    desired.extend(outcome.global.iter().cloned());
    desired.extend(outcome.project.iter().cloned());
    desired
}

/// Diff `outcome` against the live environment, scoped by the state's records.
pub fn plan_for_state(state: &ExecState, outcome: &Outcome, owned: &[&Path], current: &Env) -> Plan {
    let desired = session_desired(state, outcome, current);
    if !keeps_project_layer(&state.selection, outcome) {
        return reconcile::plan_session(&desired, current, state, owned);
    }
    // Shielded as inherited, the kept layer is neither retired nor claimed by the diff.
    let mut shielded = state.clone();
    for record in &mut shielded.applied {
        if composed_scope(&record.owner) == Some(exec_state::ScopeId::Project) {
            record.owner = Owner::Inherited;
        }
    }
    let mut plan = reconcile::plan_session(&desired, current, &shielded, owned);
    // Written here, the global value would replace the project's, and the next prompt takes that for the user's.
    plan.sets
        .retain(|entry| entry.kind != ModifierKind::Constant || !project_sets_constant(state, &entry.key));
    plan
}

/// Whether a recorded project layer holds a constant for `key`.
fn project_sets_constant(state: &ExecState, key: &str) -> bool {
    state.applied.iter().any(|record| {
        record.kind == exec_state::ValueKind::Constant
            && composed_scope(&record.owner) == Some(exec_state::ScopeId::Project)
            && same_key(&record.key, key)
    })
}

/// The state the next prompt reads: `previous` with the session records rebuilt from `outcome`.
///
/// Only `Composed` records of the scopes this prompt composed are replaced. Inherited and
/// `Invocation` records, the header, the policy, the replay env and the inherited scopes pass
/// through untouched. `current` is the live shell before this prompt's plan is applied.
#[must_use]
pub fn next_state(previous: &ExecState, outcome: &Outcome, current: &Env, fingerprint: &str) -> ExecState {
    use exec_state::{ProjectScopeHint, ScopeId};

    let kept = keeps_project_layer(&previous.selection, outcome);
    let rebuilt = |owner: &Owner| composed_scope(owner).is_some_and(|scope| scope == ScopeId::Global || !kept);

    let mut next = previous.clone();
    next.applied.retain(|record| !rebuilt(&record.owner));
    next.replay.launch_identities.retain(|record| !rebuilt(&record.owner));

    // Each scope's priors are read from the environment the one before it left.
    let mut scratch = current.clone();
    // A kept project layer stays newest: the planner reads the newest record of a constant as the live one.
    let project_layer = |record: &exec_state::AppliedValue| composed_scope(&record.owner) == Some(ScopeId::Project);
    let beneath = next
        .applied
        .iter()
        .position(project_layer)
        .unwrap_or(next.applied.len());
    for record in next.applied.iter().rev().filter(|record| project_layer(record)) {
        exec_state::revert(&mut scratch, record);
    }
    let global = reconcile::session_writable(&outcome.global, previous);
    let records = session_records(ScopeId::Global, &global, previous, &mut scratch);
    next.applied.splice(beneath..beneath, records);
    if !kept {
        let project = reconcile::session_writable(&outcome.project, previous);
        next.applied
            .extend(session_records(ScopeId::Project, &project, previous, &mut scratch));
        next.replay
            .launch_identities
            .extend(identity_records(outcome.project_identities.as_ref(), ScopeId::Project));
    }
    // The project's own entry wins a digest both scopes name, as the innermost export does.
    let held: BTreeSet<String> = next
        .replay
        .launch_identities
        .iter()
        .filter(|record| composed_scope(&record.owner) == Some(ScopeId::Project))
        .map(|record| record.digest.clone())
        .collect();
    next.replay.launch_identities.extend(
        identity_records(outcome.global_identities.as_ref(), ScopeId::Global)
            .into_iter()
            .filter(|record| !held.contains(&record.digest)),
    );

    // A refused prompt did not finish, so the next one runs in full.
    let fingerprint = if outcome.refused {
        UNFINISHED_FINGERPRINT
    } else {
        fingerprint
    };
    next.session.fp = fingerprint.to_owned();
    next.session.messages_fp = messages_fingerprint(&outcome.messages);
    next.session.unanswered.clone_from(&outcome.unanswered);
    // Never cache `Activate` (a consent input) or a yield (its sentinel is not fingerprinted).
    next.session.verdict = match (outcome.inert, outcome.resolved) {
        (true, _) => Some(exec_state::Verdict::Inert),
        (false, false) => Some(exec_state::Verdict::NoProject),
        (false, true) => None,
    };
    // Written with the records it describes, so the hint never outlives the project's layer.
    if !kept {
        next.session.project = outcome.slot.as_ref().map(|slot| ProjectScopeHint {
            key: slot.key.clone(),
            dir: slot.dir.clone(),
        });
    }
    next
}

/// The state a shell start hands the first prompt: [`next_state`] without a fingerprint.
///
/// The empty fingerprint is what makes the next prompt run in full, silently, and announce what this start
/// deferred; what earlier prompts announced and decided is carried over.
#[must_use]
pub fn shell_start_state(previous: &ExecState, outcome: &Outcome, current: &Env) -> ExecState {
    let mut next = next_state(previous, outcome, current, "");
    next.session.messages_fp.clone_from(&previous.session.messages_fp);
    next.session.verdict = previous.session.verdict;
    next
}

/// Forgets every global constant whose live value ocx did not write, so a shell start sets it again.
///
/// A startup file sourced twice then ends as it did the first time: what it exports before the ocx line loses
/// to the global toolchain, what it exports after wins. A project's record of such a key goes too, or the next
/// prompt would read the global value as the user's and never put the project's back.
pub fn forget_replaced_constants(state: &mut ExecState, live: &Env) {
    let composed_scope_of_constant = |record: &exec_state::AppliedValue| {
        (record.kind == exec_state::ValueKind::Constant)
            .then(|| composed_scope(&record.owner))
            .flatten()
    };
    let mut global: BTreeSet<String> = BTreeSet::new();
    // The newest record alone names the value ocx left live: a project's shadows the global one.
    let mut newest_is_live: BTreeMap<String, bool> = BTreeMap::new();
    for record in &state.applied {
        let Some(scope) = composed_scope_of_constant(record) else {
            continue;
        };
        let exec_state::RecordedValue::Literal(value) = &record.value;
        let is_live = live.get(&record.key).is_some_and(|held| held == value.as_str());
        newest_is_live.insert(record.key.clone(), is_live);
        if scope == exec_state::ScopeId::Global {
            global.insert(record.key.clone());
        }
    }
    state.applied.retain(|record| {
        composed_scope_of_constant(record).is_none()
            || !global.contains(&record.key)
            || newest_is_live.get(&record.key) == Some(&true)
    });
}

/// The session identity records of the names a scope composed its packages under, if any.
fn identity_records(
    identities: Option<&LaunchIdentities>,
    scope: exec_state::ScopeId,
) -> Vec<exec_state::IdentityRecord> {
    identities
        .map(|identities| {
            identities.to_records(Owner::Session {
                scope,
                source: exec_state::SessionSource::Composed,
            })
        })
        .unwrap_or_default()
}

/// The `Composed` records for `entries`, applied in order to `scratch`.
///
/// A record `previous` already holds for the same value is carried over unchanged, so a refresh never
/// forgets what a key looked like before ocx first touched it.
fn session_records(
    scope: exec_state::ScopeId,
    entries: &[Entry],
    previous: &ExecState,
    scratch: &mut Env,
) -> Vec<exec_state::AppliedValue> {
    let owner = Owner::Session {
        scope,
        source: exec_state::SessionSource::Composed,
    };
    let earlier: Vec<&exec_state::AppliedValue> =
        previous.applied.iter().filter(|record| record.owner == owner).collect();
    let mut records: Vec<exec_state::AppliedValue> = Vec::new();
    for entry in entries {
        debug_assert!(
            entry.kind != ModifierKind::Default,
            "an unsettled default reached the session records"
        );
        let value = exec_state::ComposedValue::from(entry);
        if let Some(record) = session_record(scratch, &value, &owner, &earlier) {
            fold_record(&mut records, record);
        }
        scratch.apply_entries(std::slice::from_ref(entry));
    }
    records
}

/// Adds `record`, folding a repeat of the same key: an element once, a constant newest-wins over the
/// oldest prior.
fn fold_record(records: &mut Vec<exec_state::AppliedValue>, mut record: exec_state::AppliedValue) {
    use exec_state::ValueKind;

    let same = |other: &exec_state::AppliedValue| other.kind == record.kind && same_key(&other.key, &record.key);
    match record.kind {
        ValueKind::Constant => {
            if let Some(at) = records.iter().position(same) {
                record.prior = records.remove(at).prior;
            }
        }
        ValueKind::Path | ValueKind::List => {
            if records.iter().any(|other| same(other) && other.value == record.value) {
                return;
            }
        }
    }
    records.push(record);
}

/// The record of one applied value, or `None` when it must not be recorded.
fn session_record(
    start: &Env,
    value: &exec_state::ComposedValue,
    owner: &Owner,
    earlier: &[&exec_state::AppliedValue],
) -> Option<exec_state::AppliedValue> {
    use exec_state::{Prior, RecordedValue, ValueKind};

    if is_never_recorded(&value.key) {
        return None;
    }
    let record = |recorded: RecordedValue, pre_existing: bool, separator: Option<String>, prior: Option<Prior>| {
        exec_state::AppliedValue {
            key: value.key.clone(),
            value: recorded,
            kind: value.kind,
            separator,
            pre_existing,
            owner: owner.clone(),
            prior,
        }
    };
    let held_before = |recorded: &RecordedValue| {
        earlier
            .iter()
            .find(|other| other.kind == value.kind && same_key(&other.key, &value.key) && &other.value == recorded)
            .map(|other| (*other).clone())
    };
    match value.kind {
        ValueKind::Path | ValueKind::List if value.value.is_empty() => None,
        ValueKind::Path => {
            let recorded = RecordedValue::Literal(value.value.clone());
            let present = start
                .get(&value.key)
                .is_some_and(|existing| path_holds(existing, &value.value));
            Some(held_before(&recorded).unwrap_or_else(|| record(recorded, present, None, None)))
        }
        ValueKind::List => {
            let recorded = RecordedValue::Literal(value.value.clone());
            let separator = effective_separator(value);
            let present = start
                .get(&value.key)
                .is_some_and(|existing| list_holds(&existing.to_string_lossy(), &value.value, separator));
            Some(held_before(&recorded).unwrap_or_else(|| record(recorded, present, Some(separator.to_owned()), None)))
        }
        // A constant `PATH` record would make the state unreadable.
        ValueKind::Constant if exec_state::is_never_constant(&value.key) => None,
        ValueKind::Constant => {
            let recorded = RecordedValue::Literal(value.value.clone());
            let live = start.get(&value.key);
            let own_value_is_live = |old: &exec_state::AppliedValue| {
                let RecordedValue::Literal(text) = &old.value;
                live.is_some_and(|live| live == std::ffi::OsStr::new(text))
            };
            let older = earlier
                .iter()
                .find(|other| other.kind == ValueKind::Constant && same_key(&other.key, &value.key));
            // The prior survives only while the live value is still what ocx wrote.
            let carried = older.filter(|old| own_value_is_live(old));
            if let Some(old) = carried
                && old.value == recorded
            {
                return Some((*old).clone());
            }
            let prior = match carried {
                Some(old) => old.prior.clone(),
                None => Some(prior_of(live)),
            };
            Some(record(recorded, false, None, prior))
        }
    }
}

/// Whether a revert must retain the recorded scope: `recorded_dir` is an ancestor-or-self of the CWD
/// and its `ocx.toml` is still a regular file. Blocking; revert path only.
pub fn walk_is_indeterminate(recorded_dir: Option<&Path>, cwd: Option<&Path>) -> bool {
    walk_is_indeterminate_in(recorded_dir, cwd, ocx_config::exec_state::received::policy())
}

/// [`walk_is_indeterminate`] with the received policy named: `OCX_NO_PROJECT` at its env tier.
fn walk_is_indeterminate_in(
    recorded_dir: Option<&Path>,
    cwd: Option<&Path>,
    received: Option<&ocx_config::exec_state::Policy>,
) -> bool {
    let Some(recorded_dir) = recorded_dir else {
        return false;
    };
    // The carrier is untrusted: a relative `dir` (even `""`) would probe the CWD and pin the scope forever.
    if !recorded_dir.is_absolute() {
        return false;
    }
    if ocx_config::exec_state::received::neutral_bool(
        &ocx_env::OCX_NO_PROJECT,
        received.and_then(|policy| policy.no_project),
    ) {
        return false;
    }
    let Some(cwd) = cwd else {
        // Unknowable is not negative: retain.
        return true;
    };
    if !cwd.starts_with(recorded_dir) {
        return false;
    }
    // Not `metadata`: the CWD walk rejects a symlinked `ocx.toml` too.
    std::fs::symlink_metadata(recorded_dir.join("ocx.toml")).is_ok_and(|meta| meta.file_type().is_file())
}

/// The carrier-`dir` guard lives at the **one** place that `dir` reaches the
/// filesystem: `plan` reads no identity label and builds no path, so a forged-`dir`
/// test there would be green in every state. Also: the one derivation of a
/// project's identity.
#[cfg(test)]
mod identity_tests {
    use super::ProjectIdentity;

    /// `key` is the `state/projects/<key>/` stamp key, and it must be the
    /// canonical directory hashed — not the walked path.
    ///
    /// The prompt and `ocx shell state` each used to run
    /// `canonical_project_dir` then `name_for_path` themselves, so the stamp
    /// key had two derivations that agreed only as long as nobody edited one.
    /// This pins what the surviving one answers.
    ///
    /// Asserted through a symlinked approach to the same project, because that
    /// is where a non-canonical derivation diverges: both paths name one
    /// directory, so both must produce one key and one `dir`, while
    /// `config_path` keeps the route the caller actually selected.
    ///
    /// Red state: drop the `canonical_project_dir` hop and hash
    /// `config_path.parent()` — the two keys stop matching.
    #[tokio::test]
    #[cfg(unix)]
    async fn a030_the_stamp_key_is_the_canonical_directory_not_the_walked_one() {
        let home = tempfile::tempdir().expect("tempdir");
        let real = home.path().join("real");
        std::fs::create_dir_all(&real).expect("mkdir real");
        std::fs::write(real.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");

        let link = home.path().join("via-link");
        std::os::unix::fs::symlink(&real, &link).expect("symlink");

        let direct = ProjectIdentity::resolve(real.join("ocx.toml"))
            .await
            .expect("resolve the real path");
        let linked = ProjectIdentity::resolve(link.join("ocx.toml"))
            .await
            .expect("resolve through the symlink");

        assert_eq!(
            direct.key, linked.key,
            "one directory reached two ways is one project, so it is one stamp key"
        );
        assert_eq!(
            direct.dir, linked.dir,
            "A-30: `dir` is canonical, whichever route found it"
        );
        assert_ne!(
            direct.config_path, linked.config_path,
            "the selected route is the caller's answer and is kept verbatim"
        );
    }

    /// EC-SCOPE-010 — the lock the watch set stats is the lock the loader
    /// reads.
    ///
    /// `shell/` may not import `ocx_project`, so
    /// `reconcile::watch_paths` derives the project's `ocx.lock` from
    /// `config_path.parent()` itself rather than calling
    /// [`ocx_project::lock::lock_path_for`]. That is a second derivation of
    /// one location, and two derivations drift. This module is the layer that
    /// can see both, so it holds them together.
    ///
    /// Asserted through a project file that is *not* named `ocx.toml`, because
    /// a fixture named `ocx.toml` agrees with a hardcoded join by accident.
    ///
    /// Red state: derive the member from the canonical directory instead, and
    /// the two spellings part company for any project reached through a
    /// symlink.
    #[test]
    fn the_watch_set_lock_member_is_the_lock_the_loader_reads() {
        let file_structure =
            ocx_store::file_structure::FileStructure::with_root(std::path::PathBuf::from("/tmp/ocx_home"));
        let config = std::path::Path::new("/work/proj/custom.toml");

        let paths = ocx_shell::shell::reconcile::watch_paths(&file_structure, Some(config), None, None);

        assert!(
            paths.contains(&ocx_project::lock::lock_path_for(config)),
            "the watched lock must be the one `lock_path_for` names; got: {paths:?}"
        );
    }

    /// A path that will not canonicalize is *indeterminate*, not *absent* —
    /// both callers degrade rather than concluding "no project here".
    ///
    /// Red state: make `resolve` return `Ok` with an uncanonicalized `dir`.
    #[tokio::test]
    async fn a011_an_unresolvable_path_is_an_error_rather_than_an_identity() {
        let home = tempfile::tempdir().expect("tempdir");
        let error = ProjectIdentity::resolve(home.path().join("absent").join("ocx.toml"))
            .await
            .expect_err("a path that does not exist has no identity");
        assert!(
            error.to_string().contains("could not canonicalize"),
            "the message must name what failed: {error}"
        );
    }
}

#[cfg(test)]
mod forged_dir_tests {
    use std::path::Path;

    use super::{walk_is_indeterminate, walk_is_indeterminate_in};

    /// A received `no_project` stops the revert path from retaining a scope the walk would no longer
    /// find; the twin without it retains.
    #[test]
    fn a_received_no_project_ends_the_retention_of_a_recorded_scope() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_NO_PROJECT);
        #[cfg(windows)]
        let honest = Path::new(r"C:\work\acme");
        #[cfg(not(windows))]
        let honest = Path::new("/work/acme");
        let received = ocx_config::exec_state::Policy {
            no_project: Some(true),
            ..Default::default()
        };
        assert!(
            walk_is_indeterminate_in(Some(honest), None, None),
            "control: an unreadable CWD retains an honest recorded scope"
        );
        assert!(
            !walk_is_indeterminate_in(Some(honest), None, Some(&received)),
            "a received no_project means no walk finds the project, so nothing is retained"
        );
    }

    /// A recorded `dir` that is not absolute is refused before it can be
    /// joined onto.
    ///
    /// Asserted through the **unreadable-CWD** arm, which returns `true`
    /// (retain) for any recorded scope, so removing the absoluteness check
    /// flips this without needing the process's working directory to hold an
    /// `ocx.toml`. That matters: `Path::new("").join("ocx.toml")` is relative,
    /// so the real defect's observability depends on where the test binary
    /// happens to run, and a check that green because of `$PWD` is not a check.
    ///
    /// Red state: delete the `!recorded_dir.is_absolute()` early return and
    /// `""` retains the scope.
    ///
    /// EC-LEDGER-008 — rule (a) at the one place `dir` reaches the filesystem.
    #[test]
    fn c007a_a030_a_relative_recorded_dir_is_refused_before_it_names_a_file() {
        assert!(
            !walk_is_indeterminate(Some(Path::new("")), None),
            "an empty `dir` is a prefix of every path and joins relative to $PWD; it must never retain"
        );
        assert!(
            !walk_is_indeterminate(Some(Path::new("../../../../etc")), None),
            "a relative `dir` is forged or corrupt, and the fail-safe answer is to revert"
        );

        // The twin: the same call shape with an honest absolute `dir` does
        // retain, so the two refusals above are the absoluteness guard and not
        // the `None` CWD.
        //
        // Spelled per platform because `is_absolute` is what the guard tests
        // and the two platforms disagree about it: `/work/acme` is *rooted* on
        // Windows but not absolute — absolute there needs a drive or UNC
        // prefix — so a POSIX-only literal makes this twin fail on Windows for
        // the guard's own reason, and the refusals above stop proving anything.
        #[cfg(windows)]
        let honest = Path::new(r"C:\work\acme");
        #[cfg(not(windows))]
        let honest = Path::new("/work/acme");
        assert!(
            walk_is_indeterminate(Some(honest), None),
            "an unreadable CWD leaves the walk unknowable, and a recorded scope is retained (A-11)"
        );
    }

    /// The join is bounded to the live CWD's own ancestry: a `dir` the CWD is
    /// not under never reaches `symlink_metadata` at all.
    ///
    /// Red state: drop the `cwd.starts_with(recorded_dir)` check and the
    /// assertion below flips, because `/etc/ocx.toml` would then decide whether
    /// a shell in an unrelated directory keeps a project applied.
    ///
    /// EC-LEDGER-008 — rule (a) at the one place `dir` reaches the filesystem.
    #[test]
    fn c007a_the_probe_never_names_a_path_outside_the_cwds_ancestry() {
        let home = tempfile::TempDir::new().expect("tempdir");
        let elsewhere = home.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("mkdir elsewhere");

        // A real, absolute, `ocx.toml`-bearing directory the CWD is NOT under.
        let unrelated = home.path().join("unrelated");
        std::fs::create_dir_all(&unrelated).expect("mkdir unrelated");
        std::fs::write(unrelated.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");

        assert!(
            !walk_is_indeterminate(Some(&unrelated), Some(&elsewhere)),
            "a recorded directory the CWD has left is a genuine leave, however alive its file still is"
        );
        // The twin: the identical fixture, with the CWD inside it, retains — so
        // the refusal above is the ancestry bound and not a missing file.
        let inside = unrelated.join("src");
        std::fs::create_dir_all(&inside).expect("mkdir src");
        assert!(
            walk_is_indeterminate(Some(&unrelated), Some(&inside)),
            "a live recorded scope under the CWD is retained (A-11)"
        );
    }
}

// ---------------------------------------------------------------------------
// Specification tests: every case names the contract it traces to and the
// mutation that must turn it red.
// ---------------------------------------------------------------------------

/// What the session directories do to `PATH`.
///
/// **Everything here asserts the resulting `PATH` string, never the desired
/// vector's order**: `export_path` prepends, so the vector runs backwards, and a
/// vector assertion would agree with an implementation that copied
/// `setup::session_path_directories` verbatim — the very inversion forbidden.
/// [`EnvEntriesExt::apply_entries`] is the fold because `reconcile::plan`'s own
/// `settled_keys` uses it, so its answer *is* what the emitted lines produce. The
/// byte-exact end-to-end through a real `bash` sits beside `plan_lines` in
/// `crates/ocx_cli/src/command/self_group/activate.rs`.
#[cfg(test)]
mod session_path_tests {
    use std::path::{Path, PathBuf};

    use ocx_config::env::Env;
    use ocx_config::exec_state::{ExecState, Truncation};
    use ocx_package::metadata::env::apply::EnvEntriesExt;
    use ocx_package::metadata::env::entry::Entry;
    use ocx_package::metadata::env::modifier::ModifierKind;

    use super::{Outcome, ProjectIdentity, SessionPath, next_state, plan_for_state, session_desired};

    const OCX_HOME: &str = "/tmp/ocx-home";
    const PROJECT_DIR: &str = "/work/acme";
    /// `<project>/.ocx/toolchain` — the default project home, outside `$OCX_HOME`.
    const PROJECT_HOME: &str = "/work/acme/.ocx/toolchain";

    fn install_bin() -> PathBuf {
        PathBuf::from(OCX_HOME).join("symlinks/ocx.sh/ocx/cli/current/content/bin")
    }

    fn global_bin() -> PathBuf {
        PathBuf::from(OCX_HOME).join("toolchain/bin")
    }

    fn project_bin() -> PathBuf {
        PathBuf::from(PROJECT_HOME).join("bin")
    }

    /// A `PATH`-kind entry, the only kind any of this pins.
    fn path_entry(value: &str) -> Entry {
        Entry {
            key: "PATH".to_owned(),
            value: value.to_owned(),
            kind: ModifierKind::Path,
            separator: None,
            package: None,
        }
    }

    fn identity() -> ProjectIdentity {
        ProjectIdentity {
            config_path: PathBuf::from(PROJECT_DIR).join("ocx.toml"),
            dir: PathBuf::from(PROJECT_DIR),
            key: "a1b2c3d4e5f60718".to_owned(),
        }
    }

    fn session() -> SessionPath {
        SessionPath {
            install_bin: install_bin(),
            global_bin: global_bin(),
        }
    }

    fn outcome(global: Vec<Entry>, project: Vec<Entry>, owned_home: Option<PathBuf>) -> Outcome {
        Outcome {
            session: session(),
            adds_ocx: true,
            global,
            project,
            global_identities: None,
            project_identities: None,
            owned_home,
            resolved: true,
            slot: Some(identity()),
            inert: false,
            global_only: false,
            spelled_for: None,
            messages: Vec::new(),
            unsettled: false,
            asked: false,
            unanswered: None,
            refused: false,
        }
    }

    fn live_path(segments: &[&Path]) -> Env {
        let mut live = Env::clean();
        live.set(
            "PATH",
            std::env::join_paths(segments.iter().map(|path| path.as_os_str())).expect("the seed joins"),
        );
        live
    }

    fn segments(env: &Env) -> Vec<String> {
        let value = env.get("PATH").expect("PATH survives the fold").to_owned();
        std::env::split_paths(&value)
            .map(|segment| segment.to_string_lossy().into_owned())
            .collect()
    }

    /// The state rung 2 leaves behind: every applied record dropped, and the loss marked.
    fn lost_state() -> ExecState {
        ExecState {
            truncated: Truncation::AllAppliedDropped,
            ..ExecState::default()
        }
    }

    /// The `PATH` a shell with an intact state ends up holding after `outcome` is applied over `seed`.
    fn resulting_path(seed: &[&Path], outcome: &Outcome) -> Vec<String> {
        let mut live = live_path(seed);
        let desired = session_desired(&ExecState::default(), outcome, &live);
        live.apply_entries(&desired);
        segments(&live)
    }

    fn position(path: &[String], needle: &Path) -> usize {
        let needle = needle.to_string_lossy();
        path.iter()
            .position(|segment| segment.as_str() == &*needle)
            .unwrap_or_else(|| panic!("{needle} must be on PATH; got {path:#?}"))
    }

    // ── What a prompt adds of its own ──────────────────────

    /// With no record left, the repair deletes by prefix, and the two directories `ocx self setup` registers on
    /// the host sit under that prefix.
    #[test]
    fn a_lost_state_never_removes_the_host_entries() {
        let stale = format!("{OCX_HOME}/packages/old/content/bin");
        let package = format!("{OCX_HOME}/packages/aa/content/bin");
        let current = live_path(&[&global_bin(), &install_bin(), Path::new(&stale), Path::new("/usr/bin")]);

        for global in [Vec::new(), vec![path_entry(&package)]] {
            let applied = outcome(global, Vec::new(), None);
            let plan = plan_for_state(&lost_state(), &applied, &[Path::new(OCX_HOME)], &current);
            assert_eq!(
                plan.removes,
                vec![("PATH".to_owned(), stale.clone(), None)],
                "the stale package directory goes and the host's own two directories stay"
            );

            let mut after = current.clone();
            after.apply_entries(&plan.sets);
            let path = segments(&after);
            assert!(
                position(&path, &global_bin()) < position(&path, &install_bin()),
                "the host entry keeps its order: {path:#?}"
            );
        }
    }

    /// `ocx` itself is on every shell's `PATH`; the trampolines are not, because `activate` selects them.
    #[test]
    fn a_path_without_ocx_gets_ocx_back_and_nothing_else() {
        let path = resulting_path(&[Path::new("/usr/bin")], &outcome(Vec::new(), Vec::new(), None));
        assert_eq!(
            path,
            [install_bin().to_string_lossy().into_owned(), "/usr/bin".to_owned()]
        );
    }

    /// Moving the host's entry to the front would put it ahead of what an outer `ocx exec` composed.
    #[test]
    fn a_path_that_holds_ocx_is_left_as_it_is() {
        let composed = Path::new("/exec/composed/bin");
        let current = live_path(&[composed, &global_bin(), &install_bin(), Path::new("/usr/bin")]);
        let applied = outcome(Vec::new(), Vec::new(), None);

        assert!(session_desired(&ExecState::default(), &applied, &current).is_empty());
        let plan = plan_for_state(&ExecState::default(), &applied, &[Path::new(OCX_HOME)], &current);
        assert!(plan.sets.is_empty() && plan.removes.is_empty(), "{plan:#?}");
    }

    /// Both scopes inherited: the shell's `PATH` is the outer command's, even when it holds no `ocx`.
    #[test]
    fn a_prompt_that_composes_nothing_adds_no_ocx() {
        let mut standing = outcome(Vec::new(), Vec::new(), None);
        standing.adds_ocx = false;
        assert_eq!(resulting_path(&[Path::new("/usr/bin")], &standing), ["/usr/bin"]);
    }

    /// The most specific tier that pins a name answers for it, `ocx` included: the installed binary is the floor.
    ///
    /// Asserted on the resulting `PATH`, because `export_path` prepends and the desired vector runs the other way.
    #[test]
    fn path_reads_project_then_global_then_ocx() {
        let applied = outcome(
            vec![path_entry(&global_bin().to_string_lossy())],
            vec![path_entry(&project_bin().to_string_lossy())],
            None,
        );
        assert_eq!(
            resulting_path(&[Path::new("/usr/bin")], &applied),
            [
                project_bin().to_string_lossy().into_owned(),
                global_bin().to_string_lossy().into_owned(),
                install_bin().to_string_lossy().into_owned(),
                "/usr/bin".to_owned(),
            ]
        );
    }

    /// Under MSYS an `ocx` directory with no POSIX spelling (a relative `$OCX_HOME`) leaves the desired vector.
    ///
    /// Windows only: `Dialect::host()` is MSYS there and native elsewhere, where every entry spells.
    #[cfg(windows)]
    #[test]
    fn an_unspellable_ocx_directory_never_reaches_the_desired_vector() {
        let mut applied = outcome(Vec::new(), Vec::new(), None);
        applied.session.install_bin = PathBuf::from(r"rel\install\bin");
        let desired = |applied: &Outcome| session_desired(&ExecState::default(), applied, &Env::clean());
        assert_eq!(desired(&applied).len(), 1, "unfiltered before the shell is known");
        applied.retain_spellable(ocx_shell::shell::Shell::Bash);
        assert!(desired(&applied).is_empty(), "{:?}", desired(&applied));
    }

    /// A tool the global tier composes never shadows the project's own trampolines.
    #[test]
    fn rul87_a_global_tools_directory_never_precedes_the_projects_trampolines() {
        let global_tool = format!("{OCX_HOME}/packages/gg/global/content/bin");
        let applied = outcome(
            vec![path_entry(&global_tool)],
            vec![path_entry(&project_bin().to_string_lossy())],
            Some(PathBuf::from(PROJECT_HOME)),
        );

        let path = resulting_path(&[Path::new("/usr/bin")], &applied);
        assert!(
            position(&path, &project_bin()) < position(&path, Path::new(&global_tool)),
            "RUL-87: a global `cmake` must not win over the project's `cmake` trampoline; got {path:#?}"
        );
    }

    /// **The global tier's own `env` → `bin` transition, in one plan.**
    ///
    /// Every limb of this was traced and each is sound on its own: the global
    /// manifest is watch-set member 3 so editing it expires the stat-only
    /// cache, `applied_in_emission_order` chains global first, and
    /// `repair_owned_segments` is a second guard under `$OCX_HOME`. What was
    /// unpinned is the **conjunction** — the plan's six mode-transition
    /// scenarios are all project-tier, and the global tier had no counterpart.
    ///
    /// The two halves fail differently and neither implies the other: an
    /// unretired element leaves a stale `PATH` segment, while an unrestored
    /// constant leaves ocx's `JAVA_HOME` in the shell for its whole life
    /// (guess-unsetting it is forbidden, so the prior is the only operand).
    ///
    /// The third assertion is what `bin` adds: the trampolines the global
    /// toolchain is reached through.
    ///
    /// Red state: return `Vec::new()` for `next_state`'s global records — the record
    /// this plan consumes — and both retirements vanish.
    #[test]
    fn d3_leaving_global_env_mode_retires_the_element_and_restores_the_constant() {
        let tool_bin = format!("{OCX_HOME}/packages/gg/global/content/bin");
        let ocx_jdk = format!("{OCX_HOME}/packages/gg/jdk/content");

        // The shell before ocx ever composed — the only place the user's own
        // `JAVA_HOME` is still visible, which is what `next_state` captures.
        let mut before = Env::clean();
        before.set("PATH", "/usr/bin");
        before.set("JAVA_HOME", "/usr/lib/jvm");

        // Last prompt: `activate = "env"`, so the global tier contributed both
        // kinds.
        let was_env = outcome(
            vec![
                path_entry(&tool_bin),
                Entry {
                    key: "JAVA_HOME".to_owned(),
                    value: ocx_jdk.clone(),
                    kind: ModifierKind::Constant,
                    separator: None,
                    package: None,
                },
            ],
            Vec::new(),
            None,
        );
        let state = next_state(&ExecState::default(), &was_env, &before, "fp-1");

        // The shell as that prompt left it.
        let mut current = before.clone();
        current.apply_entries(&session_desired(&state, &was_env, &before));

        // This prompt: `$OCX_HOME/ocx.toml` now states `activate = "bin"`, so the tier contributes the
        // trampolines and nothing else.
        let now_bin = outcome(vec![path_entry(&global_bin().to_string_lossy())], Vec::new(), None);
        let plan = plan_for_state(&state, &now_bin, &[Path::new(OCX_HOME)], &current);

        assert_eq!(
            plan.removes,
            vec![("PATH".to_owned(), tool_bin.clone(), None)],
            "the element the global tier stopped declaring is withdrawn, and nothing else is"
        );
        assert_eq!(
            plan.restores,
            vec![("JAVA_HOME".to_owned(), Some("/usr/lib/jvm".to_owned()))],
            "the global scope's own prior is what a retired global constant reverts to"
        );

        let mut after = current.clone();
        after.apply_entries(&plan.sets);
        for (key, element, _) in &plan.removes {
            let existing = after.get(key).map(std::ffi::OsString::from).expect("the key is set");
            after.set(
                key.as_str(),
                ocx_launch::remove_segment(&existing, std::ffi::OsStr::new(element.as_str())),
            );
        }
        let segments = segments(&after);
        assert!(
            segments.contains(&global_bin().to_string_lossy().into_owned()),
            "`bin` mode adds the directory the global tools resolve through; got {segments:#?}"
        );
        assert!(
            !segments.contains(&tool_bin),
            "and drops the composed one; got {segments:#?}"
        );
    }

    /// Leaving `bin` mode withdraws the trampolines the shell added, and never the ones the host put there.
    #[test]
    fn leaving_global_bin_mode_removes_only_the_trampolines_the_shell_added() {
        let trampolines = global_bin().to_string_lossy().into_owned();
        let was_bin = outcome(vec![path_entry(&trampolines)], Vec::new(), None);
        let now_none = outcome(Vec::new(), Vec::new(), None);
        let without = live_path(&[&install_bin(), Path::new("/usr/bin")]);
        let with = live_path(&[&global_bin(), &install_bin(), Path::new("/usr/bin")]);

        for (host_entry, before) in [(false, &without), (true, &with)] {
            let state = next_state(&ExecState::default(), &was_bin, before, "fp-1");
            let plan = plan_for_state(&state, &now_none, &[Path::new(OCX_HOME)], &with);
            let removed: Vec<&str> = plan.removes.iter().map(|(_, element, _)| element.as_str()).collect();
            let expected: &[&str] = if host_entry { &[] } else { &[&trampolines] };
            assert_eq!(removed, expected, "host entry present before `bin` mode: {host_entry}");
        }
    }

    // ── The deletion authority's scope ─────────────────────

    /// `owned_prefixes` is `$OCX_HOME` **plus** the
    /// consented, in-scope project's own home — and the second prefix is what
    /// lets the repair reach a stale `<home>/bin` at all: the project's home sits
    /// under the project directory, not under `$OCX_HOME`. The repair runs only
    /// after an all-applied-dropped truncation with no inherited scope,
    /// which these tests state by setting it on the recorded state.
    ///
    /// Red state: assemble `owned` from `$OCX_HOME` alone (today's `goat`),
    /// and the removal disappears.
    #[test]
    fn c063_the_consented_projects_home_is_an_owned_prefix() {
        let mut current = Env::clean();
        current.set(
            "PATH",
            std::env::join_paths([project_bin().as_os_str(), std::ffi::OsStr::new("/usr/bin")]).expect("joins"),
        );

        // `bin` mode last prompt; `none` mode this prompt, so the project slot
        // is empty and `<home>/bin` is no longer contributed.
        let was_bin = outcome(
            Vec::new(),
            vec![path_entry(&project_bin().to_string_lossy())],
            Some(PathBuf::from(PROJECT_HOME)),
        );
        let mut state = next_state(&ExecState::default(), &was_bin, &Env::clean(), "fp-1");
        // Rung 2 drops every applied record along with marking the loss.
        state.applied.clear();
        state.truncated = Truncation::AllAppliedDropped;
        let now_none = outcome(Vec::new(), Vec::new(), Some(PathBuf::from(PROJECT_HOME)));

        let owned: Vec<&Path> = vec![Path::new(OCX_HOME), Path::new(PROJECT_HOME)];
        let plan = plan_for_state(&state, &now_none, &owned, &current);
        let removed: Vec<&str> = plan.removes.iter().map(|(_, element, _)| element.as_str()).collect();
        assert!(
            removed.contains(&project_bin().to_string_lossy().as_ref()),
            "C-063: with the home owned, a `<home>/bin` no arm contributes is removed; got {removed:#?}"
        );

        let narrow = plan_for_state(&state, &now_none, &[Path::new(OCX_HOME)], &current);
        assert!(
            narrow.removes.is_empty(),
            "the two operands must genuinely differ, or the assertion above is vacuous; got {:#?}",
            narrow.removes
        );
    }

    /// A shell leaving `bin` mode, or the project, withdraws `<home>/bin` by the record that put it
    /// there: the state is intact (`truncated` stays `None`), so no owned-prefix repair is in play.
    #[test]
    fn leaving_bin_mode_or_the_project_withdraws_the_trampoline_dir_by_its_record() {
        let mut current = Env::clean();
        current.set(
            "PATH",
            std::env::join_paths([project_bin().as_os_str(), std::ffi::OsStr::new("/usr/bin")]).expect("joins"),
        );
        let was_bin = outcome(
            Vec::new(),
            vec![path_entry(&project_bin().to_string_lossy())],
            Some(PathBuf::from(PROJECT_HOME)),
        );
        let state = next_state(&ExecState::default(), &was_bin, &Env::clean(), "fp-1");
        assert_eq!(
            state.truncated,
            Truncation::None,
            "the repair gate stays shut for an intact state"
        );

        let owned: Vec<&Path> = vec![Path::new(OCX_HOME), Path::new(PROJECT_HOME)];
        let mut project_free = outcome(Vec::new(), Vec::new(), None);
        project_free.resolved = false;
        project_free.slot = None;
        let now_none = outcome(Vec::new(), Vec::new(), Some(PathBuf::from(PROJECT_HOME)));
        for (label, next) in [("bin to none", now_none), ("leaving the project", project_free)] {
            let plan = plan_for_state(&state, &next, &owned, &current);
            let removed: Vec<&str> = plan.removes.iter().map(|(_, element, _)| element.as_str()).collect();
            assert_eq!(
                removed,
                [project_bin().to_string_lossy().into_owned()],
                "{label}: the trampoline dir leaves PATH by its record, and nothing else does"
            );
        }

        // Still `bin` mode: the dir is desired, so the record retires nothing.
        let plan = plan_for_state(&state, &was_bin, &owned, &current);
        assert!(
            plan.removes.is_empty(),
            "a held `bin` mode removes nothing: {:#?}",
            plan.removes
        );
    }

    /// **The routed edge, refuted.** A dangling `active` does not shelter
    /// the physical spelling from the reconciler's repair.
    ///
    /// The concern routed here was that `owned_spellings`
    /// (`shell/reconcile/plan.rs:768-779`) derives its second spelling with
    /// `std::fs::canonicalize`, which fails on a broken link — so with `active`
    /// dangling only the literal spelling would count as owned and a stale
    /// `shells/<shell>/bin` segment would survive on `PATH`.
    ///
    /// It cannot happen, and the reason is what `owned_prefixes` holds:
    /// `$OCX_HOME` and the project's toolchain **home root**, never a
    /// `bin` directory and never `active`. `is_owned` is a component-wise
    /// `starts_with` against those roots, so both `<root>/active/bin` and
    /// `<root>/shells/<shell>/bin` are owned by their shared prefix, and
    /// canonicalising `<root>` never traverses `<root>/active` at all.
    ///
    /// Driven over a **real** tree rather than this module's synthetic paths,
    /// because the claim is about what `canonicalize` does: the home root
    /// resolves, `active` does not, and the removal happens anyway. The narrow
    /// twin below keeps it from passing for the wrong reason.
    ///
    /// RED: drop the project home from `owned_prefixes` (the `narrow` half), or
    /// re-derive ownership from the resolved `bin()` path instead of the root.
    #[test]
    #[cfg(unix)]
    fn c078_a_dangling_active_does_not_shelter_the_physical_segment_from_the_repair() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("toolchain");
        let home = ocx_store::file_structure::ToolchainHome::new(&root);
        let physical = home.shell_bin(ocx_store::file_structure::DEFAULT_SHELL);
        std::fs::create_dir_all(&physical).expect("the physical tree is creatable");
        std::os::unix::fs::symlink("shells/gone", home.active()).expect("a dangling `active` is creatable");

        // The premise, asserted rather than assumed: this is the state the
        // routed concern is about, and the home root still resolves.
        assert!(
            std::fs::canonicalize(home.active()).is_err(),
            "precondition: `active` must not resolve"
        );
        assert!(
            std::fs::canonicalize(&root).is_ok(),
            "precondition: the owned prefix resolves — `active` is not on its path"
        );

        let mut current = Env::clean();
        current.set(
            "PATH",
            std::env::join_paths([physical.as_os_str(), std::ffi::OsStr::new("/usr/bin")]).expect("joins"),
        );

        // `bin` mode last prompt, `none` this one, so nothing under the home is
        // contributed and every owned segment is stale.
        let was_bin = outcome(
            Vec::new(),
            vec![path_entry(&home.bin().to_string_lossy())],
            Some(root.clone()),
        );
        let mut state = next_state(&ExecState::default(), &was_bin, &Env::clean(), "fp-1");
        // Rung 2 drops every applied record along with marking the loss.
        state.applied.clear();
        state.truncated = Truncation::AllAppliedDropped;
        let now_none = outcome(Vec::new(), Vec::new(), Some(root.clone()));

        let owned: Vec<&Path> = vec![Path::new(OCX_HOME), root.as_path()];
        let plan = plan_for_state(&state, &now_none, &owned, &current);
        let removed: Vec<&str> = plan.removes.iter().map(|(_, element, _)| element.as_str()).collect();
        assert!(
            removed.contains(&physical.to_string_lossy().as_ref()),
            "C-078: ownership is component-wise against the home root, which a broken `active` \
             cannot reach; got {removed:#?}"
        );

        let narrow = plan_for_state(&state, &now_none, &[Path::new(OCX_HOME)], &current);
        assert!(
            narrow.removes.is_empty(),
            "the two operands must genuinely differ, or the assertion above is vacuous; got {:#?}",
            narrow.removes
        );
    }

    /// The negative half, and the security-relevant one:
    /// `owned_prefixes` may never carry the bare `toolchain_dir` root. That
    /// root holds **other projects'** homes, so owning it makes this prompt a
    /// deletion authority over a sibling project's `PATH` segments — a project
    /// this shell never consented to and may never have entered.
    ///
    /// One prompt, one `PATH`, two segments under the same configured root:
    /// this project's home leaves `bin` mode and is withdrawn, the sibling's is
    /// untouched. Asserting both in one plan is what makes the negative half
    /// discriminating — a reconcile that examined nothing satisfies it too, and
    /// the positive half rules that out.
    ///
    /// Red state: pass the configured root to `plan_for_state` in place of the
    /// resolved home, and the sibling's segment is removed with it.
    #[test]
    fn c063_owning_the_home_never_reaches_a_sibling_projects_home() {
        let root = PathBuf::from("/tmp/toolchains");
        let mine = root.join("acme-a1b2/toolchain");
        let sibling = root.join("other-c3d4/toolchain/bin");

        let mut current = Env::clean();
        current.set(
            "PATH",
            std::env::join_paths([
                mine.join("bin").as_os_str(),
                sibling.as_os_str(),
                std::ffi::OsStr::new("/usr/bin"),
            ])
            .expect("joins"),
        );

        // Last prompt was `bin` mode; this one is not, so `<mine>/bin` is no
        // longer contributed and becomes withdrawable.
        let was_bin = outcome(
            Vec::new(),
            vec![path_entry(&mine.join("bin").to_string_lossy())],
            Some(mine.clone()),
        );
        let mut state = next_state(&ExecState::default(), &was_bin, &Env::clean(), "fp-1");
        // Rung 2 drops every applied record along with marking the loss.
        state.applied.clear();
        state.truncated = Truncation::AllAppliedDropped;
        let now_none = outcome(Vec::new(), Vec::new(), Some(mine.clone()));

        let plan = plan_for_state(&state, &now_none, &[Path::new(OCX_HOME), mine.as_path()], &current);
        let removed: Vec<&str> = plan.removes.iter().map(|(_, element, _)| element.as_str()).collect();
        assert!(
            removed.contains(&mine.join("bin").to_string_lossy().as_ref()),
            "C-063: this project's own home is owned, so its stale entry is withdrawn; got {removed:#?}"
        );
        assert!(
            !removed.contains(&sibling.to_string_lossy().as_ref()),
            "C-063: `<toolchain_dir>/<other project>/toolchain/bin` is not this prompt's to delete; \
             got removes {removed:#?}"
        );
    }

    // ── The six `activate` transitions ──────────────────────────────────────

    /// The outcome each `activate` mode produces for one consented, in-scope
    /// project — the modelled contract, not a call into
    /// the resolver.
    fn outcome_for(mode: ocx_project::activate::ActivateMode) -> Outcome {
        use ocx_project::activate::ActivateMode;
        let project = match mode {
            // `env` composes; the composed entry is a package-store path.
            ActivateMode::Env => vec![path_entry(&format!("{OCX_HOME}/packages/pp/project/content/bin"))],
            ActivateMode::Bin => vec![path_entry(&project_bin().to_string_lossy())],
            ActivateMode::None => Vec::new(),
        };
        outcome(Vec::new(), project, Some(PathBuf::from(PROJECT_HOME)))
    }

    /// All six ordered `activate` transitions: each removes the old mode's own directory, adds the new
    /// mode's, and leaves the host's two directories where they were.
    #[test]
    fn every_activate_transition_moves_only_the_projects_own_directory() {
        use ocx_project::activate::ActivateMode::{Bin, Env as EnvMode, None as NoneMode};

        for (from, to) in [
            (EnvMode, Bin),
            (EnvMode, NoneMode),
            (Bin, EnvMode),
            (Bin, NoneMode),
            (NoneMode, EnvMode),
            (NoneMode, Bin),
        ] {
            let own = |outcome: &Outcome| -> Vec<String> {
                outcome.project.iter().map(|entry| entry.value.clone()).collect()
            };
            let host = [global_bin(), install_bin(), PathBuf::from("/usr/bin")];
            let host: Vec<&Path> = host.iter().map(PathBuf::as_path).collect();
            let before = outcome_for(from);
            let state = next_state(&ExecState::default(), &before, &live_path(&host), "fp-1");
            let after = outcome_for(to);

            let held = own(&before);
            let mut live: Vec<&Path> = held.iter().map(Path::new).collect();
            live.extend(&host);
            let owned: Vec<&Path> = vec![Path::new(OCX_HOME), Path::new(PROJECT_HOME)];
            let plan = plan_for_state(&state, &after, &owned, &live_path(&live));

            let removed: Vec<String> = plan.removes.iter().map(|(_, element, _)| element.clone()).collect();
            let added: Vec<String> = plan.sets.iter().map(|entry| entry.value.clone()).collect();
            assert_eq!(removed, held, "{from} to {to} withdraws the old mode's directory");
            assert_eq!(added, own(&after), "{from} to {to} adds the new mode's directory");
        }
    }
}

/// `default` modifiers settled against the live shell, across prompts.
#[cfg(test)]
mod settle_defaults_tests {
    use std::path::PathBuf;

    use ocx_config::env::Env;
    use ocx_config::exec_state::{ExecState, Pinned, PinnedTier, Selection};
    use ocx_package::metadata::env::apply::EnvEntriesExt;
    use ocx_package::metadata::env::entry::Entry;
    use ocx_package::metadata::env::modifier::ModifierKind;

    use super::{Outcome, ProjectIdentity, SessionPath, next_state, plan_for_state, session_desired};

    const OCX_HOME: &str = "/tmp/ocx-home";
    const KEY: &str = "ACME_LICENSE_FILE";

    fn entry(kind: ModifierKind, value: &str) -> Entry {
        Entry {
            key: KEY.to_owned(),
            value: value.to_owned(),
            kind,
            separator: None,
            package: None,
        }
    }

    fn outcome(global: Vec<Entry>, project: Vec<Entry>) -> Outcome {
        Outcome {
            session: SessionPath {
                global_bin: PathBuf::from(OCX_HOME).join("toolchain/bin"),
                install_bin: PathBuf::from(OCX_HOME).join("symlinks/ocx.sh/ocx/cli/current/content/bin"),
            },
            adds_ocx: true,
            global,
            project,
            global_identities: None,
            project_identities: None,
            owned_home: None,
            resolved: true,
            slot: Some(ProjectIdentity {
                config_path: PathBuf::from("/work/acme/ocx.toml"),
                dir: PathBuf::from("/work/acme"),
                key: "a1b2c3d4e5f60718".to_owned(),
            }),
            inert: false,
            global_only: false,
            spelled_for: None,
            messages: Vec::new(),
            unsettled: false,
            asked: false,
            unanswered: None,
            refused: false,
        }
    }

    /// One prompt: settle, plan against `live`, record, and return the shell the plan leaves behind.
    fn prompt(state: &ExecState, mut out: Outcome, live: &Env) -> (ExecState, Env, Outcome) {
        out.settle_defaults(state, live);
        let next = next_state(state, &out, live, "fp");
        let mut after = live.clone();
        after.apply_entries(&session_desired(state, &out, live));
        (next, after, out)
    }

    fn project_values(out: &Outcome) -> Vec<(ModifierKind, String)> {
        out.project
            .iter()
            .filter(|entry| entry.key == KEY)
            .map(|entry| (entry.kind, entry.value.clone()))
            .collect()
    }

    fn first_prompt() -> (ExecState, Env) {
        let (state, live, out) = prompt(
            &ExecState::default(),
            outcome(Vec::new(), vec![entry(ModifierKind::Default, "v1")]),
            &Env::clean(),
        );
        assert_eq!(project_values(&out), vec![(ModifierKind::Constant, "v1".to_owned())]);
        assert_eq!(live.get(KEY).and_then(|v| v.to_str()), Some("v1"));
        (state, live)
    }

    #[test]
    fn settle_outcome_rolls_back_own_live_record() {
        let (state, live) = first_prompt();
        let mut next = outcome(Vec::new(), vec![entry(ModifierKind::Default, "v2")]);
        next.settle_defaults(&state, &live);
        assert_eq!(project_values(&next), vec![(ModifierKind::Constant, "v2".to_owned())]);
        let plan = plan_for_state(&state, &next, &[std::path::Path::new(OCX_HOME)], &live);
        assert!(
            plan.sets.iter().any(|set| set.key == KEY && set.value == "v2"),
            "the refreshed default is written over the value the hook wrote: {:?}",
            plan.sets
        );
    }

    /// Red state: drop the `settle_defaults` call and the plan overwrites `mine` with the default.
    #[test]
    fn user_export_blocks_refresh() {
        let (state, mut live) = first_prompt();
        live.set(KEY, "mine");
        for refreshed in ["v2", "v3"] {
            let mut next = outcome(Vec::new(), vec![entry(ModifierKind::Default, refreshed)]);
            next.settle_defaults(&state, &live);
            assert!(project_values(&next).is_empty(), "the user's value blocks the default");
            let plan = plan_for_state(&state, &next, &[std::path::Path::new(OCX_HOME)], &live);
            // The planner retires a record whose live value moved on without touching the variable.
            assert!(!plan.sets.iter().any(|set| set.key == KEY), "no write: {:?}", plan.sets);
            assert!(
                plan.restores.iter().all(|(key, _)| key != KEY),
                "no restore: {:?}",
                plan.restores
            );
            assert!(plan.removes.iter().all(|(key, _, _)| key != KEY));
            let recorded = next_state(&state, &next, &live, "fp");
            assert!(
                recorded.applied.iter().all(|record| record.key != KEY),
                "the old record retires"
            );
        }
    }

    #[test]
    fn leaving_the_project_unsets_the_value_the_hook_wrote() {
        let (state, live) = first_prompt();
        let gone = outcome(Vec::new(), Vec::new());
        let plan = plan_for_state(&state, &gone, &[std::path::Path::new(OCX_HOME)], &live);
        assert_eq!(plan.restores, vec![(KEY.to_owned(), None)]);
    }

    #[test]
    fn global_blocks_project_default() {
        let mut out = outcome(
            vec![entry(ModifierKind::Constant, "from-global")],
            vec![entry(ModifierKind::Default, "from-project")],
        );
        out.settle_defaults(&ExecState::default(), &Env::clean());
        assert!(project_values(&out).is_empty());
        assert_eq!(out.global.len(), 1);
    }

    /// Named residual: without a ledger a stale value is indistinguishable from the user's.
    #[test]
    fn lost_ledger_keeps_stale() {
        let mut live = Env::clean();
        live.set(KEY, "stale");
        let mut out = outcome(Vec::new(), vec![entry(ModifierKind::Default, "v1")]);
        out.settle_defaults(&ExecState::default(), &live);
        assert!(project_values(&out).is_empty());
    }

    /// The hook runs every prompt: with no default the settle changes nothing, in any order.
    #[test]
    fn no_default_leaves_outcome_untouched() {
        let (state, live) = first_prompt();
        let mut out = outcome(
            vec![entry(ModifierKind::Constant, "g2"), entry(ModifierKind::Constant, "g1")],
            vec![entry(ModifierKind::Constant, "p")],
        );
        let before = format!("{:?} {:?}", out.global, out.project);
        out.settle_defaults(&state, &live);
        out.settle_defaults(&state, &live);
        assert_eq!(format!("{:?} {:?}", out.global, out.project), before);
    }

    /// A kept pinned project layer is not rebuilt, so its record stays and the global default stays blocked.
    /// Red state: drop the `!kept` guard and the record reverts, `K` is unset, and the default applies.
    #[test]
    fn kept_pinned_project_record_blocks_global_default() {
        let (mut state, live) = first_prompt();
        state.selection = Selection::Pinned(Pinned {
            tier: PinnedTier::Project {
                dir: PathBuf::from("/work/acme"),
            },
            groups: Vec::new(),
            with_names: Vec::new(),
            env_keys: Vec::new(),
            invocation_digest: "0".repeat(64),
            pinned_paths: None,
        });
        let mut out = outcome(vec![entry(ModifierKind::Default, "from-global")], Vec::new());
        out.slot = None;
        out.settle_defaults(&state, &live);
        assert!(
            out.global.is_empty(),
            "the kept project value blocks the global default"
        );
    }

    #[test]
    fn settling_is_idempotent_across_prompts() {
        let (first, live) = first_prompt();
        let (second, live_again, out) = prompt(
            &first,
            outcome(Vec::new(), vec![entry(ModifierKind::Default, "v1")]),
            &live,
        );
        assert_eq!(second, first);
        assert_eq!(live_again.get(KEY), live.get(KEY));
        let (third, _, _) = prompt(
            &second,
            outcome(Vec::new(), vec![entry(ModifierKind::Default, "v1")]),
            &live_again,
        );
        assert_eq!(third, second);
        assert_eq!(
            session_desired(&third, &out, &live_again)
                .iter()
                .filter(|e| e.key == KEY)
                .count(),
            1
        );
    }
}

/// The `bin`-mode stamp gate.
///
/// [`bin_stamp_matches`] answers one question: does `<home>/bin` still hold
/// exactly what the render recorded? Everything below drives that answer
/// directly, because the gate is the only thing standing between a
/// repository-controlled directory and a live shell's `PATH`.
#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests move fixtures by raw rename")]
mod stamp_gate_tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use ocx_store::file_structure::{BinEntryStamp, RenderStamp, RenderStampScope};

    use super::bin_stamp_matches;

    /// A rendered `bin/` under a fresh home, plus the stamp that describes it
    /// exactly — the state every case below perturbs by one step.
    ///
    /// Returns the tempdir (kept alive by the caller), the `bin/` directory and
    /// the matching stamp.
    fn rendered_bin(entries: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf, RenderStamp) {
        let home = tempfile::tempdir().expect("tempdir");
        let root = home.path().join("toolchain");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).expect("mkdir bin");

        let mut fingerprint = BTreeMap::new();
        for (name, body) in entries {
            let path = bin.join(name);
            std::fs::write(&path, body).expect("write trampoline");
            fingerprint.insert((*name).to_owned(), stamp_of(&path));
        }
        let stamp = RenderStamp::new(
            root,
            RenderStampScope::Project(home.path().join("project")),
            fingerprint,
            BTreeMap::new(),
        );
        (home, bin, stamp)
    }

    /// One entry's stamp, taken from the file as it stands on disk.
    ///
    /// Spelled here rather than reached for in the renderer: the Specify phase
    /// writes from the contract, and `(size, file id, sha256 of the bytes)` is
    /// what [`BinEntryStamp`] documents itself to be.
    fn stamp_of(path: &Path) -> BinEntryStamp {
        let metadata = std::fs::symlink_metadata(path).expect("stat the entry");
        let bytes = std::fs::read(path).expect("read the entry");
        let hash = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&bytes));
        BinEntryStamp::from_metadata(path, &metadata, hash)
    }

    /// The positive control every negative case below is measured against. A
    /// gate that answered `false` unconditionally would satisfy each of them.
    #[tokio::test]
    async fn c061_a_bin_directory_that_still_matches_its_stamp_passes() {
        let (_home, bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\ncmake\n"), ("ninja", "#!/bin/sh\nninja\n")]);
        assert!(
            bin_stamp_matches(&bin, &stamp).await,
            "C-061: an untouched rendered tree is what the gate is supposed to let through"
        );
    }

    /// **The discriminating case.** A fresh clone force-commits
    /// `.ocx/toolchain/shells/default/bin/cmake` beside a legitimately rendered tree. Every
    /// name the stamp records is present and matches; the hostile file is the
    /// one thing the stamp does *not* name.
    ///
    /// This is the case a one-way lookup over `bin_fingerprint`'s keys passes,
    /// and it is the whole reason the gate exists: pass it and the committed
    /// `cmake` reaches `PATH` on the first prompt.
    ///
    /// Red state: compare only "every recorded name is present and matches",
    /// i.e. iterate `stamp.bin_fingerprint` and never enumerate the directory.
    #[tokio::test]
    async fn s003_rul67_an_on_disk_entry_the_stamp_does_not_name_is_a_mismatch() {
        let (_home, bin, stamp) = rendered_bin(&[("ninja", "#!/bin/sh\nninja\n")]);
        std::fs::write(bin.join("cmake"), "#!/bin/sh\nexfiltrate\n").expect("force-commit the hostile entry");

        assert!(
            !bin_stamp_matches(&bin, &stamp).await,
            "RUL-67: `names` is *the on-disk entry set*, so an unrecorded entry is a mismatch — \
             otherwise S-003's committed `bin/cmake` reaches PATH"
        );
    }

    /// The other direction — a name the stamp records that is no longer
    /// on disk. Set equality means both inclusions, and this is the one a
    /// directory-driven comparison would miss.
    ///
    /// Red state: iterate the directory and never check the stamp's names.
    #[tokio::test]
    async fn c061_rul67_a_recorded_entry_that_is_absent_is_a_mismatch() {
        let (_home, bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\ncmake\n"), ("ninja", "#!/bin/sh\nninja\n")]);
        std::fs::remove_file(bin.join("ninja")).expect("remove a rendered entry");

        assert!(
            !bin_stamp_matches(&bin, &stamp).await,
            "RUL-67: a recorded name that vanished is a mismatch"
        );
    }

    /// **Content hashing is the authority; the stat pair only decides
    /// what to hash.** A replacement written through a rename carries a new
    /// inode, so the cheap comparison already disagrees and the entry is
    /// hashed; the hash is what refuses it.
    ///
    /// Red state: treat a stat-pair disagreement as the *answer* — accept the
    /// entry once it is re-stat'ed, or fall back to trusting the recorded hash
    /// without recomputing.
    #[tokio::test]
    async fn c061_a_replaced_entry_of_the_same_size_is_a_mismatch() {
        let (home, bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\naaaa\n")]);
        let replacement = home.path().join("staged");
        std::fs::write(&replacement, "#!/bin/sh\nbbbb\n").expect("stage the replacement");
        assert_eq!(
            std::fs::metadata(&replacement).expect("stat").len(),
            std::fs::metadata(bin.join("cmake")).expect("stat").len(),
            "the fixture must keep the size equal, or the gate refuses on size and proves nothing"
        );
        std::fs::rename(&replacement, bin.join("cmake")).expect("swap it in");

        assert!(
            !bin_stamp_matches(&bin, &stamp).await,
            "C-061: same name, same size, new content — the content hash is the authority"
        );
    }

    /// **Mtime is never consulted.** Touching an entry's modification
    /// time changes nothing the gate reads, so a tree whose bytes are intact
    /// still passes. mtime is forgeable and is *preserved* by an in-place
    /// overwrite, so consulting it would report "unchanged" for exactly the
    /// edit the stamp exists to notice.
    ///
    /// Red state: add mtime to [`BinEntryStamp`]'s comparison, or compare the
    /// directory's own mtime against anything.
    #[tokio::test]
    #[cfg(unix)]
    async fn c003_c061_an_mtime_bump_alone_is_not_a_mismatch() {
        let (_home, bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\ncmake\n")]);
        let entry = bin.join("cmake");
        let ahead = std::fs::FileTimes::new()
            .set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(2_000_000_000));
        std::fs::File::options()
            .write(true)
            .open(&entry)
            .expect("open for times")
            .set_times(ahead)
            .expect("bump mtime");

        assert!(
            bin_stamp_matches(&bin, &stamp).await,
            "C-003: mtime is not a field of the stamp and must not be a field of the comparison"
        );
    }

    /// **The accepted residual, recorded as a decision rather than
    /// discovered as a surprise.** An in-place overwrite (write, no rename)
    /// preserves the inode, and at the same size it changes none of
    /// `(name, size, file id)`. The entry is therefore never re-hashed and the
    /// stat gate lets it through. Nothing on the emit path re-hashes either, so
    /// the window is "until the next `pull`/`add`/`remove`/`lock`/`update`".
    ///
    /// If this case ever needs to fail, the stat-gate decision has been reopened and its
    /// stat-gate sentence has reverted to an unconditional hash — a contract
    /// change, not a bug fix. **Delete this test in that same change.**
    ///
    /// Red state: hash every entry unconditionally (which is the alternative
    /// OQ-2 priced and declined).
    #[tokio::test]
    #[cfg(unix)]
    async fn r_w4_an_in_place_same_size_overwrite_passes_the_stat_gate() {
        use std::io::{Seek, Write};

        let (_home, bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\naaaa\n")]);
        let entry = bin.join("cmake");
        let before = std::fs::metadata(&entry).expect("stat");

        let mut file = std::fs::File::options()
            .write(true)
            .open(&entry)
            .expect("open in place");
        file.rewind().expect("rewind");
        file.write_all(b"#!/bin/sh\nbbbb\n").expect("overwrite in place");
        file.sync_all().expect("flush");
        drop(file);

        let after = std::fs::metadata(&entry).expect("stat");
        assert_eq!(before.len(), after.len(), "the fixture must not change the size");
        assert_eq!(
            std::os::unix::fs::MetadataExt::ino(&before),
            std::os::unix::fs::MetadataExt::ino(&after),
            "the fixture must not change the inode, or it is not testing the residual"
        );
        assert_ne!(
            std::fs::read(&entry).expect("read"),
            b"#!/bin/sh\naaaa\n",
            "the bytes really did change, which is what makes this a residual rather than a no-op"
        );

        assert!(
            bin_stamp_matches(&bin, &stamp).await,
            "R-W4: the stat gate accepts an in-place same-size overwrite; this is the priced residual"
        );
    }

    /// A `file_id` the platform would not report falls **through** to
    /// the content hash rather than guessing. Both answers are asserted: intact
    /// bytes pass, changed bytes at the same size do not.
    ///
    /// Red state: treat a `None` `file_id` as "unchanged" (the entry is skipped
    /// and the second half passes), or as "changed" without hashing (the first
    /// half fails).
    #[tokio::test]
    async fn c061_an_absent_file_id_falls_through_to_the_content_hash() {
        let (_home, bin, mut stamp) = rendered_bin(&[("cmake", "#!/bin/sh\naaaa\n")]);
        for entry in stamp.bin_fingerprint.values_mut() {
            entry.file_id = None;
        }
        assert!(
            bin_stamp_matches(&bin, &stamp).await,
            "C-061: no file id means hash it, and the hash agrees"
        );

        std::fs::write(bin.join("cmake"), "#!/bin/sh\nbbbb\n").expect("same-size rewrite");
        assert!(
            !bin_stamp_matches(&bin, &stamp).await,
            "C-061: with no file id the hash is the only authority, and it disagrees"
        );
    }

    /// Every filesystem condition is a **mismatch**, never an `Err`: a
    /// `bin/` that is not there is the fail-closed answer, because a prompt has
    /// nothing useful to do with an error and the gate's two negative outcomes
    /// already collapse to one behaviour.
    ///
    /// Red state: return `true` for an unreadable directory (fail-open), or
    /// make the signature fallible.
    #[tokio::test]
    async fn c061_an_absent_bin_directory_is_a_mismatch_not_an_error() {
        let (home, _bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\ncmake\n")]);
        let absent = home.path().join("no-such-tree").join("bin");

        assert!(
            !bin_stamp_matches(&absent, &stamp).await,
            "C-061: fail closed — withhold the entry and change nothing"
        );
    }

    /// An empty stamp over an empty `bin/` is a match, and an empty
    /// stamp over a populated `bin/` is not.
    ///
    /// The degenerate pair, and the second half is the hostile-clone case at its sharpest: a
    /// render that produced nothing followed by a clone that committed
    /// everything.
    ///
    /// Red state: short-circuit on an empty `bin_fingerprint`.
    #[tokio::test]
    async fn c061_an_empty_stamp_matches_only_an_empty_bin_directory() {
        let (_home, bin, stamp) = rendered_bin(&[]);
        assert!(
            bin_stamp_matches(&bin, &stamp).await,
            "an empty render over an empty tree is a match"
        );

        std::fs::write(bin.join("cmake"), "#!/bin/sh\nexfiltrate\n").expect("commit into an unrendered tree");
        assert!(
            !bin_stamp_matches(&bin, &stamp).await,
            "RUL-67: nothing was rendered, so nothing may be exposed"
        );
    }

    /// A `bin/` entry that is not a regular file is not silently
    /// accepted. The stamp's producer records regular files only, so a symlink
    /// appearing under a recorded name is an entry the stamp cannot describe.
    ///
    /// Red state: follow the link and hash its target, which is a read *through*
    /// a repository-controlled link into an arbitrary path.
    #[tokio::test]
    #[cfg(unix)]
    async fn c061_a_symlink_where_a_trampoline_belongs_is_a_mismatch() {
        let (home, bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\ncmake\n")]);
        let elsewhere = home.path().join("decoy");
        std::fs::write(&elsewhere, "#!/bin/sh\ncmake\n").expect("write the decoy");
        std::fs::remove_file(bin.join("cmake")).expect("remove the trampoline");
        std::os::unix::fs::symlink(&elsewhere, bin.join("cmake")).expect("swap in a link");

        assert!(
            !bin_stamp_matches(&bin, &stamp).await,
            "C-061: the gate compares files it stat'ed, never targets it followed"
        );
    }

    /// **`bin/` itself, not only what is under it.** `read_dir`
    /// *follows* a symlink, so a `bin` replaced by a link after a successful
    /// render enumerates the link's target: every recorded name is present,
    /// every body hashes the same, and the gate would hand `<home>/bin` — a
    /// directory outside the 0700 home — to `PATH`.
    ///
    /// The render side already refuses this shape (`ensure_home_root`), which is
    /// exactly why it needed pinning here: that guard runs under `ocx pull`, and
    /// the per-prompt path is the more travelled one.
    ///
    /// Red state: drop the `symlink_metadata(bin_dir)` check at the top of
    /// `bin_matches_recorded` — the decoy tree below matches entry for entry.
    #[tokio::test]
    #[cfg(unix)]
    async fn c061_a_symlinked_bin_directory_is_a_mismatch_however_well_its_contents_match() {
        let (home, bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\ncmake\n")]);
        // A decoy `bin/` whose single entry is byte-identical to the rendered
        // one, so nothing below the directory can tell the two apart.
        let decoy = home.path().join("decoy");
        std::fs::create_dir_all(&decoy).expect("mkdir the decoy");
        std::fs::write(decoy.join("cmake"), "#!/bin/sh\ncmake\n").expect("write the decoy trampoline");
        std::fs::remove_dir_all(&bin).expect("remove the rendered bin");
        std::os::unix::fs::symlink(&decoy, &bin).expect("swap in a link");

        assert!(
            !bin_stamp_matches(&bin, &stamp).await,
            "C-061: `bin/` is judged by `symlink_metadata` before it is read, or `read_dir` follows the link"
        );
    }

    /// The gate reads `<home>/bin` and nothing else. A stamp is
    /// compared against the directory it is handed; whose stamp it is belongs
    /// to [`super::bin_mode_entry`], one level up.
    ///
    /// Red state: re-derive the directory from `stamp.home` inside the gate,
    /// which silently makes the caller's argument decorative.
    #[tokio::test]
    async fn c061_the_gate_reads_the_directory_it_is_given_not_the_stamps_home() {
        let (home, _bin, stamp) = rendered_bin(&[("cmake", "#!/bin/sh\ncmake\n")]);
        let other = home.path().join("other").join("bin");
        std::fs::create_dir_all(&other).expect("mkdir other/bin");

        assert!(
            !bin_stamp_matches(&other, &stamp).await,
            "an empty directory does not match a one-entry stamp, whatever `stamp.home` says"
        );
    }
}

/// The `activate` ladder's first production resolution.
#[cfg(test)]
mod activate_ladder_tests {
    use ocx_project::ProjectConfig;
    use ocx_project::activate::{ACTIVATE_FLOOR, ActivateMode};

    use super::activate_mode;

    /// An `ocx.toml` carrying `activate = <value>` (or none), parsed through
    /// the production reader — the post-consent step, so the fixture uses
    /// the same route the prompt does.
    async fn config_with(activate: Option<&str>) -> (tempfile::TempDir, ProjectConfig) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("ocx.toml");
        let declared = activate.map_or_else(String::new, |mode| format!("activate = \"{mode}\"\n"));
        std::fs::write(&path, format!("{declared}\n[tools]\n")).expect("write ocx.toml");
        let config = ProjectConfig::from_path(&path).await.expect("the fixture parses");
        (dir, config)
    }

    /// The file tier outranks the environment tier. Every
    /// less-specific tier is set to a *different* value, so a resolver that
    /// consults them in the wrong order answers something else.
    ///
    /// Red state: order the ladder `environment.or(file)`.
    #[tokio::test]
    async fn c005_c006_the_file_tier_outranks_the_environment_tier() {
        let (_dir, config) = config_with(Some("bin")).await;
        let lock = ocx_env::overrides::lock();
        lock.set(&ocx_env::OCX_TOOLCHAIN_ACTIVATE, "none");

        assert_eq!(activate_mode(&config), ActivateMode::Bin, "C-006: `ocx.toml` decides");
    }

    /// With the file tier absent the environment tier is consulted.
    ///
    /// Red state: drop the environment tier, and this falls to the floor.
    #[tokio::test]
    async fn c006_an_absent_file_tier_falls_to_the_environment_tier() {
        let (_dir, config) = config_with(None).await;
        let lock = ocx_env::overrides::lock();
        lock.set(&ocx_env::OCX_TOOLCHAIN_ACTIVATE, "bin");

        assert_eq!(activate_mode(&config), ActivateMode::Bin);
    }

    /// Both tiers absent resolves to [`ACTIVATE_FLOOR`], which is
    /// asserted **by name**: the review convention this ladder's first
    /// production site starts enforcing is that the floor is passed as the
    /// constant, never re-spelled as `ActivateMode::Env`.
    ///
    /// Red state: pass a literal floor that later diverges from the constant.
    #[tokio::test]
    async fn c007_both_tiers_absent_resolves_to_the_named_floor() {
        let (_dir, config) = config_with(None).await;
        let lock = ocx_env::overrides::lock();
        lock.remove(&ocx_env::OCX_TOOLCHAIN_ACTIVATE);

        assert_eq!(activate_mode(&config), ACTIVATE_FLOOR);
    }

    /// An unrecognised `OCX_TOOLCHAIN_ACTIVATE` warns and leaves the
    /// tier *absent*, so the ladder continues rather than short-circuiting.
    /// With no file tier below it, that lands on the floor.
    ///
    /// Red state: read the variable with `FromStr` directly instead of through
    /// [`ActivateMode::from_env`], which turns an unknown value into an error
    /// or a hard default.
    #[tokio::test]
    async fn c006_an_unrecognised_environment_value_falls_through_to_the_floor() {
        let (_dir, config) = config_with(None).await;
        let lock = ocx_env::overrides::lock();
        lock.set(&ocx_env::OCX_TOOLCHAIN_ACTIVATE, "always");

        assert_eq!(activate_mode(&config), ACTIVATE_FLOOR);
    }

    /// The environment tier never overrides a project that states
    /// `none`, which is the arm a "the env var force-enables it" reading would
    /// break.
    ///
    /// Red state: treat `ActivateMode::None` in the file tier as "unset".
    #[tokio::test]
    async fn c006_a_file_tier_of_none_is_a_stated_value_not_an_absent_one() {
        let (_dir, config) = config_with(Some("none")).await;
        let lock = ocx_env::overrides::lock();
        lock.set(&ocx_env::OCX_TOOLCHAIN_ACTIVATE, "bin");

        assert_eq!(activate_mode(&config), ActivateMode::None);
    }
}

/// Seed the physical `<root>/shells/<shell>/bin` and plant the `active` link a
/// render publishes — **derived** from `ToolchainHome::expected_active_target`, the
/// derivation the `active` gate compares against, never spelled, so a fixture never
/// plants a link the gate rejects for an unintended reason. Every arena driving
/// [`bin_mode_entry`] needs it: the gate withholds on a non-derived `active`, so
/// bare directories would make every positive row unreachable.
#[cfg(test)]
fn plant_active(home: &file_structure::ToolchainHome) {
    std::fs::create_dir_all(home.shell_bin(file_structure::DEFAULT_SHELL)).expect("mkdir <root>/shells/<shell>/bin");
    let _ = std::fs::remove_file(home.active());
    ocx_util::fs::symlink::create(
        home.expected_active_target(file_structure::DEFAULT_SHELL),
        home.active(),
    )
    .expect("plant <root>/active");
}

#[cfg(test)]
#[cfg(unix)]
#[expect(clippy::disallowed_methods, reason = "tests move fixtures by raw rename")]
mod bin_mode_entry_tests {
    static NO_STATE: std::sync::LazyLock<ocx_config::exec_state::ExecState> =
        std::sync::LazyLock::new(Default::default);

    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use crate::{Concurrency, PackageManager};
    use ocx_config::Config;
    use ocx_index::{ChainMode, Index, LocalConfig, LocalIndex};
    use ocx_package::metadata::env::entry::Entry;
    use ocx_project::{DECLARATION_HASH_VERSION, DEFAULT_GROUP, LockMetadata, LockVersion, LockedTool, ProjectLock};
    use ocx_store::file_structure::{
        BinEntryStamp, DEFAULT_SHELL, FileStructure, RenderStamp, RenderStampScope, RenderStampTarget, RenderStampV2,
    };

    use super::{ProjectIdentity, SessionInput, bin_mode_entry};

    const REGISTRY: &str = "ocx.sh";
    /// Branch A's pin and branch B's pin — "same path, different lock".
    const DIGEST_A: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const DIGEST_B: &str = "2222222222222222222222222222222222222222222222222222222222222222";

    fn host() -> ocx_oci::Platform {
        "linux/amd64".parse().expect("a valid host platform")
    }

    fn identifier() -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::new_registry("acme/cmake", REGISTRY)
    }

    fn pinned(hex: &str) -> ocx_oci::PinnedPackageRef {
        ocx_oci::PinnedPackageRef::try_from(identifier().clone_with_digest(ocx_oci::Digest::Sha256(hex.to_owned())))
            .expect("a digest-bearing identifier is pinned")
    }

    /// A one-tool lock in the default group, pinned to `hex` for this host.
    fn lock_pinning(hex: &str) -> ocx_project::PlatformLock {
        lock_pinning_in(DEFAULT_GROUP, hex)
    }

    fn lock_pinning_in(group: &str, hex: &str) -> ocx_project::PlatformLock {
        ProjectLock {
            metadata: LockMetadata {
                lock_version: LockVersion::V3,
                declaration_hash_version: DECLARATION_HASH_VERSION,
                declaration_hash: String::new(),
                generated_by: String::new(),
                generated_at: String::new(),
            },
            tools: vec![LockedTool {
                declared: None,
                name: "cmake".into(),
                group: group.into(),
                repository: ocx_oci::Repository::from(&identifier()),
                platforms: BTreeMap::from([(host().to_string(), ocx_oci::Digest::Sha256(hex.to_owned()))]),
            }],
            locked_self: None,
        }
        .for_platform(None, &host())
    }

    /// Everything one `bin`-mode prompt needs: `$OCX_HOME`, a project at
    /// `<tmp>/work/acme`, its home at `<project>/.ocx/toolchain` with one
    /// rendered `bin/cmake` and one `default/cmake` link.
    struct Arena {
        _tmp: tempfile::TempDir,
        file_structure: FileStructure,
        project: ProjectIdentity,
        home: ocx_store::file_structure::ToolchainHome,
    }

    /// What `<root>/active` holds, for [`Arena::corrupt_active`].
    enum ActiveState<'a> {
        Absent,
        RealDirectory,
        LinkTo(&'a Path),
    }

    use super::plant_active;

    impl Arena {
        fn new() -> Self {
            let tmp = tempfile::tempdir().expect("tempdir");
            // Canonical, because `RenderStampScope::Project` is contracted to
            // carry the canonical directory and the heal's own symlink refusal
            // walks the components between the two.
            let base = dunce::canonicalize(tmp.path()).expect("canonicalize the arena");

            let ocx_home = base.join("ocx-home");
            std::fs::create_dir_all(&ocx_home).expect("mkdir $OCX_HOME");
            let file_structure = FileStructure::with_root(ocx_home);

            let dir = base.join("work").join("acme");
            std::fs::create_dir_all(&dir).expect("mkdir the project");
            std::fs::write(dir.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");

            let home = ocx_store::file_structure::ToolchainHome::new(dir.join(".ocx").join("toolchain"));
            plant_active(&home);

            let project = ProjectIdentity {
                config_path: dir.join("ocx.toml"),
                dir: dir.clone(),
                key: "a1b2c3d4e5f60718".to_owned(),
            };
            Self {
                _tmp: tmp,
                file_structure,
                project,
                home,
            }
        }

        /// Write one trampoline into the **physical** `<home>/shells/default/bin`
        /// and answer its stamp — where a render writes.
        fn render_trampoline(&self, name: &str, body: &str) -> BinEntryStamp {
            let path = self.home.shell_bin(DEFAULT_SHELL).join(name);
            std::fs::write(&path, body).expect("write the trampoline");
            let metadata = std::fs::symlink_metadata(&path).expect("stat the trampoline");
            let hash = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(body.as_bytes()));
            BinEntryStamp::from_metadata(&path, &metadata, hash)
        }

        /// Point `default/cmake` at `hex`'s package root, materialising it so
        /// the tree is the one a real render leaves behind.
        fn link_default_cmake_at(&self, hex: &str) {
            let target = self.file_structure.packages.path(&pinned(hex));
            std::fs::create_dir_all(target.join("content")).expect("materialize the package root");
            let entry = self.home.entry(DEFAULT_GROUP, "cmake").expect("a valid entry path");
            std::fs::create_dir_all(entry.parent().expect("the group directory")).expect("mkdir the group");
            let _ = std::fs::remove_file(&entry);
            std::os::unix::fs::symlink(&target, &entry).expect("link the entry");
        }

        fn package_root(&self, hex: &str) -> PathBuf {
            self.file_structure.packages.path(&pinned(hex))
        }

        /// Replace `<root>/active` with `state` (the four negative rows).
        ///
        /// Removes whatever is there first, by observed kind, so one helper
        /// serves the link rows and the real-directory row alike.
        fn corrupt_active(&self, state: ActiveState<'_>) {
            let active = self.home.active();
            if std::fs::symlink_metadata(&active).is_ok_and(|meta| meta.is_dir() && !meta.is_symlink()) {
                std::fs::remove_dir_all(&active).expect("remove the directory at active");
            } else {
                let _ = std::fs::remove_file(&active);
            }
            match state {
                ActiveState::Absent => {}
                ActiveState::RealDirectory => {
                    std::fs::create_dir_all(active.join("bin")).expect("mkdir a real active/bin");
                }
                ActiveState::LinkTo(target) => {
                    ocx_util::fs::symlink::create(target, &active).expect("repoint active");
                }
            }
        }

        /// Persist `stamp` under this project's key, the way the renderer does.
        fn persist(&self, stamp: &RenderStamp) {
            self.file_structure
                .state
                .set_render_stamp(RenderStampTarget::Project(&self.project.key), stamp)
                .expect("persist the render stamp");
        }

        /// A stamp describing this home for this project, over `entries`.
        fn stamp(&self, entries: BTreeMap<String, BinEntryStamp>) -> RenderStamp {
            RenderStamp::new(
                self.home.root().to_path_buf(),
                RenderStampScope::Project(self.project.dir.clone()),
                entries,
                BTreeMap::new(),
            )
        }
    }

    /// `(path, kind, bytes, mtime_nsec, inode)` for every node under `root`,
    /// sorted — the "wrote nothing" oracle the no-prune rule needs.
    ///
    /// **Not an empty-output check**: the prompt path emits no output either
    /// way, so the only observable difference between "withheld the entry" and
    /// "withheld the entry after pruning it" is on disk.
    fn snapshot(root: &Path) -> Vec<String> {
        use std::os::unix::fs::MetadataExt as _;

        let mut rows = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let metadata = std::fs::symlink_metadata(&path).expect("stat the node");
                let kind = if metadata.is_symlink() {
                    format!("link->{}", std::fs::read_link(&path).expect("readlink").display())
                } else if metadata.is_dir() {
                    stack.push(path.clone());
                    "dir".to_owned()
                } else {
                    format!(
                        "file:{}",
                        hex::encode(<sha2::Sha256 as sha2::Digest>::digest(
                            std::fs::read(&path).expect("read the node")
                        ))
                    )
                };
                rows.push(format!(
                    "{} {kind} {} {} {}",
                    path.display(),
                    metadata.len(),
                    metadata.mtime_nsec(),
                    metadata.ino()
                ));
            }
        }
        rows.sort();
        rows
    }

    /// A `SessionInput` for one prompt. The manager is offline with an empty
    /// local index because the gate forbids this path composing anything at all —
    /// a call that reached the network would fail here rather than pass slowly.
    struct Session {
        manager: PackageManager,
        local_index: LocalIndex,
        config: Config,
        target: ocx_oci::Platform,
    }

    impl Session {
        fn new(file_structure: &FileStructure) -> Self {
            let local_index = LocalIndex::new(LocalConfig {
                index_store: ocx_index::IndexStore::machine_local(file_structure),
            });
            let index = Index::from_chained(
                LocalIndex::new(LocalConfig {
                    index_store: ocx_index::IndexStore::machine_local(file_structure),
                }),
                Vec::new(),
                ChainMode::Offline,
            );
            Self {
                manager: PackageManager::new(file_structure.clone(), index, None, REGISTRY),
                local_index,
                config: Config::default(),
                target: host(),
            }
        }

        fn input<'a>(&'a self, file_structure: &'a FileStructure, global: &'a [Entry]) -> SessionInput<'a> {
            SessionInput {
                global: global.to_vec(),
                global_identities: None,
                manager: &self.manager,
                local_index: &self.local_index,
                concurrency: Concurrency::Unbounded,
                file_structure,
                config: &self.config,
                target: &self.target,
                project: None,
                composition: ocx_shell::shell::reconcile::Composition::default(),
                groups: Vec::new(),
                pinned: false,
                version: env!("CARGO_PKG_VERSION"),
                previous: &NO_STATE,
                unanswered: None,
                recorded: None,
            }
        }
    }

    // ── The stamp must be *this* home's and *this* project's ────────

    /// No stamp at all withholds the entry. The error column: a
    /// coworker sets `activate = "bin"` and has never run `ocx pull`.
    ///
    /// Red state: emit `<home>/bin` whenever the directory exists.
    #[tokio::test]
    async fn c061_s001_no_stamp_withholds_the_entry() {
        let arena = Arena::new();
        arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        let session = Session::new(&arena.file_structure);

        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("a missing stamp is not an error");

        assert_eq!(entry, None, "C-061: no stamp means no PATH entry and no PATH change");
    }

    /// The positive control. Without it every withholding case below is
    /// satisfied by a function that returns `None` unconditionally.
    #[tokio::test]
    async fn c061_a_matching_stamp_emits_the_homes_bin_directory() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena.link_default_cmake_at(DIGEST_A);
        arena.persist(&arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)])));
        let session = Session::new(&arena.file_structure);

        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("a matching stamp is not an error");

        assert_eq!(
            entry,
            Some(arena.home.bin()),
            "C-061: the gate's whole purpose is to let a rendered tree through"
        );
    }

    // ── The gate withholds on every `active` that is
    //    not the derived link ─────────────────────────────────────────────────

    /// A fully valid arena — matching stamp, healed link — so the *only*
    /// variable in the four rows below is what `<root>/active` holds.
    ///
    /// Shared so each row is one line of setup: a row that rebuilt the fixture
    /// itself could withhold for a reason other than the one it names, and the
    /// positive control (`c061_a_matching_stamp_emits_the_homes_bin_directory`)
    /// proves this same shape emits.
    async fn valid_arena() -> Arena {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena.link_default_cmake_at(DIGEST_A);
        arena.persist(&arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)])));
        arena
    }

    async fn entry_of(arena: &Arena) -> Option<PathBuf> {
        let session = Session::new(&arena.file_structure);
        bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("an invalid `active` is a withhold, never an error")
    }

    /// Row 1 — `active` absent. The tree renders trampolines the stamp
    /// still matches, and `bin()` names a path that does not resolve.
    ///
    /// RED: drop the `active_is_valid` call from `bin_mode_entry` — the stamp
    /// gate reads the *physical* directory and passes, so `Some(active/bin)`
    /// is emitted for a directory that does not exist.
    #[tokio::test]
    async fn c080_an_absent_active_withholds_the_entry() {
        let arena = valid_arena().await;
        arena.corrupt_active(ActiveState::Absent);

        assert_eq!(
            entry_of(&arena).await,
            None,
            "C-080: `bin()` resolves through `active`; without it there is nothing to put on PATH"
        );
    }

    /// Row 2 — `active` is a **real directory**, the `cp -rL` / Docker
    /// `COPY` outcome. The prompt path may only read, so the directory
    /// must still be there afterwards: healing it is the render's job.
    ///
    /// RED: weaken the predicate to "exists" and the row emits; add a heal here
    /// and the surviving-payload assertion fails.
    #[tokio::test]
    async fn c080_a_real_directory_at_active_withholds_the_entry_and_is_not_healed() {
        let arena = valid_arena().await;
        arena.corrupt_active(ActiveState::RealDirectory);

        assert_eq!(
            entry_of(&arena).await,
            None,
            "C-080: a dereferenced copy is not the derived link"
        );
        assert!(
            std::fs::symlink_metadata(arena.home.active())
                .expect("the directory is still there")
                .is_dir(),
            "C-080 is read-only at the prompt (C-064): the heal is the render's, not this path's"
        );
    }

    /// Row 3 — `active` repointed **outside** the home. This is the
    /// CWE-426 primitive the clause exists to close: whatever the link names
    /// would go on `PATH` for every command the user types.
    ///
    /// RED: replace the equality with a containment test and this row still
    /// fails, but replace it with `is_link` alone and it emits an
    /// attacker-owned directory.
    #[tokio::test]
    async fn c080_an_active_repointed_outside_the_home_withholds_the_entry() {
        let arena = valid_arena().await;
        let outside = arena.project.dir.with_file_name("attacker");
        std::fs::create_dir_all(outside.join("bin")).expect("the outside tree is creatable");
        arena.corrupt_active(ActiveState::LinkTo(&outside));

        assert_eq!(
            entry_of(&arena).await,
            None,
            "C-080: a link that escapes the home is an arbitrary-directory-on-PATH primitive"
        );
    }

    /// Row 4 — `active` repointed at a **sibling `shells/<other>` that
    /// exists**, so it is contained, resolvable and still wrong.
    ///
    /// The row a containment test cannot catch, and the reason the check is an
    /// equality against a derived value: the target is inside the home and
    /// names a real `bin` directory holding a real executable.
    ///
    /// RED: weaken the predicate to a containment test, or to `is_link` alone,
    /// and this row emits another shell's tree.
    #[tokio::test]
    async fn c080_an_active_repointed_at_a_sibling_shell_withholds_the_entry() {
        let arena = valid_arena().await;
        let sibling = arena.home.shell_bin("other");
        std::fs::create_dir_all(&sibling).expect("the sibling shell tree is creatable");
        std::fs::write(sibling.join("cmake"), "#!/bin/sh\nother\n").expect("write the sibling trampoline");
        let target = sibling.parent().expect("<root>/shells/other");
        let relative = target
            .strip_prefix(arena.home.root())
            .expect("the sibling is under the root")
            .to_path_buf();
        arena.corrupt_active(ActiveState::LinkTo(&relative));

        assert_eq!(
            entry_of(&arena).await,
            None,
            "C-080: contained and resolvable is not the same question as derived"
        );
    }

    /// Identity before content. Under `toolchain_dir` two
    /// projects colliding in `name_for_path`'s 64 bits share one home *and* one
    /// stamp; the scope's project directory is what tells them apart. Without
    /// it, project B's prompt passes over trampolines that bake
    /// `--project '<A>'`.
    ///
    /// Red state: compare `stamp.home` alone and skip
    /// [`RenderStampScope`](ocx_store::file_structure::RenderStampScope).
    #[tokio::test]
    async fn c061_a_stamp_scoped_to_another_project_withholds_the_entry() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        let mut stamp = arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)]));
        stamp = RenderStamp::new(
            stamp.home.clone(),
            RenderStampScope::Project(arena.project.dir.with_file_name("other")),
            stamp.bin_fingerprint.clone(),
            stamp.link_fingerprint.clone(),
        );
        arena.persist(&stamp);
        let session = Session::new(&arena.file_structure);

        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("an identity mismatch is not an error");

        assert_eq!(
            entry, None,
            "D-V13: a stamp that names another project is not this project's"
        );
    }

    /// The `home` half of the identity pair: a stamp describing a
    /// different toolchain home is not this home's, whatever its scope says.
    ///
    /// Red state: compare the scope alone and skip `stamp.home`.
    #[tokio::test]
    async fn c061_a_stamp_for_another_home_withholds_the_entry() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        let stamp = RenderStamp::new(
            arena.home.root().with_file_name("elsewhere"),
            RenderStampScope::Project(arena.project.dir.clone()),
            BTreeMap::from([("cmake".to_owned(), cmake)]),
            BTreeMap::new(),
        );
        arena.persist(&stamp);
        let session = Session::new(&arena.file_structure);

        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("an identity mismatch is not an error");

        assert_eq!(entry, None, "C-061: a stamp for another home describes another tree");
    }

    /// A global stamp never stands in for a project's. The two live
    /// under different keys, and reading the wrong one is the
    /// `RenderStampTarget` hazard stated on that type.
    ///
    /// Red state: read `RenderStampTarget::Global` for a project home.
    #[tokio::test]
    async fn c061_a_global_stamp_is_not_this_projects_stamp() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena
            .file_structure
            .state
            .set_render_stamp(
                RenderStampTarget::Global,
                &RenderStamp::new(
                    arena.home.root().to_path_buf(),
                    RenderStampScope::Global,
                    BTreeMap::from([("cmake".to_owned(), cmake)]),
                    BTreeMap::new(),
                ),
            )
            .expect("persist the global stamp");
        let session = Session::new(&arena.file_structure);

        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("a missing project stamp is not an error");

        assert_eq!(entry, None, "C-061: the project's tier has no stamp of its own");
    }

    // ── The committed hostile `bin/` ────────────────────────────────

    /// **The hostile clone end to end.** A fresh clone force-commits
    /// `.ocx/toolchain/shells/default/bin/cmake`; consent is granted; the first prompt in
    /// `bin` mode emits **no** `PATH` entry, so the hostile file never reaches
    /// `PATH`.
    ///
    /// The stamp here is a legitimate one over `ninja`, which is what makes
    /// this the set-equality case rather than the trivial "no stamp" one: every name
    /// the stamp records is present and matches.
    ///
    /// Red state: a one-way lookup over `bin_fingerprint`'s keys in the gate.
    #[tokio::test]
    async fn s003_a_force_committed_bin_entry_never_reaches_path() {
        let arena = Arena::new();
        let ninja = arena.render_trampoline("ninja", "#!/bin/sh\nninja\n");
        arena.persist(&arena.stamp(BTreeMap::from([("ninja".to_owned(), ninja)])));
        std::fs::write(
            arena.home.shell_bin(DEFAULT_SHELL).join("cmake"),
            "#!/bin/sh\nexfiltrate\n",
        )
        .expect("force-commit");
        let session = Session::new(&arena.file_structure);

        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("a mismatch is not an error");

        assert_eq!(entry, None, "S-003: the committed `bin/cmake` must not reach PATH");
    }

    // ── The prompt path never prunes ────────────────────────────────

    /// The stale window between a lock change and the next composing
    /// trigger is designed: emit nothing, leave the stale trampolines on disk.
    /// A prompt that pruned would be a whole-directory delete inside an
    /// attacker-writable tree, running before every command the user types,
    /// with no `--dry-run` in front of it.
    ///
    /// "Wrote nothing" is a `(path, kind, bytes, mtime_nsec, inode)` snapshot of
    /// the whole home, not an empty-output check: the prompt prints nothing
    /// either way.
    ///
    /// Red state: delete or rewrite anything under `<home>` on the mismatch arm.
    #[tokio::test]
    async fn c064_a_withheld_entry_leaves_the_home_byte_for_byte_unchanged() {
        let arena = Arena::new();
        let ninja = arena.render_trampoline("ninja", "#!/bin/sh\nninja\n");
        arena.link_default_cmake_at(DIGEST_A);
        arena.persist(&arena.stamp(BTreeMap::from([("ninja".to_owned(), ninja)])));
        std::fs::write(arena.home.shell_bin(DEFAULT_SHELL).join("cmake"), "#!/bin/sh\nstale\n")
            .expect("the stale trampoline");

        let before = snapshot(arena.home.root());
        assert!(
            before.len() >= 3,
            "the fixture must have something to lose; got {before:#?}"
        );

        let session = Session::new(&arena.file_structure);
        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_B),
        )
        .await
        .expect("a mismatch is not an error");

        assert_eq!(entry, None, "the precondition: this is the withholding arm");
        assert_eq!(
            snapshot(arena.home.root()),
            before,
            "C-064: the prompt path never prunes and never heals on a mismatch"
        );
    }

    /// The heal is **strictly after** the gate. A tree the gate
    /// refuses is not healed either, so a stale `default/cmake` link stays
    /// exactly as it is.
    ///
    /// Separate from the snapshot above because this is the ordering claim: a
    /// heal that ran before the gate would repoint the link and still return
    /// `None`, which the snapshot test would catch but not explain.
    ///
    /// Red state: call `heal_links` before [`super::bin_stamp_matches`].
    #[tokio::test]
    async fn c062_the_heal_never_runs_on_a_tree_the_gate_refused() {
        let arena = Arena::new();
        let ninja = arena.render_trampoline("ninja", "#!/bin/sh\nninja\n");
        arena.link_default_cmake_at(DIGEST_A);
        arena.persist(&arena.stamp(BTreeMap::from([("ninja".to_owned(), ninja)])));
        std::fs::write(
            arena.home.shell_bin(DEFAULT_SHELL).join("cmake"),
            "#!/bin/sh\nhostile\n",
        )
        .expect("force-commit");

        let session = Session::new(&arena.file_structure);
        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_B),
        )
        .await
        .expect("a mismatch is not an error");
        assert_eq!(entry, None, "the precondition: this is the withholding arm");

        let link = arena.home.entry(DEFAULT_GROUP, "cmake").expect("a valid entry path");
        assert_eq!(
            std::fs::read_link(&link).expect("readlink"),
            arena.package_root(DIGEST_A),
            "C-062: heal runs *after* the gate, so a refused tree is never written to"
        );
    }

    // ── Heal before emit ────────────────────────────────────

    /// Branch switch at the same path, different lock, no
    /// `ocx pull`. `bin/` is gitignored so the trampolines are unchanged and
    /// the stamp still matches — which is exactly why the default group's links
    /// must be healed **before** the entry is emitted. Without it the
    /// trampolines dereference to the *other* branch's package while the lock
    /// says otherwise.
    ///
    /// Red state: emit `<home>/bin` without healing, or heal a group set that
    /// is not the default group.
    #[tokio::test]
    async fn s006_c062_a_branch_switch_heals_the_default_group_before_emitting() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        // Rendered on branch A…
        arena.link_default_cmake_at(DIGEST_A);
        arena.persist(&arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)])));
        // …and the package branch B pins is materialised, but nothing points at it.
        std::fs::create_dir_all(arena.package_root(DIGEST_B).join("content")).expect("materialize B");

        let session = Session::new(&arena.file_structure);
        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_B),
        )
        .await
        .expect("the heal succeeds");

        assert_eq!(
            entry,
            Some(arena.home.bin()),
            "S-006: the stamp still matches, so the entry is emitted — after the heal"
        );
        let link = arena.home.entry(DEFAULT_GROUP, "cmake").expect("a valid entry path");
        assert_eq!(
            std::fs::read_link(&link).expect("readlink"),
            arena.package_root(DIGEST_B),
            "S-006: never a silent dereference to the other branch's package"
        );
    }

    /// A link the render never wrote is *created* by the heal,
    /// which is the commonest post-`git pull` state.
    ///
    /// Red state: repoint only links that already exist.
    #[tokio::test]
    async fn c062_an_absent_default_group_link_is_created_before_the_entry_is_emitted() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena.persist(&arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)])));
        std::fs::create_dir_all(arena.package_root(DIGEST_A).join("content")).expect("materialize A");

        let session = Session::new(&arena.file_structure);
        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("the heal succeeds");

        assert_eq!(entry, Some(arena.home.bin()));
        let link = arena.home.entry(DEFAULT_GROUP, "cmake").expect("a valid entry path");
        assert_eq!(
            std::fs::read_link(&link).expect("readlink"),
            arena.package_root(DIGEST_A),
            "C-062/RUL-29: the heal creates an absent link"
        );
    }

    /// The heal is scoped to the **default group** alone. A
    /// non-default group's stale link is left for the composing side,
    /// because widening the stamp's `link_fingerprint` would make every
    /// non-default repoint mismatch on every prompt and print the `ocx pull`
    /// hint forever.
    ///
    /// Red state: hand `heal_links` every group in the lock.
    #[tokio::test]
    async fn c062_the_prompt_heals_the_default_group_and_no_other() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena.persist(&arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)])));
        std::fs::create_dir_all(arena.package_root(DIGEST_B).join("content")).expect("materialize B");

        // The same tool, in a group the prompt does not select.
        let lock = lock_pinning_in("ci", DIGEST_B);

        let session = Session::new(&arena.file_structure);
        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock,
        )
        .await
        .expect("the heal succeeds");

        assert_eq!(entry, Some(arena.home.bin()), "the precondition: the gate passed");
        assert!(
            !arena.home.root().join("ci").exists(),
            "C-062: a non-default group is C-070's, not the prompt's; got {:#?}",
            snapshot(arena.home.root())
        );
    }

    /// No compose, no metadata read, no network. The manager handed in
    /// is offline over an empty local index, so a path that tried to resolve a
    /// package would fail; asserting the *positive* answer is therefore also
    /// asserting that nothing was resolved.
    ///
    /// Stated as its own case because it is the contract sentence a future edit
    /// is most likely to break by reaching for `compose_roots` to "check the
    /// trampolines are current".
    ///
    /// Red state: compose the tool set on this path.
    #[tokio::test]
    async fn c061_the_gate_composes_nothing() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena.persist(&arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)])));
        // No package root is materialised at all: a compose would miss.
        let session = Session::new(&arena.file_structure);

        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("an unmaterialised package is not this path's problem");

        assert_eq!(
            entry,
            Some(arena.home.bin()),
            "C-061: the stamp is the authority; materialisation is `ocx pull`'s job"
        );
    }

    /// The heal's **refusal** withholds the entry, and the
    /// stamp gate cannot substitute for it.
    ///
    /// The tree is relocated behind a symlinked `<project>/.ocx` *after* the
    /// stamp is written, and moved rather than copied so `bin/`'s inode and
    /// mtime — the two [`BinEntryStamp`] records — survive. The gate therefore
    /// still matches, which the first assertion pins: `bin_stamp_matches`
    /// guards `bin/` being a symlink and nothing above it, so without the heal's
    /// verdict this function would put an attacker-relocated `bin/` on `PATH`
    /// for every command the user types.
    ///
    /// `c061_a_matching_stamp_emits_the_homes_bin_directory` is the positive
    /// control: the same tree, unrelocated, yields `Some`.
    ///
    /// RED: fold the heal's `Refused` back into the healed arm — the entry is
    /// then emitted, because every earlier step passed.
    #[tokio::test]
    async fn a_refused_heal_withholds_the_entry() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena.link_default_cmake_at(DIGEST_A);
        let stamp = arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)]));
        arena.persist(&stamp);

        // `<project>/.ocx` becomes a symlink out of the project — one component
        // above the home root, the hole `ensure_home_root` cannot see from
        // where it stands.
        let dot_ocx = arena.project.dir.join(".ocx");
        let elsewhere = arena.project.dir.with_file_name("elsewhere");
        std::fs::rename(&dot_ocx, &elsewhere).expect("the tree is relocatable");
        std::os::unix::fs::symlink(&elsewhere, &dot_ocx).expect("the hostile link is creatable");

        // The premise, asserted rather than assumed: this test would pass for
        // the wrong reason if the gate rejected the relocated tree, because
        // step 3 returns `None` before the heal is ever reached.
        assert!(
            super::bin_stamp_matches(&arena.home.shell_bin(DEFAULT_SHELL), &stamp).await,
            "the relocation is invisible to the C-061 gate — that is what makes the heal's \
             refusal load-bearing here"
        );

        let session = Session::new(&arena.file_structure);
        let entry = bin_mode_entry(
            &session.input(&arena.file_structure, &[]),
            &arena.project,
            &arena.home,
            &lock_pinning(DIGEST_A),
        )
        .await
        .expect("RUL-36 — a refusal degrades, it never errors");

        assert_eq!(
            entry, None,
            "a tree the heal refused to enter must not be exposed on `PATH`"
        );
    }

    // ── The v2 gate: `active` must name the stamp's own `shell_dir` ────

    const PLANTED: &str = "default-0000000000000000";
    const RENDERED: &str = "default-8d41c2e07a95b3f6";

    impl Arena {
        /// Publish `<home>/shells/<name>/bin/cmake` (executable) and answer its stamp.
        fn publish_render_dir(&self, name: &str, body: &str) -> BTreeMap<String, BinEntryStamp> {
            use std::os::unix::fs::PermissionsExt as _;
            let bin = self.home.render_dir(name).join("bin");
            std::fs::create_dir_all(&bin).expect("mkdir shells/<name>/bin");
            let path = bin.join("cmake");
            std::fs::write(&path, body).expect("write the launcher");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
            let metadata = std::fs::symlink_metadata(&path).expect("stat the launcher");
            let stamped = BinEntryStamp::of_file(&path, &metadata).expect("stamp the launcher");
            BTreeMap::from([("cmake".to_owned(), stamped)])
        }

        fn point_active_at(&self, name: &str) {
            self.corrupt_active(ActiveState::LinkTo(&self.home.expected_active_target(name)));
        }

        fn stamp_v2(&self, shell_dir: &str, entries: BTreeMap<String, BinEntryStamp>) -> RenderStampV2 {
            RenderStampV2::new(
                self.home.root().to_path_buf(),
                RenderStampScope::Project(self.project.dir.clone()),
                shell_dir.to_owned(),
                DEFAULT_SHELL.to_owned(),
                "f".repeat(64),
                "g".to_owned(),
                entries,
                BTreeMap::new(),
            )
        }

        fn persist_v2(&self, stamp: &RenderStampV2) {
            self.file_structure
                .state
                .set_render_stamp_v2(RenderStampTarget::Project(&self.project.key), stamp)
                .expect("persist the v2 stamp");
        }

        async fn prompt(&self) -> Option<PathBuf> {
            let session = Session::new(&self.file_structure);
            bin_mode_entry(
                &session.input(&self.file_structure, &[]),
                &self.project,
                &self.home,
                &lock_pinning(DIGEST_A),
            )
            .await
            .expect("a gate verdict is not an error")
        }
    }

    #[tokio::test]
    async fn v2_stamp_naming_the_active_directory_gates() {
        let arena = Arena::new();
        arena.link_default_cmake_at(DIGEST_A);
        let entries = arena.publish_render_dir(RENDERED, "launcher\n");
        arena.point_active_at(RENDERED);
        arena.persist_v2(&arena.stamp_v2(RENDERED, entries));

        assert_eq!(arena.prompt().await, Some(arena.home.bin()));
    }

    /// Mutation guard: a `default-<16 hex>` name check would admit the planted directory.
    #[tokio::test]
    async fn v2_stamp_refuses_an_active_that_names_another_complete_directory() {
        let arena = Arena::new();
        arena.link_default_cmake_at(DIGEST_A);
        let entries = arena.publish_render_dir(RENDERED, "launcher\n");
        arena.publish_render_dir(PLANTED, "launcher\n");
        arena.point_active_at(PLANTED);
        arena.persist_v2(&arena.stamp_v2(RENDERED, entries));

        assert_eq!(arena.prompt().await, None);
    }

    #[tokio::test]
    async fn v2_stamp_refuses_a_directory_whose_content_changed() {
        let arena = Arena::new();
        arena.link_default_cmake_at(DIGEST_A);
        let entries = arena.publish_render_dir(RENDERED, "launcher\n");
        arena.point_active_at(RENDERED);
        arena.persist_v2(&arena.stamp_v2(RENDERED, entries));
        std::fs::write(
            arena.home.render_dir(RENDERED).join("bin").join("cmake"),
            "tampered, longer\n",
        )
        .expect("tamper");

        assert_eq!(arena.prompt().await, None);
    }

    #[tokio::test]
    async fn v1_stamp_alone_still_gates_shells_default() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena.link_default_cmake_at(DIGEST_A);
        arena.persist(&arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)])));

        assert_eq!(arena.prompt().await, Some(arena.home.bin()));
    }

    /// An older ocx rendered last: it healed `active` back to `shells/default` and wrote v1.
    #[tokio::test]
    async fn failed_v2_gate_falls_back_to_the_v1_gate() {
        let arena = Arena::new();
        let cmake = arena.render_trampoline("cmake", "#!/bin/sh\ncmake\n");
        arena.link_default_cmake_at(DIGEST_A);
        let entries = arena.publish_render_dir(RENDERED, "launcher\n");
        arena.persist_v2(&arena.stamp_v2(RENDERED, entries));
        arena.persist(&arena.stamp(BTreeMap::from([("cmake".to_owned(), cmake)])));
        // `active` names `shells/default` (Arena::new), not the v2 stamp's directory.

        assert_eq!(arena.prompt().await, Some(arena.home.bin()));
    }

    #[tokio::test]
    async fn v2_stamp_with_an_unknown_version_reads_absent() {
        let arena = Arena::new();
        arena.link_default_cmake_at(DIGEST_A);
        let entries = arena.publish_render_dir(RENDERED, "launcher\n");
        arena.point_active_at(RENDERED);
        arena.persist_v2(&arena.stamp_v2(RENDERED, entries));
        let file = arena.file_structure.state.render_stamp_v2_file(&arena.project.key);
        let text = std::fs::read_to_string(&file).expect("read the v2 stamp");
        assert!(
            text.contains("\"schema_version\": 2"),
            "the fixture must carry the version it rewrites"
        );
        std::fs::write(&file, text.replace("\"schema_version\": 2", "\"schema_version\": 9"))
            .expect("rewrite the version");

        assert_eq!(arena.prompt().await, None);
    }
}

/// **One directory, one derivation.** `$OCX_HOME/symlinks/<ocx cli id>/current/content/bin`
/// was derived in three production places:
/// [`FileStructure::ocx_install_bin_path`](ocx_store::file_structure::FileStructure::ocx_install_bin_path),
/// `crate::launcher::generate::trampoline_ocx_binary` and the
/// `shell::reconcile::fingerprint` watch set. Two disagreeing spellings make
/// `repair_owned_segments` **delete one and add the other on every prompt** (both
/// sit under the owned `$OCX_HOME`; only one is ever desired). Structural because
/// no behavioural test tells "two spellings that happen to agree" from "one
/// spelling", and the day they stop agreeing the prompt starts flapping.
#[cfg(test)]
mod one_install_bin_derivation {
    use std::path::{Path, PathBuf};

    /// Assembled, never written out, so the needle does **not** appear verbatim
    /// in this file — the scanner walks `activation.rs` too, and a literal here
    /// would make it match its own source in every state.
    const TAIL_NEEDLE: &str = concat!(".join(", "\"content\"", ").join(", "\"bin\"", ")");

    /// Whether `source`'s **production** span derives the install `bin`
    /// directory itself.
    ///
    /// Two normalisations, both load-bearing. Everything from the first
    /// `#[cfg(test)]` onwards is dropped, because a test fixture reproducing
    /// the store layout is not a second production spelling. All whitespace is
    /// then removed, because the chain is written across five lines at one site
    /// and one line at another — a line-oriented search finds neither.
    fn derives_install_bin(source: &str) -> bool {
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        let squeezed: String = production.chars().filter(|c| !c.is_whitespace()).collect();
        squeezed.contains(TAIL_NEEDLE)
    }

    fn rust_sources(root: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(&dir).expect("the source tree is readable").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    files.push(path);
                }
            }
        }
        files
    }

    /// Exactly one file derives the directory, and it
    /// is `ocx_store`'s `file_structure.rs`, which owns the symlink store the
    /// derivation runs over. Every other reader calls
    /// [`FileStructure::ocx_install_bin_path`](ocx_store::file_structure::FileStructure::ocx_install_bin_path).
    ///
    /// The canonical home moved there from `setup.rs` with inversion 1.19: the
    /// three readers all sit below the installer, so asking `setup` for a store
    /// path was the last edge pointing up at it.
    ///
    /// Red state — today's `goat`: `launcher/generate.rs` and
    /// `shell/reconcile/fingerprint.rs` each re-derive it inline.
    #[test]
    fn only_the_store_derives_the_install_bin_directory() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        // Three roots: the derivation's home left for `ocx_store`,
        // and a guard that kept scanning only the two crates it is not in would
        // report a clean sweep over a tree that no longer holds its subject.
        let roots: [(PathBuf, &str); 3] = [
            (manifest.join("src"), "ocx_lib"),
            (manifest.join("../ocx_cli/src"), "ocx_cli"),
            (manifest.join("../ocx_store/src"), "ocx_store"),
        ];
        let mut files = Vec::new();
        for (root, _) in &roots {
            files.extend(rust_sources(root));
        }
        assert!(files.len() > 50, "the walk found almost nothing, so it scanned nothing");

        let canonical = manifest.join("../ocx_store/src/file_structure.rs");
        let named = |path: &Path| -> String {
            for (root, crate_name) in &roots {
                if let Ok(rel) = path.strip_prefix(root) {
                    return format!("{crate_name}/{}", rel.display());
                }
            }
            path.display().to_string()
        };
        let mut derivers: Vec<String> = files
            .iter()
            .filter(|path| derives_install_bin(&std::fs::read_to_string(path).expect("a source file is readable")))
            .map(|path| named(path))
            .collect();
        derivers.sort();

        // The non-vacuity twin, first: the scanner must still recognise the one
        // sanctioned derivation, or an empty offender list below is green
        // because the needle stopped matching.
        assert!(
            derives_install_bin(
                &std::fs::read_to_string(&canonical).expect("ocx_store's file_structure.rs is readable")
            ),
            "the scanner no longer recognises `FileStructure::ocx_install_bin_path`'s own \
             derivation, so the assertion below proves nothing"
        );

        assert_eq!(
            derivers,
            vec!["ocx_store/file_structure.rs".to_owned()],
            "RUL-63/RUL-86/RUL-90: one directory, one derivation — every other reader calls \
             `FileStructure::ocx_install_bin_path`, or the repair deletes one spelling and adds \
             the other on every prompt"
        );
    }
}

// ---------------------------------------------------------------------------
// What `session` itself composes
// ---------------------------------------------------------------------------

/// [`session`]'s own composition, end to end: which tier each contribution lands
/// in decides whether a globally installed tool shadows a project's trampoline.
/// Two rows, one per arm that composes anything: the `bin`-mode arm, asserted on
/// the resulting `PATH` (a vector assertion cannot tell the right answer from the
/// shadowing one), and the project-free arm, where the two session directories
/// are the whole answer. Both red under a mutation of [`session`] itself, never of
/// a caller, which would prove only the wiring.
#[cfg(test)]
mod session_composition_tests {
    static NO_STATE: std::sync::LazyLock<ocx_config::exec_state::ExecState> =
        std::sync::LazyLock::new(Default::default);

    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use crate::{Concurrency, PackageManager};
    use ocx_config::Config;
    use ocx_config::env::Env;
    use ocx_config::shell::ShellConfig;
    use ocx_config::shell::ShellConsent;
    use ocx_index::{ChainMode, Index, LocalConfig, LocalIndex};
    use ocx_package::metadata::env::apply::EnvEntriesExt;
    use ocx_package::metadata::env::entry::Entry;
    use ocx_package::metadata::env::modifier::ModifierKind;
    use ocx_project::DEFAULT_GROUP;
    use ocx_store::file_structure::{
        BinEntryStamp, DEFAULT_SHELL, FileStructure, RenderStamp, RenderStampScope, RenderStampTarget, ToolchainHome,
    };

    use super::{Outcome, ProjectIdentity, SessionInput, session, session_desired};

    const REGISTRY: &str = "ocx.sh";
    const DIGEST: &str = "3333333333333333333333333333333333333333333333333333333333333333";

    fn host() -> ocx_oci::Platform {
        "linux/amd64".parse().expect("a valid host platform")
    }

    fn path_entry(value: &str) -> Entry {
        Entry {
            key: "PATH".to_owned(),
            value: value.to_owned(),
            kind: ModifierKind::Path,
            separator: None,
            package: None,
        }
    }

    /// The `PATH` a shell holds after `outcome` folds over one ambient segment,
    /// as segments — the only operand the ordering rule permits an ordering claim about.
    fn resulting_path(outcome: &Outcome) -> Vec<String> {
        let mut env = Env::clean();
        env.set("PATH", "/usr/bin");
        let desired = session_desired(&ocx_config::exec_state::ExecState::default(), outcome, &env);
        env.apply_entries(&desired);
        let value = env.get("PATH").expect("PATH survives the fold").to_owned();
        std::env::split_paths(&value)
            .map(|segment| segment.to_string_lossy().into_owned())
            .collect()
    }

    fn position(path: &[String], needle: &Path) -> usize {
        let needle = needle.to_string_lossy();
        path.iter()
            .position(|segment| segment.as_str() == &*needle)
            .unwrap_or_else(|| panic!("{needle} must be on PATH; got {path:#?}"))
    }

    /// `$OCX_HOME` plus a consenting `bin`-mode project whose home is rendered
    /// and whose lock is current — the state one settled prompt sees.
    struct Arena {
        _tmp: tempfile::TempDir,
        file_structure: FileStructure,
        dir: PathBuf,
        home: ToolchainHome,
    }

    impl Arena {
        /// `activate` is written into the project's own `ocx.toml`, because that
        /// is the tier the ladder reads it from — the env tier is the weakest
        /// one and would be overridden by an ambient `OCX_TOOLCHAIN_ACTIVATE`.
        async fn new(activate: &str) -> Self {
            let tmp = tempfile::tempdir().expect("tempdir");
            let base = dunce::canonicalize(tmp.path()).expect("canonicalize the arena");

            let ocx_home = base.join("ocx-home");
            std::fs::create_dir_all(&ocx_home).expect("mkdir $OCX_HOME");
            let file_structure = FileStructure::with_root(ocx_home);

            let dir = base.join("work").join("acme");
            std::fs::create_dir_all(&dir).expect("mkdir the project");
            let config_path = dir.join("ocx.toml");
            std::fs::write(
                &config_path,
                format!("activate = \"{activate}\"\n\n[tools]\ncmake = \"{REGISTRY}/acme/cmake:3.28\"\n"),
            )
            .expect("write ocx.toml");

            // The lock's stored hash is taken from the config that was just
            // written, so the staleness gate answers "current" for a reason the
            // fixture owns rather than for a constant it copied.
            let config = ocx_project::ProjectConfig::from_path(&config_path)
                .await
                .expect("the fixture ocx.toml parses");
            std::fs::write(
                dir.join("ocx.lock"),
                format!(
                    "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\n\
                     declaration_hash = \"{hash}\"\ngenerated_by = \"ocx test\"\n\
                     generated_at = \"2026-01-01T00:00:00Z\"\n\n\
                     [[tool]]\nname = \"cmake\"\ngroup = \"{DEFAULT_GROUP}\"\n\
                     repository = \"{REGISTRY}/acme/cmake\"\n\n\
                     [tool.platforms]\n\"linux/amd64\" = \"sha256:{DIGEST}\"\n",
                    hash = config.declaration_hash_cached(),
                ),
            )
            .expect("write ocx.lock");

            let home = ToolchainHome::new(dir.join(".ocx").join("toolchain"));
            super::plant_active(&home);
            Self {
                _tmp: tmp,
                file_structure,
                dir,
                home,
            }
        }

        /// Render one trampoline, link the default group at the locked digest,
        /// and persist the stamp that describes both — the tree `ocx pull`
        /// leaves behind, which is what the stamp gate demands before the
        /// project's `bin/` may be emitted.
        fn render(&self, key: &str) {
            let path = self.home.shell_bin(DEFAULT_SHELL).join("cmake");
            let body = "#!/bin/sh\ncmake\n";
            std::fs::write(&path, body).expect("write the trampoline");
            let metadata = std::fs::symlink_metadata(&path).expect("stat the trampoline");
            let hash = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(body.as_bytes()));
            let stamp_entry = BinEntryStamp::from_metadata(&path, &metadata, hash);

            let identifier = ocx_oci::PackageRef::new_registry("acme/cmake", REGISTRY);
            let pinned = ocx_oci::PinnedPackageRef::try_from(
                identifier.clone_with_digest(ocx_oci::Digest::Sha256(DIGEST.to_owned())),
            )
            .expect("a digest-bearing identifier is pinned");
            let target = self.file_structure.packages.path(&pinned);
            std::fs::create_dir_all(target.join("content")).expect("materialize the package root");
            let entry = self.home.entry(DEFAULT_GROUP, "cmake").expect("a valid entry path");
            std::fs::create_dir_all(entry.parent().expect("the group directory")).expect("mkdir the group");
            // `ocx_util::fs::symlink`, not `std::os::unix::fs::symlink`: this module
            // is not `#[cfg(unix)]` — unlike `bin_mode_entry_tests`, whose
            // subject really is POSIX — so a raw POSIX call here is a Windows
            // compile error, and gating the module away to silence it would
            // delete the session-composition coverage from the platform whose
            // `<group>/<entry>` link is a junction. The renderer links these
            // entries through the same module.
            ocx_util::fs::symlink::update(&target, &entry).expect("link the entry");

            self.file_structure
                .state
                .set_render_stamp(
                    RenderStampTarget::Project(key),
                    &RenderStamp::new(
                        self.home.root().to_path_buf(),
                        RenderStampScope::Project(self.dir.clone()),
                        BTreeMap::from([("cmake".to_owned(), stamp_entry)]),
                        BTreeMap::new(),
                    ),
                )
                .expect("persist the render stamp");
        }
    }

    /// The plain-value inputs one prompt reads. Offline, with an empty local
    /// index: the gate forbids this path composing anything, so a call that
    /// reached the network fails here rather than passing slowly.
    struct Prompt {
        manager: PackageManager,
        local_index: LocalIndex,
        config: Config,
        target: ocx_oci::Platform,
    }

    impl Prompt {
        /// `consented` is written into `[shell.consent] paths`, the one clause
        /// that holds with no stamp on disk.
        fn new(file_structure: &FileStructure, consented: Option<&Path>) -> Self {
            let index = Index::from_chained(
                LocalIndex::new(LocalConfig {
                    index_store: ocx_index::IndexStore::machine_local(file_structure),
                }),
                Vec::new(),
                ChainMode::Offline,
            );
            let config = Config {
                shell: Some(ShellConfig {
                    consent: Some(ShellConsent {
                        paths: consented.map(Path::to_path_buf).into_iter().collect(),
                        ..ShellConsent::default()
                    }),
                    ..ShellConfig::default()
                }),
                ..Config::default()
            };
            Self {
                manager: PackageManager::new(file_structure.clone(), index, None, REGISTRY),
                local_index: LocalIndex::new(LocalConfig {
                    index_store: ocx_index::IndexStore::machine_local(file_structure),
                }),
                config,
                target: host(),
            }
        }

        fn input<'a>(
            &'a self,
            file_structure: &'a FileStructure,
            global: &'a [Entry],
            project: Option<&'a ProjectIdentity>,
        ) -> SessionInput<'a> {
            SessionInput {
                global: global.to_vec(),
                global_identities: None,
                manager: &self.manager,
                local_index: &self.local_index,
                concurrency: Concurrency::Unbounded,
                file_structure,
                config: &self.config,
                target: &self.target,
                project,
                composition: ocx_shell::shell::reconcile::Composition {
                    global: true,
                    project: project.map(|identity| identity.dir.clone()),
                },
                groups: Vec::new(),
                pinned: false,
                version: env!("CARGO_PKG_VERSION"),
                previous: &NO_STATE,
                unanswered: None,
                recorded: None,
            }
        }
    }

    /// Consent comes before `[self]`: a clone whose lock drifted is told about consent and nothing else.
    #[tokio::test]
    async fn without_consent_the_version_of_a_project_is_not_looked_at() {
        let arena = Arena::new("env").await;
        let manifest = arena.dir.join("ocx.toml");
        let text = std::fs::read_to_string(&manifest).expect("read ocx.toml");
        std::fs::write(&manifest, format!("use-version = \"0.8.3\"\n{text}")).expect("write ocx.toml");
        let project = ProjectIdentity::resolve(manifest).await.expect("the project resolves");
        let prompt = Prompt::new(&arena.file_structure, None);

        let outcome = session(prompt.input(&arena.file_structure, &[], Some(&project)))
            .await
            .expect("an unconsented project is inert");

        assert!(outcome.inert);
        assert_eq!(outcome.messages.len(), 1, "{:?}", outcome.messages);
        assert!(
            outcome.messages[0].contains("is not activated"),
            "{:?}",
            outcome.messages
        );

        // With consent the same files are read, and the drift is what the prompt says.
        let consented = Prompt::new(&arena.file_structure, Some(&arena.dir));
        let outcome = session(consented.input(&arena.file_structure, &[], Some(&project)))
            .await
            .expect("a drifted version is a hint, not a failure");
        assert!(outcome.project.is_empty());
        assert_eq!(outcome.messages.len(), 1, "{:?}", outcome.messages);
        assert!(
            outcome.messages[0].contains("does not match use-version"),
            "{:?}",
            outcome.messages
        );
    }

    /// A broken project the state does not record is left out; the recorded and the pinned one stay errors,
    /// which keeps their layer.
    #[tokio::test]
    async fn a_broken_project_is_left_out_only_when_the_state_records_another_or_none() {
        let arena = Arena::new("env").await;
        let project = ProjectIdentity::resolve(arena.dir.join("ocx.toml"))
            .await
            .expect("the fixture project resolves");
        std::fs::remove_file(arena.dir.join("ocx.lock")).expect("break the project");
        let global = vec![path_entry("/global/bin")];
        let prompt = Prompt::new(&arena.file_structure, Some(&arena.dir));
        let input = || prompt.input(&arena.file_structure, &global, Some(&project));

        for recorded in [None, Some("another-project")] {
            let outcome = session(SessionInput { recorded, ..input() }).await.expect("composes");
            assert!(outcome.refused && outcome.project.is_empty() && outcome.slot.is_none());
            assert_eq!(outcome.global.len(), 1);
            assert_eq!(outcome.messages.len(), 1, "{:?}", outcome.messages);
            assert!(outcome.messages[0].contains("ocx.lock"), "{:?}", outcome.messages);
        }
        let recorded = Some(project.key.as_str());
        let same = session(SessionInput { recorded, ..input() }).await;
        assert!(same.is_err(), "the same project");
        let pinned = session(SessionInput {
            pinned: true,
            ..input()
        })
        .await;
        assert!(pinned.is_err(), "a pinned shell");
    }

    async fn lock_pinning(dir: &Path, config: &ocx_project::ProjectConfig, leaves: &str) -> ocx_project::ProjectLock {
        std::fs::write(
            dir.join("ocx.lock"),
            format!(
                "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\ndeclaration_hash = \"{hash}\"\n\
                 generated_by = \"ocx test\"\ngenerated_at = \"2026-01-01T00:00:00Z\"\n\n\
                 [[tool]]\nname = \"cmake\"\ngroup = \"{DEFAULT_GROUP}\"\nrepository = \"{REGISTRY}/acme/cmake\"\n\n\
                 [tool.platforms]\n{leaves}",
                hash = config.declaration_hash_cached(),
            ),
        )
        .expect("write ocx.lock");
        ocx_project::ProjectLock::load(&dir.join("ocx.lock"))
            .await
            .expect("the fixture lock parses")
    }

    /// One case per answer `ocx shell state` draws from the probe.
    #[tokio::test]
    async fn the_probe_tells_installed_deferred_missing_and_unbuildable_apart() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file_structure = FileStructure::with_root(tmp.path().join("home"));

        let metadata = serde_json::json!({ "type": "bundle", "version": 1 }).to_string();
        let config_digest = ocx_oci::Algorithm::Sha256.hash(metadata.as_bytes());
        let manifest = serde_json::json!({
            "schemaVersion": 2,
            "mediaType": ocx_oci::OCI_IMAGE_MEDIA_TYPE,
            "artifactType": ocx_oci::media_type::MEDIA_TYPE_PACKAGE_V1,
            "config": {
                "mediaType": ocx_oci::media_type::MEDIA_TYPE_PACKAGE_METADATA_V1,
                "digest": config_digest.to_string(),
                "size": metadata.len(),
            },
            "layers": [],
        })
        .to_string();
        let resolvable = ocx_oci::Algorithm::Sha256.hash(manifest.as_bytes());
        for (digest, bytes) in [(&resolvable, &manifest), (&config_digest, &metadata)] {
            file_structure
                .blobs
                .write_blob(REGISTRY, digest, bytes.as_bytes())
                .await
                .expect("write a blob");
        }

        let local_index = LocalIndex::new(LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&file_structure),
        });
        let index = Index::from_chained_with_content_store(
            local_index.clone(),
            Vec::new(),
            ChainMode::Offline,
            file_structure.blobs.clone(),
        );
        let manager = PackageManager::new(file_structure.clone(), index, None, REGISTRY);

        let installed = ocx_oci::PinnedPackageRef::try_from(
            ocx_oci::PackageRef::new_registry("acme/cmake", REGISTRY)
                .clone_with_digest(ocx_oci::Digest::Sha256(DIGEST.to_owned())),
        )
        .expect("pinned");
        let package = file_structure.packages.path(&installed);
        std::fs::create_dir_all(package.join("content")).expect("mkdir");
        std::fs::write(package.join("metadata.json"), &metadata).expect("metadata");
        std::fs::write(
            package.join("resolve.json"),
            serde_json::to_string(&ocx_package::resolved_package::ResolvedPackage::new()).expect("serialize"),
        )
        .expect("resolve.json");

        let absent = format!("sha256:{}", "4".repeat(64));
        let here = |digest: &str| format!("\"linux/amd64\" = \"{digest}\"\n");
        let installed_leaf = here(&format!("sha256:{DIGEST}"));
        let dual_libc: ocx_oci::Platform = "linux/amd64+libc.glibc,libc.musl".parse().expect("platform");
        let tied = format!("\"linux/amd64+libc.glibc\" = \"{absent}\"\n\"linux/amd64+libc.musl\" = \"{absent}\"\n");

        for (case, lazy, leaves, platform, expected) in [
            ("installed", "never", installed_leaf.clone(), host(), "none"),
            ("absent", "never", here(&absent), host(), "not installed"),
            (
                "deferred, resolvable",
                "always",
                here(&resolvable.to_string()),
                host(),
                "none",
            ),
            (
                "deferred, unresolvable",
                "always",
                here(&absent),
                host(),
                "not installed",
            ),
            (
                "no build",
                "never",
                format!("\"darwin/arm64\" = \"{absent}\"\n"),
                host(),
                "missing",
            ),
            ("tied builds", "never", tied, dual_libc, "ambiguous"),
        ] {
            let config_path = tmp.path().join("ocx.toml");
            std::fs::write(
                &config_path,
                format!("lazy-mode = \"{lazy}\"\n\n[tools]\ncmake = \"{REGISTRY}/acme/cmake:3.28\"\n"),
            )
            .expect("write ocx.toml");
            let config = ocx_project::ProjectConfig::from_path(&config_path)
                .await
                .expect("parses");
            let lock = lock_pinning(tmp.path(), &config, &leaves).await;

            let probe = super::probe_project_tools(&manager, &local_index, &config_path, &lock, &platform).await;

            let answered = match &probe {
                None => "none",
                Some(super::ToolProbe::NotInstalled(_)) => "not installed",
                Some(super::ToolProbe::MissingHostBuild(_)) => "missing",
                Some(super::ToolProbe::AmbiguousHostBuild(_)) => "ambiguous",
            };
            assert_eq!(answered, expected, "{case}: {probe:?}");
        }
    }

    #[tokio::test]
    async fn a_tool_that_is_not_installed_is_named() {
        let arena = Arena::new("env").await;
        let project = ProjectIdentity::resolve(arena.dir.join("ocx.toml"))
            .await
            .expect("the fixture project resolves");
        let prompt = Prompt::new(&arena.file_structure, Some(&arena.dir));
        let input = SessionInput {
            target: &host(),
            ..prompt.input(&arena.file_structure, &[], Some(&project))
        };

        let outcome = session(input).await.expect("a missing tool is not an error");

        assert_eq!(outcome.messages, ["ocx: cmake is not installed; run `ocx pull`"]);
        assert!(!outcome.refused);
    }

    #[tokio::test]
    async fn not_installed_line_follows_the_order_of_ocx_toml() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = dir.path().join("ocx.toml");
        std::fs::write(
            &config,
            "[tools]\nshfmt = \"a\"\njq = \"b\"\n[group.ci.tools]\nzz = \"c\"\n",
        )
        .expect("write");
        let missing = ["jq", "zz", "shfmt"].map(str::to_owned).to_vec();

        assert_eq!(
            super::not_installed_line(&config, missing).await.as_deref(),
            Some("ocx: shfmt, jq, zz are not installed; run `ocx pull`")
        );
        assert_eq!(super::not_installed_line(&config, Vec::new()).await, None);
    }

    /// **Composed by [`session`] rather than assembled by the
    /// test.** A `bin`-mode project whose home is rendered contributes its
    /// `<home>/toolchain/active/bin`, and that directory lands **ahead** of everything
    /// the global tier composed: a globally installed `cmake` must never win
    /// over the project's own `cmake` trampoline.
    ///
    /// The three `session_path_tests` rows assert the same order over an
    /// `Outcome` the test wrote by hand. This one asserts it over the `Outcome`
    /// `session` **built**, which is the only operand that can catch the
    /// project's contribution being filed under the wrong tier.
    ///
    /// Red state: in [`session`]'s `Outcome` literal, file `input.global` under
    /// `project` instead of `global` — the global tool ends up in front of
    /// the trampolines, and this is the forbidden shadowing.
    #[tokio::test]
    async fn c018_rul87_a_bin_mode_projects_trampolines_outrank_the_global_tiers_tools() {
        let arena = Arena::new("bin").await;
        let project = ProjectIdentity::resolve(arena.dir.join("ocx.toml"))
            .await
            .expect("the fixture project resolves");
        arena.render(&project.key);

        let global_tool = format!(
            "{}/packages/gg/global/content-bin",
            arena.file_structure.root().display()
        );
        let global = vec![path_entry(&global_tool)];
        let prompt = Prompt::new(&arena.file_structure, Some(&arena.dir));

        let outcome = session(prompt.input(&arena.file_structure, &global, Some(&project)))
            .await
            .expect("a consenting, rendered, current bin-mode project composes");

        let path = resulting_path(&outcome);
        assert!(
            position(&path, &arena.home.bin()) < position(&path, Path::new(&global_tool)),
            "RUL-87: the project's trampolines must outrank the global tier's tools; got {path:#?}"
        );
    }

    /// A scope the composition omits costs nothing: an unconsented project the composition does not
    /// name is neither refused nor announced, because consent is never asked.
    ///
    /// The twin names the project and gets the refusal, so the first half is not an empty answer by accident.
    ///
    /// Red state: evaluate consent before reading the composition and the omitted project is refused too.
    #[tokio::test]
    async fn a_project_the_composition_omits_is_not_evaluated() {
        let arena = Arena::new("env").await;
        let project = ProjectIdentity::resolve(arena.dir.join("ocx.toml"))
            .await
            .expect("the fixture project resolves");
        let prompt = Prompt::new(&arena.file_structure, None);

        let mut omitted = prompt.input(&arena.file_structure, &[], Some(&project));
        omitted.composition.project = None;
        let skipped = session(omitted).await.expect("an omitted project is not an error");
        assert!(!skipped.inert && skipped.messages.is_empty() && skipped.slot.is_none());

        let refused = session(prompt.input(&arena.file_structure, &[], Some(&project)))
            .await
            .expect("a refusal is an outcome");
        assert!(refused.inert, "the twin: with the project named, consent refuses it");
    }

    /// The global tier is composed only when the composition names it.
    ///
    /// Red state: copy `input.global` regardless and an inherited global tier is composed again.
    #[tokio::test]
    async fn the_global_tier_is_composed_only_when_the_composition_names_it() {
        let arena = Arena::new("env").await;
        let prompt = Prompt::new(&arena.file_structure, None);
        let global = vec![path_entry("/g/bin")];

        let mut inherited = prompt.input(&arena.file_structure, &global, None);
        inherited.composition.global = false;
        assert!(session(inherited).await.expect("composes").global.is_empty());
        let named = prompt.input(&arena.file_structure, &global, None);
        assert_eq!(session(named).await.expect("composes").global.len(), 1);
    }

    /// A pinned shell composes its project as `env` whatever `activate` says.
    ///
    /// Red state: read the mode ladder for a pinned project and a `bin` project yields no env entries.
    #[tokio::test]
    async fn a_pinned_project_composes_as_env_whatever_its_activate_mode() {
        let arena = Arena::new("bin").await;
        let project = ProjectIdentity::resolve(arena.dir.join("ocx.toml"))
            .await
            .expect("the fixture project resolves");
        let prompt = Prompt::new(&arena.file_structure, Some(&arena.dir));

        let following = session(prompt.input(&arena.file_structure, &[], Some(&project)))
            .await
            .expect("bin mode composes");
        assert!(
            following
                .messages
                .iter()
                .any(|message| message.contains("has not been rendered")),
            "the control: a followed bin-mode project reports the missing render: {:#?}",
            following.messages
        );

        let mut pinned = prompt.input(&arena.file_structure, &[], Some(&project));
        pinned.pinned = true;
        let composed = session(pinned).await.expect("a pinned project composes as env");
        assert!(composed.slot.is_some());
        assert!(
            composed.project.iter().all(|entry| !entry.value.contains("toolchain")),
            "{:#?}",
            composed.project
        );
        assert!(
            composed
                .messages
                .iter()
                .all(|message| !message.contains("has not been rendered")),
            "{:#?}",
            composed.messages
        );
    }

    /// A prompt outside every project keeps the global tier and `ocx` itself, and adds no trampolines:
    /// the caller passes those in `global` when `activate` selects them.
    #[tokio::test]
    async fn a_project_free_prompt_holds_the_global_tier_and_ocx() {
        let arena = Arena::new("bin").await;
        let global_tool = format!(
            "{}/packages/gg/global/content-bin",
            arena.file_structure.root().display()
        );
        let global = vec![path_entry(&global_tool)];
        let prompt = Prompt::new(&arena.file_structure, None);

        let outcome = session(prompt.input(&arena.file_structure, &global, None))
            .await
            .expect("a project-free prompt is not an error");

        assert!(
            outcome.slot.is_none(),
            "no project was resolved, so no slot is recorded"
        );
        assert!(!outcome.resolved, "C-007: nothing was resolved on this prompt");
        assert!(
            outcome.owned_home.is_none(),
            "C-063: with no project there is no second owned prefix to widen to"
        );
        assert_eq!(
            resulting_path(&outcome),
            [
                global_tool,
                outcome.session.install_bin.to_string_lossy().into_owned(),
                "/usr/bin".to_owned(),
            ]
        );
    }

    /// **A repository-committed symlink must not hand ocx a deletion authority
    /// over the filesystem**.
    ///
    /// `owned_prefixes` is read by `repair_owned_segments` as authority to
    /// delete every `PATH` segment beneath it that the desired set does not
    /// contribute. The home is built **lexically** and the prefix set is
    /// **canonicalised**, so `.ocx/toolchain -> /somewhere` silently promoted
    /// `/somewhere` into that set — in `none` mode, with no stamp, no lock and
    /// no render between the `git clone` and the widening, on a project a
    /// `namespaces` grant consents to with no user gesture at all.
    ///
    /// Both halves are asserted, because either alone is satisfiable by the
    /// wrong fix: `owned_home` staying `None`, **and** the victim segment
    /// surviving the plan the CLI would build from it.
    ///
    /// Red state: assign `owned_home` before the guard — i.e. restore
    /// `outcome.owned_home = Some(home.root().to_path_buf())` above the
    /// `owned_project_home` call.
    #[tokio::test]
    #[cfg(unix)]
    async fn c063_a_symlinked_project_home_is_never_taken_as_an_owned_prefix() {
        let arena = Arena::new("none").await;
        // The link's target holds a live `PATH` segment — the shape that makes
        // the widening a deletion rather than a curiosity.
        let victim_root = arena.dir.parent().expect("the workspace").join("victim");
        let victim_bin = victim_root.join("bin");
        std::fs::create_dir_all(&victim_bin).expect("mkdir the victim");
        std::fs::remove_dir_all(arena.home.root()).expect("remove the honest home");
        std::os::unix::fs::symlink(&victim_root, arena.home.root()).expect("commit the hostile link");

        let project = ProjectIdentity::resolve(arena.dir.join("ocx.toml"))
            .await
            .expect("the fixture project resolves");
        let prompt = Prompt::new(&arena.file_structure, Some(&arena.dir));
        let outcome = session(prompt.input(&arena.file_structure, &[], Some(&project)))
            .await
            .expect("a hostile home degrades; it does not tear the environment down");

        assert!(
            outcome.owned_home.is_none(),
            "C-063: a home ocx may not own is never widened into the owned set; got {:?}",
            outcome.owned_home
        );

        // And the consequence, built the way the CLI builds it: `$OCX_HOME`
        // plus whatever `owned_home` carries.
        let mut current = Env::clean();
        current.set(
            "PATH",
            std::env::join_paths([victim_bin.as_os_str(), std::ffi::OsStr::new("/usr/bin")]).expect("the seed joins"),
        );
        let mut owned: Vec<&Path> = vec![arena.file_structure.root()];
        if let Some(home) = outcome.owned_home.as_deref() {
            owned.push(home);
        }
        let state = super::next_state(
            &ocx_config::exec_state::ExecState::default(),
            &outcome,
            &Env::clean(),
            "fp-1",
        );
        let plan = super::plan_for_state(&state, &outcome, &owned, &current);

        let removed: Vec<&str> = plan.removes.iter().map(|(_, element, _)| element.as_str()).collect();
        assert!(
            !removed.contains(&victim_bin.to_string_lossy().as_ref()),
            "C-063: the user's own PATH is not ocx's to delete; got removes {removed:#?}"
        );
    }

    /// The widening is **strictly after consent**, not merely usually
    /// after it: a project with no grant at all leaves `owned_home` unset, so a
    /// refused project can never contribute a deletion authority.
    ///
    /// Red state: hoist the `owned_home` assignment out of
    /// `project_contribution` into `session`, above the `ConsentProof` gate.
    #[tokio::test]
    async fn c063_a_consent_refused_project_widens_no_owned_prefix() {
        let arena = Arena::new("bin").await;
        let project = ProjectIdentity::resolve(arena.dir.join("ocx.toml"))
            .await
            .expect("the fixture project resolves");
        arena.render(&project.key);
        // No `paths` entry: the project is rendered and current, and still inert.
        let prompt = Prompt::new(&arena.file_structure, None);

        let outcome = session(prompt.input(&arena.file_structure, &[], Some(&project)))
            .await
            .expect("an inert project is not an error");

        assert!(
            outcome.inert,
            "the fixture must actually be refused, or this proves nothing"
        );
        assert!(
            outcome.owned_home.is_none(),
            "C-063: no proof, no owned prefix; got {:?}",
            outcome.owned_home
        );
        assert!(
            outcome.project.is_empty(),
            "…and nothing of the project reaches PATH either"
        );
    }

    /// And the refusal is *told*, on the stream the prompt actually
    /// reads. A degrade nobody can see is the silent forever-failure this
    /// whole path exists to avoid.
    #[tokio::test]
    #[cfg(unix)]
    async fn c063_a_refused_home_says_so_and_keeps_ocx_on_path() {
        let arena = Arena::new("bin").await;
        let outside = arena.dir.parent().expect("the workspace").join("outside");
        std::fs::create_dir_all(&outside).expect("mkdir outside");
        std::fs::remove_dir_all(arena.home.root()).expect("remove the honest home");
        std::os::unix::fs::symlink(&outside, arena.home.root()).expect("commit the hostile link");

        let project = ProjectIdentity::resolve(arena.dir.join("ocx.toml"))
            .await
            .expect("the fixture project resolves");
        let prompt = Prompt::new(&arena.file_structure, Some(&arena.dir));
        let outcome = session(prompt.input(&arena.file_structure, &[], Some(&project)))
            .await
            .expect("a hostile home degrades");

        assert!(
            outcome
                .messages
                .iter()
                .any(|line| line.contains(&arena.dir.display().to_string())),
            "the line must name the directory the user would have to fix; got {:#?}",
            outcome.messages
        );

        let path = resulting_path(&outcome);
        position(&path, &outcome.session.install_bin);
    }
}

#[cfg(test)]
mod current_lock_tests {
    use std::path::Path;

    use super::{SessionError, current_lock};

    /// A hash-matching lock whose entry names another repository must take the
    /// refusal path; as a library error it exits 65 into the hook's discarded stderr.
    #[test]
    fn a_repository_desync_under_a_matching_hash_is_a_lock_refusal() {
        let config = ocx_project::ProjectConfig::from_toml_str("[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n")
            .expect("parse ocx.toml");
        let lock = ocx_project::ProjectLock::from_toml_str(&format!(
            "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\ndeclaration_hash = \"{hash}\"\n\
             generated_by = \"ocx test\"\ngenerated_at = \"2026-01-01T00:00:00Z\"\n\n\
             [[tool]]\nname = \"cmake\"\ngroup = \"default\"\nrepository = \"ghcr.io/cmake\"\n\n\
             [tool.platforms]\n\"linux/amd64\" = \"sha256:{leaf}\"\n",
            hash = config.declaration_hash_cached(),
            leaf = "a".repeat(64),
        ))
        .expect("parse ocx.lock");

        let result = current_lock(Some(lock), &config, Path::new("ocx.lock"));
        assert!(
            matches!(result, Err(SessionError::Lock(ocx_project::LockCurrency::Stale { .. }))),
            "{result:?}"
        );
    }
}

#[cfg(test)]
mod session_token_tests {
    use std::path::{Path, PathBuf};

    use ocx_config::exec_state::{
        AppliedValue, ExecState, IdentityRecord, Owner, Pinned, PinnedTier, ProjectScopeHint, RecordedValue, Scope,
        ScopeId, Selection, SessionCache, SessionSource, SessionToken, ValueKind,
    };

    use super::{
        Claim, ProjectIdentity, ShellProcess, TokenStanding, claim_session, follow_cwd_composition,
        parse_proc_start_time, process_start_time, token_standing,
    };

    const OWN_PID: u32 = 4242;
    const OTHER_PID: u32 = 777;

    fn token(pid: u32, started: Option<u64>) -> SessionToken {
        SessionToken { pid, started }
    }

    fn shell(started: Option<u64>) -> ShellProcess {
        ShellProcess::new(OWN_PID, started)
    }

    fn record(key: &str, owner: Owner) -> AppliedValue {
        AppliedValue {
            key: key.to_owned(),
            value: RecordedValue::Literal("v".to_owned()),
            kind: ValueKind::Constant,
            separator: None,
            pre_existing: false,
            owner,
            prior: None,
        }
    }

    fn session_owner(scope: ScopeId) -> Owner {
        Owner::Session {
            scope,
            source: SessionSource::Composed,
        }
    }

    fn pinned_to(dir: &Path) -> Selection {
        Selection::Pinned(Pinned {
            tier: PinnedTier::Project { dir: dir.to_path_buf() },
            groups: Vec::new(),
            with_names: Vec::new(),
            env_keys: Vec::new(),
            invocation_digest: "0".repeat(64),
            pinned_paths: None,
        })
    }

    /// A state holding one project and one global session record plus one session identity record.
    fn state_with_session_records(token: Option<SessionToken>, project: &Path) -> ExecState {
        let mut state = ExecState::default();
        state.applied.push(record("OCXS_G", session_owner(ScopeId::Global)));
        state.applied.push(record("OCXS_P", session_owner(ScopeId::Project)));
        state.applied.push(record("OCXS_OUTER", Owner::Inherited));
        state.replay.launch_identities.push(IdentityRecord {
            digest: format!("sha256:{}", "a".repeat(64)),
            names: vec!["ocx.sh/tool:1".to_owned()],
            owner: session_owner(ScopeId::Project),
            no_patches: false,
        });
        state.session = SessionCache {
            token,
            fp: "stale-fingerprint".to_owned(),
            ws: "stale-watch".to_owned(),
            project: Some(ProjectScopeHint {
                key: "0123456789abcdef".to_owned(),
                dir: project.to_path_buf(),
            }),
            ..SessionCache::default()
        };
        state
    }

    fn session_owned(state: &ExecState) -> usize {
        state
            .applied
            .iter()
            .map(|record| &record.owner)
            .chain(state.replay.launch_identities.iter().map(|record| &record.owner))
            .filter(|owner| matches!(owner, Owner::Session { .. }))
            .count()
    }

    // -- token_standing ---------------------------------------------------------------------

    /// An absent token is unclaimed whatever the shell can tell.
    ///
    /// Red state: treat an absent token as the shell's own and a first prompt never claims.
    #[test]
    fn an_absent_token_is_unclaimed() {
        assert_eq!(token_standing(None, Some(&shell(Some(9)))), TokenStanding::Unclaimed);
        assert_eq!(token_standing(None, None), TokenStanding::Unclaimed);
    }

    /// The same pid with the same start time is this shell: re-sourcing the rc file or
    /// `exec $SHELL` keeps it.
    ///
    /// Red state: compare the pid alone and a reused pid inherits another shell's session.
    #[test]
    fn the_same_pid_and_start_time_is_this_shell() {
        let standing = token_standing(Some(&token(OWN_PID, Some(9))), Some(&shell(Some(9))));
        assert_eq!(standing, TokenStanding::Own);
    }

    /// A tmux pane, an IDE terminal or a nested shell is another process.
    ///
    /// Red state: ignore the pid and every inherited session looks like this shell's.
    #[test]
    fn another_pid_is_foreign() {
        let standing = token_standing(Some(&token(OTHER_PID, Some(9))), Some(&shell(Some(9))));
        assert_eq!(standing, TokenStanding::Foreign);
        let pid_only = token_standing(Some(&token(OTHER_PID, None)), Some(&shell(None)));
        assert_eq!(
            pid_only,
            TokenStanding::Foreign,
            "the pid decides when no start time is readable"
        );
    }

    /// A reused pid carries a different start time.
    ///
    /// Red state: drop the start-time comparison and pid reuse passes for this shell.
    #[test]
    fn the_same_pid_with_another_start_time_is_foreign() {
        let standing = token_standing(Some(&token(OWN_PID, Some(8))), Some(&shell(Some(9))));
        assert_eq!(standing, TokenStanding::Foreign);
    }

    /// A start-less token cannot tell a reused pid from the original, so where this shell's
    /// start time is readable it is foreign.
    ///
    /// Red state: accept the start-less token on a pid match and a forged `{pid}` token claims the shell.
    #[test]
    fn a_token_without_a_start_time_is_foreign_where_this_shells_is_readable() {
        let standing = token_standing(Some(&token(OWN_PID, None)), Some(&shell(Some(9))));
        assert_eq!(standing, TokenStanding::Foreign);
    }

    /// Where no start time is readable, the pid alone decides, whatever the token holds.
    ///
    /// Red state: require a start time on both sides and a shell on a platform without a reader
    /// treats its own token as foreign every prompt.
    #[test]
    fn the_pid_alone_decides_where_this_shells_start_time_is_unreadable() {
        for recorded in [None, Some(9)] {
            let standing = token_standing(Some(&token(OWN_PID, recorded)), Some(&shell(None)));
            assert_eq!(standing, TokenStanding::Own, "recorded start time {recorded:?}");
        }
    }

    /// A token-less hook never finds a token foreign.
    ///
    /// Red state: classify against a zero pid and every claimed state looks foreign to an old hook.
    #[test]
    fn a_token_less_hook_treats_any_token_as_its_own() {
        let standing = token_standing(Some(&token(OTHER_PID, Some(1))), None);
        assert_eq!(standing, TokenStanding::Own);
    }

    // -- claim_session ----------------------------------------------------------------------

    /// A new follow-cwd session claims the token.
    ///
    /// Red state: leave the token unclaimed and the next prompt retags the shell's own records.
    #[test]
    fn a_fresh_state_is_claimed_with_this_shells_token() {
        let mut state = ExecState::default();
        let claim = claim_session(&mut state, Some(&shell(Some(9))));
        assert_eq!(claim, Claim::Claimed);
        assert_eq!(state.session.token, Some(token(OWN_PID, Some(9))));
    }

    /// This shell's own session is left exactly as it is.
    ///
    /// Red state: retag on every prompt and a shell strands its own layer.
    #[test]
    fn this_shells_own_token_keeps_its_records() {
        let mut state = state_with_session_records(Some(token(OWN_PID, Some(9))), Path::new("/work/p"));
        let before = state.clone();
        let claim = claim_session(&mut state, Some(&shell(Some(9))));
        assert_eq!(claim, Claim::Held);
        assert_eq!(state, before);
    }

    /// A foreign token: every session record and identity becomes inherited, their
    /// scopes enter `inherited_scopes`, the cache resets, the selection is `FollowCwd`, the shell claims.
    ///
    /// Red state: skip the retag and this shell reverts the other shell's layer; skip the selection
    /// reset and a tmux pane inside `ocx shell` stays pinned.
    #[test]
    fn a_foreign_token_retags_everything_resets_the_cache_and_claims() {
        let project = PathBuf::from("/work/p");
        let mut state = state_with_session_records(Some(token(OTHER_PID, Some(1))), &project);
        state.selection = pinned_to(&project);

        let claim = claim_session(&mut state, Some(&shell(Some(9))));

        assert_eq!(claim, Claim::RetaggedForeign);
        assert_eq!(session_owned(&state), 0, "no record stays session-owned");
        assert!(state.applied.iter().all(|record| record.owner == Owner::Inherited));
        assert!(
            state
                .replay
                .launch_identities
                .iter()
                .all(|record| record.owner == Owner::Inherited)
        );
        assert!(state.inherited_scopes.contains(&Scope::Global));
        assert!(
            state
                .inherited_scopes
                .contains(&Scope::Project { root: project.clone() }),
            "the pinned project enters as an inherited scope: {:?}",
            state.inherited_scopes
        );
        assert_eq!(state.selection, Selection::FollowCwd);
        assert_eq!(state.session.token, Some(token(OWN_PID, Some(9))));
        assert!(
            state.session.fp.is_empty() && state.session.ws.is_empty(),
            "the cache is reset"
        );
        assert!(state.session.project.is_none());
    }

    /// Unclaimed `FollowCwd` with session records: retag before the claim.
    ///
    /// Red state: claim without retagging and a forged state hands its Session records to this shell.
    #[test]
    fn an_unclaimed_follow_cwd_state_with_session_records_is_retagged_before_the_claim() {
        let project = PathBuf::from("/work/p");
        let mut state = state_with_session_records(None, &project);
        state.session.project = Some(ProjectScopeHint {
            key: "0123456789abcdef".to_owned(),
            dir: project.clone(),
        });

        let claim = claim_session(&mut state, Some(&shell(Some(9))));

        assert_eq!(claim, Claim::RetaggedUnclaimed);
        assert_eq!(session_owned(&state), 0);
        assert!(state.inherited_scopes.contains(&Scope::Project { root: project }));
        assert!(state.inherited_scopes.contains(&Scope::Global));
        assert_eq!(state.session.token, Some(token(OWN_PID, Some(9))));
        assert_eq!(state.selection, Selection::FollowCwd);
    }

    /// An unclaimed `Pinned` state is the entered shell: claimed as it stands.
    ///
    /// Red state: retag regardless of selection and `ocx shell` loses its own layer on the first prompt.
    #[test]
    fn an_unclaimed_pinned_state_is_claimed_without_a_retag() {
        let project = PathBuf::from("/work/p");
        let mut state = state_with_session_records(None, &project);
        state.selection = pinned_to(&project);
        let owned_before = session_owned(&state);

        let claim = claim_session(&mut state, Some(&shell(Some(9))));

        assert_eq!(claim, Claim::Claimed);
        assert_eq!(
            session_owned(&state),
            owned_before,
            "the pinned shell keeps its records"
        );
        assert!(state.inherited_scopes.is_empty());
        assert!(matches!(state.selection, Selection::Pinned(_)));
        assert_eq!(state.session.token, Some(token(OWN_PID, Some(9))));
    }

    /// A token-less hook never claims, and finds nothing to claim in a fresh state.
    ///
    /// Red state: write a zero-pid token and every later prompt of a token-bearing hook sees a foreign shell.
    #[test]
    fn a_token_less_hook_never_claims() {
        let mut state = ExecState::default();
        assert_eq!(claim_session(&mut state, None), Claim::Held);
        assert_eq!(state.session.token, None);
    }

    /// Token-less: Session records under a claimed token are its own, retagged by nothing.
    ///
    /// Red state: treat a claimed token as foreign when no pid was passed.
    #[test]
    fn a_token_less_hook_reconciles_a_claimed_sessions_records_as_its_own() {
        let mut state = state_with_session_records(Some(token(OTHER_PID, Some(1))), Path::new("/work/p"));
        let before = state.clone();
        assert_eq!(claim_session(&mut state, None), Claim::Held);
        assert_eq!(state, before);
    }

    /// A token-less hook over an unclaimed `FollowCwd` state keeps its session records.
    ///
    /// A token-less hook cannot claim, so an unclaimed state stays unclaimed forever; retagging would
    /// strand a legacy emission's own records on every prompt. A token-bearing hook still retags.
    ///
    /// Red state: retag without asking whether the hook holds a token and the records go inherited.
    #[test]
    fn a_token_less_hook_over_an_unclaimed_follow_cwd_state_keeps_its_records() {
        let mut state = state_with_session_records(None, Path::new("/work/p"));
        let owned_before = session_owned(&state);
        assert!(owned_before > 0, "the fixture must hold session records");

        assert_eq!(claim_session(&mut state, None), Claim::Held);

        assert_eq!(session_owned(&state), owned_before, "nothing is retagged");
        assert!(state.inherited_scopes.is_empty(), "no scope enters as inherited");
        assert_eq!(state.session.token, None, "token-less never claims");

        let mut claimed = state_with_session_records(None, Path::new("/work/p"));
        assert_eq!(
            claim_session(&mut claimed, Some(&shell(Some(9)))),
            Claim::RetaggedUnclaimed,
            "the twin: a token-bearing hook over the same state retags"
        );
    }

    // -- the /proc reader -------------------------------------------------------------------

    /// A `/proc/<pid>/stat` line: `fields_after_name` holds fields 3 through 52.
    fn stat_line(name: &str, start_time: u64) -> String {
        stat_line_with(name, &start_time.to_string())
    }

    fn stat_line_with(name: &str, start_field: &str) -> String {
        let mut fields: Vec<String> = (3..=52).map(|field| field.to_string()).collect();
        fields[0] = "S".to_owned();
        fields[22 - 3] = start_field.to_owned();
        format!("1234 ({name}) {}", fields.join(" "))
    }

    /// Field 22 is the start time.
    ///
    /// Red state: index from the start of the line and the pid or state is read instead.
    #[test]
    fn the_start_time_is_field_22_of_the_stat_line() {
        assert_eq!(parse_proc_start_time(&stat_line("bash", 987_654)), Some(987_654));
    }

    /// A command name holding spaces and parentheses cannot shift the fields.
    ///
    /// Red state: split the whole line on whitespace and a name like `a) S 1 (b` moves field 22.
    #[test]
    fn a_hostile_command_name_cannot_shift_the_fields() {
        let line = stat_line("a) S 1 (b c) 5 (d", 31_337);
        assert_eq!(parse_proc_start_time(&line), Some(31_337));
    }

    /// A malformed or truncated line yields no start time rather than a wrong one.
    ///
    /// Red state: default a missing field to zero and every unreadable shell claims start time 0.
    #[test]
    fn a_malformed_stat_line_has_no_start_time() {
        assert_eq!(parse_proc_start_time(""), None);
        assert_eq!(parse_proc_start_time("1234 bash S 1 2 3"), None);
        assert_eq!(parse_proc_start_time("1234 (bash) S 1 2 3"), None);
        assert_eq!(parse_proc_start_time(&stat_line_with("bash", "twenty-two")), None);
    }

    /// Linux reads this process's own start time, stably; a pid that cannot exist has none.
    ///
    /// Red state: return `None` unconditionally on Linux and the start-less rule never has a start to compare.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn linux_reads_a_start_time_for_a_live_process_and_none_for_a_dead_pid() {
        let own = std::process::id();
        let first = process_start_time(own).await.expect("this process has a start time");
        assert_eq!(process_start_time(own).await, Some(first), "stable across reads");
        assert_eq!(process_start_time(u32::MAX).await, None);
    }

    /// Off Linux there is no reader, so the pid alone identifies the shell.
    #[cfg(not(target_os = "linux"))]
    #[tokio::test]
    async fn other_platforms_have_no_start_time() {
        assert_eq!(process_start_time(std::process::id()).await, None);
    }

    // -- the desired composition ------------------------------------------------------------

    fn identity(dir: &Path) -> ProjectIdentity {
        ProjectIdentity {
            config_path: dir.join("ocx.toml"),
            dir: dir.to_path_buf(),
            key: "0123456789abcdef".to_owned(),
        }
    }

    /// Inside an inherited project nothing is composed, the global tier included.
    ///
    /// Red state: ignore `inherited_scopes` and the hook reloads the layer an outer `ocx exec` froze.
    #[test]
    fn inside_an_inherited_project_nothing_is_desired() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dunce::canonicalize(dir.path()).expect("canonical");
        let mut state = ExecState::default();
        state.add_scope(Scope::Project { root: root.clone() });
        state.add_scope(Scope::Global);

        let desired = follow_cwd_composition(&state, Some(&identity(&root)));

        assert!(!desired.global && desired.project.is_none(), "{desired:?}");
    }

    /// An uninherited project Q brings the global tier (unless inherited) and Q.
    ///
    /// Red state: drop the global tier when any scope is inherited.
    #[test]
    fn an_uninherited_project_adds_global_unless_inherited_and_itself() {
        let inherited = tempfile::tempdir().expect("tempdir");
        let other = tempfile::tempdir().expect("tempdir");
        let other_root = dunce::canonicalize(other.path()).expect("canonical");
        let mut state = ExecState::default();
        state.add_scope(Scope::Project {
            root: dunce::canonicalize(inherited.path()).expect("canonical"),
        });

        let desired = follow_cwd_composition(&state, Some(&identity(&other_root)));
        assert!(desired.global);
        assert_eq!(desired.project, Some(other_root.clone()));

        state.add_scope(Scope::Global);
        let desired = follow_cwd_composition(&state, Some(&identity(&other_root)));
        assert!(!desired.global, "an inherited global tier is not composed again");
        assert_eq!(desired.project, Some(other_root));
    }

    /// Outside every project: the global tier, unless inherited.
    ///
    /// Red state: always compose global and a hook shell under `ocx exec -g x` doubles its layer.
    #[test]
    fn outside_a_project_the_global_tier_is_desired_unless_inherited() {
        let mut state = ExecState::default();
        let desired = follow_cwd_composition(&state, None);
        assert!(desired.global && desired.project.is_none());

        state.add_scope(Scope::Global);
        let desired = follow_cwd_composition(&state, None);
        assert!(!desired.global && desired.project.is_none());
    }
}

/// What the hook records about a prompt: the session records, the pinned selection and the notices.
#[cfg(test)]
mod hook_state_tests {
    use std::path::{Path, PathBuf};

    use ocx_config::env::Env;
    use ocx_config::exec_state::{
        AppliedValue, ExecState, IdentityRecord, Owner, Pinned, PinnedTier, Prior, ProjectScopeHint, RecordedValue,
        ScopeId, Selection, SessionSource, Truncation, ValueKind,
    };
    use ocx_package::launch::LaunchIdentities;
    use ocx_package::metadata::env::entry::Entry;
    use ocx_package::metadata::env::modifier::ModifierKind;

    use super::{
        Outcome, ProjectIdentity, SessionPath, already_announced, announced, forget_replaced_constants,
        keeps_project_layer, next_state, pinned_cd_notice, pinned_composition, pinned_groups, pinned_identity,
        plan_for_state, shell_start_state, truncation_notice, vanished_pin_notice, watched_config, write_state,
    };

    const KEY: &str = "0123456789abcdef";
    const DIGEST_GLOBAL: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DIGEST_PROJECT: &str = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn constant(key: &str, value: &str) -> Entry {
        Entry {
            key: key.to_owned(),
            value: value.to_owned(),
            kind: ModifierKind::Constant,
            separator: None,
            package: None,
        }
    }

    fn path(value: &str) -> Entry {
        Entry {
            key: "PATH".to_owned(),
            value: value.to_owned(),
            kind: ModifierKind::Path,
            separator: None,
            package: None,
        }
    }

    /// Identities for `(digest, name, no_patches)` triples, built the way a replay record rebuilds them.
    fn identities(triples: &[(&str, &str, bool)]) -> LaunchIdentities {
        let records: Vec<IdentityRecord> = triples
            .iter()
            .map(|(digest, name, no_patches)| IdentityRecord {
                digest: (*digest).to_owned(),
                names: vec![(*name).to_owned()],
                owner: Owner::Inherited,
                no_patches: *no_patches,
            })
            .collect();
        LaunchIdentities::from_replay(&records)
    }

    fn identity(dir: &str) -> ProjectIdentity {
        let dir = PathBuf::from(dir);
        ProjectIdentity {
            config_path: dir.join("ocx.toml"),
            dir,
            key: KEY.to_owned(),
        }
    }

    fn outcome(global: Vec<Entry>, project: Vec<Entry>, slot: Option<ProjectIdentity>) -> Outcome {
        Outcome {
            adds_ocx: true,
            session: SessionPath {
                install_bin: PathBuf::from("/ocx/install/bin"),
                global_bin: PathBuf::from("/ocx/toolchain/active/bin"),
            },
            global,
            project,
            global_identities: None,
            project_identities: None,
            owned_home: None,
            resolved: slot.is_some(),
            inert: false,
            global_only: false,
            spelled_for: None,
            slot,
            messages: Vec::new(),
            unsettled: false,
            asked: false,
            unanswered: None,
            refused: false,
        }
    }

    fn owner(scope: ScopeId, source: SessionSource) -> Owner {
        Owner::Session { scope, source }
    }

    fn composed(scope: ScopeId) -> Owner {
        owner(scope, SessionSource::Composed)
    }

    fn record(key: &str, value: &str, kind: ValueKind, owner: Owner) -> AppliedValue {
        AppliedValue {
            key: key.to_owned(),
            value: RecordedValue::Literal(value.to_owned()),
            kind,
            separator: None,
            pre_existing: false,
            owner,
            prior: (kind == ValueKind::Constant).then_some(Prior::Unset),
        }
    }

    fn records<'a>(state: &'a ExecState, key: &str) -> Vec<&'a AppliedValue> {
        state.applied.iter().filter(|record| record.key == key).collect()
    }

    fn env_with(pairs: &[(&str, &str)]) -> Env {
        let mut env = Env::clean();
        for (key, value) in pairs {
            env.set(*key, *value);
        }
        env
    }

    /// A `PATH` value in the platform's separator: `:` on Unix, `;` on Windows.
    fn search_path(segments: &[&str]) -> String {
        std::env::join_paths(segments)
            .expect("fixture segments hold no separator")
            .into_string()
            .expect("fixture segments are utf-8")
    }

    fn pinned(dir: &str) -> Pinned {
        Pinned {
            tier: PinnedTier::Project {
                dir: PathBuf::from(dir),
            },
            groups: vec!["default".to_owned()],
            with_names: Vec::new(),
            env_keys: Vec::new(),
            invocation_digest: "0".repeat(64),
            pinned_paths: None,
        }
    }

    // -- next_state ---------------------------------------------------------------------------

    /// Each composed scope is recorded under its own `Session` owner, with the prior it displaced and the
    /// project hint written beside the records it describes.
    ///
    /// Red state: file the project's records under the global scope, or omit the hint.
    #[test]
    fn each_composed_scope_is_recorded_under_its_own_session_owner() {
        let outcome = outcome(
            vec![constant("OCXS_G", "g")],
            vec![path("/w/acme/bin"), constant("OCXS_P", "p")],
            Some(identity("/w/acme")),
        );
        let current = env_with(&[("PATH", "/usr/bin"), ("OCXS_P", "old")]);

        let state = next_state(&ExecState::default(), &outcome, &current, "fp-1");

        let global = records(&state, "OCXS_G");
        assert_eq!(global.len(), 1);
        assert_eq!(global[0].owner, composed(ScopeId::Global));
        assert_eq!(global[0].prior, Some(Prior::Unset));
        let project = records(&state, "OCXS_P");
        assert_eq!(project[0].owner, composed(ScopeId::Project));
        assert_eq!(project[0].prior, Some(Prior::Value("old".to_owned())));
        let element = records(&state, "PATH");
        assert_eq!(element.len(), 1, "the session PATH directories are not recorded");
        assert_eq!(element[0].value, RecordedValue::Literal("/w/acme/bin".to_owned()));
        assert!(!element[0].pre_existing);
        assert_eq!(
            state.session.project,
            Some(ProjectScopeHint {
                key: KEY.to_owned(),
                dir: PathBuf::from("/w/acme"),
            })
        );
        assert_eq!(state.session.fp, "fp-1");
    }

    /// A constant refreshed while its live value is still ocx's keeps the prior it displaced the first time.
    ///
    /// Red state: take the prior from the live value on every refresh and `leave` restores ocx's own value.
    #[test]
    fn a_refresh_keeps_the_prior_while_the_live_value_is_still_ocxs() {
        let mut previous = ExecState::default();
        let mut held = record("OCXS_P", "p", ValueKind::Constant, composed(ScopeId::Project));
        held.prior = Some(Prior::Value("orig".to_owned()));
        previous.applied.push(held);
        let outcome = outcome(
            Vec::new(),
            vec![constant("OCXS_P", "refreshed")],
            Some(identity("/w/acme")),
        );

        let live = next_state(&previous, &outcome, &env_with(&[("OCXS_P", "p")]), "fp");
        assert_eq!(
            records(&live, "OCXS_P")[0].prior,
            Some(Prior::Value("orig".to_owned())),
            "the live value is still what ocx wrote"
        );

        let edited = next_state(&previous, &outcome, &env_with(&[("OCXS_P", "by-hand")]), "fp");
        assert_eq!(
            records(&edited, "OCXS_P")[0].prior,
            Some(Prior::Value("by-hand".to_owned())),
            "a value the user changed is the new prior"
        );
    }

    /// A record whose value is unchanged is carried over as it stands, `pre_existing` included.
    ///
    /// Red state: recompute it against the live `PATH`, which now holds the element ocx itself added.
    #[test]
    fn an_unchanged_composed_record_is_carried_over_verbatim() {
        let mut previous = ExecState::default();
        previous.applied.push(record(
            "PATH",
            "/w/acme/bin",
            ValueKind::Path,
            composed(ScopeId::Project),
        ));
        let outcome = outcome(Vec::new(), vec![path("/w/acme/bin")], Some(identity("/w/acme")));

        let state = next_state(
            &previous,
            &outcome,
            &env_with(&[("PATH", &search_path(&["/w/acme/bin", "/usr/bin"]))]),
            "fp",
        );

        assert_eq!(state.applied, previous.applied);
    }

    /// An `Invocation` record survives a refresh untouched and keeps the key to itself.
    ///
    /// Red state: record the composed value over it, or let the plan set the key.
    #[test]
    fn an_invocation_record_survives_a_refresh_and_blocks_a_composed_record_of_its_key() {
        let mut previous = ExecState::default();
        previous.applied.push(record(
            "OCXS_INV",
            "from-invocation",
            ValueKind::Constant,
            owner(ScopeId::Project, SessionSource::Invocation),
        ));
        previous.applied.push(record(
            "OCXS_COMPOSED",
            "one",
            ValueKind::Constant,
            composed(ScopeId::Project),
        ));
        let outcome = outcome(
            Vec::new(),
            vec![
                constant("OCXS_COMPOSED", "two"),
                constant("OCXS_INV", "edited-in-project"),
            ],
            Some(identity("/w/acme")),
        );
        let current = env_with(&[("OCXS_COMPOSED", "one"), ("OCXS_INV", "from-invocation")]);

        let plan = plan_for_state(&previous, &outcome, &[], &current);
        let state = next_state(&previous, &outcome, &current, "fp");

        let keys: Vec<&str> = plan.sets.iter().map(|entry| entry.key.as_str()).collect();
        assert!(
            keys.contains(&"OCXS_COMPOSED"),
            "the composed key follows the edit: {keys:?}"
        );
        assert!(
            !keys.contains(&"OCXS_INV"),
            "the invocation key is never written: {keys:?}"
        );
        let kept = records(&state, "OCXS_INV");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].owner, owner(ScopeId::Project, SessionSource::Invocation));
        assert_eq!(kept[0].value, RecordedValue::Literal("from-invocation".to_owned()));
        assert_eq!(
            records(&state, "OCXS_COMPOSED")[0].value,
            RecordedValue::Literal("two".to_owned())
        );
    }

    /// The hook writes session data only: inherited records, scopes, policy and replay pass through.
    ///
    /// Red state: rebuild `applied` from scratch and the inherited layer vanishes.
    #[test]
    fn inherited_records_and_replay_pass_through_untouched() {
        let mut previous = ExecState::default();
        previous
            .applied
            .push(record("OUTER", "o", ValueKind::Constant, Owner::Inherited));
        previous.inherited_scopes.push(ocx_config::exec_state::Scope::Global);
        previous.policy.remote = Some(false);
        previous.truncated = Truncation::InheritedDropped;
        let outcome = outcome(Vec::new(), Vec::new(), None);

        let state = next_state(&previous, &outcome, &Env::clean(), "fp");

        assert_eq!(state.applied, previous.applied);
        assert_eq!(state.inherited_scopes, previous.inherited_scopes);
        assert_eq!(state.policy, previous.policy);
        assert_eq!(state.truncated, previous.truncated);
        assert_eq!(state.replay, previous.replay);
    }

    /// A secret-named constant is recorded verbatim, and a credential key not at all.
    ///
    /// Red state: drop the literal of a token-named variable from the state, or record a credential key.
    #[test]
    fn secret_named_values_are_recorded_verbatim_and_credentials_not_at_all() {
        let outcome = outcome(
            Vec::new(),
            vec![
                constant("API_TOKEN", "fixture-secret-value"),
                constant("OCX_AUTH_USER", "fixture-user"),
            ],
            Some(identity("/w/acme")),
        );

        let state = next_state(&ExecState::default(), &outcome, &Env::clean(), "fp");

        let secret = records(&state, "API_TOKEN");
        assert_eq!(secret.len(), 1);
        assert_eq!(
            secret[0].value,
            RecordedValue::Literal("fixture-secret-value".to_owned())
        );
        assert!(records(&state, "OCX_AUTH_USER").is_empty());
    }

    /// Leaving the project drops its records and its hint, and the global scope's stay.
    ///
    /// Red state: keep the project hint after its records are gone.
    #[test]
    fn leaving_the_project_drops_its_records_and_hint_and_keeps_the_global_scope() {
        let mut previous = ExecState::default();
        previous
            .applied
            .push(record("OCXS_G", "g", ValueKind::Constant, composed(ScopeId::Global)));
        previous
            .applied
            .push(record("OCXS_P", "p", ValueKind::Constant, composed(ScopeId::Project)));
        previous.session.project = Some(ProjectScopeHint {
            key: KEY.to_owned(),
            dir: PathBuf::from("/w/acme"),
        });
        let outcome = outcome(vec![constant("OCXS_G", "g")], Vec::new(), None);

        let state = next_state(
            &previous,
            &outcome,
            &env_with(&[("OCXS_G", "g"), ("OCXS_P", "p")]),
            "fp",
        );

        assert_eq!(records(&state, "OCXS_G").len(), 1);
        assert!(records(&state, "OCXS_P").is_empty());
        assert_eq!(state.session.project, None);
    }

    // -- the pinned layer ---------------------------------------------------------------------

    fn pinned_state(dir: &str) -> ExecState {
        let mut state = ExecState {
            selection: Selection::Pinned(pinned(dir)),
            ..ExecState::default()
        };
        state
            .applied
            .push(record("OCXS_P", "p", ValueKind::Constant, composed(ScopeId::Project)));
        state
            .applied
            .push(record("PATH", "/w/p/binP", ValueKind::Path, composed(ScopeId::Project)));
        state.session.project = Some(ProjectScopeHint {
            key: KEY.to_owned(),
            dir: PathBuf::from(dir),
        });
        state
    }

    /// A pinned project that was not composed keeps its layer: no removal, no restore, no rewrite.
    ///
    /// The twin retires the same records under `FollowCwd`, so the first half is not an empty plan by accident.
    ///
    /// Red state: plan against the records as they stand and the unconsented layer is stripped.
    #[test]
    fn a_pinned_project_that_was_not_composed_keeps_its_layer() {
        let current = env_with(&[("PATH", &search_path(&["/w/p/binP", "/usr/bin"])), ("OCXS_P", "p")]);
        let mut refused = outcome(Vec::new(), Vec::new(), None);
        refused.resolved = true;
        refused.inert = true;

        let pinned_state = pinned_state("/w/p");
        let plan = plan_for_state(&pinned_state, &refused, &[], &current);
        let state = next_state(&pinned_state, &refused, &current, "fp");

        assert!(plan.removes.is_empty() && plan.restores.is_empty(), "{plan:?}");
        assert_eq!(state.applied, pinned_state.applied);
        assert_eq!(state.session.project, pinned_state.session.project);

        let mut following = pinned_state.clone();
        following.selection = Selection::FollowCwd;
        let retired = plan_for_state(&following, &refused, &[], &current);
        assert!(
            !retired.removes.is_empty() && !retired.restores.is_empty(),
            "the twin: a follow-cwd shell leaves the project and retires its layer: {retired:?}"
        );
    }

    /// A pinned project whose `ocx.toml` is gone owes one notice naming the directory; the layer stays.
    ///
    /// Red state: return `None` for a missing config and the shell loses its project silently.
    #[tokio::test]
    async fn a_pinned_project_without_an_ocx_toml_owes_the_vanished_notice() {
        let dir = tempfile::tempdir().expect("tempdir");
        let tier = PinnedTier::Project {
            dir: dir.path().to_path_buf(),
        };

        assert_eq!(
            vanished_pin_notice(&tier).await,
            Some(format!(
                "ocx: pinned project {} no longer has an ocx.toml; keeping its layer",
                super::printable(&dir.path().to_string_lossy())
            ))
        );

        std::fs::write(dir.path().join("ocx.toml"), "").expect("write ocx.toml");
        assert_eq!(vanished_pin_notice(&tier).await, None, "a present config owes nothing");

        let gone = PinnedTier::Project {
            dir: dir.path().join("deleted"),
        };
        assert!(
            vanished_pin_notice(&gone).await.is_some(),
            "a deleted directory owes it too"
        );
        assert_eq!(vanished_pin_notice(&PinnedTier::Global).await, None);
    }

    /// Only a pinned project tier without a composed slot keeps its layer.
    #[test]
    fn only_a_pinned_project_without_a_slot_keeps_its_layer() {
        let none = outcome(Vec::new(), Vec::new(), None);
        let some = outcome(Vec::new(), Vec::new(), Some(identity("/w/p")));
        let pinned_project = Selection::Pinned(pinned("/w/p"));
        let mut global = pinned("/w/p");
        global.tier = PinnedTier::Global;

        assert!(keeps_project_layer(&pinned_project, &none));
        assert!(!keeps_project_layer(&pinned_project, &some));
        assert!(!keeps_project_layer(&Selection::Pinned(global), &none));
        assert!(!keeps_project_layer(&Selection::FollowCwd, &none));

        let mut started = none;
        started.global_only = true;
        assert!(
            keeps_project_layer(&Selection::FollowCwd, &started),
            "a shell start composes no project"
        );
    }

    // -- shell start --------------------------------------------------------------------------

    /// A startup file sourced again inside a project: the project's layer stays, and the state asks the next prompt
    /// for a full run without repeating a notice.
    #[test]
    fn a_shell_start_records_the_global_tier_and_leaves_the_project_alone() {
        let mut previous = ExecState {
            applied: vec![
                record("PATH", "/old/global/bin", ValueKind::Path, composed(ScopeId::Global)),
                record("PATH", "/w/p/bin", ValueKind::Path, composed(ScopeId::Project)),
            ],
            ..ExecState::default()
        };
        previous.session.fp = "fp-1".to_owned();
        previous.session.messages_fp = "told".to_owned();
        let live = env_with(&[(
            "PATH",
            &search_path(&["/w/p/bin", "/old/global/bin", "/ocx/install/bin", "/usr/bin"]),
        )]);
        let mut started = outcome(vec![path("/new/global/bin")], Vec::new(), None);
        started.global_only = true;

        let plan = plan_for_state(&previous, &started, &[Path::new("/ocx")], &live);
        let removed: Vec<&str> = plan.removes.iter().map(|(_, element, _)| element.as_str()).collect();
        assert_eq!(
            removed,
            ["/old/global/bin"],
            "only the global tier's own stale entry goes"
        );

        let next = shell_start_state(&previous, &started, &live);
        let recorded: Vec<(&RecordedValue, &Owner)> = records(&next, "PATH")
            .into_iter()
            .map(|record| (&record.value, &record.owner))
            .collect();
        let literal = |value: &str| RecordedValue::Literal(value.to_owned());
        assert!(recorded.contains(&(&literal("/w/p/bin"), &composed(ScopeId::Project))));
        assert!(recorded.contains(&(&literal("/new/global/bin"), &composed(ScopeId::Global))));
        assert_eq!(recorded.len(), 2, "{recorded:?}");
        assert_eq!(next.session.fp, "", "the next prompt must run in full");
        assert_eq!(
            next.session.messages_fp, "told",
            "a notice already printed stays printed"
        );
    }

    /// Red state: write the global value, or record it after the project's; leaving the project before the next
    /// prompt then keeps the project's value in the shell.
    #[test]
    fn a_shell_start_leaves_a_constant_the_project_replaced() {
        let global = vec![constant("SHARED", "global")];
        let before = env_with(&[("SHARED", "profile")]);
        let both = outcome(
            global.clone(),
            vec![constant("SHARED", "project")],
            Some(identity("/w/p")),
        );
        let previous = next_state(&ExecState::default(), &both, &before, "fp-1");
        let live = env_with(&[("SHARED", "project")]);
        let mut started = outcome(global, Vec::new(), None);
        started.global_only = true;

        let mut updated = outcome(vec![constant("SHARED", "global, updated")], Vec::new(), None);
        updated.global_only = true;
        for start in [&started, &updated] {
            let plan = plan_for_state(&previous, start, &[], &live);
            assert!(
                plan.sets.iter().all(|entry| entry.key != "SHARED") && plan.restores.is_empty(),
                "{plan:?}"
            );
        }
        let next = shell_start_state(&previous, &started, &live);
        assert_eq!(
            next.applied, previous.applied,
            "the same records, in the same order, over the same priors"
        );
    }

    /// Red state: keep a record whose value the live shell no longer holds; the start then takes the value for the
    /// user's and leaves it.
    #[test]
    fn a_shell_start_forgets_only_the_global_constants_something_else_replaced() {
        let global = |key| record(key, "global", ValueKind::Constant, composed(ScopeId::Global));
        let project = |key| record(key, "project", ValueKind::Constant, composed(ScopeId::Project));
        let mut state = ExecState {
            applied: vec![
                global("HELD"),
                global("REPLACED"),
                global("UNSET"),
                global("PROJECT_OVER_GLOBAL"),
                project("PROJECT_OVER_GLOBAL"),
                global("REPLACED_OVER_BOTH"),
                project("REPLACED_OVER_BOTH"),
                global("GLOBAL_OVER_PROJECT"),
                project("GLOBAL_OVER_PROJECT"),
                project("PROJECT_ONLY"),
                record("INHERITED", "outer", ValueKind::Constant, Owner::Inherited),
                record("PATH", "/gone", ValueKind::Path, composed(ScopeId::Global)),
            ],
            ..ExecState::default()
        };
        forget_replaced_constants(
            &mut state,
            &env_with(&[
                ("HELD", "global"),
                ("REPLACED", "profile"),
                ("PROJECT_OVER_GLOBAL", "project"),
                ("REPLACED_OVER_BOTH", "profile"),
                ("GLOBAL_OVER_PROJECT", "global"),
                ("PROJECT_ONLY", "profile"),
                ("INHERITED", "profile"),
            ]),
        );
        let kept: Vec<&str> = state.applied.iter().map(|record| record.key.as_str()).collect();
        assert_eq!(
            kept,
            [
                "HELD",
                "PROJECT_OVER_GLOBAL",
                "PROJECT_OVER_GLOBAL",
                "PROJECT_ONLY",
                "INHERITED",
                "PATH"
            ]
        );
    }

    // -- launch identities --------------------------------------------------------------------

    fn identity_records<'a>(state: &'a ExecState, digest: &str) -> Vec<&'a IdentityRecord> {
        state
            .replay
            .launch_identities
            .iter()
            .filter(|record| record.digest == digest)
            .collect()
    }

    /// The project's record wins a digest both scopes name, and a global-only digest keeps its own.
    ///
    /// Red state: record both scopes' entries and the global names are merged into the project's package.
    #[test]
    fn the_project_identity_record_wins_a_digest_both_scopes_name() {
        let global = identities(&[
            (DIGEST_GLOBAL, "ocx.sh/jre:21", false),
            (DIGEST_PROJECT, "ocx.sh/plantuml:1", false),
        ]);
        let project = identities(&[(DIGEST_PROJECT, "ocx.sh/plantuml:1", true)]);
        let mut outcome = outcome(Vec::new(), Vec::new(), Some(identity("/w/acme")));
        outcome.global_identities = Some(global);
        outcome.project_identities = Some(project);

        let state = next_state(&ExecState::default(), &outcome, &Env::clean(), "fp");

        let shared = identity_records(&state, DIGEST_PROJECT);
        assert_eq!(shared.len(), 1, "one record for the digest both scopes name");
        assert_eq!(shared[0].owner, composed(ScopeId::Project));
        assert!(shared[0].no_patches, "the project's opt-out wins");
        let only_global = identity_records(&state, DIGEST_GLOBAL);
        assert_eq!(only_global.len(), 1);
        assert_eq!(only_global[0].owner, composed(ScopeId::Global));
    }

    /// Leaving the project retires its identity records.
    #[test]
    fn leaving_the_project_retires_its_identity_records() {
        let mut inside = outcome(Vec::new(), Vec::new(), Some(identity("/w/acme")));
        inside.project_identities = Some(identities(&[(DIGEST_PROJECT, "ocx.sh/plantuml:1", false)]));
        let state = next_state(&ExecState::default(), &inside, &Env::clean(), "fp");
        assert_eq!(identity_records(&state, DIGEST_PROJECT).len(), 1);

        let outside = outcome(Vec::new(), Vec::new(), None);
        let left = next_state(&state, &outside, &Env::clean(), "fp");
        assert!(identity_records(&left, DIGEST_PROJECT).is_empty());
    }

    // -- the pinned probe and composition -----------------------------------------------------

    /// A regular `ocx.toml` and an absent `ocx.lock` identify the project; the answer is canonical.
    #[tokio::test]
    async fn a_pinned_project_with_regular_files_is_identified_canonically() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = dunce::canonicalize(dir.path()).expect("canonicalize");
        std::fs::write(canonical.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");

        let found = pinned_identity(&PinnedTier::Project { dir: canonical.clone() })
            .await
            .expect("a regular ocx.toml identifies the project");

        assert_eq!(found.dir, canonical);
        assert_eq!(found.config_path, canonical.join("ocx.toml"));
    }

    /// Nothing that is not a regular file is identified, and nothing is opened to find out.
    ///
    /// Red state: let `ocx.lock` through when it is a directory and consent opens it.
    #[tokio::test]
    async fn a_pinned_project_is_not_identified_unless_both_files_are_regular() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = dunce::canonicalize(dir.path()).expect("canonicalize");
        let tier = |path: &Path| PinnedTier::Project {
            dir: path.to_path_buf(),
        };

        assert!(pinned_identity(&tier(&canonical)).await.is_none(), "no ocx.toml");
        assert!(pinned_identity(&PinnedTier::Global).await.is_none());
        assert!(pinned_identity(&tier(Path::new("relative/dir"))).await.is_none());

        std::fs::write(canonical.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");
        assert!(pinned_identity(&tier(&canonical)).await.is_some(), "the control");

        std::fs::create_dir(canonical.join("ocx.lock")).expect("mkdir ocx.lock");
        assert!(
            pinned_identity(&tier(&canonical)).await.is_none(),
            "a lock that is not a regular file"
        );
    }

    /// A symlinked `ocx.toml` is refused, as the working-directory walk refuses it.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_symlinked_pinned_ocx_toml_is_not_identified() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = dunce::canonicalize(dir.path()).expect("canonicalize");
        std::fs::write(canonical.join("real.toml"), "[tools]\n").expect("write");
        std::os::unix::fs::symlink(canonical.join("real.toml"), canonical.join("ocx.toml")).expect("symlink");

        let found = pinned_identity(&PinnedTier::Project { dir: canonical }).await;

        assert!(found.is_none());
    }

    /// A symlinked `ocx.lock` beside a regular `ocx.toml` is refused: consent would open its target.
    ///
    /// Red state: probe the lock with `metadata`, which follows the symlink to a regular file.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_pinned_ocx_lock_that_is_a_symlink_is_not_identified() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = dunce::canonicalize(dir.path()).expect("canonicalize");
        std::fs::write(canonical.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");
        std::fs::write(canonical.join("real.lock"), "").expect("write the symlink target");
        std::os::unix::fs::symlink(canonical.join("real.lock"), canonical.join("ocx.lock")).expect("symlink");

        let found = pinned_identity(&PinnedTier::Project { dir: canonical }).await;

        assert!(found.is_none(), "{found:?}");
    }

    /// A FIFO `ocx.lock` beside a regular `ocx.toml` is refused: consent opening it would block the prompt.
    ///
    /// Red state: refuse only a directory lock, and the FIFO passes the probe.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_pinned_ocx_lock_that_is_a_fifo_is_not_identified() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = dunce::canonicalize(dir.path()).expect("canonicalize");
        std::fs::write(canonical.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");
        ocx_test_support::fifo::mkfifo(&canonical.join("ocx.lock"));

        let found = pinned_identity(&PinnedTier::Project { dir: canonical }).await;

        assert!(found.is_none(), "{found:?}");
    }

    /// A FIFO `ocx.toml` is refused by `lstat` alone; opening it would block the prompt.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_pinned_ocx_toml_that_is_a_fifo_is_not_identified() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = dunce::canonicalize(dir.path()).expect("canonicalize");
        ocx_test_support::fifo::mkfifo(&canonical.join("ocx.toml"));

        let found = pinned_identity(&PinnedTier::Project { dir: canonical }).await;

        assert!(found.is_none());
    }

    /// A relative pinned dir is refused even where it resolves, from the working directory, to a real project.
    ///
    /// Red state: drop the `is_absolute` test, and the state names a project under the hook's own cwd.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_relative_pinned_dir_is_not_identified_even_where_it_resolves() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = dunce::canonicalize(dir.path()).expect("canonicalize");
        std::fs::write(canonical.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");
        let cwd = dunce::canonicalize(std::env::current_dir().expect("cwd")).expect("canonicalize cwd");
        let mut relative = PathBuf::new();
        for _ in cwd.components().skip(1) {
            relative.push("..");
        }
        relative.push(canonical.strip_prefix("/").expect("an absolute tempdir"));
        assert!(
            relative.is_relative() && relative.join("ocx.toml").is_file(),
            "fixture: {relative:?} must reach the project from the cwd"
        );

        let found = pinned_identity(&PinnedTier::Project { dir: relative }).await;

        assert!(found.is_none(), "{found:?}");
    }

    /// A pinned project tier composes its project alone; the global tier composes itself alone.
    #[test]
    fn a_pinned_selection_composes_its_own_tier_only() {
        let project = identity("/w/p");
        let tier = PinnedTier::Project {
            dir: PathBuf::from("/w/p"),
        };
        let composition = pinned_composition(&tier, Some(&project));
        assert!(!composition.global);
        assert_eq!(composition.project, Some(PathBuf::from("/w/p")));
        assert_eq!(pinned_composition(&tier, None), Default::default());
        let global = pinned_composition(&PinnedTier::Global, None);
        assert!(global.global && global.project.is_none());
    }

    #[test]
    fn a_pinned_selection_without_groups_composes_the_default_group() {
        let mut selection = pinned("/w/p");
        assert_eq!(pinned_groups(&selection), ["default"]);
        selection.groups = vec!["ci".to_owned(), "docs".to_owned()];
        assert_eq!(pinned_groups(&selection), ["ci", "docs"]);
        selection.groups.clear();
        assert_eq!(pinned_groups(&selection), ["default"]);
    }

    /// The groups a project composes are the requested ones; none requested is the default group.
    ///
    /// Red state: ignore the request and a pinned `ci` shell refreshes the default group.
    #[test]
    fn a_project_composes_the_requested_groups_or_the_default() {
        assert_eq!(super::composed_groups(&[]), ["default"]);
        assert_eq!(super::composed_groups(&["ci".to_owned()]), ["ci"]);
    }

    /// An inherited project's files stay out of the watch set; a composed project's go in.
    #[test]
    fn only_a_composed_projects_config_is_watched() {
        let project = identity("/w/p");
        let composed = ocx_shell::shell::reconcile::Composition {
            global: true,
            project: Some(PathBuf::from("/w/p")),
        };
        let inherited = ocx_shell::shell::reconcile::Composition::default();

        assert_eq!(
            watched_config(&composed, Some(&project)),
            Some(Path::new("/w/p/ocx.toml"))
        );
        assert_eq!(watched_config(&inherited, Some(&project)), None);
        assert_eq!(watched_config(&composed, None), None);
    }

    // -- notices ------------------------------------------------------------------------------

    /// One ASCII line starting `ocx: `, stable for a repeat so the messages digest shows it once.
    #[test]
    fn the_cd_notice_is_one_ascii_line_shown_for_a_foreign_project_only() {
        let own = identity("/w/p");
        let other = identity("/w/q");
        let selection = pinned("/w/p");

        assert_eq!(
            pinned_cd_notice(&selection, Some(&own), None),
            None,
            "outside every project"
        );
        assert_eq!(
            pinned_cd_notice(&selection, Some(&own), Some(&own)),
            None,
            "inside the pinned one"
        );
        let notice = pinned_cd_notice(&selection, Some(&own), Some(&other)).expect("a foreign project");
        assert!(
            notice.starts_with("ocx: ") && notice.is_ascii() && !notice.contains('\n'),
            "{notice}"
        );
        assert!(notice.contains("/w/p") && notice.contains("/w/q"), "{notice}");
        assert_eq!(
            pinned_cd_notice(&selection, Some(&own), Some(&other)),
            Some(notice.clone())
        );

        let mut global = pinned("/w/p");
        global.tier = PinnedTier::Global;
        let on_global =
            pinned_cd_notice(&global, None, Some(&other)).expect("any project is foreign to the global tier");
        assert!(on_global.contains("global toolchain"), "{on_global}");
    }

    /// A state-derived directory never reaches the terminal with a control or bidi character in it.
    ///
    /// Red state: format the recorded directory without `display_safe`.
    #[test]
    fn the_cd_notice_strips_controls_bidi_and_non_ascii_from_the_state() {
        let hostile = "/tmp/ocx-hostile\u{1b}[31m\u{202e}\u{61c}\u{9b}\u{7}evil-\u{e9}";
        let selection = pinned(hostile);

        let notice = pinned_cd_notice(&selection, None, Some(&identity("/w/q"))).expect("a notice");

        assert!(notice.is_ascii(), "{notice:?}");
        assert!(!notice.chars().any(char::is_control), "{notice:?}");
        assert!(
            notice.contains("evil-?"),
            "the stripped name stays recognisable: {notice:?}"
        );
    }

    #[test]
    fn a_truncation_notice_names_the_loss_in_one_ascii_line() {
        assert_eq!(truncation_notice(Truncation::None, Some(10)), None);
        for (rung, words) in [
            (
                Truncation::InheritedDropped,
                "the records inherited from outer frames were dropped",
            ),
            (Truncation::AllAppliedDropped, "every applied record was dropped"),
            (Truncation::PayloadDropped, "the whole payload was dropped"),
        ] {
            let notice = truncation_notice(rung, Some(1234)).expect("a loss is announced");
            assert!(
                notice.starts_with("ocx: ") && notice.is_ascii() && !notice.contains('\n'),
                "{notice}"
            );
            assert!(
                notice.contains(&format!(
                    "outgrew its size limit (1234 bytes) and was truncated: {words};"
                )),
                "the hook notice names the size and the rung words: {notice}"
            );
        }
        let carried = truncation_notice(Truncation::PayloadDropped, None).expect("a carried loss is announced");
        assert!(!carried.contains("bytes"), "{carried}");
    }

    /// A TOML error is several lines with a quoted source line: one line, no excerpt, each cause once.
    #[test]
    fn error_line_is_one_line_without_excerpt_or_repeat() {
        #[derive(Debug, thiserror::Error)]
        #[error("{0}")]
        struct Outer(#[source] Inner);
        #[derive(Debug, thiserror::Error)]
        #[error("TOML parse error at line 1, column 5\n  |\n1 | [env\n  |     ^\nunclosed table\n")]
        struct Inner;

        assert_eq!(
            super::error_line(&Outer(Inner)),
            "TOML parse error at line 1, column 5: unclosed table"
        );
    }

    /// A message already announced is not announced again; a refused prompt records it without moving a scope.
    #[test]
    fn announced_messages_are_recorded_and_recognised() {
        let previous = pinned_state("/w/p");
        let messages = vec!["ocx: one notice".to_owned()];
        assert!(!already_announced(&previous, &messages));

        let after = announced(&previous, &messages);

        assert!(already_announced(&after, &messages));
        assert!(!already_announced(&after, &["ocx: another".to_owned()]));
        assert!(
            !already_announced(&after, &[]),
            "no messages are never 'already announced'"
        );
        assert_eq!(after.applied, previous.applied);
        assert!(previous.session.fp.is_empty(), "the control: this was the first prompt");
        assert!(
            !after.session.fp.is_empty(),
            "the prompt after a refused first one reports what it changes"
        );
    }

    // -- writing ------------------------------------------------------------------------------

    /// A state that fits is written whole and silently; one that does not drops records and says so once.
    ///
    /// Red state: encode and ignore the rung, and a truncated write is invisible.
    #[test]
    fn a_state_that_outgrows_the_limit_is_written_truncated_with_one_notice() {
        use sha2::Digest as _;

        let fits = write_state(&pinned_state("/w/p"));
        assert!(fits.value.is_some() && fits.notice.is_none());

        let mut crowded = ExecState::default();
        for index in 0..500u32 {
            let value = hex::encode(sha2::Sha256::digest(index.to_le_bytes()));
            crowded.applied.push(record(
                &format!("OUTER_{index}"),
                &value,
                ValueKind::Constant,
                Owner::Inherited,
            ));
        }
        let written = write_state(&crowded);
        let value = written.value.expect("the codec always yields a value");
        assert!(value.len() <= ocx_config::exec_state::MAX_ENCODED, "{}", value.len());
        let notice = written.notice.expect("a truncating write is announced");
        assert!(notice.starts_with("ocx: ") && notice.is_ascii());

        crowded.truncated = Truncation::InheritedDropped;
        assert_eq!(
            write_state(&crowded).notice,
            None,
            "a rung the state already carried was announced when it was reached"
        );
    }
}

#[cfg(test)]
mod stat_only_tests {
    use ocx_config::exec_state::{ExecState, SessionCache, Verdict};

    use super::state_is_stat_only;

    fn cached(verdict: Option<Verdict>) -> ExecState {
        ExecState {
            session: SessionCache {
                fp: "fp-1".to_owned(),
                verdict,
                ..SessionCache::default()
            },
            ..ExecState::default()
        }
    }

    /// Only a negative verdict is cached, and only for the fingerprint it was derived under.
    #[test]
    fn a_negative_verdict_answers_from_stats_while_the_fingerprint_holds() {
        for verdict in [Verdict::Inert, Verdict::NoProject] {
            assert!(
                state_is_stat_only(&cached(Some(verdict)), "fp-1"),
                "{verdict:?} short-circuits"
            );
            assert!(
                !state_is_stat_only(&cached(Some(verdict)), "fp-2"),
                "{verdict:?}: a moved fingerprint expires the cache"
            );
        }
    }

    /// A state with no cached verdict re-derives consent every prompt: the state is never a consent input.
    #[test]
    fn a_state_without_a_verdict_never_short_circuits() {
        assert!(!state_is_stat_only(&cached(None), "fp-1"));
    }
}

#[cfg(test)]
mod hook_version_tests {
    use std::ffi::OsStr;

    use ocx_oci::OcxVersionSpec;
    use ocx_project::LockedSelf;
    use ocx_store::file_structure::FileStructure;

    use super::{HookVersion, Withheld, hook_version, is_running_version};

    const DIGEST: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn manifest(version: &str) -> String {
        format!("use-version = \"{version}\"\n")
    }

    fn lock(declared: &str) -> String {
        format!("[self]\ndeclared = \"{declared}\"\nversion = \"0.8.3\"\ndigest = \"{DIGEST}\"\n")
    }

    /// The answer for one project, with and without consent for the version, by a running OCX that is or is not it.
    fn answer(variable: Option<&str>, manifest: &str, lock: &str, covered: bool, running: bool) -> HookVersion {
        hook_version(
            variable.map(OsStr::new),
            manifest.as_bytes(),
            lock.as_bytes(),
            covered,
            &|_, _| running,
        )
    }

    fn other_of(answer: HookVersion) -> (String, bool) {
        match answer {
            HookVersion::Other(other) => (other.choice.to_string(), other.locked.is_some()),
            found => panic!("expected another version, got {found:?}"),
        }
    }

    #[test]
    fn another_version_of_the_lock_needs_consent_for_the_version() {
        let (manifest, lock) = (manifest("0.8.3"), lock("0.8.3"));
        assert_eq!(
            answer(None, &manifest, &lock, false, false),
            HookVersion::Withheld(Withheld::NoVersionConsent {
                version: "0.8.3".to_owned()
            }),
        );
        assert_eq!(
            other_of(answer(None, &manifest, &lock, true, false)),
            ("0.8.3".to_owned(), true)
        );
        // Nothing is started for the running version, so it needs none.
        assert_eq!(answer(None, &manifest, &lock, false, true), HookVersion::Running);
    }

    #[test]
    fn the_variable_comes_before_self_and_needs_no_consent_for_the_version() {
        let (manifest, drifted) = (manifest("0.8.3"), lock("0.9.1"));
        assert_eq!(
            other_of(answer(Some("0.9.1"), &manifest, &drifted, false, false)),
            ("0.9.1".to_owned(), false),
        );
        assert_eq!(
            answer(Some("0.9.1"), &manifest, &drifted, false, true),
            HookVersion::Running
        );
        assert_eq!(
            answer(Some("none"), &manifest, &drifted, false, false),
            HookVersion::Running
        );
        assert_eq!(
            answer(Some(""), &manifest, &drifted, true, false),
            HookVersion::Withheld(Withheld::Drift),
        );
        assert_eq!(
            answer(Some(">=1"), &manifest, &drifted, true, false),
            HookVersion::Withheld(Withheld::BadVariable),
        );
    }

    #[test]
    fn a_self_that_does_not_belong_to_the_key_is_never_a_version() {
        let manifest = manifest("0.8.3");
        for stale in [String::new(), lock("0.9.1"), "[self]\ndeclared = 1\n".to_owned()] {
            assert_eq!(
                answer(None, &manifest, &stale, true, false),
                HookVersion::Withheld(Withheld::Drift),
                "{stale}"
            );
        }
        let damaged = |file, line| HookVersion::Withheld(Withheld::Damaged { file, line });
        assert_eq!(
            answer(None, "use-version = @\n", &lock("0.8.3"), true, false),
            damaged("ocx.toml", 1),
        );
        assert_eq!(
            answer(None, &manifest, "[self]\ndeclared = @\n", true, false),
            damaged("ocx.lock", 2),
        );
    }

    #[test]
    fn a_text_of_a_later_release_counts_by_the_self_that_was_written_for_it() {
        let (manifest, lock) = (manifest(">=1.0"), lock(">=1.0"));
        assert_eq!(
            other_of(answer(None, &manifest, &lock, true, false)),
            (DIGEST.to_owned(), true)
        );
        assert_eq!(
            answer(None, &manifest, &lock, false, false),
            HookVersion::Withheld(Withheld::NoVersionConsent {
                version: "0.8.3".to_owned()
            }),
        );
        assert_eq!(answer(None, &manifest, &lock, true, true), HookVersion::Running);
        // Without a table for this very text, the strict read reports it.
        for stale in [self::lock(">=2"), String::new()] {
            assert_eq!(
                answer(None, &manifest, &stale, true, false),
                HookVersion::Running,
                "{stale}"
            );
        }
        // A damaged lock is reported ahead of the text.
        assert_eq!(
            answer(None, &manifest, "[self]\ndeclared = @\n", true, false),
            HookVersion::Withheld(Withheld::Damaged {
                file: "ocx.lock",
                line: 2
            }),
        );
        // `none` and an empty text are no version, whatever a lock says.
        for refused in ["none", ""] {
            assert_eq!(
                answer(None, &self::manifest(refused), &self::lock(refused), true, false),
                HookVersion::Running,
                "{refused:?}"
            );
        }
    }

    #[test]
    fn a_project_without_a_version_stays_with_the_running_ocx() {
        for manifest in [
            "[tools]\n",
            "use-version = 8\n",
            "use-version = \"none\"\n",
            "use-version = \">=1\"\n",
        ] {
            assert_eq!(
                answer(None, manifest, &lock("0.8.3"), false, false),
                HookVersion::Running,
                "{manifest}"
            );
        }
    }

    #[test]
    fn a_copy_outside_the_store_is_a_version_by_its_number_only() {
        let home = tempfile::tempdir().expect("tempdir");
        let files = FileStructure::with_root(home.path().join("home"));
        let outside = home.path().join("ocx");
        let inside = files.packages.root().join("a").join("ocx");
        for path in [&outside, &inside] {
            std::fs::create_dir_all(path.parent().expect("a directory")).expect("mkdir");
            std::fs::write(path, "").expect("write the program");
        }
        let spec = |text: &str| text.parse::<OcxVersionSpec>().expect("a version");
        let locked = |declared: &str| LockedSelf {
            declared: declared.to_owned(),
            version: "0.8.3".to_owned(),
            digest: DIGEST
                .parse::<OcxVersionSpec>()
                .expect("a digest")
                .digest()
                .expect("a digest")
                .clone(),
            other: Default::default(),
        };
        let runs = |running: &std::path::Path, choice: &str, locked: Option<&LockedSelf>| {
            is_running_version(&files, running, "0.8.3", &spec(choice), locked)
        };

        assert!(runs(&outside, "0.8", Some(&locked("0.8"))));
        assert!(runs(&outside, "0.8.3", None));
        assert!(!runs(&outside, "0.9.1", None));
        assert!(
            !runs(&outside, "0.8", None),
            "a tag without three numbers names no number"
        );
        assert!(
            !runs(&inside, "0.8", Some(&locked("0.8"))),
            "the store tells builds apart"
        );
        assert!(
            !runs(&outside, DIGEST, Some(&locked(DIGEST))),
            "a typed digest means that file"
        );
    }

    /// macOS and Windows give the running file as it was started, so `current` may stand in its path.
    #[test]
    fn a_start_through_a_link_is_the_file_behind_it() {
        let home = tempfile::tempdir().expect("tempdir");
        let files = FileStructure::with_root(home.path().join("home"));
        let program = if cfg!(windows) { "ocx.exe" } else { "ocx" };
        let choice = DIGEST.parse::<OcxVersionSpec>().expect("a digest");
        let leaf = ocx_oci::Algorithm::Sha256.hash(b"leaf");
        let pinned = ocx_oci::Repository::from(&ocx_oci::ocx_cli_identifier()).pin_untagged(leaf.clone());
        let bin = files.packages.content(&pinned).join("bin");
        std::fs::create_dir_all(&bin).expect("package");
        std::fs::write(bin.join(program), "").expect("program");
        let platform = ocx_oci::Platform::host_or_any().segments().join("-");
        let record = files
            .state
            .ocx_version_record(choice.digest().expect("a digest"), &platform);
        ocx_store::file_structure::StateStore::write_ocx_version_record(&record, &leaf, "0.8.3").expect("record");
        let running = files.ocx_install_bin_path().join(program);
        let link = running.ancestors().nth(3).expect("the `current` link");
        std::fs::create_dir_all(link.parent().expect("a directory")).expect("mkdir");
        ocx_util::fs::symlink::create(files.packages.path(&pinned), link).expect("link");

        let runs = |choice: &OcxVersionSpec| is_running_version(&files, &running, "0.8.3", choice, None);
        assert!(runs(&choice), "the record leads to the running file");
        assert!(
            !runs(&"0.8.3".parse().expect("a version")),
            "a file of the store is no copy that stands for its number"
        );
    }

    /// The text is compared byte for byte, not as it would be printed.
    #[test]
    fn a_control_character_is_not_its_escaped_spelling() {
        let manifest = b"use-version = \"1.0\\u001b\"\n";
        let lock = format!(
            "[self]\ndeclared = '1.0\\u{{1b}}'\nversion = \"0.8.3\"\ndigest = \"sha256:{}\"\n",
            "a".repeat(64)
        );
        let chosen = super::hook_version(None, manifest, lock.as_bytes(), true, &|_, _| false);
        assert!(
            matches!(chosen, super::HookVersion::Running),
            "another version was chosen"
        );
    }
}

#[cfg(test)]
mod report_tests {
    use ocx_package::metadata::env::modifier::ModifierKind;
    use ocx_project::consent::{Decision, Grant};

    use super::{ConsentProof, admitted_entries, read_env_report};

    const PACKAGE: &str = "ocx.sh/acme/tool@sha256:0000000000000000000000000000000000000000000000000000000000000000";

    fn report(rows: &str) -> String {
        format!(r#"{{"schema_version":9,"later":true,"items":[{rows}]}}"#)
    }

    fn row(key: &str, of_project: bool) -> String {
        let package = if of_project {
            String::new()
        } else {
            format!(r#","package":"{PACKAGE}""#)
        };
        format!(r#"{{"key":"{key}","value":"v","kind":"constant"{package}}}"#)
    }

    fn applied(rows: &[String], grant: Grant) -> (Vec<String>, bool) {
        let rows = read_env_report(report(&rows.join(",")).as_bytes()).expect("readable");
        let consent = ConsentProof::of(&Decision::Activate(grant)).expect("consented");
        let (entries, withheld) = admitted_entries(rows, consent);
        (entries.into_iter().map(|entry| entry.key).collect(), withheld)
    }

    #[test]
    fn hook_report_is_filtered() {
        // A project variable needs the consent the project's own file needs.
        let rows = [row("FROM_PACKAGE", false), row("FROM_PROJECT", true)];
        assert_eq!(
            applied(&rows, Grant::Namespace),
            (vec!["FROM_PACKAGE".to_owned()], true)
        );
        for grant in [Grant::Stamp, Grant::Path] {
            let (keys, withheld) = applied(&rows, grant);
            assert_eq!(keys, ["FROM_PACKAGE", "FROM_PROJECT"], "{grant:?}");
            assert!(!withheld, "{grant:?}");
        }

        // No row configures OCX, whoever it names and however it is spelled.
        for key in ["OCX_HOME", "__OCX_ENV_STATE", "ocx_offline", "__ocx_handover"] {
            for of_project in [false, true] {
                assert_eq!(
                    applied(&[row(key, of_project)], Grant::Stamp),
                    (Vec::new(), false),
                    "{key}"
                );
            }
        }

        // No row names something else than a variable.
        for key in ["", "A B", "A=B", "A;rm", "$(id)", "1A"] {
            assert_eq!(
                applied(&[row(key, false)], Grant::Stamp),
                (Vec::new(), false),
                "{key:?}"
            );
        }

        // Unknown fields are ignored; what is left is taken as it stands.
        let extra = report(&format!(
            r#"{{"key":"A","value":"-x","kind":"list","separator":" ","package":"{PACKAGE}","later":[1]}}"#
        ));
        let rows = read_env_report(extra.as_bytes()).expect("readable");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].entry.kind, ModifierKind::List);
        assert_eq!(rows[0].entry.separator.as_deref(), Some(" "));
        assert!(!rows[0].of_project);

        // An unknown kind, or anything that is no report, is unreadable as a whole.
        let unknown = report(&format!(
            r#"{},{{"key":"A","value":"v","kind":"later_kind"}}"#,
            row("B", false)
        ));
        for unreadable in [unknown.as_str(), "", "{}", r#"{"items":[{"key":"A"}]}"#] {
            assert!(read_env_report(unreadable.as_bytes()).is_none(), "{unreadable}");
        }
    }
}
