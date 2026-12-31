// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The OCX versions this home holds: find one, or fetch it and prove that it is OCX.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ocx_config::terminal::escape_for_terminal;
use ocx_index::{Index, IndexOperation, LocalConfig, LocalIndex, OcxIndex};
use ocx_oci::{Digest, OcxVersionSpec, PinnedPackageRef, Platform};
use ocx_project::error::{ProjectError, ProjectErrorKind};
use ocx_store::file_structure::{FileStructure, StateStore};

use crate::PackageManager;
use crate::concurrency::Concurrency;
use crate::error::{PackageError, PackageErrorKind};
use crate::launch::handover::{MarkerState, exact_start};

/// The first version that can be handed to; a project cannot go below it.
const FIRST_HANDOVER: (u32, u32, u32) = (0, 7, 0);

/// How long a new program may take to name its version: a virus scanner may read the file first.
const VERSION_QUERY_LIMIT: Duration = Duration::from_secs(30);

/// The program of an OCX package, under `content/bin`.
pub(super) const PROGRAM: &str = if cfg!(windows) { "ocx.exe" } else { "ocx" };

/// Version of the running program; unset asks every installed OCX for its own.
static RUNNING_VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Names the version of the running program, so the installed OCX is not started when it is this one. The
/// first call wins. The application passes it: this crate's own version can differ from it.
pub fn set_running_version(version: &str) {
    let _ = RUNNING_VERSION.set(version.to_owned());
}

pub(crate) fn running_version() -> Option<&'static str> {
    RUNNING_VERSION.get().map(String::as_str)
}

/// What chose an OCX version; every message about a chosen version names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceSource {
    /// `--use-version`.
    Flag,
    /// `OCX_USE_VERSION`.
    Variable,
    /// The project file, `ocx.lock` or `ocx.toml`.
    File(PathBuf),
}

impl ChoiceSource {
    /// How the command runs in the installed OCX and not in the version that this chose.
    pub fn way_out(&self) -> &'static str {
        match self {
            // The flag beats the variable.
            Self::Flag => "--use-version none runs the installed OCX instead",
            Self::Variable | Self::File(_) => "OCX_USE_VERSION=none runs the installed OCX instead",
        }
    }
}

impl fmt::Display for ChoiceSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Flag => f.write_str("--use-version"),
            Self::Variable => f.write_str(ocx_env::OCX_USE_VERSION.name),
            Self::File(path) => f.write_str(&escape_for_terminal(&path.to_string_lossy())),
        }
    }
}

/// The configured index sources of this invocation: what can prove that a digest is an OCX.
///
/// Whoever fills this guarantees, and tests with config files in a project directory and with `OCX_INDEX`:
/// - `sources` come from flags, variables and user, system or managed config only, never from a project
///   directory, `--index` or `OCX_INDEX`; an index mirror from those tiers is the configured index;
/// - they are the values (or clones) the manager's index chain reads, so one document cache serves both;
/// - there is none under `--offline`, and `frozen` is set under `--frozen`;
/// - whoever replaces the manager's index (`Context::manager_with_catalog_check`) replaces these with it.
#[derive(Clone, Default)]
pub struct IndexSources {
    pub sources: Vec<OcxIndex>,
    /// The mirror or index entry that left `ocx.sh` without a source, for the message.
    pub ocx_sh_removed_by: Option<String>,
    /// `--frozen`: no tag is looked up past the local index, and none is saved.
    pub frozen: bool,
}

/// An OCX version that is complete in the package store and proven to be OCX.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedOcx {
    /// Image index digest.
    pub digest: Digest,
    /// Manifest digest of this platform.
    pub leaf: Digest,
    /// What the program answers to the version query.
    pub version: String,
    /// `content/bin/ocx` of the package.
    pub program: PathBuf,
}

/// How a tag becomes a digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// The local index first, as for every package tag.
    Ordinary,
    /// Ask the network.
    Live,
}

/// A chosen OCX version cannot be used or started.
#[derive(Debug, ocx_exit::Classify)]
#[exit(delegate = kind)]
pub struct UseVersionError {
    /// The caller sets this: the functions here are given a value, not where it came from.
    pub chosen_by: Option<ChoiceSource>,
    /// The version was to run a command that the installed OCX can run instead; the message then says how.
    pub stops_command: bool,
    /// Why the managed configuration took no part in the download, when it was left out.
    pub config_left_out: Option<Box<str>>,
    pub kind: UseVersionErrorKind,
}

impl UseVersionError {
    /// The same failure, naming what chose the version.
    #[must_use]
    pub fn chosen_by(mut self, source: ChoiceSource) -> Self {
        self.chosen_by = Some(source);
        self
    }

    /// As [`Self::chosen_by`], for the version that was to run the command itself.
    #[must_use]
    pub fn stops_the_command(mut self, source: ChoiceSource) -> Self {
        self.stops_command = true;
        self.chosen_by(source)
    }
}

impl From<UseVersionErrorKind> for UseVersionError {
    fn from(kind: UseVersionErrorKind) -> Self {
        Self {
            chosen_by: None,
            stops_command: false,
            config_left_out: None,
            kind,
        }
    }
}

impl From<ocx_index::error::Error> for UseVersionError {
    fn from(error: ocx_index::error::Error) -> Self {
        crate::Error::from(error).into()
    }
}

impl From<crate::Error> for UseVersionError {
    fn from(error: crate::Error) -> Self {
        UseVersionErrorKind::Package(Box::new(error)).into()
    }
}

impl fmt::Display for UseVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.kind.to_string();
        match &self.kind {
            // Already a finished message of this tier, printed as every other command prints it.
            UseVersionErrorKind::Package(_) => f.write_str(&kind)?,
            // Versions and reasons here can hold text from a project file or from the started program.
            _ => f.write_str(&escape_for_terminal(&kind))?,
        }
        if let Some(source) = &self.chosen_by {
            write!(f, " (chosen by {source})")?;
        }
        if let Some(reason) = &self.config_left_out {
            // A mirror or a trust rule in it could be what is missing.
            write!(
                f,
                "; the managed configuration was left out: {}",
                escape_for_terminal(reason)
            )?;
        }
        match &self.chosen_by {
            Some(source) if self.stops_command => write!(f, "; {}", source.way_out()),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for UseVersionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        // `Display` already prints the kind, so linking it here would render it twice.
        self.kind.source()
    }
}

/// The way out of a locked version that the registry no longer has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remedy {
    /// The declared text still finds a version: move the lock to it.
    UpdateSelf { declared: String },
    /// The declared text names the lost version itself.
    ChangeKey,
}

impl Remedy {
    fn advice(remedy: &Option<Self>) -> String {
        match remedy {
            Some(Self::UpdateSelf { declared }) => format!("; run `ocx --use-version {declared} update --self`"),
            Some(Self::ChangeKey) => "; change use-version in ocx.toml and run `ocx lock`".to_owned(),
            None => String::new(),
        }
    }
}

/// The `--offline` or `--frozen` that forbids fetching a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ceiling {
    Offline,
    Frozen,
}

impl fmt::Display for Ceiling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offline => f.write_str("is not installed and --offline forbids the download"),
            Self::Frozen => f.write_str("is not in the local index and --frozen forbids looking it up"),
        }
    }
}

/// `OCX <version>`, or the installed OCX, whose version is not known.
fn named(version: &Option<String>) -> String {
    version
        .as_ref()
        .map_or_else(|| "the installed OCX".to_owned(), |version| format!("OCX {version}"))
}

/// What went wrong with a chosen OCX version.
///
/// A `version` field holds the version number when it is known, else the text of the choice.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum UseVersionErrorKind {
    #[error("{digest} is the manifest of one platform; name the digest of the image index instead")]
    #[exit(
        DataError,
        slug = "use_version_single_platform",
        summary = "An OCX version was named by the digest of one platform, not of the image index"
    )]
    SinglePlatform { digest: Digest },

    /// `locked` is `[self] version`, `found` what the record or the program answers.
    #[error(
        "ocx.lock says OCX {locked}, but its digest is OCX {found}; remove the [self] table from ocx.lock and run `ocx lock`"
    )]
    #[exit(
        DataError,
        slug = "use_version_mismatch",
        summary = "The version ocx.lock records differs from what that OCX reports"
    )]
    Mismatch { locked: String, found: String },

    /// Deleted, damaged, not executable, too slow, or no usable answer to the version query.
    #[error(
        "cannot start {} at {}: {reason}",
        named(version),
        program.display()
    )]
    #[exit(
        IoError,
        slug = "use_version_start_failed",
        summary = "The chosen OCX version cannot be started"
    )]
    StartFailed {
        version: Option<String>,
        program: PathBuf,
        reason: String,
    },

    /// Below the first version that can be handed to; a project choice only.
    #[error("OCX {version} is older than 0.7.0; set use-version to 0.7.0 or newer and run `ocx lock`")]
    #[exit(
        ConfigError,
        slug = "use_version_too_old",
        summary = "A project names an OCX version older than 0.7.0"
    )]
    TooOld { version: String },

    /// The depth limit is reached, or the depth cannot be read.
    #[error(
        "too many OCX processes started one another, the last step from OCX {previous} to {}",
        named(version)
    )]
    #[exit(
        ConfigError,
        slug = "use_version_loop",
        summary = "OCX versions started one another past the depth limit"
    )]
    Loop { previous: String, version: Option<String> },

    /// The digest is not one of `ocx.sh/ocx/cli`.
    #[error(
        "OCX {version} is not a published version of ocx.sh/ocx/cli{}",
        Remedy::advice(remedy)
    )]
    #[exit(
        NotFound,
        slug = "use_version_not_found",
        summary = "Nothing proves that the digest is a version of ocx.sh/ocx/cli"
    )]
    NotFound { version: String, remedy: Option<Remedy> },

    /// No configured index source for `ocx.sh`, so nothing can prove the digest.
    #[error("cannot prove that {version} is a version of ocx.sh/ocx/cli: {reason}")]
    #[exit(
        NotFound,
        slug = "use_version_not_found",
        summary = "Nothing proves that the digest is a version of ocx.sh/ocx/cli"
    )]
    NotProvable { version: String, reason: String },

    #[error("OCX {version} {blocked_by}")]
    #[exit(
        PolicyBlocked,
        slug = "use_version_not_installed",
        summary = "The chosen OCX version is not installed and may not be fetched"
    )]
    NotInstalled { version: String, blocked_by: Ceiling },

    /// An unknown tag, a refused publisher, no build for this platform, or any other package failure.
    #[error(transparent)]
    #[exit(delegate)]
    Package(Box<crate::Error>),
}

