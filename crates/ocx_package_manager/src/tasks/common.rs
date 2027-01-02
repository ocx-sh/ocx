// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Shared utilities for task modules.

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use tokio::task::JoinSet;

use crate::{error, error::PackageError, error::PackageErrorKind};
use ocx_oci::blob_lookup::LookupError;
use ocx_oci::{self, media_type::MEDIA_TYPE_PACKAGE_METADATA_V1, media_type::media_type_select};
use ocx_package::{install_info::InstallInfo, metadata, resolved_package::ResolvedPackage};
use ocx_store::{file_structure, file_structure::PackageStore, reference_manager::ReferenceManager};

use ocx_util::prelude::SerdeExt;

/// A blob directory two digests share is an unusable export layout (65), not a disk failure. `dir` is always the
/// export root; the colliding shard is named in the message. Every other lookup failure keeps its classification.
pub(super) fn lookup_error(dir: &Path, error: LookupError) -> error::Error {
    match error {
        LookupError::ShardCollision { path, existing, digest } => error::Error::ExportDirInvalid {
            dir: dir.to_path_buf(),
            reason: format!(
                "'{}' already holds the content of '{existing}', not '{digest}'",
                path.display()
            ),
        },
        other => ocx_index::error::Error::from(other).into(),
    }
}

/// Adds `entries` to the home's list of the referrers of `subject`; `replace_when_full` as in
/// [`MergeRules`](ocx_oci::blob_lookup::referrers::MergeRules).
///
/// A subject the home does not hold gets none: `ocx clean` walks only directories with `data`, so a list elsewhere
/// would keep nothing it names.
pub(super) async fn merge_home_referrers(
    fs: &file_structure::FileStructure,
    registry: &str,
    subject: &ocx_oci::Digest,
    entries: Vec<ocx_oci::blob_lookup::referrers::Referrer>,
    replace_when_full: bool,
) -> Result<(), crate::Error> {
    use ocx_oci::blob_lookup::referrers::{MergeRules, ReferrerList};

    let root = fs.blobs.root().to_path_buf();
    let (home, locks) = (root.clone(), fs.locks.clone());
    let (registry, subject) = (registry.to_owned(), subject.clone());
    tokio::task::spawn_blocking(move || {
        let data = ocx_oci::blob_lookup::blob_dir_path(&home, &registry, &subject).join("data");
        if !data.exists() {
            log::warn!("the referrers of {subject} are not kept: its manifest is not in the home");
            return Ok(());
        }
        let rules = MergeRules {
            locks: Some(&locks),
            keep_accepted: true,
            replace_when_full,
        };
        ReferrerList::merge(&home, &registry, &subject, &entries, rules)
    })
    .await
    .map_err(|join| error::join_error(root.clone(), join))?
    .map_err(|error| match error {
        LookupError::Io { path, source } => error::file_error(path, source),
        other => lookup_error(&root, other),
    })
}

/// Finds a package in the object store without index resolution; `None` if absent.
///
/// On-disk metadata is re-validated through [`metadata::ValidMetadata`], as it may be stale or tampered.
pub async fn find_in_store(
    objects: &PackageStore,
    identifier: &ocx_oci::PinnedPackageRef,
) -> Result<Option<InstallInfo>, PackageErrorKind> {
    let pkg = objects.package_dir(identifier);
    let content = pkg.content();
    let metadata_path = pkg.metadata();
    let resolve_path = pkg.resolve();
    if ocx_util::fs::path_exists_lossy(&content).await
        && ocx_util::fs::path_exists_lossy(&metadata_path).await
        && ocx_util::fs::path_exists_lossy(&resolve_path).await
    {
        let (metadata, resolved) = read_object_data(&metadata_path, &resolve_path)
            .await
            .map_err(PackageErrorKind::Internal)?;
        Ok(Some(InstallInfo::new(identifier.clone(), metadata, resolved, pkg)))
    } else {
        Ok(None)
    }
}

/// Reconstructs the [`PinnedPackageRef`](ocx_oci::PinnedPackageRef) behind an install link.
///
/// `Current` drops the caller's tag, which `current` may not hold, or it fabricates a never-installed identifier.
pub async fn identifier_for_symlink(
    objects: &PackageStore,
    symlink_path: &Path,
    identifier: &ocx_oci::PackageRef,
    source: &crate::composer::LinkSource,
) -> Result<ocx_oci::PinnedPackageRef, crate::Error> {
    let digest_path = objects.digest_file_for_content(symlink_path)?;
    let digest = file_structure::read_digest_file(&digest_path).await?;
    let base = match source {
        crate::composer::LinkSource::Current => identifier.without_tag(),
        crate::composer::LinkSource::Candidate | crate::composer::LinkSource::Path(_) => identifier.clone(),
    };
    Ok(ocx_oci::PinnedPackageRef::try_from(base.clone_with_digest(digest))?)
}

/// Whether `path` resolves to a directory inside the package store; false on any resolution failure.
pub(crate) fn leads_into_store(objects: &PackageStore, path: &Path) -> bool {
    let (Ok(target), Ok(root)) = (dunce::canonicalize(path), dunce::canonicalize(objects.root())) else {
        return false;
    };
    target.starts_with(root)
}

/// Loads metadata.json and resolve.json for an object path or install symlink.
///
/// Only structural readability is checked, never publish-time tokens, or metadata from a newer ocx fails to load.
pub async fn load_object_data(
    objects: &PackageStore,
    content_path: &Path,
) -> Result<(metadata::Metadata, ResolvedPackage), crate::Error> {
    let metadata_path = objects.metadata_for_content(content_path)?;
    let resolve_path = objects.resolve_for_content(content_path)?;
    read_object_data(&metadata_path, &resolve_path).await
}

/// Reads `metadata.json` and `resolve.json` concurrently; the metadata must clear [`metadata::ValidMetadata`].
pub(crate) async fn read_object_data(
    metadata_path: &Path,
    resolve_path: &Path,
) -> Result<(metadata::Metadata, ResolvedPackage), crate::Error> {
    let (metadata_result, resolved_result): (
        ocx_util::error::Result<metadata::Metadata>,
        ocx_util::error::Result<ResolvedPackage>,
    ) = tokio::join!(
        metadata::Metadata::read_json(metadata_path),
        ResolvedPackage::read_json(resolve_path),
    );
    let metadata = metadata::ValidMetadata::try_from(metadata_result?)?.into();
    Ok((metadata, resolved_result?))
}

/// Cap on a metadata config blob's declared and fetched size (`adr_inspect_metadata_closure.md` D5).
pub(super) const MAX_METADATA_BLOB_BYTES: usize = 4 * 1024 * 1024;

