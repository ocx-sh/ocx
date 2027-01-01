// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Two-file mutation transaction across `ocx.toml` and `ocx.lock`, committed
//! lock-first: manifest-first leaves an unlocked tool that stales every read
//! when resolution fails. Both publish by atomic rename, so no reader sees a
//! torn manifest and a SIGKILL keeps the previous document.
//!
//! ```ignore
//! let guard = load_project_for_mutate(&context).await?;
//! let staged = guard.stage(|cfg| { /* in-memory mutation */ Ok(()) })?;
//! let touched = [(group, name)];
//! let new_lock = resolve_lock_touched(staged.config(), guard.config(), guard.previous_lock().unwrap(), index, &touched, opts).await?;
//! guard.commit(staged, new_lock).await?;
//! ```

use std::path::{Path, PathBuf};

use ocx_util::fs::LockedFile;

use super::Error;
use super::config::ProjectConfig;
use super::error::{ProjectError, ProjectErrorKind};
use super::lock::{LockDigests, ProjectLock};
use super::required_platforms::ensure_required_builds;

/// The `ocx.toml` a guard was opened on: parsed, plus the verbatim text the
/// commit edits as a document so comments and order survive.
pub struct ManifestSnapshot {
    pub config: ProjectConfig,
    /// The exact text `config` was parsed from.
    pub text: String,
}

/// RAII handle to an in-flight project mutation: the mutation lock, the
/// manifest snapshot and the predecessor lock. Dropping it without commit
/// releases the lock and discards staged state.
#[non_exhaustive]
pub struct MutationGuard {
    /// Held until both files land; released on drop.
    mutate_lock: LockedFile,
    config_path: PathBuf,
    lock_path: PathBuf,
    /// `$OCX_HOME`, for the commit's GC-ledger registration.
    home: PathBuf,
    manifest: ManifestSnapshot,
    /// `None` when no `ocx.lock` exists yet.
    previous_lock: Option<ProjectLock>,
    /// The predecessor's raw bytes, so rollback restores it byte-for-byte
    /// rather than a re-serialization.
    previous_lock_bytes: Option<Vec<u8>>,
}

/// Candidate [`ProjectConfig`] from [`MutationGuard::stage`]. Lock-only
/// commits clear `manifest_changed` via [`StagedMutation::lock_only`], leaving
/// `ocx.toml` byte-identical.
#[non_exhaustive]
pub struct StagedMutation {
    candidate: ProjectConfig,
    manifest_changed: bool,
}

/// The files [`MutationGuard::commit`] wrote.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct MutationCommit {
    pub config_path: PathBuf,
    pub lock_path: PathBuf,
    /// Digests of the `ocx.lock` bytes the commit wrote, for the consent stamp.
    pub lock_digests: LockDigests,
}

impl MutationGuard {
    /// The required-platform check [`Self::commit`] makes, for a `--check` run that never commits.
    ///
    /// # Errors
    ///
    /// [`ProjectErrorKind::RequiredPlatformMissing`].
    pub fn ensure_required_builds(&self, staged: &StagedMutation, new_lock: &ProjectLock) -> Result<(), Error> {
        ensure_required_builds(&self.config_path, &staged.candidate, new_lock)
    }

    /// The `ocx.toml` snapshot taken at acquisition, unchanged until commit.
    pub fn config(&self) -> &ProjectConfig {
        &self.manifest.config
    }

    /// The predecessor `ocx.lock`; `None` when none exists, so the caller runs
    /// a full [`crate::resolve_lock`] instead of [`crate::resolve_lock_touched`].
    pub fn previous_lock(&self) -> Option<&ProjectLock> {
        self.previous_lock.as_ref()
    }

    /// Digests of the predecessor `ocx.lock`, for a command that stamps consent without a commit.
    pub fn previous_lock_digests(&self) -> Option<LockDigests> {
        self.previous_lock_bytes.as_deref().map(LockDigests::of)
    }

