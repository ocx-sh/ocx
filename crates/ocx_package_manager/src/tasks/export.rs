// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx package export` and `ocx export`: copy packages and everything needed to install them offline into a
//! directory holding a restricted index, a blob tree and a marker.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use futures::StreamExt as _;
use ocx_index::export::TagRow;
use ocx_index::{DeclaredPublishers, PublishersAdoption};
use ocx_oci::blob_lookup::export_marker::{self, ExportMarker, ExportMarkerError};
use ocx_oci::blob_lookup::referrers::{ManifestFacts, Referrer, ReferrerList};
use ocx_oci::blob_lookup::{
    BlobLookup, BlobWriter, LookupError, LookupOrigin, MAX_REFERRERS_PER_SUBJECT, WriteOutcome,
};
use ocx_oci::client::ReadAddressing;
use ocx_oci::client::error::{ClientError, TraversalLimit};
use ocx_oci::copy::MAX_CONCURRENT_BLOB_TRANSFERS;
use ocx_oci::{Digest, OciIdentifier, PackageRef, PinnedOciIdentifier, PinnedPackageRef, Platform};

use super::common::{load_config_metadata, lookup_error, resolve_top_manifest, stage_chain_blobs};
use super::export_archive;
use super::resolve::{PatchRootScope, ResolvedChain, snapshot_companion_roots};
use super::signer_rounds::{RoundsError, index_update_target};
use crate::PackageManager;
use crate::error::{Error, PackageErrorKind, Result, file_error};
use crate::patch::snapshot::{SnapshotRuleSet, parse_source};

/// How long a second export into the same directory waits for the first.
const EXPORT_LOCK_TIMEOUT: Duration = Duration::from_secs(120);

/// How deep a referrer chain is followed; a signature over an SBOM is depth 2.
const MAX_REFERRER_DEPTH: usize = 8;

/// Ceiling on a manifest or index document read into memory.
const MAX_MANIFEST_BYTES: u64 = 32 * 1024 * 1024;

/// One digest-pinned platform leaf, as a lock file records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockPin {
    /// Registry, repository and the leaf manifest's digest.
    pub identifier: PinnedPackageRef,
    pub platform: Platform,
}

/// What `ocx package export` and `ocx export` were asked to write.
#[derive(Debug, Clone)]
pub struct ExportRequest {
    /// The export directory; created when absent.
    pub output: PathBuf,
    /// Named packages; empty only for the lock form.
    pub packages: Vec<PackageRef>,
    /// The lock form: each pin names one platform leaf. No `index/` is written for these.
    pub lock_pins: Vec<LockPin>,
    /// Platforms to export; empty means every platform the package publishes.
    pub platforms: Vec<Platform>,
    /// Whether signature referrers travel with their subjects.
    pub referrers: bool,
    /// Write `output` as one archive file instead of a directory.
    pub archive: bool,
}

/// Whether a platform's blobs were written by this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportPlatformStatus {
    Written,
    /// Already in the directory.
    Present,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedPlatform {
    pub platform: Platform,
    pub digest: Digest,
    pub status: ExportPlatformStatus,
}

#[derive(Debug, Clone)]
pub struct ExportedPackage {
    /// As named; a lock pin reads `registry/repository@sha256:...`.
    pub identifier: PackageRef,
    /// `None` for a digest identifier and a lock pin, which write no index rows.
    pub tags: Option<Vec<TagRow>>,
    pub platforms: Vec<ExportedPlatform>,
    pub referrer_count: usize,
}

#[derive(Debug, Clone)]
pub struct ExportOutcome {
    pub output_dir: PathBuf,
    pub packages: Vec<ExportedPackage>,
    /// Blobs written by this run.
    pub blob_count: usize,
    /// Bytes written by this run.
    pub written_size: u64,
}

impl PackageManager {
    /// Writes `request`'s packages, their dependency closure and (optionally) referrers into the export
    /// directory, then its restricted index and marker.
    ///
    /// # Errors
    ///
    /// [`crate::Error::ExportDirInvalid`] for an unusable directory or registry slug collision;
    /// [`crate::Error::ExportPlatformRequired`] for a digest identifier without exactly one platform;
    /// [`crate::Error::OfflineMode`] when a blob is nowhere local under `--offline`; resolution and I/O failures.
    pub async fn export(&self, request: ExportRequest) -> Result<ExportOutcome> {
        for package in &request.packages {
            if package.digest().is_some() && request.platforms.len() != 1 {
                return Err(Error::ExportPlatformRequired {
                    identifier: package.to_string(),
                    found: request.platforms.len(),
                });
            }
        }
        if !request.archive {
            let output = request.output.clone();
            tokio::fs::create_dir_all(&output)
                .await
                .map_err(|error| Error::ExportDirInvalid {
                    dir: output.clone(),
                    reason: error.to_string(),
                })?;
            let _lock = ocx_util::fs::lock_scoped(
                &self.file_structure().locks,
                "export-dir",
                &output,
                "",
                EXPORT_LOCK_TIMEOUT,
            )
            .await?;
            return export_into_dir(self, request).await;
        }
        let target = request.output.clone();
        if tokio::fs::metadata(&target)
            .await
            .is_ok_and(|metadata| metadata.is_dir())
        {
            return Err(Error::ExportDirInvalid {
                dir: target,
                reason: "it is an existing directory; pass a file path, or drop --archive to export into it".to_owned(),
            });
        }
        if let Some(parent) = target.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| file_error(parent, error))?;
        }
        let staging = self.file_structure().temp.scratch("export").await?;
        let staged = ExportRequest {
            output: staging.path().to_path_buf(),
            archive: false,
            ..request
        };
        // The scratch directory is private to this run, so it needs no lock of its own.
        let mut outcome = export_into_dir(self, staged).await?;
        export_archive::pack(staging.path(), &target).await?;
        outcome.output_dir = target;
        Ok(outcome)
    }
}

/// The directory form of [`PackageManager::export`], writing in place with the marker last; the caller has
/// created `request.output` and holds whatever lock it needs.
async fn export_into_dir(manager: &PackageManager, request: ExportRequest) -> Result<ExportOutcome> {
    let output = request.output.clone();
    let existing = {
        let dir = output.clone();
        tokio::task::spawn_blocking(move || export_marker::read_marker(&dir))
            .await
            .map_err(|join| crate::error::join_error(&output, join))?
            .map_err(|error| marker_error(&output, error))?
    };
    let run = Run::new(manager, &request, existing.unwrap_or_default())?;
    // A slug collision refuses the run before any blob is written.
    for registry in request
        .packages
        .iter()
        .map(PackageRef::registry)
        .chain(request.lock_pins.iter().map(|pin| pin.identifier.registry()))
    {
        run.note_registry(registry)?;
    }

    let mut exported = Vec::new();
    for package in &request.packages {
        exported.push(run.export_named(manager, package, &request.platforms).await?);
    }
    for pin in &request.lock_pins {
        exported.push(run.export_pin(manager, pin).await?);
    }
    if request.packages.is_empty() {
        exported.extend(run.export_snapshot(manager, &request.platforms).await?);
    }

    run.write_index(manager, &request.packages, &mut exported).await?;
    run.write_marker().await?;

    Ok(ExportOutcome {
        output_dir: output,
        packages: exported,
        blob_count: run.blob_count.load(Ordering::Relaxed),
        written_size: run.written_size.load(Ordering::Relaxed),
    })
}

fn marker_error(dir: &Path, error: ExportMarkerError) -> Error {
    match error {
        ExportMarkerError::Read(error) => lookup_error(dir, error),
        other => Error::ExportDirInvalid {
            dir: dir.to_path_buf(),
            reason: other.to_string(),
        },
    }
}

/// Where a blob no local source holds can be fetched from.
enum Fetch {
    /// A blob endpoint read.
    Blob {
        identifier: PinnedOciIdentifier,
        descriptor: ocx_oci::Descriptor,
    },
    /// A manifest endpoint read; the blobs endpoint does not serve manifest digests.
    Manifest { identifier: OciIdentifier },
}

/// What the registry names for one subject.
#[derive(Default)]
struct Answer {
    referrers: Vec<Digest>,
    tags: BTreeMap<String, Digest>,
}

/// One manifest to export as a referrer, and the cosign tags it was found behind.
struct Named {
    digest: Digest,
    tags: BTreeSet<String>,
    /// The registry names it; else only a list on this machine does.
    answered: bool,
}

impl Answer {
    /// Asks for the referrers of `subject` and, with `tags`, for what is behind each of its cosign tags.
    ///
    /// # Errors
    ///
    /// The first request that got no answer; what was answered before it is kept. An absent tag is an answer.
    async fn ask(
        &mut self,
        client: &ocx_oci::Client,
        transport: &OciIdentifier,
        subject: &Digest,
        tags: bool,
    ) -> std::result::Result<(), ClientError> {
        let repository = transport.without_specifiers();
        let image = client.read_reference(&repository, ReadAddressing::Canonical);
        let listing = client
            .transport()
            .list_referrers_with_fallback(&image, subject, None)
            .await?;
        for descriptor in listing.descriptors {
            let digest = Digest::try_from(descriptor.digest.as_str())
                .map_err(|error| ClientError::InvalidManifest(error.to_string()))?;
            self.referrers.push(digest);
        }
        for tag in ocx_oci::tag::cosign_tags(subject).into_iter().filter(|_| tags) {
            let at = repository.clone_with_tag(&tag);
            if let Some(digest) = client
                .probe_manifest_digest_addressed(&at, ReadAddressing::Canonical)
                .await?
            {
                self.tags.insert(tag, digest);
            }
        }
        Ok(())
    }