/// What a choice names; nothing about it is proven.
struct Named {
    digest: Digest,
    /// Set for a tag choice only: the publisher check is asked with it, and its row is saved.
    tag: Option<String>,
    /// The choice as written, for messages.
    version: String,
}

/// The two proofs that a digest is an OCX. Nothing outside this module makes a [`origin::ProvenOcx`].
mod origin {
    use ocx_index::{Index, IndexRoot, OcxIndex};
    use ocx_oci::Digest;
    use ocx_oci::client::ReadAddressing;

    use super::{Named, UseVersionError};

    /// The document of the OCX repository, read from a configured index source for this call.
    pub(super) struct PublishedRoot<'a> {
        source: &'a OcxIndex,
        bytes: Vec<u8>,
        root: IndexRoot,
    }

    /// A digest of the OCX repository; reading, installing and saving take this and no bare digest.
    pub(super) struct ProvenOcx {
        digest: Digest,
        tag: Option<String>,
        source: OcxIndex,
        root: Vec<u8>,
        declares_publishers: bool,
    }

    impl ProvenOcx {
        pub(super) fn digest(&self) -> &Digest {
            &self.digest
        }

        pub(super) fn tag(&self) -> Option<&str> {
            self.tag.as_deref()
        }

        /// Whether the document the proof rests on lists publishers.
        pub(super) fn declares_publishers(&self) -> bool {
            self.declares_publishers
        }

        /// The source and the document the proof rests on.
        pub(super) fn published(&self) -> (&OcxIndex, &[u8]) {
            (&self.source, &self.root)
        }
    }

    impl<'a> PublishedRoot<'a> {
        /// Asks `source` again, past its cache; `None` when it does not list the repository.
        pub(super) async fn fetch(source: &'a OcxIndex) -> Result<Option<Self>, UseVersionError> {
            let document = Index::from_source(source.clone())
                .revalidate_root_document(&ocx_oci::ocx_cli_identifier())
                .await?;
            Ok(document.map(|(bytes, root)| Self { source, bytes, root }))
        }

        /// A tag row of the document has the digest as its content.
        pub(super) fn by_tag_row(&self, named: &Named) -> Option<ProvenOcx> {
            self.root
                .tags
                .values()
                .any(|row| row.content == named.digest)
                .then(|| self.proven(named))
        }

        /// The registry itself holds the digest in the repository the document names.
        ///
        /// Never a mirror, and never a client whose overlay answers from files on this machine.
        pub(super) async fn by_registry(&self, named: &Named) -> Result<Option<ProvenOcx>, UseVersionError> {
            let client = self.source.client();
            if client.blob_overlay_mode().is_some() {
                return Ok(None);
            }
            let repository = self.source.guard_repository_pointer(&self.root).await?;
            let answer = client
                .probe_manifest_digest_addressed(
                    &repository.clone_with_digest(named.digest.clone()),
                    ReadAddressing::Canonical,
                )
                .await
                .map_err(crate::Error::OciClient)?;
            // The probe answers what the registry said, which need not be what was asked.
            Ok((answer.as_ref() == Some(&named.digest)).then(|| self.proven(named)))
        }

        fn proven(&self, named: &Named) -> ProvenOcx {
            ProvenOcx {
                digest: named.digest.clone(),
                tag: named.tag.clone(),
                source: self.source.clone(),
                root: self.bytes.clone(),
                declares_publishers: self.root.publishers.is_some(),
            }
        }
    }
}

/// The fast path: the version of `digest` from its record, when its package is complete.
///
/// `locked` is `[self] version`, given for a project choice only. It answers for a digest; a tag choice
/// also needs its row and the publisher check, which [`PackageManager::ensure_ocx`] asks for.
///
/// # Errors
///
/// For a project choice, a `locked` below 0.7.0 or a record that differs from it; a complete package
/// whose program is not a file inside it.
pub fn known_ocx(
    files: &FileStructure,
    digest: &Digest,
    locked: Option<&str>,
) -> Result<Option<SelectedOcx>, UseVersionError> {
    if let Some(locked) = locked {
        refuse_too_old(locked)?;
    }
    let platform = Platform::host_or_any().segments().join("-");
    let Some(record) = StateStore::read_ocx_version_record(&files.state.ocx_version_record(digest, &platform)) else {
        return Ok(None);
    };
    // Anyone who can write to the home can write a record: a text no OCX reports is no record.
    if reported_version(&record.version).is_none() {
        return Ok(None);
    }
    check_locked(locked, &record.version)?;
    let leaf = leaf_of(&record.leaf)?;
    let content = files.packages.content(&leaf);
    match program_of(&content) {
        Ok(Some(program)) => Ok(Some(SelectedOcx {
            digest: digest.clone(),
            leaf: record.leaf,
            version: record.version,
            program,
        })),
        Ok(None) => Ok(None),
        Err(error) => Err(start_failed(&record.version, expected_program(&content), &error)),
    }
}

impl PackageManager {
    /// The version `choice` names, proven to be OCX and installed, fetched when it is not there.
    ///
    /// `locked` is `[self] version`, given for a project choice only.
    ///
    /// # Errors
    ///
    /// Any [`UseVersionErrorKind`] except `Loop`; `chosen_by` is left empty.
    pub async fn ensure_ocx(
        &self,
        choice: &OcxVersionSpec,
        lookup: Lookup,
        locked: Option<&str>,
    ) -> Result<SelectedOcx, UseVersionError> {
        if let Some(locked) = locked {
            refuse_too_old(locked)?;
        }
        let mut named = self.find_ocx(choice, lookup).await?;
        // The number ocx.lock names reads better than its digest in every message.
        if let Some(locked) = locked {
            locked.clone_into(&mut named.version);
        }
        let (files, digest, expected) = (
            self.file_structure().clone(),
            named.digest.clone(),
            locked.map(str::to_owned),
        );
        if let Some(known) = blocking(move || known_ocx(&files, &digest, expected.as_deref())).await?
            && self.record_answers(named.tag.as_deref(), &known).await?
        {
            return Ok(known);
        }
        let asked = named.version.clone();
        let proven = self.prove_ocx(named).await?;
        self.fetch_ocx(&asked, proven, locked).await
    }

    /// The image index digest that `choice` names, looked up as [`Self::ensure_ocx`] does and never installed.
    ///
    /// # Errors
    ///
    /// The lookup's: a tag that is unknown, or not here under `--offline` or `--frozen`.
    pub async fn ocx_digest(&self, choice: &OcxVersionSpec, lookup: Lookup) -> Result<Digest, UseVersionError> {
        Ok(self.find_ocx(choice, lookup).await?.digest)
    }

    /// Whether the record may answer a choice by `tag`: a record made for a digest passed no check for a tag, so
    /// the tag's row has to be here and the publisher gate open, as for any package tag.
    async fn record_answers(&self, tag: Option<&str>, known: &SelectedOcx) -> Result<bool, UseVersionError> {
        let Some(tag) = tag else {
            return Ok(true);
        };
        let identifier = ocx_oci::ocx_cli_identifier().clone_with_tag(tag);
        let saved = self
            .index()
            .offline_view()
            .fetch_manifest_digest(&identifier, IndexOperation::Query)
            .await?;
        if saved.as_ref() != Some(&known.digest) {
            return Ok(false);
        }
        let Some(info) = self
            .find_plain(&leaf_of(&known.leaf)?)
            .await
            .map_err(|kind| install_failed(identifier.clone(), kind))?
        else {
            return Ok(false);
        };
        let open = self.origin_gate_open(&identifier, &info, false).await;
        Ok(open.map_err(|kind| install_failed(identifier, kind))?)
    }