    /// Absolute path to `ocx.toml`.
    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    /// Absolute path to the sibling `ocx.lock`.
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }

    /// `$OCX_HOME`, for the commit's GC-ledger registration.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Apply an in-memory mutation to a clone of the snapshot. The closure must
    /// not touch the filesystem; its `Err` leaves the guard valid.
    ///
    /// # Errors
    ///
    /// Whatever the closure returns.
    pub fn stage<F>(&self, mutate: F) -> Result<StagedMutation, Error>
    where
        F: FnOnce(&mut ProjectConfig) -> Result<(), Error>,
    {
        let mut candidate = self.manifest.config.clone();
        mutate(&mut candidate)?;
        Ok(StagedMutation {
            candidate,
            manifest_changed: true,
        })
    }

    /// Commit `staged` plus `new_lock`, lock-first: a failed lock write leaves
    /// `ocx.toml` untouched, a failed manifest write rolls the lock back.
    ///
    /// # Errors
    ///
    /// [`ProjectErrorKind::LockOutOfSync`] when the hash or the `[self]` of `new_lock` does
    /// not match the candidate; [`ProjectErrorKind::RequiredPlatformMissing`], with nothing written;
    /// [`ProjectLock::save`]'s error; or
    /// [`ProjectErrorKind::ManifestEditParse`] / [`ProjectErrorKind::ManifestEditDiverged`]
    /// after rollback. A rollback failure logs at ERROR and never masks it.
    pub async fn commit(self, staged: StagedMutation, new_lock: ProjectLock) -> Result<MutationCommit, Error> {
        // Refuse a lock whose hash differs from the candidate: the half-committed shape.
        let candidate_hash = staged.candidate.declaration_hash_cached();
        if new_lock.metadata.declaration_hash != candidate_hash {
            return Err(ProjectError::new(
                self.config_path.clone(),
                ProjectErrorKind::LockOutOfSync {
                    drift: Box::new(crate::lock::LockDrift::DeclarationHash {
                        previous_hash: new_lock.metadata.declaration_hash.clone(),
                        current_hash: candidate_hash.to_string(),
                    }),
                },
            )
            .into());
        }

        // The key is not part of the hash, so a `[self]` written for another text passes the check above.
        crate::resolve::refuse_stale_self(&new_lock, &staged.candidate, self.config_path.clone())?;
        self.ensure_required_builds(&staged, &new_lock)?;

        // Read once, so production makes no further env probes.
        let fault = read_fault_hook();

        maybe_inject_fault(fault.as_deref(), CommitStage::BeforeLockRename).await?;

        // Lock first: a failure here leaves `ocx.toml` untouched, so no rollback.
        let lock_digests = new_lock
            .save(
                &self.lock_path,
                self.previous_lock.as_ref(),
                &self.home,
                &self.config_path,
            )
            .await?;

        // The new lock is on disk: every error below must roll it back, or the
        // lock advances past the manifest and the project wedges on a stale pair.
        let post_rename: Result<(), Error> = async {
            maybe_inject_fault(fault.as_deref(), CommitStage::AfterLockWrite).await?;

            // Pause point for tests that SIGKILL between lock rename and manifest publish.
            maybe_inject_fault(fault.as_deref(), CommitStage::PauseBeforeManifestWrite).await?;

            // Lock-only commits leave `ocx.toml` byte-identical.
            if staged.manifest_changed {
                let serialized =
                    super::document::render_preserving(&self.manifest.text, &staged.candidate, &self.config_path)?;
                super::mutate::publish_by_rename_async(&self.config_path, serialized.into_bytes()).await?;
            }
            Ok(())
        }
        .await;

        if let Err(primary) = post_rename {
            rollback_lock_after_failure(&self.lock_path, self.previous_lock_bytes.as_deref()).await;
            return Err(primary);
        }

        // Best-effort: a failure warns and never aborts the commit.
        super::registry::register_project_dir_best_effort(&self.config_path, &self.home).await;

        // Released only after both files have landed.
        drop(self.mutate_lock);
        Ok(MutationCommit {
            config_path: self.config_path,
            lock_path: self.lock_path,
            lock_digests,
        })
    }

    /// Drop the guard without writing; releases the lock, both files untouched.
    pub fn rollback(self) {
        // `self`'s drop releases the lock.
    }
}

impl StagedMutation {
    /// The candidate config, for the resolver before [`MutationGuard::commit`].
    pub fn config(&self) -> &ProjectConfig {
        &self.candidate
    }

    /// Whether commit rewrites `ocx.toml`; `false` for lock-only commands.
    pub fn manifest_changed(&self) -> bool {
        self.manifest_changed
    }

    /// Mark lock-only: commit rewrites `ocx.lock` and leaves `ocx.toml` untouched.
    #[must_use]
    pub fn lock_only(mut self) -> Self {
        self.manifest_changed = false;
        self
    }
}

impl MutationGuard {
    /// Assemble a guard from validated parts; nothing is re-validated. Callers
    /// must hold [`crate::acquire_project_lock`]'s lock, or a second writer races
    /// the commit; `previous_lock_bytes` must be `Some` exactly when `previous_lock` is.
    pub fn from_parts(
        mutate_lock: LockedFile,
        config_path: PathBuf,
        lock_path: PathBuf,
        home: PathBuf,
        manifest: ManifestSnapshot,
        previous_lock: Option<ProjectLock>,
        previous_lock_bytes: Option<Vec<u8>>,
    ) -> Self {
        Self {
            mutate_lock,
            config_path,
            lock_path,
            home,
            manifest,
            previous_lock,
            previous_lock_bytes,
        }
    }
}