    /// Everything to export: what the registry named first, then the rest of `stored`. A tag the registry answered
    /// stays with the manifest it named, because a registry has one manifest per tag.
    fn join(self, stored: ReferrerList) -> Vec<Named> {
        let mut named: BTreeMap<Digest, Named> = BTreeMap::new();
        let mut add = |digest: Digest, tags: BTreeSet<String>, answered| {
            named
                .entry(digest.clone())
                .or_insert_with(|| Named {
                    digest,
                    tags: BTreeSet::new(),
                    answered,
                })
                .tags
                .extend(tags);
        };
        for digest in self.referrers {
            add(digest, BTreeSet::new(), true);
        }
        for (tag, digest) in &self.tags {
            add(digest.clone(), BTreeSet::from([tag.clone()]), true);
        }
        for entry in stored.entries {
            let mut tags = entry.tags;
            tags.retain(|tag| !self.tags.contains_key(tag));
            add(entry.digest, tags, false);
        }
        let mut named: Vec<Named> = named.into_values().collect();
        named.sort_by_key(|named| !named.answered);
        named
    }
}

/// One export run's shared state.
struct Run {
    out_blobs: PathBuf,
    /// The export's own blobs first, then the home, then the configured directories and cache.
    lookup: BlobLookup,
    /// [`Self::lookup`] without the home: whose lists of referrers are taken over whole.
    attached: BlobLookup,
    marker: Mutex<ExportMarker>,
    visited: Mutex<HashSet<PinnedPackageRef>>,
    /// Every visited repository, as `(registry, repository)`, with the signer list its export root carries.
    signer_lists: Mutex<BTreeMap<(String, String), Option<serde_json::Value>>>,
    referrers: bool,
    /// The subjects whose referrers this run exported, each with the repository it asked.
    listed: Mutex<HashSet<(String, Digest)>>,
    blob_count: AtomicUsize,
    written_size: AtomicU64,
    referrer_count: AtomicUsize,
}

impl Run {
    fn new(manager: &PackageManager, request: &ExportRequest, marker: ExportMarker) -> Result<Self> {
        let out_blobs = request.output.join("blobs");
        std::fs::create_dir_all(&out_blobs).map_err(|error| Error::ExportDirInvalid {
            dir: request.output.clone(),
            reason: error.to_string(),
        })?;
        let lookup = manager
            .blob_lookup()
            .with_leading_dir(manager.file_structure().blobs.root().to_path_buf())
            .with_leading_dir(out_blobs.clone());
        Ok(Self {
            attached: manager.blob_lookup().with_leading_dir(out_blobs.clone()),
            out_blobs,
            lookup,
            marker: Mutex::new(marker),
            visited: Mutex::default(),
            signer_lists: Mutex::default(),
            referrers: request.referrers,
            listed: Mutex::default(),
            blob_count: AtomicUsize::new(0),
            written_size: AtomicU64::new(0),
            referrer_count: AtomicUsize::new(0),
        })
    }

    /// The export root, the parent of `blobs/`.
    fn root(&self) -> &Path {
        self.out_blobs.parent().unwrap_or(Path::new(""))
    }

    fn lookup_error(&self, error: LookupError) -> Error {
        lookup_error(self.root(), error)
    }

    /// A writer for `digest` under `DIR/blobs`. `root_for` hashes a destination that already holds the digest, so it
    /// runs on the blocking pool: an async worker must not stall on a large layer.
    async fn writer_for(&self, registry: &str, digest: &Digest, size: Option<u64>) -> Result<BlobWriter> {
        let (root, registry, digest) = (self.out_blobs.clone(), registry.to_owned(), digest.clone());
        tokio::task::spawn_blocking(move || BlobWriter::root_for(&root, &registry, &digest, size))
            .await
            .map_err(|join| crate::error::join_error(self.root(), join))?
            .map_err(|error| self.lookup_error(error))
    }

    fn note_registry(&self, registry: &str) -> Result<()> {
        let mut marker = self.marker.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        export_marker::merge_registry(&mut marker, registry).map_err(|error| Error::ExportDirInvalid {
            dir: self.out_blobs.parent().map(Path::to_path_buf).unwrap_or_default(),
            reason: error.to_string(),
        })
    }

    fn count(&self, outcome: WriteOutcome, size: u64) -> WriteOutcome {
        if outcome != WriteOutcome::AlreadyPresent {
            self.blob_count.fetch_add(1, Ordering::Relaxed);
            self.written_size.fetch_add(size, Ordering::Relaxed);
        }
        outcome
    }

    async fn export_named(
        &self,
        manager: &PackageManager,
        package: &PackageRef,
        platforms: &[Platform],
    ) -> Result<ExportedPackage> {
        let targets = resolve_targets(manager, package, platforms)
            .await
            .map_err(|kind| resolve_error(manager, package, kind))?;
        self.export_targets(manager, package.clone(), targets, platforms.first())
            .await
    }

    async fn export_pin(&self, manager: &PackageManager, pin: &LockPin) -> Result<ExportedPackage> {
        let package = pin.identifier.as_identifier().clone();
        let resolved = manager
            .resolve(&package, pin.platform.clone())
            .await
            .map_err(|kind| resolve_error(manager, &package, kind))?;
        self.export_targets(manager, package, vec![resolved], Some(&pin.platform))
            .await
    }

    /// The companions and descriptors an active patch snapshot pins, which a machine without the patch
    /// registry needs to compose the same environment.
    async fn export_snapshot(&self, manager: &PackageManager, platforms: &[Platform]) -> Result<Vec<ExportedPackage>> {
        for entry in manager.snapshot_rule_sets() {
            self.export_rule_set(manager, entry).await?;
        }
        let snapshot = manager.patch_snapshot();
        // A snapshot-driven read writes nothing under `index/`.
        let read_only = PackageManager {
            index: manager.index.read_only_view(),
            ..manager.clone()
        };
        let mut exported = Vec::new();
        let companions = snapshot_companion_roots(manager, PatchRootScope::RecordedAndSnapshot)
            .into_iter()
            .chain(manager.snapshot_v3_companions());
        for (identifier, digest) in companions {
            let pinned = identifier.clone_with_digest(digest.clone());
            let targets = match resolve_targets(&read_only, &pinned, platforms).await {
                Ok(targets) => targets,
                Err(
                    kind @ (PackageErrorKind::NotFound
                    | PackageErrorKind::NoBuildForPlatform { .. }
                    | PackageErrorKind::OfflineManifestMissing(_)),
                ) if identifier.tag().is_some() => {
                    // Some sources serve only the advisory tag; accepted only while it still names the pinned digest.
                    let by_tag = identifier.clone_with_tag(identifier.tag_or_latest());
                    stage_index_by_tag(&read_only, &by_tag, &digest).await?;
                    resolve_targets(&read_only, &pinned, platforms)
                        .await
                        .map_err(|_| resolve_error(manager, &pinned, kind))?
                }
                Err(kind) => return Err(resolve_error(manager, &pinned, kind)),
            };
            exported.push(
                self.export_targets(&read_only, pinned, targets, platforms.first())
                    .await?,
            );
        }
        for (key, digest) in snapshot.iter().flat_map(|snapshot| &snapshot.descriptors) {
            let Some((registry, repository)) = key.split_once('/') else {
                continue;
            };
            self.export_descriptor(manager, registry, repository, digest).await?;
        }
        Ok(exported)
    }

    async fn export_descriptor(
        &self,
        manager: &PackageManager,
        registry: &str,
        repository: &str,
        digest: &Digest,
    ) -> Result<()> {
        self.export_manifest_blobs(manager, registry, repository, digest, false)
            .await
    }

    /// A version 3 snapshot entry: the rule set's manifest and config blob, then its signature referrers, so the
    /// receiving host can admit it under its own policy without a registry (§ 7.12.6).
    async fn export_rule_set(&self, manager: &PackageManager, entry: &SnapshotRuleSet) -> Result<()> {
        let source = parse_source(&entry.source, manager.default_registry())?;
        let (registry, repository) = (source.registry(), source.repository());
        self.export_manifest_blobs(manager, registry, repository, &entry.digest, true)
            .await?;
        if self.referrers {
            let named = source.without_specifiers().clone_with_digest(entry.digest.clone());
            let transport = OciIdentifier::passthrough(&named);
            let mut seen = BTreeSet::new();
            self.export_referrers(manager, registry, &entry.digest, Some(&transport), 0, &mut seen)
                .await?;
        }
        Ok(())
    }

    /// A manifest read as named by digest, with its layers, or with its config blob when `config` (a rule set's
    /// document is its config blob; its layer, if any, is the never-fetched empty descriptor).
    async fn export_manifest_blobs(
        &self,
        manager: &PackageManager,
        registry: &str,
        repository: &str,
        digest: &Digest,
        config: bool,
    ) -> Result<()> {
        let named = PackageRef::new_registry(repository, registry).clone_with_digest(digest.clone());
        // Dialled as named, never index-routed: a descriptor is not a package and no index serves one.
        let location = OciIdentifier::passthrough(&named);
        let missing = || missing_blob(manager, &named);
        self.copy_blob(
            manager,
            registry,
            digest,
            None,
            Ok(Fetch::Manifest {
                identifier: location.clone_with_digest(digest.clone()),
            }),
            missing(),
        )
        .await?;
        let bytes = self
            .read_local(registry, digest)
            .await?
            .ok_or_else(|| missing_blob(manager, &named))?;
        let manifest: ocx_oci::ImageManifest = serde_json::from_slice(&bytes).map_err(Error::SerializationFailure)?;
        let blobs: Vec<&ocx_oci::Descriptor> = if config {
            vec![&manifest.config]
        } else {
            manifest.layers.iter().collect()
        };
        for blob in blobs {
            let blob_digest = Digest::try_from(blob.digest.as_str())?;
            self.copy_blob(
                manager,
                registry,
                &blob_digest,
                u64::try_from(blob.size).ok(),
                Ok(Fetch::Blob {
                    identifier: location.pinned_at(blob_digest.clone()),
                    descriptor: blob.clone(),
                }),
                missing(),
            )
            .await?;
        }
        Ok(())
    }