    /// Installs a proven OCX, asks it for its version and records the answer.
    async fn fetch_ocx(
        &self,
        asked: &str,
        proven: origin::ProvenOcx,
        locked: Option<&str>,
    ) -> Result<SelectedOcx, UseVersionError> {
        // Writes nothing into the local index: the only row this saves is the tag's, after the publisher check.
        let view = self.read_only_view();
        let checked = publisher::check(&view, &proven).await?;
        // Before the install, whose own check reads the saved list alone and, where signatures are required,
        // refuses without one.
        self.save_ocx_tag(&checked).await?;

        // By the proven digest: a tag would be resolved again, to whatever the local index holds.
        let identifier = ocx_oci::ocx_cli_identifier().clone_with_digest(checked.digest().clone());
        // No candidate and no selection; patch discovery could demand a companion for OCX itself.
        let installed = view
            .install_all(
                vec![identifier],
                Platform::host_or_any(),
                false,
                false,
                Concurrency::default(),
                true,
            )
            .await?;
        let leaf = checked.leaf();
        if installed.iter().any(|info| info.identifier().digest() != leaf.digest()) {
            return Err(UseVersionErrorKind::NotFound {
                version: asked.to_owned(),
                remedy: None,
            }
            .into());
        }

        // A record of this package already holds the answer: only the tag's checks, or the package, were missing.
        let (files, digest, expected) = (
            self.file_structure().clone(),
            checked.digest().clone(),
            locked.map(str::to_owned),
        );
        if let Some(known) = blocking(move || known_ocx(&files, &digest, expected.as_deref())).await?
            && known.leaf == leaf.digest()
        {
            return Ok(known);
        }

        let content = self.file_structure().packages.content(leaf);
        let program = blocking(move || match program_of(&content) {
            Ok(Some(program)) => Ok(program),
            Ok(None) => Err((expected_program(&content), "the package is not there".to_owned())),
            Err(error) => Err((expected_program(&content), error.to_string())),
        })
        .await
        .map_err(|(program, reason)| start_failed(asked, program, &reason))?;
        let version = crate::launch::query_ocx_version(
            &program,
            &self.file_structure().packages.path(leaf),
            exact_start(&program, MarkerState::Installed, None),
            VERSION_QUERY_LIMIT,
        )
        .await
        .map_err(|error| start_failed(asked, program.clone(), &error))?;
        if reported_version(&version).is_none() {
            return Err(start_failed(asked, program, &"it gave no version"));
        }

        let record = self
            .file_structure()
            .state
            .ocx_version_record(checked.digest(), &Platform::host_or_any().segments().join("-"));
        let (recorded_leaf, recorded_version) = (leaf.digest(), version.clone());
        // A cache: the version is proven and has answered, so a home that cannot be written to still runs it.
        if let Err(error) =
            blocking(move || StateStore::write_ocx_version_record(&record, &recorded_leaf, &recorded_version)).await
        {
            log::warn!("cannot record OCX {version}: {error}");
        }
        check_locked(locked, &version)?;
        Ok(SelectedOcx {
            digest: checked.digest().clone(),
            leaf: leaf.digest(),
            version,
            program,
        })
    }

    /// The digest `choice` names. A tag is read from the local index or the configured source, never from
    /// a registry, and a digest is taken as it stands without reading anything.
    async fn find_ocx(&self, choice: &OcxVersionSpec, lookup: Lookup) -> Result<Named, UseVersionError> {
        let version = choice.to_string();
        let tag = match choice {
            OcxVersionSpec::Digest(digest) | OcxVersionSpec::TagAndDigest { digest, .. } => {
                return Ok(Named {
                    digest: digest.clone(),
                    tag: None,
                    version,
                });
            }
            OcxVersionSpec::Tag(tag) => tag,
        };
        let identifier = ocx_oci::ocx_cli_identifier().clone_with_tag(tag);
        let found = |digest| Named {
            digest,
            tag: Some(tag.clone()),
            version: version.clone(),
        };
        let ceiling = if self.is_offline() {
            Some(Ceiling::Offline)
        } else {
            self.index_sources.frozen.then_some(Ceiling::Frozen)
        };
        if ceiling.is_some() || (lookup == Lookup::Ordinary && !self.index().serves_tags_live()) {
            let local = self
                .index()
                .offline_view()
                .fetch_manifest_digest(&identifier, IndexOperation::Query)
                .await?;
            if let Some(digest) = local {
                return Ok(found(digest));
            }
        }
        if let Some(blocked_by) = ceiling {
            return Err(UseVersionErrorKind::NotInstalled { version, blocked_by }.into());
        }
        // The source itself: the chain would ask the registry when no source is configured.
        let source = Index::from_source(self.ocx_index_source(&version)?.clone());
        if lookup == Lookup::Live {
            source.revalidate_root_document(&identifier).await?;
        }
        match source.fetch_manifest_digest(&identifier, IndexOperation::Query).await? {
            Some(digest) => Ok(found(digest)),
            None => {
                let unknown = ProjectErrorKind::TagNotFound {
                    identifier: Box::new(identifier),
                };
                let unknown = ocx_project::Error::Project(Box::new(ProjectError::new(PathBuf::new(), unknown)));
                Err(crate::Error::Project(unknown).into())
            }
        }
    }

    /// Proves that `named` is an OCX, then refuses the digest of one platform. Nothing reads by the digest
    /// before the proof: such a read is answered by the store first, whatever repository it came from.
    async fn prove_ocx(&self, named: Named) -> Result<origin::ProvenOcx, UseVersionError> {
        if self.is_offline() {
            return Err(UseVersionErrorKind::NotInstalled {
                version: named.version,
                blocked_by: Ceiling::Offline,
            }
            .into());
        }
        let source = self.ocx_index_source(&named.version)?;
        let proven = match origin::PublishedRoot::fetch(source).await? {
            None => None,
            Some(root) => match root.by_tag_row(&named) {
                Some(proven) => Some(proven),
                None => root.by_registry(&named).await?,
            },
        };
        let not_found = || UseVersionErrorKind::NotFound {
            version: named.version.clone(),
            remedy: None,
        };
        let Some(proven) = proven else {
            return Err(not_found().into());
        };
        let pinned = ocx_oci::ocx_cli_identifier().clone_with_digest(proven.digest().clone());
        let fetched = match self
            .index()
            .read_only_view()
            .fetch_manifest(&pinned, IndexOperation::Resolve)
            .await
        {
            // The document still lists a digest the registry no longer has: the chain reports that as unlisted.
            Err(error) if is_unlisted(&error) => None,
            other => other?,
        };
        match fetched {
            Some((_, ocx_oci::Manifest::ImageIndex(_))) => Ok(proven),
            Some((digest, ocx_oci::Manifest::Image(_))) => Err(UseVersionErrorKind::SinglePlatform { digest }.into()),
            None => Err(not_found().into()),
        }
    }

    /// Saves the row of a tag choice, as for any package tag.
    async fn save_ocx_tag(&self, checked: &publisher::Checked<'_>) -> Result<(), UseVersionError> {
        let proven = checked.proven();
        let Some(tag) = proven.tag().filter(|_| !self.index_sources.frozen) else {
            return Ok(());
        };
        let identifier = ocx_oci::ocx_cli_identifier().clone_with_tag(tag);
        // Saving asks the source for the tag again, which refuses a row it has withdrawn since: a row that is
        // already here needs nothing.
        let saved = self
            .index()
            .offline_view()
            .fetch_manifest_digest(&identifier, IndexOperation::Query)
            .await?;
        if saved.as_ref() == Some(proven.digest()) {
            return Ok(());
        }
        let (source, root) = proven.published();
        LocalIndex::new(LocalConfig {
            index_store: self.effective_index_store(),
        })
        .save_published_tag(&identifier, &Index::from_source(source.clone()), root, proven.digest())
        .await?;
        Ok(())
    }

    /// The configured index source of the OCX repository; without one nothing can be proven.
    fn ocx_index_source(&self, version: &str) -> Result<&OcxIndex, UseVersionError> {
        let registry = ocx_oci::ocx_cli_identifier();
        let registry = registry.registry();
        let sources = &self.index_sources;
        sources
            .sources
            .iter()
            .find(|source| source.serves_registry(registry))
            .ok_or_else(|| {
                let reason = sources.ocx_sh_removed_by.as_ref().map_or_else(
                    || format!("no package index is configured for {registry}"),
                    |entry| format!("{entry} leaves {registry} without a package index"),
                );
                UseVersionErrorKind::NotProvable {
                    version: version.to_owned(),
                    reason,
                }
                .into()
            })
    }
}

/// The publisher check of a proven OCX. Only [`publisher::check`] makes a [`publisher::Checked`], so nothing
/// saves a tag row for a version the check has not passed.
mod publisher {
    use ocx_index::DeclaredPublishers;
    use ocx_oci::{Digest, PinnedPackageRef, Platform};

    use super::{UseVersionError, UseVersionErrorKind, origin};
    use crate::PackageManager;

    pub(super) struct Checked<'a> {
        proven: &'a origin::ProvenOcx,
        leaf: PinnedPackageRef,
    }

    impl<'a> Checked<'a> {
        /// A save test needs no package to resolve.
        #[cfg(test)]
        pub(super) fn passed(proven: &'a origin::ProvenOcx) -> Self {
            let leaf = super::leaf_of(proven.digest()).expect("a pinned name");
            Self { proven, leaf }
        }

        pub(super) fn proven(&self) -> &origin::ProvenOcx {
            self.proven
        }

        pub(super) fn digest(&self) -> &Digest {
            self.proven.digest()
        }

        /// The manifest of this platform that passed the check.
        pub(super) fn leaf(&self) -> &PinnedPackageRef {
            &self.leaf
        }
    }

    /// Resolves the proven digest to this platform and runs the publisher check on it, asked with the tag
    /// for a tag choice: a request by digest reads only the saved publisher list.
    pub(super) async fn check<'a>(
        manager: &PackageManager,
        proven: &'a origin::ProvenOcx,
    ) -> Result<Checked<'a>, UseVersionError> {
        let repository = ocx_oci::ocx_cli_identifier();
        let pinned = repository.clone_with_digest(proven.digest().clone());
        let refused = |kind| super::install_failed(pinned.clone(), kind);
        let leaf = manager
            .resolve(&pinned, Platform::host_or_any())
            .await
            .map_err(refused)?
            .pinned;
        let requested = match proven.tag() {
            None => pinned.clone(),
            Some(tag) => {
                let tagged = repository.clone_with_tag(tag);
                // A chain that does not see the list the proof's document declares would skip the check.
                if proven.declares_publishers()
                    && manager.index().declared_publishers(&tagged).await? == DeclaredPublishers::Undeclared
                {
                    return Err(UseVersionErrorKind::NotProvable {
                        version: tag.to_owned(),
                        reason: "the publisher list of its index document cannot be read".to_owned(),
                    }
                    .into());
                }
                tagged
            }
        };
        manager
            .maybe_auto_verify_requested(leaf.as_identifier(), &requested)
            .await
            .map_err(refused)?;
        Ok(Checked { proven, leaf })
    }
}

