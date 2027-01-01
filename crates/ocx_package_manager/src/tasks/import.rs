// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx package import` and `ocx import`: assemble packages from an export directory with no registry traffic.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ocx_exit::ClassifyExitCode as _;
use ocx_index::{
    FileIndexTransport, Index, IndexStore, LocalConfig, LocalIndex, OcxIndex, OcxIndexConfig, PlannedTag, TagOutcome,
    TagPlan,
};
use ocx_oci::blob_lookup::export_marker::{self, ExportMarker, ExportMarkerError};
use ocx_oci::blob_lookup::{BlobLookup, BlobWriter, LookupError, MAX_REFERRERS_PER_SUBJECT, markers};
use ocx_oci::client::OverlayMode;
use ocx_oci::{Digest, Manifest, PackageRef, PinnedPackageRef, Platform, Selection};
use ocx_store::file_structure::FileStructure;

use super::auto_verify::{ReferrerSource, SIGNATURE_ARTIFACT_TYPES};
use super::common::{find_in_store, load_config_metadata, lookup_error};
use super::document_trust::TrustInputs;
use super::export::LockPin;
use super::export_archive;
use super::patch_discovery::ChainDelegations;
use super::resolve::{ChainRole, PatchRootScope, snapshot_companion_roots};
use crate::PackageManager;
use crate::error::{Error, PackageErrorKind, Result};
use crate::patch::admit::AdmitSource;
use crate::patch::snapshot::{SnapshotRuleSet, parse_source};

/// What `ocx package import` was asked to import.
#[derive(Debug, Clone)]
pub struct ImportRequest {
    /// The export directory (`ocx-export.json`, `index/`, `blobs/`).
    pub input: PathBuf,
    /// Packages named on the command line; empty imports everything the export lists.
    /// A named package may move a home pin (`replaced`); an unnamed one only reports a `conflict`.
    pub packages: Vec<PackageRef>,
    /// Platforms to materialize; empty means the host platform.
    pub platforms: Vec<Platform>,
}

/// What `ocx import` (the root form) was asked to import: a project's lock, from an export.
#[derive(Debug, Clone)]
pub struct ProjectImportRequest {
    pub input: PathBuf,
    /// The pins of the selected groups and platforms.
    pub lock_pins: Vec<LockPin>,
    pub platforms: Vec<Platform>,
    /// The project directory to register; `None` under `--global`, which registers nothing.
    pub project_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportPlatformStatus {
    Materialized,
    /// Already in the home.
    Present,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedPlatform {
    pub platform: Platform,
    pub digest: Digest,
    pub status: ImportPlatformStatus,
}

#[derive(Debug, Clone)]
pub struct ImportedPackage {
    /// As listed; a lock pin reads `registry/repository@sha256:...`.
    pub identifier: PackageRef,
    /// `None` for a digest identifier and a root import, which pin no tag.
    pub tags: Option<Vec<TagOutcome>>,
    /// Platforms materialized for `added`, `unchanged` and `replaced` tags; a `conflict` tag adds none.
    pub platforms: Vec<ImportedPlatform>,
}

#[derive(Debug, Clone, Default)]
pub struct ImportOutcome {
    pub items: Vec<ImportedPackage>,
}

impl PackageManager {
    /// Assembles the packages of an export directory in the home: content first, pins last. Creates no install symlink.
    /// A regular file at `input` is read as an archive of the export directory, unpacked under the home's `temp/`.
    ///
    /// Content is read from `DIR/blobs` and the configured lookup only, addressed by logical registry and
    /// digest; an export root's `repository` pointer is never resolved or dialled. Each package commits its
    /// pins only after all its platforms are in the home, so a failure leaves earlier packages complete and
    /// the failing one unpinned.
    ///
    /// # Errors
    ///
    /// [`crate::Error::ExportDirInvalid`] for a missing marker, an unmapped directory or a root that
    /// disagrees with its catalog; [`crate::Error::ExportNotFound`] for a registry, package, tag, platform or
    /// blob the export lacks; verification and I/O failures.
    ///
    /// `local_index` is the invocation's own (namespaces, trusted hosts, yanked opt-in), reading the home's
    /// index store: a bare one reports a configured registry as unpublished and drops its declared publishers
    /// from verification.
    pub async fn import(&self, request: ImportRequest, local_index: LocalIndex) -> Result<ImportOutcome> {
        let staged = stage_archive(self.file_structure(), &request.input).await?;
        let Some(staged) = staged else {
            return self.import_dir(&request, &request.input, &local_index).await;
        };
        let directory = ImportRequest {
            input: staged.path().to_path_buf(),
            ..request.clone()
        };
        self.import_dir(&directory, &request.input, &local_index).await
    }

    /// Assembles a project's locked tools from an export directory (or an archive file of one) and registers the
    /// project. Writes no index pin; the caller renders the toolchain home, as after a pull.
    ///
    /// # Errors
    ///
    /// As [`Self::import`]; a pin whose registry the export's marker does not name is
    /// [`crate::Error::ExportNotFound`].
    pub async fn import_project(
        &self,
        request: ProjectImportRequest,
        local_index: LocalIndex,
    ) -> Result<ImportOutcome> {
        let staged = stage_archive(self.file_structure(), &request.input).await?;
        let Some(staged) = staged else {
            return self.import_project_dir(&request, &request.input, &local_index).await;
        };
        let directory = ProjectImportRequest {
            input: staged.path().to_path_buf(),
            ..request.clone()
        };
        self.import_project_dir(&directory, &request.input, &local_index).await
    }
}

impl PackageManager {
    /// `shown` is the path errors name: the archive file the caller passed, not the scratch directory it unpacked to.
    async fn import_dir(
        &self,
        request: &ImportRequest,
        shown: &Path,
        local_index: &LocalIndex,
    ) -> Result<ImportOutcome> {
        let export = ExportDir::open(&request.input, shown).await?;
        let plans = export.plan(&request.packages)?;
        let platforms = if request.platforms.is_empty() {
            vec![Platform::host_or_any()]
        } else {
            request.platforms.clone()
        };

        let mut outcome = ImportOutcome::default();
        for plan in plans {
            outcome
                .items
                .push(self.import_package(&export, plan, &platforms, local_index).await?);
        }
        Ok(outcome)
    }

    async fn import_project_dir(
        &self,
        request: &ProjectImportRequest,
        shown: &Path,
        local_index: &LocalIndex,
    ) -> Result<ImportOutcome> {
        let export = ExportDir::open(&request.input, shown).await?;
        let mut pins: Vec<&LockPin> = Vec::with_capacity(request.lock_pins.len());
        for pin in &request.lock_pins {
            let registry = pin.identifier.registry();
            if !export.registries.iter().any(|known| known == registry) {
                return Err(export.not_found(format!("registry '{registry}'")));
            }
            if !pins
                .iter()
                .any(|seen| seen.identifier == pin.identifier && seen.platform == pin.platform)
            {
                pins.push(pin);
            }
        }

        let mut outcome = ImportOutcome::default();
        for pin in pins {
            let identifier = PackageRef::from(pin.identifier.clone());
            let view = self.export_view(local_index, &export, identifier.registry());
            let leaf = self
                .import_leaf(&export, &view, &identifier, pin.platform.clone(), &[])
                .await?;
            outcome.items.push(ImportedPackage {
                identifier,
                tags: None,
                platforms: vec![leaf],
            });
        }

        self.import_snapshot(&export, &outcome, local_index).await?;
        if self.patch_snapshot().is_none() && self.snapshot_rule_sets().is_empty() {
            let dir = export.dir.clone();
            if tokio::task::spawn_blocking(move || export_carries_patch_objects(&dir))
                .await
                .unwrap_or(false)
            {
                log::warn!(
                    "the export carries patch rule sets or descriptors that this import did not take: export OCX_PATCH_SNAPSHOT (the snapshot beside the export's lock) and import again"
                );
            }
        }

        // Last, so a failed import leaves no ledger entry for a project whose tools are not all in the home.
        if let Some(project_dir) = &request.project_dir {
            ocx_project::registry::register_project_dir_if_absent_best_effort(
                &project_dir.join("ocx.toml"),
                self.file_structure().root(),
            )
            .await;
        }
        Ok(outcome)
    }
}

impl PackageManager {
    /// Assembles the companions and copies the descriptors an active patch snapshot pins, so the composed
    /// environment resolves them from the home once the export is gone.
    async fn import_snapshot(
        &self,
        export: &ExportDir,
        imported: &ImportOutcome,
        local_index: &LocalIndex,
    ) -> Result<()> {
        let rule_sets = self.snapshot_rule_sets();
        if let Some(first) = rule_sets.first() {
            let (trust, delegations) = self.rule_set_admission().ok_or_else(|| {
                crate::patch::PatchError::unsynced(
                    first.source.clone(),
                    "the receiving host's trust policy is not loaded",
                )
            })?;
            self.import_rule_sets(export, rule_sets, &trust, &delegations, local_index)
                .await?;
        }
        let snapshot = self.patch_snapshot();
        let mut platforms: Vec<Platform> = Vec::new();
        for platform in imported
            .items
            .iter()
            .flat_map(|item| &item.platforms)
            .map(|p| &p.platform)
        {
            if !platforms.contains(platform) {
                platforms.push(platform.clone());
            }
        }
        let companions = snapshot_companion_roots(self, PatchRootScope::RecordedAndSnapshot)
            .into_iter()
            .chain(self.snapshot_v3_companions());
        for (identifier, digest) in companions {
            let pinned = identifier.clone_with_digest(digest.clone());
            let view = self.export_view(local_index, export, pinned.registry());
            let fetched = view
                .index()
                .fetch_manifest_raw_bytes(&pinned)
                .await?
                .ok_or_else(|| export.not_found(format!("patch companion '{pinned}'")))?;
            let mut dispatches = Vec::new();
            let leaves = match fetched.2 {
                Manifest::ImageIndex(index) => {
                    dispatches.push(digest.clone());
                    let wanted = if platforms.is_empty() {
                        vec![Platform::any()]
                    } else {
                        platforms.clone()
                    };
                    select_leaves(export, &pinned, &index, &wanted)?
                }
                Manifest::Image(_) => vec![(digest.clone(), Platform::any())],
            };
            let mut done: Vec<Digest> = Vec::with_capacity(leaves.len());
            for (leaf_digest, platform) in leaves {
                if done.contains(&leaf_digest) {
                    continue;
                }
                let leaf = identifier.clone_with_digest(leaf_digest.clone());
                self.import_leaf(export, &view, &leaf, platform, &dispatches).await?;
                done.push(leaf_digest);
            }
        }
        let home = self.file_structure().blobs.root().to_path_buf();
        for (key, digest) in snapshot.iter().flat_map(|snapshot| &snapshot.descriptors) {
            let Some((registry, _)) = key.split_once('/') else {
                continue;
            };
            let lookup = self.export_view(local_index, export, registry).blob_lookup().clone();
            let missing = || export.not_found(format!("patch descriptor {digest} of '{key}'"));
            let manifest_bytes = lookup
                .read_metadata(registry, digest, MAX_REFERRER_BYTES)
                .await
                .map_err(|error| lookup_error(&export.shown, error))?
                .ok_or_else(missing)?;
            let manifest: ocx_oci::ImageManifest = serde_json::from_slice(&manifest_bytes)?;
            write_blob_to_home(&export.shown, &home, registry, digest, manifest_bytes).await?;
            for layer in &manifest.layers {
                let layer_digest = Digest::try_from(layer.digest.as_str())?;
                // Strict, unlike `copy_into_home`: a copy failing its digest check is a data error, not absent.
                let layer_bytes = lookup
                    .read_metadata(registry, &layer_digest, MAX_REFERRER_BYTES)
                    .await
                    .map_err(|error| lookup_error(&export.shown, error))?
                    .ok_or_else(missing)?;
                write_blob_to_home(&export.shown, &home, registry, &layer_digest, layer_bytes).await?;
            }
        }
        Ok(())
    }
}

/// Whether any small manifest blob of the export is a patch rule set or v1 descriptor.
///
/// The export keeps no list of its patch objects, so this reads each blob under `blobs/` of at most
/// 64 KiB for the `artifactType`. Best effort: an unreadable entry reads as "no".
fn export_carries_patch_objects(dir: &Path) -> bool {
    use ocx_oci::media_type::{MEDIA_TYPE_PATCH_V2, PATCH_MANIFEST_ARTIFACT_TYPE};
    const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
    let mut pending = vec![dir.join("blobs")];
    while let Some(current) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name == "data")
                && entry.metadata().is_ok_and(|meta| meta.len() <= MAX_MANIFEST_BYTES)
                && let Ok(bytes) = std::fs::read(&path)
                && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && let Some(artifact_type) = value.get("artifactType").and_then(serde_json::Value::as_str)
                && matches!(artifact_type, MEDIA_TYPE_PATCH_V2 | PATCH_MANIFEST_ARTIFACT_TYPE)
            {
                return true;
            }
        }
    }
    false
}