    async fn export_targets(
        &self,
        manager: &PackageManager,
        identifier: PackageRef,
        targets: Vec<ResolvedChain>,
        fallback_platform: Option<&Platform>,
    ) -> Result<ExportedPackage> {
        let referrers_before = self.referrer_count.load(Ordering::Relaxed);
        let mut platforms = Vec::new();
        for resolved in &targets {
            let written_before = self.blob_count.load(Ordering::Relaxed);
            let platform = fallback_platform.cloned().unwrap_or_else(Platform::any);
            self.export_resolved(manager, resolved, &platform).await?;
            let status = if self.blob_count.load(Ordering::Relaxed) > written_before {
                ExportPlatformStatus::Written
            } else {
                ExportPlatformStatus::Present
            };
            platforms.push(ExportedPlatform {
                platform: resolved.platform.clone(),
                digest: resolved.pinned.digest(),
                status,
            });
        }
        Ok(ExportedPackage {
            identifier,
            tags: None,
            platforms,
            referrer_count: self.referrer_count.load(Ordering::Relaxed) - referrers_before,
        })
    }

    /// One resolved leaf: its chain, layers, referrers and dependency closure. A leaf already exported by this
    /// run (a shared dependency) is skipped.
    async fn export_resolved(
        &self,
        manager: &PackageManager,
        resolved: &ResolvedChain,
        fallback_platform: &Platform,
    ) -> Result<()> {
        let first_visit = self
            .visited
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(resolved.pinned.strip_advisory());
        if !first_visit {
            return Ok(());
        }
        let package = resolved.pinned.as_identifier().clone();
        self.note_signer_list(manager, &package).await?;
        stage_chain_blobs(manager.file_structure(), manager.index(), resolved)
            .await
            .map_err(|kind| Error::package(package.clone(), kind))?;
        stage_dispatch_from_index(manager, resolved).await?;

        for blob in &resolved.chain {
            let registry = blob.identifier.registry();
            self.copy_blob(
                manager,
                registry,
                &blob.identifier.digest(),
                None,
                Err(missing_blob(manager, blob.identifier.as_identifier())),
                missing_blob(manager, blob.identifier.as_identifier()),
            )
            .await?;
        }

        let registry = resolved.pinned.registry();
        let package_ref = &package;
        let transfers = resolved.final_manifest.layers.iter().map(|layer| async move {
            let digest = Digest::try_from(layer.digest.as_str())?;
            let fetch = match &resolved.transport_pinned {
                Ok(transport) => Ok(Fetch::Blob {
                    identifier: transport.clone_with_digest(digest.clone()),
                    descriptor: layer.clone(),
                }),
                Err(no_transport) => Err(no_transport.missing_layer(&resolved.pinned, &digest)),
            };
            let size = u64::try_from(layer.size).ok();
            self.copy_blob(
                manager,
                registry,
                &digest,
                size,
                fetch,
                missing_blob(manager, package_ref),
            )
            .await
        });
        let results: Vec<Result<WriteOutcome>> = futures::stream::iter(transfers)
            .buffer_unordered(MAX_CONCURRENT_BLOB_TRANSFERS)
            .collect()
            .await;
        for result in results {
            result?;
        }

        if self.referrers {
            let transport = resolved.transport_pinned.as_ref().ok();
            let subjects = resolved.chain.iter().filter(|blob| {
                matches!(
                    blob.role,
                    super::resolve::ChainRole::Index | super::resolve::ChainRole::Manifest
                )
            });
            for subject in subjects {
                let mut seen = BTreeSet::new();
                self.export_referrers(
                    manager,
                    registry,
                    &subject.identifier.digest(),
                    transport.map(PinnedOciIdentifier::as_oci_identifier),
                    0,
                    &mut seen,
                )
                .await?;
            }
        }

        let metadata = load_config_metadata(manager.index(), &resolved.pinned, &resolved.final_manifest)
            .await
            .map_err(|kind| Error::package(package.clone(), kind))?;
        let platform = if resolved.platform == Platform::any() {
            fallback_platform.clone()
        } else {
            resolved.platform.clone()
        };
        for dependency in metadata.dependencies() {
            let dependency_ref = dependency.identifier.as_identifier().clone();
            let target = manager
                .resolve(&dependency_ref, platform.clone())
                .await
                .map_err(|kind| resolve_error(manager, &dependency_ref, kind))?;
            Box::pin(self.export_resolved(manager, &target, &platform)).await?;
        }
        Ok(())
    }