fn install_failed(identifier: ocx_oci::PackageRef, kind: PackageErrorKind) -> crate::Error {
    crate::Error::InstallFailed(vec![PackageError::new(identifier, kind)])
}

/// The pinned name of one platform's OCX package.
fn leaf_of(digest: &Digest) -> Result<PinnedPackageRef, UseVersionError> {
    PinnedPackageRef::try_from(ocx_oci::ocx_cli_identifier().clone_with_digest(digest.clone()))
        .map_err(|error| crate::Error::from(error).into())
}

/// Where the program of the package content `content` belongs, as an absolute path.
fn expected_program(content: &Path) -> PathBuf {
    let program = content.join("bin").join(PROGRAM);
    // Fails only without a working directory, where the path as given is the best there is.
    std::path::absolute(&program).unwrap_or(program)
}

/// The program of the package content `content`: `None` when the package is not there, an error when it has
/// no file of its own to start. Blocking.
pub(super) fn program_of(content: &Path) -> std::io::Result<Option<PathBuf>> {
    let program = expected_program(content);
    let target = match dunce::canonicalize(&program) {
        Ok(target) => target,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !content.try_exists()? => return Ok(None),
        Err(error) => return Err(error),
    };
    // Extraction checks a link within its layer, and assembly can move it: never start a target outside.
    if !target.starts_with(dunce::canonicalize(content)?) || !target.is_file() {
        return Err(std::io::Error::other("it is not a file inside the package"));
    }
    Ok(Some(program))
}

/// The three numbers of a version as `ocx version` reports one, or `None` for any other text.
pub(crate) fn reported_version(text: &str) -> Option<(u32, u32, u32)> {
    // Read as a tag: the version grammar of packages knows fewer pre-release forms than a release may have.
    let spec: OcxVersionSpec = text.parse().ok()?;
    let exact = spec.exact_version().filter(|_| spec.digest().is_none())?;
    let mut numbers = exact
        .split(['-', '+'])
        .next()?
        .split('.')
        .map(|number| number.parse().ok());
    Some((numbers.next()??, numbers.next()??, numbers.next()??))
}

/// Whether the index answered that it does not list the reference, inside a shared source walk or not.
fn is_unlisted(error: &ocx_index::error::Error) -> bool {
    use ocx_index::error::Error;
    match error {
        Error::NotInIndex { .. } => true,
        Error::SourceWalkFailed(shared) => is_unlisted(shared.as_error()),
        _ => false,
    }
}

/// The lower limit of a version a project chose, on the three numbers alone, so that every 0.7.0 canary passes.
///
/// # Errors
///
/// [`UseVersionErrorKind::TooOld`] for a version below 0.7.0 or a text that is no version.
pub fn refuse_too_old(version: &str) -> Result<(), UseVersionError> {
    if reported_version(version).is_some_and(|numbers| numbers >= FIRST_HANDOVER) {
        return Ok(());
    }
    Err(UseVersionErrorKind::TooOld {
        version: version.to_owned(),
    }
    .into())
}

/// `[self] version`, which already passed the lower limit, against what a record or the program says.
fn check_locked(locked: Option<&str>, found: &str) -> Result<(), UseVersionError> {
    let Some(locked) = locked else {
        return Ok(());
    };
    if locked == found {
        return Ok(());
    }
    Err(UseVersionErrorKind::Mismatch {
        locked: locked.to_owned(),
        found: found.to_owned(),
    }
    .into())
}

fn start_failed(version: &str, program: PathBuf, reason: &dyn fmt::Display) -> UseVersionError {
    UseVersionErrorKind::StartFailed {
        version: Some(version.to_owned()),
        program,
        reason: reason.to_string(),
    }
    .into()
}