/// Unpacks `input` when it is a regular file; `None` for a directory or anything that does not exist.
async fn stage_archive(
    file_structure: &FileStructure,
    input: &Path,
) -> Result<Option<ocx_store::file_structure::LockedScratch>> {
    if !tokio::fs::metadata(input)
        .await
        .is_ok_and(|metadata| metadata.is_file())
    {
        return Ok(None);
    }
    match export_archive::unpack(file_structure, input).await {
        Ok(staged) => Ok(Some(staged)),
        Err(Error::Archive(error)) => Err(archive_error(input, error)),
        Err(other) => Err(other),
    }
}

/// An archive that is malformed is a bad export, named by the path the caller passed; a failure of the
/// machine (disk, permission) keeps its own error and exit code.
fn archive_error(input: &Path, error: ocx_util::archive::Error) -> Error {
    if error.classify() != Some(ocx_exit::ExitCode::DataError) {
        return Error::Archive(error);
    }
    Error::ExportArchiveInvalid {
        archive: input.to_path_buf(),
        source: error,
    }
}

/// What an export directory holds, read and checked before anything is written to the home.
struct ExportDir {
    /// Where the export is read from.
    dir: PathBuf,
    /// What errors name: the directory, or the archive file it was unpacked from.
    shown: PathBuf,
    index: IndexStore,
    /// Registry as written in the marker, with the roots the export's index holds for it.
    roots: Vec<ExportRoot>,
    registries: Vec<String>,
}

struct ExportRoot {
    registry: String,
    repository: String,
    tags: BTreeMap<String, Digest>,
    /// The root's `publishers`, uninterpreted.
    publishers: Option<serde_json::Value>,
}

/// One package to import: the tags it adopts, or the single digest a digest identifier names.
struct PackagePlan {
    identifier: PackageRef,
    named: bool,
    tags: Vec<(String, Digest)>,
    digest: Option<Digest>,
}

/// Ceiling on a referrer manifest or blob read into memory.
const MAX_REFERRER_BYTES: u64 = 64 * 1024 * 1024;

impl ExportDir {
    fn invalid(&self, reason: impl Into<String>) -> Error {
        Error::ExportDirInvalid {
            dir: self.shown.clone(),
            reason: reason.into(),
        }
    }

    fn not_found(&self, what: impl Into<String>) -> Error {
        Error::ExportNotFound {
            dir: self.shown.clone(),
            what: what.into(),
        }
    }