/// Fetches, media-type checks and validates the OCX metadata config blob `manifest` references.
pub async fn load_config_metadata(
    index: &ocx_index::Index,
    pinned: &ocx_oci::PinnedPackageRef,
    manifest: &ocx_oci::ImageManifest,
) -> Result<metadata::ValidMetadata, PackageErrorKind> {
    // Before any fetch, or a wrong-media-type blob is staged into the local CAS.
    media_type_select(&manifest.config.media_type, &[MEDIA_TYPE_PACKAGE_METADATA_V1])
        .map_err(|e| PackageErrorKind::Internal(e.into()))?;

    // Reject an over-cap declared size before touching the network or the cache.
    if manifest.config.size < 0 || manifest.config.size as u64 > MAX_METADATA_BLOB_BYTES as u64 {
        return Err(PackageErrorKind::Internal(crate::Error::MetadataBlobTooLarge {
            size: manifest.config.size,
            max: MAX_METADATA_BLOB_BYTES,
        }));
    }

    let config_digest =
        ocx_oci::Digest::try_from(manifest.config.digest.as_str()).map_err(|e| PackageErrorKind::Internal(e.into()))?;
    let config_ref = pinned.clone_with_digest(config_digest);
    let bytes = match index
        .fetch_blob(&config_ref)
        .await
        .map_err(|error| PackageErrorKind::Internal(error.into()))?
    {
        Some(bytes) => bytes,
        None => {
            // Offline, or after `ocx index update` (which skips config blobs): name the missing digest.
            return Err(PackageErrorKind::OfflineManifestMissing(Box::new(
                error::OfflineManifestMissing {
                    identifier: pinned.as_identifier().clone(),
                    digest: config_ref.digest(),
                },
            )));
        }
    };

    // Re-check: a registry may declare a small size but serve a larger body.
    if bytes.len() > MAX_METADATA_BLOB_BYTES {
        return Err(PackageErrorKind::Internal(crate::Error::MetadataBlobTooLarge {
            size: bytes.len() as i64,
            max: MAX_METADATA_BLOB_BYTES,
        }));
    }

    let raw: metadata::Metadata = serde_json::from_slice(&bytes)
        .map_err(|e| PackageErrorKind::Internal(crate::Error::SerializationFailure(e)))?;
    // Structural checks only: refusing unknown tokens here would hide packages a newer ocx published.
    metadata::ValidMetadata::try_from(raw).map_err(|error| PackageErrorKind::Internal(error.into()))
}

/// Drains a [`JoinSet`] of package tasks in `packages` order, batching errors through `error_ctor`.
///
/// A task that never reports back is recorded as [`PackageErrorKind::TaskPanicked`].
pub async fn drain_package_tasks<T: 'static>(
    packages: &[ocx_oci::PackageRef],
    mut tasks: JoinSet<(ocx_oci::PackageRef, Result<T, PackageErrorKind>)>,
    error_ctor: fn(Vec<PackageError>) -> crate::error::Error,
) -> Result<Vec<T>, crate::error::Error> {
    // One slot per argument: a repeated package spawned one task per occurrence, so each result takes the next free slot of its package.
    let mut free_slots: HashMap<ocx_oci::PackageRef, VecDeque<usize>> = HashMap::new();
    for (slot, id) in packages.iter().enumerate() {
        free_slots.entry(id.clone()).or_default().push_back(slot);
    }
    let mut results: Vec<Option<T>> = std::iter::repeat_with(|| None).take(packages.len()).collect();
    // Sorted by input slot before surfacing, or the classifier's `errors.first()` follows completion order.
    let mut errors: Vec<(usize, PackageError)> = Vec::new();

    while let Some(join_result) = tasks.join_next().await {
        match join_result {
            Ok((id, Ok(value))) => {
                if let Some(slot) = free_slots.get_mut(&id).and_then(VecDeque::pop_front) {
                    results[slot] = Some(value);
                }
            }
            Ok((id, Err(kind))) => {
                let slot = free_slots
                    .get_mut(&id)
                    .and_then(VecDeque::pop_front)
                    .unwrap_or(usize::MAX);
                errors.push((slot, PackageError::new(id, kind)));
            }
            Err(e) => log::error!("Task panicked: {}", e),
        }
    }

    for (id, slots) in free_slots {
        for slot in slots {
            errors.push((slot, PackageError::new(id.clone(), PackageErrorKind::TaskPanicked)));
        }
    }

    if !errors.is_empty() {
        errors.sort_by_key(|(idx, _)| *idx);
        let errors: Vec<PackageError> = errors.into_iter().map(|(_, error)| error).collect();
        return Err(error_ctor(errors));
    }

    Ok(results.into_iter().flatten().collect())
}

/// Runs `task` once per package and returns the results in `packages` order, batching errors through `error_ctor`.
///
/// A single package runs inline, skipping both the spawn and the semaphore. With a semaphore, each spawned task
/// holds a permit for its whole run.
pub(crate) async fn fan_out<T, F, Fut>(
    packages: &[ocx_oci::PackageRef],
    semaphore: Option<std::sync::Arc<tokio::sync::Semaphore>>,
    error_ctor: fn(Vec<PackageError>) -> crate::error::Error,
    task: F,
) -> Result<Vec<T>, crate::error::Error>
where
    T: Send + 'static,
    F: Fn(ocx_oci::PackageRef) -> Fut,
    Fut: std::future::Future<Output = Result<T, PackageErrorKind>> + Send + 'static,
{
    match packages {
        [] => return Ok(Vec::new()),
        [only] => {
            let value = task(only.clone())
                .await
                .map_err(|kind| error_ctor(vec![PackageError::new(only.clone(), kind)]))?;
            return Ok(vec![value]);
        }
        _ => {}
    }

    let mut tasks = JoinSet::new();
    for package in packages {
        let sem = semaphore.clone();
        let package = package.clone();
        let fut = task(package.clone());
        tasks.spawn(async move {
            let _permit = crate::concurrency::acquire_permit(&sem).await;
            (package, fut.await)
        });
    }

    drain_package_tasks(packages, tasks, error_ctor).await
}

/// Resolves the top-level manifest for `package` without platform selection; a bare repository means `latest`.
///
/// # Errors
///
/// - [`PackageErrorKind::NotFound`] — tag/digest unknown.
/// - [`PackageErrorKind::OfflineManifestMissing`] — tag known, manifest blob not cached (offline).
/// - [`PackageErrorKind::Internal`] — index I/O failure.
/// - [`PackageErrorKind::DigestMissing`] — the top-level digest could not be pinned.
pub async fn resolve_top_manifest(
    index: &ocx_index::Index,
    package: &ocx_oci::PackageRef,
    op: ocx_index::IndexOperation,
) -> Result<(ocx_oci::PinnedPackageRef, ocx_oci::Manifest), PackageErrorKind> {
    let top_id = if package.digest().is_some() {
        package.clone()
    } else {
        package.clone_with_tag(package.tag_or_latest())
    };
    let (top_digest, top_manifest) = match index
        .fetch_manifest(&top_id, op)
        .await
        .map_err(|error| PackageErrorKind::Internal(error.into()))?
    {
        Some(result) => result,
        None => {
            // A resolvable tag digest means the tag is known and only the manifest blob is missing.
            if let Some(digest) = index
                .fetch_manifest_digest(&top_id, op)
                .await
                .map_err(|error| PackageErrorKind::Internal(error.into()))?
            {
                return Err(PackageErrorKind::OfflineManifestMissing(Box::new(
                    error::OfflineManifestMissing {
                        identifier: top_id.clone(),
                        digest,
                    },
                )));
            }
            return Err(PackageErrorKind::NotFound);
        }
    };

    let top_pinned = ocx_oci::PinnedPackageRef::try_from(top_id.clone_with_digest(top_digest))
        .map_err(|_| PackageErrorKind::DigestMissing)?;
    Ok((top_pinned, top_manifest))
}