    /// Learns the signer list `package`'s root carries, once per repository: the saved one narrowed by what the
    /// index says now. `manager`'s index decides whether an answer is also saved in the home.
    ///
    /// # Errors
    ///
    /// Two lists with no common entry, and every index failure that is not an outage.
    async fn note_signer_list(&self, manager: &PackageManager, package: &PackageRef) -> Result<()> {
        let key = (package.registry().to_string(), package.repository().to_string());
        let lists = || {
            self.signer_lists
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        if lists().contains_key(&key) {
            return Ok(());
        }
        let adoption = manager.index().adopt_publishers(package).await?;
        let list = match manager.index().declared_publishers(package).await? {
            DeclaredPublishers::Declared(value) => Some(value),
            DeclaredPublishers::Diverged => {
                let refusal = crate::Error::Rounds(RoundsError::publishers_diverged(package));
                return Err(Error::package(package.clone(), PackageErrorKind::Internal(refusal)));
            }
            DeclaredPublishers::Undeclared => {
                if matches!(adoption, PublishersAdoption::Offline | PublishersAdoption::Unreachable) {
                    log::warn!(
                        "the signer list of '{}/{}' is unknown, so this export adds none; an export directory written before \
                         keeps the list it holds; run 'ocx index update {}' while online and export again",
                        package.registry(),
                        package.repository(),
                        index_update_target(package)
                    );
                }
                None
            }
        };
        lists().insert(key, list);
        Ok(())
    }

    /// Exports the referrers of `subject`, theirs in turn, and the list that names them: what the registry answers,
    /// joined with what a check of this home accepted and with what the attached directories and the export hold.
    async fn export_referrers(
        &self,
        manager: &PackageManager,
        registry: &str,
        subject: &Digest,
        transport: Option<&OciIdentifier>,
        depth: usize,
        seen: &mut BTreeSet<Digest>,
    ) -> Result<()> {
        if depth >= MAX_REFERRER_DEPTH {
            return Err(ClientError::TraversalLimitExceeded {
                limit_kind: TraversalLimit::ReferrerDepth,
                limit: MAX_REFERRER_DEPTH,
                actual: depth.saturating_add(1),
                subject: subject.to_string(),
            }
            .into());
        }
        let asked = transport.map_or_else(|| registry.to_owned(), |at| at.without_specifiers().to_string());
        // Also what ends a cycle.
        if !self
            .listed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((asked, subject.clone()))
        {
            return Ok(());
        }

        let stored = self.stored_referrers(manager, registry, subject).await?;
        let mut answer = Answer::default();
        let mut complete = stored.complete;
        if let (Some(client), Some(transport)) = (manager.client(), transport) {
            match answer.ask(client, transport, subject, depth == 0).await {
                Ok(()) => complete = true,
                Err(error) if complete || !stored.entries.is_empty() => {
                    log::warn!("referrers of {subject} not listed ({error}); using the ones found locally");
                    complete = false;
                }
                Err(error) => return Err(error.into()),
            }
        } else if manager.is_offline() && !complete {
            // Offline with no complete local listing would export a silent subset; `--no-referrers` opts out.
            log::error!("referrers of {subject} cannot be listed offline; pass --no-referrers to skip them");
            return Err(Error::OfflineMode);
        }

        let mut entries = Vec::new();
        for named in answer.join(stored) {
            let referrer = &named.digest;
            if !seen.contains(referrer) && seen.len() >= MAX_REFERRERS_PER_SUBJECT {
                if !named.answered {
                    log::warn!(
                        "{subject} has more than {MAX_REFERRERS_PER_SUBJECT} referrers; stored ones are left out"
                    );
                    complete = false;
                    break;
                }
                return Err(ClientError::TraversalLimitExceeded {
                    limit_kind: TraversalLimit::ReferrersPerLeaf,
                    limit: MAX_REFERRERS_PER_SUBJECT,
                    actual: seen.len().saturating_add(1),
                    subject: subject.to_string(),
                }
                .into());
            }
            let (bytes, is_index) = if named.answered {
                self.copy_referrer(manager, registry, referrer, transport).await?
            } else {
                match self
                    .copy_stored_referrer(manager, registry, subject, &named, depth)
                    .await
                {
                    Ok(Some(copied)) => copied,
                    Ok(None) => continue,
                    // Only a list on this machine names it, and a list proves nothing: it never ends the export.
                    Err(error) => {
                        let reason = ocx_util::error::render_chain(&error);
                        log::warn!("the stored referrer {referrer} of {subject} is left out: {reason}");
                        complete = false;
                        continue;
                    }
                }
            };
            entries.push(Referrer::of_manifest(referrer, &bytes).with_tags(named.tags));
            if is_index {
                log::warn!("referrer {referrer} of {subject} is an image index; its children are not exported");
                complete = false;
                continue;
            }
            if seen.insert(referrer.clone()) {
                self.referrer_count.fetch_add(1, Ordering::Relaxed);
            }
            Box::pin(self.export_referrers(manager, registry, referrer, transport, depth + 1, seen)).await?;
        }
        // After everything it names, and also when it names nothing: then it says so.
        let (root, registry, subject) = (self.out_blobs.clone(), registry.to_owned(), subject.clone());
        tokio::task::spawn_blocking(move || ReferrerList { entries, complete }.write(&root, &registry, &subject))
            .await
            .map_err(|join| crate::error::join_error(&self.out_blobs, join))?
            .map_err(|error| self.lookup_error(error))
    }

    /// The accepted entries of the home, and every entry of the attached directories and of the export itself.
    async fn stored_referrers(
        &self,
        manager: &PackageManager,
        registry: &str,
        subject: &Digest,
    ) -> Result<ReferrerList> {
        let mut stored = self.attached.referrers(registry, subject).await;
        let home = manager.file_structure().blobs.root().to_path_buf();
        let (at, registry, subject) = (home.clone(), registry.to_owned(), subject.clone());
        let held = tokio::task::spawn_blocking(move || ReferrerList::read_or_warn(&at, &registry, &subject, false))
            .await
            .map_err(|join| crate::error::join_error(&home, join))?;
        stored.join(held.entries.into_iter().filter(|entry| entry.accepted));
        Ok(stored)
    }

    /// Copies the manifest of one referrer and, unless it is an image index, what it names into the export. Returns
    /// the manifest and whether it is an index.
    async fn copy_referrer(
        &self,
        manager: &PackageManager,
        registry: &str,
        referrer: &Digest,
        transport: Option<&OciIdentifier>,
    ) -> Result<(Vec<u8>, bool)> {
        let missing = || {
            let named = PackageRef::new_registry("", registry).clone_with_digest(referrer.clone());
            missing_blob(manager, &named)
        };
        let fetch = match transport {
            Some(location) => Ok(Fetch::Manifest {
                identifier: location.clone_with_digest(referrer.clone()),
            }),
            None => Err(missing()),
        };
        self.copy_blob(manager, registry, referrer, None, fetch, missing())
            .await?;
        let bytes = self.read_local(registry, referrer).await?.ok_or_else(missing)?;
        let image = match serde_json::from_slice(&bytes).map_err(Error::SerializationFailure)? {
            ocx_oci::Manifest::Image(image) => image,
            ocx_oci::Manifest::ImageIndex(_) => return Ok((bytes, true)),
        };
        for descriptor in std::iter::once(&image.config).chain(image.layers.iter()) {
            let digest = Digest::try_from(descriptor.digest.as_str())?;
            let fetch = match transport {
                Some(location) => Ok(Fetch::Blob {
                    identifier: location.pinned_at(digest.clone()),
                    descriptor: descriptor.clone(),
                }),
                None => Err(missing()),
            };
            let size = u64::try_from(descriptor.size).ok();
            self.copy_blob(manager, registry, &digest, size, fetch, missing())
                .await?;
        }
        Ok((bytes, false))
    }

    /// [`Self::copy_referrer`] for an entry only a list on this machine names, from this machine alone; `None` unless
    /// its manifest names `subject` or was found behind a cosign tag the registry does not answer.
    ///
    /// # Errors
    ///
    /// The manifest or a part of it is not stored, is damaged, or sits deeper than an export goes.
    async fn copy_stored_referrer(
        &self,
        manager: &PackageManager,
        registry: &str,
        subject: &Digest,
        named: &Named,
        depth: usize,
    ) -> Result<Option<(Vec<u8>, bool)>> {
        let missing = |digest: &Digest| {
            let named = PackageRef::new_registry("", registry).clone_with_digest(digest.clone());
            Error::package(named, PackageErrorKind::NotFound)
        };
        let bytes = self.read_local(registry, &named.digest).await?;
        let bytes = bytes.ok_or_else(|| missing(&named.digest))?;
        let Some(facts) = ManifestFacts::parse(&bytes) else {
            return Ok(None);
        };
        if named.tags.is_empty() && !facts.names_subject(subject) {
            return Ok(None);
        }
        if depth.saturating_add(1) >= MAX_REFERRER_DEPTH {
            return Err(ClientError::TraversalLimitExceeded {
                limit_kind: TraversalLimit::ReferrerDepth,
                limit: MAX_REFERRER_DEPTH,
                actual: depth.saturating_add(2),
                subject: subject.to_string(),
            }
            .into());
        }
        // Before the first copy, so that an entry left out leaves nothing behind.
        for digest in facts.content() {
            let stored = self.lookup.open_stream(registry, &digest).await;
            stored
                .map_err(|error| self.lookup_error(error))?
                .ok_or_else(|| missing(&digest))?;
        }
        self.copy_referrer(manager, registry, &named.digest, None)
            .await
            .map(Some)
    }

    /// A verified metadata blob from the export, the home or a configured directory.
    async fn read_local(&self, registry: &str, digest: &Digest) -> Result<Option<Vec<u8>>> {
        self.lookup
            .read_metadata(registry, digest, MAX_MANIFEST_BYTES)
            .await
            .map_err(|error| self.lookup_error(error))
    }

    /// Puts one blob into `DIR/blobs`: the export itself, the home and the configured directories in order,
    /// then `fetch`. `size` is the descriptor's, `None` for a manifest. `missing` is the verdict when nothing local
    /// holds it and there is nothing to fetch from.
    async fn copy_blob(
        &self,
        manager: &PackageManager,
        registry: &str,
        digest: &Digest,
        size: Option<u64>,
        fetch: std::result::Result<Fetch, Error>,
        missing: Error,
    ) -> Result<WriteOutcome> {
        self.note_registry(registry)?;
        let mut walk = self
            .lookup
            .walk(registry, digest)
            .at_most(size.unwrap_or(MAX_MANIFEST_BYTES));
        while let Some(stream) = walk.next_source().await.map_err(|error| self.lookup_error(error))? {
            let origin = stream.origin;
            let length = stream.size;
            let writer = self.writer_for(registry, digest, size).await?;
            match copy_stream(stream.reader, writer, size.unwrap_or(MAX_MANIFEST_BYTES)).await {
                Ok(outcome) => return Ok(self.count(outcome, length)),
                Err(CopyError::Store(LookupError::DigestMismatch { .. })) => walk.reject(origin).await,
                Err(CopyError::Store(error)) => return Err(self.lookup_error(error)),
                Err(CopyError::Source(source)) => match self.lookup.cache().filter(|_| origin == LookupOrigin::Cache) {
                    Some(cache) => cache.warn_entry(digest, &format_args!("skipping cached blob {digest}: {source}")),
                    None => {
                        return Err(self.lookup_error(LookupError::Io {
                            path: self.out_blobs.clone(),
                            source,
                        }));
                    }
                },
            }
        }
        // A bad directory copy outranks "absent": the verdict is the corruption, not the missing source.
        let local = walk.exhausted().map_err(|error| self.lookup_error(error));
        let (fetch, client) = match (fetch, manager.client()) {
            (Ok(fetch), Some(client)) => (fetch, client),
            (Err(error), _) => {
                local?;
                return Err(error);
            }
            (Ok(_), None) => {
                local?;
                return Err(missing);
            }
        };
        let writer = self.writer_for(registry, digest, size).await?;
        let fetched = match fetch {
            Fetch::Blob { identifier, descriptor } => {
                let size = u64::try_from(descriptor.size).unwrap_or(0);
                client
                    .pull_blob_into(&identifier, &descriptor, writer)
                    .await
                    .map(|outcome| (outcome, size))
            }
            Fetch::Manifest { identifier } => match client.fetch_manifest_raw_bytes(&identifier).await {
                Ok(Some((bytes, _, _))) => {
                    let size = bytes.len() as u64;
                    write_bytes(writer, bytes)
                        .await
                        .map(|outcome| (outcome, size))
                        .map_err(|error| ClientError::Internal(Box::new(error)))
                }
                Ok(None) => return Err(missing),
                Err(error) => Err(error),
            },
        };
        match fetched {
            Ok((outcome, size)) => Ok(self.count(outcome, size)),
            Err(error) => {
                local?;
                Err(error.into())
            }
        }
    }

    /// The restricted index: one root per repository named by tag or bare, and per visited one with a signer list.
    async fn write_index(
        &self,
        manager: &PackageManager,
        packages: &[PackageRef],
        exported: &mut [ExportedPackage],
    ) -> Result<()> {
        let mut tags: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        for package in packages.iter().filter(|package| package.digest().is_none()) {
            tags.entry((package.registry().to_string(), package.repository().to_string()))
                .or_default()
                .insert(package.tag_or_latest().to_string());
        }
        let lists = self
            .signer_lists
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        for (key, list) in &lists {
            if list.is_some() {
                tags.entry(key.clone()).or_default();
            }
        }
        if tags.is_empty() {
            return Ok(());
        }
        let home = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: manager.effective_index_store(),
        });
        let out = ocx_index::IndexStore::new(self.out_blobs.with_file_name("index"));
        let mut rows: BTreeMap<(String, String), Vec<TagRow>> = BTreeMap::new();
        for ((registry, repository), names) in tags {
            let identifier = PackageRef::new_registry(&repository, &registry);
            let names: Vec<String> = names.into_iter().collect();
            let publishers = lists
                .get(&(registry.clone(), repository.clone()))
                .and_then(Option::as_ref);
            let written = ocx_index::export::write_export_index(&home, &out, &identifier, &names, publishers).await?;
            rows.insert((registry, repository), written);
        }
        for (package, entry) in packages.iter().zip(exported.iter_mut()) {
            if package.digest().is_some() {
                continue;
            }
            let key = (package.registry().to_string(), package.repository().to_string());
            let tag = package.tag_or_latest();
            entry.tags = Some(
                rows.get(&key)
                    .map(|written| written.iter().filter(|row| row.tag == tag).cloned().collect())
                    .unwrap_or_default(),
            );
        }
        Ok(())
    }

    /// The last file a run writes: a directory without it is not an export.
    async fn write_marker(&self) -> Result<()> {
        let marker = self
            .marker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let dir = self.out_blobs.parent().map(Path::to_path_buf).unwrap_or_default();
        let path = dir.clone();
        tokio::task::spawn_blocking(move || export_marker::write_marker(&dir, &marker))
            .await
            .map_err(|join| crate::error::join_error(&path, join))?
            .map_err(|error| self.lookup_error(error))
    }
}