    /// Reads the marker and every root of the export's index, checking each root against its catalog entry.
    async fn open(dir: &Path, shown: &Path) -> Result<Self> {
        let marker: ExportMarker = {
            let path = dir.to_path_buf();
            tokio::task::spawn_blocking(move || export_marker::read_marker(&path))
                .await
                .map_err(|join| crate::error::join_error(dir, join))?
                .map_err(|error| match error {
                    ExportMarkerError::Read(error) => ocx_index::error::Error::from(error).into(),
                    other => Error::ExportDirInvalid {
                        dir: shown.to_path_buf(),
                        reason: other.to_string(),
                    },
                })?
                .ok_or_else(|| Error::ExportDirInvalid {
                    dir: shown.to_path_buf(),
                    reason: format!("it has no {}", export_marker::MARKER_FILE),
                })?
        };
        let mut export = Self {
            dir: dir.to_path_buf(),
            shown: shown.to_path_buf(),
            index: IndexStore::new(dir.join("index")).refusing_links(),
            roots: Vec::new(),
            registries: marker.registries.values().cloned().collect(),
        };

        let walked = {
            let path = dir.to_path_buf();
            tokio::task::spawn_blocking(move || check_index_tree(&path))
                .await
                .map_err(|join| crate::error::join_error(dir, join))?
                .map_err(|error| Error::InternalFile(dir.join("index"), error))?
        };
        if let Some(reason) = walked {
            return Err(export.invalid(reason));
        }

        let index_dir = dir.join("index");
        match tokio::fs::read_dir(&index_dir).await {
            Ok(mut entries) => {
                while let Some(entry) = entries
                    .next_entry()
                    .await
                    .map_err(|error| Error::InternalFile(index_dir.clone(), error))?
                {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    // `locks` is the writer's own lock directory, not a registry.
                    if name != "locks" && !marker.registries.contains_key(&name) {
                        return Err(
                            export.invalid(format!("index directory '{name}' is not a registry the marker names"))
                        );
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(Error::InternalFile(index_dir, error)),
        }

        for registry in marker.registries.values() {
            let catalog = export
                .index
                .read_source_catalog(registry)
                .await
                .map_err(|error| index_read_error(&export, error))?
                .unwrap_or_default();
            let repositories = export
                .index
                .list_wire_repositories(registry)
                .await
                .map_err(|error| index_read_error(&export, error))?;
            for repository in repositories {
                let bytes = export
                    .index
                    .read_root_document_bytes(registry, &repository)
                    .await
                    .map_err(|error| index_read_error(&export, error))?
                    .ok_or_else(|| {
                        export.invalid(format!(
                            "root of '{registry}/{repository}' is unreadable; re-run export"
                        ))
                    })?;
                let actual = IndexStore::root_catalog_entry(&bytes);
                if catalog.get(&repository) != Some(&actual) {
                    return Err(export.invalid(format!(
                        "root of '{registry}/{repository}' does not match its catalog entry; re-run export"
                    )));
                }
                let tags = parse_root_tags(&bytes).map_err(|reason| {
                    export.invalid(format!("root of '{registry}/{repository}': {reason}; re-run export"))
                })?;
                let publishers = serde_json::from_slice::<serde_json::Value>(&bytes)?
                    .get("publishers")
                    .cloned();
                export.roots.push(ExportRoot {
                    registry: registry.clone(),
                    repository,
                    publishers,
                    tags,
                });
            }
        }
        Ok(export)
    }

    /// Which packages and tags to import: every root when nothing is named, else the named ones.
    fn plan(&self, named: &[PackageRef]) -> Result<Vec<PackagePlan>> {
        // A root without tags only carries a signer list; it names nothing to import.
        let tagged = || self.roots.iter().filter(|root| !root.tags.is_empty());
        if named.is_empty() {
            if tagged().next().is_none() {
                return Err(self.invalid("it has no index to import; a project export imports with `ocx import`"));
            }
            return Ok(tagged()
                .map(|root| PackagePlan {
                    identifier: PackageRef::new_registry(&root.repository, &root.registry),
                    named: false,
                    tags: root
                        .tags
                        .iter()
                        .map(|(tag, digest)| (tag.clone(), digest.clone()))
                        .collect(),
                    digest: None,
                })
                .collect());
        }

        let mut plans = Vec::with_capacity(named.len());
        for package in named {
            if !self.registries.iter().any(|registry| registry == package.registry()) {
                return Err(self.not_found(format!("registry '{}'", package.registry())));
            }
            if let Some(digest) = package.digest() {
                plans.push(PackagePlan {
                    identifier: package.clone(),
                    named: true,
                    tags: Vec::new(),
                    digest: Some(digest),
                });
                continue;
            }
            let root = tagged()
                .find(|root| root.registry == package.registry() && root.repository == package.repository())
                .ok_or_else(|| self.not_found(format!("package '{}/{}'", package.registry(), package.repository())))?;
            let tags = match package.tag() {
                Some(tag) => {
                    let digest = root.tags.get(tag).ok_or_else(|| {
                        self.not_found(format!("tag '{tag}' of '{}/{}'", root.registry, root.repository))
                    })?;
                    vec![(tag.to_owned(), digest.clone())]
                }
                None => root
                    .tags
                    .iter()
                    .map(|(tag, digest)| (tag.clone(), digest.clone()))
                    .collect(),
            };
            plans.push(PackagePlan {
                identifier: PackageRef::new_registry(&root.repository, &root.registry),
                named: true,
                tags,
                digest: None,
            });
        }
        Ok(plans)
    }

    /// The signer lists the roots carry, keyed `(registry, repository)`.
    fn signer_lists(&self) -> HashMap<(String, String), serde_json::Value> {
        self.roots
            .iter()
            .filter_map(|root| {
                let key = (root.registry.clone(), root.repository.clone());
                root.publishers.clone().map(|list| (key, list))
            })
            .collect()
    }
}

/// The `tag -> dispatch digest` rows of a root document.
fn parse_root_tags(bytes: &[u8]) -> std::result::Result<BTreeMap<String, Digest>, String> {
    let root: serde_json::Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let Some(rows) = root["tags"].as_object() else {
        return Err("it lists no tags object".to_owned());
    };
    rows.iter()
        .map(|(tag, row)| {
            let content = row["content"]
                .as_str()
                .ok_or_else(|| format!("tag '{tag}' has no content digest"))?;
            let digest = Digest::try_from(content).map_err(|error| format!("tag '{tag}': {error}"))?;
            Ok((tag.clone(), digest))
        })
        .collect()
}

/// The pins the home holds for `registry/repository`; empty when it has no root.
async fn home_tags(store: &IndexStore, registry: &str, repository: &str) -> Result<BTreeMap<String, Digest>> {
    match store.read_root_document_bytes(registry, repository).await? {
        Some(bytes) => parse_root_tags(&bytes).map_err(|reason| Error::ExportDirInvalid {
            dir: store.root().to_path_buf(),
            reason: format!("the home root of '{registry}/{repository}': {reason}"),
        }),
        None => Ok(BTreeMap::new()),
    }
}

fn plan_tags(tags: &[(String, Digest)], home: &BTreeMap<String, Digest>, named: bool) -> TagPlan {
    let mut plan = TagPlan::default();
    for (tag, digest) in tags {
        let mut planned = PlannedTag {
            tag: tag.clone(),
            digest: digest.clone(),
            home_digest: None,
        };
        match home.get(tag) {
            None => plan.added.push(planned),
            Some(current) if current == digest => plan.unchanged.push(planned),
            Some(current) => {
                planned.home_digest = Some(current.clone());
                if named {
                    plan.replaced.push(planned);
                } else {
                    plan.conflict.push(planned);
                }
            }
        }
    }
    plan
}

/// Surfaces an [`Error::ExportNotFound`] a pull's shared setup error carries, so the import answers with the
/// typed error; every other failure keeps its chain for the caller's walker.
fn peel_missing(error: Error) -> Error {
    let Error::Dependency(crate::DependencyError::SetupFailed(shared)) = &error else {
        return error;
    };
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(shared);
    while let Some(current) = cause {
        let inner = match current.downcast_ref::<PackageErrorKind>() {
            Some(PackageErrorKind::Internal(inner)) => Some(inner),
            _ => current.downcast_ref::<Error>(),
        };
        if let Some(Error::ExportNotFound { dir, what }) = inner {
            return Error::ExportNotFound {
                dir: dir.clone(),
                what: what.clone(),
            };
        }
        cause = current.source();
    }
    error
}

/// The `file://` URL of `path`, which `FileIndexTransport` matches by string prefix.
fn file_url(path: &Path) -> String {
    let text = path.display().to_string().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

impl PackageManager {
    /// Admits each rule set a version 3 snapshot lists, under the receiving host's policy (§ 7.12.6).
    ///
    /// Reads the manifest and config blob and the signature referrers from the export alone. A rule set the
    /// policy refuses fails the import with no pin for it; the rule sets before it stay admitted.
    async fn import_rule_sets(
        &self,
        export: &ExportDir,
        rule_sets: &[SnapshotRuleSet],
        trust: &TrustInputs,
        delegations: &ChainDelegations,
        local_index: &LocalIndex,
    ) -> Result<()> {
        for entry in rule_sets {
            let source = parse_source(&entry.source, self.default_registry())?;
            let registry = source.registry();
            let mut view = self.export_view(local_index, export, registry);
            // The admission fetch reads through the view's lookup-only client, so it never dials the registry.
            view.managed_config_client = view.client.clone();
            let referrers = ReferrerSource::LookupOnly(Arc::clone(&view.blob_lookup));
            view.admit_rule_set(
                AdmitSource::Digest {
                    repository: source.without_specifiers(),
                    digest: entry.digest.clone(),
                },
                trust,
                delegations,
                referrers,
            )
            .await?;
            self.carry_referrers(export, &view, registry, std::slice::from_ref(&entry.digest))
                .await?;
        }
        Ok(())
    }

    /// [`Self::import_view`] that also checks against the signer lists `export` carries.
    fn export_view(&self, local_index: &LocalIndex, export: &ExportDir, registry: &str) -> Self {
        let mut view = self.import_view(local_index, &export.dir, registry);
        view.auto_verify = view
            .auto_verify
            .map(|verify| verify.with_export_lists(export.signer_lists()));
        view
    }

    /// A manager that reads blobs from `DIR/blobs` and the configured lookup and never from `registry`'s
    /// network, writing nothing into the index; verification reads referrers from the same lookup.
    fn import_view(&self, local_index: &LocalIndex, input: &Path, registry: &str) -> Self {
        let lookup = Arc::new(self.blob_lookup().with_leading_dir(input.join("blobs")));
        let client = self
            .client()
            .cloned()
            .unwrap_or_else(|| ocx_oci::ClientBuilder::new().build())
            .with_blob_overlay(
                OverlayMode::LookupOnly,
                self.file_structure().blobs.root().to_path_buf(),
                Arc::clone(&lookup),
                registry,
                Vec::new(),
            );
        Self {
            // Nothing to dial: a leaf the export lacks fails here, never over the network.
            index: ocx_index::Index::for_import(local_index.clone(), self.file_structure().blobs.clone())
                .with_blob_lookup(Arc::clone(&lookup)),
            client: Some(client),
            auto_verify: self
                .auto_verify
                .clone()
                .map(|verify| verify.with_referrer_source(ReferrerSource::LookupOnly(Arc::clone(&lookup)))),
            blob_lookup: lookup,
            ..self.clone()
        }
    }

    async fn import_package(
        &self,
        export: &ExportDir,
        plan: PackagePlan,
        platforms: &[Platform],
        local_index: &LocalIndex,
    ) -> Result<ImportedPackage> {
        let registry = plan.identifier.registry().to_owned();
        let view = self.export_view(local_index, export, &registry);

        let home = match plan.digest {
            Some(_) => BTreeMap::new(),
            None => home_tags(&self.effective_index_store(), &registry, plan.identifier.repository()).await?,
        };
        let tag_plan = plan_tags(&plan.tags, &home, plan.named);

        // Dispatch digests whose platforms are assembled: every tag that is not a conflict.
        let mut dispatches: Vec<Digest> = tag_plan
            .added
            .iter()
            .chain(&tag_plan.replaced)
            .chain(&tag_plan.unchanged)
            .map(|planned| planned.digest.clone())
            .collect();
        dispatches.sort();
        dispatches.dedup();
        let mut leaves: Vec<(Digest, Platform)> = Vec::new();
        // The image indexes that list each leaf, the only ones its referrers are carried with.
        let mut listed_by: BTreeMap<Digest, Vec<Digest>> = BTreeMap::new();
        for dispatch in &dispatches {
            let bytes = export
                .index
                .read_dispatch_object(&registry, plan.identifier.repository(), dispatch)
                .await
                .map_err(|error| index_read_error(export, error))?
                .ok_or_else(|| {
                    export.invalid(format!(
                        "a root of '{}' names dispatch object {dispatch} the export lacks",
                        plan.identifier
                    ))
                })?;
            // The dispatch's raw bytes belong in the home's blob store too: a pull caches them there, and
            // a later exec reads them from it instead of the registry.
            write_blob_to_home(
                &export.shown,
                self.file_structure().blobs.root(),
                &registry,
                dispatch,
                bytes.clone(),
            )
            .await?;
            let Manifest::ImageIndex(index) = serde_json::from_slice::<Manifest>(&bytes)? else {
                return Err(export.invalid(format!(
                    "dispatch object {dispatch} of '{}' is not an image index",
                    plan.identifier
                )));
            };
            let selected = select_leaves(export, &plan.identifier, &index, platforms)?;
            for (leaf, _) in &selected {
                listed_by.entry(leaf.clone()).or_default().push(dispatch.clone());
            }
            leaves.extend(selected);
        }
        if let Some(digest) = &plan.digest {
            let named = plan.identifier.clone_with_digest(digest.clone());
            let fetched = view
                .index()
                .fetch_manifest_raw_bytes(&named)
                .await?
                .ok_or_else(|| export.not_found(format!("'{named}'")))?;
            match fetched.2 {
                Manifest::ImageIndex(index) => {
                    let selected = select_leaves(export, &plan.identifier, &index, platforms)?;
                    for (leaf, _) in &selected {
                        listed_by.entry(leaf.clone()).or_default().push(digest.clone());
                    }
                    leaves.extend(selected);
                }
                Manifest::Image(_) => leaves.push((
                    digest.clone(),
                    match platforms {
                        [only] => only.clone(),
                        _ => Platform::any(),
                    },
                )),
            }
        }
        leaves.sort_by(|left, right| left.0.cmp(&right.0));
        leaves.dedup_by(|left, right| left.0 == right.0);

        let mut assembled = Vec::with_capacity(leaves.len());
        for (digest, platform) in leaves {
            let indexes = listed_by.get(&digest).map(Vec::as_slice).unwrap_or_default();
            let leaf = plan.identifier.clone_with_digest(digest);
            assembled.push(self.import_leaf(export, &view, &leaf, platform, indexes).await?);
        }

        let tags = if plan.digest.is_some() {
            None
        } else {
            let source = export_source(&export.dir, &registry)?;
            let local = LocalIndex::new(LocalConfig {
                index_store: self.effective_index_store(),
            });
            let kind = self.index().source_kind_for(&registry);
            Some(local.import_tags(&plan.identifier, &source, kind, &tag_plan).await?)
        };
        Ok(ImportedPackage {
            identifier: plan.digest.map_or(plan.identifier.clone(), |digest| {
                plan.identifier.clone_with_digest(digest)
            }),
            tags,
            platforms: assembled,
        })
    }
}

impl PackageManager {
    /// Pulls one digest-pinned leaf through `view` and carries the referrers of it, of `dispatches` and of its
    /// dependencies into the home.
    async fn import_leaf(
        &self,
        export: &ExportDir,
        view: &Self,
        leaf: &PackageRef,
        platform: Platform,
        dispatches: &[Digest],
    ) -> Result<ImportedPlatform> {
        let pinned = PinnedPackageRef::try_from(leaf.clone())
            .map_err(|_| export.invalid(format!("'{leaf}' cannot be pinned")))?;
        let digest = pinned.digest();
        let present = find_in_store(&self.file_structure().packages, &pinned)
            .await
            .map_err(|kind| Error::package(leaf.clone(), kind))?
            .is_some();
        view.pull(leaf, platform.clone()).await.map_err(|kind| match kind {
            PackageErrorKind::NotFound | PackageErrorKind::NoBuildForPlatform { .. } => {
                export.not_found(format!("platform {platform} of '{leaf}'"))
            }
            kind => peel_missing(Error::package(leaf.clone(), kind)),
        })?;
        self.carry_package(export, view, leaf, &platform, dispatches).await?;
        Ok(ImportedPlatform {
            platform,
            digest,
            status: if present {
                ImportPlatformStatus::Present
            } else {
                ImportPlatformStatus::Materialized
            },
        })
    }

    /// Carries the referrers of `leaf` and of each package in its dependency closure into the home and links them
    /// from that package, so `ocx clean` keeps and collects them with it.
    async fn carry_package(
        &self,
        export: &ExportDir,
        view: &Self,
        leaf: &PackageRef,
        platform: &Platform,
        dispatches: &[Digest],
    ) -> Result<()> {
        let mut pending = vec![(leaf.clone(), dispatches.to_vec())];
        let mut visited = HashSet::new();
        while let Some((reference, mut subjects)) = pending.pop() {
            let failed = |kind| Error::package(reference.clone(), kind);
            let resolved = view.resolve(&reference, platform.clone()).await.map_err(failed)?;
            if !visited.insert(resolved.pinned.strip_advisory()) {
                continue;
            }
            let Some(info) = view.find_plain(&resolved.pinned).await.map_err(failed)? else {
                continue;
            };
            subjects.extend(
                resolved
                    .chain
                    .iter()
                    .filter(|blob| matches!(blob.role, ChainRole::Index | ChainRole::Manifest))
                    .map(|blob| blob.identifier.digest()),
            );
            let package = resolved.pinned.as_identifier();
            let mut links = Vec::new();
            for digest in self
                .carry_referrers(export, view, package.registry(), &subjects)
                .await?
            {
                links.push(
                    PinnedPackageRef::try_from(package.clone_with_digest(digest))
                        .map_err(|_| export.invalid(format!("'{package}' cannot be pinned")))?,
                );
            }
            super::common::reference_manager(self.file_structure())
                .link_blobs(&info.dir().content(), &links)
                .await
                .map_err(crate::Error::from)?;
            let metadata = load_config_metadata(view.index(), &resolved.pinned, &resolved.final_manifest)
                .await
                .map_err(failed)?;
            pending.extend(
                metadata
                    .dependencies()
                    .iter()
                    .map(|dependency| (dependency.identifier.as_identifier().clone(), Vec::new())),
            );
        }
        Ok(())
    }

    /// Copies what `view`'s lookup holds of the referrer trees of `subjects`, one package's worth under one set of
    /// limits, and returns the blobs to keep. A referrer auto-verify accepted is marked for signer checks, every
    /// other one only as carried, so an untrusted export cannot fill the list a signer check reads.
    async fn carry_referrers(
        &self,
        export: &ExportDir,
        view: &Self,
        registry: &str,
        subjects: &[Digest],
    ) -> Result<Vec<Digest>> {
        let accepted = |subject: &Digest| {
            view.auto_verify()
                .map(|verify| verify.accepted_referrers(registry, subject))
                .unwrap_or_default()
        };
        // Subjects with an accepted signature first, so another one's junk cannot use up the limits before them.
        let mut subjects = subjects.to_vec();
        let mut listed = HashSet::new();
        subjects.retain(|subject| listed.insert(subject.clone()));
        subjects.sort_by_key(|subject| accepted(subject).is_empty());
        let mut carry = Carry::default();
        carry
            .walk(
                view.blob_lookup(),
                &export.shown,
                self.file_structure().blobs.root(),
                registry,
                &subjects,
                &accepted,
                &SIGNATURE_ARTIFACT_TYPES,
            )
            .await?;
        Ok(carry.kept)
    }
}

/// Depth of the referrer trees carried for one package.
const MAX_CARRIED_DEPTH: usize = 8;

/// Limits on the referrer trees carried for one package; past one, the rest is skipped with a warning.
#[derive(Debug, Clone, Copy)]
struct CarryLimits {
    referrers: usize,
    names: usize,
    manifest_bytes: u64,
    bytes: u64,
}

impl Default for CarryLimits {
    fn default() -> Self {
        Self {
            referrers: MAX_REFERRERS_PER_SUBJECT,
            names: 4096,
            manifest_bytes: 256 * 1024,
            bytes: 1 << 30,
        }
    }
}

/// What carrying one package's referrers has used of its limits, and what it kept.
#[derive(Default)]
struct Carry {
    limits: CarryLimits,
    referrers: usize,
    names: usize,
    bytes: u64,
    /// Ends a cycle and copies a referrer listed twice once.
    seen: HashSet<Digest>,
    /// Every kept referrer, its blobs and the subjects they hang from.
    kept: Vec<Digest>,
}

impl Carry {
    /// Copies the referrers `lookup` lists for `roots`, and the referrers of those, into `home`, one depth at a time.
    ///
    /// Every referrer whose manifest names its subject is copied, whatever its type. The cap counts only such
    /// candidates, never raw marker names, and takes at each depth the accepted ones first, then those typed in
    /// `preferred_types`, so junk names or junk-typed referrers cannot push a signature past the cap.
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller and the tests, each argument a different thing"
    )]
    async fn walk(
        &mut self,
        lookup: &BlobLookup,
        export_dir: &Path,
        home: &Path,
        registry: &str,
        roots: &[Digest],
        accepted: &(dyn Fn(&Digest) -> Vec<Digest> + Sync),
        preferred_types: &[&str],
    ) -> Result<()> {
        let mut level = roots.to_vec();
        for _ in 0..MAX_CARRIED_DEPTH {
            let mut next = Vec::new();
            let mut found = Vec::new();
            for subject in &level {
                let accepted = accepted(subject);
                for (preferred, referrer, image) in self
                    .candidates(lookup, export_dir, registry, subject, preferred_types)
                    .await?
                {
                    let accepted = accepted.contains(&referrer);
                    found.push((accepted, preferred, subject, referrer, image));
                }
            }
            // Stable, so listing order holds within a rank.
            found.sort_by_key(|&(accepted, preferred, ..)| (!accepted, !preferred));
            for (accepted, _, subject, referrer, image) in found {
                if !self.seen.insert(referrer.clone()) {
                    continue;
                }
                if self.referrers >= self.limits.referrers {
                    log::warn!(
                        "more than {} referrers of one package in the export; the rest are ignored",
                        self.limits.referrers
                    );
                    return Ok(());
                }
                self.referrers += 1;
                let mut blobs = Vec::with_capacity(image.layers.len() + 2);
                blobs.push(referrer.clone());
                for descriptor in std::iter::once(&image.config).chain(&image.layers) {
                    match Digest::try_from(descriptor.digest.as_str()) {
                        Ok(digest) => blobs.push(digest),
                        Err(error) => log::warn!("referrer {referrer} lists an unreadable digest: {error}"),
                    }
                }
                let mut complete = true;
                for blob in &blobs {
                    let cap = self.limits.bytes.saturating_sub(self.bytes).min(MAX_REFERRER_BYTES);
                    let Some(size) = copy_into_home(lookup, export_dir, home, registry, blob, cap).await? else {
                        if cap < MAX_REFERRER_BYTES {
                            log::warn!("referrer {referrer} not kept: past {} bytes copied", self.limits.bytes);
                        }
                        complete = false;
                        break;
                    };
                    self.bytes += size;
                    self.kept.push(blob.clone());
                }
                if !complete {
                    continue;
                }
                // Only the referrer manifest itself being accepted earns the signer-check marker: a layer or
                // config blob shared with an accepted referrer proves nothing about this manifest.
                let write = if accepted {
                    markers::write_marker
                } else {
                    markers::write_carried
                };
                let (at, registry, marked, named) = (
                    home.to_path_buf(),
                    registry.to_owned(),
                    subject.clone(),
                    referrer.clone(),
                );
                tokio::task::spawn_blocking(move || write(&at, &registry, &marked, &named))
                    .await
                    .map_err(|join| crate::error::join_error(PathBuf::new(), join))?
                    .map_err(|error| lookup_error(export_dir, error))?;
                // The subject holds the marker, so it lives as long as the referrer.
                self.kept.push(subject.clone());
                next.push(referrer);
            }
            if next.is_empty() {
                return Ok(());
            }
            level = next;
        }
        for subject in &level {
            let listing = lookup
                .referrers(registry, subject)
                .await
                .map_err(|error| lookup_error(export_dir, error))?;
            if !listing.digests.is_empty() {
                log::warn!("referrers more than {MAX_CARRIED_DEPTH} deep below {subject} are ignored");
                break;
            }
        }
        Ok(())
    }

    /// The listed referrers of `subject` whose manifest names it, each with whether its type is preferred.
    async fn candidates(
        &mut self,
        lookup: &BlobLookup,
        export_dir: &Path,
        registry: &str,
        subject: &Digest,
        preferred_types: &[&str],
    ) -> Result<Vec<(bool, Digest, ocx_oci::ImageManifest)>> {
        let mut listed = lookup
            .referrers(registry, subject)
            .await
            .map_err(|error| lookup_error(export_dir, error))?
            .digests;
        let left = self.limits.names.saturating_sub(self.names);
        if listed.len() > left {
            log::warn!(
                "more than {} referrer markers in the export; the rest are ignored",
                self.limits.names
            );
            listed.truncate(left);
        }
        self.names += listed.len();
        let mut found = Vec::new();
        for referrer in listed {
            // A candidate that is absent, corrupt or does not name `subject` is untrusted input: skipped, never fatal.
            let manifest = match lookup
                .read_metadata(registry, &referrer, self.limits.manifest_bytes)
                .await
            {
                Ok(Some(bytes)) => serde_json::from_slice::<Manifest>(&bytes).ok(),
                Ok(None) => {
                    let stored = lookup.open_stream(registry, &referrer).await.ok().flatten();
                    if stored.is_some_and(|stream| stream.size > self.limits.manifest_bytes) {
                        log::warn!(
                            "skipping referrer {referrer}: its manifest exceeds {} bytes",
                            self.limits.manifest_bytes
                        );
                    }
                    None
                }
                Err(error) => {
                    log::warn!("skipping referrer {referrer} of {subject}: {error}");
                    None
                }
            };
            let image = match manifest {
                Some(Manifest::Image(image)) => image,
                Some(Manifest::ImageIndex(_)) => {
                    log::warn!("referrer {referrer} of {subject} is an image index; it is not imported");
                    continue;
                }
                None => continue,
            };
            if image.subject.as_ref().map(|named| named.digest.as_str()) != Some(subject.to_string().as_str()) {
                continue;
            }
            // The OCI rule: an absent `artifactType` is the config media type.
            let artifact_type = image
                .artifact_type
                .as_deref()
                .unwrap_or(image.config.media_type.as_str());
            found.push((preferred_types.contains(&artifact_type), referrer, image));
        }
        Ok(found)
    }
}

/// [`Carry::walk`] from one subject under fresh `limits`.
#[cfg(test)]
#[expect(
    clippy::too_many_arguments,
    reason = "`Carry::walk` with one subject, the tests its only callers"
)]
async fn copy_referrers(
    limits: CarryLimits,
    lookup: &BlobLookup,
    export_dir: &Path,
    home: &Path,
    registry: &str,
    subject: &Digest,
    accepted: &[Digest],
    preferred_types: &[&str],
) -> Result<()> {
    let accepted = |_: &Digest| accepted.to_vec();
    Carry {
        limits,
        ..Default::default()
    }
    .walk(
        lookup,
        export_dir,
        home,
        registry,
        std::slice::from_ref(subject),
        &accepted,
        preferred_types,
    )
    .await
}