/// Picks the platform's child of the index at `top_id`, mapping each non-match outcome to its [`PackageErrorKind`].
///
/// The one mapping of [`ocx_index::SelectResult`] to errors; `resolve`, the closure fetch and
/// patch discovery all go through it, so a pull and its pre-check raise the same error.
pub(crate) async fn select_platform(
    index: &ocx_index::Index,
    top_id: &ocx_oci::PackageRef,
    platform: &ocx_oci::Platform,
    op: ocx_index::IndexOperation,
) -> Result<ocx_oci::PackageRef, PackageErrorKind> {
    match index.select(top_id, platform, op).await {
        Ok(ocx_index::SelectResult::Found(id)) => Ok(id),
        Ok(ocx_index::SelectResult::Ambiguous(candidates)) => Err(PackageErrorKind::SelectionAmbiguous(candidates)),
        Ok(ocx_index::SelectResult::NotFound) => Err(PackageErrorKind::NotFound),
        Ok(ocx_index::SelectResult::PlatformNotFound { available }) => Err(PackageErrorKind::NoBuildForPlatform {
            platform: platform.to_string(),
            available,
        }),
        Ok(ocx_index::SelectResult::FeatureMismatch {
            host_features,
            available,
        }) => Err(PackageErrorKind::FeatureMismatch {
            host_features,
            available,
        }),
        Err(error) => Err(PackageErrorKind::Internal(error.into())),
    }
}

/// `value`'s text with terminal control characters escaped, for a log line.
///
/// A package error can carry registry-supplied text (an offered platform variant); the boundary
/// escapes the error it prints, but a `log` call does not.
pub(crate) fn terminal_safe(value: &impl std::fmt::Display) -> String {
    ocx_config::terminal::escape_for_terminal(&value.to_string()).into_owned()
}

/// Creates a [`ReferenceManager`] from a [`FileStructure`].
pub fn reference_manager(fs: &file_structure::FileStructure) -> ReferenceManager {
    ReferenceManager::new(fs.clone())
}

/// Returns `true` when `identifier`'s blob must be fetched, first removing a copy failing its digest (CWE-345).
pub async fn blob_needs_fetch(
    fs: &file_structure::FileStructure,
    identifier: &ocx_oci::PinnedPackageRef,
) -> Result<bool, PackageErrorKind> {
    // Local before remote: `ocx package test` stages synthesized manifests no registry has.
    let digest = identifier.digest();
    match fs
        .blobs
        .read_blob(identifier.registry(), &digest)
        .await
        .map_err(|error| PackageErrorKind::Internal(error.into()))?
    {
        Some(existing) if digest.algorithm().hash(&existing) == digest => Ok(false),
        Some(_) => {
            log::warn!("blob-store copy of chain blob '{digest}' is corrupt; removing and re-fetching");
            fs.blobs
                .remove_blob(identifier.registry(), &digest)
                .await
                .map_err(|error| PackageErrorKind::Internal(error.into()))?;
            Ok(true)
        }
        None => Ok(true),
    }
}

/// Verifies `bytes` hash to `identifier`'s digest before they enter the CAS (CWE-345).
///
/// [`Index::fetch_manifest_raw_bytes`] never checks the requested digest; every caller persisting its bytes calls this.
pub(super) fn verify_requested_digest(
    identifier: &ocx_oci::PinnedPackageRef,
    bytes: &[u8],
) -> Result<(), PackageErrorKind> {
    let claimed = identifier.digest();
    let computed = claimed.algorithm().hash(bytes);
    if computed != claimed {
        return Err(PackageErrorKind::Internal(
            ocx_store::file_structure::error::Error::DigestMismatch { claimed, computed }.into(),
        ));
    }
    Ok(())
}

/// Stages every blob in `resolved.chain` into `fs.blobs`, without ref-linking.
pub async fn stage_chain_blobs(
    fs: &file_structure::FileStructure,
    index: &ocx_index::Index,
    resolved: &super::resolve::ResolvedChain,
) -> Result<(), PackageErrorKind> {
    use super::resolve::ChainRole;

    for blob in &resolved.chain {
        let identifier = &blob.identifier;
        if !blob_needs_fetch(fs, identifier).await? {
            continue;
        }
        match blob.role {
            ChainRole::Config => {
                if let Some(bytes) = index
                    .fetch_blob(identifier)
                    .await
                    .map_err(|error| PackageErrorKind::Internal(error.into()))?
                {
                    fs.blobs
                        .write_blob(identifier.registry(), &identifier.digest(), &bytes)
                        .await
                        .map_err(|error| PackageErrorKind::Internal(error.into()))?;
                }
            }
            // Manifests endpoint: the blobs endpoint does not serve manifest digests.
            ChainRole::Index | ChainRole::Manifest => {
                if let Some((bytes, _, _)) = index
                    .fetch_manifest_raw_bytes(identifier.as_identifier())
                    .await
                    .map_err(|error| PackageErrorKind::Internal(error.into()))?
                {
                    verify_requested_digest(identifier, &bytes)?;
                    fs.blobs
                        .write_blob(identifier.registry(), &identifier.digest(), &bytes)
                        .await
                        .map_err(|error| PackageErrorKind::Internal(error.into()))?;
                }
            }
        }
    }
    Ok(())
}

/// Stages the resolver's chain into `$OCX_HOME/blobs` and forward-refs each blob into the package's `refs/blobs/`.
///
/// Idempotent; a blob the index cannot serve (offline) is skipped, leaving a dangling ref for GC.
pub async fn stage_and_link_chain_blobs(
    fs: &file_structure::FileStructure,
    index: &ocx_index::Index,
    content_path: &Path,
    resolved: &super::resolve::ResolvedChain,
) -> Result<(), PackageErrorKind> {
    stage_chain_blobs(fs, index, resolved).await?;
    reference_manager(fs)
        .link_blobs(content_path, resolved.blobs())
        .await
        .map_err(|error| PackageErrorKind::Internal(error.into()))
}

#[cfg(test)]
mod tests {
    use ocx_store::file_structure::PackageStore;

    use ocx_package::metadata;
    use ocx_package::resolved_package::ResolvedPackage;
    use ocx_util::prelude::SerdeExt as _;

    fn refs(names: &[&str]) -> Vec<ocx_oci::PackageRef> {
        names
            .iter()
            .map(|name| ocx_oci::PackageRef::new_registry(*name, "example.com"))
            .collect()
    }