/// Fault-injection points, keyed by `__OCX_TESTING_FAULT` value.
enum CommitStage {
    BeforeLockRename,
    AfterLockWrite,
    PauseBeforeManifestWrite,
}

impl CommitStage {
    fn matches(&self, fault: &str) -> bool {
        match self {
            Self::BeforeLockRename => fault == "before_lock_rename",
            Self::AfterLockWrite => fault == "after_lock_write",
            Self::PauseBeforeManifestWrite => fault == "pause_before_manifest_write",
        }
    }
}

/// `__OCX_TESTING_FAULT`, with an empty value treated as unset.
#[cfg(any(test, feature = "__testing"))]
fn read_fault_hook() -> Option<String> {
    ocx_env::__OCX_TESTING_FAULT
        .get_os()
        .map(|raw| raw.to_string_lossy().into_owned())
}

/// A release build has no fault seam: the variable is not even declared there.
#[cfg(not(any(test, feature = "__testing")))]
fn read_fault_hook() -> Option<String> {
    None
}

/// `__OCX_TESTING_FAULT_RELEASE_FILE`, the file whose appearance ends the pause stage.
#[cfg(any(test, feature = "__testing"))]
fn fault_release_file() -> Option<std::ffi::OsString> {
    ocx_env::__OCX_TESTING_FAULT_RELEASE_FILE.get_raw()
}

#[cfg(not(any(test, feature = "__testing")))]
fn fault_release_file() -> Option<std::ffi::OsString> {
    None
}

/// Inject `stage`'s fault if `fault` names it: an I/O error, or for the pause
/// stage a wait until `__OCX_TESTING_FAULT_RELEASE_FILE` exists.
async fn maybe_inject_fault(fault: Option<&str>, stage: CommitStage) -> Result<(), Error> {
    let Some(fault) = fault else {
        return Ok(());
    };
    if !stage.matches(fault) {
        return Ok(());
    }

    match stage {
        CommitStage::BeforeLockRename | CommitStage::AfterLockWrite => Err(ProjectError::new(
            PathBuf::new(),
            ProjectErrorKind::Io(std::io::Error::other(format!(
                "injected fault {fault} (test-only hook)"
            ))),
        )
        .into()),
        CommitStage::PauseBeforeManifestWrite => {
            wait_for_release(fault_release_file().as_deref(), FAULT_PAUSE_DEADLINE).await
        }
    }
}