/// Puts one verified referrer blob from `lookup` into the home and returns its size; `None` when no source holds a
/// good copy of at most `cap` bytes.
async fn copy_into_home(
    lookup: &BlobLookup,
    export_dir: &Path,
    home: &Path,
    registry: &str,
    digest: &Digest,
    cap: u64,
) -> Result<Option<u64>> {
    let bytes = match lookup.read_metadata(registry, digest, cap).await {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(None),
        Err(error) => {
            log::warn!("referrer blob {digest} not copied: {error}");
            return Ok(None);
        }
    };
    let size = bytes.len() as u64;
    write_blob_to_home(export_dir, home, registry, digest, bytes).await?;
    Ok(Some(size))
}

/// Writes `bytes` as `digest`'s blob in the home; the writer rejects bytes that do not hash to it.
async fn write_blob_to_home(
    export_dir: &Path,
    home: &Path,
    registry: &str,
    digest: &Digest,
    bytes: Vec<u8>,
) -> Result<()> {
    let (home, registry) = (home.to_path_buf(), registry.to_owned());
    let digest = digest.clone();
    tokio::task::spawn_blocking(move || {
        let mut writer = BlobWriter::root_for(&home, &registry, &digest, Some(bytes.len() as u64))?;
        writer.write(&bytes).map_err(|source| LookupError::Io {
            path: home.clone(),
            source,
        })?;
        writer.finish().map(drop)
    })
    .await
    .map_err(|join| crate::error::join_error(Path::new(""), join))?
    .map_err(|error| lookup_error(export_dir, error))
}

/// An export index read the store refused (over the cap, not a regular file) is an invalid export (65); every
/// other index failure keeps its own classification.
fn index_read_error(export: &ExportDir, error: ocx_index::error::Error) -> Error {
    match error {
        ocx_index::error::Error::File(ref file) if file.cause.kind() == std::io::ErrorKind::InvalidInput => {
            export.invalid(error.to_string())
        }
        other => other.into(),
    }
}

/// Refuses a symlink or any non-regular, non-directory entry under the export's `index/`, and a tree larger
/// than `MAX_INDEX_ENTRIES`: the export directory is untrusted, and a link would read outside it.
fn check_index_tree(dir: &Path) -> std::io::Result<Option<String>> {
    check_index_tree_capped(dir, MAX_INDEX_ENTRIES)
}

fn check_index_tree_capped(dir: &Path, cap: usize) -> std::io::Result<Option<String>> {
    // `read_dir` follows a link, so the root is checked on its own: a linked `index` would walk, and later read,
    // a tree outside the export.
    match std::fs::symlink_metadata(dir.join("index")) {
        Ok(metadata) if !metadata.is_dir() => return Ok(Some("its index is a link or not a directory".to_string())),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let mut pending = vec![dir.join("index")];
    let mut seen = 0usize;
    while let Some(current) = pending.pop() {
        let entries = match std::fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && current == dir.join("index") => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            seen += 1;
            if seen > cap {
                return Ok(Some(format!("its index lists more than {cap} entries")));
            }
            let file_type = entry.file_type()?;
            let path = entry.path();
            if file_type.is_dir() {
                // `locks` holds the writer's own lock files, never index content.
                if !(current == dir.join("index") && entry.file_name() == "locks") {
                    pending.push(path);
                }
            } else if !file_type.is_file() {
                return Ok(Some(format!(
                    "'{}' is a link or not a regular file",
                    path.strip_prefix(dir).unwrap_or(&path).display()
                )));
            }
        }
    }
    Ok(None)
}

/// Ceiling on entries in an export's index, which bounds the walk and the repository listing.
const MAX_INDEX_ENTRIES: usize = 1 << 16;

/// The export's index for `registry` as a source `import_tags` reads dispatch objects and the root from.
fn export_source(input: &Path, registry: &str) -> Result<Index> {
    let root = std::path::absolute(input.join("index").join(ocx_store::file_structure::slugify(registry)))
        .map_err(|error| Error::InternalFile(input.to_path_buf(), error))?;
    let url = file_url(&root);
    Ok(Index::from_source(OcxIndex::new(OcxIndexConfig {
        transport: Box::new(FileIndexTransport::new(url.clone(), root)),
        base_url: url,
        namespace: registry.to_owned(),
        client: ocx_oci::ClientBuilder::new().build(),
        allow_yanked: true,
        trusted_hosts: Vec::new(),
        insecure_hosts: Vec::new(),
        proxy_rules: ocx_oci::ssrf::proxy_rules(),
    })))
}