    /// An offered variant is registry text: the logged form of a platform miss must not carry its escape byte.
    #[test]
    fn terminal_safe_escapes_the_offered_variant_of_a_platform_miss() {
        let mut offered: ocx_oci::Platform = "linux/arm64".parse().unwrap();
        if let ocx_oci::Platform::Specific { variant, .. } = &mut offered {
            *variant = Some("v8\u{1b}[2J".to_string());
        }
        let kind = crate::error::PackageErrorKind::NoBuildForPlatform {
            platform: "linux/arm64+libc.glibc".into(),
            available: vec![offered],
        };
        assert!(
            kind.to_string().contains('\u{1b}'),
            "the raw error text carries the byte"
        );
        let logged = super::terminal_safe(&kind);
        assert!(
            !logged.contains('\u{1b}'),
            "logged text must not carry the byte: {logged:?}"
        );
        assert!(logged.contains("\\u{1b}"), "the byte is shown escaped: {logged:?}");
    }

    #[tokio::test]
    async fn fan_out_returns_results_in_input_order_for_empty_single_and_many() {
        use crate::error::Error;

        let run = |packages: Vec<ocx_oci::PackageRef>| async move {
            super::fan_out(&packages, None, Error::FindFailed, |package| async move {
                Ok(package.repository().to_string())
            })
            .await
        };
        assert!(run(refs(&[])).await.unwrap().is_empty());
        assert_eq!(run(refs(&["a"])).await.unwrap(), vec!["a"]);
        assert_eq!(run(refs(&["a", "b", "c"])).await.unwrap(), vec!["a", "b", "c"]);
    }

    #[tokio::test]
    async fn fan_out_batches_failures_in_input_order_for_single_and_many() {
        use crate::error::{Error, PackageErrorKind};

        let failing = |packages: Vec<ocx_oci::PackageRef>| async move {
            super::fan_out(&packages, None, Error::FindFailed, |_| async move {
                Err::<(), _>(PackageErrorKind::NotFound)
            })
            .await
        };
        let Err(Error::FindFailed(errors)) = failing(refs(&["a"])).await else {
            panic!("single failure must surface as FindFailed");
        };
        assert_eq!(errors.len(), 1);
        let Err(Error::FindFailed(errors)) = failing(refs(&["a", "b"])).await else {
            panic!("batched failure must surface as FindFailed");
        };
        let repos: Vec<String> = errors.iter().map(|e| e.identifier.repository().to_string()).collect();
        assert_eq!(repos, ["a", "b"]);
    }