/// How long the pause stage waits for its release file, so a stray `__OCX_TESTING_FAULT` cannot hang a command
/// after its lock is written.
const FAULT_PAUSE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// Poll until `release` exists; an absent release path, or none appearing within `deadline`, is an I/O error.
async fn wait_for_release(release: Option<&std::ffi::OsStr>, deadline: std::time::Duration) -> Result<(), Error> {
    let started = tokio::time::Instant::now();
    loop {
        if let Some(path) = release
            && tokio::fs::metadata(path).await.is_ok()
        {
            return Ok(());
        }
        if started.elapsed() >= deadline {
            return Err(ProjectError::new(
                PathBuf::new(),
                ProjectErrorKind::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "injected pause was not released in time (test-only hook)",
                )),
            )
            .into());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Restore the predecessor `ocx.lock` verbatim, or delete a fresh one, after a
/// failed commit, or the staleness gate refuses every read. Rollback failures
/// log at ERROR and never replace the original error.
async fn rollback_lock_after_failure(lock_path: &Path, previous_lock_bytes: Option<&[u8]>) {
    match previous_lock_bytes {
        Some(bytes) => {
            if let Err(e) = super::lock::restore_lock_bytes_verbatim(lock_path, bytes.to_vec()).await {
                log::error!(
                    "MutationGuard rollback: failed to restore predecessor ocx.lock at '{}': {e:#}",
                    lock_path.display()
                );
            }
        }
        None => {
            // Created by this commit. NotFound is benign: the forward write failed first.
            match tokio::fs::remove_file(lock_path).await {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    log::error!(
                        "MutationGuard rollback: failed to remove freshly-created ocx.lock at '{}': {e}",
                        lock_path.display()
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::{LockMetadata, LockVersion, LockedTool};
    use ocx_oci::{Digest, Repository};
    use std::time::Duration;

    /// #571: a pause nobody releases ends in an error at the deadline instead of polling forever.
    #[tokio::test]
    async fn an_unreleased_pause_times_out() {
        let result = wait_for_release(None, Duration::from_millis(120)).await;
        assert!(result.is_err(), "no release file must not wait forever");
    }

    #[tokio::test]
    async fn an_existing_release_file_ends_the_pause() {
        let dir = tempfile::tempdir().unwrap();
        let release = dir.path().join("release");
        std::fs::write(&release, "").unwrap();
        wait_for_release(Some(release.as_os_str()), Duration::from_millis(120))
            .await
            .expect("an existing release file ends the pause");
    }

    /// The hash does not cover `use-version`, so the commit compares `[self]` on its own.
    #[tokio::test]
    async fn a_lock_without_the_self_of_the_key_is_not_committed() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("ocx.toml");
        std::fs::write(&config_path, "use-version = \"0.9\"\n").unwrap();
        let home = dir.path().join("home");
        let lock_path = crate::lock::lock_path_for(&config_path);

        let mutate_lock = crate::acquire_project_lock_for_file(&config_path, &home.join("locks"))
            .await
            .unwrap();
        let manifest = crate::mutate::read_manifest_snapshot(&config_path).await.unwrap();
        let guard = MutationGuard::from_parts(mutate_lock, config_path, lock_path.clone(), home, manifest, None, None);
        let staged = guard.stage(|_| Ok(())).unwrap().lock_only();
        let new_lock = ProjectLock {
            metadata: LockMetadata {
                lock_version: LockVersion::V3,
                declaration_hash_version: crate::DECLARATION_HASH_VERSION,
                declaration_hash: staged.config().declaration_hash_cached().to_owned(),
                generated_by: "ocx (test fixture)".to_owned(),
                generated_at: "2026-01-01T00:00:00Z".to_owned(),
            },
            tools: Vec::new(),
            locked_self: None,
        };

        let error = guard.commit(staged, new_lock).await.expect_err("the key has no [self]");

        assert!(error.to_string().contains("use-version is '0.9'"), "{error}");
        assert!(!lock_path.exists(), "nothing is written");
    }

    /// Add `ninja`, locked for `linux/amd64` only, through `commit`; returns the outcome
    /// and both files before and after.
    async fn commit_one_tool(manifest: &str) -> (Result<(), Error>, [String; 2], [Option<String>; 2]) {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("ocx.toml");
        let lock_path = crate::lock::lock_path_for(&config_path);
        let home = dir.path().join("home");
        std::fs::write(&config_path, manifest).unwrap();
        let old_lock = "# previous lock\n".to_string();
        std::fs::write(&lock_path, &old_lock).unwrap();

        let mutate_lock = crate::acquire_project_lock_for_file(&config_path, &home.join("locks"))
            .await
            .unwrap();
        let guard = MutationGuard::from_parts(
            mutate_lock,
            config_path.clone(),
            lock_path.clone(),
            home,
            ManifestSnapshot {
                config: ProjectConfig::from_toml_str(manifest).unwrap(),
                text: manifest.to_string(),
            },
            None,
            None,
        );
        let staged = guard
            .stage(|config| {
                let tool = "ocx.sh/ninja:1".parse().unwrap();
                config.tools.insert("ninja".to_string(), tool);
                config.invalidate_declaration_hash_cache();
                Ok(())
            })
            .unwrap();
        let new_lock = ProjectLock {
            metadata: LockMetadata {
                lock_version: LockVersion::V3,
                declaration_hash_version: crate::DECLARATION_HASH_VERSION,
                declaration_hash: staged.config().declaration_hash_cached().to_string(),
                generated_by: "test".to_string(),
                generated_at: "2026-01-01T00:00:00Z".to_string(),
            },
            tools: vec![LockedTool {
                name: "ninja".to_string(),
                group: crate::DEFAULT_GROUP.to_string(),
                repository: Repository::new("ocx.sh", "ninja"),
                declared: None,
                platforms: [("linux/amd64".to_string(), Digest::Sha256("a".repeat(64)))].into(),
            }],
            locked_self: None,
        };

        let result = guard.commit(staged, new_lock).await.map(|_| ());
        let after = [&config_path, &lock_path].map(|path| std::fs::read_to_string(path).ok());
        (result, [manifest.to_string(), old_lock], after)
    }

    #[tokio::test]
    async fn a_commit_missing_a_required_build_writes_neither_file() {
        let (result, before, after) = commit_one_tool("required-platforms = [\"windows/amd64\"]\n[tools]\n").await;
        let Err(Error::Project(error)) = result else {
            panic!("expected a project error, got {result:?}");
        };
        assert!(
            matches!(error.kind, ProjectErrorKind::RequiredPlatformMissing { .. }),
            "{error}"
        );
        assert_eq!(after, before.map(Some));
    }

    #[tokio::test]
    async fn a_commit_without_required_platforms_writes_both_files() {
        let (result, before, after) = commit_one_tool("[tools]\n").await;
        result.expect("commit");
        assert!(after[0].as_ref().is_some_and(|text| text.contains("ninja")));
        assert!(after[1].as_ref().is_some_and(|text| *text != before[1]));
    }
}