/// The leaf each requested platform selects from `index`.
fn select_leaves(
    export: &ExportDir,
    identifier: &PackageRef,
    index: &ocx_oci::ImageIndex,
    platforms: &[Platform],
) -> Result<Vec<(Digest, Platform)>> {
    let mut candidates = Vec::with_capacity(index.manifests.len());
    for entry in &index.manifests {
        let digest = Digest::try_from(entry.digest.as_str())
            .map_err(|error| export.invalid(format!("'{identifier}' lists an unreadable digest: {error}")))?;
        if let Ok(platform) = Platform::try_from(entry.platform.clone()) {
            candidates.push((digest, platform));
        }
    }
    let mut leaves = Vec::with_capacity(platforms.len());
    for platform in platforms {
        match ocx_oci::select_best(platform, &candidates) {
            Selection::Found(digest) => {
                let offered = candidates
                    .iter()
                    .find(|(candidate, _)| *candidate == digest)
                    .map_or_else(|| platform.clone(), |(_, offered)| offered.clone());
                leaves.push((digest, offered));
            }
            Selection::Ambiguous(_) => {
                return Err(export.not_found(format!("one platform matching {platform} of '{identifier}'")));
            }
            Selection::None => return Err(export.not_found(format!("platform {platform} of '{identifier}'"))),
        }
    }
    Ok(leaves)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ocx_exit::{ClassifyExitCode, ExitCode};
    use ocx_index::{IndexOperation, TagStatus};
    use ocx_oci::PackageRef;
    use ocx_oci::blob_lookup::{BlobLookup, blob_dir_path};
    use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
    use tempfile::TempDir;

    use super::*;
    use crate::Error;
    use crate::test_support::export_fixture::{
        Package, REGISTRY, REPO, linux_amd64, offline_manager, online_manager, tagged,
    };

    /// A local index with no configuration over the manager's index store.
    fn bare_local_index(manager: &PackageManager) -> LocalIndex {
        LocalIndex::new(LocalConfig {
            index_store: manager.effective_index_store(),
        })
    }

    /// Auto-verify reads declared publishers off the view's index, and only a registry the configuration serves with
    /// an index reads as published: a view over a bare local index drops the publisher round.
    #[test]
    fn the_import_view_keeps_the_callers_configured_index_namespaces() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let manager = offline_manager(home.path());
        let configured =
            bare_local_index(&manager).with_index_namespaces(std::collections::HashSet::from([REGISTRY.to_owned()]));

        let view = manager.import_view(&configured, export.path(), REGISTRY);
        assert_eq!(view.index().source_kind_for(REGISTRY), ocx_index::SourceKind::Published);

        let bare = manager.import_view(&bare_local_index(&manager), export.path(), REGISTRY);
        assert_eq!(bare.index().source_kind_for(REGISTRY), ocx_index::SourceKind::Derived);
    }

    fn request(dir: &std::path::Path, packages: Vec<PackageRef>) -> ImportRequest {
        ImportRequest {
            input: dir.to_path_buf(),
            packages,
            platforms: vec![linux_amd64()],
        }
    }

    /// An offline home under `home` whose client records every request it is asked to make.
    fn dialling_home(home: &std::path::Path) -> (PackageManager, StubTransportData) {
        let data = StubTransportData::new();
        let client = ocx_oci::Client::with_transport(Box::new(StubTransport::new(data.clone())));
        let manager = PackageManager::new(
            offline_manager(home).file_structure().clone(),
            offline_manager(home).index().clone(),
            Some(client),
            REGISTRY,
        )
        .with_blob_lookup(Arc::new(BlobLookup::default()));
        (manager, data)
    }

    async fn pinned_in_home(manager: &PackageManager) -> Option<ocx_oci::Digest> {
        manager
            .index()
            .fetch_manifest_digest(&tagged(), IndexOperation::Query)
            .await
            .unwrap()
    }

    /// The exit code of the first classified cause: a shared pull error classifies `None` itself and leaves the
    /// verdict to the chain walk.
    fn chain_exit_code(error: &Error) -> Option<ExitCode> {
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
        while let Some(current) = cause {
            let code = match (
                current.downcast_ref::<crate::error::PackageErrorKind>(),
                current.downcast_ref::<Error>(),
            ) {
                (Some(crate::error::PackageErrorKind::Internal(inner)), _) => inner.classify(),
                (Some(kind), _) => kind.classify(),
                (None, Some(inner)) => inner.classify(),
                (None, None) => None,
            };
            if code.is_some() {
                return code;
            }
            cause = current.source();
        }
        None
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn no_marker_is_invalid() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();

        let error = offline_manager(home.path())
            .import(
                request(export.path(), Vec::new()),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("a directory without ocx-export.json is not an export");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert_eq!(error.classify(), Some(ExitCode::DataError));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn catalog_mismatch_invalid() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;
        let root = export
            .path()
            .join("index")
            .join(REGISTRY)
            .join("p")
            .join(format!("{REPO}.json"));
        let mut bytes = std::fs::read(&root).unwrap();
        bytes.push(b'\n');
        std::fs::write(&root, bytes).unwrap();

        let error = offline_manager(home.path())
            .import(
                request(export.path(), Vec::new()),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("the root no longer hashes to its catalog entry");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert!(pinned_in_home(&offline_manager(home.path())).await.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn missing_platform_named() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        Package::layerless().write_export_dir(export.path(), false).await;
        let mut arm = request(export.path(), Vec::new());
        arm.platforms = vec!["linux/arm64".parse().unwrap()];

        let error = offline_manager(home.path())
            .import(arm, bare_local_index(&offline_manager(home.path())))
            .await
            .expect_err("the export holds linux/amd64 only");

        assert!(matches!(error, Error::ExportNotFound { .. }), "{error}");
        assert_eq!(error.classify(), Some(ExitCode::NotFound));
        assert!(
            error.to_string().contains("linux/arm64"),
            "the message names the platform: {error}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn never_dials() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        Package::layerless().write_export_dir(export.path(), false).await;
        let (manager, dialled) = dialling_home(home.path());

        let outcome = manager
            .import(request(export.path(), Vec::new()), bare_local_index(&manager))
            .await
            .unwrap();

        assert_eq!(outcome.items.len(), 1);
        assert!(
            dialled.read().calls.is_empty(),
            "import made requests: {:?}",
            dialled.read().calls
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn import_never_resolves_export_repository_host() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        Package::layerless().write_export_dir(export.path(), false).await;
        let (manager, dialled) = dialling_home(home.path());

        manager
            .import(request(export.path(), Vec::new()), bare_local_index(&manager))
            .await
            .unwrap();

        let routed = manager.index().route(&tagged()).await.unwrap();
        assert_eq!(
            routed.registry(),
            REGISTRY,
            "the pin routes to this registry, never the export root's pointer (ghcr.io)"
        );
        assert!(dialled.read().calls.is_empty());
    }

    /// An archive of the export directory built from `package`, named `name` under `work`.
    async fn archive_of(work: &std::path::Path, package: &Package, name: &str) -> std::path::PathBuf {
        let directory = work.join("export");
        package.write_export_dir(&directory, false).await;
        let archive = work.join(name);
        crate::tasks::export_archive::pack(&directory, &archive).await.unwrap();
        archive
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn archive_file_imports_like_its_directory() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let package = Package::layerless();
        let archive = archive_of(work.path(), &package, "bundle.tar").await;
        let manager = offline_manager(home.path());

        let outcome = manager
            .import(request(&archive, Vec::new()), bare_local_index(&manager))
            .await
            .unwrap();

        assert_eq!(outcome.items.len(), 1);
        assert_eq!(pinned_in_home(&manager).await, Some(package.dispatch));
        let scratch: Vec<_> = std::fs::read_dir(manager.file_structure().temp.root())
            .map(|entries| entries.collect())
            .unwrap_or_default();
        assert!(scratch.is_empty(), "the unpacked export is discarded: {scratch:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn archive_without_a_marker_names_the_archive() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let empty = work.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(empty.join("note.txt"), b"not an export").unwrap();
        let archive = work.path().join("bundle.tar");
        crate::tasks::export_archive::pack(&empty, &archive).await.unwrap();

        let manager = offline_manager(home.path());
        let error = manager
            .import(request(&archive, Vec::new()), bare_local_index(&manager))
            .await
            .expect_err("an archive without ocx-export.json is not an export");

        match &error {
            Error::ExportDirInvalid { dir, .. } => assert_eq!(dir, &archive, "{error}"),
            other => panic!("expected ExportDirInvalid, got {other}"),
        }
        let scratch_root = manager.file_structure().temp.root().to_string_lossy().into_owned();
        assert!(
            !error.to_string().contains(&scratch_root),
            "the scratch path leaked: {error}"
        );
    }

    #[test]
    fn an_archive_failure_of_the_machine_keeps_its_exit_code() {
        let archive = std::path::Path::new("/exports/bundle.tar");
        let denied = ocx_util::archive::Error::Io {
            path: "/home/temp/import".into(),
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        };
        let malformed = ocx_util::archive::Error::Tar(std::io::Error::other("bad block"));

        let kept = archive_error(archive, denied);
        let named = archive_error(archive, malformed);

        assert!(matches!(kept, Error::Archive(_)), "{kept}");
        assert_eq!(kept.classify(), Some(ExitCode::IoError));
        assert!(
            matches!(&named, Error::ExportArchiveInvalid { archive: shown, .. } if shown == archive),
            "{named}"
        );
        assert_eq!(named.classify(), Some(ExitCode::DataError));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_that_is_not_an_archive_names_the_file() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let garbage = work.path().join("garbage.tar");
        std::fs::write(&garbage, b"this is not a tar archive at all, just text").unwrap();

        let error = offline_manager(home.path())
            .import(
                request(&garbage, Vec::new()),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("garbage bytes are not an export");

        match &error {
            Error::ExportArchiveInvalid { archive, .. } => assert_eq!(archive, &garbage, "{error}"),
            other => panic!("expected ExportArchiveInvalid, got {other}"),
        }
        assert_eq!(error.classify(), Some(ExitCode::DataError));
        assert!(
            std::error::Error::source(&error).is_some(),
            "the archive error stays on the chain"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_project_import_of_a_file_that_is_not_an_archive_names_the_file() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let garbage = work.path().join("garbage.tar");
        std::fs::write(&garbage, b"this is not a tar archive at all, just text").unwrap();
        let manager = offline_manager(home.path());

        let error = manager
            .import_project(
                project_request(&garbage, &Package::layerless(), None),
                bare_local_index(&manager),
            )
            .await
            .expect_err("garbage bytes are not an export");

        match &error {
            Error::ExportArchiveInvalid { archive, .. } => assert_eq!(archive, &garbage, "{error}"),
            other => panic!("expected ExportArchiveInvalid, got {other}"),
        }
        assert_eq!(error.classify(), Some(ExitCode::DataError));
        let scratch_root = manager.file_structure().temp.root().to_string_lossy().into_owned();
        assert!(!error.to_string().contains(&scratch_root), "{error}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn archive_naming_a_missing_registry_names_the_archive() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let archive = archive_of(work.path(), &Package::layerless(), "bundle.tar").await;
        let absent = PackageRef::new_registry(REPO, "other.example").clone_with_tag("1");

        let error = offline_manager(home.path())
            .import(
                request(&archive, vec![absent]),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("the export holds no such registry");

        match &error {
            Error::ExportNotFound { dir, .. } => assert_eq!(dir, &archive, "{error}"),
            other => panic!("expected ExportNotFound, got {other}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn content_before_pins() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        // The layer archive is listed by the manifest and absent from `blobs/`.
        Package::new().write_export_dir(export.path(), false).await;

        let error = offline_manager(home.path())
            .import(
                request(export.path(), Vec::new()),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("a blob no source holds");

        assert!(matches!(error, Error::ExportNotFound { .. }), "{error}");
        assert!(
            pinned_in_home(&offline_manager(home.path())).await.is_none(),
            "no pin is written before the content is in the home"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn failed_package_commits_nothing() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;
        let config = ocx_oci::blob_lookup::blob_data_path(&export.path().join("blobs"), REGISTRY, &package.config);
        std::fs::write(&config, b"corrupt").unwrap();

        let error = offline_manager(home.path())
            .import(
                request(export.path(), Vec::new()),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("a corrupt blob directory copy with no clean copy anywhere");

        assert_eq!(chain_exit_code(&error), Some(ExitCode::DataError), "{error}");
        assert!(pinned_in_home(&offline_manager(home.path())).await.is_none());
    }

    /// A home pinning `TAG` to the layered package while the export carries the layerless one.
    async fn home_pinned_elsewhere(home: &std::path::Path) -> Package {
        let other = Package::new();
        let manager = online_manager(home, other.source());
        manager
            .index()
            .fetch_manifest(&tagged(), IndexOperation::Resolve)
            .await
            .unwrap()
            .expect("the source serves the tag");
        other
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn conflict_materializes_nothing_exits_zero() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let other = home_pinned_elsewhere(home.path()).await;
        Package::layerless().write_export_dir(export.path(), false).await;

        let outcome = offline_manager(home.path())
            .import(
                request(export.path(), Vec::new()),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect("a conflict is a report row, not an error");

        let tags = outcome.items[0].tags.as_ref().expect("tag rows");
        assert_eq!(tags[0].status, TagStatus::Conflict);
        assert_eq!(tags[0].home_digest, Some(other.dispatch.clone()));
        assert!(
            outcome.items[0].platforms.is_empty(),
            "a conflict tag materializes nothing"
        );
        assert_eq!(
            pinned_in_home(&offline_manager(home.path())).await,
            Some(other.dispatch)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn named_package_replaces() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let other = home_pinned_elsewhere(home.path()).await;
        let exported = Package::layerless();
        exported.write_export_dir(export.path(), false).await;
        let named = PackageRef::new_registry(REPO, REGISTRY);

        let outcome = offline_manager(home.path())
            .import(
                request(export.path(), vec![named]),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .unwrap();

        let tags = outcome.items[0].tags.as_ref().expect("tag rows");
        assert_eq!(tags[0].status, TagStatus::Replaced);
        assert_eq!(tags[0].home_digest, Some(other.dispatch));
        assert_eq!(
            pinned_in_home(&offline_manager(home.path())).await,
            Some(exported.dispatch)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn failed_verify_writes_no_markers() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;
        // A marker whose referrer manifest the export does not carry: nothing proves it names the subject.
        let planted = blob_dir_path(&export.path().join("blobs"), REGISTRY, &package.leaf).join("referrers");
        std::fs::create_dir_all(&planted).unwrap();
        std::fs::write(planted.join(format!("sha256-{}", "e".repeat(64))), b"").unwrap();
        let manager = offline_manager(home.path());

        manager
            .import(request(export.path(), Vec::new()), bare_local_index(&manager))
            .await
            .unwrap();

        let home_blobs = manager.file_structure().blobs.root().to_path_buf();
        assert!(
            !blob_dir_path(&home_blobs, REGISTRY, &package.leaf)
                .join("referrers")
                .is_dir(),
            "a marker auto-verify did not accept never reaches the home"
        );
    }

    /// Limits small enough to overrun with a handful of files, each written through the synced writers.
    fn few() -> CarryLimits {
        CarryLimits {
            referrers: 4,
            names: 8,
            ..Default::default()
        }
    }

    /// A signature-shaped referrer of `package`'s leaf, its manifest and empty config written into `blobs`.
    async fn write_referrer(blobs: &std::path::Path, package: &Package) -> (Digest, Digest) {
        write_typed_referrer(
            blobs,
            package,
            ocx_oci::referrer::media_types::COSIGN_SIG_ARTIFACT_TYPE,
            0,
        )
        .await
    }

    /// A referrer of `package`'s leaf declaring `artifact_type`; `nonce` varies the digest.
    async fn write_typed_referrer(
        blobs: &std::path::Path,
        package: &Package,
        artifact_type: &str,
        nonce: usize,
    ) -> (Digest, Digest) {
        let store = ocx_store::file_structure::BlobStore::new(blobs.to_path_buf());
        let config_bytes = b"{}".to_vec();
        let config = ocx_oci::Algorithm::Sha256.hash(&config_bytes);
        let manifest = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","artifactType":"{artifact_type}","config":{{"mediaType":"application/vnd.oci.empty.v1+json","digest":"{config}","size":2}},"layers":[],"annotations":{{"nonce":"{nonce}"}},"subject":{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"{}","size":{}}}}}"#,
            package.leaf,
            package.leaf_bytes.len()
        )
        .into_bytes();
        let referrer = ocx_oci::Algorithm::Sha256.hash(&manifest);
        store.write_blob(REGISTRY, &config, &config_bytes).await.unwrap();
        store.write_blob(REGISTRY, &referrer, &manifest).await.unwrap();
        (referrer, config)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn junk_typed_referrers_past_the_cap_do_not_hide_a_signature() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let mut junk = Vec::new();
        for index in 0..few().referrers + 2 {
            let (digest, _) = write_typed_referrer(&blobs, &package, "application/x-junk", index).await;
            markers::write_marker(&blobs, REGISTRY, &package.leaf, &digest).unwrap();
            junk.push(digest);
        }
        // Listed after every junk name, so a cap that counted them would stop first.
        let mut nonce = 0;
        let referrer = loop {
            let (digest, _) = write_typed_referrer(
                &blobs,
                &package,
                ocx_oci::referrer::media_types::COSIGN_SIG_ARTIFACT_TYPE,
                nonce,
            )
            .await;
            if junk.iter().all(|other| other.to_string() < digest.to_string()) {
                break digest;
            }
            nonce += 1;
        };
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &referrer).unwrap();
        let lookup = BlobLookup::new(vec![blobs], None);

        copy_referrers(
            few(),
            &lookup,
            export.path(),
            home.path(),
            REGISTRY,
            &package.leaf,
            std::slice::from_ref(&referrer),
            &SIGNATURE_ARTIFACT_TYPES,
        )
        .await
        .unwrap();

        let listed = markers::read_markers(home.path(), REGISTRY, &package.leaf, 4096).unwrap();
        assert_eq!(
            listed.digests,
            vec![referrer],
            "the cap counts accepted-type candidates only"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_carried_referrer_of_any_type_reaches_the_home_blobs() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let (referrer, config) = write_typed_referrer(&blobs, &package, "application/vnd.example.sbom+json", 0).await;
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &referrer).unwrap();
        let lookup = BlobLookup::new(vec![blobs], None);

        copy_referrers(
            CarryLimits::default(),
            &lookup,
            export.path(),
            home.path(),
            REGISTRY,
            &package.leaf,
            &[],
            &SIGNATURE_ARTIFACT_TYPES,
        )
        .await
        .unwrap();

        for digest in [&referrer, &config] {
            assert!(
                blob_dir_path(home.path(), REGISTRY, digest).join("data").is_file(),
                "a non-signature referrer and its blobs land in the home: {digest}"
            );
        }
        let listed = markers::read_markers(home.path(), REGISTRY, &package.leaf, 4096).unwrap();
        assert!(listed.digests.is_empty(), "an unaccepted referrer earns no marker");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn junk_markers_past_the_cap_do_not_hide_a_real_referrer() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let (referrer, _) = write_referrer(&blobs, &package).await;
        // Sorted ahead of the real referrer, and more of them than the cap allows.
        for index in 0..few().referrers + 2 {
            let junk = Digest::try_from(format!("sha256:{index:064x}")).unwrap();
            markers::write_marker(&blobs, REGISTRY, &package.leaf, &junk).unwrap();
        }
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &referrer).unwrap();
        let lookup = BlobLookup::new(vec![blobs], None);

        copy_referrers(
            few(),
            &lookup,
            export.path(),
            home.path(),
            REGISTRY,
            &package.leaf,
            std::slice::from_ref(&referrer),
            &SIGNATURE_ARTIFACT_TYPES,
        )
        .await
        .unwrap();

        let listed = markers::read_markers(home.path(), REGISTRY, &package.leaf, 4096).unwrap();
        assert_eq!(
            listed.digests,
            vec![referrer],
            "the cap counts filtered candidates, not raw names"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn marker_needs_the_referrer_manifest_itself_accepted() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let (referrer, config) = write_referrer(&blobs, &package).await;
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &referrer).unwrap();
        let lookup = BlobLookup::new(vec![blobs], None);

        // Auto-verify accepted a blob this manifest merely lists, not the manifest.
        copy_referrers(
            CarryLimits::default(),
            &lookup,
            export.path(),
            home.path(),
            REGISTRY,
            &package.leaf,
            &[config],
            &SIGNATURE_ARTIFACT_TYPES,
        )
        .await
        .unwrap();

        let listed = markers::read_markers(home.path(), REGISTRY, &package.leaf, 4096).unwrap();
        assert!(listed.digests.is_empty(), "no marker for a referrer nothing accepted");
        assert!(
            blob_dir_path(home.path(), REGISTRY, &referrer).join("data").is_file(),
            "its blobs still land in the home"
        );

        copy_referrers(
            CarryLimits::default(),
            &lookup,
            export.path(),
            home.path(),
            REGISTRY,
            &package.leaf,
            std::slice::from_ref(&referrer),
            &SIGNATURE_ARTIFACT_TYPES,
        )
        .await
        .unwrap();

        let listed = markers::read_markers(home.path(), REGISTRY, &package.leaf, 4096).unwrap();
        assert_eq!(listed.digests, vec![referrer]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn junk_is_carried_and_never_listed_for_a_signer_check() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let (signature, _) = write_referrer(&blobs, &package).await;
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &signature).unwrap();
        for index in 0..few().referrers + 2 {
            let (digest, _) = write_typed_referrer(&blobs, &package, "application/x-junk", index).await;
            markers::write_marker(&blobs, REGISTRY, &package.leaf, &digest).unwrap();
        }
        let lookup = BlobLookup::new(vec![blobs], None);

        copy_referrers(
            few(),
            &lookup,
            export.path(),
            home.path(),
            REGISTRY,
            &package.leaf,
            std::slice::from_ref(&signature),
            &SIGNATURE_ARTIFACT_TYPES,
        )
        .await
        .unwrap();

        let listed = markers::read_markers(home.path(), REGISTRY, &package.leaf, 4096).unwrap();
        assert_eq!(listed.digests, vec![signature]);
        let carried = markers::read_carried(home.path(), REGISTRY, &package.leaf, 4096).unwrap();
        assert_eq!(carried.digests.len(), few().referrers - 1, "one limit over both");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn junk_on_one_subject_does_not_drop_the_accepted_signature_on_another() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        for index in 0..few().referrers + 2 {
            let (digest, _) = write_typed_referrer(&blobs, &package, "application/x-junk", index).await;
            markers::write_marker(&blobs, REGISTRY, &package.leaf, &digest).unwrap();
        }
        let other = Package {
            leaf: package.dispatch.clone(),
            ..Package::layerless()
        };
        let (signature, _) = write_referrer(&blobs, &other).await;
        markers::write_marker(&blobs, REGISTRY, &other.leaf, &signature).unwrap();
        let lookup = BlobLookup::new(vec![blobs], None);
        let accepted = |subject: &Digest| {
            if *subject == other.leaf {
                vec![signature.clone()]
            } else {
                Vec::new()
            }
        };

        let subjects = [package.leaf.clone(), other.leaf.clone()];
        Carry {
            limits: few(),
            ..Default::default()
        }
        .walk(&lookup, export.path(), home.path(), REGISTRY, &subjects, &accepted, &[])
        .await
        .unwrap();

        let listed = markers::read_markers(home.path(), REGISTRY, &other.leaf, 4096).unwrap();
        assert_eq!(listed.digests, vec![signature.clone()]);
    }

    /// Production's limits, so a change to one is a decision.
    #[test]
    fn the_default_carry_limits() {
        let limits = CarryLimits::default();
        assert_eq!(
            (limits.referrers, limits.names, limits.manifest_bytes, limits.bytes),
            (256, 4096, 256 * 1024, 1 << 30)
        );
    }

    /// Whether carrying under `limits` puts `digest` into `home`.
    async fn carries(limits: CarryLimits, export: &std::path::Path, package: &Package, digest: &Digest) -> bool {
        let home = TempDir::new().unwrap();
        let lookup = BlobLookup::new(vec![export.join("blobs")], None);
        copy_referrers(limits, &lookup, export, home.path(), REGISTRY, &package.leaf, &[], &[])
            .await
            .unwrap();
        blob_dir_path(home.path(), REGISTRY, digest).join("data").is_file()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_referrer_manifest_over_the_limit_is_not_carried() {
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let (referrer, _) = write_referrer(&blobs, &package).await;
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &referrer).unwrap();
        let size = std::fs::metadata(blob_dir_path(&blobs, REGISTRY, &referrer).join("data"))
            .unwrap()
            .len();

        for (manifest_bytes, carried) in [(size, true), (size - 1, false)] {
            let limits = CarryLimits {
                manifest_bytes,
                ..Default::default()
            };
            assert_eq!(
                carries(limits, export.path(), &package, &referrer).await,
                carried,
                "a {size}-byte manifest under a {manifest_bytes}-byte limit"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn marker_names_past_the_limit_are_not_read() {
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let (referrer, _) = write_referrer(&blobs, &package).await;
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &referrer).unwrap();
        // Sorted ahead of the real referrer.
        for index in 0..few().names {
            let junk = Digest::try_from(format!("sha256:{index:064x}")).unwrap();
            markers::write_marker(&blobs, REGISTRY, &package.leaf, &junk).unwrap();
        }

        assert!(!carries(few(), export.path(), &package, &referrer).await);
        let one_more = CarryLimits {
            names: few().names + 1,
            ..few()
        };
        assert!(carries(one_more, export.path(), &package, &referrer).await);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn referrers_past_the_byte_budget_are_not_carried() {
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let (referrer, config) = write_referrer(&blobs, &package).await;
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &referrer).unwrap();
        let size = |digest: &Digest| {
            std::fs::metadata(blob_dir_path(&blobs, REGISTRY, digest).join("data"))
                .unwrap()
                .len()
        };
        let whole = size(&referrer) + size(&config);

        for (bytes, carried) in [(whole, true), (whole - 1, false)] {
            let limits = CarryLimits {
                bytes,
                ..Default::default()
            };
            assert_eq!(
                carries(limits, export.path(), &package, &config).await,
                carried,
                "{whole} bytes under a budget of {bytes}"
            );
        }
    }

    /// A tag's image index is a subject of its own platforms only, not of every imported tag's.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_package_links_only_the_referrers_of_the_indexes_that_list_it() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;
        // A second tag: its own leaf, its own index.
        let mut other_leaf: serde_json::Value = serde_json::from_slice(&package.leaf_bytes).unwrap();
        other_leaf["annotations"] = serde_json::json!({ "nonce": "other" });
        let other_leaf_bytes = serde_json::to_vec(&other_leaf).unwrap();
        let other_leaf = ocx_oci::Algorithm::Sha256.hash(&other_leaf_bytes);
        let other_index_bytes = String::from_utf8(package.dispatch_bytes.clone())
            .unwrap()
            .replace(&package.leaf.to_string(), &other_leaf.to_string())
            .replace(
                &format!(r#""size":{}"#, package.leaf_bytes.len()),
                &format!(r#""size":{}"#, other_leaf_bytes.len()),
            )
            .into_bytes();
        let other_index = ocx_oci::Algorithm::Sha256.hash(&other_index_bytes);
        let store = ocx_index::IndexStore::new(export.path().join("index"));
        store
            .write_dispatch_object(REGISTRY, REPO, &other_index, &other_index_bytes)
            .await
            .unwrap();
        let root = format!(
            r#"{{"repository":"oci://ghcr.io/ocx-contrib/{REPO}","tags":{{"3.28":{{"content":"{}"}},"4.0":{{"content":"{other_index}"}}}}}}"#,
            package.dispatch
        );
        let mut transaction = store.begin_catalog_transaction(REGISTRY).await.unwrap();
        transaction.write_root(REPO, root.as_bytes(), |_| Ok(())).await.unwrap();
        transaction.commit().await.unwrap();
        let blobs = export.path().join("blobs");
        let blob_store = ocx_store::file_structure::BlobStore::new(blobs.clone());
        blob_store
            .write_blob(REGISTRY, &other_leaf, &other_leaf_bytes)
            .await
            .unwrap();
        let mut referrers = Vec::new();
        for (subject, nonce) in [(&package.dispatch, 1), (&other_index, 2)] {
            let below = Package {
                leaf: subject.clone(),
                ..Package::layerless()
            };
            let (referrer, _) = write_typed_referrer(&blobs, &below, "application/x-on-index", nonce).await;
            markers::write_marker(&blobs, REGISTRY, subject, &referrer).unwrap();
            referrers.push(referrer);
        }
        let manager = offline_manager(home.path());

        manager
            .import(request(export.path(), Vec::new()), bare_local_index(&manager))
            .await
            .unwrap();

        for (leaf, own, foreign) in [
            (&package.leaf, &referrers[0], &referrers[1]),
            (&other_leaf, &referrers[1], &referrers[0]),
        ] {
            let pinned =
                PinnedPackageRef::try_from(PackageRef::new_registry(REPO, REGISTRY).clone_with_digest(leaf.clone()))
                    .unwrap();
            let info = manager.find_plain(&pinned).await.unwrap().expect("imported");
            let linked: Vec<_> = std::fs::read_dir(info.dir().refs_blobs_dir())
                .unwrap()
                .map(|entry| std::fs::read_link(entry.unwrap().path()).unwrap())
                .collect();
            let links = |digest: &Digest| linked.contains(&manager.file_structure().blobs.data(REGISTRY, digest));
            assert!(links(own), "its own index's referrer is linked: {linked:?}");
            assert!(!links(foreign), "another tag's referrer is not: {linked:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_chain_of_referrers_stops_at_the_depth_limit() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let mut chain = Vec::new();
        let mut subject = package.leaf.clone();
        for nonce in 0..MAX_CARRIED_DEPTH + 2 {
            let below = Package {
                leaf: subject.clone(),
                ..Package::layerless()
            };
            let (digest, _) = write_typed_referrer(&blobs, &below, "application/x-nested", nonce).await;
            markers::write_marker(&blobs, REGISTRY, &subject, &digest).unwrap();
            chain.push(digest.clone());
            subject = digest;
        }
        let lookup = BlobLookup::new(vec![blobs], None);

        copy_referrers(
            CarryLimits::default(),
            &lookup,
            export.path(),
            home.path(),
            REGISTRY,
            &package.leaf,
            &[],
            &[],
        )
        .await
        .unwrap();

        for (depth, digest) in chain.iter().enumerate() {
            assert_eq!(
                blob_dir_path(home.path(), REGISTRY, digest).join("data").is_file(),
                depth < MAX_CARRIED_DEPTH,
                "referrer {depth} deep"
            );
        }
    }

    #[test]
    fn shard_collision_is_an_invalid_export() {
        let error = lookup_error(
            Path::new("the-export"),
            LookupError::ShardCollision {
                path: PathBuf::from("blobs/example.com"),
                existing: "sha256:a".into(),
                digest: "sha256:b".into(),
            },
        );

        match &error {
            Error::ExportDirInvalid { dir, reason } => {
                assert_eq!(dir, Path::new("the-export"), "dir is the export root");
                assert!(reason.contains("blobs/example.com"), "{reason}");
            }
            other => panic!("{other}"),
        }
        assert_eq!(error.classify(), Some(ExitCode::DataError));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn symlink_in_the_index_is_invalid() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;
        // A file the import never opens: only the walk can see this link, no reader would trip on it first.
        let outside = export.path().join("outside.txt");
        std::fs::write(&outside, b"x").unwrap();
        let stray = export.path().join("index").join("stray");
        std::os::unix::fs::symlink(&outside, &stray).unwrap();

        let error = offline_manager(home.path())
            .import(
                request(export.path(), Vec::new()),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("a linked index entry is refused");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert_eq!(error.classify(), Some(ExitCode::DataError));
    }

    #[cfg(unix)]
    #[test]
    fn linked_index_root_is_refused() {
        let export = TempDir::new().unwrap();
        let elsewhere = TempDir::new().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), export.path().join("index")).unwrap();

        let reason = check_index_tree(export.path())
            .unwrap()
            .expect("a linked root is refused");
        assert!(reason.contains("link"), "{reason}");
    }

    #[test]
    fn index_tree_past_the_entry_cap_is_refused() {
        let export = TempDir::new().unwrap();
        let index = export.path().join("index");
        std::fs::create_dir_all(index.join("reg")).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(index.join("reg").join(name), b"").unwrap();
        }
        assert!(check_index_tree_capped(export.path(), 4).unwrap().is_none());
        let reason = check_index_tree_capped(export.path(), 3)
            .unwrap()
            .expect("four entries exceed three");
        assert!(reason.contains("more than 3 entries"), "{reason}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn oversized_index_document_is_invalid() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;
        // An unbounded read would pull the file in and fail its digest check instead: a different error.
        let object =
            IndexStore::new(export.path().join("index")).dispatch_object_path(REGISTRY, REPO, &package.dispatch);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&object)
            .unwrap()
            .set_len(ocx_oci::client::MAX_INDEX_DOCUMENT_BYTES as u64 + 1)
            .unwrap();

        let error = offline_manager(home.path())
            .import(
                request(export.path(), Vec::new()),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("a dispatch object over the index-document cap is refused unread");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert_eq!(error.classify(), Some(ExitCode::DataError));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn index_entry_linked_after_the_walk_is_invalid() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;
        let opened = ExportDir::open(export.path(), export.path()).await.unwrap();
        // Same bytes behind the link, so only the link refusal can reject the read.
        let object =
            IndexStore::new(export.path().join("index")).dispatch_object_path(REGISTRY, REPO, &package.dispatch);
        let outside = export.path().join("outside.json");
        std::fs::copy(&object, &outside).unwrap();
        std::fs::remove_file(&object).unwrap();
        std::os::unix::fs::symlink(&outside, &object).unwrap();

        let plan = opened.plan(&[]).unwrap().remove(0);
        let error = offline_manager(home.path())
            .import_package(
                &opened,
                plan,
                &[linux_amd64()],
                &bare_local_index(&offline_manager(home.path())),
            )
            .await
            .expect_err("a dispatch object swapped for a link after the walk is refused");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert_eq!(error.classify(), Some(ExitCode::DataError));
    }

    /// A manager whose patch snapshot pins one descriptor whose single layer is in `export`'s blobs; returns the
    /// layer's data file.
    async fn snapshot_descriptor_in_export(
        home: &std::path::Path,
        export: &std::path::Path,
    ) -> (PackageManager, PathBuf) {
        Package::layerless().write_export_dir(export, false).await;
        let blobs = export.join("blobs");
        let store = ocx_store::file_structure::BlobStore::new(blobs.clone());
        let layer_bytes = br#"{"version":1,"rules":[]}"#.to_vec();
        let layer = ocx_oci::Algorithm::Sha256.hash(&layer_bytes);
        let config_bytes = b"{}".to_vec();
        let config = ocx_oci::Algorithm::Sha256.hash(&config_bytes);
        let manifest = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","config":{{"mediaType":"application/vnd.oci.empty.v1+json","digest":"{config}","size":2}},"layers":[{{"mediaType":"application/json","digest":"{layer}","size":{}}}]}}"#,
            layer_bytes.len()
        )
        .into_bytes();
        let descriptor = ocx_oci::Algorithm::Sha256.hash(&manifest);
        store.write_blob(REGISTRY, &layer, &layer_bytes).await.unwrap();
        store.write_blob(REGISTRY, &descriptor, &manifest).await.unwrap();
        let snapshot = crate::patch::snapshot::PatchSnapshot {
            version: crate::patch::snapshot::SnapshotVersion::CURRENT,
            companions: BTreeMap::new(),
            descriptors: BTreeMap::from([(format!("{REGISTRY}/patches"), descriptor)]),
        };
        let manager = offline_manager(home).with_patch_snapshot(Some(snapshot));
        (manager, ocx_oci::blob_lookup::blob_data_path(&blobs, REGISTRY, &layer))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn damaged_patch_descriptor_layer_is_a_data_error() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let (manager, layer) = snapshot_descriptor_in_export(home.path(), export.path()).await;
        std::fs::write(&layer, b"damaged").unwrap();
        let opened = ExportDir::open(export.path(), export.path()).await.unwrap();

        let error = manager
            .import_snapshot(&opened, &ImportOutcome::default(), &bare_local_index(&manager))
            .await
            .expect_err("a layer that fails its digest check");

        assert!(!matches!(error, Error::ExportNotFound { .. }), "{error}");
        assert_eq!(error.classify(), Some(ExitCode::DataError), "{error}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn absent_patch_descriptor_layer_is_not_found() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let (manager, layer) = snapshot_descriptor_in_export(home.path(), export.path()).await;
        std::fs::remove_file(&layer).unwrap();
        let opened = ExportDir::open(export.path(), export.path()).await.unwrap();

        let error = manager
            .import_snapshot(&opened, &ImportOutcome::default(), &bare_local_index(&manager))
            .await
            .expect_err("a layer no source holds");

        assert!(matches!(error, Error::ExportNotFound { .. }), "{error}");
        assert_eq!(error.classify(), Some(ExitCode::NotFound));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn damaged_companion_leaf_layer_is_a_data_error() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::new();
        package.write_export_dir(export.path(), true).await;
        let layer = package.layer.clone().expect("the package carries a layer");
        // A digest-pinned companion read resolves its dispatch from the blobs, not the index objects.
        ocx_store::file_structure::BlobStore::new(export.path().join("blobs"))
            .write_blob(REGISTRY, &package.dispatch, &package.dispatch_bytes)
            .await
            .unwrap();
        std::fs::write(
            ocx_oci::blob_lookup::blob_data_path(&export.path().join("blobs"), REGISTRY, &layer),
            b"damaged",
        )
        .unwrap();
        let snapshot = crate::patch::PatchSnapshot {
            version: crate::patch::SnapshotVersion::CURRENT,
            companions: [(
                crate::patch::snapshot::companion_key(&tagged()),
                package.dispatch.clone(),
            )]
            .into(),
            descriptors: BTreeMap::new(),
        };
        let manager = offline_manager(home.path()).with_patch_snapshot(Some(snapshot));
        let opened = ExportDir::open(export.path(), export.path()).await.unwrap();
        // The companion's platform comes from what the import just assembled.
        let imported = ImportOutcome {
            items: vec![ImportedPackage {
                identifier: tagged(),
                tags: None,
                platforms: vec![ImportedPlatform {
                    platform: linux_amd64(),
                    digest: package.leaf.clone(),
                    status: ImportPlatformStatus::Present,
                }],
            }],
        };

        let error = manager
            .import_snapshot(&opened, &imported, &bare_local_index(&manager))
            .await
            .expect_err("a companion layer that fails its digest check");

        assert!(!matches!(error, Error::ExportNotFound { .. }), "{error}");
        // The pull wraps the mismatch in unclassified setup failures; the innermost link carries the verdict.
        let innermost = std::iter::successors(Some(&error as &dyn std::error::Error), |cause| cause.source())
            .last()
            .and_then(|cause| cause.downcast_ref::<crate::error::PackageErrorKind>())
            .expect("the chain ends in a package failure");
        let crate::error::PackageErrorKind::Internal(inner) = innermost else {
            panic!("the chain ends in {innermost:?}");
        };
        assert!(format!("{inner:?}").contains("DigestMismatch"), "{inner:?}");
        assert_eq!(inner.classify(), Some(ExitCode::DataError), "{inner:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn damaged_referrer_blob_is_skipped() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        let blobs = export.path().join("blobs");
        let (referrer, config) = write_referrer(&blobs, &package).await;
        markers::write_marker(&blobs, REGISTRY, &package.leaf, &referrer).unwrap();
        std::fs::write(
            ocx_oci::blob_lookup::blob_data_path(&blobs, REGISTRY, &config),
            b"damaged",
        )
        .unwrap();
        let lookup = BlobLookup::new(vec![blobs], None);

        copy_referrers(
            CarryLimits::default(),
            &lookup,
            export.path(),
            home.path(),
            REGISTRY,
            &package.leaf,
            std::slice::from_ref(&referrer),
            &SIGNATURE_ARTIFACT_TYPES,
        )
        .await
        .expect("a damaged referrer blob is skipped, never fatal");

        let listed = markers::read_markers(home.path(), REGISTRY, &package.leaf, 4096).unwrap();
        assert!(listed.digests.is_empty(), "an incomplete referrer earns no marker");
        assert!(!blob_dir_path(home.path(), REGISTRY, &config).join("data").is_file());
    }

    fn project_with_lock(dir: &std::path::Path) -> std::path::PathBuf {
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("ocx.toml"), "").unwrap();
        // The ledger lists a project only while its lock exists.
        std::fs::write(project.join("ocx.lock"), "").unwrap();
        project
    }

    fn project_request(
        export: &std::path::Path,
        package: &Package,
        project: Option<std::path::PathBuf>,
    ) -> ProjectImportRequest {
        ProjectImportRequest {
            input: export.to_path_buf(),
            lock_pins: vec![LockPin {
                identifier: package.leaf_id(),
                platform: linux_amd64(),
            }],
            platforms: vec![linux_amd64()],
            project_dir: project,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn root_import_registers_project() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;
        let project = project_with_lock(home.path());

        offline_manager(home.path())
            .import_project(
                project_request(export.path(), &package, Some(project.clone())),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .unwrap();

        let live = ocx_project::registry::ProjectRegistry::new(home.path())
            .live_projects()
            .await
            .unwrap();
        let project = dunce::canonicalize(&project).unwrap();
        assert!(live.contains(&project), "the project is registered: {live:?}");
        assert!(
            pinned_in_home(&offline_manager(home.path())).await.is_none(),
            "a root import writes no pin"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn global_root_import_registers_nothing() {
        let home = TempDir::new().unwrap();
        let export = TempDir::new().unwrap();
        let package = Package::layerless();
        package.write_export_dir(export.path(), false).await;

        offline_manager(home.path())
            .import_project(
                project_request(export.path(), &package, None),
                bare_local_index(&offline_manager(home.path())),
            )
            .await
            .unwrap();

        let live = ocx_project::registry::ProjectRegistry::new(home.path())
            .live_projects()
            .await
            .unwrap();
        assert!(live.is_empty(), "--global registers no project: {live:?}");
    }

    // ── Version 3 rule sets (§ 7.12.6) ────────────────────────────────────────

    const RULE_SET_SOURCE: &str = "example.com/patches/org:1";

    /// A rule set's manifest and config blob in `blobs`; returns their digests.
    async fn rule_set_in(blobs: &ocx_store::file_structure::BlobStore, registry: &str) -> (Digest, Digest) {
        use ocx_oci::media_type::{DocumentKind, MEDIA_TYPE_OCI_IMAGE_MANIFEST};
        let body = b"api = 1\n".to_vec();
        let config = ocx_oci::Algorithm::Sha256.hash(&body);
        let manifest = ocx_oci::ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some(DocumentKind::Patch.artifact_type().to_string()),
            config: ocx_oci::Descriptor {
                media_type: DocumentKind::Patch.document_media_type().to_string(),
                digest: config.to_string(),
                size: body.len() as i64,
                urls: None,
                artifact_type: None,
                annotations: None,
            },
            layers: vec![],
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&ocx_oci::Manifest::Image(manifest)).unwrap();
        let digest = ocx_oci::Algorithm::Sha256.hash(&bytes);
        blobs.write_blob(registry, &config, &body).await.unwrap();
        blobs.write_blob(registry, &digest, &bytes).await.unwrap();
        (digest, config)
    }

    /// A cosign-typed signature referrer of `subject` in `blobs`, with the listing markers; returns its digests.
    async fn signature_referrer_in(
        blobs: &ocx_store::file_structure::BlobStore,
        registry: &str,
        subject: &Digest,
    ) -> (Digest, Digest) {
        let config_bytes = b"{}".to_vec();
        let config = ocx_oci::Algorithm::Sha256.hash(&config_bytes);
        let manifest = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","artifactType":"{}","config":{{"mediaType":"application/vnd.oci.empty.v1+json","digest":"{config}","size":2}},"layers":[],"subject":{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"{subject}","size":1}}}}"#,
            ocx_oci::referrer::media_types::COSIGN_SIG_ARTIFACT_TYPE
        )
        .into_bytes();
        let referrer = ocx_oci::Algorithm::Sha256.hash(&manifest);
        blobs.write_blob(registry, &config, &config_bytes).await.unwrap();
        blobs.write_blob(registry, &referrer, &manifest).await.unwrap();
        ocx_oci::blob_lookup::markers::write_marker(blobs.root(), registry, subject, &referrer).unwrap();
        ocx_oci::blob_lookup::markers::write_complete(blobs.root(), registry, subject).unwrap();
        // The export walks a referrer's own referrers; an empty complete listing ends it offline.
        ocx_oci::blob_lookup::markers::write_complete(blobs.root(), registry, &referrer).unwrap();
        (referrer, config)
    }

    fn trust(required: bool) -> TrustInputs {
        let body = if required {
            "[registries.\"example.com\"]\nsignatures = \"required\"\n"
        } else {
            ""
        };
        TrustInputs::from_local_config(toml::from_str(body).unwrap())
    }

    /// An export directory holding one rule set and its signature referrer; returns the entry.
    async fn export_with_rule_set(dir: &std::path::Path) -> (SnapshotRuleSet, Digest) {
        Package::layerless().write_export_dir(dir, false).await;
        let blobs = ocx_store::file_structure::BlobStore::new(dir.join("blobs"));
        let (manifest, _) = rule_set_in(&blobs, "example.com").await;
        let (referrer, _) = signature_referrer_in(&blobs, "example.com", &manifest).await;
        (
            SnapshotRuleSet {
                source: RULE_SET_SOURCE.to_string(),
                digest: manifest,
            },
            referrer,
        )
    }

    fn pins_in(
        manager: &PackageManager,
    ) -> Vec<(
        ocx_oci::PackageRef,
        crate::patch::admit::PinKey,
        crate::patch::admit::Pin,
    )> {
        crate::patch::admit::all_pins(manager.file_structure()).unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn import_admits_under_receiving_policy_lookup_only() {
        let home = TempDir::new().unwrap();
        let export_dir = TempDir::new().unwrap();
        let (entry, referrer) = export_with_rule_set(export_dir.path()).await;
        // The manager has no client: only the export can serve the rule set.
        let manager = offline_manager(home.path());
        let export = ExportDir::open(export_dir.path(), export_dir.path()).await.unwrap();

        manager
            .import_rule_sets(
                &export,
                std::slice::from_ref(&entry),
                &trust(false),
                &ChainDelegations::default(),
                &bare_local_index(&manager),
            )
            .await
            .expect("a policy that does not require signatures admits the carried rule set");

        let pins = pins_in(&manager);
        assert_eq!(pins.len(), 1, "one digest pin; got {pins:?}");
        assert_eq!(pins[0].2.digest, entry.digest);
        assert_eq!(pins[0].1, crate::patch::admit::PinKey::Digest(entry.digest.clone()));
        assert!(
            ocx_oci::blob_lookup::blob_dir_path(manager.file_structure().blobs.root(), "example.com", &entry.digest)
                .exists(),
            "the manifest lands in the home"
        );
        assert!(
            ocx_oci::blob_lookup::blob_dir_path(manager.file_structure().blobs.root(), "example.com", &referrer)
                .exists(),
            "the carried signature referrer lands in the home"
        );
    }

    /// Junk a cache writer lists under a true subject is no verification candidate: only the export's signature is.
    #[tokio::test(flavor = "multi_thread")]
    async fn junk_referrers_in_the_cache_are_no_candidates_at_import() {
        use ocx_oci::blob_lookup::{BlobCacheDir, markers};

        let home = TempDir::new().unwrap();
        let export_dir = TempDir::new().unwrap();
        let cache = TempDir::new().unwrap();
        let (entry, referrer) = export_with_rule_set(export_dir.path()).await;
        let subject = &entry.digest;
        let planted_store = ocx_store::file_structure::BlobStore::new(cache.path());
        let junk = ocx_oci::Algorithm::Sha256.hash(b"not a manifest");
        planted_store
            .write_blob("example.com", &junk, b"not a manifest")
            .await
            .unwrap();
        let missing = ocx_oci::Algorithm::Sha256.hash(b"nothing serves this");
        for name in [&junk, &missing] {
            markers::write_marker(cache.path(), "example.com", subject, name).unwrap();
        }
        markers::write_complete(cache.path(), "example.com", subject).unwrap();
        let lookup = BlobLookup::new(Vec::new(), Some(BlobCacheDir::at(cache.path().to_path_buf())));
        let manager = offline_manager(home.path()).with_blob_lookup(Arc::new(lookup));
        let export = ExportDir::open(export_dir.path(), export_dir.path()).await.unwrap();

        let view = manager.import_view(&bare_local_index(&manager), export.dir.as_path(), "example.com");
        let found = view.blob_lookup.referrers("example.com", subject).await.unwrap();
        assert_eq!(found.digests, vec![referrer.clone()]);

        manager
            .import_rule_sets(
                &export,
                std::slice::from_ref(&entry),
                &trust(false),
                &ChainDelegations::default(),
                &bare_local_index(&manager),
            )
            .await
            .expect("junk in the cache never fails an import");

        let blobs = manager.file_structure().blobs.root();
        assert!(blob_dir_path(blobs, "example.com", &referrer).exists());
        for name in [&junk, &missing] {
            assert!(!blob_dir_path(blobs, "example.com", name).exists(), "{name}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn import_refused_rule_set_writes_no_pin() {
        let home = TempDir::new().unwrap();
        let export_dir = TempDir::new().unwrap();
        let (entry, _) = export_with_rule_set(export_dir.path()).await;
        let manager = offline_manager(home.path());
        let export = ExportDir::open(export_dir.path(), export_dir.path()).await.unwrap();

        // The carried referrer is an unparseable stub, so no policy-satisfying signature exists.
        let error = manager
            .import_rule_sets(
                &export,
                std::slice::from_ref(&entry),
                &trust(true),
                &ChainDelegations::default(),
                &bare_local_index(&manager),
            )
            .await
            .expect_err("signatures are required and none verifies");

        assert!(
            chain_exit_code(&error).is_some() || error.classify().is_some(),
            "{error}"
        );
        assert!(pins_in(&manager).is_empty(), "a refused rule set is never pinned");
    }
}