/// Why a local `data` file did not reach the export: only a source failure lets the next source answer.
#[derive(Debug)]
enum CopyError {
    Source(std::io::Error),
    Store(LookupError),
}

/// Streams a local `data` file of at most `limit` bytes into `writer`, which verifies the digest before publishing.
async fn copy_stream(
    file: tokio::fs::File,
    writer: BlobWriter,
    limit: u64,
) -> std::result::Result<WriteOutcome, CopyError> {
    if writer.is_present() {
        return writer.finish().map_err(CopyError::Store);
    }
    let file = file.into_std().await;
    let root = writer.root().to_path_buf();
    tokio::task::spawn_blocking(move || {
        let (mut writer, root) = (writer, root);
        // One byte past the limit, so an over-long source is seen and never fills the disk.
        let mut file = file.take(limit.saturating_add(1));
        let mut buffer = vec![0u8; 64 * 1024];
        let mut copied = 0u64;
        loop {
            let read = file.read(&mut buffer).map_err(CopyError::Source)?;
            if read == 0 {
                break;
            }
            copied += read as u64;
            if copied > limit {
                return Err(CopyError::Store(LookupError::DigestMismatch {
                    path: root,
                    expected: writer.digest().to_string(),
                    actual: format!("more than {limit} bytes"),
                }));
            }
            writer.write(&buffer[..read]).map_err(|source| {
                CopyError::Store(LookupError::Io {
                    path: root.clone(),
                    source,
                })
            })?;
        }
        writer.finish().map_err(CopyError::Store)
    })
    .await
    .map_err(|join| {
        CopyError::Store(LookupError::Io {
            path: PathBuf::new(),
            source: std::io::Error::other(join),
        })
    })?
}

async fn write_bytes(writer: BlobWriter, bytes: Vec<u8>) -> std::result::Result<WriteOutcome, LookupError> {
    tokio::task::spawn_blocking(move || {
        let mut writer = writer;
        let root = writer.root().to_path_buf();
        writer
            .write(&bytes)
            .map_err(|source| LookupError::Io { path: root, source })?;
        writer.finish()
    })
    .await
    .map_err(|join| LookupError::Io {
        path: PathBuf::new(),
        source: std::io::Error::other(join),
    })?
}

/// The verdict for a blob nowhere local: offline is a policy refusal, online it is simply absent.
fn missing_blob(manager: &PackageManager, package: &PackageRef) -> Error {
    if manager.is_offline() {
        Error::OfflineMode
    } else {
        Error::package(package.clone(), PackageErrorKind::NotFound)
    }
}

fn resolve_error(manager: &PackageManager, package: &PackageRef, kind: PackageErrorKind) -> Error {
    if manager.is_offline()
        && matches!(
            kind,
            PackageErrorKind::NotFound
                | PackageErrorKind::NoBuildForPlatform { .. }
                | PackageErrorKind::OfflineManifestMissing(_)
        )
    {
        return Error::OfflineMode;
    }
    Error::package(package.clone(), kind)
}

/// Resolves `package` once per platform to export: the named ones, or every platform an image index lists.
async fn resolve_targets(
    manager: &PackageManager,
    package: &PackageRef,
    platforms: &[Platform],
) -> std::result::Result<Vec<ResolvedChain>, PackageErrorKind> {
    let wanted: Vec<Platform> = if platforms.is_empty() {
        let (_, top) = resolve_top_manifest(manager.index(), package, ocx_index::IndexOperation::Resolve).await?;
        match top {
            ocx_oci::Manifest::Image(_) => vec![Platform::any()],
            ocx_oci::Manifest::ImageIndex(index) => index
                .manifests
                .iter()
                .map(|entry| Platform::try_from(entry.platform.clone()).unwrap_or_else(|_| Platform::any()))
                .collect(),
        }
    } else {
        platforms.to_vec()
    };
    let mut targets: Vec<ResolvedChain> = Vec::new();
    for platform in wanted {
        let resolved = manager.resolve(package, platform).await?;
        if !targets
            .iter()
            .any(|known| known.pinned.digest() == resolved.pinned.digest())
        {
            targets.push(resolved);
        }
    }
    Ok(targets)
}

/// Puts the image index a resolve recorded in the local index into the home blobs, which no digest read serves
/// from a source that answers only by tag.
async fn stage_dispatch_from_index(manager: &PackageManager, resolved: &ResolvedChain) -> Result<()> {
    let Some(blob) = resolved
        .chain
        .iter()
        .find(|blob| blob.role == super::resolve::ChainRole::Index)
    else {
        return Ok(());
    };
    let (registry, digest) = (blob.identifier.registry(), blob.identifier.digest());
    let blobs = &manager.file_structure().blobs;
    if blobs.read_blob(registry, &digest).await?.is_some() {
        return Ok(());
    }
    let object = manager
        .effective_index_store()
        .read_dispatch_object(registry, blob.identifier.repository(), &digest)
        .await?;
    if let Some(bytes) = object.filter(|bytes| digest.algorithm().hash(bytes) == digest) {
        blobs.write_blob(registry, &digest, &bytes).await?;
    }
    Ok(())
}