/// File system work off the runtime.
pub(super) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(value) => value,
        // Nothing cancels this task, so the only failure is its own panic.
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use ocx_index::{ChainMode, Index, IndexFetch, IndexStore, IndexTransport, LocalConfig, LocalIndex, OcxIndex};
    use ocx_oci::client::test_transport::{StubTransportData, mirrored_stub_client, stub_client};
    use ocx_oci::{Digest, OcxVersionSpec};

    use super::*;
    use crate::PackageManager;

    const INDEX: &str = "https://idx.test";
    const REGISTRY_HOST: &str = "127.0.0.1:5999";
    const REPOSITORY: &str = "127.0.0.1:5999/ocx-sh/ocx";

    #[test]
    fn the_lower_limit_reads_three_numbers_of_any_release() {
        for allowed in [
            "0.7.0",
            "0.7.0-canary+20261224155959",
            "1.0.0-rc.1",
            "1.0.0-beta-2",
            "1.0.0-rc.1+20270101",
        ] {
            assert!(refuse_too_old(allowed).is_ok(), "{allowed}");
        }
        let with_digest = format!("1.0.0@sha256:{}", "a".repeat(64));
        for refused in ["0.6.8", "0.6.8-rc.1", "1.0", "1.0.x", "latest", "", &with_digest] {
            assert!(refuse_too_old(refused).is_err(), "{refused}");
        }
    }

    /// The flag beats the variable, so each choice has its own way out, and it is named once.
    #[test]
    fn a_version_that_stops_the_command_names_the_way_out_of_its_choice() {
        let kinds = || {
            [
                UseVersionErrorKind::NotInstalled {
                    version: "0.9.1".to_owned(),
                    blocked_by: Ceiling::Offline,
                },
                UseVersionErrorKind::TooOld {
                    version: "0.6.8".to_owned(),
                },
                UseVersionErrorKind::StartFailed {
                    version: Some("0.9.1".to_owned()),
                    program: PathBuf::from("/ocx"),
                    reason: "damaged".to_owned(),
                },
                UseVersionErrorKind::Loop {
                    previous: "0.9.1".to_owned(),
                    version: Some("0.9.2".to_owned()),
                },
            ]
        };
        let named = |error: &UseVersionError| {
            let text = error.to_string();
            ["OCX_USE_VERSION=none", "--use-version none"].map(|way_out| text.matches(way_out).count())
        };
        for (source, expected) in [
            (ChoiceSource::Flag, [0, 1]),
            (ChoiceSource::Variable, [1, 0]),
            (ChoiceSource::File("/work/ocx.lock".into()), [1, 0]),
        ] {
            for kind in kinds() {
                let error = UseVersionError::from(kind).stops_the_command(source.clone());
                assert_eq!(named(&error), expected, "{error}");
            }
        }
        // A command that resolves the key itself does so in the installed OCX too.
        for kind in kinds() {
            let error = UseVersionError::from(kind).chosen_by(ChoiceSource::File("/work/ocx.toml".into()));
            assert_eq!(named(&error), [0, 0], "{error}");
        }
    }

    /// A configured index served from memory.
    #[derive(Clone, Default)]
    struct Documents {
        served: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        asked: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl IndexTransport for Documents {
        async fn get(&self, url: &str) -> Result<IndexFetch, ocx_index::error::Error> {
            self.asked.lock().expect("asked").push(url.to_owned());
            Ok(match self.served.lock().expect("served").get(url) {
                Some(bytes) => IndexFetch::Found { bytes: bytes.clone() },
                None => IndexFetch::NotFound,
            })
        }

        fn box_clone(&self) -> Box<dyn IndexTransport> {
            Box::new(self.clone())
        }
    }

    impl Documents {
        fn put(&self, path: &str, bytes: impl Into<Vec<u8>>) {
            self.served
                .lock()
                .expect("served")
                .insert(format!("{INDEX}{path}"), bytes.into());
        }

        /// Lists `tags` with `publisher` as the only declared one.
        fn publish(&self, tags: &[(&str, &Digest)], publisher: Option<&str>) {
            self.publish_listing(tags, publisher.map(serde_json::Value::from));
        }

        /// Lists `tags` with one declared publisher, a key that signed none of them.
        fn publish_by_key(&self, tags: &[(&str, &Digest)]) {
            let key = include_str!("../../../../test/tests/fixtures/golden/keys/cosign.pub");
            self.publish_listing(tags, Some(serde_json::json!({ "kind": "key", "key_pem": key })));
        }

        fn publish_listing(&self, tags: &[(&str, &Digest)], publisher: Option<serde_json::Value>) {
            let tags: serde_json::Map<String, serde_json::Value> = tags
                .iter()
                .map(|(tag, digest)| ((*tag).to_owned(), serde_json::json!({ "content": digest.to_string() })))
                .collect();
            let mut root = serde_json::json!({ "repository": format!("oci://{REPOSITORY}"), "tags": tags });
            if let Some(publisher) = publisher {
                root["publishers"] = serde_json::json!([publisher]);
            }
            self.put("/p/ocx/cli.json", serde_json::to_vec(&root).expect("root"));
        }

        /// The image index of one OCX release, served by the index and not yet held by any registry.
        fn release(&self, seed: char) -> Release {
            let leaf = format!("sha256:{}", seed.to_string().repeat(64));
            let bytes = serde_json::to_vec(&serde_json::json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.oci.image.index.v1+json",
                "manifests": [{
                    "mediaType": "application/vnd.oci.image.manifest.v1+json",
                    "digest": leaf,
                    "size": 1,
                    "platform": { "os": "linux", "architecture": "amd64" },
                }],
            }))
            .expect("image index");
            let digest = ocx_oci::Algorithm::Sha256.hash(&bytes);
            self.put(&format!("/p/ocx/cli/o/sha256/{}.json", digest.hex()), bytes.clone());
            Release { digest, bytes }
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().expect("asked").clone()
        }

        fn source(&self, namespace: &str, client: ocx_oci::Client, trusted: &[&str]) -> OcxIndex {
            OcxIndex::new(ocx_index::OcxIndexConfig {
                transport: Box::new(self.clone()),
                base_url: INDEX.to_owned(),
                namespace: namespace.to_owned(),
                client,
                allow_yanked: false,
                trusted_hosts: trusted.iter().map(ToString::to_string).collect(),
                insecure_hosts: Vec::new(),
                proxy_rules: ocx_oci::ssrf::ProxyRules::direct(),
            })
        }

        /// The configured `ocx.sh` index, asking `registry`.
        fn configured(&self, registry: &StubTransportData) -> OcxIndex {
            self.source("ocx.sh", stub_client(registry), &["127.0.0.1"])
        }
    }

    struct Release {
        digest: Digest,
        bytes: Vec<u8>,
    }

    impl Release {
        /// The registry holds this release in the repository the document names.
        fn pushed(self, registry: &StubTransportData) -> Digest {
            hold(
                registry,
                &format!("{REPOSITORY}@{}", self.digest),
                &self.digest,
                &self.bytes,
            );
            self.digest
        }
    }

    /// The registry holds `bytes` under `reference`, and answers its digest.
    fn hold(registry: &StubTransportData, reference: &str, digest: &Digest, bytes: &[u8]) {
        registry
            .write()
            .manifests
            .insert(reference.to_owned(), (bytes.to_vec(), digest.to_string()));
    }

    fn manager(home: &Path, source: Option<OcxIndex>, mode: ChainMode, frozen: bool) -> PackageManager {
        let file_structure = FileStructure::with_root(home.to_path_buf());
        let local = LocalIndex::new(LocalConfig {
            index_store: IndexStore::machine_local(&file_structure),
        });
        let chained = source.iter().cloned().map(Index::from_source).collect();
        let index = Index::from_chained(local, chained, mode);
        let client = stub_client(&StubTransportData::new());
        PackageManager::new(file_structure, index, Some(client), "ocx.sh").with_index_sources(IndexSources {
            sources: source.into_iter().collect(),
            ocx_sh_removed_by: None,
            frozen,
        })
    }

    fn by_digest(digest: &Digest) -> OcxVersionSpec {
        OcxVersionSpec::Digest(digest.clone())
    }

    fn by_tag(tag: &str) -> OcxVersionSpec {
        OcxVersionSpec::Tag(tag.to_owned())
    }

    fn tagged(tag: &str) -> ocx_oci::PackageRef {
        ocx_oci::ocx_cli_identifier().clone_with_tag(tag)
    }

    async fn prove(
        manager: &PackageManager,
        choice: &OcxVersionSpec,
        lookup: Lookup,
    ) -> Result<origin::ProvenOcx, UseVersionError> {
        let named = manager.find_ocx(choice, lookup).await?;
        manager.prove_ocx(named).await
    }

    async fn refusal(manager: &PackageManager, choice: &OcxVersionSpec) -> UseVersionErrorKind {
        match prove(manager, choice, Lookup::Ordinary).await {
            Ok(proven) => panic!("{} was accepted as proven", proven.digest()),
            Err(error) => error.kind,
        }
    }

    async fn local_tag(manager: &PackageManager, tag: &str) -> Option<Digest> {
        manager
            .index()
            .offline_view()
            .fetch_manifest_digest(&tagged(tag), IndexOperation::Query)
            .await
            .expect("local read")
    }

    /// The saved root document of the OCX repository.
    fn saved_root(home: &Path) -> Vec<u8> {
        fn find(dir: &Path) -> Option<PathBuf> {
            std::fs::read_dir(dir)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .find_map(|path| {
                    if path.is_dir() {
                        find(&path)
                    } else {
                        path.ends_with("ocx/cli.json").then_some(path)
                    }
                })
        }
        std::fs::read(find(home).expect("a saved root")).expect("saved root")
    }

    #[tokio::test]
    async fn without_a_configured_source_nothing_is_asked() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = documents.release('a').digest;
        documents.publish(&[("1.0.0", &digest)], None);
        let other = documents.source("other.test", stub_client(&registry), &[]);
        let manager = manager(home.path(), None, ChainMode::Default, false).with_index_sources(IndexSources {
            sources: vec![other],
            ocx_sh_removed_by: Some("[mirrors] index".to_owned()),
            frozen: false,
        });

        for choice in [by_digest(&digest), by_tag("1.0.0")] {
            match refusal(&manager, &choice).await {
                UseVersionErrorKind::NotProvable { reason, .. } => {
                    assert_eq!(reason, "[mirrors] index leaves ocx.sh without a package index");
                }
                other => panic!("expected a refusal that names what removed the index, got {other:?}"),
            }
        }
        assert_eq!(documents.asked(), Vec::<String>::new());
        assert_eq!(registry.read().calls, Vec::<String>::new());
    }

    #[tokio::test]
    async fn the_document_is_fetched_again_for_the_proof() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = documents.release('a').pushed(&registry);
        documents.publish(&[("1.0.0", &digest)], None);
        let manager = manager(
            home.path(),
            Some(documents.configured(&registry)),
            ChainMode::Default,
            false,
        );
        prove(&manager, &by_digest(&digest), Lookup::Ordinary)
            .await
            .expect("published");

        documents.publish(&[], None);
        registry.write().manifests.clear();

        assert!(matches!(
            refusal(&manager, &by_digest(&digest)).await,
            UseVersionErrorKind::NotFound { .. }
        ));
    }

    #[tokio::test]
    async fn nothing_is_read_by_digest_before_the_proof() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        // Listed by no tag and held by no registry.
        let digest = documents.release('a').digest;
        documents.publish(&[], None);
        let manager = manager(
            home.path(),
            Some(documents.configured(&registry)),
            ChainMode::Default,
            false,
        );

        assert!(matches!(
            refusal(&manager, &by_digest(&digest)).await,
            UseVersionErrorKind::NotFound { .. }
        ));
        let by_digest_requests: Vec<String> = documents
            .asked()
            .into_iter()
            .filter(|url| url.contains("/o/"))
            .collect();
        assert_eq!(by_digest_requests, Vec::<String>::new());
        assert_eq!(registry.read().manifest_reads, Vec::<String>::new());
    }

    #[tokio::test]
    async fn only_the_registry_answer_for_that_repository_and_digest_is_a_proof() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let release = documents.release('a');
        let digest = release.digest.clone();
        documents.publish(&[], None);
        let choice = by_digest(&digest);
        let with = |client: ocx_oci::Client, trusted: &[&str]| {
            let source = documents.source("ocx.sh", client, trusted);
            manager(home.path(), Some(source), ChainMode::Default, false)
        };
        let not_found = |kind: UseVersionErrorKind| {
            assert!(matches!(kind, UseVersionErrorKind::NotFound { .. }), "got {kind:?}");
        };

        // Held by a sibling repository only.
        hold(
            &registry,
            &format!("{REGISTRY_HOST}/ocx-sh/other@{digest}"),
            &digest,
            &release.bytes,
        );
        not_found(refusal(&with(stub_client(&registry), &["127.0.0.1"]), &choice).await);

        release.pushed(&registry);
        let proven = prove(&with(stub_client(&registry), &["127.0.0.1"]), &choice, Lookup::Ordinary).await;
        assert_eq!(proven.expect("held by the repository").digest(), &digest);

        // The same registry behind an overlay, which answers from directories on this machine.
        let overlay = stub_client(&registry).with_blob_overlay(
            ocx_oci::client::OverlayMode::Live,
            home.path().join("blobs"),
            Arc::default(),
            "ocx.sh",
            Vec::new(),
        );
        not_found(refusal(&with(overlay, &["127.0.0.1"]), &choice).await);

        // A repository address the check refuses is never dialed.
        let calls = registry.read().calls.len();
        let refused = refusal(&with(stub_client(&registry), &[]), &choice).await;
        assert!(matches!(refused, UseVersionErrorKind::Package(_)), "got {refused:?}");
        assert_eq!(registry.read().calls.len(), calls);

        registry.write().digest = Some(format!("sha256:{}", "f".repeat(64)));
        not_found(refusal(&with(stub_client(&registry), &["127.0.0.1"]), &choice).await);
    }

    #[tokio::test]
    async fn a_local_copy_of_the_index_is_no_proof() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = documents.release('a').pushed(&registry);
        documents.publish(&[("1.0.0", &digest)], None);
        let manager = manager(
            home.path(),
            Some(documents.configured(&registry)),
            ChainMode::Default,
            false,
        );
        let proven = prove(&manager, &by_tag("1.0.0"), Lookup::Ordinary)
            .await
            .expect("published");
        save(&manager, &proven).await.expect("saved");
        assert_eq!(local_tag(&manager, "1.0.0").await, Some(digest.clone()));

        documents.publish(&[], None);
        registry.write().manifests.clear();

        for choice in [by_tag("1.0.0"), by_digest(&digest)] {
            assert!(matches!(
                refusal(&manager, &choice).await,
                UseVersionErrorKind::NotFound { .. }
            ));
        }
    }

    #[tokio::test]
    async fn a_saved_publisher_list_is_never_replaced_and_only_the_chosen_tag_is_saved() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let first = documents.release('a').pushed(&registry);
        let second = documents.release('b').pushed(&registry);
        documents.publish(&[("1.0.0", &first)], Some("alice"));
        // One manager per run: a source keeps the documents it read.
        let run = || {
            manager(
                home.path(),
                Some(documents.configured(&registry)),
                ChainMode::Default,
                false,
            )
        };
        let first_run = run();

        // Nothing saved yet: the fetched list counts.
        let proven = prove(&first_run, &by_tag("1.0.0"), Lookup::Ordinary)
            .await
            .expect("published");
        assert_eq!(local_tag(&first_run, "1.0.0").await, None, "a proof saves nothing");
        assert_eq!(
            first_run
                .index()
                .declared_publishers(&tagged("1.0.0"))
                .await
                .expect("list"),
            ocx_index::DeclaredPublishers::Declared(serde_json::json!(["alice"]))
        );
        save(&first_run, &proven).await.expect("saved");

        // A publisher is added: the check uses the shared entry, and the saved list stays.
        documents.publish(&[("2.0.0", &second), ("3.0.0", &second)], Some("alice"));
        let mut root: serde_json::Value =
            serde_json::from_slice(&documents.served.lock().expect("served")[&format!("{INDEX}/p/ocx/cli.json")])
                .expect("root");
        root["publishers"] = serde_json::json!(["alice", "bob"]);
        documents.put("/p/ocx/cli.json", serde_json::to_vec(&root).expect("root"));
        let second_run = run();
        let proven = prove(&second_run, &by_tag("2.0.0"), Lookup::Ordinary)
            .await
            .expect("published");
        save(&second_run, &proven).await.expect("saved");
        assert_eq!(local_tag(&second_run, "2.0.0").await, Some(second.clone()));
        assert_eq!(
            local_tag(&second_run, "3.0.0").await,
            None,
            "a sibling tag is not saved"
        );
        assert_eq!(
            second_run
                .index()
                .committed_publishers(&tagged("2.0.0"))
                .await
                .expect("list"),
            ocx_index::DeclaredPublishers::Declared(serde_json::json!(["alice"]))
        );

        // The list is swapped: nothing is shared, so the check refuses, and the saved list stays.
        documents.publish(&[("2.0.0", &second)], Some("mallory"));
        let third_run = run();
        prove(&third_run, &by_tag("2.0.0"), Lookup::Ordinary)
            .await
            .expect("published");
        assert_eq!(
            third_run
                .index()
                .declared_publishers(&tagged("2.0.0"))
                .await
                .expect("list"),
            ocx_index::DeclaredPublishers::Diverged
        );
        assert_eq!(
            third_run
                .index()
                .committed_publishers(&tagged("2.0.0"))
                .await
                .expect("list"),
            ocx_index::DeclaredPublishers::Declared(serde_json::json!(["alice"]))
        );
    }

    #[tokio::test]
    async fn a_locked_digest_and_a_frozen_run_save_nothing() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = documents.release('a').pushed(&registry);
        documents.publish(&[("1.0.0", &digest)], None);
        let source = documents.configured(&registry);
        let ordinary = manager(home.path(), Some(source.clone()), ChainMode::Default, false);
        let proven = prove(&ordinary, &by_tag("1.0.0"), Lookup::Ordinary)
            .await
            .expect("published");
        save(&ordinary, &proven).await.expect("saved");
        let saved = saved_root(home.path());

        // The served row gained a field, which a save would copy.
        documents.put(
            "/p/ocx/cli.json",
            serde_json::to_vec(&serde_json::json!({
                "repository": format!("oci://{REPOSITORY}"),
                "tags": { "1.0.0": { "content": digest.to_string(), "observed": "2026-01-01T00:00:00Z" } },
            }))
            .expect("root"),
        );
        let locked = prove(&ordinary, &by_digest(&digest), Lookup::Ordinary)
            .await
            .expect("published");
        save(&ordinary, &locked).await.expect("nothing to save");
        assert_eq!(saved_root(home.path()), saved);

        let frozen = manager(home.path(), Some(source), ChainMode::Frozen, true);
        let proven = prove(&frozen, &by_tag("1.0.0"), Lookup::Live)
            .await
            .expect("a known tag");
        save(&frozen, &proven).await.expect("frozen saves nothing");
        assert_eq!(saved_root(home.path()), saved);
        assert!(matches!(
            refusal(&frozen, &by_tag("9.9.9")).await,
            UseVersionErrorKind::NotInstalled {
                blocked_by: Ceiling::Frozen,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn a_tag_known_here_moves_only_for_a_live_lookup() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let first = documents.release('a').pushed(&registry);
        let second = documents.release('b').pushed(&registry);
        documents.publish(&[("latest", &first)], None);
        let run = || {
            manager(
                home.path(),
                Some(documents.configured(&registry)),
                ChainMode::Default,
                false,
            )
        };
        let first_run = run();
        let proven = prove(&first_run, &by_tag("latest"), Lookup::Ordinary)
            .await
            .expect("published");
        save(&first_run, &proven).await.expect("saved");

        documents.publish(&[("latest", &second)], None);
        let ordinary = run();
        let proven = prove(&ordinary, &by_tag("latest"), Lookup::Ordinary)
            .await
            .expect("still in the registry");
        assert_eq!(proven.digest(), &first);
        save(&ordinary, &proven).await.expect("nothing to save");
        assert_eq!(local_tag(&ordinary, "latest").await, Some(first));

        let live = run();
        let proven = prove(&live, &by_tag("latest"), Lookup::Live).await.expect("published");
        assert_eq!(proven.digest(), &second);
        save(&live, &proven).await.expect("saved");
        assert_eq!(local_tag(&live, "latest").await, Some(second));
    }

    #[tokio::test]
    async fn a_registry_mirror_is_no_proof_and_the_configured_index_mirror_is() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let release = documents.release('a');
        let digest = release.digest.clone();
        documents.publish(&[], None);
        // Only the mirror of the registry holds the digest.
        hold(
            &registry,
            &format!("mirror.test/p/ocx-sh/ocx@{digest}"),
            &digest,
            &release.bytes,
        );
        let client = mirrored_stub_client(&registry, REGISTRY_HOST, "mirror.test", "p");
        let source = documents.source("ocx.sh", client, &["127.0.0.1"]);
        let manager = manager(home.path(), Some(source), ChainMode::Default, false);

        assert!(matches!(
            refusal(&manager, &by_digest(&digest)).await,
            UseVersionErrorKind::NotFound { .. }
        ));

        // The configured index, at the address it was given, is the proof.
        documents.publish(&[("1.0.0", &digest)], None);
        prove(&manager, &by_digest(&digest), Lookup::Ordinary)
            .await
            .expect("listed by the configured index");
        assert!(documents.asked().iter().all(|url| url.starts_with(INDEX)));
    }

    #[tokio::test]
    async fn the_digest_of_one_platform_is_refused() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        documents.publish(&[], None);
        let bytes = serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "config": {
                "mediaType": "application/vnd.oci.image.config.v1+json",
                "digest": format!("sha256:{}", "c".repeat(64)),
                "size": 2,
            },
            "layers": [],
        }))
        .expect("image manifest");
        let digest = ocx_oci::Algorithm::Sha256.hash(&bytes);
        documents.put(&format!("/p/ocx/cli/o/sha256/{}.json", digest.hex()), bytes.clone());
        hold(&registry, &format!("{REPOSITORY}@{digest}"), &digest, &bytes);
        let manager = manager(
            home.path(),
            Some(documents.configured(&registry)),
            ChainMode::Default,
            false,
        );

        let refused = refusal(&manager, &by_digest(&digest)).await;

        assert!(
            matches!(&refused, UseVersionErrorKind::SinglePlatform { digest: named } if *named == digest),
            "got {refused:?}"
        );
    }

    /// Saves as if the publisher check had passed.
    async fn save(manager: &PackageManager, proven: &origin::ProvenOcx) -> Result<(), UseVersionError> {
        manager.save_ocx_tag(&publisher::Checked::passed(proven)).await
    }

    /// A manager that downloads from `registry`, as the configured index names it.
    fn installer(home: &Path, documents: &Documents, registry: &StubTransportData, mode: ChainMode) -> PackageManager {
        let files = FileStructure::with_root(home.to_path_buf());
        let source = documents.configured(registry);
        let index = Index::from_chained(local_index(&files), vec![Index::from_source(source.clone())], mode);
        PackageManager::new(files, index, Some(stub_client(registry)), "ocx.sh").with_index_sources(IndexSources {
            sources: vec![source],
            ocx_sh_removed_by: None,
            frozen: false,
        })
    }

    fn local_index(files: &FileStructure) -> LocalIndex {
        LocalIndex::new(LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(files),
        })
    }

    #[cfg(unix)]
    /// The publisher check as an install runs it, with no operator policy.
    fn checking(manager: PackageManager, home: &Path) -> PackageManager {
        use crate::tasks::auto_verify::{AutoVerify, AutoVerifyInput};

        let auto_verify = AutoVerify::new(AutoVerifyInput {
            operator_policies: Vec::new(),
            project_policies: Vec::new(),
            config: ocx_config::Config::default(),
            registry_client: stub_client(&StubTransportData::new()),
            rekor_url: url::Url::parse("http://127.0.0.1:3000").expect("url"),
            offline: false,
            state: StateStore::new(home.join("state")),
            sigstore_trust: None,
            home_trusted_root: None,
            user_opted_out: false,
        });
        manager.with_auto_verify(Some(auto_verify))
    }

    #[cfg(unix)]
    /// A release whose package for this host is the shell script `program` as `bin/ocx`, held by `registry`.
    fn package(documents: &Documents, registry: &StubTransportData, program: &str) -> Digest {
        use std::io::Write as _;

        let script = format!("#!/bin/sh\n{program}\n");
        let mut layer = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut header = tar::Header::new_gnu();
        header.set_size(script.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        layer
            .append_data(&mut header, "bin/ocx", script.as_bytes())
            .expect("layer");
        let mut encoder = layer.into_inner().expect("layer");
        encoder.flush().expect("layer");
        let layer = encoder.finish().expect("layer");
        let config = br#"{"type":"bundle","version":1}"#.to_vec();
        let descriptor = |media_type: &str, bytes: &[u8]| {
            serde_json::json!({
                "mediaType": media_type,
                "digest": ocx_oci::Algorithm::Sha256.hash(bytes).to_string(),
                "size": bytes.len(),
            })
        };
        let manifest = serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "artifactType": ocx_oci::media_type::MEDIA_TYPE_PACKAGE_V1,
            "config": descriptor(ocx_oci::media_type::MEDIA_TYPE_PACKAGE_METADATA_V1, &config),
            "layers": [descriptor(ocx_oci::media_type::MEDIA_TYPE_TAR_GZ, &layer)],
        }))
        .expect("image manifest");
        let leaf = ocx_oci::Algorithm::Sha256.hash(&manifest);
        hold(registry, &format!("{REPOSITORY}@{leaf}"), &leaf, &manifest);
        for blob in [config, layer] {
            let digest = ocx_oci::Algorithm::Sha256.hash(&blob).to_string();
            registry.write().blobs.insert(digest, blob);
        }

        let host = Platform::host_or_any().segments();
        let mut entry = descriptor("application/vnd.oci.image.manifest.v1+json", &manifest);
        entry["platform"] = serde_json::json!({ "os": host[0], "architecture": host[1] });
        let index = serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.index.v1+json",
            "manifests": [entry],
        }))
        .expect("image index");
        let digest = ocx_oci::Algorithm::Sha256.hash(&index);
        documents.put(&format!("/p/ocx/cli/o/sha256/{}.json", digest.hex()), index.clone());
        Release { digest, bytes: index }.pushed(registry)
    }

    #[cfg(unix)]
    /// A stand-in OCX that reports `version`.
    fn answers(version: &str) -> String {
        format!("echo '{{\"version\":\"{version}\"}}'")
    }

    #[cfg(unix)]
    /// The leaf the record of `digest` names.
    fn record_of(manager: &PackageManager, digest: &Digest) -> Option<Digest> {
        let platform = Platform::host_or_any().segments().join("-");
        StateStore::read_ocx_version_record(&manager.file_structure().state.ocx_version_record(digest, &platform))
            .map(|record| record.leaf)
    }

    async fn refused(manager: &PackageManager, choice: &OcxVersionSpec, locked: Option<&str>) -> UseVersionErrorKind {
        manager
            .ensure_ocx(choice, Lookup::Ordinary, locked)
            .await
            .expect_err("refused")
            .kind
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_fetched_version_is_asked_and_recorded() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = package(&documents, &registry, &answers("0.8.3"));
        documents.publish(&[("0.8.3", &digest)], None);
        let manager = installer(home.path(), &documents, &registry, ChainMode::Default);

        let selected = manager
            .ensure_ocx(&by_tag("0.8.3"), Lookup::Ordinary, None)
            .await
            .expect("fetched");

        assert_eq!((selected.version.as_str(), &selected.digest), ("0.8.3", &digest));
        assert!(selected.program.is_absolute() && selected.program.ends_with("content/bin/ocx"));
        assert_eq!(record_of(&manager, &digest), Some(selected.leaf.clone()));
        assert_eq!(local_tag(&manager, "0.8.3").await, Some(digest.clone()));
        assert!(
            !home.path().join("symlinks").join("ocx.sh").exists(),
            "nothing is selected"
        );

        // Nothing is asked again, offline included.
        let offline = self::manager(home.path(), None, ChainMode::Offline, false);
        let offline = PackageManager::new(
            offline.file_structure().clone(),
            offline.index().clone(),
            None,
            "ocx.sh",
        );
        let known = offline
            .ensure_ocx(&by_digest(&digest), Lookup::Ordinary, Some("0.8.3"))
            .await
            .expect("recorded");
        assert_eq!(known.program, selected.program);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_locked_digest_is_installed_without_writing_the_index() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = package(&documents, &registry, &answers("0.7.0-canary_20261224"));
        documents.publish(&[("0.7.0", &digest)], None);
        let manager = installer(home.path(), &documents, &registry, ChainMode::Default);

        manager
            .ensure_ocx(&by_digest(&digest), Lookup::Ordinary, Some("0.7.0-canary_20261224"))
            .await
            .expect("fetched");

        fn roots(dir: &Path) -> bool {
            std::fs::read_dir(dir).is_ok_and(|entries| {
                entries
                    .flatten()
                    .any(|entry| entry.path().ends_with("ocx/cli.json") || roots(&entry.path()))
            })
        }
        assert!(
            !roots(home.path()),
            "a root without the publisher list would be kept by later saves"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn the_program_must_report_the_locked_version() {
        // A number that contradicts the lock is reported as that, also below the lower limit.
        for (locked, reported) in [("0.9.0", "0.8.3"), ("0.8.3", "0.6.8")] {
            let home = tempfile::tempdir().expect("home");
            let (documents, registry) = (Documents::default(), StubTransportData::new());
            let digest = package(&documents, &registry, &answers(reported));
            documents.publish(&[("x", &digest)], None);
            let manager = installer(home.path(), &documents, &registry, ChainMode::Default);

            // The second call takes the record, which has to refuse the same way.
            for _ in 0..2 {
                let refused = refused(&manager, &by_digest(&digest), Some(locked)).await;
                match &refused {
                    UseVersionErrorKind::Mismatch { found, .. } => assert_eq!(found, reported),
                    _ => panic!("got {refused:?}"),
                }
            }
        }
    }

    #[tokio::test]
    async fn a_lock_below_the_lower_limit_asks_nothing() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let manager = installer(home.path(), &documents, &registry, ChainMode::Default);

        let refused = refused(&manager, &by_tag("0.6.8"), Some("0.6.8")).await;

        assert!(matches!(refused, UseVersionErrorKind::TooOld { .. }), "got {refused:?}");
        assert_eq!(documents.asked(), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_program_that_gives_no_version_is_not_recorded() {
        for program in ["exit 3", "echo nonsense", "echo '{\"version\":\"0.8.3\\u001b[2J\"}'"] {
            let home = tempfile::tempdir().expect("home");
            let (documents, registry) = (Documents::default(), StubTransportData::new());
            let digest = package(&documents, &registry, program);
            documents.publish(&[("x", &digest)], None);
            let manager = installer(home.path(), &documents, &registry, ChainMode::Default);

            let refused = refused(&manager, &by_digest(&digest), None).await;

            assert!(
                matches!(refused, UseVersionErrorKind::StartFailed { .. }),
                "{program}: {refused:?}"
            );
            assert_eq!(record_of(&manager, &digest), None, "{program}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_record_is_believed_only_with_a_program_of_the_package() {
        let home = tempfile::tempdir().expect("home");
        let files = FileStructure::with_root(home.path().to_path_buf());
        let digest = ocx_oci::Algorithm::Sha256.hash(b"index");
        let leaf = ocx_oci::Algorithm::Sha256.hash(b"leaf");
        let record = files
            .state
            .ocx_version_record(&digest, &Platform::host_or_any().segments().join("-"));
        let write = |version: &str| {
            StateStore::write_ocx_version_record(&record, &leaf, version).expect("record");
        };
        let content = files.packages.content(&leaf_of(&leaf).expect("pinned"));
        let program = content.join("bin").join(PROGRAM);

        write("0.8.3");
        assert!(known_ocx(&files, &digest, None).expect("no package").is_none());

        std::fs::create_dir_all(content.join("bin")).expect("package");
        let kind = |locked| known_ocx(&files, &digest, locked).expect_err("refused").kind;
        assert!(
            matches!(kind(None), UseVersionErrorKind::StartFailed { .. }),
            "no program"
        );

        let outside = home.path().join("outside");
        std::fs::write(&outside, "").expect("file");
        std::os::unix::fs::symlink(&outside, &program).expect("link");
        assert!(
            matches!(kind(None), UseVersionErrorKind::StartFailed { .. }),
            "link out"
        );

        std::fs::remove_file(&program).expect("link");
        std::fs::write(&program, "").expect("program");
        assert!(known_ocx(&files, &digest, Some("0.8.3")).expect("known").is_some());
        assert!(matches!(kind(Some("0.9.0")), UseVersionErrorKind::Mismatch { .. }));

        for text in ["0.8.3\u{1b}[2J", "latest", "0.8"] {
            write(text);
            assert!(
                known_ocx(&files, &digest, None).expect("no record").is_none(),
                "{text:?}"
            );
        }
    }

    #[tokio::test]
    async fn offline_downloads_nothing() {
        let home = tempfile::tempdir().expect("home");
        let offline = manager(home.path(), None, ChainMode::Offline, false);
        let offline = PackageManager::new(
            offline.file_structure().clone(),
            offline.index().clone(),
            None,
            "ocx.sh",
        );
        let digest = ocx_oci::Algorithm::Sha256.hash(b"index");

        for choice in [by_digest(&digest), by_tag("0.8.3")] {
            let refused = refused(&offline, &choice, None).await;
            assert!(
                matches!(
                    refused,
                    UseVersionErrorKind::NotInstalled {
                        blocked_by: Ceiling::Offline,
                        ..
                    }
                ),
                "got {refused:?}"
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tag_choice_is_checked_against_the_publishers_and_saved_only_then() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = package(&documents, &registry, &answers("0.8.3"));
        documents.publish_by_key(&[("0.8.3", &digest)]);
        let plain = installer(home.path(), &documents, &registry, ChainMode::Default);
        let proven = prove(&plain, &by_tag("0.8.3"), Lookup::Ordinary)
            .await
            .expect("published");

        // Fresh home, then one that holds the publisher list: the unsigned package is refused in both.
        let manager = checking(
            installer(home.path(), &documents, &registry, ChainMode::Default),
            home.path(),
        );
        let fresh = refused(&manager, &by_tag("0.8.3"), None).await;
        assert_unsigned(fresh);
        assert_eq!(local_tag(&manager, "0.8.3").await, None, "a refused list saves nothing");
        assert_eq!(record_of(&manager, &digest), None);

        save(&plain, &proven).await.expect("saved");
        let known = refused(&manager, &by_tag("0.8.3"), None).await;
        assert_unsigned(known);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn publishers_the_chain_cannot_read_are_not_skipped() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = package(&documents, &registry, &answers("0.8.3"));
        documents.publish_by_key(&[("0.8.3", &digest)]);
        // The chain reads another copy of the index, which lists no publisher.
        let copy = Documents::default();
        let same = package(&copy, &registry, &answers("0.8.3"));
        assert_eq!(same, digest);
        copy.publish(&[("0.8.3", &digest)], None);
        let files = FileStructure::with_root(home.path().to_path_buf());
        let chain = Index::from_chained(
            local_index(&files),
            vec![Index::from_source(copy.configured(&registry))],
            ChainMode::Default,
        );
        let manager = PackageManager::new(files, chain, Some(stub_client(&registry)), "ocx.sh").with_index_sources(
            IndexSources {
                sources: vec![documents.configured(&registry)],
                ocx_sh_removed_by: None,
                frozen: false,
            },
        );

        let refused = refused(&manager, &by_tag("0.8.3"), None).await;

        let UseVersionErrorKind::NotProvable { reason, .. } = &refused else {
            panic!("got {refused:?}");
        };
        assert_eq!(reason, "the publisher list of its index document cannot be read");
        let ocx_exit::Detail::Fixed(entry) = ocx_exit::ClassifyErrorKind::kind_detail(&refused) else {
            panic!("got {refused:?}");
        };
        assert_eq!(entry.slug, "use_version_not_found");
    }

    /// The refusal of an unsigned package that declares publishers.
    #[cfg(unix)]
    fn assert_unsigned(refused: UseVersionErrorKind) {
        use ocx_exit::{ClassifyErrorKind as _, Detail};

        let UseVersionErrorKind::Package(error) = &refused else {
            panic!("got {refused:?}");
        };
        let crate::Error::InstallFailed(errors) = error.as_ref() else {
            panic!("got {error:?}");
        };
        let crate::error::PackageErrorKind::Internal(crate::Error::Verify(verify)) = &errors[0].kind else {
            panic!("got {errors:?}");
        };
        let Detail::Fixed(entry) = verify.kind.kind_detail() else {
            panic!("got {verify:?}");
        };
        assert_eq!(entry.slug, "no_signatures_found");
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tag_choice_of_a_recorded_version_checks_the_publishers() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = package(&documents, &registry, &answers("0.8.3"));
        documents.publish(&[("0.8.3", &digest)], None);
        let run = || {
            checking(
                installer(home.path(), &documents, &registry, ChainMode::Default),
                home.path(),
            )
        };
        run()
            .ensure_ocx(&by_digest(&digest), Lookup::Ordinary, Some("0.8.3"))
            .await
            .expect("locked");
        assert!(record_of(&run(), &digest).is_some());
        documents.publish_by_key(&[("0.8.3", &digest)]);

        let later = run();
        assert_unsigned(refused(&later, &by_tag("0.8.3"), None).await);
        assert_eq!(local_tag(&later, "0.8.3").await, None);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tag_chosen_after_a_lock_is_saved_once_and_then_asks_nothing() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = package(&documents, &registry, &answers("0.8.3"));
        documents.publish(&[("0.8.3", &digest)], None);
        let requests = || documents.asked().len() + registry.read().calls.len();
        let run = || {
            checking(
                installer(home.path(), &documents, &registry, ChainMode::Default),
                home.path(),
            )
        };
        run()
            .ensure_ocx(&by_digest(&digest), Lookup::Ordinary, Some("0.8.3"))
            .await
            .expect("locked");
        run()
            .ensure_ocx(&by_tag("0.8.3"), Lookup::Ordinary, None)
            .await
            .expect("chosen");
        assert_eq!(local_tag(&run(), "0.8.3").await, Some(digest.clone()));

        let before = requests();
        run()
            .ensure_ocx(&by_tag("0.8.3"), Lookup::Ordinary, None)
            .await
            .expect("recorded");
        assert_eq!(requests(), before);

        let offline = manager(home.path(), None, ChainMode::Offline, false);
        let offline = PackageManager::new(
            offline.file_structure().clone(),
            offline.index().clone(),
            None,
            "ocx.sh",
        );
        offline
            .ensure_ocx(&by_tag("0.8.3"), Lookup::Ordinary, None)
            .await
            .expect("recorded");
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tag_saved_without_the_publisher_check_is_checked_once_it_is_on() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = package(&documents, &registry, &answers("0.8.3"));
        documents.publish_by_key(&[("0.8.3", &digest)]);
        installer(home.path(), &documents, &registry, ChainMode::Default)
            .ensure_ocx(&by_tag("0.8.3"), Lookup::Ordinary, None)
            .await
            .expect("fetched without the check");

        let manager = checking(
            installer(home.path(), &documents, &registry, ChainMode::Default),
            home.path(),
        );
        assert_unsigned(refused(&manager, &by_tag("0.8.3"), None).await);
    }

    #[tokio::test]
    async fn a_foreign_image_in_the_blob_store_is_no_proof() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        documents.publish(&[], None);
        // Never published as OCX: it is only in the store, as an import leaves it.
        let foreign = Documents::default().release('f');
        let files = FileStructure::with_root(home.path().to_path_buf());
        files
            .blobs
            .write_blob("ocx.sh", &foreign.digest, &foreign.bytes)
            .await
            .expect("seeded");
        let source = documents.configured(&registry);
        let index = Index::from_chained_with_content_store(
            local_index(&files),
            vec![Index::from_source(source.clone())],
            ChainMode::Default,
            files.blobs.clone(),
        );
        let manager = PackageManager::new(files, index, Some(stub_client(&registry)), "ocx.sh").with_index_sources(
            IndexSources {
                sources: vec![source],
                ocx_sh_removed_by: None,
                frozen: false,
            },
        );

        let refused = refused(&manager, &by_digest(&foreign.digest), None).await;

        assert!(
            matches!(refused, UseVersionErrorKind::NotFound { .. }),
            "got {refused:?}"
        );
    }

    #[tokio::test]
    async fn a_saved_tag_withdrawn_later_needs_no_save() {
        let home = tempfile::tempdir().expect("home");
        let (documents, registry) = (Documents::default(), StubTransportData::new());
        let digest = documents.release('a').pushed(&registry);
        documents.publish(&[("1.0.0", &digest)], None);
        let run = || {
            manager(
                home.path(),
                Some(documents.configured(&registry)),
                ChainMode::Default,
                false,
            )
        };
        let first = run();
        let proven = prove(&first, &by_tag("1.0.0"), Lookup::Ordinary)
            .await
            .expect("published");
        save(&first, &proven).await.expect("saved");

        documents.put(
            "/p/ocx/cli.json",
            serde_json::to_vec(&serde_json::json!({
                "repository": format!("oci://{REPOSITORY}"),
                "tags": { "1.0.0": {
                    "content": digest.to_string(),
                    "observed": "2026-01-01T00:00:00Z",
                    "yanked": { "reason": "withdrawn" },
                } },
            }))
            .expect("root"),
        );
        let later = run();
        let proven = prove(&later, &by_tag("1.0.0"), Lookup::Ordinary)
            .await
            .expect("still published");
        save(&later, &proven).await.expect("nothing to save");
    }
}
