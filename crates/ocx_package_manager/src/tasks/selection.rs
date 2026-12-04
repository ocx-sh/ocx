// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Wiring of the `candidates/{tag}` and `current` install symlinks under the per-repo `.select.lock`.
//!
//! Every `current` symlink mutation ([`wire_selection`], `deselect`, `uninstall --deselect`) holds the
//! per-repo `.select.lock`, or two of them race on the same symlink.

use std::path::Path;

use crate::error::PackageErrorKind;
use ocx_package::install_info::InstallInfo;
use ocx_store::{file_structure, reference_manager::ReferenceManager};
use ocx_util::fs::LockedFile;

use super::common::reference_manager;

/// Acquires the per-repo `.select.lock` for `package`, released on drop.
pub async fn acquire_select_lock(
    fs: &file_structure::FileStructure,
    package: &ocx_oci::PackageRef,
) -> Result<LockedFile, PackageErrorKind> {
    let lock_path = fs.symlinks.select_lock(package);
    LockedFile::open_exclusive(lock_path)
        .await
        .map_err(|error| PackageErrorKind::Internal(error.into()))
}

/// Outcome of [`wire_selection`]: each field is `Some` only when that symlink was written this call.
#[derive(Debug, Clone, Default)]
pub struct WireSelectionOutcome {
    /// `None` when `select` was not requested or the platform is not host-runnable.
    pub current: Option<std::path::PathBuf>,
    /// `None` when no candidate was requested or the platform is not host-runnable.
    pub candidate: Option<std::path::PathBuf>,
}

/// Wires the candidate and/or `current` symlinks for `package` at the package root.
///
/// Entrypoint collisions are not checked here; [`super::super::composer::check_entrypoints`] does that at install.
///
/// # Errors
///
/// - [`PackageErrorKind::Internal`] for I/O or symlink failures, or a deferred package.
#[allow(clippy::result_large_err)]
pub async fn wire_selection(
    fs: &file_structure::FileStructure,
    package: &ocx_oci::PackageRef,
    info: &InstallInfo,
    candidate: bool,
    select: bool,
) -> Result<WireSelectionOutcome, PackageErrorKind> {
    let rm = reference_manager(fs);

    let pkg_root = info.dir().dir.as_path();

    // A deferred package has no directory yet, so a symlink to it would publish a dangling install.
    if info.deferred().is_some() {
        return Err(PackageErrorKind::Internal(crate::error::file_error(
            pkg_root,
            std::io::Error::other("refusing to point an install symlink at a deferred package"),
        )));
    }

    // Platformless readers (`ocx package which`, project env) expect host-runnable content behind both symlinks.
    let host_runnable = info.is_host_runnable();

    let candidate_written = if candidate && host_runnable {
        let link_path = fs.symlinks.candidate(package);
        log::debug!("Creating candidate symlink at '{}'.", link_path.display());
        rm.link(&link_path, pkg_root)
            .map_err(|error| PackageErrorKind::Internal(error.into()))?;
        Some(link_path)
    } else {
        if candidate {
            log::debug!(
                "Skipping candidate symlink for '{}': resolved platform {:?} is not host-runnable (issue #179).",
                package,
                info.platform(),
            );
        }
        None
    };

    if !select {
        return Ok(WireSelectionOutcome {
            current: None,
            candidate: candidate_written,
        });
    }

    if !host_runnable {
        log::debug!(
            "Skipping current symlink for '{}': resolved platform {:?} is not host-runnable (issue #179).",
            package,
            info.platform(),
        );
        return Ok(WireSelectionOutcome {
            current: None,
            candidate: candidate_written,
        });
    }

    let current_path = fs.symlinks.current(package);

    // Named, not `_`: held through the write and its rollback.
    let _select_guard = acquire_select_lock(fs, package).await?;

    let prior_current_target = tokio::fs::read_link(&current_path).await.ok();

    log::debug!("Creating current symlink at '{}'.", current_path.display());
    if let Err(e) = rm.link(&current_path, pkg_root) {
        rollback_symlink(&rm, &current_path, prior_current_target.as_deref());
        return Err(PackageErrorKind::Internal(e.into()));
    }

    Ok(WireSelectionOutcome {
        current: Some(current_path),
        candidate: candidate_written,
    })
}

/// RAII guard for the per-repo `.select.lock`; releases on drop.
pub struct SelectionLocks {
    _select: LockedFile,
}

/// Acquires the per-repo `.select.lock` as a [`SelectionLocks`] guard.
#[allow(clippy::result_large_err)]
pub async fn acquire_selection_locks(
    fs: &file_structure::FileStructure,
    package: &ocx_oci::PackageRef,
) -> Result<SelectionLocks, PackageErrorKind> {
    let select = acquire_select_lock(fs, package).await?;
    Ok(SelectionLocks { _select: select })
}