    /// Regression: `drain_package_tasks` must return batch errors in **input**
    /// order, not `JoinSet` completion order. The exit-code classifier picks
    /// `errors.first()`, so a completion-order leak makes `find_all` /
    /// `resolve_all` exit codes race-dependent. Feed a later-input task that
    /// completes first with a distinct error kind and assert the returned
    /// `Vec<PackageError>` is index-ordered. Async analogue of the
    /// `install.rs` `install_failures_are_sorted_by_index_for_deterministic_exit_code`
    /// unit test.
    #[tokio::test(flavor = "multi_thread")]
    async fn drain_package_tasks_sorts_errors_by_input_index() {
        use crate::error::{Error, PackageErrorKind};
        use std::time::Duration;
        use tokio::task::JoinSet;

        let pkg0 = ocx_oci::PackageRef::new_registry("alpha", "example.com");
        let pkg1 = ocx_oci::PackageRef::new_registry("bravo", "example.com");
        let packages = vec![pkg0.clone(), pkg1.clone()];

        let mut tasks: JoinSet<(ocx_oci::PackageRef, Result<(), PackageErrorKind>)> = JoinSet::new();
        // Later-input task (index 1) completes first with a distinct kind.
        let pkg1_task = pkg1.clone();
        tasks.spawn(async move { (pkg1_task, Err(PackageErrorKind::SymlinkRequiresTag)) });
        // Earlier-input task (index 0) completes last (delayed).
        let pkg0_task = pkg0.clone();
        tasks.spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            (pkg0_task, Err(PackageErrorKind::NotFound))
        });

        let err = super::drain_package_tasks(&packages, tasks, Error::FindFailed)
            .await
            .unwrap_err();

        match err {
            Error::FindFailed(errors) => {
                assert_eq!(errors.len(), 2, "both failures collected");
                assert_eq!(
                    errors[0].identifier, pkg0,
                    "input index 0 must sort first regardless of completion order"
                );
                assert!(matches!(errors[0].kind, PackageErrorKind::NotFound));
                assert_eq!(errors[1].identifier, pkg1);
                assert!(matches!(errors[1].kind, PackageErrorKind::SymlinkRequiresTag));
            }
            other => panic!("expected FindFailed, got {other:?}"),
        }
    }

    /// A repeated package spawns one task per occurrence and gets one result per occurrence, in request order.
    #[tokio::test(flavor = "multi_thread")]
    async fn drain_package_tasks_gives_a_repeated_package_one_result_per_slot() {
        use crate::error::{Error, PackageErrorKind};
        use tokio::task::JoinSet;

        let late = ocx_oci::PackageRef::new_registry("late", "example.com");
        let early = ocx_oci::PackageRef::new_registry("early", "example.com");
        let packages = vec![late.clone(), early.clone(), late.clone()];

        let mut tasks: JoinSet<(ocx_oci::PackageRef, Result<String, PackageErrorKind>)> = JoinSet::new();
        for package in &packages {
            let package = package.clone();
            tasks.spawn(async move {
                let name = package.to_string();
                (package, Ok(name))
            });
        }

        let results = super::drain_package_tasks(&packages, tasks, Error::FindFailed)
            .await
            .expect("every slot reports");

        let expected: Vec<String> = packages.iter().map(ToString::to_string).collect();
        assert_eq!(results, expected);
    }

    /// Writes `resolve.json` plus a `metadata.json` under a fake content path
    /// and returns what `load_object_data` makes of it.
    async fn load_object_data_for(
        tempdir: &std::path::Path,
        digest_byte: &str,
        metadata_json: &str,
    ) -> Result<(metadata::Metadata, ResolvedPackage), crate::Error> {
        let store_root = tempdir.join("packages");
        std::fs::create_dir_all(&store_root).unwrap();
        let store = PackageStore::new(&store_root);

        let id = ocx_oci::PackageRef::new_registry("foo/bar", "example.com")
            .clone_with_digest(ocx_oci::Digest::Sha256(digest_byte.repeat(32)));
        let pinned = ocx_oci::PinnedPackageRef::try_from(id).unwrap();

        let pkg_dir = store.path(&pinned);
        let content_dir = pkg_dir.join("content");
        std::fs::create_dir_all(&content_dir).unwrap();

        std::fs::write(pkg_dir.join("metadata.json"), metadata_json).unwrap();
        ResolvedPackage::new()
            .write_json(pkg_dir.join("resolve.json"))
            .await
            .unwrap();

        super::load_object_data(&store, &content_dir).await
    }

    /// Consumption reads a document it cannot resolve, and refuses one it cannot
    /// read (D14).
    ///
    /// Inverted: an env var naming an undeclared dep used to be rejected here.
    /// It now loads, because refusing on a *read* path means an ocx meeting
    /// metadata a newer ocx wrote cannot even list the package — the refusal
    /// belongs to the operation that asks for the value. What still fails
    /// closed is a document whose grammar this binary cannot read at all.
    #[tokio::test]
    async fn load_object_data_reads_unresolvable_metadata_but_refuses_unreadable_metadata() {
        let tempdir = tempfile::tempdir().unwrap();

        let unresolvable = r#"{"type":"bundle","version":1,"dependencies":[],"env":[{"key":"FOO","type":"constant","value":"${deps.missing.installPath}/x"}]}"#;
        assert!(
            load_object_data_for(tempdir.path(), "ab", unresolvable).await.is_ok(),
            "an unresolvable ${{deps.*}} reference must still load — resolution is where it fails"
        );

        let unreadable = r#"{"type":"bundle","version":1,"env":[{"key":"FOO","type":"frobnicate","value":"x"}]}"#;
        let err = load_object_data_for(tempdir.path(), "cd", unreadable)
            .await
            .expect_err("a modifier type this binary cannot interpret must fail closed");
        // Render the way `main.rs` does: wrapped in `anyhow`, whose `{:#}` walks
        // the `source()` chain. A bare `crate::Error` would print only its top
        // message, which no longer restates its own source.
        let chain = format!("{:#}", anyhow::Error::from(err));
        assert!(
            chain.contains("frobnicate"),
            "error chain must name the unreadable modifier type: {chain}"
        );
    }

    /// Fake `IndexImpl` source recording which digests are requested through
    /// each endpoint method — `fetch_manifest_raw_bytes` (manifests endpoint)
    /// vs `fetch_blob` (blobs endpoint) — so a test can prove a manifest
    /// digest never crosses the blobs-endpoint stream and vice versa
    /// (`adr_index_indirection.md` B2). `published` mirrors `OcxIndex`'s
    /// `physical_reference` override, letting a test simulate a published
    /// (`index.ocx.sh`) source's dispatch entries without a real one.
    #[derive(Clone, Default)]
    struct EndpointSpySource {
        namespace: String,
        published: bool,
        manifests: Vec<(ocx_oci::Digest, Vec<u8>, ocx_oci::Manifest)>,
        blob: Option<(ocx_oci::Digest, Vec<u8>)>,
        raw_bytes_calls: std::sync::Arc<std::sync::Mutex<Vec<ocx_oci::Digest>>>,
        blob_calls: std::sync::Arc<std::sync::Mutex<Vec<ocx_oci::Digest>>>,
    }

    #[async_trait::async_trait]
    impl ocx_index::IndexImpl for EndpointSpySource {
        async fn list_repositories(&self, _: &str) -> ocx_index::error::Result<Vec<String>> {
            Ok(Vec::new())
        }
        async fn list_tags(&self, _: &ocx_oci::PackageRef) -> ocx_index::error::Result<Option<Vec<String>>> {
            Ok(None)
        }
        async fn fetch_manifest(
            &self,
            _: &ocx_oci::PackageRef,
            _: ocx_index::IndexOperation,
        ) -> ocx_index::error::Result<Option<(ocx_oci::Digest, ocx_oci::Manifest)>> {
            Ok(None)
        }
        async fn fetch_manifest_digest(
            &self,
            _: &ocx_oci::PackageRef,
            _: ocx_index::IndexOperation,
        ) -> ocx_index::error::Result<Option<ocx_oci::Digest>> {
            Ok(None)
        }
        async fn fetch_blob(&self, blob_ref: &ocx_oci::PinnedPackageRef) -> ocx_index::error::Result<Option<Vec<u8>>> {
            let digest = blob_ref.digest();
            self.blob_calls.lock().unwrap().push(digest.clone());
            Ok(self
                .blob
                .as_ref()
                .filter(|(d, _)| *d == digest)
                .map(|(_, bytes)| bytes.clone()))
        }
        async fn fetch_manifest_raw_bytes(
            &self,
            identifier: &ocx_oci::PackageRef,
        ) -> ocx_index::error::Result<Option<(Vec<u8>, ocx_oci::Digest, ocx_oci::Manifest)>> {
            let Some(digest) = identifier.digest() else {
                return Ok(None);
            };
            self.raw_bytes_calls.lock().unwrap().push(digest.clone());
            Ok(self
                .manifests
                .iter()
                .find(|(d, _, _)| *d == digest)
                .map(|(d, bytes, manifest)| (bytes.clone(), d.clone(), manifest.clone())))
        }
        async fn physical_reference(
            &self,
            identifier: &ocx_oci::PackageRef,
        ) -> ocx_index::error::Result<Option<ocx_oci::OciIdentifier>> {
            if self.published && identifier.registry() == self.namespace {
                Ok(Some(ocx_oci::OciIdentifier::passthrough(identifier)))
            } else {
                Ok(None)
            }
        }
        fn box_clone(&self) -> Box<dyn ocx_index::IndexImpl> {
            Box::new(self.clone())
        }
    }

    /// B2 (`adr_index_indirection.md`): a flat (single-platform) resolve's
    /// chain has a `ChainRole::Manifest` entry that is a leaf platform
    /// manifest — content the local dispatch cache never holds (A3), so it
    /// must be staged via the manifests endpoint (`fetch_manifest_raw_bytes`),
    /// never `fetch_blob`/the blobs endpoint (which 404s a manifest digest on
    /// a real registry). The config entry keeps using the blobs endpoint.
    #[tokio::test(flavor = "multi_thread")]
    async fn stage_and_link_chain_blobs_stages_leaf_manifest_via_manifests_endpoint() {
        use crate::tasks::resolve::{ChainBlob, ChainRole, ResolvedChain};
        use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
        use ocx_store::file_structure::FileStructure;

        let tempdir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(tempdir.path().to_path_buf());
        let registry = "example.com";
        let repository = "cmake";

        let manifest_bytes = br#"{"manifest":true}"#.to_vec();
        let manifest_digest = ocx_oci::Algorithm::Sha256.hash(&manifest_bytes);
        let config_bytes = br#"{"config":true}"#.to_vec();
        let config_digest = ocx_oci::Algorithm::Sha256.hash(&config_bytes);

        let source = EndpointSpySource {
            namespace: registry.to_string(),
            published: false,
            manifests: vec![(
                manifest_digest.clone(),
                manifest_bytes.clone(),
                ocx_oci::Manifest::Image(ocx_oci::ImageManifest::default()),
            )],
            blob: Some((config_digest.clone(), config_bytes.clone())),
            ..Default::default()
        };
        let raw_bytes_calls = source.raw_bytes_calls.clone();
        let blob_calls = source.blob_calls.clone();

        let snapshot = IndexStore::new(tempdir.path().join("index"));
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig { index_store: snapshot }),
            vec![Index::from_impl(source)],
            ChainMode::Default,
        );

        let pin = |digest: &ocx_oci::Digest| {
            ocx_oci::PinnedPackageRef::try_from(
                ocx_oci::PackageRef::new_registry(repository, registry).clone_with_digest(digest.clone()),
            )
            .unwrap()
        };
        let chain_blob = |digest: &ocx_oci::Digest, role| ChainBlob {
            identifier: pin(digest),
            role,
            media_type: "application/vnd.oci.image.manifest.v1+json".to_string(),
            size: 0,
        };
        let manifest_pin = pin(&manifest_digest);
        let resolved = ResolvedChain {
            pinned: manifest_pin.clone(),
            transport_pinned: Ok(
                ocx_oci::OciIdentifier::passthrough(manifest_pin.as_identifier()).at_pin_of(&manifest_pin)
            ),
            chain: vec![
                chain_blob(&manifest_digest, ChainRole::Manifest),
                chain_blob(&config_digest, ChainRole::Config),
            ],
            final_manifest: ocx_oci::ImageManifest::default(),
            platform: ocx_oci::Platform::any(),
        };

        let content_path = tempdir.path().join("pkg-content");
        std::fs::create_dir_all(&content_path).unwrap();

        super::stage_and_link_chain_blobs(&fs, &index, &content_path, &resolved)
            .await
            .expect("staging the resolved chain into the blob store must succeed");

        assert_eq!(
            fs.blobs.read_blob(registry, &manifest_digest).await.unwrap().as_deref(),
            Some(manifest_bytes.as_slice()),
            "leaf manifest must be materialized into the blob store"
        );
        assert_eq!(
            fs.blobs.read_blob(registry, &config_digest).await.unwrap().as_deref(),
            Some(config_bytes.as_slice()),
            "config blob must be materialized into the blob store"
        );

        assert_eq!(
            raw_bytes_calls.lock().unwrap().as_slice(),
            std::slice::from_ref(&manifest_digest),
            "the leaf manifest must be fetched via the manifests endpoint exactly once"
        );
        assert!(
            !blob_calls.lock().unwrap().contains(&manifest_digest),
            "the manifest digest must never be requested through the blobs endpoint (it 404s on a real registry)"
        );
        assert_eq!(
            blob_calls.lock().unwrap().as_slice(),
            [config_digest],
            "the config blob must still be fetched via the blobs endpoint"
        );

        let refs_blobs = fs.packages.refs_blobs_dir_for_content(&content_path).unwrap();
        assert_eq!(
            std::fs::read_dir(&refs_blobs).unwrap().count(),
            2,
            "both chain blobs must be forward-ref linked into refs/blobs/"
        );
    }

    /// Everything the two published-dispatch staging tests below need to look
    /// at after [`stage_and_link_chain_blobs`] has run once.
    struct StagedPublishedChain {
        /// Held only for its `Drop` — the whole fixture lives under it.
        _tempdir: tempfile::TempDir,
        file_structure: ocx_store::file_structure::FileStructure,
        registry: &'static str,
        dispatch_digest: ocx_oci::Digest,
        dispatch_bytes: Vec<u8>,
        manifest_digest: ocx_oci::Digest,
        manifest_bytes: Vec<u8>,
        config_digest: ocx_oci::Digest,
        config_bytes: Vec<u8>,
        raw_bytes_calls: std::sync::Arc<std::sync::Mutex<Vec<ocx_oci::Digest>>>,
        blob_calls: std::sync::Arc<std::sync::Mutex<Vec<ocx_oci::Digest>>>,
    }

    /// Resolves and stages a three-entry chain — `Index` / `Manifest` /
    /// `Config` — from a **published** (`index.ocx.sh`) source, i.e. one whose
    /// `physical_reference` resolves. The `Index` entry's bytes are a real OCI
    /// image index advertising the leaf manifest as its single child, and its
    /// digest is the hash of exactly those bytes, so the staging path's
    /// recompute-and-verify (`verify_requested_digest`) is exercised rather
    /// than bypassed.
    async fn stage_published_index_chain() -> StagedPublishedChain {
        use crate::tasks::resolve::{ChainBlob, ChainRole, ResolvedChain};
        use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
        use ocx_store::file_structure::FileStructure;

        let tempdir = tempfile::tempdir().unwrap();
        let file_structure = FileStructure::with_root(tempdir.path().to_path_buf());
        let registry = "ocx.sh";
        let repository = "ns/cmake";

        let manifest_bytes = br#"{"manifest":true}"#.to_vec();
        let manifest_digest = ocx_oci::Algorithm::Sha256.hash(&manifest_bytes);
        let config_bytes = br#"{"config":true}"#.to_vec();
        let config_digest = ocx_oci::Algorithm::Sha256.hash(&config_bytes);

        let dispatch = ocx_oci::Manifest::ImageIndex(ocx_oci::ImageIndex {
            schema_version: 2,
            media_type: Some("application/vnd.oci.image.index.v1+json".to_string()),
            artifact_type: None,
            manifests: vec![ocx_oci::ImageIndexEntry {
                media_type: "application/vnd.oci.image.manifest.v1+json".to_string(),
                digest: manifest_digest.to_string(),
                size: manifest_bytes.len() as i64,
                platform: None,
                artifact_type: None,
                annotations: None,
            }],
            annotations: None,
        });
        let dispatch_bytes = serde_json::to_vec(&dispatch).unwrap();
        let dispatch_digest = ocx_oci::Algorithm::Sha256.hash(&dispatch_bytes);

        let source = EndpointSpySource {
            namespace: registry.to_string(),
            published: true,
            manifests: vec![
                (dispatch_digest.clone(), dispatch_bytes.clone(), dispatch),
                (
                    manifest_digest.clone(),
                    manifest_bytes.clone(),
                    ocx_oci::Manifest::Image(ocx_oci::ImageManifest::default()),
                ),
            ],
            blob: Some((config_digest.clone(), config_bytes.clone())),
            ..Default::default()
        };
        let raw_bytes_calls = source.raw_bytes_calls.clone();
        let blob_calls = source.blob_calls.clone();

        let snapshot = IndexStore::new(tempdir.path().join("index"));
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig { index_store: snapshot }),
            vec![Index::from_impl(source)],
            ChainMode::Default,
        );

        let pin = |digest: &ocx_oci::Digest| {
            ocx_oci::PinnedPackageRef::try_from(
                ocx_oci::PackageRef::new_registry(repository, registry).clone_with_digest(digest.clone()),
            )
            .unwrap()
        };
        let chain_blob = |digest: &ocx_oci::Digest, role| ChainBlob {
            identifier: pin(digest),
            role,
            media_type: match role {
                // D1: the `Index`-role entry is an OCI image index, whatever the source.
                ChainRole::Index => "application/vnd.oci.image.index.v1+json",
                ChainRole::Manifest => "application/vnd.oci.image.manifest.v1+json",
                ChainRole::Config => ocx_oci::media_type::MEDIA_TYPE_PACKAGE_METADATA_V1,
            }
            .to_string(),
            size: 0,
        };
        let manifest_pin = pin(&manifest_digest);
        let resolved = ResolvedChain {
            pinned: manifest_pin.clone(),
            transport_pinned: Ok(
                ocx_oci::OciIdentifier::passthrough(manifest_pin.as_identifier()).at_pin_of(&manifest_pin)
            ),
            chain: vec![
                chain_blob(&dispatch_digest, ChainRole::Index),
                chain_blob(&manifest_digest, ChainRole::Manifest),
                chain_blob(&config_digest, ChainRole::Config),
            ],
            final_manifest: ocx_oci::ImageManifest::default(),
            platform: ocx_oci::Platform::any(),
        };

        let content_path = tempdir.path().join("pkg-content");
        std::fs::create_dir_all(&content_path).unwrap();

        super::stage_and_link_chain_blobs(&file_structure, &index, &content_path, &resolved)
            .await
            .expect("staging the resolved chain into the blob store must succeed");

        StagedPublishedChain {
            _tempdir: tempdir,
            file_structure,
            registry,
            dispatch_digest,
            dispatch_bytes,
            manifest_digest,
            manifest_bytes,
            config_digest,
            config_bytes,
            raw_bytes_calls,
            blob_calls,
        }
    }

    /// D1 (`adr_oci_index_only_dispatch.md`): a `ChainRole::Index` entry names
    /// an OCI image index the registry serves, and that holds for a published
    /// (`index.ocx.sh`) source exactly as it does for a plain-registry one.
    /// It is therefore staged into the blob store like any other chain entry —
    /// fetched once through the manifests endpoint, never the blobs endpoint.
    /// Staging it is what makes the published absent-dispatch offline recovery
    /// work at all: nothing else puts those bytes in `$OCX_HOME/blobs`.
    #[tokio::test(flavor = "multi_thread")]
    async fn published_index_role_chain_entry_is_staged_into_the_blob_store() {
        let staged = stage_published_index_chain().await;
        let blobs = &staged.file_structure.blobs;

        assert_eq!(
            blobs
                .read_blob(staged.registry, &staged.dispatch_digest)
                .await
                .unwrap()
                .as_deref(),
            Some(staged.dispatch_bytes.as_slice()),
            "a published source's dispatch object must be staged into the blob store"
        );
        assert_eq!(
            blobs
                .read_blob(staged.registry, &staged.manifest_digest)
                .await
                .unwrap()
                .as_deref(),
            Some(staged.manifest_bytes.as_slice()),
            "the selected leaf manifest must still be materialized"
        );
        assert_eq!(
            blobs
                .read_blob(staged.registry, &staged.config_digest)
                .await
                .unwrap()
                .as_deref(),
            Some(staged.config_bytes.as_slice()),
            "the config blob must still be materialized"
        );

        assert_eq!(
            staged.raw_bytes_calls.lock().unwrap().as_slice(),
            [staged.dispatch_digest.clone(), staged.manifest_digest.clone()],
            "dispatch object and leaf manifest each cross the manifests endpoint exactly once"
        );
        assert!(
            !staged.blob_calls.lock().unwrap().contains(&staged.dispatch_digest),
            "the dispatch digest must never be requested through the blobs endpoint (it 404s on a real registry)"
        );
    }

    /// The staged dispatch object must be readable by GC's index-retention
    /// scan on its own terms: `add_blob_edges`
    /// (`tasks/garbage_collection/reachability_graph.rs`) enumerates the blob
    /// store, parses each candidate as an `ocx_oci::Manifest`, and resolves every
    /// advertised child under the registry root **three levels above the
    /// index's own shard directory**. This asserts that whole read path lands
    /// on the leaf manifest's real blob directory — the retention edge's
    /// content. Before the dispatch entry was staged there was no blob to
    /// enumerate, so an index-resolved package's index had no retention edge
    /// at all.
    #[tokio::test(flavor = "multi_thread")]
    async fn staged_published_dispatch_object_yields_a_child_leaf_retention_edge() {
        use ocx_oci::cas_path::cas_shard_path;

        let staged = stage_published_index_chain().await;
        let blobs = &staged.file_structure.blobs;

        let dispatch_dir = blobs.path(staged.registry, &staged.dispatch_digest);
        let listed = blobs.list_all().await.unwrap();
        let entry = listed
            .iter()
            .find(|blob| blob.dir == dispatch_dir)
            .expect("the staged dispatch object must be enumerated by the blob-store walk");

        // Same two reads `blob_edges` performs.
        let bytes = tokio::fs::read(entry.data()).await.unwrap();
        let ocx_oci::Manifest::ImageIndex(index) = serde_json::from_slice::<ocx_oci::Manifest>(&bytes).unwrap() else {
            panic!("the staged dispatch object must parse as an OCI image index");
        };

        // Same registry-root arithmetic `add_blob_edges` performs:
        // {blobs_root}/{registry_slug} is three levels above the shard dir.
        let registry_root = entry
            .dir
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .expect("a shard dir always has a registry root three levels up");

        let child_digest = ocx_oci::Digest::try_from(index.manifests[0].digest.as_str()).unwrap();
        assert_eq!(
            registry_root.join(cas_shard_path(&child_digest)),
            blobs.path(staged.registry, &staged.manifest_digest),
            "the advertised child must resolve to the leaf manifest's own blob directory"
        );
    }

    /// CWE-345 regression for the `ChainRole::Index` role: the bytes are
    /// publisher-controlled and arrive over the network, so `stage_chain_blobs`
    /// must recompute the digest from the bytes it actually fetched
    /// (`verify_requested_digest`) and refuse to store them under the requested
    /// digest when they disagree. Trusting the descriptor instead would let a
    /// compromised or buggy source poison the content-addressed store at the
    /// requested digest's path — and every later content-addressed read of it
    /// (`blob_needs_fetch`'s heal check, `add_blob_edges`' parse)
    /// trusts whatever is found there.
    #[tokio::test(flavor = "multi_thread")]
    async fn stage_chain_blobs_rejects_index_bytes_that_do_not_hash_to_the_requested_digest() {
        use crate::error::PackageErrorKind;
        use crate::tasks::resolve::{ChainBlob, ChainRole, ResolvedChain};
        use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
        use ocx_store::file_structure::FileStructure;

        let tempdir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(tempdir.path().to_path_buf());
        let registry = "ocx.sh";
        let repository = "ns/cmake";

        // The chain entry requests the digest of these real image-index bytes …
        let dispatch = ocx_oci::Manifest::ImageIndex(ocx_oci::ImageIndex {
            schema_version: 2,
            media_type: Some("application/vnd.oci.image.index.v1+json".to_string()),
            artifact_type: None,
            manifests: Vec::new(),
            annotations: None,
        });
        let dispatch_bytes = serde_json::to_vec(&dispatch).unwrap();
        let dispatch_digest = ocx_oci::Algorithm::Sha256.hash(&dispatch_bytes);
        // … but the source serves different bytes under exactly that digest.
        let served_bytes = b"not the index bytes".to_vec();
        assert_ne!(ocx_oci::Algorithm::Sha256.hash(&served_bytes), dispatch_digest);

        let source = EndpointSpySource {
            namespace: registry.to_string(),
            published: true,
            manifests: vec![(dispatch_digest.clone(), served_bytes, dispatch)],
            ..Default::default()
        };

        let index = Index::from_chained(
            LocalIndex::new(LocalConfig {
                index_store: IndexStore::new(tempdir.path().join("index")),
            }),
            vec![Index::from_impl(source)],
            ChainMode::Default,
        );

        let pinned = ocx_oci::PinnedPackageRef::try_from(
            ocx_oci::PackageRef::new_registry(repository, registry).clone_with_digest(dispatch_digest.clone()),
        )
        .unwrap();
        let resolved = ResolvedChain {
            pinned: pinned.clone(),
            transport_pinned: Ok(ocx_oci::OciIdentifier::passthrough(pinned.as_identifier()).at_pin_of(&pinned)),
            chain: vec![ChainBlob {
                identifier: pinned,
                role: ChainRole::Index,
                media_type: "application/vnd.oci.image.index.v1+json".to_string(),
                size: 0,
            }],
            final_manifest: ocx_oci::ImageManifest::default(),
            platform: ocx_oci::Platform::any(),
        };

        let err = super::stage_chain_blobs(&fs, &index, &resolved)
            .await
            .expect_err("index bytes that don't hash to the requested digest must be rejected");

        assert!(
            matches!(
                err,
                PackageErrorKind::Internal(crate::Error::FileStructure(
                    ocx_store::file_structure::error::Error::DigestMismatch { .. }
                ))
            ),
            "must surface the digest-mismatch error (CWE-345), not silently accept the bytes: {err:?}"
        );
        assert_eq!(
            fs.blobs.read_blob(registry, &dispatch_digest).await.unwrap(),
            None,
            "the mismatched bytes must never be written into the blob store at the requested digest's path"
        );
    }

    /// Regression (`ocx package test` local flow, rc=69): a chain blob already
    /// staged in the blob store — as the local package-test flow does with its
    /// synthesized manifest — must resolve **guaranteed-local**, never routed
    /// through the index/registry. Nothing is seeded index-side (see the inline
    /// note below): the blob-store existence guard must short-circuit before
    /// any index consultation. Without the guard, `stage_and_link_chain_blobs`
    /// fetches through the index and fails (offline miss here; in production,
    /// a registry 404 for the never-pushed blob).
    #[tokio::test(flavor = "multi_thread")]
    async fn stage_and_link_chain_blobs_never_indexes_a_blob_already_in_the_store() {
        use crate::tasks::resolve::{ChainBlob, ChainRole, ResolvedChain};
        use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
        use ocx_store::file_structure::FileStructure;

        let tempdir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(tempdir.path().to_path_buf());
        let snapshot = IndexStore::new(tempdir.path().join("index"));
        let registry = "example.com";
        let repository = "cmake";

        let manifest_bytes = br#"{"local":"manifest"}"#.to_vec();
        let manifest_digest = ocx_oci::Algorithm::Sha256.hash(&manifest_bytes);

        // The package-test flow stages its synthesized manifest straight into the
        // blob store — never the snapshot.
        fs.blobs
            .write_blob(registry, &manifest_digest, &manifest_bytes)
            .await
            .unwrap();

        // No corresponding snapshot/index object is seeded at all: the
        // `fs.blobs.data()` guaranteed-local guard in `stage_and_link_chain_blobs`
        // fires before the `ChainRole::Manifest` arm ever reaches the index, so
        // a tampered snapshot object at this digest is unreachable from this
        // test — it was proven dead even before the index-home flat blob CAS
        // was retired (`stage_and_link_chain_blobs` never routes a
        // `ChainRole::Manifest` entry through `Index::fetch_blob` in the first
        // place; that role always uses `fetch_manifest_raw_bytes`).
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig { index_store: snapshot }),
            vec![],
            ChainMode::Offline,
        );

        let pinned = ocx_oci::PinnedPackageRef::try_from(
            ocx_oci::PackageRef::new_registry(repository, registry).clone_with_digest(manifest_digest.clone()),
        )
        .unwrap();
        let resolved = ResolvedChain {
            pinned: pinned.clone(),
            transport_pinned: Ok(ocx_oci::OciIdentifier::passthrough(pinned.as_identifier()).at_pin_of(&pinned)),
            chain: vec![ChainBlob {
                identifier: pinned.clone(),
                role: ChainRole::Manifest,
                media_type: "application/vnd.oci.image.manifest.v1+json".to_string(),
                size: i64::try_from(manifest_bytes.len()).unwrap(),
            }],
            final_manifest: ocx_oci::ImageManifest::default(),
            platform: ocx_oci::Platform::any(),
        };

        let content_path = tempdir.path().join("pkg-content");
        std::fs::create_dir_all(&content_path).unwrap();

        super::stage_and_link_chain_blobs(&fs, &index, &content_path, &resolved)
            .await
            .expect("a blob already in the blob store must resolve without touching the index");

        // The forward-ref still lands so GC can reach the locally-staged blob.
        let refs_blobs = fs.packages.refs_blobs_dir_for_content(&content_path).unwrap();
        assert_eq!(std::fs::read_dir(&refs_blobs).unwrap().count(), 1);
    }

    /// AC10 regression: an offline install whose config blob was never cached
    /// (e.g. after a bare `ocx index update`, which now persists the manifest
    /// chain into the index snapshot but not the config blob) must fail with a
    /// clean error **naming the missing digest** — not a bare, digest-less
    /// `OfflineMode`. `OfflineManifestMissing` classifies to `PolicyBlocked`
    /// (81) and its message carries the `sha256:` digest + "cache".
    #[tokio::test(flavor = "multi_thread")]
    async fn load_config_metadata_offline_missing_config_names_the_digest() {
        use crate::error::PackageErrorKind;
        use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};

        let tempdir = tempfile::tempdir().unwrap();
        // Offline index over an empty snapshot → `fetch_blob` always yields None.
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig {
                index_store: IndexStore::new(tempdir.path().join("index")),
            }),
            vec![],
            ChainMode::Offline,
        );

        let config_digest = ocx_oci::Algorithm::Sha256.hash(b"config-bytes");
        let manifest_json = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","config":{{"mediaType":"{}","digest":"{}","size":12}},"layers":[]}}"#,
            ocx_oci::media_type::MEDIA_TYPE_PACKAGE_METADATA_V1,
            config_digest,
        );
        let ocx_oci::Manifest::Image(image_manifest) = serde_json::from_str(&manifest_json).unwrap() else {
            panic!("fixture must parse as an image manifest");
        };

        let pinned = ocx_oci::PinnedPackageRef::try_from(
            ocx_oci::PackageRef::new_registry("cmake", "example.com")
                .clone_with_tag("3.28")
                .clone_with_digest(ocx_oci::Algorithm::Sha256.hash(b"manifest-bytes")),
        )
        .unwrap();

        let err = super::load_config_metadata(&index, &pinned, &image_manifest)
            .await
            .expect_err("offline install with a missing config blob must fail");

        match err {
            PackageErrorKind::OfflineManifestMissing(missing) => {
                assert_eq!(
                    missing.digest, config_digest,
                    "error must name the missing config digest"
                );
                let text = PackageErrorKind::OfflineManifestMissing(missing).to_string();
                assert!(text.contains("sha256:"), "message must carry the digest: {text}");
                assert!(text.contains("cache"), "message must mention the local cache: {text}");
            }
            other => panic!("expected OfflineManifestMissing naming the digest, got {other:?}"),
        }
    }
}