/// Writes the index document a tag names into the home blobs, when it is the digest the snapshot froze.
async fn stage_index_by_tag(manager: &PackageManager, by_tag: &PackageRef, expected: &Digest) -> Result<()> {
    let Some((bytes, digest, _)) = manager.index().fetch_manifest_raw_bytes(by_tag).await? else {
        return Ok(());
    };
    if digest != *expected || digest.algorithm().hash(&bytes) != *expected {
        return Ok(());
    }
    manager
        .file_structure()
        .blobs
        .write_blob(by_tag.registry(), expected, &bytes)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use ocx_exit::{ClassifyExitCode, ExitCode};
    use ocx_oci::PackageRef;
    use ocx_oci::client::test_transport::{StubTransportData, stub_client};
    use tempfile::TempDir;

    use super::*;
    use crate::Error;
    use crate::test_support::export_fixture::{
        Package, REGISTRY, REPO, linux_amd64, listed, mark_complete, merge_list, offline_manager, online_manager,
        read_list, referrer, tagged,
    };

    fn request(output: &std::path::Path, packages: Vec<PackageRef>) -> ExportRequest {
        ExportRequest {
            output: output.to_path_buf(),
            packages,
            lock_pins: Vec::new(),
            platforms: vec![linux_amd64()],
            // The fixture managers carry no client, so a referrer listing could never complete.
            referrers: false,
            archive: false,
        }
    }

    fn exit_of(error: &Error) -> Option<ExitCode> {
        error.classify()
    }

    /// A home that pins `TAG` and holds every blob of the layered package, with a source for the tag.
    async fn complete_home(dir: &TempDir, package: &Package) -> PackageManager {
        let manager = online_manager(dir.path(), package.source());
        package.write_blobs(&manager.file_structure().blobs, true).await;
        manager
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn digest_needs_one_platform() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let by_digest = PackageRef::new_registry(REPO, REGISTRY).clone_with_digest(package.leaf.clone());
        let mut none = request(out.path(), vec![by_digest.clone()]);
        none.platforms = Vec::new();
        let mut two = request(out.path(), vec![by_digest]);
        two.platforms = vec![linux_amd64(), "linux/arm64".parse().unwrap()];

        for refused in [none, two] {
            let error = manager
                .export(refused)
                .await
                .expect_err("a digest needs exactly one platform");
            assert_eq!(exit_of(&error), Some(ExitCode::UsageError), "{error}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn offline_missing_archive_is_81() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        package.seed_home(home.path()).await;

        let error = offline_manager(home.path())
            .export(request(out.path(), vec![tagged()]))
            .await
            .expect_err("the layer archive is nowhere local");

        assert_eq!(exit_of(&error), Some(ExitCode::PolicyBlocked), "{error}");
        assert!(
            !out.path().join("ocx-export.json").is_file(),
            "a failed run writes no marker"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn offline_unknown_tag_is_81() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();

        let error = offline_manager(home.path())
            .export(request(out.path(), vec![tagged()]))
            .await
            .expect_err("an empty offline home pins no tag");

        assert_eq!(exit_of(&error), Some(ExitCode::PolicyBlocked), "{error}");
        assert!(
            !out.path().join("ocx-export.json").is_file(),
            "a failed run writes no marker"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn first_sight_tag_commits_home_pin() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;

        manager.export(request(out.path(), vec![tagged()])).await.unwrap();

        let pinned = manager
            .index()
            .fetch_manifest_digest(&tagged(), ocx_index::IndexOperation::Query)
            .await
            .unwrap();
        assert_eq!(
            pinned,
            Some(package.dispatch),
            "exporting a first-sight tag pins it in the home"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn slug_collision_refused() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        std::fs::write(
            out.path().join("ocx-export.json"),
            r#"{"format_version":1,"registries":{"Example.com":"Example.com"}}"#,
        )
        .unwrap();

        let error = manager
            .export(request(out.path(), vec![tagged()]))
            .await
            .expect_err("'example.com' folds onto 'Example.com'");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert_eq!(exit_of(&error), Some(ExitCode::DataError));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn registry_slugged_locks_refused() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let reserved = PackageRef::new_registry(REPO, "locks").clone_with_tag("3.28");

        let error = manager
            .export(request(out.path(), vec![reserved]))
            .await
            .expect_err("import refuses a registry slugged 'locks'");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert!(
            error.to_string().contains("'locks'"),
            "names the reserved slug: {error}"
        );
        assert_eq!(exit_of(&error), Some(ExitCode::DataError));
        assert!(
            !out.path().join("ocx-export.json").is_file(),
            "a refused run writes no marker"
        );
        assert!(
            !out.path().join("blobs").join("locks").exists(),
            "the refusal comes before any blob is written"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn archive_writes_one_file_that_imports_elsewhere() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let package = Package::layerless();
        let manager = complete_home(&home, &package).await;
        let archive = work.path().join("bundle.tar");
        let mut archived = request(&archive, vec![tagged()]);
        archived.archive = true;

        let outcome = manager.export(archived).await.unwrap();

        assert_eq!(outcome.output_dir, archive);
        assert!(archive.is_file(), "the output is a file, not a directory");
        let mut names = Vec::new();
        for entry in tar::Archive::new(std::fs::File::open(&archive).unwrap())
            .entries()
            .unwrap()
        {
            names.push(entry.unwrap().path().unwrap().to_string_lossy().into_owned());
        }
        assert!(
            names
                .iter()
                .any(|name| name.trim_start_matches("./") == "ocx-export.json"),
            "{names:?}"
        );

        let other = TempDir::new().unwrap();
        let target = offline_manager(other.path());
        target
            .import(
                crate::tasks::import::ImportRequest {
                    input: archive,
                    packages: Vec::new(),
                    platforms: vec![linux_amd64()],
                },
                ocx_index::LocalIndex::new(ocx_index::LocalConfig {
                    index_store: target.effective_index_store(),
                }),
            )
            .await
            .unwrap();
        let pinned = target
            .index()
            .fetch_manifest_digest(&tagged(), ocx_index::IndexOperation::Query)
            .await
            .unwrap();
        assert_eq!(pinned, Some(package.dispatch));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn archive_onto_a_directory_is_refused() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let mut archived = request(out.path(), vec![tagged()]);
        archived.archive = true;

        let error = manager
            .export(archived)
            .await
            .expect_err("a directory is not replaced by a file");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert!(
            error
                .to_string()
                .contains("pass a file path, or drop --archive to export into it"),
            "{error}"
        );
        assert_eq!(exit_of(&error), Some(ExitCode::DataError));
        assert!(out.path().is_dir());
    }

    /// Every file under the home's `locks/` directory.
    fn lock_files(manager: &PackageManager) -> usize {
        fn count(dir: &std::path::Path) -> usize {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return 0;
            };
            entries
                .map(|entry| entry.unwrap().path())
                .map(|path| if path.is_dir() { count(&path) } else { 1 })
                .sum()
        }
        count(&manager.file_structure().locks)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn archive_leaves_no_lock_file_and_directory_export_still_takes_one() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let empty = lock_files(&manager);
        manager
            .export(request(&work.path().join("first"), vec![tagged()]))
            .await
            .unwrap();
        let after_directory = lock_files(&manager);
        assert!(after_directory > empty, "a directory export is serialized by a lock");

        let mut archived = request(&work.path().join("bundle.tar"), vec![tagged()]);
        archived.archive = true;
        manager.export(archived).await.unwrap();

        assert_eq!(
            lock_files(&manager),
            after_directory,
            "an archive export adds no lock file"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn archive_creates_the_missing_parents_of_its_output() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let archive = work.path().join("a").join("b").join("bundle.tar");
        let mut archived = request(&archive, vec![tagged()]);
        archived.archive = true;

        manager.export(archived).await.unwrap();

        assert!(archive.is_file());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn archive_replaces_an_existing_file() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let archive = work.path().join("bundle.tar");
        std::fs::write(&archive, b"stale").unwrap();
        let mut archived = request(&archive, vec![tagged()]);
        archived.archive = true;

        manager.export(archived).await.unwrap();

        assert!(
            tar::Archive::new(std::fs::File::open(&archive).unwrap())
                .entries()
                .unwrap()
                .any(|entry| entry
                    .unwrap()
                    .path()
                    .unwrap()
                    .to_string_lossy()
                    .trim_start_matches("./")
                    == "ocx-export.json"),
            "the stale file is replaced by an archive holding the marker"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_archive_export_leaves_the_output_and_its_directory_untouched() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let archive = work.path().join("bundle.tar");
        std::fs::write(&archive, b"previous").unwrap();
        let mut archived = request(&archive, vec![tagged()]);
        archived.archive = true;

        let error = offline_manager(home.path())
            .export(archived)
            .await
            .expect_err("an empty offline home pins no tag");

        assert_eq!(exit_of(&error), Some(ExitCode::PolicyBlocked), "{error}");
        assert_eq!(std::fs::read(&archive).unwrap(), b"previous");
        let names: Vec<_> = std::fs::read_dir(work.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from("bundle.tar")]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_usage_error_on_the_archive_path_creates_nothing() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let by_digest = PackageRef::new_registry(REPO, REGISTRY).clone_with_digest(package.leaf.clone());
        let archive = work.path().join("new").join("bundle.tar");
        let mut archived = request(&archive, vec![by_digest]);
        archived.platforms = Vec::new();
        archived.archive = true;

        let error = manager
            .export(archived)
            .await
            .expect_err("a digest needs exactly one platform");

        assert_eq!(exit_of(&error), Some(ExitCode::UsageError), "{error}");
        assert!(!work.path().join("new").exists(), "no parent directory is created");
        assert!(
            std::fs::read_dir(manager.file_structure().temp.root())
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(true),
            "no scratch directory is left behind"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unwritable_parent_is_a_permission_refusal() {
        use std::os::unix::fs::PermissionsExt;
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let locked = work.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        // Root bypasses the mode, so the refusal below could never fire.
        if std::fs::create_dir(locked.join("probe")).is_ok() {
            return;
        }
        let mut archived = request(&locked.join("sub").join("bundle.tar"), vec![tagged()]);
        archived.archive = true;

        let error = manager
            .export(archived)
            .await
            .expect_err("the parent cannot be created");

        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert_eq!(exit_of(&error), Some(ExitCode::PermissionDenied), "{error}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn marker_written_last() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;

        manager.export(request(out.path(), vec![tagged()])).await.unwrap();

        let marker = std::fs::metadata(out.path().join("ocx-export.json"))
            .expect("marker written")
            .modified()
            .unwrap();
        let catalog =
            std::fs::metadata(ocx_index::IndexStore::new(out.path().join("index")).source_catalog_path(REGISTRY))
                .expect("catalog written")
                .modified()
                .unwrap();
        assert!(marker >= catalog, "the marker is the last file a run writes");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn root_export_writes_no_index() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let mut pins = request(out.path(), Vec::new());
        pins.lock_pins = vec![LockPin {
            identifier: package.leaf_id(),
            platform: linux_amd64(),
        }];

        let outcome = manager.export(pins).await.unwrap();

        assert!(!out.path().join("index").exists(), "lock pins write no index");
        assert!(out.path().join("ocx-export.json").is_file());
        assert!(outcome.packages.iter().all(|exported| exported.tags.is_none()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn snapshot_companions_exported() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::layerless();
        let snapshot = crate::patch::PatchSnapshot {
            version: crate::patch::SnapshotVersion::CURRENT,
            companions: [(
                crate::patch::snapshot::companion_key(&tagged()),
                package.dispatch.clone(),
            )]
            .into(),
            descriptors: Default::default(),
        };
        let manager = online_manager(home.path(), package.source()).with_patch_snapshot(Some(snapshot));
        package.write_blobs(&manager.file_structure().blobs, false).await;

        manager.export(request(out.path(), Vec::new())).await.unwrap();

        let leaf = ocx_oci::blob_lookup::blob_data_path(&out.path().join("blobs"), REGISTRY, &package.leaf);
        assert!(leaf.is_file(), "a snapshot-pinned companion travels with the export");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn offline_without_complete_referrer_listing_is_81() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        package.seed_home(home.path()).await;
        let manager = offline_manager(home.path());
        package.write_blobs(&manager.file_structure().blobs, true).await;

        let mut with_referrers = request(out.path(), vec![tagged()]);
        with_referrers.referrers = true;
        let error = manager
            .export(with_referrers)
            .await
            .expect_err("no complete local referrer listing offline");

        assert_eq!(exit_of(&error), Some(ExitCode::PolicyBlocked), "{error}");
        assert!(matches!(error, Error::OfflineMode), "{error}");
        manager
            .export(request(out.path(), vec![tagged()]))
            .await
            .expect("--no-referrers opts out");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shard_collision_is_export_dir_invalid() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let package = Package::new();
        let manager = complete_home(&home, &package).await;
        let blobs = out.path().join("blobs");
        let shard = ocx_oci::blob_lookup::blob_dir_path(&blobs, REGISTRY, &package.leaf);
        std::fs::create_dir_all(&shard).unwrap();
        std::fs::write(shard.join("data"), b"not the leaf manifest").unwrap();
        std::fs::write(shard.join("digest"), format!("sha256:{}", "0".repeat(64))).unwrap();

        let error = manager
            .export(request(out.path(), vec![tagged()]))
            .await
            .expect_err("another digest owns the shard");

        assert!(matches!(error, Error::ExportDirInvalid { .. }), "{error}");
        assert_eq!(exit_of(&error), Some(ExitCode::DataError));
    }

    #[tokio::test]
    async fn present_destination_is_not_read_again() {
        use sha2::Digest as _;
        let dir = TempDir::new().unwrap();
        let bytes = b"layer bytes";
        let digest = Digest::Sha256(hex::encode(sha2::Sha256::digest(bytes)));
        let mut writer = BlobWriter::root_for(dir.path(), REGISTRY, &digest, None).unwrap();
        writer.write(bytes).unwrap();
        writer.finish().unwrap();
        // A write-only handle fails on any read, so reaching the source at all turns this red.
        let source = tokio::fs::File::create(dir.path().join("probe")).await.unwrap();

        let writer = BlobWriter::root_for(dir.path(), REGISTRY, &digest, None).unwrap();
        let outcome = copy_stream(source, writer, 64).await.unwrap();

        assert_eq!(outcome, WriteOutcome::AlreadyPresent);
    }

    // NTFS allocates what `set_len` asks for, so the file is not sparse there and fills the disk.
    #[cfg(not(target_os = "windows"))]
    #[tokio::test]
    async fn an_over_long_source_is_a_mismatch_and_is_not_copied_whole() {
        let dir = TempDir::new().unwrap();
        let digest = ocx_oci::Algorithm::Sha256.hash(b"layer bytes");
        let source = dir.path().join("sparse");
        std::fs::File::create(&source).unwrap().set_len(1 << 40).unwrap();
        let source = tokio::fs::File::open(&source).await.unwrap();
        let writer = BlobWriter::root_for(dir.path(), REGISTRY, &digest, Some(11)).unwrap();

        let error = tokio::time::timeout(std::time::Duration::from_secs(20), copy_stream(source, writer, 11))
            .await
            .expect("the source is bounded")
            .expect_err("over the limit");

        let CopyError::Store(LookupError::DigestMismatch { actual, .. }) = error else {
            panic!("{error:?}");
        };
        assert_eq!(actual, "more than 11 bytes", "stopped at the limit, not hashed whole");
    }

    #[tokio::test]
    async fn an_unreadable_source_is_told_apart_from_a_failed_store() {
        let dir = TempDir::new().unwrap();
        let digest = ocx_oci::Algorithm::Sha256.hash(b"layer bytes");
        // A write-only handle fails on the first read.
        let source = tokio::fs::File::create(dir.path().join("probe")).await.unwrap();
        let writer = BlobWriter::root_for(dir.path(), REGISTRY, &digest, None).unwrap();

        let error = copy_stream(source, writer, 64).await.expect_err("unreadable");

        assert!(matches!(error, CopyError::Source(_)), "{error:?}");
    }

    /// A cache writer lists a servable self-anchored referrer, a missing blob and a non-manifest blob under a
    /// true subject: the export carries none of them.
    #[tokio::test(flavor = "multi_thread")]
    async fn referrers_planted_in_the_cache_are_not_exported() {
        use ocx_oci::blob_lookup::{BlobCacheDir, BlobLookup, blob_dir_path};

        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let cache = TempDir::new().unwrap();
        let manager = offline_manager(home.path());
        let home_blobs = &manager.file_structure().blobs;
        let (manifest, _) = rule_set_in(home_blobs, "example.com").await;
        let (real, _) = signature_referrer_in(home_blobs, "example.com", &manifest).await;
        // Offline, so only an attached directory's `complete` answers for the subject and its referrer.
        let attached = TempDir::new().unwrap();
        mark_complete(attached.path(), "example.com", &manifest);
        mark_complete(attached.path(), "example.com", &real);

        let planted_store = ocx_store::file_structure::BlobStore::new(cache.path());
        // Same shape as the real one, one byte longer, so its digest differs.
        let bytes = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","artifactType":"{}","config":{{"mediaType":"application/vnd.oci.empty.v1+json","digest":"{}","size":3}},"layers":[],"subject":{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"{manifest}","size":1}}}}"#,
            ocx_oci::referrer::media_types::COSIGN_SIG_ARTIFACT_TYPE,
            ocx_oci::Algorithm::Sha256.hash(b"{ }"),
        )
        .into_bytes();
        let anchored = ocx_oci::Algorithm::Sha256.hash(&bytes);
        planted_store
            .write_blob("example.com", &ocx_oci::Algorithm::Sha256.hash(b"{ }"), b"{ }")
            .await
            .unwrap();
        planted_store
            .write_blob("example.com", &anchored, &bytes)
            .await
            .unwrap();
        let missing = ocx_oci::Algorithm::Sha256.hash(b"nothing serves this");
        let junk = ocx_oci::Algorithm::Sha256.hash(b"not a manifest");
        planted_store
            .write_blob("example.com", &junk, b"not a manifest")
            .await
            .unwrap();
        for name in [&anchored, &missing, &junk] {
            let entry = referrer(cache.path(), "example.com", name);
            merge_list(cache.path(), "example.com", &manifest, &[entry]);
        }

        let cache_dir = BlobCacheDir::at(cache.path().to_path_buf());
        let lookup = BlobLookup::new(vec![attached.path().to_path_buf()], Some(cache_dir));
        let manager = manager.with_blob_lookup(std::sync::Arc::new(lookup));
        let mut export = request(out.path(), Vec::new());
        export.referrers = true;
        let run = Run::new(&manager, &export, ExportMarker::default()).unwrap();
        run.export_rule_set(
            &manager,
            &SnapshotRuleSet {
                source: RULE_SET_SOURCE.to_string(),
                digest: manifest.clone(),
            },
        )
        .await
        .expect("planted names never fail an export");

        let blobs = out.path().join("blobs");
        assert!(
            blob_dir_path(&blobs, "example.com", &real).exists(),
            "the real one travels"
        );
        assert_eq!(listed(&blobs, "example.com", &manifest), vec![real], "no planted entry");
        for planted in [&anchored, &missing, &junk] {
            assert!(
                !blob_dir_path(&blobs, "example.com", planted).exists(),
                "{planted} must not travel"
            );
        }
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

    /// A cosign-typed signature referrer of `subject` in `blobs`, listed as accepted; returns its digests.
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
        let entry = crate::test_support::export_fixture::referrer(blobs.root(), registry, &referrer);
        merge_list(blobs.root(), registry, subject, &[entry.accepted(true)]);
        (referrer, config)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn export_carries_pinned_rule_sets_and_referrers() {
        use ocx_oci::blob_lookup::blob_dir_path;

        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let manager = offline_manager(home.path());
        let home_blobs = &manager.file_structure().blobs;
        let (manifest, config) = rule_set_in(home_blobs, "example.com").await;
        let (signature, signature_config) = signature_referrer_in(home_blobs, "example.com", &manifest).await;
        let attached = TempDir::new().unwrap();
        mark_complete(attached.path(), "example.com", &manifest);
        mark_complete(attached.path(), "example.com", &signature);
        let lookup = BlobLookup::new(vec![attached.path().to_path_buf()], None);
        let manager = manager.clone().with_blob_lookup(std::sync::Arc::new(lookup));
        let mut export = request(out.path(), Vec::new());
        export.referrers = true;
        let run = Run::new(&manager, &export, ExportMarker::default()).unwrap();

        run.export_rule_set(
            &manager,
            &SnapshotRuleSet {
                source: RULE_SET_SOURCE.to_string(),
                digest: manifest.clone(),
            },
        )
        .await
        .expect("a rule set held locally exports");

        let blobs = out.path().join("blobs");
        for digest in [&manifest, &config, &signature, &signature_config] {
            assert!(
                blob_dir_path(&blobs, "example.com", digest).exists(),
                "{digest} must travel with the rule set"
            );
        }
        let list = read_list(&blobs, "example.com", &manifest);
        assert!(list.complete, "the attached directory answered");
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.entries[0].digest, signature);
        assert!(!list.entries[0].accepted, "an export never says accepted");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn export_of_a_rule_set_absent_everywhere_offline_is_refused() {
        let home = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let manager = offline_manager(home.path());
        let run = Run::new(&manager, &request(out.path(), Vec::new()), ExportMarker::default()).unwrap();
        let error = run
            .export_rule_set(
                &manager,
                &SnapshotRuleSet {
                    source: RULE_SET_SOURCE.to_string(),
                    digest: Digest::Sha256("d".repeat(64)),
                },
            )
            .await
            .expect_err("nothing local holds the manifest");
        assert!(exit_of(&error).is_some(), "{error}");
    }

    // ── the list an export writes ───────────────────────────────────────────

    /// A referrer of `subject` in `blobs`; `nonce` varies the digest. A `.sig`-shaped one names no subject.
    async fn manifest_in(blobs: &Path, subject: Option<&Digest>, nonce: u32) -> Digest {
        let store = ocx_store::file_structure::BlobStore::new(blobs.to_path_buf());
        let bytes = manifest_bytes(blobs, subject, nonce).await;
        let digest = ocx_oci::Algorithm::Sha256.hash(&bytes);
        store.write_blob("example.com", &digest, &bytes).await.unwrap();
        digest
    }

    async fn manifest_bytes(blobs: &Path, subject: Option<&Digest>, nonce: u32) -> Vec<u8> {
        let store = ocx_store::file_structure::BlobStore::new(blobs.to_path_buf());
        let config = ocx_oci::Algorithm::Sha256.hash(b"{}");
        store.write_blob("example.com", &config, b"{}").await.unwrap();
        let mut manifest = serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "artifactType": "application/x-nested",
            "config": {"mediaType": "application/vnd.oci.empty.v1+json", "digest": config.to_string(), "size": 2},
            "layers": [],
            "annotations": {"nonce": nonce.to_string()},
        });
        if let Some(subject) = subject {
            manifest["subject"] = serde_json::json!({
                "mediaType": "application/vnd.oci.image.manifest.v1+json",
                "digest": subject.to_string(),
                "size": 1,
            });
        }
        serde_json::to_vec(&manifest).unwrap()
    }

    /// Exports the referrers of `subject` from `manager`, asking the repository the stub serves when `online`.
    async fn export_list(
        manager: &PackageManager,
        out: &Path,
        subject: &Digest,
        online: bool,
    ) -> Result<ocx_oci::blob_lookup::referrers::ReferrerList> {
        let mut export = request(out, Vec::new());
        export.referrers = true;
        let run = Run::new(manager, &export, ExportMarker::default()).unwrap();
        let transport = OciIdentifier::parse_repository_pointer("oci://example.com/cmake").unwrap();
        run.export_referrers(
            manager,
            "example.com",
            subject,
            online.then_some(&transport),
            0,
            &mut BTreeSet::new(),
        )
        .await?;
        Ok(read_list(&out.join("blobs"), "example.com", subject))
    }

    /// A manager whose client is the stub over `data`.
    fn stub_manager(home: &Path, data: &StubTransportData) -> PackageManager {
        let base = offline_manager(home);
        PackageManager::new(
            base.file_structure().clone(),
            base.index().clone(),
            Some(stub_client(data)),
            "example.com",
        )
    }

    fn digests(list: &ocx_oci::blob_lookup::referrers::ReferrerList) -> BTreeSet<Digest> {
        list.entries.iter().map(|entry| entry.digest.clone()).collect()
    }

    /// Serves `bytes` as the manifest at `reference` of the stub repository.
    fn serve(data: &StubTransportData, reference: &str, bytes: &[u8]) {
        let digest = ocx_oci::Algorithm::Sha256.hash(bytes).to_string();
        data.write()
            .manifests
            .insert(format!("example.com/cmake{reference}"), (bytes.to_vec(), digest));
    }

    /// Lists `bytes` as a referrer of `subject` on the stub registry.
    fn serve_referrer(data: &StubTransportData, subject: &Digest, bytes: &[u8]) -> Digest {
        let digest = ocx_oci::Algorithm::Sha256.hash(bytes);
        serve(data, &format!("@{digest}"), bytes);
        data.write()
            .referrers
            .entry(format!("cmake@{subject}"))
            .or_default()
            .push(ocx_oci::Descriptor {
                media_type: ocx_oci::OCI_IMAGE_MEDIA_TYPE.to_string(),
                digest: digest.to_string(),
                size: bytes.len() as i64,
                ..ocx_oci::Descriptor::default()
            });
        data.write()
            .blobs
            .insert(ocx_oci::Algorithm::Sha256.hash(b"{}").to_string(), b"{}".to_vec());
        digest
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_subject_without_referrers_gets_an_empty_complete_list() {
        let (home, out) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let data = StubTransportData::new();
        let subject = Digest::Sha256("b".repeat(64));

        let list = export_list(&stub_manager(home.path(), &data), out.path(), &subject, true)
            .await
            .unwrap();

        assert!(list.complete && list.entries.is_empty(), "{list:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_export_joins_the_registry_the_accepted_home_entries_and_the_attached_directories() {
        let (home, out, attached) = (
            TempDir::new().unwrap(),
            TempDir::new().unwrap(),
            TempDir::new().unwrap(),
        );
        let data = StubTransportData::new();
        let subject = Digest::Sha256("b".repeat(64));
        let scratch = TempDir::new().unwrap();
        let remote = serve_referrer(
            &data,
            &subject,
            &manifest_bytes(scratch.path(), Some(&subject), 0).await,
        );
        let manager = stub_manager(home.path(), &data);
        let home_blobs = manager.file_structure().blobs.root().to_path_buf();
        let accepted = manifest_in(&home_blobs, Some(&subject), 1).await;
        let unaccepted = manifest_in(&home_blobs, Some(&subject), 2).await;
        merge_list(
            &home_blobs,
            "example.com",
            &subject,
            &[
                referrer(&home_blobs, "example.com", &accepted).accepted(true),
                referrer(&home_blobs, "example.com", &unaccepted),
            ],
        );
        let mounted = manifest_in(attached.path(), Some(&subject), 3).await;
        merge_list(
            attached.path(),
            "example.com",
            &subject,
            &[referrer(attached.path(), "example.com", &mounted).accepted(true)],
        );
        let lookup = BlobLookup::new(vec![attached.path().to_path_buf()], None);
        let manager = manager.with_blob_lookup(std::sync::Arc::new(lookup));

        let list = export_list(&manager, out.path(), &subject, true).await.unwrap();

        assert_eq!(digests(&list), BTreeSet::from([remote, accepted, mounted]));
        assert!(list.complete);
        assert!(list.entries.iter().all(|entry| !entry.accepted), "{list:?}");
    }

    /// A registry has one manifest per tag; a tag it does not have (404) is an answer, and the stored one stays.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tag_the_registry_answers_moves_to_the_manifest_it_names() {
        let (home, out) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let data = StubTransportData::new();
        let subject = Digest::Sha256("b".repeat(64));
        let [signature, attestation] = ["sig", "att"].map(|kind| format!("sha256-{}.{kind}", subject.hex()));
        let scratch = TempDir::new().unwrap();
        let current = manifest_bytes(scratch.path(), None, 0).await;
        serve(&data, &format!(":{signature}"), &current);
        serve_referrer(&data, &Digest::Sha256("c".repeat(64)), &current);
        let manager = stub_manager(home.path(), &data);
        let blobs = manager.file_structure().blobs.root().to_path_buf();
        let stale = manifest_in(&blobs, None, 1).await;
        let unanswered = manifest_in(&blobs, None, 2).await;
        merge_list(
            &blobs,
            "example.com",
            &subject,
            &[
                referrer(&blobs, "example.com", &stale)
                    .with_tags([signature.clone()])
                    .accepted(true),
                referrer(&blobs, "example.com", &unanswered)
                    .with_tags([attestation.clone()])
                    .accepted(true),
            ],
        );

        let list = export_list(&manager, out.path(), &subject, true).await.unwrap();

        let current = ocx_oci::Algorithm::Sha256.hash(&current);
        assert_eq!(digests(&list), BTreeSet::from([current.clone(), unanswered.clone()]));
        for entry in &list.entries {
            let tag = if entry.digest == current {
                &signature
            } else {
                &attestation
            };
            assert_eq!(entry.tags.iter().collect::<Vec<_>>(), [tag]);
        }
        assert!(list.complete, "a 404 counts as answered");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_unanswered_registry_writes_what_is_stored_without_complete() {
        let (home, out) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let data = StubTransportData::new();
        let subject = Digest::Sha256("b".repeat(64));
        data.write().referrers_unsupported = true;
        data.write().pull_manifest_error_override = Some("unreachable".to_string());
        let manager = stub_manager(home.path(), &data);
        let blobs = manager.file_structure().blobs.root().to_path_buf();
        let stored = manifest_in(&blobs, Some(&subject), 0).await;
        merge_list(
            &blobs,
            "example.com",
            &subject,
            &[referrer(&blobs, "example.com", &stored).accepted(true)],
        );
        // Nothing is stored about the referrer's own referrers, so only this answers for them.
        let attached = TempDir::new().unwrap();
        mark_complete(attached.path(), "example.com", &stored);
        let lookup = BlobLookup::new(vec![attached.path().to_path_buf()], None);
        let manager = manager.with_blob_lookup(std::sync::Arc::new(lookup));

        let list = export_list(&manager, out.path(), &subject, true).await.unwrap();

        assert_eq!(digests(&list), BTreeSet::from([stored]));
        assert!(!list.complete);
    }

    /// Only a list names these, so each costs itself: the good one beside them is exported, and the list does not
    /// claim to be complete.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_bad_stored_entry_does_not_end_the_export() {
        let subject = Digest::Sha256("b".repeat(64));
        let named = format!(r#""subject":{{"mediaType":"application/x","digest":"{subject}","size":1}}"#);
        let config = |digest: &str| {
            format!(
                r#"{{"schemaVersion":2,"config":{{"mediaType":"application/x","digest":"{digest}","size":2}},"layers":[],{named}}}"#
            )
        };
        let hash = |bytes: &[u8]| ocx_oci::Algorithm::Sha256.hash(bytes);
        let absent = hash(b"absent");
        let damaged_blob = hash(b"ok");
        for (bad, bytes) in [
            ("only a subject", format!("{{{named}}}")),
            ("a config that is no digest", config("no digest")),
            ("an absent config", config(&absent.to_string())),
            ("a damaged config", config(&damaged_blob.to_string())),
            ("a damaged manifest", String::new()),
        ] {
            let (home, out, attached) = (
                TempDir::new().unwrap(),
                TempDir::new().unwrap(),
                TempDir::new().unwrap(),
            );
            let plant = |digest: &Digest, bytes: &[u8]| {
                let dir = ocx_oci::blob_lookup::blob_dir_path(attached.path(), "example.com", digest);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("data"), bytes).unwrap();
            };
            plant(&damaged_blob, b"no");
            let digest = if bytes.is_empty() {
                hash(b"a referrer")
            } else {
                hash(bytes.as_bytes())
            };
            plant(
                &digest,
                if bytes.is_empty() {
                    b"other bytes"
                } else {
                    bytes.as_bytes()
                },
            );
            let good = manifest_in(attached.path(), Some(&subject), 0).await;
            merge_list(
                attached.path(),
                "example.com",
                &subject,
                &[
                    referrer(attached.path(), "example.com", &good),
                    Referrer::of_manifest(&digest, b"{}"),
                ],
            );
            let lookup = BlobLookup::new(vec![attached.path().to_path_buf()], None);
            let manager =
                stub_manager(home.path(), &StubTransportData::new()).with_blob_lookup(std::sync::Arc::new(lookup));

            let list = export_list(&manager, out.path(), &subject, true)
                .await
                .unwrap_or_else(|error| panic!("{bad}: {error}"));

            assert_eq!(digests(&list), BTreeSet::from([good]), "{bad}");
            assert!(!list.complete, "{bad}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn offline_the_home_alone_is_no_answer() {
        let (home, out) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let subject = Digest::Sha256("b".repeat(64));
        let manager = offline_manager(home.path());
        let blobs = manager.file_structure().blobs.root().to_path_buf();
        let stored = manifest_in(&blobs, Some(&subject), 0).await;
        merge_list(
            &blobs,
            "example.com",
            &subject,
            &[referrer(&blobs, "example.com", &stored).accepted(true)],
        );
        // `complete` in a home is a claim nobody reads.
        mark_complete(&blobs, "example.com", &subject);

        let error = export_list(&manager, out.path(), &subject, false)
            .await
            .expect_err("no attached directory lists the subject as complete");

        assert!(matches!(error, Error::OfflineMode), "{error}");
    }
}