/// Restores a symlink to its prior state; a rollback failure is only logged, keeping the caller's error as root cause.
pub fn rollback_symlink(rm: &ReferenceManager, forward_path: &Path, prior_target: Option<&Path>) {
    match prior_target {
        Some(target) => {
            if let Err(rollback_err) = rm.link(forward_path, target) {
                log::warn!(
                    "Failed to roll back symlink at '{}' to prior target '{}': {}",
                    forward_path.display(),
                    target.display(),
                    rollback_err,
                );
            }
        }
        None => {
            if let Err(rollback_err) = rm.unlink(forward_path) {
                log::warn!(
                    "Failed to roll back (unlink) symlink at '{}': {}",
                    forward_path.display(),
                    rollback_err,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ocx_package::resolved_package::ResolvedPackage;
    use ocx_store::file_structure::FileStructure;
    use ocx_util::prelude::SerdeExt as _;

    /// Builds a valid, installed `InstallInfo` under `fs` for `foo/bar:1.0` and
    /// returns it paired with the tagged identifier whose `candidates/{tag}`
    /// slot `wire_selection` targets.
    async fn install_info_fixture(fs: &FileStructure) -> (ocx_oci::PackageRef, ocx_package::install_info::InstallInfo) {
        let digest_hex: String = "cd".repeat(32);
        let tagged = ocx_oci::PackageRef::new_registry("foo/bar", "example.com")
            .clone_with_tag("1.0")
            .clone_with_digest(ocx_oci::Digest::Sha256(digest_hex));
        let pinned = ocx_oci::PinnedPackageRef::try_from(tagged.clone()).unwrap();

        let pkg_dir = fs.packages.path(&pinned);
        let content_dir = pkg_dir.join("content");
        std::fs::create_dir_all(&content_dir).unwrap();
        std::fs::write(pkg_dir.join("metadata.json"), r#"{"type":"bundle","version":1}"#).unwrap();
        ResolvedPackage::new()
            .write_json(pkg_dir.join("resolve.json"))
            .await
            .unwrap();

        let (metadata, resolved) = super::super::common::load_object_data(&fs.packages, &content_dir)
            .await
            .expect("fixture metadata is valid");
        let dir = ocx_store::file_structure::PackageDir::with_root(pkg_dir);
        let info = ocx_package::install_info::InstallInfo::new(pinned, metadata, resolved, dir);
        (tagged, info)
    }

    /// A supported platform the current host cannot run, or `None` when the host
    /// platform is undeterminable (unsupported CI arch), in which case the gate
    /// writes unconditionally and suppression cannot be exercised.
    fn a_foreign_platform() -> Option<ocx_oci::Platform> {
        ["windows/amd64", "linux/amd64", "darwin/arm64", "linux/arm64"]
            .into_iter()
            .map(|spec| spec.parse::<ocx_oci::Platform>().expect("valid platform string"))
            .find(|platform| !ocx_oci::Platform::host_can_run(Some(platform)))
    }

    /// Regression (issue #179, defect 2): a foreign-platform install must NOT
    /// write `candidates/{tag}`, and must leave a pre-existing host candidate
    /// untouched — the actual clobber scenario from the bug report. The pure
    /// gate contract is covered host-independently by `Platform::host_can_run_on`
    /// in `oci/platform.rs`; this test proves `wire_selection` acts on it.
    #[tokio::test]
    async fn wire_selection_suppresses_foreign_platform_candidate() {
        let tempdir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(tempdir.path().to_path_buf());
        let (tagged, info) = install_info_fixture(&fs).await;

        let Some(foreign) = a_foreign_platform() else {
            return; // host undeterminable: gate writes all, nothing to suppress
        };
        let foreign_info = info.clone().with_platform(foreign);
        let candidate_path = fs.symlinks.candidate(&tagged);

        // Fresh foreign install → no candidate written.
        let outcome = super::wire_selection(&fs, &tagged, &foreign_info, true, false)
            .await
            .expect("wire_selection succeeds");
        assert!(
            outcome.candidate.is_none(),
            "foreign platform must not report a candidate"
        );
        assert!(
            !ocx_util::fs::symlink::is_link(&candidate_path),
            "foreign platform must not create candidates/{{tag}}"
        );

        // Pre-existing host candidate must survive a subsequent foreign install.
        let host_info = info; // no platform stamp → host-runnable
        super::wire_selection(&fs, &tagged, &host_info, true, false)
            .await
            .expect("host wire_selection succeeds");
        let host_target = std::fs::read_link(&candidate_path).expect("host candidate exists");

        super::wire_selection(&fs, &tagged, &foreign_info, true, false)
            .await
            .expect("foreign wire_selection succeeds");
        assert_eq!(
            std::fs::read_link(&candidate_path).unwrap(),
            host_target,
            "foreign install must not clobber the host candidate slot"
        );
    }

    /// A **deferred** `InstallInfo` is refused by the install-symlink
    /// writer, and refused before anything is written.
    ///
    /// `candidates/{tag}` and `current` are the namespace users address by
    /// name; a deferred root's package directory does not exist yet, so a link
    /// into it is a dangling install. No live path produces one today — the
    /// guard is what keeps that true when a future caller reaches for
    /// `wire_selection` with whatever `compose_roots` handed it.
    #[tokio::test]
    async fn wire_selection_refuses_a_deferred_install_info() {
        let tempdir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(tempdir.path().to_path_buf());
        let (tagged, info) = install_info_fixture(&fs).await;

        // Control: the same fixture wires cleanly when it is not deferred, so
        // the refusal below cannot be attributed to the fixture.
        super::wire_selection(&fs, &tagged, &info, true, true)
            .await
            .expect("a materialized package wires its symlinks");
        let candidate_path = fs.symlinks.candidate(&tagged);
        let materialized_target = std::fs::read_link(&candidate_path).expect("the control wrote a candidate");

        let deferred = info.with_deferred(ocx_package::install_info::DeferredComposition::new(
            ocx_store::file_structure::ShimDir {
                dir: tempdir.path().join("shims").join("tool"),
                marker: "bin",
            },
            Vec::new(),
        ));

        let error = super::wire_selection(&fs, &tagged, &deferred, true, true)
            .await
            .expect_err("a deferred package has no directory to point a symlink at");
        assert!(
            matches!(error, super::PackageErrorKind::Internal(_)),
            "expected an internal refusal, got {error:?}"
        );
        assert_eq!(
            std::fs::read_link(&candidate_path).unwrap(),
            materialized_target,
            "the refusal must leave the existing candidate untouched"
        );
    }

    /// `acquire_select_lock` materializes the per-repo lock file and returns
    /// a guard. Serializes Cluster 3's transactional select state.
    #[tokio::test]
    async fn acquire_select_lock_creates_lock_file_at_expected_path() {
        let tempdir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(tempdir.path().to_path_buf());
        let id = ocx_oci::PackageRef::new_registry("cmake", "example.com");

        let _guard = super::acquire_select_lock(&fs, &id).await.expect("acquire lock");

        let lock_path = fs.symlinks.select_lock(&id);
        assert!(
            lock_path.exists(),
            "lock file must be created at {}",
            lock_path.display()
        );
        assert_eq!(
            lock_path.file_name().unwrap().to_str().unwrap(),
            ".select.lock",
            "lock file must use the documented name"
        );
    }

    /// A second `acquire_select_lock` for the same package must block until
    /// the first guard is dropped — proves `current` symlink updates
    /// serialize across concurrent installer/deselect callers.
    #[tokio::test]
    async fn acquire_select_lock_serializes_concurrent_callers() {
        use futures::FutureExt;

        let tempdir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(tempdir.path().to_path_buf());
        let id = ocx_oci::PackageRef::new_registry("cmake", "example.com");

        let first = super::acquire_select_lock(&fs, &id).await.expect("first acquire");

        // Second acquire must not be ready while `first` is held.
        let second_fut = super::acquire_select_lock(&fs, &id);
        tokio::pin!(second_fut);
        assert!(
            second_fut.as_mut().now_or_never().is_none(),
            "second acquire must block while the first guard is held"
        );

        drop(first);
        // After releasing, the second acquire becomes ready.
        let second = tokio::time::timeout(std::time::Duration::from_secs(2), second_fut)
            .await
            .expect("second acquire timed out after release")
            .expect("second acquire failed");
        drop(second);
    }

    /// Distinct packages must not contend on the same lock — each repo gets
    /// its own `.select.lock` file under `{base}/`.
    #[tokio::test]
    async fn acquire_select_lock_is_per_repo() {
        let tempdir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(tempdir.path().to_path_buf());
        let id_a = ocx_oci::PackageRef::new_registry("cmake", "example.com");
        let id_b = ocx_oci::PackageRef::new_registry("ninja", "example.com");

        let _guard_a = super::acquire_select_lock(&fs, &id_a).await.expect("acquire a");
        // Distinct repo: must succeed immediately, no contention.
        let _guard_b = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            super::acquire_select_lock(&fs, &id_b),
        )
        .await
        .expect("distinct-repo acquire timed out — locks are not per-repo")
        .expect("distinct-repo acquire failed");
    }
}
